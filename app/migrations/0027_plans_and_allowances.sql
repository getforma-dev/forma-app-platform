-- Release I: plans and allowances as data (docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md;
-- APP-222 part B, APP-239; with two repairs to 0026's erase_member from the final
-- recheck of PR #163).
--
-- What this migration adds:
--   * genui.organization_allowances: one row per organization and allowance
--     key, written only by the operator (`set-allowance`, as genui_owner under
--     organization scope, D7.19) with one `allowance.set` event on the operator
--     chain per changed key; `set_event_id` names that event (no foreign key,
--     D7.8: a referential check row-locks the event, and no role may). The key
--     is format-checked only (design D6): the closed key list and each key's
--     range live in the operator (ALLOWANCE_KEYS) and the service
--     (AllowanceKey), and a test compares the two.
--   * genui.model_usage_org_daily and genui.model_usage_daily: the durable AI
--     usage ledger. One row per organization and UTC day (the totals the
--     organization's cap is judged on), and one per member, source and model
--     (design D14: the model is in the key from the start). `calls` counts
--     admitted calls, not answered ones (D4); tokens are added after a reply.
--     An allowance ledger, not an invoice source.
--   * genui_private.model_usage_deployment_daily: one row per UTC day for the
--     whole deployment (design D3), beside code_index and handle_index: no
--     tenant column, no RLS, no application role granted anything; `ceiling`
--     records the limit the service last passed so the operator can print it.
--   * Three SECURITY DEFINER STRICT functions owned by genui_admit (design D5:
--     no new role), EXECUTE for genui_workspace only, and for `allowance` also
--     genui_owner (the operator reads through it):
--       - allowance(p_org,p_key) RETURNS bigint, STABLE: the organization's
--         stored value for one key, or NULL. The ONLY place an allowance is
--         resolved in SQL: no other function body names
--         genui.organization_allowances (the qualifier checks it), so a later
--         plan arm is one body, restated once (design 4.6).
--       - admit_model_call(p_org,p_principal,p_source,p_model,p_member_default,
--         p_org_default,p_deployment_limit): judges the member's allowance,
--         the organization's cap and the deployment ceiling in one
--         transaction and counts the call on all three or on none. Outcomes:
--         admitted, member_limit, organization_limit, deployment_limit,
--         organization_inactive, member_inactive; no row when the scope is not
--         p_org's or an argument is out of range. It never raises for a
--         refusal and nothing is given back (D4). It reports the 80 and 100 %
--         thresholds a count has just reached, per scope, each once a day
--         with no stored marker (counts only rise, and each row's update is
--         serialized by its lock).
--       - record_model_usage(p_org,p_principal,p_day,p_source,p_model,
--         p_input_tokens,p_output_tokens) RETURNS boolean: adds a reply's
--         tokens to the organization's row and then the member's row; false
--         with nothing written when either row is missing or a count is
--         outside 0 to 10,000,000; NULL when the scope is not p_org's. It
--         never creates a row and never changes `calls`.
--     ONE LOCK ORDER for every writer of the usage tables: organizations FOR
--     SHARE, the membership FOR SHARE, the organization's day row, the
--     deployment's day row, the member's rows. A writer may skip a step and
--     never takes an earlier lock while holding a later one. admit_model_call
--     takes all five; record_model_usage the organization, the organization's
--     day row and the member's row; erase_member holds the membership FOR
--     UPDATE and deletes the member's rows without ever taking a day row. No
--     audit head is taken (D13: usage is not written to the chains).
--   * `allowance.set` joins D7.8's closed operator list (operator_chain,
--     restated whole from 0026's list).
--
-- Functions restated in place (CREATE OR REPLACE under the function's own
-- owner; same signature, result, attributes and EXECUTE grants; each body
-- copied from the newest earlier migration that defines it):
--   * admit_redemption (genui_admit), from 0025's body. ONE expression
--     changes: the new entitlement's expires_at is now() plus the
--     organization's `membership_days` allowance (through
--     genui_private.allowance), 30 when there is no row or the value is
--     outside 1 to 400. The membership insert keeps `role = v_code.role`
--     (ADR-021): a body taken from 0023 would drop it.
--   * erase_member (genui_owner), from 0026's body. Three differences:
--       1. design D8: the pair `model_usage_daily`, `principal_id=$2` joins
--          the walk, so the member's per-day usage rows go; the
--          organization's day totals stay and name nobody.
--       2. PR #163 recheck MINOR: another member's card or pinned Ask answer
--          over what goes is deleted with its text. A pinned answer keeps
--          the question, the answer and its references in `spec` and names
--          the works it cites only in the arrays read_apps and read_works
--          (its app_id is NULL when it spans several works), so the walk's
--          scalar columns never saw it. The member_cards predicate now also
--          matches read_apps overlapping the member's apps, read_works
--          overlapping every work that goes (v_gone: those in the member's
--          apps and those outside), and any card whose `spec` bytes name a
--          file that goes (a file answer keeps its `file_source` only inside
--          `spec`; the match is on the file id's text, which cannot collide).
--          The listing already hid such a card from everyone (the reader
--          holds no record_read on a deleted work); now its text is gone too.
--       3. PR #163 recheck MINOR: a single-use code issued for the same
--          person that nobody redeemed (a first code that expired or was
--          lost before a second was issued) loses its note and its
--          provider_invitations rows too, once it has ended (PR #193 review
--          MAJOR): no longer redeemable (revoked, or past expires_at) and
--          every invitation of it settled (each create failed or the code
--          has a confirmed revoke, and no revoke is unconfirmed). Those rows
--          are the only ledger of the remote invitation, so while any such
--          code is live the function refuses with the new outcome
--          `sibling_code_live` before any write, its report naming the
--          codes (`code_ids`); the runbook revokes each code, reconciles
--          until its revoke is confirmed, and runs the erasure again. "The same person" is judged by the
--          one link the schema holds: an invitation row whose
--          intended_email_digest equals that of an invitation of a
--          single-use code the member redeemed. A code issued with no
--          provider invitation, or for a different address, is not
--          reachable from SQL and stays the runbook's by-hand step. A code
--          someone else redeemed is never touched.
--     The report gains `file_ids` and `code_ids` for the caller's proofs.
--
-- The catalog bound moves with this migration (design D10): 0027's objects
-- pass the 786,432-byte projection bound's 80 % guard, so catalog-query.json
-- (max_output_bytes and the SQL literal), BOUND in catalog.rs and
-- CATALOG_BOUND in runtime.py move together to 1,048,576, as 0003 and 0017
-- moved them (ADR-007 D7.12).
--
-- Recorded in ADR-007 (amendment 2026-12-03: one operator kind, three
-- genui_admit definers of which `allowance` is also executable by
-- genui_owner, the bound, the operator's write of organization_allowances).
-- Executed only by the checksummed, transactional migration runner (D7.12).
SET LOCAL ROLE genui_owner;

-- D7.12: each migration 000k ALTERs both version CHECKs to BETWEEN 1 AND k.
ALTER TABLE genui_meta.schema_version DROP CONSTRAINT schema_version_version_check,
 ADD CONSTRAINT schema_version_version_check CHECK (version BETWEEN 1 AND 27);
ALTER TABLE genui_meta.schema_migrations DROP CONSTRAINT schema_migrations_version_check,
 ADD CONSTRAINT schema_migrations_version_check CHECK (version BETWEEN 1 AND 27);

-- (a) The allowance rows and the usage ledger.
CREATE TABLE genui.organization_allowances (
 organization_id uuid NOT NULL REFERENCES genui.organizations,
 key text NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{2,62}$'),
 value bigint NOT NULL CHECK (value BETWEEN 0 AND 9007199254740991),
 set_event_id uuid NOT NULL,
 set_at timestamptz NOT NULL,
 PRIMARY KEY (organization_id,key)
);
CREATE TABLE genui.model_usage_org_daily (
 organization_id uuid NOT NULL REFERENCES genui.organizations,
 day date NOT NULL,
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991),
 input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens BETWEEN 0 AND 9007199254740991),
 output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens BETWEEN 0 AND 9007199254740991),
 PRIMARY KEY (organization_id,day)
);
CREATE TABLE genui.model_usage_daily (
 organization_id uuid NOT NULL, day date NOT NULL, principal_id uuid NOT NULL,
 source text NOT NULL CHECK (source ~ '^[a-z][a-z0-9_]{1,30}$'),
 model text NOT NULL CHECK (model ~ '^[a-z0-9][a-z0-9._:-]{1,62}$'),
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991),
 input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens BETWEEN 0 AND 9007199254740991),
 output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens BETWEEN 0 AND 9007199254740991),
 PRIMARY KEY (organization_id,day,principal_id,source,model),
 FOREIGN KEY (organization_id,day) REFERENCES genui.model_usage_org_daily,
 FOREIGN KEY (organization_id,principal_id) REFERENCES genui.memberships
);
CREATE TABLE genui_private.model_usage_deployment_daily (
 day date PRIMARY KEY,
 calls bigint NOT NULL CHECK (calls BETWEEN 0 AND 9007199254740991),
 ceiling bigint NOT NULL CHECK (ceiling BETWEEN 0 AND 9007199254740991)
);

