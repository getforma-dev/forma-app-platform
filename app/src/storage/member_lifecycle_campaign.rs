//! Member lifecycle campaign (CLASS-CONTINUATION-PLAN §2.2 and §2.3; APP-229,
//! APP-230; migration 0026). Isolated test executable only: local Docker,
//! OpenSSL and the locked Python environments, as the other storage campaigns.
//!
//! Two parts, every item asserted on the database or on storage's own paths:
//!
//! 1. **`extend-entitlement`.** A member sponsors a live share a guest has
//!    accepted; their entitlement lapses (active, `expires_at` in the past):
//!    the guest's access is refused and the sign-in predicate (the exact
//!    membership/entitlement clause of `sessions.rs`) answers nobody. The
//!    operator extends the whole organization in one transaction: the guest's
//!    access answers again, sign-in would admit the member again, one
//!    `entitlement.extended` event per changed member sits on the operator
//!    chain with a recomputable digest. An earlier `--until` changes nothing
//!    and appends nothing (never lowered); a past `--until` refuses before any
//!    write.
//! 2. **`erase-member`.** A member with an app, a work, an entry of their
//!    own, an entry in another member's app, a folder with an upload, a
//!    session, an agent token with an attribution and a log row, a Slack
//!    link, a card, a share and a name is removed and erased: their own app,
//!    folder, upload, session, attribution, link, card and share are gone;
//!    their token is revoked and relabelled; the other member's app and the
//!    entry they made in it still read, authored by a principal with no name;
//!    the principal's provider subject is a tombstone; one `member.erased`
//!    event; a repeat changes nothing; the last active owner refuses until
//!    another owner exists; every chain verifies.
//!
//! After the recheck of PR #163 (2026-12-02) the erasure part also proves:
//! the agent access log is a real chain written through storage, and after
//! the erasure the member's rows carry no label and no title while the chain
//! still verifies by its links (and an edit to another member's row, or to a
//! scrubbed row's hash, is still caught); the member's own saved work over
//! their own upload inside another owner's app goes with its source, and
//! that owner's app still lists and opens through storage's read paths; a
//! member admitted through storage with a named single-use code has neither
//! name left in the overview `/admin` reads.
//!
//! After the second recheck (2026-12-02) it also proves: the saved works the
//! member created inside a library app someone else owns, made through the
//! storage calls the product's own paths make (`composer_context`,
//! `composer_bindings` and `create_work`, as `POST /v1/notes` and the
//! composer's retrieved path do), go with their bindings, collections,
//! entries and revisions; a third such work the other member holds a grant
//! on stays, created by the nameless principal; and the other member's
//! agent log row over the erased member's notes loses the title it carried,
//! keeps that member's own token label, and the chain still verifies.
use super::{
    admission::{code_digest, Admission, PendingAdmission, Reservation, VerifiedNonmember},
    admission_qualification::{operator, operator_as, refused_for},
    definition_qualification::{request, request_as},
    governance::{AccessEntry, AgentScope},
    qualification::Fixture,
    qualification_cases::{check, APP, ORG, PRINCIPAL, WORK},
    sessions::AgentCaller,
    shared_campaign::account,
    *,
};
use crate::auth::notice::NOTICE_VERSION;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// tenant_seed's space and owner (the organization's owner since 0025).
const SPACE: &str = "00000000-0000-4000-8000-000000000384";
const SEEDED_OWNER: &str = "00000000-0000-4000-8000-000000000f00";
/// The member erased, the member whose app keeps the erased member's entry,
/// and the owner the last-owner rule protects.
const ERASED: &str = "00000000-0000-4000-8000-000000000d01";
const OTHER_OWNER: &str = "00000000-0000-4000-8000-000000000d02";
const SOLE_OWNER: &str = "00000000-0000-4000-8000-000000000d03";
const MY_APP: &str = "00000000-0000-4000-8000-000000000d10";
const MY_WORK: &str = "00000000-0000-4000-8000-000000000d11";
const THEIR_APP: &str = "00000000-0000-4000-8000-000000000d20";
const THEIR_WORK: &str = "00000000-0000-4000-8000-000000000d21";
const BOX: &str = "00000000-0000-4000-8000-000000000d30";
const FILE: &str = "00000000-0000-4000-8000-000000000d31";
const TOKEN: &str = "00000000-0000-4000-8000-000000000d40";
/// The other member's agent token: its log rows are never scrubbed.
const OTHER_TOKEN: &str = "00000000-0000-4000-8000-000000000d43";
/// The source registered from the erased member's upload, and the saved work
/// they made over it inside the seeded owner's app (recheck MINOR-5).
const SOURCE: &str = "00000000-0000-4000-8000-000000000d32";
const REVISION: &str = "00000000-0000-4000-8000-000000000d33";
const MY_WORK_IN_SEEDED_APP: &str = "00000000-0000-4000-8000-000000000d16";
/// The seeded library Notes app and its source (as the actions campaign
/// reaches them): owned by the seed principal, never by the member.
const NOTES_APP: &str = "00000000-0000-4000-8000-000000001981";
const NOTES_SOURCE: &str = "00000000-0000-4000-8000-000000003024";
/// `actions::routes::NOTES_CONTEXT`, the context `POST /v1/notes` saves with.
const NOTES_CONTEXT: &str = "Quick notes (/note)";

#[test]
#[ignore = "requires local Docker, OpenSSL and the locked migration/contract Python environments"]
fn native_member_lifecycle_campaign() {
    std::thread::Builder::new()
        .name("app229-member-lifecycle-campaign".into())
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
/// active member with a live entitlement and a role.
fn admit_member(fixture: &Fixture, principal: &str, role: &str) {
    let tail = &principal[principal.len() - 12..];
    fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); INSERT INTO genui.principals VALUES ('{ORG}','{principal}','app008-fixture-only','ten_{ORG}','usr_{principal}'); INSERT INTO genui.memberships(organization_id,principal_id,status,membership_epoch,role) VALUES ('{ORG}','{principal}','active',1,'{role}'); INSERT INTO genui.entitlements(organization_id,principal_id,entitlement_id,status,kind,starts_at,expires_at) VALUES ('{ORG}','{principal}','0000e000-0000-4000-8000-{tail}','active','member_invite',now()-interval '1 day',now()+interval '30 days'); COMMIT;"), "genui");
}
async fn scalar(fixture: &Fixture, sql: &str) -> i64 {
    let operator = fixture.operator().await;
    operator.client.query_one(sql, &[]).await.unwrap().get(0)
}
async fn text(fixture: &Fixture, sql: &str) -> String {
    let operator = fixture.operator().await;
    operator.client.query_one(sql, &[]).await.unwrap().get(0)
}
/// The exact clause sign-in applies to a member (`sessions.rs`, complete_admission): active
/// membership, active organization, active entitlement that has not expired.
async fn sign_in_admits(fixture: &Fixture, principal: &str) -> bool {
    scalar(fixture, &format!("SELECT count(*) FROM genui.principals p JOIN genui.memberships m ON m.organization_id=p.organization_id AND m.principal_id=p.principal_id JOIN genui.organizations o ON o.organization_id=p.organization_id JOIN genui.entitlements e ON e.organization_id=p.organization_id AND e.principal_id=p.principal_id WHERE p.organization_id='{ORG}' AND p.principal_id='{principal}' AND m.status='active' AND o.status='active' AND e.status='active' AND e.expires_at>clock_timestamp()")).await > 0
}
async fn operator_kind_count(fixture: &Fixture, kind: &str) -> i64 {
    scalar(fixture, &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}' AND writer_role='operator' AND kind='{kind}'")).await
}
async fn last_operator_event(fixture: &Fixture) -> (String, String, String) {
    let operator = fixture.operator().await;
    let row = operator.client.query_one(&format!("SELECT kind,actor_principal_id::text,outcome_digest::text FROM genui.audit_events WHERE organization_id='{ORG}' AND writer_role='operator' ORDER BY chain_sequence DESC LIMIT 1"), &[]).await.unwrap();
    (row.get(0), row.get(1), row.get(2))
}
fn digest(domain: &[u8], parts: &[&str]) -> String {
    let mut hash = Sha256::new();
    hash.update(domain);
    for part in parts {
        hash.update([0u8]);
        hash.update(part.as_bytes());
    }
    format!(
        "sha256:{}",
        hash.finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    )
}
/// `now() + days`, RFC 3339 UTC to the second, from the database's own clock (the one the definer judges by).
async fn until(fixture: &Fixture, days: i64) -> String {
    text(fixture, &format!("SELECT to_char((now()+make_interval(days=>{days})) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")).await
}
fn entry_for<'a>(out: &'a Value, principal: &str) -> &'a Value {
    out["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["principal_id"] == principal)
        .unwrap_or_else(|| panic!("no entry for {principal}"))
}

