//! Model usage campaign (release I, docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md
//! section 8; APP-222 part B, APP-238; migration 0027). Isolated test
//! executable only: local Docker, OpenSSL and the locked Python environments,
//! as the other storage campaigns.
//!
//! Every item is asserted on the database or on storage's own paths, through
//! the service's code (the `StoreLedger`, the model client's admission, the
//! allowance map, the limiter, the agent-token mint, sign-out everywhere):
//!
//! 1. **The ledger through the service.** A call admitted by the model
//!    client (`Anthropic` over `composer::ledger::StoreLedger`) is one row
//!    on the organization's day and one on the member's, under the call's
//!    source and model; its tokens land on both rows. After `set-allowance
//!    ai_calls_per_member_per_day 3` the fourth call is refused, the route's
//!    429 body says `"scope":"member","allowance":3`, and nothing more is
//!    counted. The count survives a restart (a second store set on the same
//!    database judges the same member as used up) and a second store set
//!    shares the one allowance. A value of 0 refuses the first call; the
//!    organization cap refuses with its own scope; the deployment ceiling
//!    refuses with no number. A revoked member is `Inactive` and counts
//!    nothing. The peek reads the same judgement without counting.
//! 2. **The allowance map and the hourly windows.** `set-allowance
//!    member_writes_per_hour 2` reaches the service's map on its next load
//!    (`http::allowances::load_into`, the same function the 60-second task
//!    runs), and a limiter over that map refuses the third write; `--default`
//!    restores the constant at the next load. `agent_tokens_per_member 1`
//!    refuses the member's second live token at once (read inside the mint's
//!    transaction).
//! 3. **Sign-out everywhere (APP-238).** A single sign-out leaves the guest
//!    reading. Sign-out everywhere revokes every live share the member
//!    sponsors in the same transaction: the guest is refused, the workspace
//!    chain holds one `share.revoked` per share with the digest the share's
//!    own revocation writes, another sponsor's share still answers, a repeat
//!    adds no event, and every chain verifies. With `MAX_LIVE_SHARES` (100)
//!    live shares it completes inside the ordinary lease; the time is in the
//!    report.
use super::{
    definition_qualification::{request, request_as},
    qualification::Fixture,
    qualification_cases::{check, APP, ORG, PRINCIPAL, WORK},
    shared_access::MAX_LIVE_SHARES,
    shared_campaign::account,
    *,
};
use crate::composer::ledger::StoreLedger;
use crate::composer::model::{
    daily_limit_members, refusal_of, Admission, AdmitError, Anthropic, Caller, MemoryLedger,
    ModelRequest, Refusal, Scope, Source, UsageLedger,
};
use crate::http::allowances::{load_into, AllowanceKey, Allowances};
use crate::http::limits::{Deployment, Limiter};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Instant;

use super::admission_qualification::operator;

/// A second member of the seeded organization, and the member revoked to
/// prove the inactive answer.
const SECOND: &str = "00000000-0000-4000-8000-000000000e01";
const REVOKED: &str = "00000000-0000-4000-8000-000000000e02";
/// The member the property case drives through both ledgers.
const THIRD: &str = "00000000-0000-4000-8000-000000000e03";
/// tenant_seed's owner (the organization's owner since 0025).
const SEEDED_OWNER: &str = "00000000-0000-4000-8000-000000000f00";
const MODEL: &str = "claude-haiku-4-5-20251001";

