//! Real storage regressions reused by the composer campaign.
use super::{
    definition_qualification::{request, AUTHOR},
    qualification::Fixture,
    qualification_cases::{check, ORG, OTHER, PRINCIPAL},
    *,
};
use crate::composer::{plan, routes::Composed};
use serde_json::{json, Value};

async fn publish(
    stores: &Stores,
    member: &TrustedRequest,
    app: &str,
    before: &WorkPresentation,
    content: Value,
) -> String {
    let admitted = plan::admit(&content, member.organization(), app).unwrap();
    let draft = stores
        .workspace
        .create_definition_revision(member, app, &admitted)
        .await
        .unwrap();
    let PublishResult::Published(published) = stores
        .control
        .publish(member, app, &draft.revision, &before.policy)
        .await
        .unwrap()
    else {
        panic!("fixture publication")
    };
    published.publication_id
}
fn data(bytes: &[u8]) -> Value {
    let mut v = crate::admission::decode(bytes).unwrap();
    v.as_object_mut().unwrap().remove("publication_id");
    v.as_object_mut().unwrap().remove("version");
    v
}
pub(super) async fn run(
    fixture: &Fixture,
    stores: &Stores,
    member: &TrustedRequest,
    first: &Composed,
    second: &Composed,
    checks: &mut Vec<Value>,
) {
    let (app, work) = (&first.app, &first.work);
    let before = stores
        .workspace
        .work_presentation(member, app, work)
        .await
        .unwrap();
    assert!(before.can_edit);
    let command = CommandRequest {
        app: app.clone(),
        work: work.clone(),
        publication: before.publication.clone(),
        command: "add".into(),
        schema: "request".into(),
        schema_version_expected: 1,
        record: "00000000-0000-4000-8000-000000000155".into(),
        expected_record_version: 0,
        expected_work_version: before.version,
        values: json!([
            {"field_id":"item","value":{"type":"text","value":"Monitor"}},
            {"field_id":"requester","value":{"type":"text","value":"Synthetic requester"}},
            {"field_id":"notes","value":{"type":"null"}}
        ]),
        idempotency_key: "00000000000000000000000000000155".into(),
    };
    assert!(matches!(
        stores.data.commit_record(member, &command).await.unwrap(),
        CommandResult::Committed(_)
    ));
    let record_before = stores.data.list_records(member, app, work).await.unwrap();
    let saved = stores.workspace.read_work(member, app, work).await.unwrap();
    let sibling = stores
        .workspace
        .read_work(member, &second.app, &second.work)
        .await
        .unwrap();
    let mut content = before.content.clone();
    content["presentation"]["theme"]["accent"] = json!("violet");
    let left = publish(stores, member, app, &before, content.clone()).await;
    content["presentation"]["theme"]["accent"] = json!("amber");
    let right = publish(stores, member, app, &before, content.clone()).await;
    assert_eq!(
        stores
            .workspace
            .adopt_presentation(member, &second.app, &second.work, &before, &left)
            .await,
        Err(Error::Denied)
    );
    let foreign = request(stores, OTHER, PRINCIPAL, 1);
    assert!(matches!(
        stores
            .workspace
            .work_presentation(&foreign, app, work)
            .await,
        Err(Error::Denied)
    ));
    // 2026-12-03 composed-app closure (APP-157 box 3): an active member of
    // the same organization who does not own the app. With no grant on this
    // work they are refused at the first gate of both calls, the record-read
    // precheck, before any presentation rule is asked.
    let unrelated = request(stores, ORG, AUTHOR, 1);
    assert!(matches!(
        stores
            .workspace
            .work_presentation(&unrelated, app, work)
            .await,
        Err(Error::Denied)
    ));
    for candidate in [&left, &right] {
        assert_eq!(
            stores
                .workspace
                .adopt_presentation(&unrelated, app, work, &before, candidate)
                .await,
            Err(Error::Denied)
        );
    }
    // The stronger case: the owner shares the work with that member as a
    // contributor, so the record-read gate now passes (the read below
    // answers). The presentation rules themselves must refuse: the reader is
    // not offered the editor (not the owner principal), and replaying the
    // owner's exact premises adopts neither publication (edit authority,
    // then the owner and publication-author comparisons). The work is read
    // back unchanged below.
    stores
        .workspace
        .share_work(
            member,
            app,
            work,
            Audience::Member(AUTHOR),
            ShareRole::Contributor,
            ShareMode::Set,
        )
        .await
        .unwrap();
    let seen = stores
        .workspace
        .work_presentation(&unrelated, app, work)
        .await
        .expect("a contributor shared in reads the work's presentation");
    assert!(
        !seen.can_edit,
        "a contributor who is not the owner is not offered the editor"
    );
    assert_eq!(
        (&seen.publication, seen.version, &seen.digest),
        (&before.publication, before.version, &before.digest)
    );
    for candidate in [&left, &right] {
        assert_eq!(
            stores
                .workspace
                .adopt_presentation(&unrelated, app, work, &before, candidate)
                .await,
            Err(Error::Denied)
        );
        // Their own honest read (`can_edit` false) is refused as well.
        assert_eq!(
            stores
                .workspace
                .adopt_presentation(&unrelated, app, work, &seen, candidate)
                .await,
            Err(Error::Denied)
        );
    }
    assert_eq!(
        stores
            .workspace
            .work_presentation(member, app, work)
            .await
            .map(|now| (now.publication, now.version, now.digest)),
        Ok((
            before.publication.clone(),
            before.version,
            before.digest.clone()
        ))
    );
    let (a, b) = tokio::join!(
        stores
            .workspace
            .adopt_presentation(member, app, work, &before, &left),
        stores
            .workspace
            .adopt_presentation(member, app, work, &before, &right)
    );
    assert!(
        matches!((&a, &b), (Ok(true), Ok(false)) | (Ok(false), Ok(true))),
        "adoption race: {a:?} / {b:?}"
    );
    let after = stores.workspace.read_work(member, app, work).await.unwrap();
    assert_eq!(after.version, before.version + 1);
    assert_eq!(
        stores
            .data
            .list_records(member, app, work)
            .await
            .unwrap()
            .records,
        record_before.records
    );
    assert_eq!(data(&saved.canonical), data(&after.canonical));
    assert_eq!(
        stores
            .workspace
            .read_work(member, &second.app, &second.work)
            .await
            .unwrap(),
        sibling
    );
    assert!(!stores
        .workspace
        .adopt_presentation(member, app, work, &before, &left)
        .await
        .unwrap());
    check(checks,"APP-155/157: two admitted presentation publications race for one exact work; one adoption wins, one remains unused, stale/sibling/foreign premises refuse; collections, bindings, source dependencies, sibling and record identity remain unchanged");
    let before = stores
        .workspace
        .work_presentation(member, app, work)
        .await
        .unwrap();
    let mut changed_data = before.content.clone();
    changed_data["title"] = json!("Not presentation");
    let wrong = publish(stores, member, app, &before, changed_data).await;
    assert_eq!(
        stores
            .workspace
            .adopt_presentation(member, app, work, &before, &wrong)
            .await,
        Err(Error::Denied)
    );
    assert_eq!(
        stores.workspace.read_work(member, app, work).await.unwrap(),
        after
    );
    let candidate = publish(stores, member, app, &before, content.clone()).await;
    let operator = fixture.operator().await;
    let policy_version:i64=operator.client.query_one("SELECT (max(policy_version)+1)::bigint FROM genui.publication_policies WHERE organization_id=$1::text::uuid AND policy_id=$2::text::uuid",&[&ORG,&before.policy]).await.unwrap().get(0);
    operator.client.execute("INSERT INTO genui.publication_policies(organization_id,policy_id,policy_version,kind) VALUES($1::text::uuid,$2::text::uuid,$3::bigint,'independent_review')",&[&ORG,&before.policy,&policy_version]).await.unwrap();
    assert!(
        !stores
            .workspace
            .work_presentation(member, app, work)
            .await
            .unwrap()
            .can_edit
    );
    assert_eq!(
        stores
            .workspace
            .adopt_presentation(member, app, work, &before, &candidate)
            .await,
        Err(Error::Denied)
    );
    operator.client.execute("DELETE FROM genui.publication_policies WHERE organization_id=$1::text::uuid AND policy_id=$2::text::uuid AND policy_version=$3::bigint",&[&ORG,&before.policy,&policy_version]).await.unwrap();
    assert_eq!(
        stores.workspace.read_work(member, app, work).await.unwrap(),
        after
    );
    check(checks,"APP-156: admission alone never authorizes adopting changed data/schema content; current publication policy change after publishing refuses adoption and hides the editor without modifying saved work");
    // Prove the post-lock entitlement recheck with an actually waiting writer.
    operator.client.batch_execute("BEGIN").await.unwrap();
    operator.client.query_one("SELECT version FROM genui.saved_work WHERE organization_id=$1::text::uuid AND app_id=$2::text::uuid AND work_id=$3::text::uuid FOR UPDATE",&[&ORG,app,work]).await.unwrap();
    let pending = stores
        .workspace
        .adopt_presentation(member, app, work, &before, &candidate);
    tokio::pin!(pending);
    let mut waiting = 0_i64;
    for _ in 0..40 {
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(10), &mut pending)
                .await
                .is_err()
        );
        waiting=operator.client.query_one("SELECT count(*) FROM pg_locks waiting JOIN pg_locks held USING(locktype,transactionid) WHERE waiting.locktype='transactionid' AND NOT waiting.granted AND held.pid=pg_backend_pid() AND held.granted",&[]).await.unwrap().get(0);
        if waiting == 1 {
            break;
        }
    }
    assert_eq!(waiting, 1);
    operator.client.execute("UPDATE genui.entitlements SET expires_at=starts_at+interval '1 millisecond' WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid",&[&ORG,&member.principal()]).await.unwrap();
    operator.client.batch_execute("COMMIT").await.unwrap();
    assert_eq!(pending.await, Err(Error::Denied));
    operator.client.execute("UPDATE genui.entitlements SET expires_at='2036-10-01T00:00:00Z' WHERE organization_id=$1::text::uuid AND principal_id=$2::text::uuid",&[&ORG,&member.principal()]).await.unwrap();
    assert_eq!(
        stores.workspace.read_work(member, app, work).await.unwrap(),
        after
    );
    check(checks,"APP-155: actual row-lock wait followed by entitlement expiry denies presentation adoption and leaves work unchanged");

    // APP-170 (contract edition impl-2026-12-03.2): a saved design hides a
    // component for everyone. Hiding is appearance: it changes no grant, no
    // record, no binding and no command, and showing the component again
    // returns the exact earlier definition with everything filed meanwhile.
    let shown = stores
        .workspace
        .work_presentation(member, app, work)
        .await
        .unwrap();
    assert!(shown.can_edit);
    assert!(shown.content["presentation"].get("hidden").is_none());
    let grants_shown = grants(fixture).await;
    assert_eq!(hidden_in_use(fixture).await, []);
    assert_eq!(hidden_stored(fixture).await, 0);
    let records_shown = stores.data.list_records(member, app, work).await.unwrap();
    let work_shown = stores.workspace.read_work(member, app, work).await.unwrap();
    // The form leaves its button for a section; then the design hides it.
    let mut hiding = shown.content.clone();
    hiding["presentation"]["actions"] = json!([]);
    hiding["presentation"]["sections"] = json!([{"id":"overview","components":["guide","add"]}]);
    hiding["presentation"]["hidden"] = json!(["add"]);
    for (refused, why) in [
        (json!(["add", "guide"]), "a page that shows nothing"),
        (json!(["missing"]), "a component the app does not have"),
        (json!(["guide", "add"]), "a second encoding of one list"),
        (json!([]), "an empty list"),
    ] {
        let mut content = hiding.clone();
        content["presentation"]["hidden"] = refused;
        assert!(
            plan::admit(&content, member.organization(), app).is_err(),
            "{why}"
        );
    }
    let mut targeted = shown.content.clone();
    targeted["presentation"]["hidden"] = json!(["add"]);
    assert!(
        plan::admit(&targeted, member.organization(), app).is_err(),
        "a hidden component a button still opens"
    );
    let hidden_publication = publish(stores, member, app, &shown, hiding.clone()).await;
    assert!(stores
        .workspace
        .adopt_presentation(member, app, work, &shown, &hidden_publication)
        .await
        .unwrap());
    let hidden = stores
        .workspace
        .work_presentation(member, app, work)
        .await
        .unwrap();
    assert_eq!(hidden.content["presentation"]["hidden"], json!(["add"]));
    assert_eq!(hidden.version, shown.version + 1);
    // The rollback precondition's query names exactly this work while it is
    // on the hiding design.
    assert_eq!(
        hidden_in_use(fixture).await,
        [(
            app.to_owned(),
            Some(work.to_owned()),
            hidden_publication.clone()
        )]
    );
    assert_eq!(hidden_stored(fixture).await, 1);
    assert_eq!(hidden.content["commands"], shown.content["commands"]);
    assert_eq!(hidden.content["views"], shown.content["views"]);
    assert_eq!(
        stores
            .data
            .list_records(member, app, work)
            .await
            .unwrap()
            .records,
        records_shown.records
    );
    assert_eq!(
        data(&work_shown.canonical),
        data(
            &stores
                .workspace
                .read_work(member, app, work)
                .await
                .unwrap()
                .canonical
        )
    );
    assert_eq!(grants(fixture).await, grants_shown);
    // Hiding grants nothing and takes nothing away: the foreign caller is
    // still refused, and the hidden form's command still commits for the
    // member under the same authority as before.
    assert!(matches!(
        stores
            .workspace
            .work_presentation(&foreign, app, work)
            .await,
        Err(Error::Denied)
    ));
    assert!(stores.data.list_records(&foreign, app, work).await.is_err());
    let while_hidden = CommandRequest {
        publication: hidden.publication.clone(),
        record: "00000000-0000-4000-8000-000000000170".into(),
        expected_work_version: hidden.version,
        idempotency_key: "00000000000000000000000000000170".into(),
        ..command
    };
    assert!(!matches!(
        stores.data.commit_record(&foreign, &while_hidden).await,
        Ok(CommandResult::Committed(_))
    ));
    assert!(matches!(
        stores
            .data
            .commit_record(member, &while_hidden)
            .await
            .unwrap(),
        CommandResult::Committed(_)
    ));
    let records_hidden = stores.data.list_records(member, app, work).await.unwrap();
    assert_eq!(
        records_hidden.records.len(),
        records_shown.records.len() + 1
    );
    // Show it again: the earlier content, byte for byte, so the same digest.
    let showing = publish(stores, member, app, &hidden, shown.content.clone()).await;
    assert!(stores
        .workspace
        .adopt_presentation(member, app, work, &hidden, &showing)
        .await
        .unwrap());
    let again = stores
        .workspace
        .work_presentation(member, app, work)
        .await
        .unwrap();
    assert_eq!(again.content, shown.content);
    assert_eq!(again.digest, shown.digest);
    assert_eq!(again.version, shown.version + 2);
    // Saving the design with nothing hidden clears the rollback precondition:
    // no read reaches the hiding revision any more. The revision itself stays
    // stored (revisions are never deleted), which is why the precondition
    // counts the ones in use and not every stored one.
    assert_eq!(hidden_in_use(fixture).await, []);
    assert_eq!(hidden_stored(fixture).await, 1);
    assert_eq!(
        stores
            .data
            .list_records(member, app, work)
            .await
            .unwrap()
            .records,
        records_hidden.records
    );
    assert_eq!(grants(fixture).await, grants_shown);
    assert_eq!(
        stores
            .workspace
            .read_work(member, &second.app, &second.work)
            .await
            .unwrap(),
        sibling
    );
    check(checks,"APP-170: a saved design that hides a component adopts as a presentation-only publication; admission refuses an empty page, an unknown or unordered list and a hidden button target; hiding and showing again leave every permission, share, entitlement and membership row, every binding, collection and record unchanged; the hidden form's command still commits for the member and never for a foreign caller; showing again restores the earlier definition digest with the record filed while hidden; the edition's read-only rollback query lists the work exactly while its design hides a component and nothing after, with the hiding revision still stored");
}