async fn campaign() {
    let fixture = Fixture::new();
    fixture.sql(
        "ALTER ROLE genui_migration PASSWORD 'synthetic-migration'",
        "genui",
    );
    operator(&fixture, &["backfill", "--organization", ORG]);
    // Recheck 2: the library (the Notes app among its apps), seeded by the operator and owned by the seed principal.
    // Before anything else: the seed refuses whole once a row it pins has moved (part 1 moves entitlement dates).
    let seeded = operator(&fixture, &["seed-library", "--organization", ORG]);
    assert!(seeded["apps"]
        .as_array()
        .is_some_and(|apps| apps.iter().any(|a| a["app_id"] == NOTES_APP)));
    let stores = Stores::new(fixture.settings()).unwrap();
    // APP-086 (integrated): the bounded cold start every campaign uses.
    crate::storage::qualification::cold_start(&stores).await;
    let mut checks = Vec::new();

    // --- 1. extend-entitlement -----------------------------------------------------
    // The seeded author sponsors a live share of the seeded work; a guest accepts it.
    fixture.sql(&format!("INSERT INTO genui.work_permissions VALUES('{ORG}','{PRINCIPAL}','{APP}','{WORK}','share_work') ON CONFLICT DO NOTHING"), "genui");
    let sponsor = request(&stores, ORG, PRINCIPAL, 1);
    let share = stores
        .workspace
        .create_live_share(
            &sponsor,
            APP,
            WORK,
            &NewLiveShare {
                recipient_email: "guest@example.test".into(),
                allow_add_to_canvas: false,
                expires_in_days: 7,
                idempotency_key: "00000000-0000-4000-8000-00000000d100".into(),
            },
        )
        .await
        .unwrap();
    let (_, guest) = account(&stores, "lifecycle-guest", "guest@example.test").await;
    stores
        .workspace
        .accept_live_share(&guest, &share.key)
        .await
        .unwrap();
    assert!(stores
        .workspace
        .resolve_guest_access(&guest, &share.key)
        .await
        .is_ok());
    assert!(sign_in_admits(&fixture, PRINCIPAL).await);
    // The lapse: active, with an expiry in the past (nothing in the schema sets `expired`).
    fixture.sql(&format!("UPDATE genui.entitlements SET starts_at=now()-interval '31 days',expires_at=now()-interval '1 hour' WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' AND status='active'"), "genui");
    assert_eq!(
        text(&fixture, &format!("SELECT string_agg(DISTINCT status,',') FROM genui.entitlements WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}'")).await,
        "active"
    );
    assert!(
        stores
            .workspace
            .resolve_guest_access(&guest, &share.key)
            .await
            .is_err(),
        "a lapsed sponsor's guest share is refused"
    );
    assert!(!sign_in_admits(&fixture, PRINCIPAL).await);
    check(
        &mut checks,
        "a lapsed entitlement is an active row with a past expires_at: the sponsor's guest share is refused and the sign-in clause admits nobody",
    );

    let events_before = operator_kind_count(&fixture, "entitlement.extended").await;
    let active_members = scalar(&fixture, &format!("SELECT count(*) FROM genui.memberships WHERE organization_id='{ORG}' AND status='active'")).await;
    let target = until(&fixture, 90).await;
    let out = operator(
        &fixture,
        &[
            "extend-entitlement",
            "--organization",
            ORG,
            "--all-active",
            "--until",
            &target,
        ],
    );
    assert_eq!(out["until"], target);
    assert_eq!(out["members"].as_i64().unwrap(), active_members);
    let sponsor_entry = entry_for(&out, PRINCIPAL);
    assert_eq!(sponsor_entry["changed"], true);
    assert_eq!(sponsor_entry["expires_at"], target);
    let changed = out["changed"].as_i64().unwrap();
    assert!(changed >= 1);
    assert_eq!(
        operator_kind_count(&fixture, "entitlement.extended").await,
        events_before + changed,
        "one event per changed member"
    );
    assert_eq!(
        text(&fixture, &format!("SELECT outcome_digest::text FROM genui.audit_events WHERE organization_id='{ORG}' AND writer_role='operator' AND kind='entitlement.extended' AND actor_principal_id='{PRINCIPAL}' ORDER BY chain_sequence DESC LIMIT 1")).await,
        digest(b"forma:entitlement-extended:v1", &[PRINCIPAL, &target])
    );
    assert_eq!(
        text(&fixture, &format!("SELECT to_char(max(expires_at) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM genui.entitlements WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' AND status='active'")).await,
        target
    );
    assert!(
        stores
            .workspace
            .resolve_guest_access(&guest, &share.key)
            .await
            .is_ok(),
        "the revived sponsor's guest share answers again"
    );
    assert!(sign_in_admits(&fixture, PRINCIPAL).await);
    assert_eq!(
        scalar(&fixture, &format!("SELECT membership_epoch FROM genui.memberships WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}'")).await,
        1,
        "no epoch advances: an extension revokes nothing"
    );
    check(
        &mut checks,
        "extend-entitlement --all-active extends every active member in one transaction: the lapsed sponsor comes back (the guest share answers, sign-in admits), one entitlement.extended event per changed member with a recomputable digest, no epoch moved",
    );

    // Never lowered: an earlier date changes nothing and appends nothing; a past date refuses before any write.
    let events = operator_kind_count(&fixture, "entitlement.extended").await;
    let lower = until(&fixture, 30).await;
    let out = operator(
        &fixture,
        &[
            "extend-entitlement",
            "--organization",
            ORG,
            "--principal",
            PRINCIPAL,
            "--until",
            &lower,
        ],
    );
    assert_eq!(out["changed"], 0);
    assert_eq!(entry_for(&out, PRINCIPAL)["expires_at"], target);
    refused_for(
        &operator_as(
            &fixture,
            "genui_migration",
            "synthetic-migration",
            &[
                "extend-entitlement",
                "--organization",
                ORG,
                "--principal",
                PRINCIPAL,
                "--until",
                &until(&fixture, -1).await,
            ],
        ),
        "until_in_past",
    );
    assert_eq!(
        operator_kind_count(&fixture, "entitlement.extended").await,
        events
    );
    assert_eq!(
        text(&fixture, &format!("SELECT to_char(max(expires_at) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM genui.entitlements WHERE organization_id='{ORG}' AND principal_id='{PRINCIPAL}' AND status='active'")).await,
        target
    );
    check(
        &mut checks,
        "never lowered: an earlier --until is changed: false with no event, a past --until refuses until_in_past before any write, and the later date stands",
    );

    // --- 2. erase-member ------------------------------------------------------------
    for (principal, role) in [(ERASED, "member"), (OTHER_OWNER, "member")] {
        admit_member(&fixture, principal, role);
    }
    let digest64 = format!("sha256:{}", "e".repeat(64));
    fixture.sql(&format!(r#"BEGIN;
INSERT INTO genui.organization_sequences VALUES ('{ORG}',1000) ON CONFLICT (organization_id) DO UPDATE SET next_commit_sequence=greatest(genui.organization_sequences.next_commit_sequence,1000);
INSERT INTO genui.publication_policies VALUES ('{ORG}','00000000-0000-4000-8000-000000000d50',1,'owner_publish');
INSERT INTO genui.apps VALUES ('{ORG}','{MY_APP}','{SPACE}','{ERASED}'),('{ORG}','{THEIR_APP}','{SPACE}','{OTHER_OWNER}');
INSERT INTO genui.definition_revisions VALUES ('{ORG}','{MY_APP}','00000000-0000-4000-8000-000000000d12',1,'{digest64}','\x7b7d'),('{ORG}','{THEIR_APP}','00000000-0000-4000-8000-000000000d22',1,'{digest64}','\x7b7d');
INSERT INTO genui.definition_record_schemas(organization_id,app_id,revision_id,schema_id,schema_version,digest,canonical_schema) VALUES ('{ORG}','{MY_APP}','00000000-0000-4000-8000-000000000d12','entries',1,'{digest64}','\x7b7d'),('{ORG}','{THEIR_APP}','00000000-0000-4000-8000-000000000d22','entries',1,'{digest64}','\x7b7d');
INSERT INTO genui.publications(organization_id,app_id,publication_id,definition_revision_id,definition_digest,policy_id,policy_version,policy_kind,author_id,approver_id,approver_epoch,renderer_version,operator_version,admission_digest,published_at,canonical_envelope,publication_sequence)
 VALUES ('{ORG}','{MY_APP}','00000000-0000-4000-8000-000000000d13','00000000-0000-4000-8000-000000000d12','{digest64}','00000000-0000-4000-8000-000000000d50',1,'owner_publish','{ERASED}','{ERASED}',1,1,1,'{digest64}',now(),'\x7b7d',901),
        ('{ORG}','{THEIR_APP}','00000000-0000-4000-8000-000000000d23','00000000-0000-4000-8000-000000000d22','{digest64}','00000000-0000-4000-8000-000000000d50',1,'owner_publish','{OTHER_OWNER}','{OTHER_OWNER}',1,1,1,'{digest64}',now(),'\x7b7d',902);
INSERT INTO genui.publication_record_schemas VALUES ('{ORG}','{MY_APP}','00000000-0000-4000-8000-000000000d13','00000000-0000-4000-8000-000000000d12','entries',1,'{digest64}'),('{ORG}','{THEIR_APP}','00000000-0000-4000-8000-000000000d23','00000000-0000-4000-8000-000000000d22','entries',1,'{digest64}');
INSERT INTO genui.saved_work(organization_id,app_id,work_id,publication_id,version,context,created_by) VALUES ('{ORG}','{MY_APP}','{MY_WORK}','00000000-0000-4000-8000-000000000d13',1,'','{ERASED}'),('{ORG}','{THEIR_APP}','{THEIR_WORK}','00000000-0000-4000-8000-000000000d23',1,'','{OTHER_OWNER}');
INSERT INTO genui.record_collections VALUES ('{ORG}','{MY_APP}','{MY_WORK}','00000000-0000-4000-8000-000000000d13','00000000-0000-4000-8000-000000000d14','entries',1),('{ORG}','{THEIR_APP}','{THEIR_WORK}','00000000-0000-4000-8000-000000000d23','00000000-0000-4000-8000-000000000d24','entries',1);
INSERT INTO genui.internal_records VALUES ('{ORG}','{MY_APP}','{MY_WORK}','00000000-0000-4000-8000-000000000d14','00000000-0000-4000-8000-000000000d15',1),('{ORG}','{THEIR_APP}','{THEIR_WORK}','00000000-0000-4000-8000-000000000d24','00000000-0000-4000-8000-000000000d25',1);
INSERT INTO genui.internal_record_revisions(organization_id,app_id,work_id,collection_id,record_id,version,creator_id,updater_id,commit_sequence,committed_at,canonical_values)
 VALUES ('{ORG}','{MY_APP}','{MY_WORK}','00000000-0000-4000-8000-000000000d14','00000000-0000-4000-8000-000000000d15',1,'{ERASED}','{ERASED}',901,now(),'\x7b7d'),
        ('{ORG}','{THEIR_APP}','{THEIR_WORK}','00000000-0000-4000-8000-000000000d24','00000000-0000-4000-8000-000000000d25',1,'{ERASED}','{ERASED}',902,now(),'\x7b7d');
INSERT INTO genui.app_permissions VALUES ('{ORG}','{ERASED}','{MY_APP}','edit_definition'),('{ORG}','{OTHER_OWNER}','{THEIR_APP}','edit_definition'),('{ORG}','{ERASED}','{THEIR_APP}','discover');
INSERT INTO genui.work_shares(organization_id,share_id,sharer_id,grantee_id,app_id,work_id,granted,audit_event_id,shared_at,role) VALUES ('{ORG}','00000000-0000-4000-8000-000000000d60','{ERASED}','{OTHER_OWNER}','{MY_APP}','{MY_WORK}','{{record_read}}','00000000-0000-4000-8000-000000000d61',now(),'viewer');
INSERT INTO genui.boxes VALUES ('{ORG}','{BOX}','{ERASED}','Uploads','uploads',NULL,now());
INSERT INTO genui.box_files VALUES ('{ORG}','{BOX}','{FILE}','notes.csv','csv','text/csv',12,'sha256:{cd}','o/{ORG}/b/{BOX}/f/{FILE}','{ERASED}',now());
INSERT INTO genui.sessions(organization_id,session_id,cookie_digest,principal_id,membership_epoch_at_mint,entitlement_id,registry_sha256,refresh_token_ref,created_at,last_seen_at,absolute_expires_at)
 VALUES ('{ORG}','00000000-0000-4000-8000-000000000d70','sha256:{ab}','{ERASED}',1,'0000e000-0000-4000-8000-000000000d01','{zeros}','00000000-0000-4000-8000-000000000d71',now(),now(),now()+interval '1 hour');
INSERT INTO genui.agent_tokens(organization_id,token_id,token_digest,principal_id,label,membership_epoch_at_mint,registry_sha256,created_at,expires_at) VALUES ('{ORG}','{TOKEN}','sha256:{ef}','{ERASED}','my laptop',1,'{zeros}',now(),now()+interval '30 days');
INSERT INTO genui.agent_attributions(organization_id,attribution_id,token_id,app_id,work_id,created_at) VALUES ('{ORG}','00000000-0000-4000-8000-000000000d41','{TOKEN}','{THEIR_APP}','{THEIR_WORK}',now());
INSERT INTO genui.agent_tokens(organization_id,token_id,token_digest,principal_id,label,membership_epoch_at_mint,registry_sha256,created_at,expires_at) VALUES ('{ORG}','{OTHER_TOKEN}','sha256:{da}','{OTHER_OWNER}','their agent',1,'{zeros}',now(),now()+interval '30 days');
INSERT INTO genui.sources VALUES ('{ORG}','{SOURCE}');
INSERT INTO genui.source_revisions(organization_id,source_id,revision_id,content_digest,normalized_digest,contract_digest,canonical_envelope)
 SELECT '{ORG}','{SOURCE}','{REVISION}','sha256:{cd}','sha256:{ab}',b.contract_digest,'\x7b7d' FROM genui.work_bindings b WHERE b.organization_id='{ORG}' AND b.app_id='{APP}' AND b.work_id='{WORK}' AND b.kind='source' ORDER BY b.input_id LIMIT 1;
INSERT INTO genui.box_file_sources VALUES ('{ORG}','{BOX}','{FILE}','sha256:{cd}','{SOURCE}','{REVISION}','sha256:{ab}',3,'{ERASED}',now());
INSERT INTO genui.saved_work(organization_id,app_id,work_id,publication_id,version,context,created_by)
 SELECT '{ORG}','{APP}','{MY_WORK_IN_SEEDED_APP}',w.publication_id,1,'','{ERASED}' FROM genui.saved_work w WHERE w.organization_id='{ORG}' AND w.app_id='{APP}' AND w.work_id='{WORK}';
INSERT INTO genui.work_bindings(organization_id,app_id,work_id,publication_id,input_id,kind,contract_digest,source_id,source_revision_id,source_digest)
 SELECT '{ORG}','{APP}','{MY_WORK_IN_SEEDED_APP}',b.publication_id,b.input_id,'source',b.contract_digest,'{SOURCE}','{REVISION}','sha256:{ab}' FROM genui.work_bindings b WHERE b.organization_id='{ORG}' AND b.app_id='{APP}' AND b.work_id='{WORK}' AND b.kind='source' ORDER BY b.input_id LIMIT 1;
INSERT INTO genui.slack_links(organization_id,link_id,principal_id,team_id,slack_user_id,membership_epoch_at_link,linked_at) VALUES ('{ORG}','00000000-0000-4000-8000-000000000d80','{ERASED}','T1','U1',1,now());
INSERT INTO genui.member_cards(organization_id,card_id,principal_id,kind,app_id,work_id,source,address,title,spec,everyone,created_at,updated_at) VALUES ('{ORG}','00000000-0000-4000-8000-000000000d90','{ERASED}','card','{THEIR_APP}','{THEIR_WORK}','cards','','A card','\x7b7d',true,now(),now());
INSERT INTO genui.access_codes(organization_id,code_id,code_digest,kind,status,destination_organization_id,max_redemptions,redeemed_count,issued_at,expires_at,trial_days,issued_by) VALUES ('{ORG}','00000000-0000-4000-8000-000000000da0','sha256:{da}','member_invite','exhausted','{ORG}',1,1,now()-interval '2 days',now()+interval '10 days',30,'campaign');
INSERT INTO genui.code_reservations(organization_id,reservation_id,code_id,kind,context_digest,issuer,provider_tenant_id,provider_subject,state,expires_at,consumed_at,notice_version) VALUES ('{ORG}','00000000-0000-4000-8000-000000000da1','00000000-0000-4000-8000-000000000da0','pending','sha256:{cd}','app008-fixture-only','ten_{ORG}','usr_{ERASED}','consumed',now()+interval '1 day',now()-interval '1 day',1);
INSERT INTO genui.live_work_shares(organization_id,share_id,app_id,work_id,sponsor_id,sponsor_epoch,recipient_email,publication_id,definition_digest,work_version,view_ids,collection_ids,title,allow_add_to_canvas,version,idempotency_key,request_digest,created_at,expires_at) VALUES ('{ORG}','00000000-0000-4000-8000-000000000db0','{MY_APP}','{MY_WORK}','{ERASED}',1,'guest@example.test','00000000-0000-4000-8000-000000000d13','{digest64}',1,'{{}}','{{}}','Shared',false,1,'idem-00000000-0000-4000-8000-0db0','{digest64}',now(),now()+interval '7 days');
INSERT INTO genui_identity.shared_auth_flows(flow_id,owner_organization_id,share_id,provider_organization_id,cookie_digest,state_digest,sealed_verifier,created_at,expires_at) VALUES ('00000000-0000-4000-8000-000000000db1','{ORG}','00000000-0000-4000-8000-000000000db0','{ORG}','sha256:{da}','sha256:{ef}','\x01',now()-interval '1 day',now()-interval '1 day'+interval '5 minutes');
UPDATE genui.memberships SET display_name='Erin' WHERE organization_id='{ORG}' AND principal_id='{ERASED}';
COMMIT;"#, cd = "cd".repeat(32), ab = "ab".repeat(32), ef = "ef".repeat(32), da = "da".repeat(32), zeros = "0".repeat(64)), "genui");
    let footprint = |table: &'static str, column: &'static str, value: &'static str| {
        let fixture = &fixture;
        async move {
            scalar(fixture, &format!("SELECT count(*) FROM genui.{table} WHERE organization_id='{ORG}' AND {column}='{value}'")).await
        }
    };
    assert_eq!(footprint("apps", "owner_principal_id", ERASED).await, 1);
    assert_eq!(footprint("sessions", "principal_id", ERASED).await, 1);
    // Recheck MINOR-5: the erased member's own saved work over their own upload sits, bound, inside the seeded
    // owner's app; that owner lists and opens their app through storage's read paths before the erasure.
    assert_eq!(
        footprint("work_bindings", "work_id", MY_WORK_IN_SEEDED_APP).await,
        1
    );
    assert_eq!(footprint("sources", "source_id", SOURCE).await, 1);
    let listed_before = stores.data.openable_works(&sponsor).await.unwrap();
    assert!(listed_before.iter().any(|w| w.app == APP && w.work == WORK));
    // Recheck 2 MAJOR: the works the product's main paths save for a member inside a library app the seed
    // principal owns. Storage's own calls, in the order `POST /v1/notes` and the composer's retrieved path make
    // them: the member's composer context, the library app's bindings, create_work. Three works: quick notes
    // with an entry of the member's own, a work the composer placed, and one the other member is then granted.
    fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); INSERT INTO genui.app_permissions VALUES ('{ORG}','{ERASED}','{NOTES_APP}','discover'),('{ORG}','{ERASED}','{NOTES_APP}','run') ON CONFLICT DO NOTHING; INSERT INTO genui.source_permissions VALUES ('{ORG}','{ERASED}','{NOTES_SOURCE}','source_read') ON CONFLICT DO NOTHING; COMMIT;"), "genui");
    assert_ne!(
        text(&fixture, &format!("SELECT owner_principal_id::text FROM genui.apps WHERE organization_id='{ORG}' AND app_id='{NOTES_APP}'")).await,
        ERASED,
        "the library app is someone else's"
    );
    let erased_member = request(&stores, ORG, ERASED, 1);
    let library_context = stores
        .workspace
        .composer_context(&erased_member)
        .await
        .unwrap();
    let library = library_context
        .library
        .iter()
        .find(|a| a.app == NOTES_APP)
        .expect("the member may run the library Notes app");
    let library_bindings = composer_bindings(
        &library.inputs,
        &library.record_schemas,
        &library_context.sources,
    )
    .unwrap();
    let mut library_works = Vec::new();
    for context in [
        NOTES_CONTEXT,
        "Erin trip plan (composer, retrieved)",
        "Erin shared list",
    ] {
        library_works.push(
            stores
                .workspace
                .create_work(
                    &erased_member,
                    NOTES_APP,
                    &library.publication,
                    context,
                    &library_bindings,
                )
                .await
                .unwrap()
                .work,
        );
    }
    let (notes_work, composed_work, stake_work) = (
        library_works[0].as_str(),
        library_works[1].as_str(),
        library_works[2].as_str(),
    );
    // What the member entered in their notes (an entry and its revision), and the other member's stake in the
    // third work: a grant, as the operator's grant-permission or a share writes it.
    fixture.sql(&format!(r#"BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true);
INSERT INTO genui.internal_records SELECT '{ORG}','{NOTES_APP}','{notes_work}',c.collection_id,'00000000-0000-4000-8000-000000000d17',1 FROM genui.record_collections c WHERE c.organization_id='{ORG}' AND c.work_id='{notes_work}' ORDER BY c.collection_id LIMIT 1;
INSERT INTO genui.internal_record_revisions(organization_id,app_id,work_id,collection_id,record_id,version,creator_id,updater_id,commit_sequence,committed_at,canonical_values)
 SELECT '{ORG}','{NOTES_APP}','{notes_work}',r.collection_id,r.record_id,1,'{ERASED}','{ERASED}',903,now(),'\x7b7d' FROM genui.internal_records r WHERE r.organization_id='{ORG}' AND r.work_id='{notes_work}';
INSERT INTO genui.work_permissions VALUES ('{ORG}','{OTHER_OWNER}','{NOTES_APP}','{stake_work}','record_read');
COMMIT;"#), "genui");
    for work in [notes_work, composed_work, stake_work] {
        assert_eq!(
            text(&fixture, &format!("SELECT created_by::text||':'||(SELECT count(*) FROM genui.work_bindings b WHERE b.organization_id=w.organization_id AND b.work_id=w.work_id)::text FROM genui.saved_work w WHERE w.organization_id='{ORG}' AND w.app_id='{NOTES_APP}' AND w.work_id='{work}'")).await,
            format!("{ERASED}:{}", library_bindings.len()),
            "storage saved the work in the library app with created_by the member, every input bound"
        );
    }
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.internal_record_revisions WHERE organization_id='{ORG}' AND work_id='{notes_work}' AND creator_id='{ERASED}'")).await,
        1
    );
    let library_rows = || async {
        text(&fixture, &format!("SELECT (SELECT count(*) FROM genui.apps WHERE organization_id='{ORG}' AND app_id='{NOTES_APP}')::text||':'||(SELECT count(*) FROM genui.publications WHERE organization_id='{ORG}' AND app_id='{NOTES_APP}')::text||':'||(SELECT count(*) FROM genui.saved_work WHERE organization_id='{ORG}' AND app_id='{NOTES_APP}' AND created_by IS DISTINCT FROM '{ERASED}')::text||':'||(SELECT count(*) FROM genui.sources WHERE organization_id='{ORG}' AND source_id='{NOTES_SOURCE}')::text")).await
    };
    let library_before = library_rows().await;
    let outline_before = stores.data.work_outline(&sponsor, APP, WORK).await.unwrap();
    // Recheck MAJOR-3: a real agent access chain, written through storage: two calls by the member who will be
    // erased (the label they typed, the title of what the call touched), one by the other member between them.
    let caller = |principal: &str, token: &str, label: &str| AgentCaller {
        request: request(&stores, ORG, principal, 1),
        token_id: token.into(),
        label: label.into(),
        scope: AgentScope::default(),
    };
    for (principal, token, label, entry) in [
        (
            ERASED,
            TOKEN,
            "my laptop",
            AccessEntry {
                tool: "forma_open_app".into(),
                apps: vec![MY_APP.into()],
                resource_label: Some("Erin private budget 2026".into()),
                duration_ms: 3,
                ..AccessEntry::default()
            },
        ),
        (
            OTHER_OWNER,
            OTHER_TOKEN,
            "their agent",
            AccessEntry {
                tool: "forma_open_app".into(),
                apps: vec![THEIR_APP.into()],
                resource_label: Some("Team plan".into()),
                duration_ms: 4,
                ..AccessEntry::default()
            },
        ),
        (
            ERASED,
            TOKEN,
            "my laptop",
            AccessEntry {
                tool: "forma_draft_record".into(),
                apps: vec![MY_APP.into()],
                refused: Some("scope_space".into()),
                space: Some("finance".into()),
                resource_label: Some("Erin drafts".into()),
                duration_ms: 5,
                ..AccessEntry::default()
            },
        ),
        // Recheck 2 MINOR: the other member's agent opened the erased member's notes; its row carries their title.
        (
            OTHER_OWNER,
            OTHER_TOKEN,
            "their agent",
            AccessEntry {
                tool: "forma_open_app".into(),
                works: vec![notes_work.into()],
                resource_label: Some("Erin quick notes".into()),
                duration_ms: 6,
                ..AccessEntry::default()
            },
        ),
    ] {
        stores
            .workspace
            .record_agent_access(&caller(principal, token, label), &entry)
            .await
            .unwrap();
    }
    let other_owner = request(&stores, ORG, OTHER_OWNER, 1);
    assert_eq!(
        stores
            .workspace
            .agent_access_chain_verifies(&other_owner)
            .await
            .unwrap(),
        (true, 4)
    );
    let log_hashes = || async {
        text(&fixture, &format!("SELECT string_agg(chain_sequence::text||':'||previous_hash||':'||hash,',' ORDER BY chain_sequence) FROM genui.agent_access_log WHERE organization_id='{ORG}'")).await
    };
    let log_labels = || async {
        text(&fixture, &format!("SELECT string_agg(chain_sequence::text||':'||agent_label||':'||coalesce(resource_label,'<none>')||':'||(scrubbed_at IS NOT NULL)::text,',' ORDER BY chain_sequence) FROM genui.agent_access_log WHERE organization_id='{ORG}'")).await
    };
    let hashes_before = log_hashes().await;
    assert_eq!(log_labels().await, "1:my laptop:Erin private budget 2026:false,2:their agent:Team plan:false,3:my laptop:Erin drafts:false,4:their agent:Erin quick notes:false");
    let theirs_before = footprint("internal_record_revisions", "app_id", THEIR_APP).await;
    let events_before = scalar(
        &fixture,
        &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}'"),
    )
    .await;

    // An active member refuses; the procedure is remove, then erase.
    refused_for(
        &operator_as(
            &fixture,
            "genui_migration",
            "synthetic-migration",
            &[
                "erase-member",
                "--organization",
                ORG,
                "--principal",
                ERASED,
                "--confirm",
                ERASED,
            ],
        ),
        "member_active",
    );
    assert_eq!(footprint("apps", "owner_principal_id", ERASED).await, 1);
    let revoked = operator(
        &fixture,
        &[
            "revoke-membership",
            "--organization",
            ORG,
            "--principal",
            ERASED,
        ],
    );
    assert_eq!(revoked["changed"], true);
    let out = operator(
        &fixture,
        &[
            "erase-member",
            "--organization",
            ORG,
            "--principal",
            ERASED,
            "--confirm",
            ERASED,
        ],
    );
    assert_eq!(out["status"], "erased");
    assert_eq!(out["changed"], true);
    assert_eq!(out["apps"], 1);
    assert_eq!(out["boxes"], 1);
    assert_eq!(
        (&out["sources"], &out["sources_kept"], &out["works_removed"]),
        (&json!(1), &json!(0), &json!(3))
    );
    assert_eq!(out["works_kept_with_stake"], 1);
    assert_eq!(out["source_revisions"], json!([[SOURCE, REVISION]]));
    assert_eq!(out["agent_log_scrubbed"], 3);
    assert_eq!(out["provider_subject"], format!("usr_{ERASED}"));
    assert_eq!(
        out["object_keys"],
        json!([format!("o/{ORG}/b/{BOX}/f/{FILE}")])
    );
    for (table, column, value) in [
        ("apps", "owner_principal_id", ERASED),
        ("apps", "app_id", MY_APP),
        ("saved_work", "app_id", MY_APP),
        ("internal_record_revisions", "app_id", MY_APP),
        ("work_shares", "sharer_id", ERASED),
        ("boxes", "box_id", BOX),
        ("box_files", "uploaded_by", ERASED),
        ("sessions", "principal_id", ERASED),
        ("agent_attributions", "token_id", TOKEN),
        ("slack_links", "principal_id", ERASED),
        ("member_cards", "principal_id", ERASED),
        ("app_permissions", "principal_id", ERASED),
    ] {
        assert_eq!(
            footprint(table, column, value).await,
            0,
            "{table}.{column} still names the erased member's world"
        );
    }
    assert_eq!(
        text(&fixture, &format!("SELECT label||':'||(revoked_at IS NOT NULL)::text FROM genui.agent_tokens WHERE organization_id='{ORG}' AND token_id='{TOKEN}'")).await,
        "erased:true"
    );
    assert_eq!(footprint("agent_access_log", "token_id", TOKEN).await, 2);
    // Recheck MAJOR-3: the erased member's two log rows carry no label and no title; the other member's row is as
    // written; no hash moved; the chain verifies by its links, without recomputing the scrubbed rows.
    // Recheck 2 MINOR: the other member's row over the erased member's notes loses the title and keeps that
    // member's own token label.
    assert_eq!(
        log_labels().await,
        "1:erased:<none>:true,2:their agent:Team plan:false,3:erased:<none>:true,4:their agent:<none>:true"
    );
    assert_eq!(log_hashes().await, hashes_before);
    assert_eq!(scalar(&fixture, &format!("SELECT count(*) FROM genui.agent_access_log WHERE organization_id='{ORG}' AND (agent_label LIKE '%laptop%' OR resource_label LIKE 'Erin%')")).await, 0);
    assert_eq!(
        stores
            .workspace
            .agent_access_chain_verifies(&other_owner)
            .await
            .unwrap(),
        (true, 4)
    );
    // Tamper evidence that remains: an edit to a row that was not scrubbed fails at that row; an edit to a
    // scrubbed row's hash fails at the next row's link. Each is put back and the chain verifies again.
    let log_edit = |change: &str, sequence: i64| {
        format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); UPDATE genui.agent_access_log SET {change} WHERE organization_id='{ORG}' AND chain_sequence={sequence}; COMMIT;")
    };
    fixture.sql(&log_edit("resource_label='Team plan B'", 2), "genui");
    assert_eq!(
        stores
            .workspace
            .agent_access_chain_verifies(&other_owner)
            .await
            .unwrap(),
        (false, 2)
    );
    fixture.sql(&log_edit("resource_label='Team plan'", 2), "genui");
    let first_hash = text(&fixture, &format!("SELECT hash FROM genui.agent_access_log WHERE organization_id='{ORG}' AND chain_sequence=1")).await;
    fixture.sql(
        &log_edit(&format!("hash='sha256:{}'", "9".repeat(64)), 1),
        "genui",
    );
    assert_eq!(
        stores
            .workspace
            .agent_access_chain_verifies(&other_owner)
            .await
            .unwrap(),
        (false, 2)
    );
    fixture.sql(&log_edit(&format!("hash='{first_hash}'"), 1), "genui");
    assert_eq!(
        stores
            .workspace
            .agent_access_chain_verifies(&other_owner)
            .await
            .unwrap(),
        (true, 4)
    );
    // A scrubbed row cannot be given a title again, whoever's row it is (the table's own CHECK).
    for sequence in [1, 4] {
        fixture.sql(&format!("BEGIN; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id','{ORG}',true); DO $$ BEGIN UPDATE genui.agent_access_log SET resource_label='Erin again' WHERE organization_id='{ORG}' AND chain_sequence={sequence}; RAISE EXCEPTION 'a scrubbed row took a title'; EXCEPTION WHEN check_violation THEN NULL; END $$; COMMIT;"), "genui");
    }
    assert_eq!(log_hashes().await, hashes_before);
    assert_eq!(log_hashes().await, hashes_before);
    // The application role reads the marker and can never set it; a marked row cannot keep a label.
    assert_eq!(text(&fixture, "SELECT has_column_privilege('genui_workspace','genui.agent_access_log','scrubbed_at','SELECT')::text||':'||has_column_privilege('genui_workspace','genui.agent_access_log','scrubbed_at','INSERT')::text||':'||has_column_privilege('genui_workspace','genui.agent_access_log','scrubbed_at','UPDATE')::text").await, "true:false:false");
    check(
        &mut checks,
        "the agent access log after the erasure (recheck MAJOR-3): the erased member's rows keep their ids, tool, outcome, times, previous_hash and hash and lose the label the member typed and the title of what the call touched (agent_label erased, resource_label none, scrubbed_at set); the other member's row over their own app is untouched, and their row over the erased member's notes (recheck 2) loses the title it carried and keeps that member's own token label; a scrubbed row cannot be given a title again; the chain verifies by sequence and link without recomputing the scrubbed rows; an edit to an unscrubbed row fails at that row and an edit to a scrubbed row's hash fails at the next link; genui_workspace reads scrubbed_at and cannot write it",
    );
    // Recheck MINOR-5: the erased member's own saved work over their own upload is gone from the seeded owner's
    // app with its binding and its source, never left unbound; that owner's app still lists and opens exactly as before.
    for (table, column, value) in [
        ("saved_work", "work_id", MY_WORK_IN_SEEDED_APP),
        ("work_bindings", "work_id", MY_WORK_IN_SEEDED_APP),
        ("sources", "source_id", SOURCE),
        ("source_revisions", "source_id", SOURCE),
        ("box_file_sources", "source_id", SOURCE),
    ] {
        assert_eq!(footprint(table, column, value).await, 0, "{table}.{column}");
    }
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.saved_work w JOIN genui.publication_inputs i ON i.organization_id=w.organization_id AND i.app_id=w.app_id AND i.publication_id=w.publication_id WHERE w.organization_id='{ORG}' AND NOT EXISTS (SELECT 1 FROM genui.work_bindings b WHERE b.organization_id=w.organization_id AND b.app_id=w.app_id AND b.work_id=w.work_id AND b.input_id=i.input_id)")).await,
        0,
        "every published input of every saved work is still bound"
    );
    let listed_after = stores.data.openable_works(&sponsor).await.unwrap();
    assert_eq!(listed_after, listed_before);
    assert!(listed_after.iter().any(|w| w.app == APP && w.work == WORK));
    assert_eq!(
        stores.data.work_outline(&sponsor, APP, WORK).await.unwrap(),
        outline_before
    );
    // Recheck 2 MAJOR: the notes and the composer-placed work the member saved in the library app are gone with
    // everything under them; the work the other member holds a grant on stays, created by the nameless
    // principal, bound, with the grant; the library app, its publication, its other works and its source are as before.
    for work in [notes_work, composed_work] {
        for table in [
            "saved_work",
            "work_bindings",
            "record_collections",
            "internal_records",
            "internal_record_revisions",
            "work_permissions",
        ] {
            assert_eq!(
                scalar(&fixture, &format!("SELECT count(*) FROM genui.{table} WHERE organization_id='{ORG}' AND work_id='{work}'")).await,
                0,
                "{table} still holds the erased member's own work {work}"
            );
        }
    }
    assert_eq!(
        text(&fixture, &format!("SELECT string_agg(work_id::text,',') FROM genui.saved_work WHERE organization_id='{ORG}' AND created_by='{ERASED}'")).await,
        stake_work,
        "the only work the erased member created that is left is the one someone else has a stake in"
    );
    assert_eq!(
        text(&fixture, &format!("SELECT (SELECT count(*) FROM genui.work_bindings WHERE organization_id='{ORG}' AND work_id='{stake_work}')::text||':'||(SELECT string_agg(principal_id::text||'/'||permission,',') FROM genui.work_permissions WHERE organization_id='{ORG}' AND work_id='{stake_work}')||':'||(SELECT coalesce(m.display_name,'<none>') FROM genui.memberships m WHERE m.organization_id='{ORG}' AND m.principal_id='{ERASED}')")).await,
        format!("{}:{OTHER_OWNER}/record_read:<none>", library_bindings.len())
    );
    assert_eq!(library_rows().await, library_before);
    check(
        &mut checks,
        "the erased member's own saved works inside a library app the seed principal owns (recheck 2 MAJOR), saved through storage's composer_context, composer_bindings and create_work as POST /v1/notes and the composer's retrieved path save them: the quick notes with the entry the member made and the composer-placed work are gone with their bindings, collections, records, revisions and grants (works_removed 3 with the work over their own upload); the work the other member holds a grant on stays (works_kept_with_stake 1), created by the nameless principal, every input bound, the grant in place; the library app, its publication, its other works and its source are as before",
    );
    check(
        &mut checks,
        "a saved work the erased member made over their own upload inside another owner's app goes with its binding and its source (recheck MINOR-5): no saved work is left with an unbound published input, and that owner's listing (openable_works) and the work's outline (work_outline) answer exactly what they answered before the erasure",
    );
    // Review MAJOR-2 and MAJOR-1: the abandoned guest sign-in flow and the live share it named are gone;
    // the consumed pending admission names the tombstone.
    assert_eq!(out["deleted"]["genui_identity.shared_auth_flows"], 1);
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui_identity.shared_auth_flows WHERE owner_organization_id='{ORG}' AND share_id='00000000-0000-4000-8000-000000000db0'")).await,
        0
    );
    assert_eq!(footprint("live_work_shares", "sponsor_id", ERASED).await, 0);
    assert_eq!(
        text(&fixture, &format!("SELECT provider_subject FROM genui.code_reservations WHERE organization_id='{ORG}' AND reservation_id='00000000-0000-4000-8000-000000000da1'")).await,
        format!("erased:{ERASED}")
    );
    assert_eq!(
        text(&fixture, &format!("SELECT status||':'||coalesce(display_name,'<none>')||':'||role FROM genui.memberships WHERE organization_id='{ORG}' AND principal_id='{ERASED}'")).await,
        "revoked:<none>:member"
    );
    assert_eq!(
        text(&fixture, &format!("SELECT provider_subject FROM genui.principals WHERE organization_id='{ORG}' AND principal_id='{ERASED}'")).await,
        format!("erased:{ERASED}")
    );
    assert_eq!(
        text(&fixture, &format!("SELECT string_agg(DISTINCT status,',') FROM genui.entitlements WHERE organization_id='{ORG}' AND principal_id='{ERASED}'")).await,
        "revoked"
    );
    // The other member's app and the entry the erased member made in it still read, nameless.
    assert_eq!(footprint("apps", "app_id", THEIR_APP).await, 1);
    assert_eq!(
        footprint("internal_record_revisions", "app_id", THEIR_APP).await,
        theirs_before
    );
    assert_eq!(
        text(&fixture, &format!("SELECT r.creator_id::text||':'||coalesce(m.display_name,'<none>') FROM genui.internal_record_revisions r JOIN genui.memberships m ON m.organization_id=r.organization_id AND m.principal_id=r.creator_id WHERE r.organization_id='{ORG}' AND r.app_id='{THEIR_APP}'")).await,
        format!("{ERASED}:<none>")
    );
    let (kind, actor, outcome) = last_operator_event(&fixture).await;
    assert_eq!(
        (kind.as_str(), actor.as_str(), outcome),
        (
            "member.erased",
            ERASED,
            digest(b"forma:member-erased:v1", &[ERASED])
        )
    );
    assert_eq!(
        scalar(
            &fixture,
            &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}'")
        )
        .await,
        events_before + 2,
        "membership.revoked and member.erased, nothing else"
    );
    check(
        &mut checks,
        "erase-member after revoke-membership: the member's own app, work, entry, share, live share with its abandoned guest sign-in flow, folder, upload, session, agent attribution, Slack link, card and grants are gone; the agent token is revoked and relabelled, its log row stays; the membership is revoked, nameless, a member; the provider subject and the consumed admission's subject are the tombstone; the entitlement is revoked; the other member's app and the entry the erased member made in it still read, authored by a principal with no name; exactly one member.erased event with a recomputable digest",
    );

    // Recheck MAJOR-1: a member admitted through storage with a single-use code whose note is their name. After
    // remove and erase, the overview /admin reads shows neither the name nor the note beside that member.
    let issued = operator(
        &fixture,
        &[
            "issue",
            "--organization",
            ORG,
            "--issued-by",
            "member-lifecycle-campaign",
            "--max-redemptions",
            "1",
            "--grant",
            &format!("discover:{APP}"),
            "--note",
            "Nora L.",
        ],
    );
    let code_id = issued["code_id"].as_str().unwrap().to_owned();
    let identity = VerifiedNonmember {
        issuer: "app008-fixture-only".into(),
        provider_tenant: format!("ten_{ORG}"),
        provider_subject: "usr_lifecycle_nora".into(),
        registry_sha256: stores.registry_identity().sha256.clone(),
        email_verified: true,
    };
    let context = digest(b"forma:lifecycle-campaign", &["nora"]);
    let Reservation::Reserved { reservation, .. } = stores
        .workspace
        .reserve_code(
            ORG,
            &code_digest(issued["code"].as_str().unwrap()).unwrap(),
            &context,
            NOTICE_VERSION,
        )
        .await
        .unwrap()
    else {
        panic!("reservation refused");
    };
    let PendingAdmission::Pending {
        pending_admission, ..
    } = stores
        .workspace
        .record_pending_admission(&identity, ORG, &reservation)
        .await
        .unwrap()
    else {
        panic!("pending admission refused");
    };
    let Admission::Admitted {
        principal: nora, ..
    } = stores
        .workspace
        .admit(&identity, ORG, &pending_admission, &context)
        .await
        .unwrap()
    else {
        panic!("admission refused");
    };
    fixture.sql(&format!("UPDATE genui.memberships SET display_name='Nora' WHERE organization_id='{ORG}' AND principal_id='{nora}'"), "genui");
    let owner = request_as(&stores, ORG, SEEDED_OWNER, 1, OrgRole::Owner);
    let overview_row = |principal: String| {
        let (stores, owner) = (&stores, &owner);
        async move {
            let rows = stores.workspace.org_admin_overview(owner).await.unwrap();
            let row = rows.into_iter().find(|m| m.principal == principal).unwrap();
            (row.label, row.note, row.status, row.code_status)
        }
    };
    let (label, note, status, _) = overview_row(nora.clone()).await;
    assert_eq!(
        (label.as_str(), note.as_deref(), status.as_str()),
        ("Nora", Some("Nora L."), "active")
    );
    operator(
        &fixture,
        &[
            "revoke-membership",
            "--organization",
            ORG,
            "--principal",
            &nora,
        ],
    );
    let out = operator(
        &fixture,
        &[
            "erase-member",
            "--organization",
            ORG,
            "--principal",
            &nora,
            "--confirm",
            &nora,
        ],
    );
    assert_eq!(
        (
            &out["changed"],
            &out["code_notes_cleared"],
            &out["provider_subject"]
        ),
        (&json!(true), &json!(1), &json!("usr_lifecycle_nora"))
    );
    let (label, note, status, code_status) = overview_row(nora.clone()).await;
    assert!(!label.contains("Nora"), "{label}");
    assert_eq!((note, status.as_str()), (None, "revoked"));
    assert!(
        code_status.is_some(),
        "the redemption row and its code stay: identifiers only"
    );
    assert_eq!(scalar(&fixture, &format!("SELECT count(*) FROM genui.access_codes WHERE organization_id='{ORG}' AND code_id='{code_id}' AND note IS NULL")).await, 1);
    assert_eq!(scalar(&fixture, &format!("SELECT count(*) FROM genui.code_redemptions WHERE organization_id='{ORG}' AND code_id='{code_id}' AND principal_id='{nora}'")).await, 1);
    check(
        &mut checks,
        "a member admitted through the storage admission path with a single-use code whose note is their name (recheck MAJOR-1): before the erasure the admin overview shows the display name and the note; after remove and erase the same row shows no name and no note, the code's note is NULL, and the redemption row (identifiers and times) stays",
    );

    // A repeat is harmless; an active member and a wrong confirmation refuse.
    let events = scalar(
        &fixture,
        &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}'"),
    )
    .await;
    let again = operator(
        &fixture,
        &[
            "erase-member",
            "--organization",
            ORG,
            "--principal",
            ERASED,
            "--confirm",
            ERASED,
        ],
    );
    assert_eq!(again["changed"], false);
    assert_eq!(again["rows_deleted"], 0);
    assert!(again["provider_subject"].is_null());
    refused_for(
        &operator_as(
            &fixture,
            "genui_migration",
            "synthetic-migration",
            &[
                "erase-member",
                "--organization",
                ORG,
                "--principal",
                OTHER_OWNER,
                "--confirm",
                ERASED,
            ],
        ),
        "confirm_mismatch",
    );
    assert_eq!(
        scalar(
            &fixture,
            &format!("SELECT count(*) FROM genui.audit_events WHERE organization_id='{ORG}'")
        )
        .await,
        events
    );
    check(
        &mut checks,
        "a repeat finds nothing to do and appends nothing (the tombstoned admission is not matched again, review MAJOR-1); a confirmation that is not the principal id refuses before any connection",
    );

    // The last owner: with the seeded owner demoted, the sole revoked owner refuses until another owner exists.
    admit_member(&fixture, SOLE_OWNER, "owner");
    fixture.sql(&format!("UPDATE genui.memberships SET role='admin' WHERE organization_id='{ORG}' AND principal_id='{SEEDED_OWNER}'"), "genui");
    assert_eq!(
        scalar(&fixture, &format!("SELECT count(*) FROM genui.memberships WHERE organization_id='{ORG}' AND role='owner' AND status='active'")).await,
        1
    );
    operator(
        &fixture,
        &[
            "revoke-membership",
            "--organization",
            ORG,
            "--principal",
            SOLE_OWNER,
        ],
    );
    refused_for(
        &operator_as(
            &fixture,
            "genui_migration",
            "synthetic-migration",
            &[
                "erase-member",
                "--organization",
                ORG,
                "--principal",
                SOLE_OWNER,
                "--confirm",
                SOLE_OWNER,
            ],
        ),
        "last_owner",
    );
    assert_eq!(
        text(&fixture, &format!("SELECT role||':'||provider_subject FROM genui.memberships m JOIN genui.principals p USING (organization_id,principal_id) WHERE organization_id='{ORG}' AND principal_id='{SOLE_OWNER}'")).await,
        format!("owner:usr_{SOLE_OWNER}")
    );
    fixture.sql(&format!("UPDATE genui.memberships SET role='owner' WHERE organization_id='{ORG}' AND principal_id='{SEEDED_OWNER}'"), "genui");
    let erased_owner = operator(
        &fixture,
        &[
            "erase-member",
            "--organization",
            ORG,
            "--principal",
            SOLE_OWNER,
            "--confirm",
            SOLE_OWNER,
        ],
    );
    assert_eq!(erased_owner["changed"], true);
    assert_eq!(
        text(&fixture, &format!("SELECT role||':'||provider_subject FROM genui.memberships m JOIN genui.principals p USING (organization_id,principal_id) WHERE organization_id='{ORG}' AND principal_id='{SOLE_OWNER}'")).await,
        format!("member:erased:{SOLE_OWNER}")
    );
    check(
        &mut checks,
        "the last active owner refuses last_owner (nothing written) until another owner exists; then the erasure goes through",
    );

    // --- the chains verify ---------------------------------------------------------
    let out = operator(&fixture, &["verify", "--organization", ORG]);
    assert_eq!(out["verified"], true);
    check(
        &mut checks,
        "every chain of the organization, with the entitlement.extended and member.erased events in the operator chain, recomputes from genesis to its head",
    );

    stores.close().await.unwrap();
    if let Some(path) = std::env::var_os("GENUI_MEMBER_LIFECYCLE_REPORT") {
        std::fs::write(path, serde_json::to_vec_pretty(&json!({"schema_version":1,"scope":"Membership lifecycle (CLASS-CONTINUATION-PLAN §2.2/§2.3; APP-229, APP-230; migration 0026): the never-lowering entitlement extension that revives a lapse, and the per-member erasure that keeps the principal and the entries made in others' apps nameless","postgres_image":super::qualification::IMAGE,"server_version":fixture.server_version,"checks":checks,"passed":true,"limits":["Synthetic local password authentication is not RDS IAM.","Sign-in itself is not driven through the hosted provider: the campaign applies the exact membership/entitlement clause of sessions.rs and proves the sponsored guest share through storage's own path.","The S3 sweeps of the erased member's objects are ops/promotion/admission.py's, proven against a fake AWS in ops/promotion/test_admission.py.","The 25 -> 26 migration and the refusals below it are app/runtime/test_admission_operator.py's LifecycleMigrationTests."]})).unwrap()).unwrap();
    }
    println!("member-lifecycle campaign: {} checks passed", checks.len());
}
