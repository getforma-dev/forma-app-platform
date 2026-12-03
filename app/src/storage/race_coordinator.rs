//! APP-080 box 1: the two-process race coordinator, proved locally (the
//! APP-008 preparation record's slice 3 proposal). Isolated test executable
//! only: local Docker PostgreSQL with TLS, as the APP-014 race campaign, on
//! the same Spend Review S05 fixture.
//!
//! Two separate processes of this executable work one named case against one
//! database, and nothing but that database carries their coordination:
//!
//! - The **application actor** builds the production `Stores` and reserves
//!   one workspace lease for coordination. The tested record command runs on
//!   its own normal data lease.
//! - The **operator actor** holds two migration connections (`genui_migration`
//!   over verified TLS): a writer for the named mutation in the operator
//!   channel's order (`SET LOCAL ROLE genui_owner` under explicit organization
//!   scope: organization, then member, then work) and an observer.
//!
//! Each actor raises **session advisory-lock phase beacons** whose keys derive
//! from the canonical run UUID, the campaign's fixed case number, the actor
//! and the phase. A beacon says "I reached this phase" and nothing else: never
//! SQL, a credential, a permission or a result. An actor reads its peer's
//! beacons in `pg_locks`, and the operator's observer proves contention with
//! `pg_blocking_pids` and `pg_locks`. A lock wait alone does not name the
//! fence: the command's claim row has foreign keys to the member and the work,
//! and their `FOR KEY SHARE` check already blocks a writer's `FOR UPDATE`. So
//! application first, before the writer asks for anything, the observer
//! probes each fenced row with `FOR NO KEY UPDATE NOWAIT`, which a fence's
//! `FOR SHARE` refuses and a foreign-key check does not, and the case stops
//! unless every fence is held. A sleep or a process start is never the
//! barrier: both actors are armed and idle before a timed transaction begins,
//! and every step waits for an observed beacon or an observed lock wait
//! inside a short deadline. The three-second application transaction is never
//! extended: the wait under a held fence is bounded below it.
//!
//! An actor stops its case and refuses, never passes, on: a deadline, a lost
//! beacon (the peer's or its own), an owner other than the armed peer, a
//! pre-existing owner of its own keys, a phase out of the fixed order, or a
//! lost connection. A peer that disappears cannot mean success: session
//! beacons go with the session, so the operator commits its mutation only
//! after the application's `Finished` beacon, and the application judges its
//! result only after the operator's `Committed` beacon.
//!
//! Advisory keys are not an authorization boundary. Each actor runs only the
//! closed named case of its private manifest and still verifies the database
//! facts itself. Backend process ids stay private to the actors and the
//! parent test: the report carries equality assertions only.
//!
//! This qualifies the coordinator and the code. It does not pass the managed
//! obligation: real RDS row locks, IAM and the approved roles' visibility
//! remain APP-080's later boxes.
use super::{
    admission_qualification::operator,
    command_qualification::values,
    definition_qualification::{
        grant, request, spend_review_s05, SpendReview, EXPENSES, SPEND_APP,
    },
    pool::{self, Lease, TestHooks},
    qualification::{cold_start, Fixture, IMAGE},
    qualification_cases::{ORG, OTHER, REVIEWER},
    race_qualification::tally,
    *,
};
use rustls_pki_types::{pem::PemObject, CertificateDer};
use serde_json::{json, Map, Value};
use std::{
    io::{Read, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    time::{Duration, Instant as WallInstant},
};
use tokio::{task::JoinHandle, time::timeout};
use tokio_postgres::{config::SslMode, error::SqlState, Client};
use tokio_postgres_rustls::MakeRustlsConnect;

const RESULT: &str = "APP080_ACTOR_RESULT ";
const MANIFEST: &str = "GENUI_APP080_ACTOR_MANIFEST";
const APPLICATION_ENTRY: &str = "storage::race_coordinator::application_actor_entry";
const OPERATOR_ENTRY: &str = "storage::race_coordinator::operator_actor_entry";
const DOMAIN: &[u8] = b"genui.app080.race-coordinator.v1\0";

/// Both actors running and armed: a process start is slow and is over before
/// any timed transaction begins.
const ARM: Duration = Duration::from_secs(30);
/// A wait while an application transaction is open. Below `pool::TRANSACTION`
/// (three seconds): the transaction is never extended for coordination.
const STEP: Duration = Duration::from_secs(2);
/// A wait between transactions.
const SETTLE: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(5);
/// One actor's whole case, armed wait included.
const ACTOR: Duration = Duration::from_secs(90);

type Step<T = ()> = std::result::Result<T, Abort>;

/// Why an actor stopped its case. A refusal, never a result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Abort {
    Timeout,
    BeaconLost,
    UnexpectedOwner,
    UnexpectedPhase,
    ConflictingOwner,
    ConnectionLost,
    UnexpectedResult,
    /// Application first: a row the command must fence was not locked
    /// `FOR SHARE` or stronger while the application said it was paused.
    FenceNotHeld,
    Refused,
}
impl Abort {
    const CODES: [&'static str; 9] = [
        "timeout",
        "beacon_lost",
        "unexpected_owner",
        "unexpected_phase",
        "conflicting_owner",
        "connection_lost",
        "unexpected_result",
        "fence_not_held",
        "refused",
    ];
    fn code(self) -> &'static str {
        match self {
            Self::Timeout => "timeout",
            Self::BeaconLost => "beacon_lost",
            Self::UnexpectedOwner => "unexpected_owner",
            Self::UnexpectedPhase => "unexpected_phase",
            Self::ConflictingOwner => "conflicting_owner",
            Self::ConnectionLost => "connection_lost",
            Self::UnexpectedResult => "unexpected_result",
            Self::FenceNotHeld => "fence_not_held",
            Self::Refused => "refused",
        }
    }
}
fn lost<E: std::fmt::Debug>(error: E) -> Abort {
    eprintln!("APP080 connection: {error:?}");
    Abort::ConnectionLost
}
/// The detail stays on the actor's private stderr.
fn unexpected(detail: impl std::fmt::Debug) -> Abort {
    eprintln!("APP080 unexpected: {detail:?}");
    Abort::UnexpectedResult
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Actor {
    Application,
    Operator,
}
impl Actor {
    fn name(self) -> &'static str {
        match self {
            Self::Application => "application",
            Self::Operator => "operator",
        }
    }
    fn code(self) -> i32 {
        match self {
            Self::Application => 0,
            Self::Operator => 1,
        }
    }
    fn peer(self) -> Self {
        match self {
            Self::Application => Self::Operator,
            Self::Operator => Self::Application,
        }
    }
    /// The database role of the connection that holds this actor's beacons.
    fn role(self) -> &'static str {
        match self {
            Self::Application => "genui_workspace",
            Self::Operator => "genui_migration",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Writer {
    Revocation,
    Suspension,
    WorkVersion,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Order {
    ApplicationFirst,
    WriterFirst,
}
/// The closed set of named cases. There is no generic SQL and no selector.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Case {
    writer: Writer,
    order: Order,
}
impl Case {
    const ALL: [Case; 6] = [
        Case::new(Writer::Revocation, Order::ApplicationFirst),
        Case::new(Writer::Revocation, Order::WriterFirst),
        Case::new(Writer::Suspension, Order::ApplicationFirst),
        Case::new(Writer::Suspension, Order::WriterFirst),
        Case::new(Writer::WorkVersion, Order::ApplicationFirst),
        Case::new(Writer::WorkVersion, Order::WriterFirst),
    ];
    const fn new(writer: Writer, order: Order) -> Self {
        Self { writer, order }
    }
    fn name(self) -> &'static str {
        match (self.writer, self.order) {
            (Writer::Revocation, Order::ApplicationFirst) => "revocation_application_first",
            (Writer::Revocation, Order::WriterFirst) => "revocation_writer_first",
            (Writer::Suspension, Order::ApplicationFirst) => "suspension_application_first",
            (Writer::Suspension, Order::WriterFirst) => "suspension_writer_first",
            (Writer::WorkVersion, Order::ApplicationFirst) => "work_version_application_first",
            (Writer::WorkVersion, Order::WriterFirst) => "work_version_writer_first",
        }
    }
    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|case| case.name() == name)
    }
    /// The row the two transactions contend on.
    fn table(self) -> &'static str {
        match self.writer {
            Writer::Revocation => "memberships",
            Writer::Suspension => "organizations",
            Writer::WorkVersion => "saved_work",
        }
    }
    /// The row-lock strength the case's waiter asks for, and the statement
    /// that asks. Application first the waiter is the writer. Writer first
    /// it is the record command, which inserts its claim before its fences:
    /// the claim's foreign keys check the member and the work `FOR KEY
    /// SHARE`, so there the wait is that check, not a fence, and the refusal
    /// is the fence's re-read after the wait. Nothing references the
    /// organization from the claim, so a suspension is met by the fence.
    fn waits(self) -> (&'static str, &'static str) {
        match (self.order, self.writer) {
            (Order::ApplicationFirst, _) => ("for_update", "the writer's FOR UPDATE of the row"),
            (Order::WriterFirst, Writer::Revocation) => (
                "for_key_share",
                "the command's claim insert: its foreign-key check of the member row, before the fences",
            ),
            (Order::WriterFirst, Writer::Suspension) => (
                "for_share",
                "the command's member fence: its FOR SHARE of the organization row",
            ),
            (Order::WriterFirst, Writer::WorkVersion) => (
                "for_key_share",
                "the command's claim insert: its foreign-key check of the work row, before the fences",
            ),
        }
    }
    /// The fixed order in which `actor` raises its beacons in this case.
    fn sequence(self, actor: Actor) -> &'static [Phase] {
        use Phase::*;
        match (actor, self.order) {
            (Actor::Application, Order::ApplicationFirst) => {
                &[Armed, Entered, Resumed, Finished, Verified, Closed]
            }
            (Actor::Application, Order::WriterFirst) => &[Armed, Entered, Finished, Closed],
            (Actor::Operator, Order::ApplicationFirst) => &[Armed, Observed, Committed, Restored],
            (Actor::Operator, Order::WriterFirst) => {
                &[Armed, Holding, Observed, Committed, Restored]
            }
        }
    }
}

/// A phase one actor reached. The numbers are part of the advisory keys.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Phase {
    /// Running, connected and idle.
    Armed = 1,
    /// Application first: paused under its held fences. Writer first: the
    /// command is being sent now.
    Entered = 2,
    /// The application is about to release its pause.
    Resumed = 3,
    /// The application's command returned what the case expects.
    Finished = 4,
    /// The application's old premise is refused after the writer.
    Verified = 5,
    /// The application works again on the restored premise.
    Closed = 6,
    /// The writer holds its locks and its uncommitted mutation.
    Holding = 7,
    /// The observer saw the expected blocking relationship.
    Observed = 8,
    /// The mutation is committed.
    Committed = 9,
    /// The fixture state is restored by forward increments.
    Restored = 10,
}
impl Phase {
    fn from_code(code: i32) -> Option<Self> {
        use Phase::*;
        [
            Armed, Entered, Resumed, Finished, Verified, Closed, Holding, Observed, Committed,
            Restored,
        ]
        .into_iter()
        .find(|phase| *phase as i32 == code)
    }
}

/// Lowercase 8-4-4-4-12 hexadecimal.
fn canonical(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => matches!(byte, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// One campaign run: a canonical version-4 UUID and the advisory key class
/// derived from it.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Run {
    uuid: String,
    class: i32,
}
impl Run {
    fn parse(uuid: &str) -> Option<Self> {
        let bytes = uuid.as_bytes();
        if !canonical(uuid) || bytes[14] != b'4' || !matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
        {
            return None;
        }
        let digest = ring::digest::digest(&ring::digest::SHA256, &[DOMAIN, bytes].concat());
        let head: [u8; 4] = digest.as_ref()[..4].try_into().ok()?;
        Some(Self {
            uuid: uuid.into(),
            class: (u32::from_be_bytes(head) & 0x7fff_ffff) as i32,
        })
    }
    fn fresh() -> Self {
        let mut b = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).unwrap();
        b[6] = b[6] & 0x0f | 0x40;
        b[8] = b[8] & 0x3f | 0x80;
        let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
        let uuid = format!(
            "{}-{}-{}-{}-{}",
            &hex[..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..]
        );
        Self::parse(&uuid).unwrap()
    }
}

/// The beacons of one case of one run, as `me` reads them.
#[derive(Clone, Debug)]
struct Table {
    run: Run,
    case: Case,
    /// The campaign's fixed number for this case (1..=255).
    number: i32,
    me: Actor,
}
impl Table {
    /// Bounded, non-negative two-part advisory key.
    fn key(&self, actor: Actor, phase: Phase) -> (i32, i32) {
        (
            self.run.class,
            self.number << 8 | actor.code() << 4 | phase as i32,
        )
    }
    fn decode(&self, key: i32) -> Option<(Actor, Phase)> {
        if key >> 8 != self.number {
            return None;
        }
        let actor = match (key >> 4) & 0xf {
            0 => Actor::Application,
            1 => Actor::Operator,
            _ => return None,
        };
        let phase = Phase::from_code(key & 0xf)?;
        self.case
            .sequence(actor)
            .contains(&phase)
            .then_some((actor, phase))
    }
}

/// One granted advisory lock of the run's key class.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Held {
    key: i32,
    pid: i32,
    role: String,
}

