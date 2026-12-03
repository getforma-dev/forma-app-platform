//! Composed readiness: the native database pools and the managed S3/KMS
//! probe must both succeed for the credential generation currently on disk.
//!
//! APP-233: the runtime supervisor rewrites the credential file every 240 s,
//! and a success counts only for the generation, digest and expiry it was
//! checked under. The background task therefore re-checks as soon as the file
//! changes (it looks every second, and `/health/ready` wakes it), not only on
//! its 15 s tick; and `/health/ready` ([`Readiness::answer`]) waits briefly for
//! that re-check instead of answering 503 while it runs. The binding is not
//! weakened: [`Readiness::ready`] stays false for a newer file until its own
//! check succeeded, and a generation whose check fails answers 503. A grace
//! period for the previous generation was rejected because it would report
//! ready for credentials nobody had checked.
use crate::config::{now, Config};
use serde::Deserialize;
use std::{
    future::Future,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{watch, Notify},
    time::Instant,
};

/// The background re-check of an unchanged file.
const TICK: Duration = Duration::from_secs(15);
/// How often the background task looks for a rewritten credential file.
const WATCH: Duration = Duration::from_secs(1);
/// How long `/health/ready` waits for the check of a file it has not seen
/// checked yet; below the balancer's 5 s health-check timeout and the 5 s
/// `http::HANDLER_DEADLINE`. Not safe for a Route 53 check: Route 53 wants
/// the status within 2 s of connecting, so moving the uptime probe back to
/// `/health/ready` needs this under 2 s (runbook 11.8 keeps it on
/// `/health/live`).
const ANSWER_WAIT: Duration = Duration::from_secs(3);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Probe {
    generation: String,
    file_sha256: String,
    expires_at: u64,
    checked_at: u64,
}
struct Success {
    generation: String,
    file_sha256: String,
    expires_at: u64,
    /// Tokio's clock (the same as `std`'s in production), so the 45 s
    /// freshness rule in [`Readiness::ready`] runs on paused test time.
    received: Instant,
}
/// How one check ended.
enum Outcome {
    Ready(Success),
    /// The check failed for the file with this digest (`None`: no readable
    /// credential file).
    Failed(Option<String>),
    /// The file changed while the check ran; it proves nothing, and the next
    /// check starts at once.
    Stale,
}
pub struct Readiness {
    path: PathBuf,
    stores: Option<Arc<crate::storage::Stores>>,
    success: Mutex<Option<Success>>,
    /// The digest of the file the last finished check concerned (`None`: no
    /// readable file, or no check finished yet). `/health/ready` waits on it.
    checked: watch::Sender<Option<Option<String>>>,
    /// The readiness the last finished check reported (not ready before any),
    /// for the transition log.
    last: Mutex<bool>,
    /// `/health/ready` saw a file its check has not reached yet.
    wake: Notify,
}
impl Readiness {
    fn new(path: PathBuf, stores: Option<Arc<crate::storage::Stores>>) -> Self {
        Self {
            path,
            stores,
            success: Mutex::new(None),
            checked: watch::channel(None).0,
            last: Mutex::new(false),
            wake: Notify::new(),
        }
    }

    /// Isolated real-database qualification only; absent from production builds.
    #[cfg(test)]
    pub(crate) fn isolated(path: PathBuf, stores: Arc<crate::storage::Stores>) -> Self {
        Self::new(path, Some(stores))
    }

    #[cfg(test)]
    pub(crate) async fn qualify_once(&self, helper: &PathBuf, python: &str) -> bool {
        let outcome = self.check(helper, python).await;
        self.finish(outcome);
        self.ready()
    }