-- D7.3: every new genui relation states ENABLE/FORCE RLS and tenant_scope here.
DO $$
DECLARE t text;
BEGIN
 FOREACH t IN ARRAY ARRAY['organization_allowances','model_usage_org_daily','model_usage_daily'] LOOP
  EXECUTE format('ALTER TABLE genui.%I ENABLE ROW LEVEL SECURITY',t);
  EXECUTE format('ALTER TABLE genui.%I FORCE ROW LEVEL SECURITY',t);
  EXECUTE format('CREATE POLICY tenant_scope ON genui.%I USING (organization_id = nullif(current_setting(''genui.organization_id'',true),'''')::uuid) WITH CHECK (organization_id = nullif(current_setting(''genui.organization_id'',true),'''')::uuid)',t);
 END LOOP;
END $$;

-- (b) Grants, by column (D7.1 A4, D7.3); nothing at table level. The
-- allowance rows are read only through genui_private.allowance: no
-- application role holds anything on the table. The workspace reads the two
-- tenant usage tables (who inside the organization sees whose numbers is
-- decided in Rust under the member fence) and can never write them. No role
-- is granted DELETE on a usage table. The memberships read of step 1 uses
-- columns genui_admit already holds (0003: organization_id, principal_id and
-- the lock-enabling UPDATE(membership_epoch); 0008: status).
GRANT SELECT(organization_id,key,value) ON genui.organization_allowances TO genui_admit;
GRANT SELECT(organization_id,day,calls,input_tokens,output_tokens),INSERT(organization_id,day,calls),
 UPDATE(calls,input_tokens,output_tokens) ON genui.model_usage_org_daily TO genui_admit;
GRANT SELECT(organization_id,day,principal_id,source,model,calls,input_tokens,output_tokens),
 INSERT(organization_id,day,principal_id,source,model,calls),UPDATE(calls,input_tokens,output_tokens) ON genui.model_usage_daily TO genui_admit;
GRANT SELECT(day,calls,ceiling),INSERT(day,calls,ceiling),UPDATE(calls,ceiling) ON genui_private.model_usage_deployment_daily TO genui_admit;
GRANT SELECT(organization_id,day,calls,input_tokens,output_tokens) ON genui.model_usage_org_daily TO genui_workspace;
GRANT SELECT(organization_id,day,principal_id,source,model,calls,input_tokens,output_tokens) ON genui.model_usage_daily TO genui_workspace;

-- (c) D7.8 role binding, restated whole: the operator chain carries `allowance.set`.
ALTER POLICY operator_chain ON genui.audit_events
 WITH CHECK (writer_role = 'operator' AND kind = ANY (ARRAY['organization.provisioned','handle.rotated',
  'code.issued','code.revoked','code.extended','membership.revoked','entitlement.revoked','permission.granted',
  'permission.revoked','creator_authority.revoked','provider.invitation.created','provider.invitation.reconciled',
  'provider.invitation.revoked','source_revision.registered','work.seeded','provider_tenant.bound','app.seeded',
  'membership.role_changed','entitlement.extended','member.erased','allowance.set']));

-- (d) The definers, created and replaced as their owner (genui_migration may
-- SET ROLE genui_admit, never inherit it); CREATE on genui_private is granted
-- for this block only and revoked below (as 0003, 0008, 0023 and 0025 did).
GRANT CREATE ON SCHEMA genui_private TO genui_admit;
RESET ROLE;
SET LOCAL ROLE genui_admit;

CREATE FUNCTION genui_private.allowance(p_org uuid,p_key text) RETURNS bigint
 LANGUAGE plpgsql SECURITY DEFINER STRICT STABLE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text THEN RETURN NULL; END IF;
 -- The organization's row, else NULL: the reader holds the default. A plan arm is added here.
 RETURN (SELECT a.value FROM genui.organization_allowances a WHERE a.organization_id=p_org AND a.key=p_key);
END $$;