/// What this actor has raised and what it has learned about its peer.
#[derive(Clone, Debug)]
struct Watch {
    pid: i32,
    raised: Vec<Phase>,
    /// The backend that owned the peer's `Armed` beacon when first seen.
    peer: Option<i32>,
    /// How many of the peer's phases were seen. They never go back.
    seen: usize,
}
impl Watch {
    /// Reads one snapshot. `Ok(true)`: the peer holds `wanted`. `Ok(false)`:
    /// not yet. Anything that is not the fixed protocol stops the case.
    fn judge(&mut self, table: &Table, view: &[Held], wanted: Phase) -> Step<bool> {
        let (mut mine, mut theirs) = (Vec::new(), Vec::new());
        for held in view {
            // A key of this case's range that is no beacon of this case.
            let (actor, phase) = table.decode(held.key).ok_or(Abort::ConflictingOwner)?;
            if actor == table.me {
                if held.pid != self.pid {
                    return Err(Abort::ConflictingOwner);
                }
                mine.push(phase);
            } else {
                theirs.push((phase, held));
            }
        }
        mine.sort();
        if mine != self.raised {
            // `DISCARD ALL` or a new session removed this actor's own beacons.
            return Err(Abort::BeaconLost);
        }
        let peer = table.me.peer();
        let Some((_, armed)) = theirs.iter().find(|(phase, _)| *phase == Phase::Armed) else {
            if self.peer.is_some() {
                return Err(Abort::BeaconLost);
            }
            return if theirs.is_empty() {
                Ok(false)
            } else {
                Err(Abort::UnexpectedPhase)
            };
        };
        if armed.role != peer.role() || self.peer.is_some_and(|pid| pid != armed.pid) {
            return Err(Abort::UnexpectedOwner);
        }
        if theirs.iter().any(|(_, held)| held.pid != armed.pid) {
            return Err(Abort::UnexpectedOwner);
        }
        self.peer = Some(armed.pid);
        let mut phases: Vec<Phase> = theirs.iter().map(|(phase, _)| *phase).collect();
        phases.sort();
        let sequence = table.case.sequence(peer);
        if phases.len() > sequence.len() || phases != sequence[..phases.len()] {
            return Err(Abort::UnexpectedPhase);
        }
        if phases.len() < self.seen {
            return Err(Abort::BeaconLost);
        }
        self.seen = phases.len();
        Ok(phases.contains(&wanted))
    }
}

const VIEW: &str = "SELECT l.objid::int8, l.pid, COALESCE(a.usename::text,'') \
    FROM pg_catalog.pg_locks l LEFT JOIN pg_catalog.pg_stat_activity a ON a.pid = l.pid \
    WHERE l.locktype = 'advisory' AND l.granted AND l.objsubid = 2 \
    AND l.database = (SELECT d.oid FROM pg_catalog.pg_database d WHERE d.datname = pg_catalog.current_database()) \
    AND l.classid::int8 = $1 AND l.objid::int8 >= $2 AND l.objid::int8 < $3 ORDER BY 1";

async fn view(
    client: &Client,
    run: &Run,
    number: i32,
) -> std::result::Result<Vec<Held>, tokio_postgres::Error> {
    let (class, from) = (i64::from(run.class), i64::from(number) << 8);
    let rows = client.query(VIEW, &[&class, &from, &(from + 256)]).await?;
    rows.iter()
        .map(|row| {
            Ok(Held {
                key: row.try_get::<_, i64>(0)? as i32,
                pid: row.try_get(1)?,
                role: row.try_get(2)?,
            })
        })
        .collect()
}
async fn backend(client: &Client) -> Step<i32> {
    client
        .query_one("SELECT pg_catalog.pg_backend_pid()", &[])
        .await
        .map_err(lost)?
        .try_get(0)
        .map_err(lost)
}