#[test]
#[ignore = "requires local Docker, OpenSSL and the locked migration/contract Python environments"]
fn native_model_usage_campaign() {
    std::thread::Builder::new()
        .name("release-i-model-usage-campaign".into())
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

/// Operator-channel stand-in (as tenant_seed writes fixture authority): one
/// active member with a live entitlement.
fn admit_member(fixture: &Fixture, principal: &str) {
    let tail = &principal[principal.len() - 12..];
    fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); INSERT INTO genui.principals VALUES ('{ORG}','{principal}','app008-fixture-only','ten_{ORG}','usr_{principal}'); INSERT INTO genui.memberships(organization_id,principal_id,status,membership_epoch,role) VALUES ('{ORG}','{principal}','active',1,'member'); INSERT INTO genui.entitlements(organization_id,principal_id,entitlement_id,status,kind,starts_at,expires_at) VALUES ('{ORG}','{principal}','0000e000-0000-4000-8000-{tail}','active','member_invite',now()-interval '1 day',now()+interval '30 days'); COMMIT;"), "genui");
}
async fn scalar(fixture: &Fixture, sql: &str) -> i64 {
    let operator = fixture.operator().await;
    operator.client.query_one(sql, &[]).await.unwrap().get(0)
}
fn set_allowance(fixture: &Fixture, key: &str, value: Option<i64>) -> Value {
    let value = value.map(|v| v.to_string());
    let mut args = vec!["set-allowance", "--organization", ORG, "--key", key];
    match &value {
        Some(v) => args.extend(["--value", v.as_str()]),
        None => args.push("--default"),
    }
    operator(fixture, &args)
}
/// The wall clock (the route's answer reads the refusal of today).
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
}
fn caller(principal: &str) -> Caller {
    Caller::Member {
        organization: ORG.into(),
        principal: principal.into(),
    }
}
fn model_request(principal: &str) -> ModelRequest {
    ModelRequest {
        model: MODEL.into(),
        system: "s".into(),
        user: "u".into(),
        max_tokens: 10,
        budget: std::time::Duration::from_secs(20),
        caller: caller(principal),
        source: Source::Canvas,
    }
}
fn admission<'a>(principal: &'a str, deployment: u32) -> Admission<'a> {
    Admission {
        organization: ORG,
        principal,
        source: Source::Ask,
        model: MODEL,
        member_default: 80,
        organization_default: 1000,
        deployment_limit: deployment,
        now: 0,
    }
}
async fn member_calls(fixture: &Fixture, principal: &str) -> i64 {
    scalar(fixture, &format!("SELECT coalesce(sum(calls),0)::bigint FROM genui.model_usage_daily WHERE organization_id='{ORG}' AND principal_id='{principal}' AND day=(now() AT TIME ZONE 'UTC')::date")).await
}
async fn org_calls(fixture: &Fixture) -> i64 {
    scalar(fixture, &format!("SELECT coalesce(max(calls),0)::bigint FROM genui.model_usage_org_daily WHERE organization_id='{ORG}' AND day=(now() AT TIME ZONE 'UTC')::date")).await
}
async fn revoked_events(fixture: &Fixture) -> i64 {
    scalar(fixture, &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}' AND writer_role='workspace' AND kind='share.revoked'")).await
}