CREATE FUNCTION genui_private.admit_model_call(p_org uuid,p_principal uuid,p_source text,p_model text,p_member_default bigint,p_org_default bigint,p_deployment_limit bigint)
 RETURNS TABLE(outcome text,day date,member_calls bigint,member_limit bigint,organization_calls bigint,organization_limit bigint,
  member_thresholds integer[],organization_thresholds integer[],deployment_thresholds integer[])
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
#variable_conflict use_column
DECLARE o_status text; m_status text; v_day date; v_member bigint; v_org bigint; v_mlimit bigint; v_olimit bigint; v_dep bigint;
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text
  OR p_source !~ '^[a-z][a-z0-9_]{1,30}$' OR p_model !~ '^[a-z0-9][a-z0-9._:-]{1,62}$'
  OR p_member_default NOT BETWEEN 0 AND 9007199254740991 OR p_org_default NOT BETWEEN 0 AND 9007199254740991
  OR p_deployment_limit NOT BETWEEN 0 AND 9007199254740991 THEN RETURN; END IF;
 -- Step 1. The organization, then the membership, both FOR SHARE: an erasure in
 -- flight holds the membership FOR UPDATE, so no usage row is written for a
 -- member after their erasure commits.
 SELECT o.status INTO o_status FROM genui.organizations o WHERE o.organization_id=p_org FOR SHARE;
 IF NOT FOUND OR o_status<>'active' THEN
  RETURN QUERY SELECT 'organization_inactive'::text,NULL::date,NULL::bigint,NULL::bigint,NULL::bigint,NULL::bigint,NULL::integer[],NULL::integer[],NULL::integer[]; RETURN;
 END IF;
 SELECT m.status INTO m_status FROM genui.memberships m WHERE m.organization_id=p_org AND m.principal_id=p_principal FOR SHARE;
 IF NOT FOUND OR m_status<>'active' THEN
  RETURN QUERY SELECT 'member_inactive'::text,NULL::date,NULL::bigint,NULL::bigint,NULL::bigint,NULL::bigint,NULL::integer[],NULL::integer[],NULL::integer[]; RETURN;
 END IF;
 -- Step 2. The database clock is the one clock: two tasks agree on midnight.
 v_day:=(now() AT TIME ZONE 'UTC')::date;
 -- Step 3. The organization's value, else the service's deployment default.
 v_mlimit:=coalesce(genui_private.allowance(p_org,'ai_calls_per_member_per_day'),p_member_default);
 v_olimit:=coalesce(genui_private.allowance(p_org,'ai_calls_per_day'),p_org_default);
 -- Step 4. The organization's day row, FOR UPDATE: it serializes every
 -- admission of one organization, so the next two reads are exact.
 INSERT INTO genui.model_usage_org_daily(organization_id,day,calls) VALUES (p_org,v_day,0) ON CONFLICT (organization_id,day) DO NOTHING;
 SELECT u.calls INTO v_org FROM genui.model_usage_org_daily u WHERE u.organization_id=p_org AND u.day=v_day FOR UPDATE;
 -- Step 5. The member is judged first, then the organization.
 SELECT coalesce(sum(u.calls),0)::bigint INTO v_member FROM genui.model_usage_daily u
  WHERE u.organization_id=p_org AND u.day=v_day AND u.principal_id=p_principal;
 IF v_member>=v_mlimit THEN
  RETURN QUERY SELECT 'member_limit'::text,v_day,v_member,v_mlimit,v_org,v_olimit,'{}'::integer[],'{}'::integer[],'{}'::integer[]; RETURN;
 END IF;
 IF v_org>=v_olimit THEN
  RETURN QUERY SELECT 'organization_limit'::text,v_day,v_member,v_mlimit,v_org,v_olimit,'{}'::integer[],'{}'::integer[],'{}'::integer[]; RETURN;
 END IF;
 -- Step 6. The deployment ceiling: one conditional upsert. Nothing has been
 -- counted yet, so a refusal here writes nothing.
 IF p_deployment_limit>0 THEN
  INSERT INTO genui_private.model_usage_deployment_daily AS d(day,calls,ceiling) VALUES (v_day,1,p_deployment_limit)
   ON CONFLICT (day) DO UPDATE SET calls=d.calls+1,ceiling=p_deployment_limit WHERE d.calls<p_deployment_limit
   RETURNING d.calls INTO v_dep;
 END IF;
 IF v_dep IS NULL THEN
  RETURN QUERY SELECT 'deployment_limit'::text,v_day,v_member,v_mlimit,v_org,v_olimit,'{}'::integer[],'{}'::integer[],'{}'::integer[]; RETURN;
 END IF;
 -- Step 7. Count the call: the organization's row, then the member's.
 UPDATE genui.model_usage_org_daily u SET calls=u.calls+1 WHERE u.organization_id=p_org AND u.day=v_day;
 INSERT INTO genui.model_usage_daily AS u(organization_id,day,principal_id,source,model,calls) VALUES (p_org,v_day,p_principal,p_source,p_model,1)
  ON CONFLICT (organization_id,day,principal_id,source,model) DO UPDATE SET calls=u.calls+1;
 -- Step 8. A threshold is reported when the count before was under it and the
 -- count after is at or over it.
 RETURN QUERY SELECT 'admitted'::text,v_day,v_member+1,v_mlimit,v_org+1,v_olimit,
  ARRAY(SELECT t FROM unnest(ARRAY[80,100]) t WHERE v_member*100<v_mlimit*t AND (v_member+1)*100>=v_mlimit*t ORDER BY t),
  ARRAY(SELECT t FROM unnest(ARRAY[80,100]) t WHERE v_org*100<v_olimit*t AND (v_org+1)*100>=v_olimit*t ORDER BY t),
  ARRAY(SELECT t FROM unnest(ARRAY[80,100]) t WHERE (v_dep-1)*100<p_deployment_limit*t AND v_dep*100>=p_deployment_limit*t ORDER BY t);
END $$;