/// One actor's beacons on its coordination connection.
struct Beacons<'c> {
    client: &'c Client,
    table: Table,
    watch: Watch,
}
impl<'c> Beacons<'c> {
    /// Refuses a pre-existing or conflicting owner, then arms.
    async fn open(client: &'c Client, manifest: &Manifest) -> Step<Beacons<'c>> {
        let pid = backend(client).await?;
        let mut beacons = Self {
            client,
            table: Table {
                run: manifest.run.clone(),
                case: manifest.case,
                number: manifest.number,
                me: manifest.actor,
            },
            watch: Watch {
                pid,
                raised: Vec::new(),
                peer: None,
                seen: 0,
            },
        };
        beacons.seen(Phase::Armed).await?;
        beacons.raise(Phase::Armed).await?;
        Ok(beacons)
    }
    async fn raise(&mut self, phase: Phase) -> Step {
        let sequence = self.table.case.sequence(self.table.me);
        if sequence.get(self.watch.raised.len()) != Some(&phase) {
            return Err(Abort::UnexpectedPhase);
        }
        let (class, object) = self.table.key(self.table.me, phase);
        let taken: bool = self
            .client
            .query_one(
                "SELECT pg_catalog.pg_try_advisory_lock($1::int4,$2::int4)",
                &[&class, &object],
            )
            .await
            .map_err(lost)?
            .try_get(0)
            .map_err(lost)?;
        if !taken {
            return Err(Abort::ConflictingOwner);
        }
        self.watch.raised.push(phase);
        Ok(())
    }
    /// One snapshot: does the peer hold `phase`, with the protocol intact?
    async fn seen(&mut self, phase: Phase) -> Step<bool> {
        let view = view(self.client, &self.table.run, self.table.number)
            .await
            .map_err(lost)?;
        self.watch.judge(&self.table, &view, phase)
    }
    async fn await_peer(&mut self, phase: Phase, within: Duration) -> Step {
        let end = WallInstant::now() + within;
        loop {
            if self.seen(phase).await? {
                return Ok(());
            }
            if WallInstant::now() >= end {
                return Err(Abort::Timeout);
            }
            tokio::time::sleep(POLL).await;
        }
    }
    /// After this actor's last phase only: the peer released its beacons.
    /// The case's result is already decided, so absence decides nothing.
    async fn peer_departed(&self, within: Duration) -> bool {
        let end = WallInstant::now() + within;
        loop {
            match view(self.client, &self.table.run, self.table.number).await {
                Ok(view) if view.iter().all(|held| held.pid == self.watch.pid) => return true,
                Ok(_) if WallInstant::now() < end => tokio::time::sleep(POLL).await,
                _ => return false,
            }
        }
    }
    /// Releases every beacon and proves none of this backend's remains.
    async fn release(&mut self) -> bool {
        if self
            .client
            .batch_execute("SELECT pg_catalog.pg_advisory_unlock_all()")
            .await
            .is_err()
        {
            return false;
        }
        self.watch.raised.clear();
        matches!(
            view(self.client, &self.table.run, self.table.number).await,
            Ok(view) if view.iter().all(|held| held.pid != self.watch.pid)
        )
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fault {
    /// The application stops under its held fence until the parent ends it.
    StallAfterEntered,
    /// The operator stops with its locks held until the parent ends it.
    StallAfterObserved,
    /// The planted fault a lock wait alone cannot see: the application pauses
    /// after its claim and before its fences, and still raises `Entered`.
    PauseBeforeFences,
}
impl Fault {
    fn name(self) -> &'static str {
        match self {
            Self::StallAfterEntered => "stall_after_entered",
            Self::StallAfterObserved => "stall_after_observed",
            Self::PauseBeforeFences => "pause_before_fences",
        }
    }
    fn parse(name: &str) -> Option<Self> {
        [
            Self::StallAfterEntered,
            Self::StallAfterObserved,
            Self::PauseBeforeFences,
        ]
        .into_iter()
        .find(|fault| fault.name() == name)
    }
}

/// One actor's private, closed instructions for one case. It names the local
/// fixture, never a credential, a role or a statement.
#[derive(Clone, Debug)]
struct Manifest {
    actor: Actor,
    run: Run,
    case: Case,
    number: i32,
    directory: PathBuf,
    port: u16,
    work: String,
    publication: String,
    /// The member's epoch and the work's version before the case.
    epoch: i64,
    work_version: i64,
    arm: Duration,
    fault: Option<Fault>,
}
impl Manifest {
    const KEYS: [&'static str; 12] = [
        "actor",
        "arm_ms",
        "case",
        "directory",
        "epoch",
        "fault",
        "number",
        "port",
        "publication",
        "run",
        "work",
        "work_version",
    ];
    fn document(&self) -> Value {
        json!({
            "actor": self.actor.name(),
            "arm_ms": self.arm.as_millis() as u64,
            "case": self.case.name(),
            "directory": self.directory.to_str().unwrap(),
            "epoch": self.epoch,
            "fault": self.fault.map(Fault::name),
            "number": self.number,
            "port": self.port,
            "publication": self.publication,
            "run": self.run.uuid,
            "work": self.work,
            "work_version": self.work_version,
        })
    }
    fn parse(raw: &[u8], actor: Actor) -> Option<Self> {
        let value: Value = serde_json::from_slice(raw).ok()?;
        let object = value.as_object()?;
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        if keys != Self::KEYS || object["actor"].as_str()? != actor.name() {
            return None;
        }
        let id = |name: &str| object[name].as_str().filter(|id| canonical(id));
        let counter = |name: &str| object[name].as_i64().filter(|n| (1..=1 << 40).contains(n));
        let manifest = Self {
            actor,
            run: Run::parse(object["run"].as_str()?)?,
            case: Case::parse(object["case"].as_str()?)?,
            number: i32::try_from(object["number"].as_i64()?)
                .ok()
                .filter(|n| (1..=255).contains(n))?,
            directory: PathBuf::from(object["directory"].as_str()?),
            port: u16::try_from(object["port"].as_u64()?)
                .ok()
                .filter(|p| *p != 0)?,
            work: id("work")?.into(),
            publication: id("publication")?.into(),
            epoch: counter("epoch")?,
            work_version: counter("work_version")?,
            arm: Duration::from_millis(
                object["arm_ms"]
                    .as_u64()
                    .filter(|ms| (100..=60_000).contains(ms))?,
            ),
            fault: match &object["fault"] {
                Value::Null => None,
                other => Some(Fault::parse(other.as_str()?)?),
            },
        };
        manifest.directory.is_absolute().then_some(manifest)
    }
    /// A fresh record of the S05 decision collection, filed by the reviewer.
    fn command(&self, record: u64, key: u64, work_version: i64) -> CommandRequest {
        let base = self.number as u64 * 16;
        CommandRequest {
            app: SPEND_APP.into(),
            work: self.work.clone(),
            publication: self.publication.clone(),
            command: "record_decision".into(),
            schema: "decision".into(),
            schema_version_expected: 1,
            record: record_id(base + record),
            expected_record_version: 0,
            expected_work_version: work_version,
            values: values("needs_context", "race coordinator — synthetic"),
            idempotency_key: format!("{:032x}", 0xa080_0000_0000_u64 + base + key),
        }
    }
}
fn record_id(n: u64) -> String {
    format!("00000000-0000-4000-8000-{:012x}", 0x8000_0000_u64 + n)
}

/// What an actor reports. `checks` are public; `private` holds backend
/// identities for the parent's equality assertions and never leaves it.
#[derive(Default)]
struct Evidence {
    checks: Vec<Value>,
    private: Map<String, Value>,
}
impl Evidence {
    fn check(&mut self, name: &str, observed: Value) {
        self.checks
            .push(json!({"name": name, "observed": observed}));
    }
    fn keep(&mut self, name: &str, value: Value) {
        self.private.insert(name.into(), value);
    }
}
fn result(manifest: &Manifest, step: Step, clean: bool, evidence: Evidence) -> Value {
    json!({
        "schema_version": 1,
        "actor": manifest.actor.name(),
        "case": manifest.case.name(),
        "number": manifest.number,
        "run": manifest.run.uuid,
        "fault": manifest.fault.map(Fault::name),
        "passed": step.is_ok() && clean,
        "aborted": step.err().map(Abort::code),
        "cleanup": clean,
        "checks": evidence.checks,
        "private": evidence.private,
    })
}
/// The part of an actor's result that may be published.
fn public(result: &Value) -> Value {
    let mut public = result.clone();
    public.as_object_mut().unwrap().remove("private");
    public
}

// --- application actor --------------------------------------------------------

fn spawn_command(
    stores: &Arc<Stores>,
    epoch: i64,
    command: &CommandRequest,
) -> JoinHandle<Result<CommandResult>> {
    let (stores, command) = (stores.clone(), command.clone());
    tokio::spawn(async move {
        let trusted = request(&stores, ORG, REVIEWER, epoch);
        stores.data.commit_record(&trusted, &command).await
    })
}
async fn commit(stores: &Stores, epoch: i64, command: &CommandRequest) -> Result<CommandResult> {
    stores
        .data
        .commit_record(&request(stores, ORG, REVIEWER, epoch), command)
        .await
}
fn committed(result: Result<CommandResult>, work_version: i64) -> Step {
    match result {
        Ok(CommandResult::Committed(outcome))
            if outcome.record_version == 1 && outcome.work_version == work_version =>
        {
            Ok(())
        }
        other => Err(unexpected(("expected a commit", other))),
    }
}
/// The refusal a writer causes: current state for a member or organization
/// change, a stale pin naming the new version for a work change.
fn refused(result: Result<CommandResult>, case: Case, work_version: i64) -> Step<&'static str> {
    match (case.writer, result) {
        (Writer::Revocation | Writer::Suspension, Err(Error::Denied)) => Ok("denied"),
        (Writer::WorkVersion, Ok(CommandResult::Stale(current)))
            if current.work_version == Some(work_version + 1) =>
        {
            Ok("stale")
        }
        (_, other) => Err(unexpected(("expected the writer's refusal", other))),
    }
}
/// The two data-role backends of this process, privately retained.
async fn data_backends(stores: &Stores) -> Step<Vec<i32>> {
    let (mut leases, mut pids) = (Vec::new(), Vec::new());
    for _ in 0..2 {
        let lease = Lease::acquire(&stores.data.inner)
            .await
            .map_err(|_| Abort::Refused)?;
        pids.push(backend(lease.client()).await?);
        leases.push(lease);
    }
    for lease in leases {
        let deadline = lease.transaction_deadline().map_err(|_| Abort::Refused)?;
        lease
            .finish(false, deadline)
            .await
            .map_err(|_| Abort::Refused)?;
    }
    pids.sort_unstable();
    Ok(pids)
}

async fn application_case(
    stores: &Arc<Stores>,
    hooks: &TestHooks,
    beacons: &mut Beacons<'_>,
    manifest: &Manifest,
    evidence: &mut Evidence,
) -> Step {
    let (case, epoch, version) = (manifest.case, manifest.epoch, manifest.work_version);
    let arming = WallInstant::now();
    beacons.await_peer(Phase::Armed, manifest.arm).await?;
    let (connections, by_role) = pool::slots();
    evidence.check(
        "both actors were running, armed and idle before the timed transaction began",
        json!({"armed_wait_ms": arming.elapsed().as_millis() as u64,
               "coordination_role": Actor::Application.role(),
               "application_transports": connections, "by_role": by_role,
               "transport_cap": pool::TRANSPORTS}),
    );
    let main = manifest.command(0, 0, version);
    match case.order {
        Order::ApplicationFirst => {
            // Paused after both fences: organization and member FOR SHARE,
            // the work FOR SHARE, the record FOR UPDATE. The planted fault
            // pauses after the claim instead, before any fence: the claim's
            // foreign keys then hold FOR KEY SHARE on the member and the
            // work, and nothing holds the organization.
            hooks.arm(if manifest.fault == Some(Fault::PauseBeforeFences) {
                "outcome"
            } else {
                "record_lock"
            });
            let started = WallInstant::now();
            let mut running = spawn_command(stores, epoch, &main);
            let step = async {
                timeout(STEP, hooks.reached.notified())
                    .await
                    .map_err(|_| Abort::Timeout)?;
                let held = WallInstant::now();
                beacons.raise(Phase::Entered).await?;
                if manifest.fault == Some(Fault::StallAfterEntered) {
                    tokio::time::sleep(ACTOR).await;
                    return Err(Abort::Refused);
                }
                beacons.await_peer(Phase::Observed, STEP).await?;
                beacons.raise(Phase::Resumed).await?;
                Ok(held.elapsed())
            }
            .await;
            let held = match step {
                Ok(held) => held,
                Err(abort) => {
                    running.abort();
                    let _ = running.await;
                    return Err(abort);
                }
            };
            hooks.release.notify_one();
            let outcome = timeout(pool::TRANSACTION, &mut running)
                .await
                .map_err(|_| Abort::Timeout)?
                .map_err(unexpected)?;
            let transaction = started.elapsed();
            committed(outcome, version)?;
            if transaction >= pool::TRANSACTION {
                return Err(unexpected(
                    "the application transaction passed its deadline",
                ));
            }
            beacons.raise(Phase::Finished).await?;
            evidence.check(
                "application first: the command stayed paused under its held fences until the operator's observer reported the fences held and the writer blocked, then committed inside its own transaction deadline",
                json!({"result": "committed", "record_version": 1, "work_version": version,
                       "held_under_fence_ms": held.as_millis() as u64,
                       "transaction_ms": transaction.as_millis() as u64,
                       "transaction_deadline_ms": pool::TRANSACTION.as_millis() as u64}),
            );
            beacons.await_peer(Phase::Committed, SETTLE).await?;
            let after = refused(
                commit(stores, epoch, &manifest.command(1, 1, version)).await,
                case,
                version,
            )?;
            beacons.raise(Phase::Verified).await?;
            evidence.check(
                "after the writer committed, a new command on the old premise is refused",
                json!({"result": after}),
            );
        }
        Order::WriterFirst => {
            beacons.await_peer(Phase::Holding, SETTLE).await?;
            beacons.raise(Phase::Entered).await?;
            let started = WallInstant::now();
            let outcome = timeout(pool::TRANSACTION, commit(stores, epoch, &main))
                .await
                .map_err(|_| Abort::Timeout)?;
            let waited = started.elapsed();
            // The result counts only once the operator says it committed,
            // which it does only after it observed this command waiting. A
            // peer that vanished stops the case here, whatever came back.
            beacons.await_peer(Phase::Committed, STEP).await?;
            let after = refused(outcome, case, version)?;
            beacons.raise(Phase::Finished).await?;
            evidence.check(
                "writer first: the command waited behind the writer's row lock, the writer committed during the wait, and the command's re-read after the wait refused it on current state (the operator's check names the statement that waited)",
                json!({"result": after, "transaction_ms": waited.as_millis() as u64,
                       "transaction_deadline_ms": pool::TRANSACTION.as_millis() as u64}),
            );
        }
    }
    beacons.await_peer(Phase::Restored, SETTLE).await?;
    // The restored premise: epochs and versions only move forward.
    let closing = match case.writer {
        Writer::Revocation => {
            match commit(stores, epoch, &manifest.command(2, 2, version)).await {
                Err(Error::Denied) => (),
                other => return Err(unexpected(("the old epoch revived", other))),
            }
            committed(
                commit(stores, epoch + 2, &manifest.command(2, 3, version)).await,
                version,
            )?;
            json!({"old_epoch": "denied", "epoch_advanced_by": 2, "result": "committed"})
        }
        Writer::Suspension => {
            committed(
                commit(stores, epoch, &manifest.command(2, 2, version)).await,
                version,
            )?;
            json!({"epoch_advanced_by": 0, "result": "committed"})
        }
        Writer::WorkVersion => {
            committed(
                commit(stores, epoch, &manifest.command(2, 2, version + 1)).await,
                version + 1,
            )?;
            json!({"work_version_advanced_by": 1, "result": "committed"})
        }
    };
    beacons.raise(Phase::Closed).await?;
    evidence.check(
        "after restoration the application commits on the advanced premise",
        closing,
    );
    Ok(())
}

async fn application(manifest: &Manifest, evidence: &mut Evidence) -> (Step, bool) {
    let directory = &manifest.directory;
    let settings = pool::Settings::fixture(
        directory.join("credentials.json"),
        directory.join("registry.json"),
        directory.join("ca.pem"),
        "localhost",
        manifest.port,
    );
    let hooks = settings.hooks.clone();
    let Ok(stores) = Stores::new(settings) else {
        return (Err(Abort::Refused), true);
    };
    let stores = Arc::new(stores);
    cold_start(&stores).await;
    let (step, mut clean) = match data_backends(&stores).await {
        Err(abort) => (Err(abort), true),
        Ok(data) => {
            evidence.keep("data_pids", json!(data));
            // The one workspace lease reserved for coordination.
            match Lease::acquire(&stores.workspace.inner).await {
                Err(_) => (Err(Abort::Refused), true),
                Ok(lease) => {
                    let (step, released) = match Beacons::open(lease.client(), manifest).await {
                        Err(abort) => (Err(abort), true),
                        Ok(mut beacons) => {
                            evidence.keep("coordination_pid", json!(beacons.watch.pid));
                            let step =
                                application_case(&stores, &hooks, &mut beacons, manifest, evidence)
                                    .await;
                            evidence.keep("peer_coordination_pid", json!(beacons.watch.peer));
                            let departed = step.is_err() || beacons.peer_departed(SETTLE).await;
                            (step, beacons.release().await && departed)
                        }
                    };
                    let reset = match lease.transaction_deadline() {
                        Ok(deadline) => lease.finish(false, deadline).await.is_ok(),
                        Err(_) => false,
                    };
                    (step, released && reset)
                }
            }
        }
    };
    // Every owned transport is gone before the actor answers.
    clean &= stores.close().await.is_ok() && pool::slots().0 == 0;
    (step, clean)
}

// --- operator actor -----------------------------------------------------------

/// One migration connection: `genui_migration` over verified TLS.
struct Channel {
    client: Arc<Client>,
    driver: JoinHandle<()>,
    pid: i32,
    /// As `pg_stat_ssl` reports this very backend.
    tls: bool,
}
impl Drop for Channel {
    fn drop(&mut self) {
        self.driver.abort();
    }
}
async fn channel(ca: &Path, port: u16) -> Step<Channel> {
    let mut bytes = Vec::new();
    std::fs::File::open(ca)
        .and_then(|file| file.take(1024 * 1024).read_to_end(&mut bytes))
        .map_err(|_| Abort::Refused)?;
    let mut roots = rustls::RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(&bytes) {
        roots
            .add(cert.map_err(|_| Abort::Refused)?)
            .map_err(|_| Abort::Refused)?;
    }
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
    .map_err(|_| Abort::Refused)?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let mut config = tokio_postgres::Config::new();
    config
        .host("localhost")
        .port(port)
        .dbname("genui")
        .user("genui_migration")
        .password("synthetic-migration")
        .ssl_mode(SslMode::Require)
        .connect_timeout(Duration::from_secs(5))
        // The operator package's bounds (admission_operator.connect).
        .options(
            r"-c search_path=pg_catalog,\ pg_temp -c statement_timeout=5000 -c lock_timeout=3000",
        )
        .application_name("genui-app080-operator-actor");
    let (client, connection) = config
        .connect(MakeRustlsConnect::new(tls))
        .await
        .map_err(lost)?;
    let driver = tokio::spawn(async move {
        let _ = connection.await;
    });
    let row = client
        .query_one(
            "SELECT session_user::text,current_user::text,current_database()::text,\
             (SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()),pg_backend_pid()",
            &[],
        )
        .await
        .map_err(lost)?;
    let identity: (String, String, String, bool) = (row.get(0), row.get(1), row.get(2), row.get(3));
    if identity
        != (
            "genui_migration".into(),
            "genui_migration".into(),
            "genui".into(),
            true,
        )
    {
        return Err(Abort::Refused);
    }
    Ok(Channel {
        client: Arc::new(client),
        driver,
        pid: row.get(4),
        tls: identity.3,
    })
}

type Sql<T = ()> = std::result::Result<T, tokio_postgres::Error>;

/// The operator channel: `genui_owner` under explicit organization scope.
async fn begin(client: &Client, read_only: bool) -> Sql {
    client
        .batch_execute(if read_only {
            "BEGIN READ ONLY; SET LOCAL ROLE genui_owner"
        } else {
            "BEGIN; SET LOCAL ROLE genui_owner"
        })
        .await?;
    client
        .query_one(
            "SELECT set_config('genui.organization_id',$1,true),set_config('genui.principal_id','',true),set_config('genui.membership_epoch','',true)",
            &[&ORG],
        )
        .await?;
    Ok(())
}
async fn rollback(client: &Client) -> bool {
    matches!(
        timeout(Duration::from_secs(1), client.batch_execute("ROLLBACK")).await,
        Ok(Ok(()))
    )
}
const ORGANIZATION_SHARE: &str =
    "SELECT 1 FROM genui.organizations WHERE organization_id=$1::text::uuid FOR SHARE";
const MEMBER_UPDATE: &str = "SELECT 1 FROM genui.memberships WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid FOR UPDATE";

/// The named mutation, uncommitted: organization, then member, then work.
/// Each one moves its epoch or version forward by one. `true`: one row.
async fn mutate(client: Arc<Client>, writer: Writer, work: String) -> Sql<bool> {
    let changed = match writer {
        Writer::Revocation => {
            client.execute(ORGANIZATION_SHARE, &[&ORG]).await?;
            client.execute(MEMBER_UPDATE, &[&ORG, &REVIEWER]).await?;
            client.execute("UPDATE genui.memberships SET status='revoked',membership_epoch=membership_epoch+1 WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid AND status='active'", &[&ORG, &REVIEWER]).await?
        }
        Writer::Suspension => {
            client.execute("SELECT 1 FROM genui.organizations WHERE organization_id=$1::text::uuid FOR UPDATE", &[&ORG]).await?;
            client.execute("UPDATE genui.organizations SET status='suspended' WHERE organization_id=$1::text::uuid AND status='active'", &[&ORG]).await?
        }
        Writer::WorkVersion => {
            client.execute(ORGANIZATION_SHARE, &[&ORG]).await?;
            client.execute("SELECT 1 FROM genui.saved_work WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid FOR UPDATE", &[&ORG, &SPEND_APP, &work]).await?;
            client.execute("UPDATE genui.saved_work SET version=version+1 WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid", &[&ORG, &SPEND_APP, &work]).await?
        }
    };
    Ok(changed == 1)
}
/// Fixture restoration in the same order. An epoch is advanced again, never
/// set back; a work version stays where the writer moved it.
async fn restore(client: &Client, writer: Writer) -> Sql<bool> {
    if writer == Writer::WorkVersion {
        return Ok(true);
    }
    begin(client, false).await?;
    let changed = match writer {
        Writer::Revocation => {
            client.execute(ORGANIZATION_SHARE, &[&ORG]).await?;
            client.execute(MEMBER_UPDATE, &[&ORG, &REVIEWER]).await?;
            client.execute("UPDATE genui.memberships SET status='active',membership_epoch=membership_epoch+1 WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid AND status='revoked'", &[&ORG, &REVIEWER]).await?
        }
        _ => {
            client.execute("SELECT 1 FROM genui.organizations WHERE organization_id=$1::text::uuid FOR UPDATE", &[&ORG]).await?;
            client.execute("UPDATE genui.organizations SET status='active' WHERE organization_id=$1::text::uuid AND status='suspended'", &[&ORG]).await?
        }
    };
    client.batch_execute("COMMIT").await?;
    Ok(changed == 1)
}

/// The current database facts a case is about.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Facts {
    organization: String,
    member: String,
    epoch: i64,
    work_version: i64,
}
impl Facts {
    fn json(&self) -> Value {
        json!({"organization": self.organization, "member": self.member,
               "membership_epoch": self.epoch, "work_version": self.work_version})
    }
}
const FACTS: &str =
    "SELECT o.status::text,m.status::text,m.membership_epoch::bigint,w.version::bigint \
    FROM genui.organizations o JOIN genui.memberships m ON m.organization_id=o.organization_id \
    JOIN genui.saved_work w ON w.organization_id=o.organization_id \
    WHERE o.organization_id=$1::text::uuid AND m.principal_id=$2::text::uuid \
    AND w.app_id=$3::text::uuid AND w.work_id=$4::text::uuid";
