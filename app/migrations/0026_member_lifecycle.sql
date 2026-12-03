-- Membership lifecycle (Victor's decisions of 2026-11-15, CLASS-CONTINUATION-PLAN
-- §2.2 and §2.3; APP-229, APP-230): an audited, never-lowering entitlement
-- extension and a per-member erasure on request, both operator-only.
--
-- Two operator kinds join the closed list of D7.8 (`entitlement.extended`,
-- `member.erased`), and the database work of both commands moves into two
-- SECURITY DEFINER functions owned by genui_owner, the NOLOGIN owner of every
-- tenant relation: the operator (genui_migration acting as genui_owner under
-- organization scope, D7.19) calls them inside its own transaction and appends
-- the operator-chain event itself, so a refusal rolls everything back. FORCE
-- row-level security is respected throughout: genui_owner has no BYPASSRLS,
-- every statement runs under `tenant_scope`, and the two guest tables a
-- member's erasure reaches (genui_identity.linked_apps and
-- genui_identity.shared_auth_flows, whose non-deferrable keys reach the
-- member's live shares) get an organization-scoped policy for genui_owner
-- instead of the purge's lifted FORCE.
--
-- Why genui_owner and SECURITY DEFINER (review MINOR-2): the operator chain's
-- RESTRICTIVE insert policy is bound to genui_owner, and only the relations'
-- owner may delete across every tenant table, so the functions must run as
-- genui_owner whatever the caller's SET ROLE state; SECURITY DEFINER fixes
-- that identity at creation (this block's role) rather than trusting the
-- caller's. EXECUTE is revoked from PUBLIC and must never be granted to an
-- application role or to genui_admit: a caller with EXECUTE deletes a
-- member's world in the scoped organization. The qualifier pins both.
--
-- extend_entitlement(p_org, p_principal, p_until): the organization (active)
-- FOR SHARE, the member FOR UPDATE (active), then
-- `expires_at = greatest(expires_at, p_until)` on the member's active
-- entitlements with `expires_at < p_until`: a date is only ever moved later,
-- never earlier, and a member already past `p_until` answers `unchanged`. A
-- lapsed entitlement is an `active` row whose `expires_at` is in the past
-- (nothing in the schema ever sets `expired`): sign-in (sessions.rs) and
-- every guest share the member sponsors (shared_access.rs) require
-- `status='active' AND expires_at>clock_timestamp()`, so the same UPDATE
-- revives it, and no epoch advances (an extension revokes nothing). Revoked
-- entitlements are never touched. Outcomes: changed, unchanged,
-- no_active_entitlement, member_unknown, member_inactive,
-- organization_inactive, until_refused (in the past or more than 400 days
-- ahead by the database clock); no row when the scope is not the operator's.
--
-- erase_member(p_org, p_principal): deletion on request. Requires the
-- membership already revoked (`/admin` Remove or `revoke-membership`), so
-- the sessions and epochs are already dead; refuses `member_active`,
-- `member_unknown`, and `last_owner` when the member's role is still owner,
-- no other active owner exists and the organization is active (a suspended
-- organization is being purged, and the purge path stays as it was).
-- Then, in the caller's transaction, children before parents:
--   * the apps the member owns and everything under them (definition
--     revisions, publications, saved work, collections, records and their
--     revisions, bindings, dependencies, data copies, commands and outcomes,
--     permissions, shares, live shares and the guests' links to them, labels,
--     cards, artifact kinds, derivations, explanations, file grants, the
--     app's folder);
--   * every saved work the member created in an app someone else owns (a
--     library app is owned by the seed principal: quick notes, a work the
--     composer placed, a work a record action placed), with its collections,
--     records, revisions, bindings, shares and grants: it is the member's
--     work, whatever app holds it (recheck 2 MAJOR). One exception: a work
--     where someone else has a stake stays, like an entry (Victor, Q3), with
--     the member's identity tombstoned like every other kept row. A stake is
--     a record revision whose creator_id or updater_id is another principal,
--     a work_permissions row of another principal, or an unrevoked
--     work_shares grant to a named other principal. A share with everyone
--     (no grantee) that nobody else wrote into is not a stake: the work goes
--     and its share with it. A work that stays keeps the shares the member
--     made of it (work_shares.sharer_id, the nameless principal), so the
--     grants and their share records stay whole and a repeat judges the
--     same stake;
--   * the folders the member owns and every file in them, every file the
--     member uploaded anywhere, and the sources registered from those files
--     unless a surviving saved work binds the source: someone else's work,
--     or a work of the member's that stays for a stake, in an app the erasure
--     does not delete (then the source stays with that work, like an entry).
--     A work someone else created inside the member's own app goes with that
--     app and keeps nothing (recheck MINOR-4). No work is ever left without
--     its binding ("every published input is bound exactly once", recheck
--     MINOR-5): a work that goes takes its bindings, a work that stays keeps
--     its source. A folder someone else owns for one of the member's apps is
--     detached (kind `box`, no app), never deleted, and keeps its files;
--   * sessions and pre-access sessions, Slack links, agent attributions,
--     member cards and labels, artifact kinds, box shares and file grants,
--     app, work and source permissions, work shares made to the member and
--     by the member (but for a work of theirs that stays), live shares the
--     member sponsors with the guests' links and sign-in flows naming them;
--   * the operator's note on every single-use code the member redeemed
--     (access_codes.note, "who it is for": the member's name; /admin and the
--     operator's `list` show it beside the member) set NULL; a multi-use
--     code's note names a group and stays (recheck MAJOR-1);
--   * the provider_invitations rows of every single-use code the member
--     redeemed (intended_email_digest is an unsalted digest of the member's
--     address that a guess confirms; the column is NOT NULL and nothing
--     references the row, so the rows go; recheck 2 MINOR);
--   * the member's rows of agent_access_log scrubbed in place: agent_label
--     (the token label the member typed) becomes `erased`, resource_label
--     (the title of the app or draft a call touched) NULL, scrubbed_at set.
--     previous_hash and hash are not touched, so the chain's linkage still
--     verifies; a scrubbed row no longer recomputes, and the verifier knows
--     it by scrubbed_at (ADR-008 amendment 2026-12-02, recheck MAJOR-3).
--     Another member's row that carries a title and touched one of the
--     member's apps, one of the works that go (in those apps or outside
--     them) or one of the member's folders (a grantee's agent opened a
--     shared work) loses the title the same way and keeps its agent_label,
--     which is that member's own token label (recheck 2 MINOR);
--   * entitlements revoked; agent tokens revoked with the label replaced by
--     `erased` (the row stays: agent_access_log, the hash-chained MCP log,
--     keys it); the membership's display_name NULL and role member, its
--     epoch advanced; the principal's provider_subject replaced by
--     `erased:<principal_id>` (unique, so the identity key holds), and the
--     same on the member's consumed pending admission, both only while the
--     subject is not yet the tombstone, so a repeat changes nothing
--     (review MAJOR-1).
-- What stays, and why: the principal row (internal_record_revisions.creator_id
-- and updater_id, publications.author_id and approver_id, saved_work.created_by,
-- work_data_copies.actor_principal_id and app_labels.updated_by reference it,
-- so deleting it would delete other owners' records), the membership row
-- (revoked, nameless), member_consents, code_redemptions and the reservation
-- (identifiers and times: the legal record), entitlements (revoked), the
-- audit chains (actor ids, kinds, hashes), agent_access_log (scrubbed: ids,
-- tool, outcome, reason and space codes, times and the two hashes; no label
-- and no title), every entry the member made in a work someone else created,
-- and every work the member created that someone else has a stake in
-- (works_kept_with_stake), all attributed to a nameless principal (Victor,
-- Q3). The S3 objects of the
-- deleted files and sources are the caller's (ops/promotion/admission.py
-- erase-member), as at the purge. Outcomes: erased, unchanged (a repeat finds
-- nothing to do), and the refusals above; the report names every count and
-- the ids the caller proves against pg_catalog afterwards.
--
-- agent_access_log gains scrubbed_at (NULL on every row a call wrote), with a
-- CHECK that a scrubbed row carries no title (resource_label NULL); that the
-- erased member's own rows also carry agent_label `erased` is the function's
-- work and the operator's proof, since a grantee's scrubbed row keeps its own
-- label. genui_workspace may read the column and can never write it (no
-- INSERT, no UPDATE), so only the erasure marks a row.
--
-- Recorded in ADR-007 (amendment 2026-12-02: the two kinds join D7.8's closed
-- operator list, the two genui_owner definers stand beside D7.1's six, and
-- EXECUTE on them is never granted), ADR-014 (amendment 2026-12-02: the
-- operator's organization-scoped SELECT and DELETE on the two guest tables)
-- and ADR-008 (amendment 2026-12-02: the scrubbed agent log).
-- Executed only by the checksummed, transactional migration runner (D7.12).
SET LOCAL ROLE genui_owner;

-- D7.12: each migration 000k ALTERs both version CHECKs to BETWEEN 1 AND k.
ALTER TABLE genui_meta.schema_version DROP CONSTRAINT schema_version_version_check,
 ADD CONSTRAINT schema_version_version_check CHECK (version BETWEEN 1 AND 26);
ALTER TABLE genui_meta.schema_migrations DROP CONSTRAINT schema_migrations_version_check,
 ADD CONSTRAINT schema_migrations_version_check CHECK (version BETWEEN 1 AND 26);

-- (a) D7.8 role binding, restated whole: the operator chain carries the two kinds.
ALTER POLICY operator_chain ON genui.audit_events
 WITH CHECK (writer_role = 'operator' AND kind = ANY (ARRAY['organization.provisioned','handle.rotated',
  'code.issued','code.revoked','code.extended','membership.revoked','entitlement.revoked','permission.granted',
  'permission.revoked','creator_authority.revoked','provider.invitation.created','provider.invitation.reconciled',
  'provider.invitation.revoked','source_revision.registered','work.seeded','provider_tenant.bound','app.seeded',
  'membership.role_changed','entitlement.extended','member.erased']));

-- (b) The operator's organization-scoped reach into the guests' links and
-- the share sign-in flows, under FORCE: permissive policies for genui_owner
-- only, beside account_scope, for SELECT and DELETE and nothing else (the
-- erasure reads and deletes; it never writes a guest's link or flow; recheck
-- MINOR-6). Both tables' keys reach live_work_shares and neither is
-- deferrable (an abandoned flow is never swept; review MAJOR-2).
CREATE POLICY operator_scope_select ON genui_identity.linked_apps FOR SELECT TO genui_owner
 USING (organization_id = nullif(current_setting('genui.organization_id',true),'')::uuid);
CREATE POLICY operator_scope_delete ON genui_identity.linked_apps FOR DELETE TO genui_owner
 USING (organization_id = nullif(current_setting('genui.organization_id',true),'')::uuid);
CREATE POLICY operator_scope_select ON genui_identity.shared_auth_flows FOR SELECT TO genui_owner
 USING (owner_organization_id = nullif(current_setting('genui.organization_id',true),'')::uuid);
CREATE POLICY operator_scope_delete ON genui_identity.shared_auth_flows FOR DELETE TO genui_owner
 USING (owner_organization_id = nullif(current_setting('genui.organization_id',true),'')::uuid);

-- (c) The agent access log's scrub marker (recheck MAJOR-3): set only by
-- erase_member, with the title gone. previous_hash and hash stay as written.
ALTER TABLE genui.agent_access_log ADD COLUMN scrubbed_at timestamptz,
 ADD CONSTRAINT agent_access_log_scrubbed CHECK (scrubbed_at IS NULL OR resource_label IS NULL);
GRANT SELECT(scrubbed_at) ON genui.agent_access_log TO genui_workspace;

-- (d) The two operator definers, owned by genui_owner (this block's role):
-- SECURITY DEFINER, EXECUTE never granted (this header).
CREATE FUNCTION genui_private.extend_entitlement(p_org uuid,p_principal uuid,p_until timestamptz)
 RETURNS TABLE(outcome text,changed boolean,expires_at timestamptz,expires_before timestamptz)
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
#variable_conflict use_column
DECLARE o_status text; m_status text; v_before timestamptz; v_after timestamptz; v_count bigint;
BEGIN
 IF nullif(current_setting('genui.organization_id',true),'') IS DISTINCT FROM p_org::text
  OR nullif(current_setting('genui.principal_id',true),'') IS NOT NULL THEN RETURN; END IF;
 SELECT o.status INTO o_status FROM genui.organizations o WHERE o.organization_id=p_org FOR SHARE;
 IF NOT FOUND OR o_status<>'active' THEN RETURN QUERY SELECT 'organization_inactive'::text,false,NULL::timestamptz,NULL::timestamptz; RETURN; END IF;
 IF p_until<=now() OR p_until>now()+interval '400 days' THEN
  RETURN QUERY SELECT 'until_refused'::text,false,NULL::timestamptz,NULL::timestamptz; RETURN;
 END IF;
 SELECT m.status INTO m_status FROM genui.memberships m WHERE m.organization_id=p_org AND m.principal_id=p_principal FOR UPDATE;
 IF NOT FOUND THEN RETURN QUERY SELECT 'member_unknown'::text,false,NULL::timestamptz,NULL::timestamptz; RETURN; END IF;
 IF m_status<>'active' THEN RETURN QUERY SELECT 'member_inactive'::text,false,NULL::timestamptz,NULL::timestamptz; RETURN; END IF;
 SELECT max(e.expires_at) INTO v_before FROM genui.entitlements e
  WHERE e.organization_id=p_org AND e.principal_id=p_principal AND e.status='active';
 IF v_before IS NULL THEN RETURN QUERY SELECT 'no_active_entitlement'::text,false,NULL::timestamptz,NULL::timestamptz; RETURN; END IF;
 -- Never lowered: greatest() keeps a later date, and the predicate touches
 -- only rows that are earlier than the target. Revoked rows are untouched.
 UPDATE genui.entitlements e SET expires_at=greatest(e.expires_at,p_until)
  WHERE e.organization_id=p_org AND e.principal_id=p_principal AND e.status='active' AND e.expires_at<p_until;
 GET DIAGNOSTICS v_count=ROW_COUNT;
 SELECT max(e.expires_at) INTO v_after FROM genui.entitlements e
  WHERE e.organization_id=p_org AND e.principal_id=p_principal AND e.status='active';
 IF v_count=0 THEN RETURN QUERY SELECT 'unchanged'::text,false,v_after,v_before; RETURN; END IF;
 RETURN QUERY SELECT 'changed'::text,true,v_after,v_before;
END $$;
REVOKE ALL ON FUNCTION genui_private.extend_entitlement(uuid,uuid,timestamptz) FROM PUBLIC;

-- erase_member's walk, children before parents: one relation and one predicate
-- each, constants of the body. Every statement is
-- `DELETE FROM <relation> t WHERE <organization column>=$1 AND (<predicate>)`
-- with $1 the organization, $2 the principal, $3 the member's apps, $4 their
-- folders, $5 the sources that go, $6 the live shares, $7 their agent tokens,
-- $8 to $10 the issuer, tenant and subject, $11 the member's works that go
-- from other owners' apps; in a predicate %1$s is "in one of the member's
-- apps" and %2$s "in one of those apps or one of those works". In the body:
-- v_works is every work the member created outside their apps that nobody
-- else has a stake in (this header), v_wkept counts the ones that stay and
-- v_gone is every work that goes, those in the member's apps included;
-- v_sources leaves out a source that a surviving work binds; someone else's
-- folder for one of the member's apps is detached, never deleted (review
-- MINOR-3); the rows kept as identifiers are cleared, revoked or scrubbed
-- only while not yet so, so a repeat changes nothing.
CREATE FUNCTION genui_private.erase_member(p_org uuid,p_principal uuid)
 RETURNS TABLE(outcome text,changed boolean,report jsonb)
 LANGUAGE plpgsql SECURITY DEFINER STRICT VOLATILE PARALLEL UNSAFE
 SET search_path=pg_catalog,pg_temp AS $$
#variable_conflict use_column
DECLARE o_status text; m_status text; m_role text; m_name text; v_subject text; v_issuer text; v_tenant text; v_tomb text;
 v_apps uuid[]; v_boxes uuid[]; v_sources uuid[]; v_works uuid[]; v_gone uuid[]; v_kept bigint; v_wkept bigint; v_shares uuid[]; v_tokens uuid[]; v_keys text[]; v_revs jsonb;
 n bigint; c bigint[]:='{}'; v_changed boolean; v_tok bigint; v_ent bigint; v_res bigint:=0; v_det bigint; v_note bigint; v_log bigint; v_scrub boolean:=false; i integer;
 names text[]:=ARRAY['genui_identity.shared_auth_flows','genui_identity.linked_apps','live_work_shares','agent_attributions','box_file_grants',
  'box_derivations','box_explanations','box_briefs','box_shares','box_file_sources','box_files','boxes','member_cards','member_labels',
  'work_artifact_kinds','work_data_copies','command_outcomes','command_claims','record_source_dependencies','internal_record_revisions',
  'internal_records','work_source_dependencies','work_bindings','record_collections','work_permissions','work_shares','code_grant_templates',
  'saved_work','publication_inputs','publication_record_schemas','publications','definition_inputs','definition_record_schemas',
  'definition_revisions','app_permissions','app_labels','apps','source_permissions','source_revisions','sources','sessions',
  'pre_access_sessions','slack_links','provider_invitations'];
 preds text[]:=ARRAY['share_id=ANY($6)','share_id=ANY($6)','share_id=ANY($6)','token_id=ANY($7) OR %2$s',
  'principal_id=$2 OR %2$s OR box_id=ANY($4) OR EXISTS (SELECT 1 FROM genui.box_files f WHERE f.organization_id=$1 AND f.box_id=t.box_id AND f.file_id=t.file_id AND f.uploaded_by=$2)',
  'box_id=ANY($4) OR %2$s','%2$s','box_id=ANY($4)','box_id=ANY($4) OR principal_id=$2',
  'box_id=ANY($4) OR source_id=ANY($5) OR EXISTS (SELECT 1 FROM genui.box_files f WHERE f.organization_id=$1 AND f.box_id=t.box_id AND f.file_id=t.file_id AND f.uploaded_by=$2)',
  'box_id=ANY($4) OR uploaded_by=$2','box_id=ANY($4)','principal_id=$2 OR %2$s','principal_id=$2 OR %1$s','principal_id=$2 OR %2$s',
  '%2$s','%2$s','%2$s','%2$s OR source_id=ANY($5)','%2$s','%2$s','%2$s OR source_id=ANY($5)','%2$s OR source_id=ANY($5)','%2$s',
  'principal_id=$2 OR %2$s','grantee_id=$2 OR %2$s OR sharer_id=$2 AND NOT EXISTS (SELECT 1 FROM genui.saved_work w WHERE w.organization_id=$1 AND w.app_id=t.app_id AND w.work_id=t.work_id AND w.created_by=$2)','%2$s OR source_id=ANY($5)','%2$s','%1$s','%1$s','%1$s','%1$s','%1$s','%1$s',
  'principal_id=$2 OR %1$s','%1$s','%1$s','principal_id=$2 OR source_id=ANY($5)','source_id=ANY($5)','source_id=ANY($5)','principal_id=$2',
  'issuer=$8 AND provider_tenant_id=$9 AND provider_subject=$10','principal_id=$2',
  'EXISTS (SELECT 1 FROM genui.access_codes a JOIN genui.code_redemptions d USING (organization_id,code_id) WHERE a.organization_id=$1 AND a.code_id=t.code_id AND a.max_redemptions=1 AND d.principal_id=$2)'];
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
 v_keys:=ARRAY(SELECT object_key FROM genui.box_files WHERE organization_id=p_org AND (box_id=ANY(v_boxes) OR uploaded_by=p_principal) ORDER BY 1);
 v_revs:=coalesce((SELECT jsonb_agg(jsonb_build_array(source_id::text,revision_id::text) ORDER BY source_id,revision_id)
  FROM genui.source_revisions WHERE organization_id=p_org AND source_id=ANY(v_sources)),'[]'::jsonb);
 UPDATE genui.boxes SET app_id=NULL,kind='box' WHERE organization_id=p_org AND app_id=ANY(v_apps) AND NOT (box_id=ANY(v_boxes)); GET DIAGNOSTICS v_det=ROW_COUNT;
 FOR i IN 1..array_length(names,1) LOOP
  EXECUTE format('DELETE FROM %s t WHERE %s=$1 AND (%s)',CASE WHEN position('.' IN names[i])>0 THEN names[i] ELSE 'genui.'||names[i] END,
    CASE WHEN names[i]='genui_identity.shared_auth_flows' THEN 'owner_organization_id' ELSE 'organization_id' END,
    format(preds[i],'app_id=ANY($3)','app_id=ANY($3) OR work_id=ANY($11)'))
   USING p_org,p_principal,v_apps,v_boxes,v_sources,v_shares,v_tokens,v_issuer,v_tenant,v_subject,v_works;
  GET DIAGNOSTICS n=ROW_COUNT; c:=c||n;
 END LOOP;
 UPDATE genui.access_codes a SET note=NULL WHERE a.organization_id=p_org AND a.note IS NOT NULL AND a.max_redemptions=1
  AND EXISTS (SELECT 1 FROM genui.code_redemptions d WHERE d.organization_id=p_org AND d.code_id=a.code_id AND d.principal_id=p_principal); GET DIAGNOSTICS v_note=ROW_COUNT;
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
  'work_ids',to_jsonb(v_works),'works_kept_with_stake',v_wkept,'gone_work_ids',to_jsonb(v_gone),'share_ids',to_jsonb(v_shares),'object_keys',to_jsonb(v_keys),'source_revisions',v_revs,
  'agent_tokens_revoked',v_tok,'agent_tokens_kept',coalesce(array_length(v_tokens,1),0),'agent_log_scrubbed',v_log,'code_notes_cleared',v_note,
  'entitlements_revoked',v_ent,'reservations_scrubbed',v_res,'subject_scrubbed',v_scrub,'provider_subject',CASE WHEN v_scrub THEN v_subject END,
  'display_name_cleared',m_name IS NOT NULL,'role_before',m_role);
 outcome:=CASE WHEN v_changed THEN 'erased' ELSE 'unchanged' END; changed:=v_changed;
 RETURN NEXT;
 RETURN;
END $$;
REVOKE ALL ON FUNCTION genui_private.erase_member(uuid,uuid) FROM PUBLIC;
RESET ROLE;