CREATE FUNCTION genui_private.record_model_usage(p_org uuid,p_principal uuid,p_day date,p_source text,p_model text,p_input_tokens bigint,p_output_tokens bigint)
 RETURNS boolean
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
DECLARE o_status text;
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text THEN RETURN NULL; END IF;
 IF p_input_tokens NOT BETWEEN 0 AND 10000000 OR p_output_tokens NOT BETWEEN 0 AND 10000000 THEN RETURN false; END IF;
 SELECT o.status INTO o_status FROM genui.organizations o WHERE o.organization_id=p_org FOR SHARE;
 IF NOT FOUND THEN RETURN false; END IF;
 -- The organization's day row first, then the member's row: the order
 -- admit_model_call takes them in. The reverse deadlocks against an admission
 -- by the same member from the same source.
 PERFORM 1 FROM genui.model_usage_org_daily u WHERE u.organization_id=p_org AND u.day=p_day FOR UPDATE;
 IF NOT FOUND THEN RETURN false; END IF;
 PERFORM 1 FROM genui.model_usage_daily u WHERE u.organization_id=p_org AND u.day=p_day AND u.principal_id=p_principal
  AND u.source=p_source AND u.model=p_model FOR UPDATE;
 IF NOT FOUND THEN RETURN false; END IF;
 UPDATE genui.model_usage_org_daily u SET input_tokens=u.input_tokens+p_input_tokens,output_tokens=u.output_tokens+p_output_tokens
  WHERE u.organization_id=p_org AND u.day=p_day;
 UPDATE genui.model_usage_daily u SET input_tokens=u.input_tokens+p_input_tokens,output_tokens=u.output_tokens+p_output_tokens
  WHERE u.organization_id=p_org AND u.day=p_day AND u.principal_id=p_principal AND u.source=p_source AND u.model=p_model;
 RETURN true;
END $$;