async fn read_facts(client: &Client, work: &str) -> Sql<Facts> {
    let row = client
        .query_one(FACTS, &[&ORG, &REVIEWER, &SPEND_APP, &work])
        .await?;
    Ok(Facts {
        organization: row.try_get(0)?,
        member: row.try_get(1)?,
        epoch: row.try_get(2)?,
        work_version: row.try_get(3)?,
    })
}
/// Through the operator channel, read only.
async fn facts(observer: &Client, work: &str) -> Step<Facts> {
    let read = async {
        begin(observer, true).await?;
        let facts = read_facts(observer, work).await?;
        observer.batch_execute("COMMIT").await?;
        Ok::<_, tokio_postgres::Error>(facts)
    }
    .await;
    if read.is_err() {
        rollback(observer).await;
    }
    read.map_err(lost)
}

/// A row the record command fences, in the operator channel's lock order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Fenced {
    Organization,
    Member,
    Work,
}
impl Fenced {
    const ALL: [Fenced; 3] = [Fenced::Organization, Fenced::Member, Fenced::Work];
    fn table(self) -> &'static str {
        match self {
            Self::Organization => "organizations",
            Self::Member => "memberships",
            Self::Work => "saved_work",
        }
    }
    /// The one row, without a locking clause.
    fn row(self) -> &'static str {
        match self {
            Self::Organization => "SELECT 1 FROM genui.organizations WHERE organization_id=$1::text::uuid",
            Self::Member => "SELECT 1 FROM genui.memberships WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid",
            Self::Work => "SELECT 1 FROM genui.saved_work WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid",
        }
    }
}

/// What one `NOWAIT` row-lock request met.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Probe {
    Taken,
    Refused,
}
impl Probe {
    /// One locked row, or SQLSTATE 55P03 (`lock_not_available`). Anything
    /// else is no answer.
    fn read(met: std::result::Result<usize, Option<&str>>) -> Option<Self> {
        match met {
            Ok(1) => Some(Self::Taken),
            Err(Some("55P03")) => Some(Self::Refused),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Taken => "taken",
            Self::Refused => "refused_55P03",
        }
    }
}

/// What another transaction holds on one row, read from two probes.
/// `FOR NO KEY UPDATE` conflicts with `FOR SHARE` and stronger and not with
/// `FOR KEY SHARE`; `FOR UPDATE` conflicts with every row lock. A fence is
/// `FOR SHARE`; a foreign-key check is `FOR KEY SHARE`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RowLock {
    Share,
    KeyShare,
    Free,
}
impl RowLock {
    fn read(no_key_update: Probe, update: Probe) -> Option<Self> {
        match (no_key_update, update) {
            (Probe::Refused, Probe::Refused) => Some(Self::Share),
            (Probe::Taken, Probe::Refused) => Some(Self::KeyShare),
            (Probe::Taken, Probe::Taken) => Some(Self::Free),
            // No row lock refuses the weaker request and grants the stronger.
            (Probe::Refused, Probe::Taken) => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Share => "for_share_or_stronger",
            Self::KeyShare => "for_key_share_only",
            Self::Free => "none",
        }
    }
}

const FENCES: &str = "application first, before the writer's mutation: what the observer's NOWAIT probes met on the three rows the command fences";

/// The fences themselves, read while the application's `Entered` beacon is
/// held and before the writer asks for anything. A row lock needs a
/// transaction id, so `others` (every other session of this database that
/// holds one) names who can hold them.
#[derive(Clone, Debug)]
struct Fences {
    rows: Vec<(Fenced, Probe, Probe)>,
    others: Vec<(i32, String)>,
    /// How long the probes kept the application paused.
    took: Duration,
}
impl Fences {
    /// The one data-role transaction that can hold the row locks.
    fn holder(&self) -> Option<i32> {
        match self.others.as_slice() {
            [(backend, role)] if role == "genui_data" => Some(*backend),
            _ => None,
        }
    }
    /// Every fenced row is locked `FOR SHARE` or stronger, by that one
    /// transaction.
    fn held(&self) -> bool {
        self.holder().is_some()
            && Fenced::ALL.iter().all(|fenced| {
                self.rows
                    .iter()
                    .filter(|(row, _, _)| row == fenced)
                    .map(|(_, no_key_update, update)| RowLock::read(*no_key_update, *update))
                    .eq([Some(RowLock::Share)])
            })
    }
    /// Without a backend identity.
    fn json(&self) -> Value {
        let rows: Vec<Value> = self
            .rows
            .iter()
            .map(|(row, no_key_update, update)| {
                json!({"row": format!("genui.{}", row.table()),
                       "for_no_key_update_nowait": no_key_update.name(),
                       "for_update_nowait": update.name(),
                       "another_transaction_holds":
                           RowLock::read(*no_key_update, *update).map(RowLock::name)})
            })
            .collect();
        let roles: Vec<&str> = self.others.iter().map(|(_, role)| role.as_str()).collect();
        json!({"rows": rows,
               "roles_of_the_other_sessions_holding_a_transaction_id": roles,
               "probes_ms": self.took.as_millis() as u64,
               "every_fence_held": self.held()})
    }
}
/// One probe in its own transaction of the operator channel, rolled back at
/// once: a lock it takes is gone before the next statement.
async fn probe(client: &Client, row: Fenced, work: &str, strength: &str) -> Step<Probe> {
    let sql = format!("{} FOR {strength} NOWAIT", row.row());
    let met = match begin(client, false).await {
        Err(error) => Err(lost(error)),
        Ok(()) => {
            let met = match row {
                Fenced::Organization => client.query(&sql, &[&ORG]).await,
                Fenced::Member => client.query(&sql, &[&ORG, &REVIEWER]).await,
                Fenced::Work => client.query(&sql, &[&ORG, &SPEND_APP, &work]).await,
            };
            Probe::read(match &met {
                Ok(rows) => Ok(rows.len()),
                Err(error) => Err(error.code().map(SqlState::code)),
            })
            .ok_or_else(|| {
                let met = met.as_ref().map(Vec::len).map_err(ToString::to_string);
                unexpected(("a fence probe gave no answer", row, met))
            })
        }
    };
    if !rollback(client).await {
        return Err(Abort::ConnectionLost);
    }
    met
}
const OTHERS: &str = "SELECT l.pid, a.usename::text FROM pg_locks l     JOIN pg_stat_activity a ON a.pid = l.pid     WHERE l.locktype = 'transactionid' AND l.granted AND a.usename IS NOT NULL     AND a.datname = current_database() AND l.pid <> ALL($1) ORDER BY l.pid";
async fn fences(observer: &Client, own: &[i32], work: &str) -> Step<Fences> {
    let started = WallInstant::now();
    let mut rows = Vec::new();
    for row in Fenced::ALL {
        let no_key_update = probe(observer, row, work, "NO KEY UPDATE").await?;
        let update = probe(observer, row, work, "UPDATE").await?;
        rows.push((row, no_key_update, update));
    }
    let others = observer
        .query(OTHERS, &[&own])
        .await
        .map_err(lost)?
        .iter()
        .map(|row| (row.get(0), row.get(1)))
        .collect();
    Ok(Fences {
        rows,
        others,
        took: started.elapsed(),
    })
}

/// The one backend of this database waiting on a heavyweight lock, as
/// `genui_migration` may see it: `pg_locks` and `pg_blocking_pids` only. Every
/// blocker must hold a granted lock on the very object waited for.
#[derive(Clone, Debug)]
struct Wait {
    pid: i32,
    role: String,
    locktype: String,
    relations: Vec<String>,
    blockers: Vec<i32>,
    holders: Vec<i32>,
    blocker_roles: Vec<String>,
    blocker_writes: Vec<String>,
    wait_event_visible: bool,
    /// The modes of the waiter's granted tuple locks: the row-lock strength
    /// it asked for.
    modes: Vec<String>,
}
const WAITS: &str = "SELECT w.pid, COALESCE(a.usename::text,''), w.locktype, \
    COALESCE((SELECT array_agg(DISTINCT t.relation::regclass::text ORDER BY t.relation::regclass::text) \
      FROM pg_locks t WHERE t.pid = w.pid AND t.locktype = 'tuple' AND t.granted), '{}'), \
    pg_blocking_pids(w.pid), \
    ARRAY(SELECT h.pid FROM pg_locks h WHERE h.granted AND h.pid <> w.pid \
      AND h.locktype = w.locktype \
      AND h.database IS NOT DISTINCT FROM w.database \
      AND h.relation IS NOT DISTINCT FROM w.relation \
      AND h.page IS NOT DISTINCT FROM w.page \
      AND h.tuple IS NOT DISTINCT FROM w.tuple \
      AND h.transactionid IS NOT DISTINCT FROM w.transactionid \
      AND h.virtualxid IS NOT DISTINCT FROM w.virtualxid \
      AND h.classid IS NOT DISTINCT FROM w.classid \
      AND h.objid IS NOT DISTINCT FROM w.objid \
      AND h.objsubid IS NOT DISTINCT FROM w.objsubid ORDER BY h.pid), \
    ARRAY(SELECT COALESCE(b.usename::text,'') FROM pg_stat_activity b \
      WHERE b.pid = ANY(pg_blocking_pids(w.pid)) ORDER BY b.pid), \
    COALESCE((SELECT array_agg(DISTINCT h.relation::regclass::text ORDER BY h.relation::regclass::text) \
      FROM pg_locks h JOIN pg_class c ON c.oid = h.relation \
      WHERE h.granted AND h.pid = ANY(pg_blocking_pids(w.pid)) \
      AND h.mode = 'RowExclusiveLock' AND c.relkind = 'r'), '{}'), \
    a.wait_event_type IS NOT NULL, \
    COALESCE((SELECT array_agg(DISTINCT t.mode ORDER BY t.mode) \
      FROM pg_locks t WHERE t.pid = w.pid AND t.locktype = 'tuple' AND t.granted), '{}') \
    FROM pg_locks w JOIN pg_stat_activity a ON a.pid = w.pid \
    WHERE NOT w.granted AND a.datname = current_database()";

impl Wait {
    fn names(list: &[String], table: &str) -> bool {
        list.iter()
            .any(|relation| relation == table || relation.ends_with(&format!(".{table}")))
    }
    /// The wait concerns `table`: the waiter holds its tuple lock, or, when
    /// PostgreSQL takes none, the blocker has written the table.
    fn concerns(&self, table: &str) -> bool {
        Self::names(&self.relations, table) || Self::names(&self.blocker_writes, table)
    }
    /// Every blocker holds a granted lock on the very object waited for.
    fn held(&self) -> bool {
        self.blockers.iter().all(|pid| self.holders.contains(pid))
    }
    /// The row-lock strength the waiter asked for: PostgreSQL takes the
    /// heavyweight tuple lock in a mode fixed by that strength before it
    /// waits for the row's locker.
    fn requests(&self) -> Option<&'static str> {
        match self.modes.as_slice() {
            [mode] => match mode.as_str() {
                "AccessShareLock" => Some("for_key_share"),
                "RowShareLock" => Some("for_share"),
                "ExclusiveLock" => Some("for_no_key_update"),
                "AccessExclusiveLock" => Some("for_update"),
                _ => None,
            },
            _ => None,
        }
    }
    /// The relationship the case expects, against the backends this actor
    /// knows: its own writer, the application's coordination backend and,
    /// application first, the transaction that held the fences (`fence`).
    fn expected(
        &self,
        case: Case,
        writer: i32,
        coordination: Option<i32>,
        fence: Option<i32>,
    ) -> bool {
        let data = "genui_data";
        self.held()
            && self.blockers.len() == 1
            && self.concerns(case.table())
            && self.requests() == Some(case.waits().0)
            && match case.order {
                Order::ApplicationFirst => {
                    self.pid == writer
                        && self.blocker_roles == [data]
                        && Some(self.blockers[0]) != coordination
                        && Some(self.blockers[0]) == fence
                }
                Order::WriterFirst => {
                    self.role == data && self.blockers == [writer] && Some(self.pid) != coordination
                }
            }
    }
    /// Without a backend identity.
    fn json(&self, case: Case, fence: Option<i32>) -> Value {
        let (waiter, blocker) = match case.order {
            Order::ApplicationFirst => ("the operator's writer", "the application's data backend"),
            Order::WriterFirst => ("the application's data backend", "the operator's writer"),
        };
        let mut document = json!({"waiter": waiter, "waiter_role": self.role, "blocker": blocker,
               "blocker_roles": self.blocker_roles, "locktype": self.locktype,
               "waiter_tuple_locks": self.relations, "waiter_tuple_lock_modes": self.modes,
               "waiter_requests": self.requests(), "the_statement_that_waited": case.waits().1,
               "blocker_writes": self.blocker_writes,
               "every_blocker_holds_the_waited_object": self.held(),
               "wait_event_visible_to_the_observer": self.wait_event_visible});
        if case.order == Order::ApplicationFirst {
            document["the_blocker_is_the_transaction_that_held_the_fences"] =
                json!(fence.is_some() && self.blockers.first().copied() == fence);
        }
        document
    }
}
const WAIT: &str = "the observer saw the real blocking relationship in pg_locks and pg_blocking_pids before the writer's commit";
/// Polls inside `within` for the single lock wait of this database. The peer
/// must stay armed throughout; `premature` ends a wait that can no longer
/// appear (the writer returned without ever being blocked).
async fn observe(
    observer: &Client,
    beacons: &mut Beacons<'_>,
    premature: &dyn Fn() -> bool,
    within: Duration,
) -> Step<Wait> {
    let end = WallInstant::now() + within;
    loop {
        beacons.seen(Phase::Armed).await?;
        let rows = observer.query(WAITS, &[]).await.map_err(lost)?;
        if rows.len() > 1 {
            return Err(unexpected("more than one lock waiter"));
        }
        if let Some(row) = rows.first() {
            let wait = Wait {
                pid: row.get(0),
                role: row.get(1),
                locktype: row.get(2),
                relations: row.get(3),
                blockers: row.get(4),
                holders: row.get(5),
                blocker_roles: row.get(6),
                blocker_writes: row.get(7),
                wait_event_visible: row.get(8),
                modes: row.get(9),
            };
            if !wait.blockers.is_empty() {
                return Ok(wait);
            }
        }
        if premature() {
            return Err(unexpected("the writer was never blocked"));
        }
        if WallInstant::now() >= end {
            return Err(Abort::Timeout);
        }
        tokio::time::sleep(POLL).await;
    }
}