async fn campaign() {
    let fixture = Fixture::new();
    fixture.sql(
        "ALTER ROLE genui_migration PASSWORD 'synthetic-migration'",
        "genui",
    );
    operator(&fixture, &["backfill", "--organization", ORG]);
    admit_member(&fixture, SECOND);
    admit_member(&fixture, REVOKED);
    admit_member(&fixture, THIRD);
    let stores = Arc::new(Stores::new(fixture.settings()).unwrap());
    crate::storage::qualification::cold_start(&stores).await;
    let mut checks = Vec::new();

    // --- 1. the ledger through the service ----------------------------------------
    let ledger: Arc<dyn UsageLedger> = Arc::new(StoreLedger::new(stores.clone()));
    let client = Anthropic::test(
        "sk-ant-synthetic-test-key",
        "http://127.0.0.1:9/v1/messages",
    )
    .unwrap()
    .with_ledger(ledger.clone());
    let request_one = model_request(PRINCIPAL);
    client.admit_at(&request_one, now()).await.unwrap();
    assert_eq!(member_calls(&fixture, PRINCIPAL).await, 1);
    assert_eq!(org_calls(&fixture).await, 1);
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.model_usage_daily WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' AND source='canvas' AND model='{MODEL}'")).await,
        1
    );
    // Tokens land on both rows under the call's model.
    let today: String = {
        let operator = fixture.operator().await;
        operator
            .client
            .query_one("SELECT ((now() AT TIME ZONE 'UTC')::date)::text", &[])
            .await
            .unwrap()
            .get(0)
    };
    let mut canvas = admission(PRINCIPAL, 1000);
    canvas.source = Source::Canvas;
    assert!(ledger.record(&canvas, &today, 120, 30).await);
    assert_eq!(
        scalar(&fixture, &format!("SELECT input_tokens*1000+output_tokens FROM genui.model_usage_daily WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' AND source='canvas' AND model='{MODEL}' AND day=(now() AT TIME ZONE 'UTC')::date")).await,
        120_030
    );
    assert_eq!(
        scalar(&fixture, &format!("SELECT input_tokens*1000+output_tokens FROM genui.model_usage_org_daily WHERE organization_id='{ORG}' AND day=(now() AT TIME ZONE 'UTC')::date")).await,
        120_030
    );
    // A record for a model the member has no row under writes nothing.
    let mut other_model = canvas;
    other_model.model = "claude-sonnet-4-6";
    assert!(!ledger.record(&other_model, &today, 1, 1).await);
    check(
        &mut checks,
        "a call admitted by the model client over the StoreLedger is one row on the organization's day and one on the member's, under its source and model; its tokens land on both rows; a record that names no admitted row writes nothing",
    );

    let set = set_allowance(&fixture, "ai_calls_per_member_per_day", Some(3));
    assert_eq!(set["changed"], true);
    client.admit_at(&request_one, now()).await.unwrap();
    client.admit_at(&request_one, now()).await.unwrap();
    assert_eq!(member_calls(&fixture, PRINCIPAL).await, 3);
    assert!(client.admit_at(&request_one, now()).await.is_err());
    assert_eq!(
        member_calls(&fixture, PRINCIPAL).await,
        3,
        "a refusal counts nothing"
    );
    let refusal = refusal_of(&caller(PRINCIPAL)).expect("the ledger's refusal is remembered");
    assert_eq!(
        refusal,
        Refusal {
            scope: Scope::Member,
            allowance: Some(3)
        }
    );
    assert_eq!(
        daily_limit_members(refusal),
        json!({"scope":"member","allowance":3})
    );
    assert_eq!(
        ledger.peek(&admission(PRINCIPAL, 1000)).await,
        Some(refusal),
        "the peek reads the same judgement"
    );
    assert_eq!(
        member_calls(&fixture, PRINCIPAL).await,
        3,
        "the peek counts nothing"
    );
    // The second member of the same organization is judged on their own count.
    client
        .admit_at(&model_request(SECOND), now())
        .await
        .unwrap();
    check(
        &mut checks,
        "after set-allowance ai_calls_per_member_per_day 3 the member's fourth call is refused with the body {scope: member, allowance: 3}; nothing more is counted; the peek gives the same answer and counts nothing; another member still calls",
    );

    // A restart: a fresh store set on the same database judges the same count.
    let restarted = Arc::new(Stores::new(fixture.settings()).unwrap());
    crate::storage::qualification::cold_start(&restarted).await;
    let second_ledger = StoreLedger::new(restarted.clone());
    assert_eq!(
        second_ledger.admit(&admission(PRINCIPAL, 1000)).await,
        Err(AdmitError::Refused(Refusal {
            scope: Scope::Member,
            allowance: Some(3)
        }))
    );
    // Two store sets share one allowance: the second member's calls on either count once each.
    second_ledger.admit(&admission(SECOND, 1000)).await.unwrap();
    ledger.admit(&admission(SECOND, 1000)).await.unwrap();
    assert!(second_ledger.admit(&admission(SECOND, 1000)).await.is_err());
    assert_eq!(member_calls(&fixture, SECOND).await, 3);
    check(
        &mut checks,
        "the count survives a restart (a new store set refuses the used-up member) and two store sets on one database share the one allowance",
    );

    // The organization cap, the deployment ceiling and a zero allowance.
    set_allowance(&fixture, "ai_calls_per_member_per_day", None);
    let used = org_calls(&fixture).await;
    set_allowance(&fixture, "ai_calls_per_day", Some(used));
    assert_eq!(
        ledger.admit(&admission(PRINCIPAL, 1000)).await,
        Err(AdmitError::Refused(Refusal {
            scope: Scope::Organization,
            allowance: Some(u64::try_from(used).unwrap())
        }))
    );
    set_allowance(&fixture, "ai_calls_per_day", None);
    let deployment = scalar(&fixture, "SELECT calls FROM genui_private.model_usage_deployment_daily WHERE day=(now() AT TIME ZONE 'UTC')::date").await;
    assert_eq!(
        ledger
            .admit(&admission(PRINCIPAL, u32::try_from(deployment).unwrap()))
            .await,
        Err(AdmitError::Refused(Refusal {
            scope: Scope::Deployment,
            allowance: None
        }))
    );
    set_allowance(&fixture, "ai_calls_per_member_per_day", Some(0));
    assert_eq!(
        ledger.admit(&admission(SECOND, 1000)).await,
        Err(AdmitError::Refused(Refusal {
            scope: Scope::Member,
            allowance: Some(0)
        }))
    );
    set_allowance(&fixture, "ai_calls_per_member_per_day", None);
    assert_eq!(
        org_calls(&fixture).await,
        used,
        "no refusal counted anything"
    );
    check(
        &mut checks,
        "the organization's cap refuses with scope organization and its number, the deployment ceiling with no number, an allowance of 0 refuses the first call; none of them counts",
    );

    fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); UPDATE genui.memberships SET status='revoked' WHERE organization_id='{ORG}' AND principal_id='{REVOKED}'; COMMIT;"), "genui");
    assert_eq!(
        ledger.admit(&admission(REVOKED, 1000)).await,
        Err(AdmitError::Inactive)
    );
    assert_eq!(member_calls(&fixture, REVOKED).await, 0);
    check(
        &mut checks,
        "a revoked member's call is Inactive (the route's denial, not a 429) and counts nothing",
    );

    // The property case (design section 8): one pseudo-random sequence of calls
    // and records, from several sources, through the in-memory model and through
    // the definer, gives the same outcomes, the same member thresholds and the
    // same member tokens.
    set_allowance(&fixture, "ai_calls_per_member_per_day", Some(5));
    let memory = MemoryLedger::new(Some(5), None);
    let mut seed: u64 = 0x5eed_0027;
    let sources = [Source::Canvas, Source::Ask, Source::Mcp, Source::Slack];
    let mut outcomes = Vec::new();
    for _ in 0..12 {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let mut call = admission(THIRD, 1000);
        call.source = sources[usize::try_from(seed >> 62).unwrap()];
        let tokens = (seed >> 40) % 500;
        let durable = ledger.admit(&call).await;
        let modelled = memory.admit_now(&call);
        match (&durable, &modelled) {
            (Ok(d), Ok(m)) => {
                assert_eq!((d.member_limit, &d.member), (m.member_limit, &m.member));
                assert!(ledger.record(&call, &d.day, tokens, tokens / 2).await);
                assert!(memory.record(&call, &m.day, tokens, tokens / 2).await);
            }
            (Err(d), Err(m)) => assert_eq!(d, m),
            _ => panic!("the definer and the model disagree: {durable:?} vs {modelled:?}"),
        }
        outcomes.push(durable.is_ok());
    }
    assert_eq!(outcomes.iter().filter(|ok| **ok).count(), 5);
    assert_eq!(
        u64::try_from(member_calls(&fixture, THIRD).await).unwrap(),
        memory.member_calls(ORG, THIRD)
    );
    let (input, output) = memory.member_tokens(ORG, THIRD);
    assert_eq!(
        scalar(&fixture, &format!("SELECT coalesce(sum(input_tokens),0)::bigint*1000000+coalesce(sum(output_tokens),0)::bigint FROM genui.model_usage_daily WHERE organization_id='{ORG}' AND principal_id='{THIRD}'")).await,
        i64::try_from(input * 1_000_000 + output).unwrap()
    );
    set_allowance(&fixture, "ai_calls_per_member_per_day", None);
    check(
        &mut checks,
        "one pseudo-random sequence of twelve calls from four sources against an allowance of 5 gives the same outcomes, member thresholds and member tokens through the definer as through the in-memory model",
    );

    // The /admin read (design section 5.4, its storage half): under the OrgAdmin
    // fence, the organization's total of the day equals the ledger's row, the
    // per-member counts name the members who called, every active member's
    // access end is listed; a member who does not administer gets Denied.
    let owner = request_as(&stores, ORG, SEEDED_OWNER, 1, OrgRole::Owner);
    let names = AllowanceKey::names();
    let usage = stores
        .workspace
        .org_admin_usage(&owner, &names)
        .await
        .unwrap();
    assert_eq!(usage.calls, org_calls(&fixture).await);
    assert!(usage
        .by_member
        .iter()
        .any(|(p, n)| p == PRINCIPAL && *n == 3));
    assert!(usage.by_source.iter().any(|(s, _)| s == "canvas"));
    assert_eq!(usage.allowances.len(), names.len());
    assert!(
        usage.allowances.iter().all(|(_, v)| v.is_none()),
        "no row is left set"
    );
    assert!(usage
        .memberships
        .iter()
        .any(|m| m.principal == THIRD && !m.ended));
    assert!(matches!(
        stores
            .workspace
            .org_admin_usage(&request(&stores, ORG, SECOND, 1), &names)
            .await,
        Err(Error::Denied)
    ));
    check(
        &mut checks,
        "the /admin usage read under the OrgAdmin fence: the day's total equals the ledger's organization row, per-member and per-source counts, the allowance rows and every active member's access end; a member who does not administer is Denied",
    );

    // --- 2. the allowance map and the hourly windows ---------------------------------
    let map = Arc::new(Allowances::default());
    assert!(load_into(&stores, &map).await);
    assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), None);
    set_allowance(&fixture, "member_writes_per_hour", Some(2));
    let limits = Limiter::with_allowances(Deployment::DEFAULT, map.clone());
    assert!(limits.admit_member_write(ORG, PRINCIPAL).is_ok());
    assert!(load_into(&stores, &map).await);
    assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), Some(2));
    assert!(limits.admit_member_write(ORG, PRINCIPAL).is_ok());
    assert!(
        limits.admit_member_write(ORG, PRINCIPAL).is_err(),
        "the lowered window refuses the third write after the next load"
    );
    set_allowance(&fixture, "member_writes_per_hour", None);
    assert!(load_into(&stores, &map).await);
    assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), None);
    assert!(limits.admit_member_write(ORG, PRINCIPAL).is_ok());
    check(
        &mut checks,
        "set-allowance member_writes_per_hour 2 reaches the service's map on its next load and the limiter refuses the third write; --default restores the constant at the next load",
    );

    set_allowance(&fixture, "agent_tokens_per_member", Some(1));
    let second = request(&stores, ORG, SECOND, 1);
    stores
        .workspace
        .mint_agent_token(&second, "first")
        .await
        .unwrap();
    assert!(
        stores
            .workspace
            .mint_agent_token(&second, "second")
            .await
            .is_err(),
        "agent_tokens_per_member 1 refuses the second live token at once"
    );
    set_allowance(&fixture, "agent_tokens_per_member", None);
    stores
        .workspace
        .mint_agent_token(&second, "second")
        .await
        .unwrap();
    check(
        &mut checks,
        "agent_tokens_per_member 1 refuses the member's second live token inside the mint's own transaction; --default lifts it at once",
    );

    // --- 3. sign-out everywhere revokes the member's live guest shares ----------------
    fixture.sql(&format!("INSERT INTO genui.work_permissions VALUES('{ORG}','{PRINCIPAL}','{APP}','{WORK}','share_work'),('{ORG}','{SECOND}','{APP}','{WORK}','share_work') ON CONFLICT DO NOTHING"), "genui");
    let share = |n: usize, email: String| NewLiveShare {
        recipient_email: email,
        allow_add_to_canvas: false,
        expires_in_days: 7,
        idempotency_key: format!("00000000-0000-4000-8000-{n:012}"),
    };
    let sponsor = request(&stores, ORG, PRINCIPAL, 1);
    let mine = stores
        .workspace
        .create_live_share(
            &sponsor,
            APP,
            WORK,
            &share(0xe100, "guest-a@example.test".into()),
        )
        .await
        .unwrap();
    let (_, guest) = account(&stores, "usage-guest-a", "guest-a@example.test").await;
    stores
        .workspace
        .accept_live_share(&guest, &mine.key)
        .await
        .unwrap();
    // Another sponsor's share in the same organization: the second member, given
    // the seeded author's app, work and source grants (fixture authority).
    fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); INSERT INTO genui.app_permissions SELECT organization_id,'{SECOND}',app_id,permission FROM genui.app_permissions WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' ON CONFLICT DO NOTHING; INSERT INTO genui.work_permissions SELECT organization_id,'{SECOND}',app_id,work_id,permission FROM genui.work_permissions WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' ON CONFLICT DO NOTHING; INSERT INTO genui.source_permissions SELECT organization_id,'{SECOND}',source_id,permission FROM genui.source_permissions WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' ON CONFLICT DO NOTHING; COMMIT;"), "genui");
    let theirs = stores
        .workspace
        .create_live_share(
            &second,
            APP,
            WORK,
            &share(0xe200, "guest-b@example.test".into()),
        )
        .await
        .unwrap();
    let (_, guest_b) = account(&stores, "usage-guest-b", "guest-b@example.test").await;
    stores
        .workspace
        .accept_live_share(&guest_b, &theirs.key)
        .await
        .unwrap();
    // Up to MAX_LIVE_SHARES live shares of this sponsor in all.
    for n in 1..usize::try_from(MAX_LIVE_SHARES).unwrap() {
        stores
            .workspace
            .create_live_share(
                &sponsor,
                APP,
                WORK,
                &share(0xe100 + n, format!("guest-{n}@example.test")),
            )
            .await
            .unwrap();
    }
    let live = scalar(&fixture, &format!("SELECT count(*) FROM genui.live_work_shares WHERE organization_id='{ORG}' AND sponsor_id='{PRINCIPAL}' AND revoked_at IS NULL AND expires_at>clock_timestamp()")).await;
    assert_eq!(live, MAX_LIVE_SHARES);
    assert!(stores
        .workspace
        .resolve_guest_access(&guest, &mine.key)
        .await
        .is_ok());
    let before = revoked_events(&fixture).await;
    let started = Instant::now();
    let (epoch, _) = stores.workspace.sign_out_all(&sponsor).await.unwrap();
    let elapsed_ms = started.elapsed().as_millis();
    assert!(
        elapsed_ms < 3_000,
        "sign-out everywhere with {MAX_LIVE_SHARES} shares took {elapsed_ms} ms, beyond the ordinary lease"
    );
    assert_eq!(epoch, 2);
    assert!(
        stores
            .workspace
            .resolve_guest_access(&guest, &mine.key)
            .await
            .is_err(),
        "the guest is refused after sign-out everywhere"
    );
    assert_eq!(revoked_events(&fixture).await, before + MAX_LIVE_SHARES);
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.live_work_shares WHERE organization_id='{ORG}' AND sponsor_id='{PRINCIPAL}' AND revoked_at IS NULL")).await,
        0
    );
    // The digest is the one the share's own revocation writes (version after the update).
    let digests = scalar(&fixture, &format!("SELECT count(*) FROM genui.live_work_shares s JOIN genui.audit_events e ON e.organization_id=s.organization_id AND e.writer_role='workspace' AND e.kind='share.revoked' AND e.work_id=s.work_id AND e.outcome_digest='sha256:'||encode(sha256(convert_to('forma:live-share:v1','UTF8')||'\\x00'::bytea||convert_to(s.share_id::text,'UTF8')||'\\x00'::bytea||convert_to(s.version::text,'UTF8')),'hex') WHERE s.organization_id='{ORG}' AND s.sponsor_id='{PRINCIPAL}'")).await;
    assert_eq!(
        digests, MAX_LIVE_SHARES,
        "every event carries its share's digest"
    );
    assert!(
        stores
            .workspace
            .resolve_guest_access(&guest_b, &theirs.key)
            .await
            .is_ok(),
        "another sponsor's share is untouched"
    );
    let again = request(&stores, ORG, PRINCIPAL, epoch);
    stores.workspace.sign_out_all(&again).await.unwrap();
    assert_eq!(
        revoked_events(&fixture).await,
        before + MAX_LIVE_SHARES,
        "a repeat finds no live share and writes no event"
    );
    let verified = operator(&fixture, &["verify", "--organization", ORG]);
    assert_eq!(verified["verified"], true);
    check(
        &mut checks,
        "sign-out everywhere revokes all 100 live shares the member sponsors in its one transaction inside the ordinary lease: the guest is refused, one share.revoked per share with the share's own digest, another sponsor's share answers, a repeat writes nothing, and every chain verifies",
    );

    // The connection capacity is process-wide: the second set's close closes its
    // pools but cannot see every permit back while the first is open; the
    // first set's close then waits for all of them.
    let _ = restarted.close().await;
    stores.close().await.unwrap();
    if let Some(path) = std::env::var_os("GENUI_MODEL_USAGE_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&json!({"schema_version":1,"scope":"Release I (migration 0027; APP-222 part B, APP-238): the durable AI usage ledger through the service, the allowances read by the hourly windows and the token cap, and sign-out everywhere revoking the member's live guest shares","postgres_image":super::qualification::IMAGE,"server_version":fixture.server_version,"sign_out_all_100_shares_ms":elapsed_ms,"checks":checks,"passed":true,"limits":["Synthetic local password authentication is not RDS IAM.","No model is called: the client's admission and the ledger's record are driven directly; the 50-way concurrency, record-beside-admit and threshold cases are app/runtime/test_admission_operator.py's (the same definers, many connections).","The 60-second reload task is the binary's; the campaign calls the same load function it runs.","The canvas and MCP 429 sentences are unit-tested in composer and the admin bundle, not driven here."]})).unwrap()).unwrap();
    }
    println!("model-usage campaign: {} checks passed", checks.len());
}