-- 0025's admit_redemption; the entitlement's length is the organization's
-- `membership_days` allowance, else 30 days. Everything else is unchanged.
CREATE OR REPLACE FUNCTION genui_private.admit_redemption(p_org uuid,p_pending_admission uuid,p_issuer text,p_provider_tenant text,p_provider_subject text,p_payload_digest text)
 RETURNS TABLE(principal_id uuid,membership_epoch bigint,entitlement_id uuid,redemption_id uuid,outcome text)
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
#variable_conflict use_column
DECLARE o_status text; v_code_id uuid; v_code record; v_pend record; v_red record; v_others bigint;
 v_principal uuid; v_epoch bigint; v_entitlement uuid; v_redemption uuid; v_outcome text;
 v_kind text; v_actor uuid; v_digest text; v_seq bigint; v_prev text; v_event uuid; v_at timestamptz; v_body text; v_hash text;
 v_consent_event uuid;
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text
  OR p_payload_digest !~ '^sha256:[0-9a-f]{64}$'
  OR length(p_issuer) NOT BETWEEN 1 AND 512 OR length(p_provider_tenant) NOT BETWEEN 1 AND 256
  OR length(p_provider_subject) NOT BETWEEN 1 AND 256 THEN RETURN; END IF;
 SELECT o.status INTO o_status FROM genui.organizations o WHERE o.organization_id=p_org FOR SHARE;
 IF NOT FOUND OR o_status<>'active' THEN RETURN; END IF;
 SELECT r.code_id INTO v_code_id FROM genui.code_reservations r
  WHERE r.organization_id=p_org AND r.reservation_id=p_pending_admission AND r.kind='pending';
 IF NOT FOUND THEN RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'mismatch'::text; RETURN; END IF;
 -- Lock order: organization, code, then the pending admission (D7.1).
 SELECT a.kind,a.status,a.max_redemptions,a.redeemed_count,a.expires_at,a.role INTO v_code FROM genui.access_codes a
  WHERE a.organization_id=p_org AND a.code_id=v_code_id FOR UPDATE;
 SELECT r.state,r.expires_at,r.issuer,r.provider_tenant_id,r.provider_subject,r.notice_version INTO v_pend FROM genui.code_reservations r
  WHERE r.organization_id=p_org AND r.reservation_id=p_pending_admission FOR UPDATE;
 IF v_pend.issuer<>p_issuer OR v_pend.provider_tenant_id<>p_provider_tenant OR v_pend.provider_subject<>p_provider_subject THEN
  RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'mismatch'::text; RETURN;
 END IF;
 IF v_pend.state='consumed' THEN
  -- An identical replay returns the stored redemption and consumes nothing.
  SELECT d.redemption_id,d.principal_id,d.entitlement_id,d.payload_digest INTO v_red FROM genui.code_redemptions d
   WHERE d.organization_id=p_org AND d.pending_admission_id=p_pending_admission;
  IF NOT FOUND OR v_red.payload_digest<>p_payload_digest THEN
   RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'mismatch'::text; RETURN;
  END IF;
  SELECT m.membership_epoch INTO v_epoch FROM genui.memberships m WHERE m.organization_id=p_org AND m.principal_id=v_red.principal_id;
  RETURN QUERY SELECT v_red.principal_id,v_epoch,v_red.entitlement_id,v_red.redemption_id,'replayed'::text; RETURN;
 END IF;
 IF v_pend.state<>'live' THEN
  RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'expired'::text; RETURN;
 END IF;
 -- 0023: a live pending admission must carry the consented notice version.
 IF v_pend.notice_version IS NULL THEN RETURN; END IF;
 IF v_pend.expires_at<=now() THEN
  -- ADR-006: an expired pending admission is retained for reconciliation.
  UPDATE genui.code_reservations SET state='denied_for_reconciliation' WHERE organization_id=p_org AND reservation_id=p_pending_admission;
  v_outcome:='expired'; v_kind:='admission.denied_for_reconciliation';
 ELSIF EXISTS (SELECT 1 FROM genui.principals p WHERE p.organization_id=p_org AND p.issuer=p_issuer
   AND p.provider_tenant_id=p_provider_tenant AND p.provider_subject=p_provider_subject) THEN
  RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'already_member'::text; RETURN;
 ELSIF v_code.status='revoked' THEN
  -- ADR-006 Flow 2: a pending admission whose code was meanwhile revoked,
  -- expired or exhausted is denied and recorded for operator reconciliation.
  UPDATE genui.code_reservations SET state='denied_for_reconciliation' WHERE organization_id=p_org AND reservation_id=p_pending_admission;
  v_outcome:='revoked'; v_kind:='admission.denied_for_reconciliation';
 ELSIF v_code.status='expired' OR v_code.expires_at<=now() THEN
  UPDATE genui.code_reservations SET state='denied_for_reconciliation' WHERE organization_id=p_org AND reservation_id=p_pending_admission;
  v_outcome:='expired'; v_kind:='admission.denied_for_reconciliation';
 ELSE
  -- D7.17: remaining excludes the pending admission being judged.
  SELECT count(*) INTO v_others FROM genui.code_reservations r WHERE r.organization_id=p_org AND r.code_id=v_code_id
   AND r.kind='pending' AND r.state='live' AND r.expires_at>now() AND r.reservation_id<>p_pending_admission;
  IF v_code.status='exhausted' OR v_code.max_redemptions-v_code.redeemed_count-v_others<1 THEN
   UPDATE genui.code_reservations SET state='denied_for_reconciliation' WHERE organization_id=p_org AND reservation_id=p_pending_admission;
   v_outcome:='exhausted'; v_kind:='admission.denied_for_reconciliation';
  ELSE
   v_principal:=gen_random_uuid(); v_entitlement:=gen_random_uuid(); v_redemption:=gen_random_uuid(); v_epoch:=1;
   -- A concurrent admission of the same identity through another code waits on
   -- the unique key and then answers already_member; this is the branch's first
   -- write, so returning writes nothing and needs no savepoint.
   INSERT INTO genui.principals(organization_id,principal_id,issuer,provider_tenant_id,provider_subject)
    VALUES (p_org,v_principal,p_issuer,p_provider_tenant,p_provider_subject)
    ON CONFLICT (organization_id,issuer,provider_tenant_id,provider_subject) DO NOTHING;
   IF NOT FOUND THEN RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,'already_member'::text; RETURN; END IF;
   -- 0025: the membership takes the code's role (member or viewer).
   INSERT INTO genui.memberships(organization_id,principal_id,status,membership_epoch,role) VALUES (p_org,v_principal,'active',v_epoch,v_code.role);
   INSERT INTO genui.app_permissions(organization_id,principal_id,app_id,permission)
    SELECT p_org,v_principal,t.app_id,t.permission FROM genui.code_grant_templates t
    WHERE t.organization_id=p_org AND t.code_id=v_code_id AND t.permission IN ('discover','run','edit_definition');
   INSERT INTO genui.work_permissions(organization_id,principal_id,app_id,work_id,permission)
    SELECT p_org,v_principal,t.app_id,t.work_id,t.permission FROM genui.code_grant_templates t
    WHERE t.organization_id=p_org AND t.code_id=v_code_id AND t.permission IN ('record_read','record_write','share_work','export');
   INSERT INTO genui.source_permissions(organization_id,principal_id,source_id,permission)
    SELECT p_org,v_principal,t.source_id,t.permission FROM genui.code_grant_templates t
    WHERE t.organization_id=p_org AND t.code_id=v_code_id AND t.permission='source_read';
   INSERT INTO genui.entitlements(organization_id,principal_id,entitlement_id,status,kind,starts_at,expires_at)
    VALUES (p_org,v_principal,v_entitlement,'active',v_code.kind,now(),(SELECT now()+make_interval(days => CASE WHEN d.days BETWEEN 1 AND 400 THEN d.days::integer ELSE 30 END)
      FROM (SELECT coalesce(genui_private.allowance(p_org,'membership_days'),30) AS days) d));
   v_outcome:='admitted'; v_kind:='admission.redeemed'; v_actor:=v_principal; v_digest:=p_payload_digest;
  END IF;
 END IF;
 -- D7.8 append on the admission chain; the head row lock serializes appenders.
 SELECT h.chain_sequence,h.head_hash INTO v_seq,v_prev FROM genui.audit_heads h
  WHERE h.organization_id=p_org AND h.writer_role='admission' FOR UPDATE;
 IF NOT FOUND THEN RAISE EXCEPTION 'admission audit chain is not provisioned' USING ERRCODE='55000'; END IF;
 v_seq:=v_seq+1; v_event:=gen_random_uuid(); v_at:=date_trunc('second',now());
 v_body:='{"actor_principal_id":'||coalesce(to_json(v_actor::text)::text,'null')||',"app_id":null,"chain_sequence":'||v_seq::text
  ||',"code_id":'||coalesce(to_json(v_code_id::text)::text,'null')||',"event_id":'||to_json(v_event::text)::text
  ||',"kind":'||to_json(v_kind)::text||',"occurred_at":'||to_json(to_char(v_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS"Z"'))::text
  ||',"organization_id":'||to_json(p_org::text)::text||',"outcome_digest":'||coalesce(to_json(v_digest)::text,'null')
  ||',"previous_hash":'||to_json(v_prev)::text||',"record_id":null,"work_id":null,"writer_role":"admission"}';
 v_hash:='sha256:'||encode(sha256(convert_to('forma:audit-event:v1','UTF8')||'\x00'::bytea||convert_to(v_prev,'UTF8')||convert_to(v_body,'UTF8')),'hex');
 INSERT INTO genui.audit_events(organization_id,event_id,writer_role,chain_sequence,kind,actor_principal_id,app_id,work_id,record_id,code_id,outcome_digest,occurred_at,previous_hash,hash)
  VALUES (p_org,v_event,'admission',v_seq,v_kind,v_actor,NULL,NULL,NULL,v_code_id,v_digest,v_at,v_prev,v_hash);
 IF v_outcome='admitted' THEN
  INSERT INTO genui.code_redemptions(organization_id,redemption_id,code_id,principal_id,pending_admission_id,entitlement_id,payload_digest,committed_at,audit_event_id)
   VALUES (p_org,v_redemption,v_code_id,v_principal,p_pending_admission,v_entitlement,p_payload_digest,now(),v_event);
  UPDATE genui.access_codes SET redeemed_count=redeemed_count+1,
   status=CASE WHEN redeemed_count+1=max_redemptions THEN 'exhausted' ELSE status END
   WHERE organization_id=p_org AND code_id=v_code_id;
  UPDATE genui.code_reservations SET state='consumed',consumed_at=now() WHERE organization_id=p_org AND reservation_id=p_pending_admission;
  -- 0023: the consent, as the second event of this admission. Its outcome
  -- digest is the notice version under its own domain, so the chain alone
  -- tells which version was agreed to.
  v_prev:=v_hash; v_seq:=v_seq+1; v_consent_event:=gen_random_uuid(); v_kind:='admission.consented';
  v_digest:='sha256:'||encode(sha256(convert_to('forma:notice-consent:v1','UTF8')||'\x00'::bytea||convert_to(v_pend.notice_version::text,'UTF8')),'hex');
  v_body:='{"actor_principal_id":'||to_json(v_principal::text)::text||',"app_id":null,"chain_sequence":'||v_seq::text
   ||',"code_id":'||to_json(v_code_id::text)::text||',"event_id":'||to_json(v_consent_event::text)::text
   ||',"kind":'||to_json(v_kind)::text||',"occurred_at":'||to_json(to_char(v_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS"Z"'))::text
   ||',"organization_id":'||to_json(p_org::text)::text||',"outcome_digest":'||to_json(v_digest)::text
   ||',"previous_hash":'||to_json(v_prev)::text||',"record_id":null,"work_id":null,"writer_role":"admission"}';
  v_hash:='sha256:'||encode(sha256(convert_to('forma:audit-event:v1','UTF8')||'\x00'::bytea||convert_to(v_prev,'UTF8')||convert_to(v_body,'UTF8')),'hex');
  INSERT INTO genui.audit_events(organization_id,event_id,writer_role,chain_sequence,kind,actor_principal_id,app_id,work_id,record_id,code_id,outcome_digest,occurred_at,previous_hash,hash)
   VALUES (p_org,v_consent_event,'admission',v_seq,v_kind,v_principal,NULL,NULL,NULL,v_code_id,v_digest,v_at,v_prev,v_hash);
  INSERT INTO genui.member_consents(organization_id,principal_id,notice_version,consented_at,audit_event_id)
   VALUES (p_org,v_principal,v_pend.notice_version,v_at,v_consent_event);
 END IF;
 UPDATE genui.audit_heads SET chain_sequence=v_seq,head_hash=v_hash WHERE organization_id=p_org AND writer_role='admission';
 IF v_outcome='admitted' THEN
  RETURN QUERY SELECT v_principal,v_epoch,v_entitlement,v_redemption,'admitted'::text;
 ELSE
  RETURN QUERY SELECT NULL::uuid,NULL::bigint,NULL::uuid,NULL::uuid,v_outcome;
 END IF;
END $$;

-- EXECUTE for genui_workspace only, granted by the functions' owner (the
-- replaced function keeps 0003's grants; the three created here start from
-- PostgreSQL's PUBLIC default and are closed the same way). `allowance` is
-- also the operator's read (list-allowances, extend-entitlement
-- --plan-length), so genui_owner may execute it and nothing else here.
REVOKE ALL ON FUNCTION genui_private.allowance(uuid,text) FROM PUBLIC;
REVOKE ALL ON FUNCTION genui_private.admit_model_call(uuid,uuid,text,text,bigint,bigint,bigint) FROM PUBLIC;
REVOKE ALL ON FUNCTION genui_private.record_model_usage(uuid,uuid,date,text,text,bigint,bigint) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION genui_private.allowance(uuid,text),genui_private.admit_model_call(uuid,uuid,text,text,bigint,bigint,bigint),
 genui_private.record_model_usage(uuid,uuid,date,text,text,bigint,bigint) TO genui_workspace;
GRANT EXECUTE ON FUNCTION genui_private.allowance(uuid,text) TO genui_owner;
RESET ROLE;
SET LOCAL ROLE genui_owner;
REVOKE CREATE ON SCHEMA genui_private FROM genui_admit;

-- (e) 0026's erase_member, restated by its owner with the three differences
-- this header names; EXECUTE stays revoked from PUBLIC and granted to no one.
CREATE OR REPLACE FUNCTION genui_private.erase_member(p_org uuid,p_principal uuid)
 RETURNS TABLE(outcome text,changed boolean,report jsonb)
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
#variable_conflict use_column
DECLARE o_status text; m_status text; m_role text; m_name text; v_subject text; v_issuer text; v_tenant text; v_tomb text;
 v_apps uuid[]; v_boxes uuid[]; v_files uuid[]; v_codes uuid[]; v_sibs uuid[]; v_live uuid[]; v_sources uuid[]; v_works uuid[]; v_gone uuid[]; v_kept bigint; v_wkept bigint; v_shares uuid[]; v_tokens uuid[]; v_keys text[]; v_revs jsonb;
 n bigint; c bigint[]:='{}'; v_changed boolean; v_tok bigint; v_ent bigint; v_res bigint:=0; v_det bigint; v_note bigint; v_log bigint; v_scrub boolean:=false; i integer;
 names text[]:=ARRAY['genui_identity.shared_auth_flows','genui_identity.linked_apps','live_work_shares','agent_attributions','box_file_grants',
  'box_derivations','box_explanations','box_briefs','box_shares','box_file_sources','box_files','boxes','member_cards','member_labels',
  'work_artifact_kinds','work_data_copies','command_outcomes','command_claims','record_source_dependencies','internal_record_revisions',
  'internal_records','work_source_dependencies','work_bindings','record_collections','work_permissions','work_shares','code_grant_templates',
  'saved_work','publication_inputs','publication_record_schemas','publications','definition_inputs','definition_record_schemas',
  'definition_revisions','app_permissions','app_labels','apps','source_permissions','source_revisions','sources','sessions',
  'pre_access_sessions','slack_links','provider_invitations','model_usage_daily'];
 preds text[]:=ARRAY['share_id=ANY($6)','share_id=ANY($6)','share_id=ANY($6)','token_id=ANY($7) OR %2$s',
  'principal_id=$2 OR %2$s OR box_id=ANY($4) OR EXISTS (SELECT 1 FROM genui.box_files f WHERE f.organization_id=$1 AND f.box_id=t.box_id AND f.file_id=t.file_id AND f.uploaded_by=$2)',
  'box_id=ANY($4) OR %2$s','%2$s','box_id=ANY($4)','box_id=ANY($4) OR principal_id=$2',
  'box_id=ANY($4) OR source_id=ANY($5) OR EXISTS (SELECT 1 FROM genui.box_files f WHERE f.organization_id=$1 AND f.box_id=t.box_id AND f.file_id=t.file_id AND f.uploaded_by=$2)',
  'box_id=ANY($4) OR uploaded_by=$2','box_id=ANY($4)',
  'principal_id=$2 OR %2$s OR read_apps&&$3 OR read_works&&$12 OR EXISTS (SELECT 1 FROM unnest($13) f WHERE position(convert_to(f::text,''UTF8'') IN t.spec)>0)',
  'principal_id=$2 OR %1$s','principal_id=$2 OR %2$s',
  '%2$s','%2$s','%2$s','%2$s OR source_id=ANY($5)','%2$s','%2$s','%2$s OR source_id=ANY($5)','%2$s OR source_id=ANY($5)','%2$s',
  'principal_id=$2 OR %2$s','grantee_id=$2 OR %2$s OR sharer_id=$2 AND NOT EXISTS (SELECT 1 FROM genui.saved_work w WHERE w.organization_id=$1 AND w.app_id=t.app_id AND w.work_id=t.work_id AND w.created_by=$2)','%2$s OR source_id=ANY($5)','%2$s','%1$s','%1$s','%1$s','%1$s','%1$s','%1$s',
  'principal_id=$2 OR %1$s','%1$s','%1$s','principal_id=$2 OR source_id=ANY($5)','source_id=ANY($5)','source_id=ANY($5)','principal_id=$2',
  'issuer=$8 AND provider_tenant_id=$9 AND provider_subject=$10','principal_id=$2',
  'code_id=ANY($14)','principal_id=$2'];
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text
  OR nullif(current_setting('genui.principal_id',true),'') IS NOT NULL THEN RETURN; END IF;
 SELECT o.status INTO o_status FROM genui.organizations o WHERE o.organization_id=p_org FOR SHARE;
 IF NOT FOUND THEN RETURN QUERY SELECT 'organization_unknown'::text,false,NULL::jsonb; RETURN; END IF;
 SELECT m.status,m.role,m.display_name INTO m_status,m_role,m_name FROM genui.memberships m
  WHERE m.organization_id=p_org AND m.principal_id=p_principal FOR UPDATE;
 IF NOT FOUND THEN RETURN QUERY SELECT 'member_unknown'::text,false,NULL::jsonb; RETURN; END IF;
 IF m_status='active' THEN RETURN QUERY SELECT 'member_active'::text,false,NULL::jsonb; RETURN; END IF;
 IF m_role='owner' AND o_status='active' THEN
  -- The last-owner rule, serialized with 0025's owner transitions.
  PERFORM pg_advisory_xact_lock(hashtextextended('forma:owner-change:'||p_org::text,0));
  IF NOT EXISTS (SELECT 1 FROM genui.memberships m
   WHERE m.organization_id=p_org AND m.role='owner' AND m.status='active' AND m.principal_id<>p_principal) THEN
   RETURN QUERY SELECT 'last_owner'::text,false,NULL::jsonb; RETURN;
  END IF;
 END IF;
 SELECT p.provider_subject,p.issuer,p.provider_tenant_id INTO v_subject,v_issuer,v_tenant FROM genui.principals p
  WHERE p.organization_id=p_org AND p.principal_id=p_principal FOR UPDATE;
 -- The single-use codes issued for this person that nobody redeemed: their invitation went to an
 -- address one of the member's redeemed single-use codes was sent to (a first code that expired or
 -- was lost). Read before any write.
 v_sibs:=ARRAY(SELECT a.code_id FROM genui.access_codes a WHERE a.organization_id=p_org AND a.max_redemptions=1
   AND NOT EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=p_org AND d.code_id=a.code_id)
   AND EXISTS (SELECT 1 FROM genui.provider_invitations i WHERE i.organization_id=p_org AND i.code_id=a.code_id AND i.intended_email_digest IN (
    SELECT j.intended_email_digest FROM genui.provider_invitations j
     JOIN genui.access_codes b ON b.organization_id=j.organization_id AND b.code_id=j.code_id
     JOIN genui.code_redemptions d ON d.organization_id=j.organization_id AND d.code_id=j.code_id
     WHERE j.organization_id=p_org AND b.max_redemptions=1 AND d.principal_id=p_principal)) ORDER BY 1);
 -- PR #193 review MAJOR: such a code goes only once it has ended, both here and at the provider.
 -- Live: still redeemable (active and not expired), or an invitation not yet settled (a create
 -- that has not failed with no confirmed revoke of the code, or a revoke not confirmed). Its
 -- invitation rows are the only ledger of the remote invitation, so deleting them would leave an
 -- invitation to the member's address that `revoke` and `reconcile` can no longer reach. Any live
 -- one refuses before any write, naming the codes; the runbook revokes each, reconciles until its
 -- revoke is confirmed and runs the erasure again. An ended code stays ended: invitations are
 -- created only with a new code, a revoked code is never reactivated, and a confirmed revoke is final.
 v_live:=ARRAY(SELECT a.code_id FROM genui.access_codes a WHERE a.organization_id=p_org AND a.code_id=ANY(v_sibs) AND (
   a.status='active' AND a.expires_at>now()
   OR EXISTS (SELECT 1 FROM genui.provider_invitations i WHERE i.organization_id=p_org AND i.code_id=a.code_id AND (
    i.operation='create' AND i.state<>'failed' AND NOT EXISTS (SELECT 1 FROM genui.provider_invitations r
     WHERE r.organization_id=p_org AND r.code_id=a.code_id AND r.operation='revoke' AND r.state='confirmed')
    OR i.operation='revoke' AND i.state<>'confirmed'))) ORDER BY 1);
 IF cardinality(v_live)>0 THEN
  RETURN QUERY SELECT 'sibling_code_live'::text,false,jsonb_build_object('code_ids',to_jsonb(v_live)); RETURN;
 END IF;
 v_tomb:='erased:'||p_principal::text;
 v_apps:=ARRAY(SELECT app_id FROM genui.apps WHERE organization_id=p_org AND owner_principal_id=p_principal ORDER BY 1);
 v_boxes:=ARRAY(SELECT box_id FROM genui.boxes WHERE organization_id=p_org AND owner_principal_id=p_principal ORDER BY 1);
 v_tokens:=ARRAY(SELECT token_id FROM genui.agent_tokens WHERE organization_id=p_org AND principal_id=p_principal ORDER BY 1);
 -- The member's works outside their apps go unless someone else has a stake: a revision, a grant or a named share.
 v_works:=ARRAY(SELECT w.work_id FROM genui.saved_work w WHERE w.organization_id=p_org AND w.created_by=p_principal AND NOT (w.app_id=ANY(v_apps))
  AND NOT EXISTS (SELECT 1 FROM genui.internal_record_revisions r WHERE r.organization_id=p_org AND r.app_id=w.app_id AND r.work_id=w.work_id AND (r.creator_id<>p_principal OR r.updater_id<>p_principal))
  AND NOT EXISTS (SELECT 1 FROM genui.work_permissions g WHERE g.organization_id=p_org AND g.app_id=w.app_id AND g.work_id=w.work_id AND g.principal_id<>p_principal)
  AND NOT EXISTS (SELECT 1 FROM genui.work_shares g WHERE g.organization_id=p_org AND g.app_id=w.app_id AND g.work_id=w.work_id AND g.revoked_at IS NULL AND g.grantee_id<>p_principal) ORDER BY 1);
 SELECT count(*) INTO v_wkept FROM genui.saved_work w WHERE w.organization_id=p_org AND w.created_by=p_principal AND NOT (w.app_id=ANY(v_apps)) AND NOT (w.work_id=ANY(v_works));
 v_gone:=v_works||ARRAY(SELECT work_id FROM genui.saved_work WHERE organization_id=p_org AND app_id=ANY(v_apps));
 -- A source from the member's files stays only when a surviving work binds it.
 v_sources:=ARRAY(SELECT DISTINCT s.source_id FROM genui.box_file_sources s
  JOIN genui.box_files f ON f.organization_id=s.organization_id AND f.box_id=s.box_id AND f.file_id=s.file_id
  WHERE s.organization_id=p_org AND (f.box_id=ANY(v_boxes) OR f.uploaded_by=p_principal)
  AND NOT EXISTS (SELECT 1 FROM genui.work_bindings b WHERE b.organization_id=p_org AND b.source_id=s.source_id AND NOT (b.app_id=ANY(v_apps)) AND NOT (b.work_id=ANY(v_works))));
 SELECT count(DISTINCT s.source_id) INTO v_kept FROM genui.box_file_sources s
  JOIN genui.box_files f ON f.organization_id=s.organization_id AND f.box_id=s.box_id AND f.file_id=s.file_id
  WHERE s.organization_id=p_org AND (f.box_id=ANY(v_boxes) OR f.uploaded_by=p_principal) AND NOT (s.source_id=ANY(v_sources));
 v_shares:=ARRAY(SELECT share_id FROM genui.live_work_shares
  WHERE organization_id=p_org AND (sponsor_id=p_principal OR app_id=ANY(v_apps) OR work_id=ANY(v_works)) ORDER BY 1);
 v_files:=ARRAY(SELECT file_id FROM genui.box_files WHERE organization_id=p_org AND (box_id=ANY(v_boxes) OR uploaded_by=p_principal) ORDER BY 1);
 -- The single-use codes issued for this person: the ones they redeemed, and the ended unredeemed ones
 -- above (every one of v_sibs has ended once the refusal above has passed).
 v_codes:=ARRAY(SELECT a.code_id FROM genui.access_codes a WHERE a.organization_id=p_org AND a.max_redemptions=1 AND (
   EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=p_org AND d.code_id=a.code_id AND d.principal_id=p_principal)
   OR a.code_id=ANY(v_sibs) AND NOT (a.code_id=ANY(v_live))) ORDER BY 1);
 v_keys:=ARRAY(SELECT object_key FROM genui.box_files WHERE organization_id=p_org AND (box_id=ANY(v_boxes) OR uploaded_by=p_principal) ORDER BY 1);
 v_revs:=coalesce((SELECT jsonb_agg(jsonb_build_array(source_id::text,revision_id::text) ORDER BY source_id,revision_id)
  FROM genui.source_revisions WHERE organization_id=p_org AND source_id=ANY(v_sources)),'[]'::jsonb);
 UPDATE genui.boxes SET app_id=NULL,kind='box' WHERE organization_id=p_org AND app_id=ANY(v_apps) AND NOT (box_id=ANY(v_boxes)); GET DIAGNOSTICS v_det=ROW_COUNT;
 FOR i IN 1..array_length(names,1) LOOP
  EXECUTE format('DELETE FROM %s t WHERE %s=$1 AND (%s)',CASE WHEN position('.' IN names[i])>0 THEN names[i] ELSE 'genui.'||names[i] END,
    CASE WHEN names[i]='genui_identity.shared_auth_flows' THEN 'owner_organization_id' ELSE 'organization_id' END,
    format(preds[i],'app_id=ANY($3)','app_id=ANY($3) OR work_id=ANY($11)'))
   USING p_org,p_principal,v_apps,v_boxes,v_sources,v_shares,v_tokens,v_issuer,v_tenant,v_subject,v_works,v_gone,v_files,v_codes;
  GET DIAGNOSTICS n=ROW_COUNT; c:=c||n;
 END LOOP;
 UPDATE genui.access_codes a SET note=NULL WHERE a.organization_id=p_org AND a.note IS NOT NULL AND a.code_id=ANY(v_codes); GET DIAGNOSTICS v_note=ROW_COUNT;
 -- The agent log: the member's rows lose label and title, a grantee's row over what goes its title; the hashes stay.
 UPDATE genui.agent_access_log SET resource_label=NULL,agent_label=CASE WHEN principal_id=p_principal THEN 'erased' ELSE agent_label END,scrubbed_at=now()
  WHERE organization_id=p_org AND scrubbed_at IS NULL AND (principal_id=p_principal OR resource_label IS NOT NULL AND (touched_apps&&v_apps OR touched_works&&v_gone OR touched_folders&&v_boxes)); GET DIAGNOSTICS v_log=ROW_COUNT;
 UPDATE genui.agent_tokens SET revoked_at=coalesce(revoked_at,now()),label='erased'
  WHERE organization_id=p_org AND principal_id=p_principal AND (revoked_at IS NULL OR label<>'erased'); GET DIAGNOSTICS v_tok=ROW_COUNT;
 UPDATE genui.entitlements SET status='revoked',revoked_at=now()
  WHERE organization_id=p_org AND principal_id=p_principal AND status='active'; GET DIAGNOSTICS v_ent=ROW_COUNT;
 IF v_subject<>v_tomb THEN
  UPDATE genui.code_reservations SET provider_subject=v_tomb
   WHERE organization_id=p_org AND kind='pending' AND issuer=v_issuer AND provider_tenant_id=v_tenant AND provider_subject=v_subject; GET DIAGNOSTICS v_res=ROW_COUNT;
  UPDATE genui.principals SET provider_subject=v_tomb WHERE organization_id=p_org AND principal_id=p_principal; v_scrub:=true;
 END IF;
 v_changed:=v_scrub OR m_name IS NOT NULL OR m_role<>'member' OR v_tok>0 OR v_ent>0 OR v_res>0 OR v_det>0 OR v_note>0 OR v_log>0 OR EXISTS (SELECT 1 FROM unnest(c) x WHERE x>0);
 IF v_changed THEN
  UPDATE genui.memberships SET display_name=NULL,role='member',membership_epoch=membership_epoch+1 WHERE organization_id=p_org AND principal_id=p_principal;
 END IF;
 report:=jsonb_build_object('deleted',(SELECT jsonb_object_agg(names[i],c[i]) FROM generate_subscripts(names,1) i),
  'app_ids',to_jsonb(v_apps),'box_ids',to_jsonb(v_boxes),'boxes_detached',v_det,'source_ids',to_jsonb(v_sources),'sources_kept',v_kept,
  'work_ids',to_jsonb(v_works),'works_kept_with_stake',v_wkept,'gone_work_ids',to_jsonb(v_gone),'share_ids',to_jsonb(v_shares),'object_keys',to_jsonb(v_keys),'file_ids',to_jsonb(v_files),'code_ids',to_jsonb(v_codes),'source_revisions',v_revs,
  'agent_tokens_revoked',v_tok,'agent_tokens_kept',coalesce(array_length(v_tokens,1),0),'agent_log_scrubbed',v_log,'code_notes_cleared',v_note,
  'entitlements_revoked',v_ent,'reservations_scrubbed',v_res,'subject_scrubbed',v_scrub,'provider_subject',CASE WHEN v_scrub THEN v_subject END,
  'display_name_cleared',m_name IS NOT NULL,'role_before',m_role);
 outcome:=CASE WHEN v_changed THEN 'erased' ELSE 'unchanged' END; changed:=v_changed;
 RETURN NEXT;
 RETURN;
END $$;
RESET ROLE;