async fn operator_case(
    observer: &Channel,
    writer: &Channel,
    beacons: &mut Beacons<'_>,
    manifest: &Manifest,
    evidence: &mut Evidence,
) -> Step {
    let case = manifest.case;
    let arming = WallInstant::now();
    beacons.await_peer(Phase::Armed, manifest.arm).await?;
    // The actor verifies the premise itself; the manifest grants nothing.
    let before = facts(&observer.client, &manifest.work).await?;
    let premise = Facts {
        organization: "active".into(),
        member: "active".into(),
        epoch: manifest.epoch,
        work_version: manifest.work_version,
    };
    if before != premise {
        return Err(Abort::Refused);
    }
    evidence.check(
        "both actors were running, armed and idle before the writer began; the operator holds two migration connections",
        json!({"armed_wait_ms": arming.elapsed().as_millis() as u64,
               "coordination_role": Actor::Operator.role(),
               "operator_connections": if observer.pid == writer.pid { 1 } else { 2 },
               "tls": observer.tls && writer.tls, "premise": before.json()}),
    );
    let mut fence = None;
    let wait = match case.order {
        Order::ApplicationFirst => {
            beacons.await_peer(Phase::Entered, SETTLE).await?;
            // The fences themselves, before the writer asks for anything: a
            // lock wait alone cannot tell them from the claim's foreign keys.
            let probed = fences(
                &observer.client,
                &[observer.pid, writer.pid],
                &manifest.work,
            )
            .await?;
            // The application is still where it raised `Entered`.
            if beacons.seen(Phase::Resumed).await? {
                return Err(Abort::UnexpectedPhase);
            }
            evidence.check(FENCES, probed.json());
            if !probed.held() {
                return Err(Abort::FenceNotHeld);
            }
            fence = probed.holder();
            begin(&writer.client, false).await.map_err(lost)?;
            let mut task = tokio::spawn(mutate(
                writer.client.clone(),
                case.writer,
                manifest.work.clone(),
            ));
            let observed = async {
                let wait = observe(&observer.client, beacons, &|| task.is_finished(), STEP).await?;
                if !wait.expected(case, writer.pid, beacons.watch.peer, fence) {
                    return Err(unexpected(&wait));
                }
                beacons.raise(Phase::Observed).await?;
                Ok(wait)
            }
            .await;
            let wait = match observed {
                Ok(wait) => wait,
                Err(abort) => {
                    task.abort();
                    return Err(abort);
                }
            };
            // The writer's lock arrives only when the application's
            // transaction ended. Whether it committed is the application's
            // `Finished` beacon: a vanished peer rolls the mutation back.
            match timeout(SETTLE, &mut task).await {
                Ok(Ok(Ok(true))) => (),
                Ok(other) => {
                    return Err(unexpected(
                        other
                            .map(|sql| sql.map_err(|e| e.to_string()))
                            .map_err(|e| e.to_string()),
                    ))
                }
                Err(_) => {
                    task.abort();
                    return Err(Abort::Timeout);
                }
            }
            beacons.await_peer(Phase::Finished, SETTLE).await?;
            writer.client.batch_execute("COMMIT").await.map_err(lost)?;
            beacons.raise(Phase::Committed).await?;
            beacons.await_peer(Phase::Verified, SETTLE).await?;
            wait
        }
        Order::WriterFirst => {
            begin(&writer.client, false).await.map_err(lost)?;
            match timeout(
                STEP,
                mutate(writer.client.clone(), case.writer, manifest.work.clone()),
            )
            .await
            {
                Ok(Ok(true)) => (),
                Ok(other) => return Err(unexpected(other.map_err(|e| e.to_string()))),
                Err(_) => return Err(Abort::Timeout),
            }
            beacons.raise(Phase::Holding).await?;
            beacons.await_peer(Phase::Entered, SETTLE).await?;
            // Inside the application's one-second lock wait.
            let wait = observe(&observer.client, beacons, &|| false, STEP).await?;
            if !wait.expected(case, writer.pid, beacons.watch.peer, None) {
                return Err(unexpected(&wait));
            }
            beacons.raise(Phase::Observed).await?;
            if manifest.fault == Some(Fault::StallAfterObserved) {
                tokio::time::sleep(ACTOR).await;
                return Err(Abort::Refused);
            }
            writer.client.batch_execute("COMMIT").await.map_err(lost)?;
            beacons.raise(Phase::Committed).await?;
            beacons.await_peer(Phase::Finished, SETTLE).await?;
            wait
        }
    };
    evidence.keep(
        "contended_pid",
        json!(match case.order {
            Order::ApplicationFirst => wait.blockers[0],
            Order::WriterFirst => wait.pid,
        }),
    );
    evidence.check(WAIT, wait.json(case, fence));
    let after = facts(&observer.client, &manifest.work).await?;
    let moved = match case.writer {
        Writer::Revocation => Facts {
            member: "revoked".into(),
            epoch: before.epoch + 1,
            ..before.clone()
        },
        Writer::Suspension => Facts {
            organization: "suspended".into(),
            ..before.clone()
        },
        Writer::WorkVersion => Facts {
            work_version: before.work_version + 1,
            ..before.clone()
        },
    };
    if after != moved {
        return Err(unexpected((&after, &moved)));
    }
    match restore(&writer.client, case.writer).await {
        Ok(true) => (),
        other => return Err(unexpected(other.map_err(|e| e.to_string()))),
    }
    let restored = facts(&observer.client, &manifest.work).await?;
    let forward = Facts {
        organization: "active".into(),
        member: "active".into(),
        epoch: before.epoch
            + if case.writer == Writer::Revocation {
                2
            } else {
                0
            },
        work_version: after.work_version,
    };
    if restored != forward
        || !(before.epoch <= after.epoch && after.epoch <= restored.epoch)
        || !(before.work_version <= after.work_version
            && after.work_version <= restored.work_version)
    {
        return Err(unexpected((&restored, &forward)));
    }
    beacons.raise(Phase::Restored).await?;
    evidence.check(
        "operator mutations advance epochs and versions and never reset them: before, after the writer, after restoration",
        json!({"before": before.json(), "after_writer": after.json(), "restored": restored.json()}),
    );
    beacons.await_peer(Phase::Closed, SETTLE).await
}

async fn operator_actor(manifest: &Manifest, evidence: &mut Evidence) -> (Step, bool) {
    let ca = manifest.directory.join("ca.pem");
    let (observer, writer) = match (
        channel(&ca, manifest.port).await,
        channel(&ca, manifest.port).await,
    ) {
        (Ok(observer), Ok(writer)) => (observer, writer),
        (Err(abort), _) | (_, Err(abort)) => return (Err(abort), true),
    };
    evidence.keep("observer_pid", json!(observer.pid));
    evidence.keep("writer_pid", json!(writer.pid));
    let (step, released) = match Beacons::open(&observer.client, manifest).await {
        Err(abort) => (Err(abort), true),
        Ok(mut beacons) => {
            let step = operator_case(&observer, &writer, &mut beacons, manifest, evidence).await;
            if step.is_err() {
                // Nothing of an unfinished case is committed.
                rollback(&writer.client).await;
            }
            evidence.keep("peer_coordination_pid", json!(beacons.watch.peer));
            (step, beacons.release().await)
        }
    };
    // Owned locks are gone before the transports close.
    let idle = observer
        .client
        .query_one(
            "SELECT count(*) FROM pg_locks WHERE pid = ANY($1) AND locktype IN ('advisory','transactionid','tuple')",
            &[&vec![observer.pid, writer.pid]],
        )
        .await
        .is_ok_and(|row| row.get::<_, i64>(0) == 0);
    (step, released && idle)
}

// --- process boundary ---------------------------------------------------------

/// Does nothing unless the parent campaign names a private manifest.
fn actor_entry(actor: Actor) -> std::result::Result<(), &'static str> {
    let Some(path) = std::env::var_os(MANIFEST) else {
        return Ok(());
    };
    let raw = std::fs::read(path).map_err(|_| "manifest unreadable")?;
    let manifest = Manifest::parse(&raw, actor).ok_or("manifest refused")?;
    let document = std::thread::Builder::new()
        .name(format!("app080-{}-actor", actor.name()))
        .stack_size(16 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(async {
                    let mut evidence = Evidence::default();
                    let acted = timeout(ACTOR, async {
                        match actor {
                            Actor::Application => application(&manifest, &mut evidence).await,
                            Actor::Operator => operator_actor(&manifest, &mut evidence).await,
                        }
                    })
                    .await;
                    // Past the actor deadline nothing proves cleanup.
                    let (step, clean) = acted.unwrap_or((Err(Abort::Timeout), false));
                    result(&manifest, step, clean, evidence)
                })
        })
        .unwrap()
        .join()
        .map_err(|_| "actor panicked")?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{RESULT}{document}").map_err(|_| "result not written")?;
    if document["passed"] == true {
        Ok(())
    } else {
        Err("race coordinator case refused")
    }
}
#[test]
#[ignore = "child process of the APP-080 race-coordinator campaign"]
fn application_actor_entry() -> std::result::Result<(), &'static str> {
    actor_entry(Actor::Application)
}
#[test]
#[ignore = "child process of the APP-080 race-coordinator campaign"]
fn operator_actor_entry() -> std::result::Result<(), &'static str> {
    actor_entry(Actor::Operator)
}

/// A started actor process with both of its pipes drained.
struct Running {
    child: Child,
    out: Option<std::thread::JoinHandle<String>>,
    err: Option<std::thread::JoinHandle<String>>,
}
/// A parent that panics while an actor lives ends and reaps it here, not at
/// the actor's own deadline. After `finish` the child is already reaped and
/// this signals nothing.
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
struct Exit {
    code: Option<i32>,
    result: Option<Value>,
    /// Both streams, for a failed campaign's local diagnosis only.
    output: String,
}
impl Running {
    fn start(directory: &Path, manifest: &Manifest) -> Self {
        let path = directory.join(format!(
            "actor-{}-{}.json",
            manifest.number,
            manifest.actor.name()
        ));
        let _ = std::fs::remove_file(&path);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut file| file.write_all(manifest.document().to_string().as_bytes()))
            .unwrap();
        let entry = match manifest.actor {
            Actor::Application => APPLICATION_ENTRY,
            Actor::Operator => OPERATOR_ENTRY,
        };
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                entry,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(MANIFEST, &path)
            .env_remove("RUST_BACKTRACE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        Self {
            child,
            out: Some(std::thread::spawn(move || {
                let mut text = String::new();
                let _ = out.read_to_string(&mut text);
                text
            })),
            err: Some(std::thread::spawn(move || {
                let mut text = String::new();
                let _ = err.read_to_string(&mut text);
                text
            })),
        }
    }
    fn kill(&mut self) {
        self.child.kill().unwrap();
    }
    async fn finish(mut self) -> Exit {
        let end = WallInstant::now() + ACTOR + Duration::from_secs(30);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            if WallInstant::now() >= end {
                let _ = self.child.kill();
                panic!("actor process deadline");
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let stdout = self.out.take().unwrap().join().unwrap();
        let lines: Vec<&str> = stdout
            .lines()
            // The harness prints the test's name in front of the first line.
            .filter_map(|line| line.split_once(RESULT).map(|(_, document)| document))
            .collect();
        assert!(lines.len() <= 1, "more than one result line");
        Exit {
            code: status.code(),
            result: lines
                .first()
                .map(|line| serde_json::from_str(line).unwrap()),
            output: format!("{}\n{stdout}", self.err.take().unwrap().join().unwrap()),
        }
    }
}