/// The read-only rollback precondition of contract edition
/// `impl-2026-12-03.2`, character for character the statement
/// `contracts/README.md` gives the operator (`contracts/test_contracts.py`
/// `test_readme_gives_the_rollback_query_the_composer_campaign_runs` holds the
/// two together). It lists every publication whose design carries `hidden`
/// and that a read still reaches: one a saved work is bound to, or the newest
/// of its app. A revision no work is bound to any more stays stored and is
/// not listed.
const HIDDEN_IN_USE: &str = "SELECT p.app_id::text, w.work_id::text, p.publication_id::text
  FROM genui.publications p
  JOIN genui.definition_revisions r
    ON r.organization_id = p.organization_id AND r.app_id = p.app_id
   AND r.revision_id = p.definition_revision_id
  LEFT JOIN genui.saved_work w
    ON w.organization_id = p.organization_id AND w.app_id = p.app_id
   AND w.publication_id = p.publication_id
 WHERE p.organization_id = '<organization id>'
   AND (convert_from(r.canonical_content, 'UTF8')::jsonb -> 'presentation') ? 'hidden'
   AND (w.work_id IS NOT NULL
        OR p.publication_sequence = (SELECT max(l.publication_sequence)
                                       FROM genui.publications l
                                      WHERE l.organization_id = p.organization_id
                                        AND l.app_id = p.app_id))
 ORDER BY 1, 2, 3;";