    pub fn start(
        path: PathBuf,
        helper: PathBuf,
        python: String,
        stores: Option<Arc<crate::storage::Stores>>,
    ) -> Arc<Self> {
        Self::spawn(Self::new(path, stores), move |state: Arc<Self>| {
            let (helper, python) = (helper.clone(), python.clone());
            async move { state.check(&helper, &python).await }
        })
    }
    /// Runs `check` now, again at once after a stale check, whenever the
    /// credential file changes or `/health/ready` asks, and every [`TICK`].
    fn spawn<F, Fut>(state: Self, check: F) -> Arc<Self>
    where
        F: Fn(Arc<Self>) -> Fut + Send + 'static,
        Fut: Future<Output = Outcome> + Send + 'static,
    {
        let state = Arc::new(state);
        let background = state.clone();
        tokio::spawn(async move {
            loop {
                if background.finish(check(background.clone()).await) {
                    background.until_due().await;
                }
            }
        });
        state
    }
    /// Returns after [`TICK`], or as soon as the credential file is not the
    /// one last checked (seen every [`WATCH`], or when `/health/ready` wakes
    /// the task). A wake left over from a probe that met a check already
    /// repeated for the new file is ignored, so it costs no extra check.
    async fn until_due(&self) {
        let tick = tokio::time::sleep(TICK);
        tokio::pin!(tick);
        loop {
            tokio::select! {
                _ = &mut tick => return,
                _ = self.wake.notified() => {
                    if self.unchecked() {
                        return;
                    }
                }
                _ = tokio::time::sleep(WATCH) => {
                    if self.unchecked() {
                        return;
                    }
                }
            }
        }
    }
    /// The credential file is not the one the last finished check concerned.
    fn unchecked(&self) -> bool {
        Some(self.digest()) != *self.checked.borrow()
    }
    fn digest(&self) -> Option<String> {
        Config::load(&self.path)
            .ok()
            .map(|config| config.file_sha256)
    }
    /// Records a finished check; false when it was stale and must be repeated.
    ///
    /// APP-219 item 2: it logs only when readiness changes
    /// (`readiness.changed`, with `ready`), never per check: a check runs at
    /// least every 15 seconds. The process starts not ready, so a first
    /// failing check logs nothing and the first success logs once.
    fn finish(&self, outcome: Outcome) -> bool {
        let (success, digest) = match outcome {
            Outcome::Stale => return false,
            Outcome::Ready(success) => {
                let digest = Some(success.file_sha256.clone());
                (Some(success), digest)
            }
            Outcome::Failed(digest) => (None, digest),
        };
        let ready = success.is_some();
        *self.success.lock().unwrap() = success;
        self.checked.send_replace(Some(digest));
        let previous = std::mem::replace(&mut *self.last.lock().unwrap(), ready);
        // A readiness state, not a server fault: logged once per change
        // here, never per probe as `http.server_error`.
        if previous != ready {
            if ready {
                tracing::info!(event = "readiness.changed", ready, "the service is ready");
            } else {
                tracing::warn!(
                    event = "readiness.changed",
                    ready,
                    "the service is not ready"
                );
            }
        }
        true
    }
    async fn check(&self, helper: &PathBuf, python: &str) -> Outcome {
        let Ok(before) = Config::load(&self.path) else {
            return Outcome::Failed(None);
        };
        let Some(stores) = self.stores.as_ref() else {
            return Outcome::Failed(Some(before.file_sha256));
        };
        let started = now();
        let mut command = tokio::process::Command::new(python);
        command
            .arg(helper)
            .args(["probe", "--generation", &before.generation])
            .env("GENUI_RUNTIME_CONFIG_FILE", &self.path)
            .kill_on_drop(true);
        // Both real native database pools and the managed S3/KMS probe must
        // succeed for the same credential generation. Missing native storage
        // cannot inherit the older helper-only readiness result.
        let (native, managed) = tokio::join!(
            stores.readiness(),
            tokio::time::timeout(Duration::from_secs(25), command.output())
        );
        let probe = (|| {
            native.ok()?;
            let output = managed.ok()?.ok()?;
            if !output.status.success() || output.stdout.len() > 4096 {
                return None;
            }
            serde_json::from_slice::<Probe>(&output.stdout).ok()
        })();
        conclude(before, Config::load(&self.path), probe, started)
    }
    pub fn ready(&self) -> bool {
        let Ok(current) = Config::load(&self.path) else {
            return false;
        };
        let guard = self.success.lock().unwrap();
        guard.as_ref().is_some_and(|success| {
            success.generation == current.generation
                && success.file_sha256 == current.file_sha256
                && success.expires_at == current.expires_at
                && now() < success.expires_at
                && success.received.elapsed() < Duration::from_secs(45)
        })
    }
    /// `/health/ready`'s answer: [`Self::ready`], after waiting up to
    /// [`ANSWER_WAIT`] for the check of a credential file that no check has
    /// finished for yet (a refresh the background task is re-checking). A
    /// file whose check already failed answers at once.
    pub async fn answer(&self) -> bool {
        let mut checked = self.checked.subscribe();
        if self.ready() {
            return true;
        }
        let current = self.digest();
        if *checked.borrow() != Some(current.clone()) {
            self.wake.notify_one();
            let _ = tokio::time::timeout(
                ANSWER_WAIT,
                checked.wait_for(|digest| *digest == Some(current.clone())),
            )
            .await;
        }
        self.ready()
    }
}
/// A check's outcome from the file before and after it and the managed
/// probe's report (`None` when the native or managed probe failed).
fn conclude(
    before: Config,
    after: Result<Config, &'static str>,
    probe: Option<Probe>,
    started: u64,
) -> Outcome {
    let Ok(after) = after else {
        return Outcome::Failed(None);
    };
    if after.file_sha256 != before.file_sha256 {
        return Outcome::Stale;
    }
    match probe {
        Some(probe) if valid_probe(&before, &after, &probe, started, now()) => {
            Outcome::Ready(Success {
                generation: after.generation,
                file_sha256: after.file_sha256,
                expires_at: after.expires_at,
                received: Instant::now(),
            })
        }
        _ => Outcome::Failed(Some(after.file_sha256)),
    }
}
fn valid_probe(before: &Config, after: &Config, probe: &Probe, started: u64, current: u64) -> bool {
    before.generation == after.generation
        && before.file_sha256 == after.file_sha256
        && probe.file_sha256 == after.file_sha256
        && before.expires_at == after.expires_at
        && probe.generation == after.generation
        && probe.expires_at == after.expires_at
        && probe.checked_at >= started
        && probe.checked_at <= current
        && current < after.expires_at
}
#[cfg(test)]
mod tests {
    use super::*;
    /// APP-219 item 2: the 15-second probe logs only on a change of its
    /// outcome, never per run: repeated failures from the start, repeated
    /// successes and repeated failures again log nothing; each flip logs one
    /// `readiness.changed` line.
    #[test]
    fn the_readiness_probe_logs_only_when_its_outcome_changes() {
        let lines = crate::config::logs::testing::Lines::default();
        // APP-233 (integrated): a check's outcome goes through `finish`; a
        // failure is `Outcome::Failed`, with or without a readable file.
        let readiness = Readiness::new(PathBuf::from("/nonexistent/readiness-test"), None);
        let success = || {
            Outcome::Ready(Success {
                generation: "g".into(),
                file_sha256: "f".into(),
                expires_at: 1,
                received: Instant::now(),
            })
        };
        let failure = |digest: Option<&str>| Outcome::Failed(digest.map(str::to_owned));
        tracing::subscriber::with_default(lines.subscriber(), || {
            for digest in [None, None, Some("f")] {
                assert!(readiness.finish(failure(digest)));
            }
            assert_eq!(lines.text(), "", "failures from the start log nothing");
            for _ in 0..4 {
                assert!(readiness.finish(success()));
            }
            for _ in 0..3 {
                assert!(readiness.finish(failure(Some("f"))));
            }
            // A stale check records nothing and logs nothing.
            assert!(!readiness.finish(Outcome::Stale));
            assert!(readiness.finish(success()));
        });
        let changes = lines.parsed();
        assert_eq!(changes.len(), 3, "{}", lines.text());
        assert!(changes
            .iter()
            .all(|line| line["event"] == "readiness.changed"));
        let seen: Vec<(bool, &str)> = changes
            .iter()
            .map(|line| {
                (
                    line["ready"].as_bool().unwrap(),
                    line["level"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(seen, [(true, "INFO"), (false, "WARN"), (true, "INFO")]);
    }
    #[test]
    fn late_or_other_generation_probe_cannot_extend_credentials() {
        let credential = |name: &str| crate::config::DatabaseCredential {
            username: format!("genui_{name}"),
            secret: serde_json::from_str("\"test-only\"").unwrap(),
            expires_at: 200,
        };
        let before = Config {
            generation: "first".into(),
            file_sha256: "fingerprint".into(),
            expires_at: 200,
            database_host: "synthetic.invalid".into(),
            database_name: "genui".into(),
            workspace: credential("workspace"),
            control: credential("control"),
            data: credential("data"),
            worker: credential("worker"),
        };
        let mut after = before.clone();
        let mut probe = Probe {
            generation: "first".into(),
            file_sha256: "fingerprint".into(),
            expires_at: 200,
            checked_at: 150,
        };
        assert!(valid_probe(&before, &after, &probe, 140, 160));
        assert!(!valid_probe(&before, &after, &probe, 140, 200));
        probe.expires_at = 900;
        assert!(!valid_probe(&before, &after, &probe, 140, 160));
        probe.expires_at = 200;
        after.generation = "second".into();
        assert!(!valid_probe(&before, &after, &probe, 140, 160));
    }

    /// A private credential directory with `credentials.json` rewritten the
    /// way the runtime supervisor does: a whole new file, renamed in place.
    struct Credentials(PathBuf);
    impl Credentials {
        fn new() -> Self {
            use std::os::unix::fs::PermissionsExt;
            let directory = std::env::temp_dir().join(format!(
                "genui-readiness-unit-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            std::fs::create_dir(&directory).unwrap();
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(directory)
        }
        fn file(&self) -> PathBuf {
            self.0.join("credentials.json")
        }
        /// Writes generation `n` (a new generation: new UUID, new tokens).
        fn refresh(&self, n: u32) {
            use std::os::unix::fs::PermissionsExt;
            let (issued, expires) = (now(), now() + 600);
            let role = |name: &str| {
                serde_json::json!({"username": format!("genui_{name}"),
                    "token": format!("unit-{name}-{n}"), "expires_at": expires})
            };
            let document = serde_json::json!({"schema_version": 1,
                "generation": format!("00000000-0000-4000-8000-{n:012}"),
                "issued_at": issued, "expires_at": expires,
                "database": {"host": "synthetic.invalid", "port": 5432, "name": "genui",
                    "roles": {"workspace": role("workspace"), "control": role("control"),
                        "data": role("data"), "worker": role("worker")}},
                "storage": {}});
            let next = self.0.join("next.json");
            std::fs::write(&next, serde_json::to_vec(&document).unwrap()).unwrap();
            std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o600)).unwrap();
            std::fs::rename(&next, self.file()).unwrap();
            Config::load(&self.file()).expect("a loadable synthetic generation");
        }
    }
    impl Drop for Credentials {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The real conclusion of a check, with the native and managed probes
    /// replaced: they take `PROBE` and succeed only for the generations in
    /// `working` (the same stores keep working across a refresh; a generation
    /// left out has credentials that really fail).
    const PROBE: Duration = Duration::from_millis(400);
    fn synthetic(path: PathBuf, working: Arc<Mutex<Vec<u32>>>) -> Arc<Readiness> {
        counted(path, working, Arc::default())
    }
    /// [`synthetic`], counting every check started in `checks`.
    fn counted(
        path: PathBuf,
        working: Arc<Mutex<Vec<u32>>>,
        checks: Arc<std::sync::atomic::AtomicUsize>,
    ) -> Arc<Readiness> {
        Readiness::spawn(Readiness::new(path, None), move |state: Arc<Readiness>| {
            let working = working.clone();
            checks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move {
                let Ok(before) = Config::load(&state.path) else {
                    return Outcome::Failed(None);
                };
                let started = now();
                tokio::time::sleep(PROBE).await;
                let works = working
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|n| before.generation.ends_with(&format!("{n:012}")));
                let probe = works.then(|| Probe {
                    generation: before.generation.clone(),
                    file_sha256: before.file_sha256.clone(),
                    expires_at: before.expires_at,
                    checked_at: now(),
                });
                conclude(before, Config::load(&state.path), probe, started)
            }
        })
    }

    /// APP-233: a credential refresh (new generation, same working stores)
    /// keeps `/health/ready` at 200: the background task re-checks within
    /// about a second of the rewrite, not on its 15 s tick, and a probe that
    /// arrives before that re-check finished waits for it instead of getting
    /// 503. The cached success itself stays bound to its generation.
    #[tokio::test(start_paused = true)]
    async fn a_credential_refresh_keeps_readiness_without_waiting_for_the_tick() {
        let credentials = Credentials::new();
        credentials.refresh(1);
        let working = Arc::new(Mutex::new(vec![1, 2, 3]));
        let readiness = synthetic(credentials.file(), working);
        assert!(readiness.answer().await, "the first check passes");

        // A probe right after the rewrite: the older success does not count
        // for the new generation, yet the answer waits for its re-check.
        credentials.refresh(2);
        assert!(!readiness.ready(), "a success never carries over");
        let asked = tokio::time::Instant::now();
        assert!(readiness.answer().await, "the probe sees the re-check pass");
        assert!(asked.elapsed() < ANSWER_WAIT, "{:?}", asked.elapsed());

        // With no probe at all, the background task notices the rewrite by
        // itself, long before the 15 s tick.
        credentials.refresh(3);
        let rewritten = tokio::time::Instant::now();
        while !readiness.ready() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(
            rewritten.elapsed() <= WATCH + PROBE + Duration::from_millis(200),
            "re-checked {:?} after the rewrite",
            rewritten.elapsed()
        );
        assert!(rewritten.elapsed() < TICK);
        // Ready from then on, every 100 ms for 60 s: longer than the 45 s a
        // success stays fresh, so this holds only because the unchanged file
        // is re-checked every TICK (the success's clock is paused too).
        for _ in 0..600 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(readiness.ready());
        }
    }

    /// APP-233: a refresh to a generation whose check fails still turns
    /// readiness false, as soon as that check has run (not on the 15 s
    /// tick), and keeps it false; the probe that meets the failed check is
    /// answered at once. A later working generation is ready again.
    #[tokio::test(start_paused = true)]
    async fn a_refresh_to_failing_credentials_still_turns_readiness_false() {
        let credentials = Credentials::new();
        credentials.refresh(1);
        let working = Arc::new(Mutex::new(vec![1, 3]));
        let readiness = synthetic(credentials.file(), working);
        assert!(readiness.answer().await);

        credentials.refresh(2);
        let asked = tokio::time::Instant::now();
        assert!(
            !readiness.answer().await,
            "the failing generation is not ready"
        );
        assert!(asked.elapsed() < ANSWER_WAIT, "{:?}", asked.elapsed());
        let asked = tokio::time::Instant::now();
        assert!(!readiness.answer().await);
        assert_eq!(
            asked.elapsed(),
            Duration::ZERO,
            "a failed check answers at once"
        );
        // No flap back to ready during the paused-time ticks that follow.
        for _ in 0..400 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(!readiness.ready(), "re-checks keep failing");
        }

        credentials.refresh(3);
        assert!(readiness.answer().await, "a working generation recovers");
    }

    /// APP-233 review: a probe that arrives while a check runs and the file
    /// rotates wakes the background task; that check comes back stale and is
    /// repeated for the new file at once, and the left-over wake must not
    /// start one more full check after it.
    #[tokio::test(start_paused = true)]
    async fn a_probe_during_a_rotation_costs_no_extra_check() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let credentials = Credentials::new();
        credentials.refresh(1);
        let checks = Arc::new(AtomicUsize::new(0));
        let working = Arc::new(Mutex::new(vec![1, 2, 3]));
        let readiness = counted(credentials.file(), working, checks.clone());
        assert!(readiness.answer().await, "check 1 (generation 1) passes");

        // The task sees the rewrite on its next look (about 1 s later) and
        // starts check 2; the file rotates again while that check runs and a
        // probe arrives then.
        credentials.refresh(2);
        tokio::time::sleep(WATCH + PROBE / 4).await;
        assert_eq!(checks.load(Ordering::SeqCst), 2, "check 2 is running");
        credentials.refresh(3);
        assert!(readiness.answer().await, "check 3 (generation 3) passes");

        // Check 2 was stale and check 3 repeated it; nothing more until TICK.
        tokio::time::sleep(TICK - Duration::from_secs(5)).await;
        assert!(readiness.ready());
        assert_eq!(checks.load(Ordering::SeqCst), 3, "no extra check");
    }
}