// --- the campaign -------------------------------------------------------------

struct Bench<'a> {
    fixture: &'a Fixture,
    run: Run,
    s05: &'a SpendReview,
    number: i32,
}
impl Bench<'_> {
    fn manifest(&self, actor: Actor, case: Case, premise: &Facts) -> Manifest {
        Manifest {
            actor,
            run: self.run.clone(),
            case,
            number: self.number,
            directory: self.fixture.directory.0.clone(),
            port: self.fixture.port,
            work: self.s05.work.clone(),
            publication: self.s05.publication.clone(),
            epoch: premise.epoch,
            work_version: premise.work_version,
            arm: ARM,
            fault: None,
        }
    }
    fn start(&self, manifest: &Manifest) -> Running {
        Running::start(&self.fixture.directory.0, manifest)
    }
    fn table(&self, case: Case) -> Table {
        Table {
            run: self.run.clone(),
            case,
            number: self.number,
            me: Actor::Application,
        }
    }
    /// As the superuser counts them.
    async fn facts(&self) -> Facts {
        let operator = self.fixture.operator().await;
        read_facts(&operator.client, &self.s05.work).await.unwrap()
    }
    /// The parent watches the database, never a clock, before it ends a peer.
    async fn until(&self, case: Case, actor: Actor, phase: Phase) {
        let operator = self.fixture.operator().await;
        let (_, key) = self.table(case).key(actor, phase);
        timeout(ARM + SETTLE, async {
            loop {
                let view = view(&operator.client, &self.run, self.number)
                    .await
                    .unwrap();
                if view.iter().any(|held| held.key == key) {
                    return;
                }
                tokio::time::sleep(POLL).await;
            }
        })
        .await
        .expect("the beacon the parent waits for");
    }
    /// No actor backend, advisory lock or lock wait is left in the database.
    async fn settled(&self) -> Value {
        let operator = self.fixture.operator().await;
        let end = WallInstant::now() + Duration::from_secs(10);
        loop {
            let row = operator
                .client
                .query_one(
                    "SELECT (SELECT count(*) FROM pg_stat_activity WHERE datname='genui' AND usename::text ~ '^genui_'), \
                     (SELECT count(*) FROM pg_locks WHERE locktype='advisory'), \
                     (SELECT count(*) FROM pg_locks l JOIN pg_stat_activity a USING (pid) WHERE NOT l.granted AND a.datname='genui')",
                    &[],
                )
                .await
                .unwrap();
            let left: [i64; 3] = [row.get(0), row.get(1), row.get(2)];
            if left == [0, 0, 0] {
                return json!({"actor_backends": 0, "advisory_locks": 0, "lock_waiters": 0});
            }
            assert!(WallInstant::now() < end, "left behind: {left:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    async fn tally(&self, record: u64) -> [i64; 3] {
        tally(self.fixture, &record_id(self.number as u64 * 16 + record)).await
    }
}
fn refusal(exit: &Exit, actor: Actor, code: &str) -> Value {
    let result = exit
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("{} actor gave no result: {}", actor.name(), exit.output));
    assert_eq!(
        (
            exit.code,
            result["passed"].as_bool(),
            result["aborted"].as_str(),
            result["cleanup"].as_bool()
        ),
        (Some(101), Some(false), Some(code), Some(true)),
        "{}: {result} {}",
        actor.name(),
        exit.output
    );
    public(result)
}
/// The one check of that name in an actor's result.
fn check<'a>(result: &'a Value, name: &str) -> &'a Value {
    let found: Vec<&Value> = result["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|check| check["name"] == name)
        .collect();
    assert_eq!(found.len(), 1, "{name}: {result}");
    &found[0]["observed"]
}
/// What the probes found another transaction holding on the organization,
/// the member and the work, in that order.
fn probed(result: &Value) -> (Vec<String>, bool) {
    let fences = check(result, FENCES);
    (
        fences["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                row["another_transaction_holds"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect(),
        fences["every_fence_held"].as_bool().unwrap(),
    )
}
fn passed(exit: &Exit, actor: Actor) -> &Value {
    let result = exit
        .result
        .as_ref()
        .unwrap_or_else(|| panic!("{} actor gave no result: {}", actor.name(), exit.output));
    assert_eq!(
        (
            exit.code,
            result["passed"].as_bool(),
            result["aborted"].as_str(),
            result["cleanup"].as_bool()
        ),
        (Some(0), Some(true), None, Some(true)),
        "{}: {result} {}",
        actor.name(),
        exit.output
    );
    result
}

#[test]
#[ignore = "requires local Docker, OpenSSL and the locked migration/contract Python environments"]
fn native_race_coordinator_campaign() {
    std::thread::Builder::new()
        .name("app080-race-coordinator".into())
        .stack_size(16 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .unwrap()
                .block_on(campaign());
        })
        .unwrap()
        .join()
        .unwrap();
}

async fn campaign() {
    let started = WallInstant::now();
    let fixture = Fixture::new();
    fixture.sql(
        "ALTER ROLE genui_migration PASSWORD 'synthetic-migration'",
        "genui",
    );
    for org in [ORG, OTHER] {
        let out = operator(&fixture, &["backfill", "--organization", org]);
        assert_eq!(out["sequence"]["organization_sequences"], "created");
    }
    let stores = Arc::new(Stores::new(fixture.settings()).unwrap());
    cold_start(&stores).await;
    let s05 = spend_review_s05(&fixture, &stores).await;
    for permission in ["discover", "run"] {
        grant(&fixture, REVIEWER, permission, &["--app", SPEND_APP]);
    }
    grant(&fixture, REVIEWER, "source_read", &["--source", EXPENSES]);
    grant(
        &fixture,
        REVIEWER,
        "record_write",
        &["--app", SPEND_APP, "--work", &s05.work],
    );
    // The parent holds no application transport while the actors run.
    stores.close().await.unwrap();
    drop(stores);
    let mut bench = Bench {
        fixture: &fixture,
        run: Run::fresh(),
        s05: &s05,
        number: 0,
    };
    bench.settled().await;

    // Both orders of the three writers, each by a fresh pair of processes.
    let mut cases = Vec::new();
    for case in Case::ALL {
        bench.number += 1;
        let before = bench.facts().await;
        let wall = WallInstant::now();
        let application = bench.start(&bench.manifest(Actor::Application, case, &before));
        let operator = bench.start(&bench.manifest(Actor::Operator, case, &before));
        let (application, operator) = (application.finish().await, operator.finish().await);
        // Both refusals, before the first one fails the campaign: the actor
        // that refused first names the cause.
        for (actor, exit) in [
            (Actor::Application, &application),
            (Actor::Operator, &operator),
        ] {
            let aborted = exit.result.as_ref().map(|result| &result["aborted"]);
            if aborted.is_none_or(|code| !code.is_null()) {
                let fences = exit.result.as_ref().and_then(|result| {
                    result["checks"]
                        .as_array()?
                        .iter()
                        .find(|check| check["name"] == FENCES)
                        .map(|check| check["observed"]["rows"].to_string())
                });
                println!(
                    "APP080 refused: {} {} {aborted:?} {}",
                    case.name(),
                    actor.name(),
                    fences.unwrap_or_default()
                );
            }
        }
        let (app, op) = (
            passed(&application, Actor::Application),
            passed(&operator, Actor::Operator),
        );
        // Backend identities stay here: the report carries the comparisons.
        let pid = |value: &Value| value.as_i64().expect("a backend identity");
        let data: Vec<i64> = app["private"]["data_pids"]
            .as_array()
            .unwrap()
            .iter()
            .map(pid)
            .collect();
        let coordination = pid(&app["private"]["coordination_pid"]);
        let (observer, writer, contended) = (
            pid(&op["private"]["observer_pid"]),
            pid(&op["private"]["writer_pid"]),
            pid(&op["private"]["contended_pid"]),
        );
        assert!(data.contains(&contended), "{case:?}");
        assert_eq!(pid(&op["private"]["peer_coordination_pid"]), coordination);
        assert_eq!(pid(&app["private"]["peer_coordination_pid"]), observer);
        let mut all = data.clone();
        all.extend([coordination, observer, writer]);
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 5, "{case:?}");
        // The lock wait is attributed, not assumed: application first the
        // fences were probed held before the writer began and the writer's
        // blocker is the transaction that held them; in both orders the
        // waiter asked for the strength the case names.
        let wait = check(op, WAIT);
        assert_eq!(wait["waiter_requests"], case.waits().0, "{case:?}");
        assert_eq!(wait["every_blocker_holds_the_waited_object"], true);
        let fenced = op["checks"]
            .as_array()
            .unwrap()
            .iter()
            .any(|check| check["name"] == FENCES);
        assert_eq!(fenced, case.order == Order::ApplicationFirst, "{case:?}");
        if fenced {
            assert_eq!(
                probed(op),
                (vec!["for_share_or_stronger".to_owned(); 3], true),
                "{case:?}"
            );
            assert_eq!(
                wait["the_blocker_is_the_transaction_that_held_the_fences"], true,
                "{case:?}"
            );
        }
        // The database itself, as the superuser reads it.
        let after = bench.facts().await;
        let expected = Facts {
            epoch: before.epoch
                + if case.writer == Writer::Revocation {
                    2
                } else {
                    0
                },
            work_version: before.work_version
                + if case.writer == Writer::WorkVersion {
                    1
                } else {
                    0
                },
            ..before.clone()
        };
        assert_eq!(after, expected, "{case:?}");
        let tallies = [
            bench.tally(0).await,
            bench.tally(1).await,
            bench.tally(2).await,
        ];
        let first = match case.order {
            Order::ApplicationFirst => [1, 1, 1],
            Order::WriterFirst => [0, 0, 0],
        };
        assert_eq!(tallies, [first, [0, 0, 0], [1, 1, 1]], "{case:?}");
        let left = bench.settled().await;
        println!("APP080 case: {}", case.name());
        cases.push(json!({
            "case": case.name(),
            "number": bench.number,
            "elapsed_ms": wall.elapsed().as_millis() as u64,
            "application": public(app),
            "operator": public(op),
            "backend_identities": {
                "the_contended_backend_is_one_of_the_applications_data_backends": true,
                "each_actor_named_the_others_coordination_backend": true,
                "five_distinct_backends": true,
            },
            "database": {"before": before.json(), "after": after.json(),
                          "record_revisions_outcomes_events": tallies},
            "left_behind": left,
        }));
    }

    // Peer loss: the parent ends one actor at an observed beacon.
    let mut faults = Vec::new();
    for (case, lost_actor, fault) in [
        (Case::ALL[0], Actor::Application, Fault::StallAfterEntered),
        (Case::ALL[1], Actor::Operator, Fault::StallAfterObserved),
    ] {
        bench.number += 1;
        let before = bench.facts().await;
        let mut manifests = [
            bench.manifest(Actor::Application, case, &before),
            bench.manifest(Actor::Operator, case, &before),
        ];
        manifests[lost_actor.code() as usize].fault = Some(fault);
        let mut application = bench.start(&manifests[0]);
        let mut operator = bench.start(&manifests[1]);
        // The writer and the application are in their lock relationship.
        bench.until(case, Actor::Operator, Phase::Observed).await;
        let survivor = match lost_actor {
            Actor::Application => {
                application.kill();
                assert!(application.finish().await.result.is_none());
                refusal(&operator.finish().await, Actor::Operator, "beacon_lost")
            }
            Actor::Operator => {
                operator.kill();
                assert!(operator.finish().await.result.is_none());
                refusal(
                    &application.finish().await,
                    Actor::Application,
                    "beacon_lost",
                )
            }
        };
        // The writer's mutation of the unfinished case is never committed.
        assert_eq!(bench.facts().await, before, "{case:?}");
        let left = bench.settled().await;
        // The application's own record: lost under its fence, it wrote
        // nothing. When the operator is lost the dead writer's lock is
        // released, the command's authority is still current and its record
        // commits; the surviving actor refuses the case all the same.
        let record = bench.tally(0).await;
        let committed = match lost_actor {
            Actor::Application => [0, 0, 0],
            Actor::Operator => [1, 1, 1],
        };
        assert_eq!(record, committed, "{case:?}");
        println!("APP080 peer loss: {}", lost_actor.name());
        faults.push(json!({
            "fault": format!("{}_lost", lost_actor.name()),
            "injected": format!("the parent ended the {} actor (SIGKILL) once the operator's Observed beacon was held; the actor was told to stop there ({})", lost_actor.name(), fault.name()),
            "case": case.name(),
            "number": bench.number,
            "survivor": survivor,
            "organization_member_and_work_unchanged": before.json(),
            "the_applications_record_committed": record == [1, 1, 1],
            "main_record_revisions_outcomes_events": record,
            "left_behind": left,
        }));
    }

    // The planted fault a lock wait alone cannot see. The application pauses
    // after its claim and before its fences, and raises `Entered` as if it
    // were fenced. The claim's foreign keys hold FOR KEY SHARE on the member
    // and the work, which would block the writer's FOR UPDATE and read as
    // the expected wait. The operator is told nothing: its probes must find
    // no fence and it must refuse before its writer begins.
    {
        bench.number += 1;
        let case = Case::ALL[0];
        let before = bench.facts().await;
        let mut planted = bench.manifest(Actor::Application, case, &before);
        planted.fault = Some(Fault::PauseBeforeFences);
        let application = bench.start(&planted);
        let operator = bench.start(&bench.manifest(Actor::Operator, case, &before));
        let (application, operator) = (application.finish().await, operator.finish().await);
        let operator = refusal(&operator, Actor::Operator, "fence_not_held");
        let application = refusal(&application, Actor::Application, "beacon_lost");
        assert_eq!(
            probed(&operator),
            (
                vec![
                    "none".to_owned(),
                    "for_key_share_only".to_owned(),
                    "for_key_share_only".to_owned()
                ],
                false
            )
        );
        // The writer never began: no wait was observed and nothing moved.
        assert!(operator["checks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|check| check["name"] != WAIT));
        assert_eq!(bench.facts().await, before);
        let left = bench.settled().await;
        let record = bench.tally(0).await;
        assert_eq!(record, [0, 0, 0]);
        println!("APP080 planted fault: fences not held");
        faults.push(json!({
            "fault": "fences_not_held",
            "injected": format!("the application actor was told to pause after its claim and before its fences, and to raise Entered there ({}); the operator actor was told nothing", Fault::PauseBeforeFences.name()),
            "case": case.name(),
            "number": bench.number,
            "operator": operator,
            "application": application,
            "organization_member_and_work_unchanged": before.json(),
            "main_record_revisions_outcomes_events": record,
            "left_behind": left,
        }));
    }

    // One actor alone: no peer, a foreign owner of its own key, and a
    // foreign owner where its peer should be. No transaction ever begins.
    let before = bench.facts().await;
    let foreign = fixture.operator().await;
    for (name, holds, code) in [
        ("no_peer", None, "timeout"),
        ("own_key_already_owned", Some(false), "conflicting_owner"),
        (
            "peer_key_owned_by_another_role",
            Some(true),
            "unexpected_owner",
        ),
    ] {
        for actor in [Actor::Application, Actor::Operator] {
            bench.number += 1;
            let case = Case::ALL[0];
            if let Some(peer) = holds {
                let owner = if peer { actor.peer() } else { actor };
                let (class, key) = bench.table(case).key(owner, Phase::Armed);
                let taken: bool = foreign
                    .client
                    .query_one(
                        "SELECT pg_try_advisory_lock($1::int4,$2::int4)",
                        &[&class, &key],
                    )
                    .await
                    .unwrap()
                    .get(0);
                assert!(taken);
            }
            let mut manifest = bench.manifest(actor, case, &before);
            manifest.arm = Duration::from_millis(1500);
            let exit = bench.start(&manifest).finish().await;
            let alone = refusal(&exit, actor, code);
            foreign
                .client
                .batch_execute("SELECT pg_advisory_unlock_all()")
                .await
                .unwrap();
            assert_eq!(bench.facts().await, before);
            println!("APP080 alone: {name} ({})", actor.name());
            faults.push(json!({
                "fault": name,
                "actor": actor.name(),
                "number": bench.number,
                "result": alone,
                "database_unchanged": true,
                "left_behind": bench.settled().await,
            }));
        }
    }
    drop(foreign);

    let closing = bench.facts().await;
    assert_eq!(
        (closing.organization.as_str(), closing.member.as_str()),
        ("active", "active")
    );
    if let Some(path) = std::env::var_os("GENUI_RACE_COORDINATOR_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&json!({
            "schema_version": 1,
            "scope": "APP-080 box 1: two-process race coordinator on isolated local PostgreSQL with TLS",
            "managed_acceptance": false,
            "postgres_image": IMAGE,
            "server_version": fixture.server_version,
            "run": bench.run.uuid,
            "protocol": {
                "beacons": "session advisory locks, pg_try_advisory_lock(class, key): class from SHA-256 of the canonical run UUID (31 bits), key = case number << 8 | actor << 4 | phase",
                "observations": ["pg_locks", "pg_blocking_pids", "pg_stat_activity.usename"],
                "fence_probes": "application first, before the writer's mutation: SELECT ... FOR NO KEY UPDATE NOWAIT and FOR UPDATE NOWAIT on the organization, member and work rows, each in its own rolled-back transaction of the operator channel; 55P03 on FOR NO KEY UPDATE means FOR SHARE or stronger is held (a fence), 55P03 on FOR UPDATE alone means FOR KEY SHARE (a foreign-key check)",
                "application_actor": "production Stores; one reserved workspace lease for coordination; the record command on its own data lease",
                "operator_actor": "two genui_migration connections over verified TLS: writer and observer",
                "deadlines_ms": {"armed": ARM.as_millis() as u64, "inside_an_application_transaction": STEP.as_millis() as u64,
                                 "between_transactions": SETTLE.as_millis() as u64, "poll": POLL.as_millis() as u64,
                                 "application_transaction": pool::TRANSACTION.as_millis() as u64},
                "aborts": Abort::CODES,
            },
            "final_state": closing.json(),
            "cases": cases,
            "faults": faults,
            "elapsed_ms": started.elapsed().as_millis() as u64,
            "passed": true,
            "limits": [
                "Local Docker PostgreSQL with synthetic password authentication: not RDS, not IAM. This qualifies the coordinator and the code; it does not pass the managed race obligation (APP-080 boxes 2 to 5).",
                "Lock and beacon visibility is what genui_migration and genui_workspace see locally. The approved RDS roles' visibility is unproven until the managed window.",
                "Both actors are processes of one test executable on one host; the managed run uses two tasks with separate identities.",
                "The pause under the held fence is the test executable's record_lock checkpoint. Peer loss is an injected stop plus SIGKILL, named as such. The fences-not-held run pauses at the test executable's checkpoint after the claim, named as such.",
                "Writer first, a member or work change is met by the claim's foreign-key check, which comes before the fences: the observed wait is that check, and the refusal is the fence's re-read after the wait. Only a suspension is met by a fence there.",
                "The application operation is the S05 record command; organization suspension is fixture SQL in the operator channel's order, restored by fixture SQL.",
            ],
        })).unwrap()).unwrap();
    }
    println!(
        "APP080 race coordinator: {} cases, {} faults in {} ms",
        cases.len(),
        faults.len(),
        started.elapsed().as_millis()
    );
}