/// [`HIDDEN_IN_USE`] for the fixture organization, run the way the README
/// tells the operator to: in a read-only transaction, as `genui_owner`, under
/// the organization's scope. Returns `(app, work, publication)`.
async fn hidden_in_use(fixture: &Fixture) -> Vec<(String, Option<String>, String)> {
    let operator = fixture.operator().await;
    operator
        .client
        .batch_execute(&format!("BEGIN TRANSACTION READ ONLY; SET LOCAL ROLE genui_owner; SELECT set_config('genui.organization_id', '{ORG}', true)"))
        .await
        .unwrap();
    let rows = operator
        .client
        .query(&HIDDEN_IN_USE.replace("<organization id>", ORG), &[])
        .await
        .unwrap()
        .iter()
        .map(|row| (row.get(0), row.get(1), row.get(2)))
        .collect();
    operator.client.batch_execute("ROLLBACK").await.unwrap();
    rows
}
/// Every stored revision of the fixture organization whose design carries
/// `hidden`, in use or not.
async fn hidden_stored(fixture: &Fixture) -> i64 {
    fixture
        .operator()
        .await
        .client
        .query_one("SELECT count(*) FROM genui.definition_revisions WHERE organization_id=$1::text::uuid AND (convert_from(canonical_content,'UTF8')::jsonb -> 'presentation') ? 'hidden'", &[&ORG])
        .await
        .unwrap()
        .get(0)
}
/// Every row that grants access in the fixture database, table by table: the
/// app, work and source permissions, entitlements, memberships (which carry
/// the organization role since migration 0025) and both kinds of share.
async fn grants(fixture: &Fixture) -> String {
    let operator = fixture.operator().await;
    let mut all = String::new();
    for table in [
        "app_permissions",
        "work_permissions",
        "source_permissions",
        "entitlements",
        "memberships",
        "work_shares",
        "live_work_shares",
    ] {
        let digest: String = operator
            .client
            .query_one(
                &format!("SELECT md5(coalesce(string_agg(t::text,'|' ORDER BY t::text),'')) || ':' || count(*)::text FROM genui.{table} t"),
                &[],
            )
            .await
            .unwrap()
            .get(0);
        all.push_str(table);
        all.push('=');
        all.push_str(&digest);
        all.push(';');
    }
    all
}