// --- protocol unit tests (no database) ----------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    const RUN: &str = "3f2b8c1e-7a4d-4e6f-9b0a-5c1d2e3f4a5b";

    fn table(case: Case, me: Actor) -> Table {
        Table {
            run: Run::parse(RUN).unwrap(),
            case,
            number: 7,
            me,
        }
    }
    fn held(table: &Table, actor: Actor, phase: Phase, pid: i32) -> Held {
        Held {
            key: table.key(actor, phase).1,
            pid,
            role: actor.role().into(),
        }
    }
    fn watch(raised: &[Phase]) -> Watch {
        Watch {
            pid: 10,
            raised: raised.to_vec(),
            peer: None,
            seen: 0,
        }
    }

    #[test]
    fn a_run_is_a_canonical_version_four_uuid_and_keys_are_bounded_and_distinct() {
        for refused in [
            "",
            "3F2B8C1E-7A4D-4E6F-9B0A-5C1D2E3F4A5B",
            "3f2b8c1e-7a4d-1e6f-9b0a-5c1d2e3f4a5b",
            "3f2b8c1e-7a4d-4e6f-cb0a-5c1d2e3f4a5b",
            "3f2b8c1e7a4d4e6f9b0a5c1d2e3f4a5b",
            "3f2b8c1e-7a4d-4e6f-9b0a-5c1d2e3f4a5b ",
        ] {
            assert!(Run::parse(refused).is_none(), "{refused}");
        }
        let run = Run::parse(RUN).unwrap();
        assert_eq!(run, Run::parse(RUN).unwrap());
        assert!(run.class >= 0);
        let other = Run::fresh();
        assert_ne!(other.uuid, run.uuid);
        assert!(Run::parse(&other.uuid).is_some() && other.class >= 0);
        let mut keys = std::collections::BTreeSet::new();
        for case in Case::ALL {
            for number in [1, 7, 255] {
                for actor in [Actor::Application, Actor::Operator] {
                    let table = Table {
                        run: run.clone(),
                        case,
                        number,
                        me: actor,
                    };
                    for phase in case.sequence(actor) {
                        let (class, key) = table.key(actor, *phase);
                        assert_eq!(class, run.class);
                        assert!((number << 8..(number + 1) << 8).contains(&key));
                        assert_eq!(table.decode(key), Some((actor, *phase)));
                        keys.insert((number, actor.code(), key));
                    }
                }
            }
        }
        // Per number: six application phases and five operator phases, and
        // the two actors never share a key.
        assert_eq!(keys.len(), 3 * (6 + 5));
    }

    #[test]
    fn every_case_has_one_name_and_a_fixed_rising_phase_order() {
        let mut names = std::collections::BTreeSet::new();
        for case in Case::ALL {
            assert_eq!(Case::parse(case.name()), Some(case));
            names.insert(case.name());
            for actor in [Actor::Application, Actor::Operator] {
                let sequence = case.sequence(actor);
                assert_eq!(sequence[0], Phase::Armed);
                assert!(sequence.windows(2).all(|pair| pair[0] < pair[1]));
            }
            // The operator commits only after it observed; the application
            // resumes under a held fence only in its own order.
            let operator = case.sequence(Actor::Operator);
            let at = |phase| operator.iter().position(|p| *p == phase).unwrap();
            assert!(at(Phase::Observed) < at(Phase::Committed));
            assert_eq!(
                case.sequence(Actor::Application).contains(&Phase::Resumed),
                case.order == Order::ApplicationFirst
            );
            assert_eq!(
                operator.contains(&Phase::Holding),
                case.order == Order::WriterFirst
            );
        }
        assert_eq!(names.len(), 6);
        assert!(Case::parse("revocation").is_none() && Case::parse("").is_none());
    }

    #[test]
    fn the_watch_reads_phases_and_refuses_loss_foreign_owners_and_skipped_phases() {
        let case = Case::ALL[1]; // revocation, writer first
        let t = table(case, Actor::Application);
        let (me, peer) = (Actor::Application, Actor::Operator);
        let mine = held(&t, me, Phase::Armed, 10);
        let mut w = watch(&[Phase::Armed]);
        // The peer is not there yet.
        assert_eq!(
            w.judge(&t, std::slice::from_ref(&mine), Phase::Armed),
            Ok(false)
        );
        // Armed, then its phases in order.
        let armed = held(&t, peer, Phase::Armed, 20);
        let holding = held(&t, peer, Phase::Holding, 20);
        assert_eq!(
            w.judge(&t, &[mine.clone(), armed.clone()], Phase::Armed),
            Ok(true)
        );
        assert_eq!(w.peer, Some(20));
        assert_eq!(
            w.judge(&t, &[mine.clone(), armed.clone()], Phase::Holding),
            Ok(false)
        );
        let view = [mine.clone(), armed.clone(), holding.clone()];
        assert_eq!(w.judge(&t, &view, Phase::Holding), Ok(true));
        // A phase that went back, and a peer that vanished, are lost beacons:
        // disappearance never reads as success.
        assert_eq!(
            w.clone()
                .judge(&t, &[mine.clone(), armed.clone()], Phase::Observed),
            Err(Abort::BeaconLost)
        );
        assert_eq!(
            w.clone()
                .judge(&t, std::slice::from_ref(&mine), Phase::Committed),
            Err(Abort::BeaconLost)
        );
        // This actor's own beacon gone (a reset session).
        assert_eq!(
            w.clone()
                .judge(&t, std::slice::from_ref(&armed), Phase::Armed),
            Err(Abort::BeaconLost)
        );
        // Another backend where the armed peer was, or beside it.
        let moved = held(&t, peer, Phase::Armed, 21);
        assert_eq!(
            w.clone().judge(&t, &[mine.clone(), moved], Phase::Armed),
            Err(Abort::UnexpectedOwner)
        );
        let beside = held(&t, peer, Phase::Holding, 22);
        assert_eq!(
            w.clone()
                .judge(&t, &[mine.clone(), armed.clone(), beside], Phase::Holding),
            Err(Abort::UnexpectedOwner)
        );
        // The peer's key held by a connection of another role.
        let mut wrong_role = armed.clone();
        wrong_role.role = "postgres".into();
        assert_eq!(
            watch(&[Phase::Armed]).judge(&t, &[mine.clone(), wrong_role], Phase::Armed),
            Err(Abort::UnexpectedOwner)
        );
        // A skipped phase, and a phase without `Armed`.
        let observed = held(&t, peer, Phase::Observed, 20);
        assert_eq!(
            w.clone().judge(
                &t,
                &[mine.clone(), armed.clone(), observed.clone()],
                Phase::Observed
            ),
            Err(Abort::UnexpectedPhase)
        );
        assert_eq!(
            watch(&[Phase::Armed]).judge(&t, &[mine.clone(), observed], Phase::Observed),
            Err(Abort::UnexpectedPhase)
        );
        // This actor's own key owned by someone else, before or after arming.
        let taken = held(&t, me, Phase::Armed, 99);
        assert_eq!(
            watch(&[]).judge(&t, std::slice::from_ref(&taken), Phase::Armed),
            Err(Abort::ConflictingOwner)
        );
        // A key of the case's range that belongs to no phase of this case.
        let stray = Held {
            key: t.number << 8 | 0x2f,
            pid: 30,
            role: "postgres".into(),
        };
        assert_eq!(
            w.clone()
                .judge(&t, &[mine.clone(), armed, stray], Phase::Armed),
            Err(Abort::ConflictingOwner)
        );
        // `Resumed` is not a phase of the writer-first order.
        let resumed = Held {
            key: t.number << 8 | Phase::Resumed as i32,
            pid: 10,
            role: me.role().into(),
        };
        assert_eq!(
            w.judge(&t, &[mine, resumed], Phase::Armed),
            Err(Abort::ConflictingOwner)
        );
    }

    #[test]
    fn a_manifest_is_closed_and_names_only_a_known_case() {
        let manifest = Manifest {
            actor: Actor::Operator,
            run: Run::parse(RUN).unwrap(),
            case: Case::ALL[4],
            number: 5,
            directory: PathBuf::from("/private/fixture"),
            port: 5432,
            work: record_id(1),
            publication: record_id(2),
            epoch: 3,
            work_version: 2,
            arm: ARM,
            fault: Some(Fault::StallAfterObserved),
        };
        let document = manifest.document();
        let parse = |value: &Value, actor| Manifest::parse(value.to_string().as_bytes(), actor);
        let parsed = parse(&document, Actor::Operator).unwrap();
        assert_eq!(parsed.document(), document);
        assert_eq!((parsed.case, parsed.fault), (manifest.case, manifest.fault));
        // The other actor's manifest is not this actor's.
        assert!(parse(&document, Actor::Application).is_none());
        let with = |key: &str, value: Value| {
            let mut changed = document.clone();
            changed[key] = value;
            changed
        };
        for refused in [
            with("sql", json!("SELECT 1")),
            with("role", json!("genui_owner")),
            with("case", json!("drop_everything")),
            with("fault", json!("skip_checks")),
            with("fault", json!("pause_before_fence")),
            with("run", json!("not-a-uuid")),
            with("number", json!(0)),
            with("number", json!(256)),
            with("port", json!(0)),
            with("epoch", json!(0)),
            with("work", json!("x' OR '1'='1")),
            with("directory", json!("relative/path")),
            with("arm_ms", json!(600_000)),
        ] {
            assert!(parse(&refused, Actor::Operator).is_none(), "{refused}");
        }
        let mut missing = document.clone();
        missing.as_object_mut().unwrap().remove("fault");
        assert!(parse(&missing, Actor::Operator).is_none());
        assert!(Manifest::parse(b"[]", Actor::Operator).is_none());
        // Records and keys of one case never collide with another's.
        let other = Manifest {
            number: 6,
            ..manifest.clone()
        };
        let (a, b) = (manifest.command(2, 3, 2), other.command(0, 0, 2));
        assert_ne!(a.record, b.record);
        assert_ne!(a.idempotency_key, b.idempotency_key);
        assert_eq!(a.idempotency_key.len(), 32);
    }

    #[test]
    fn a_published_result_carries_no_backend_identity() {
        let manifest = Manifest {
            actor: Actor::Application,
            run: Run::parse(RUN).unwrap(),
            case: Case::ALL[0],
            number: 1,
            directory: PathBuf::from("/private/fixture"),
            port: 5432,
            work: record_id(1),
            publication: record_id(2),
            epoch: 1,
            work_version: 1,
            arm: ARM,
            fault: None,
        };
        let mut evidence = Evidence::default();
        evidence.check("a check", json!({"result": "committed"}));
        evidence.keep("coordination_pid", json!(424_242));
        evidence.keep("data_pids", json!([515_151, 616_161]));
        let passed = result(&manifest, Ok(()), true, evidence);
        assert_eq!(
            (passed["passed"].clone(), passed["aborted"].clone()),
            (json!(true), Value::Null)
        );
        let text = public(&passed).to_string();
        for private in ["424242", "515151", "616161", "pid", "private"] {
            assert!(!text.contains(private), "{private}");
        }
        // A refusal, and a clean case with uncertain cleanup, never pass.
        let refused = result(&manifest, Err(Abort::BeaconLost), true, Evidence::default());
        assert_eq!(
            (refused["passed"].clone(), refused["aborted"].clone()),
            (json!(false), json!("beacon_lost"))
        );
        let unclean = result(&manifest, Ok(()), false, Evidence::default());
        assert_eq!(unclean["passed"], false);
    }

    #[test]
    fn every_abort_has_one_published_code() {
        use Abort::*;
        let all = [
            Timeout,
            BeaconLost,
            UnexpectedOwner,
            UnexpectedPhase,
            ConflictingOwner,
            ConnectionLost,
            UnexpectedResult,
            FenceNotHeld,
            Refused,
        ];
        assert_eq!(all.map(Abort::code), Abort::CODES);
        let distinct: std::collections::BTreeSet<_> = Abort::CODES.into_iter().collect();
        assert_eq!(distinct.len(), Abort::CODES.len());
    }

    #[test]
    fn a_fence_is_held_only_when_for_no_key_update_is_refused_on_every_row() {
        use Probe::{Refused, Taken};
        // A probe answers only with one locked row or 55P03.
        assert_eq!(Probe::read(Ok(1)), Some(Taken));
        assert_eq!(Probe::read(Err(Some("55P03"))), Some(Refused));
        for no_answer in [
            Ok(0),
            Ok(2),
            Err(None),
            Err(Some("57014")),
            Err(Some("42501")),
        ] {
            assert_eq!(Probe::read(no_answer), None);
        }
        // FOR SHARE refuses both requests; a foreign key's FOR KEY SHARE
        // refuses FOR UPDATE alone; no row lock does the reverse.
        assert_eq!(RowLock::read(Refused, Refused), Some(RowLock::Share));
        assert_eq!(RowLock::read(Taken, Refused), Some(RowLock::KeyShare));
        assert_eq!(RowLock::read(Taken, Taken), Some(RowLock::Free));
        assert_eq!(RowLock::read(Refused, Taken), None);

        let fences = |rows: [(Probe, Probe); 3], others: &[(i32, &str)]| Fences {
            rows: Fenced::ALL
                .into_iter()
                .zip(rows)
                .map(|(row, (no_key_update, update))| (row, no_key_update, update))
                .collect(),
            others: others
                .iter()
                .map(|(backend, role)| (*backend, (*role).to_owned()))
                .collect(),
            took: Duration::from_millis(9),
        };
        let data: &[(i32, &str)] = &[(41, "genui_data")];
        let held = fences([(Refused, Refused); 3], data);
        assert!(held.held());
        assert_eq!(held.holder(), Some(41));
        assert_eq!(held.json()["every_fence_held"], true);
        // The planted fault: after the claim, before the fences. The member
        // and the work carry the claim's foreign-key locks, which block a
        // FOR UPDATE and are no fence.
        let claim_only = fences([(Taken, Taken), (Taken, Refused), (Taken, Refused)], data);
        assert!(!claim_only.held());
        let document = claim_only.json();
        assert_eq!(document["every_fence_held"], false);
        let found: Vec<&str> = document["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["another_transaction_holds"].as_str().unwrap())
            .collect();
        assert_eq!(found, ["none", "for_key_share_only", "for_key_share_only"]);
        assert!(!document.to_string().contains("41"));
        // One missing fence is enough, whichever it is.
        for missing in 0..3 {
            let mut rows = [(Refused, Refused); 3];
            rows[missing] = (Taken, Refused);
            assert!(!fences(rows, data).held(), "{missing}");
        }
        // The locks need exactly one holder, and it is a data-role session.
        assert!(!fences([(Refused, Refused); 3], &[]).held());
        assert!(!fences([(Refused, Refused); 3], &[(41, "genui_workspace")]).held());
        assert!(!fences(
            [(Refused, Refused); 3],
            &[(41, "genui_data"), (42, "genui_data")]
        )
        .held());
        // A row probed twice or not at all, and an impossible pair.
        let mut twice = held.clone();
        twice.rows.push(twice.rows[1]);
        assert!(!twice.held());
        let mut short = held.clone();
        short.rows.pop();
        assert!(!short.held());
        assert!(!fences(
            [(Refused, Refused), (Refused, Taken), (Refused, Refused)],
            data
        )
        .held());
    }

    fn wait(case: Case) -> Wait {
        // The operator's writer is 30, the application's command 41, its
        // coordination backend 10.
        let (table, mode) = (format!("genui.{}", case.table()), case.waits().0);
        let mode = match mode {
            "for_key_share" => "AccessShareLock",
            "for_share" => "RowShareLock",
            _ => "AccessExclusiveLock",
        };
        match case.order {
            Order::ApplicationFirst => Wait {
                pid: 30,
                role: "genui_migration".into(),
                locktype: "transactionid".into(),
                relations: vec![table],
                blockers: vec![41],
                holders: vec![41],
                blocker_roles: vec!["genui_data".into()],
                blocker_writes: vec!["genui.command_claims".into()],
                wait_event_visible: true,
                modes: vec![mode.into()],
            },
            Order::WriterFirst => Wait {
                pid: 41,
                role: "genui_data".into(),
                locktype: "transactionid".into(),
                relations: vec![table.clone()],
                blockers: vec![30],
                holders: vec![30],
                blocker_roles: vec!["genui_migration".into()],
                blocker_writes: vec![table],
                wait_event_visible: false,
                modes: vec![mode.into()],
            },
        }
    }

    #[test]
    fn a_wait_is_expected_only_as_the_case_names_it() {
        for case in Case::ALL {
            let good = wait(case);
            // Application first the blocker must be the transaction whose
            // fences were probed; writer first there is none to name.
            let fence = (case.order == Order::ApplicationFirst).then_some(41);
            let expected = |wait: &Wait| wait.expected(case, 30, Some(10), fence);
            assert!(expected(&good), "{case:?}");
            assert!(good.concerns(case.table()));
            assert_eq!(good.requests(), Some(case.waits().0));
            let document = good.json(case, fence);
            assert_eq!(document["every_blocker_holds_the_waited_object"], true);
            assert!(!document.to_string().contains("41"));

            // Another table: neither the waiter's tuple lock nor a write of
            // the blocker names the case's row.
            let other = Case::ALL
                .into_iter()
                .find(|other| other.table() != case.table())
                .unwrap();
            let mut wrong = good.clone();
            wrong.relations = vec![format!("genui.{}", other.table())];
            wrong.blocker_writes = vec!["genui.command_claims".into()];
            assert!(
                !wrong.concerns(case.table()) && !expected(&wrong),
                "{case:?}"
            );
            // A name that only ends like the table is not the table.
            wrong.relations = vec![format!("genui.old_{}", case.table())];
            assert!(!wrong.concerns(case.table()));

            // Two blockers.
            let mut two = good.clone();
            two.blockers.push(77);
            two.holders.push(77);
            two.blocker_roles.push("genui_data".into());
            assert!(!expected(&two), "{case:?}");

            // A blocker that does not hold the waited object.
            let mut unheld = good.clone();
            unheld.holders.clear();
            assert!(!unheld.held() && !expected(&unheld), "{case:?}");
            assert_eq!(
                unheld.json(case, fence)["every_blocker_holds_the_waited_object"],
                false
            );

            // Another strength than the case's statement asks for, or none
            // that can be read.
            for modes in [
                vec![],
                vec!["ShareLock".to_owned()],
                vec!["AccessShareLock".to_owned(), "RowShareLock".to_owned()],
                vec![if case.waits().0 == "for_update" {
                    "RowShareLock".to_owned()
                } else {
                    "AccessExclusiveLock".to_owned()
                }],
            ] {
                let mut strength = good.clone();
                strength.modes = modes;
                assert!(!expected(&strength), "{case:?} {:?}", strength.modes);
            }

            match case.order {
                Order::ApplicationFirst => {
                    // Not this operator's writer waiting, a blocker of
                    // another role, the coordination backend as the
                    // blocker, and a blocker that did not hold the fences.
                    assert!(!good.expected(case, 31, Some(10), fence));
                    let mut role = good.clone();
                    role.blocker_roles = vec!["genui_workspace".into()];
                    assert!(!expected(&role));
                    assert!(!good.expected(case, 30, Some(41), fence));
                    assert!(!good.expected(case, 30, Some(10), Some(42)));
                    assert!(!good.expected(case, 30, Some(10), None));
                    assert_eq!(
                        good.json(case, None)
                            ["the_blocker_is_the_transaction_that_held_the_fences"],
                        false
                    );
                    assert_eq!(
                        document["the_blocker_is_the_transaction_that_held_the_fences"],
                        true
                    );
                }
                Order::WriterFirst => {
                    // Blocked by another backend than this writer, a waiter
                    // of another role, and the coordination backend waiting.
                    assert!(!good.expected(case, 31, Some(10), fence));
                    let mut role = good.clone();
                    role.role = "genui_workspace".into();
                    assert!(!expected(&role));
                    assert!(!good.expected(case, 30, Some(41), fence));
                    assert!(document
                        .get("the_blocker_is_the_transaction_that_held_the_fences")
                        .is_none());
                }
            }
            // The other order's relationship is never this case's.
            let reversed = wait(Case::new(
                case.writer,
                match case.order {
                    Order::ApplicationFirst => Order::WriterFirst,
                    Order::WriterFirst => Order::ApplicationFirst,
                },
            ));
            assert!(!expected(&reversed), "{case:?}");
        }
    }

    #[test]
    fn the_wait_inside_an_application_transaction_is_below_its_deadline() {
        assert!(STEP < pool::TRANSACTION);
        // The longest actor: armed, six waits between transactions, two
        // inside one, and five application transactions.
        assert!(ARM + SETTLE * 6 + STEP * 2 + pool::TRANSACTION * 5 < ACTOR);
    }
}
