//! Release I (docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md, section 5.2):
//! the durable AI usage ledger and the organization's allowances, over the
//! workspace pool and the three `genui_admit` definers of migration 0027
//! (`genui_private.admit_model_call`, `genui_private.record_model_usage`
//! and `genui_private.allowance`).
//!
//! The model client holds only the caller's ids, not a session, so `admit`,
//! `record`, the peek and the allowance read each run in a short non-member
//! transaction with organization scope (`Transaction::begin_nonmember`); the
//! definers refuse unless that scope equals the organization they are asked
//! about. The route that calls the model has already fenced the member in
//! its own transaction; the admission definer checks again that the
//! membership and the organization are active, under a share lock.
//!
//! `org_admin_usage` is the `/admin` read: a member transaction under the
//! `Action::OrgAdmin` fence, like every other `/admin` read, so a member who
//! does not administer gets `Denied` before any usage row is read.
//!
//! Nothing here is an audit event (design D13): the per-call record is the
//! `model.call` log line, and the audited events are the allowance changes
//! the operator makes.
use super::{
    authorization::{Action, Resource, Transaction},
    pool::Workspace,
    require, valid_id, Error, Result, TrustedRequest,
};
use tokio_postgres::Row;

/// One model call asking for admission: the member, the product path, the
/// request's model, and the deployment's defaults and ceiling. The
/// organization's own allowance rows are resolved inside the definer and win
/// over the two defaults.
#[derive(Clone, Copy, Debug)]
pub struct UsageCall<'a> {
    pub organization: &'a str,
    pub principal: &'a str,
    pub source: &'a str,
    pub model: &'a str,
    pub member_default: i64,
    pub organization_default: i64,
    pub deployment_limit: i64,
}

/// The definer's judgement of a call from an active member.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsageOutcome {
    Admitted,
    MemberLimit,
    OrganizationLimit,
    DeploymentLimit,
}

/// `admit_model_call`'s answer: the outcome, the database's UTC day (the key
/// a later `record_model_usage` names), the member's and the organization's
/// counts and limits, and the percents (80, 100) each scope just reached.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageAdmission {
    pub outcome: UsageOutcome,
    pub day: String,
    pub member_calls: i64,
    pub member_limit: i64,
    pub organization_calls: i64,
    pub organization_limit: i64,
    pub member_thresholds: Vec<i32>,
    pub organization_thresholds: Vec<i32>,
    pub deployment_thresholds: Vec<i32>,
}

/// What a peek reads: today's counts and the organization's own rows for the
/// two AI keys (`None`: the deployment default applies). It counts nothing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsagePeek {
    pub member_calls: i64,
    pub organization_calls: i64,
    pub member_allowance: Option<i64>,
    pub organization_allowance: Option<i64>,
}

/// One member's access end, as `/admin` shows it (design section 5.4).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MembershipEnd {
    pub principal: String,
    /// The latest `expires_at` of the member's active entitlements (RFC 3339).
    pub ends_at: String,
    pub ended: bool,
    pub within_14_days: bool,
}

/// The organization's AI use today and its allowance rows, for `/admin`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OrgUsage {
    /// The database's UTC day.
    pub day: String,
    pub calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    /// Calls per product path, by name.
    pub by_source: Vec<(String, i64)>,
    /// Calls per member, most first.
    pub by_member: Vec<(String, i64)>,
    /// The organization's own allowance rows among the keys asked for
    /// (`None`: no row, the default applies).
    pub allowances: Vec<(String, Option<i64>)>,
    /// Every active member's access end.
    pub memberships: Vec<MembershipEnd>,
}

fn text(row: &Row, index: usize) -> Result<String> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}
fn integer(row: &Row, index: usize) -> Result<i64> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}
fn optional_integer(row: &Row, index: usize) -> Result<Option<i64>> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}
fn percents(row: &Row, index: usize) -> Result<Vec<i32>> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}
fn boolean(row: &Row, index: usize) -> Result<bool> {
    row.try_get(index).map_err(|_| Error::Unavailable)
}

impl Workspace {
    /// One admission (`genui_private.admit_model_call`), committed: the
    /// member's allowance, the organization's cap and the deployment ceiling
    /// are judged together and the call is counted on all three or on none.
    /// `Denied` when the member or the organization is not active (nothing
    /// counted); `Unavailable` when the definer answers no row (the scope
    /// guard, an argument out of range) or the database cannot be reached:
    /// no row is never treated as admitted (design D11).
    pub async fn admit_model_call(&self, call: &UsageCall<'_>) -> Result<UsageAdmission> {
        require(valid_id(call.organization) && valid_id(call.principal))?;
        let transaction =
            Transaction::begin_nonmember(&self.inner, Some(call.organization)).await?;
        let result = transaction.query("SELECT outcome,day::text,member_calls,member_limit,organization_calls,organization_limit,member_thresholds,organization_thresholds,deployment_thresholds FROM genui_private.admit_model_call($1::text::uuid,$2::text::uuid,$3::text,$4::text,$5::bigint,$6::bigint,$7::bigint)",
            &[&call.organization,&call.principal,&call.source,&call.model,&call.member_default,&call.organization_default,&call.deployment_limit]).await;
        transaction.finish(result.is_ok()).await?;
        let rows = result?;
        let row = rows.first().ok_or(Error::Unavailable)?;
        let outcome = match text(row, 0)?.as_str() {
            "admitted" => UsageOutcome::Admitted,
            "member_limit" => UsageOutcome::MemberLimit,
            "organization_limit" => UsageOutcome::OrganizationLimit,
            "deployment_limit" => UsageOutcome::DeploymentLimit,
            "organization_inactive" | "member_inactive" => return Err(Error::Denied),
            _ => return Err(Error::Unavailable),
        };
        Ok(UsageAdmission {
            outcome,
            day: text(row, 1)?,
            member_calls: integer(row, 2)?,
            member_limit: integer(row, 3)?,
            organization_calls: integer(row, 4)?,
            organization_limit: integer(row, 5)?,
            member_thresholds: percents(row, 6)?,
            organization_thresholds: percents(row, 7)?,
            deployment_thresholds: percents(row, 8)?,
        })
    }

    /// A reply's tokens added to the organization's row and the member's row
    /// of `day` for the call's source and model
    /// (`genui_private.record_model_usage`). `Ok(false)` when nothing was
    /// written (a missing row, a count outside 0 to 10,000,000).
    pub async fn record_model_usage(
        &self,
        call: &UsageCall<'_>,
        day: &str,
        input_tokens: i64,
        output_tokens: i64,
    ) -> Result<bool> {
        require(valid_id(call.organization) && valid_id(call.principal))?;
        let transaction =
            Transaction::begin_nonmember(&self.inner, Some(call.organization)).await?;
        let result = transaction.query("SELECT genui_private.record_model_usage($1::text::uuid,$2::text::uuid,$3::text::date,$4::text,$5::text,$6::bigint,$7::bigint)",
            &[&call.organization,&call.principal,&day,&call.source,&call.model,&input_tokens,&output_tokens]).await;
        transaction.finish(result.is_ok()).await?;
        let rows = result?;
        let recorded: Option<bool> = rows
            .first()
            .ok_or(Error::Unavailable)?
            .try_get(0)
            .map_err(|_| Error::Unavailable)?;
        recorded.ok_or(Error::Unavailable)
    }

    /// Today's counts for the member and the organization and the
    /// organization's own rows for the two AI keys, read without counting
    /// (for a route that asks before it writes). The deployment row is not
    /// readable here by design; the client's in-process breaker stands in.
    pub async fn peek_model_usage(&self, organization: &str, principal: &str) -> Result<UsagePeek> {
        require(valid_id(organization) && valid_id(principal))?;
        let transaction = Transaction::begin_nonmember(&self.inner, Some(organization)).await?;
        let result = transaction.query("SELECT coalesce((SELECT sum(u.calls) FROM genui.model_usage_daily u WHERE u.organization_id=$1::text::uuid AND u.principal_id=$2::text::uuid AND u.day=(now() AT TIME ZONE 'UTC')::date),0)::bigint,coalesce((SELECT o.calls FROM genui.model_usage_org_daily o WHERE o.organization_id=$1::text::uuid AND o.day=(now() AT TIME ZONE 'UTC')::date),0)::bigint,genui_private.allowance($1::text::uuid,'ai_calls_per_member_per_day'),genui_private.allowance($1::text::uuid,'ai_calls_per_day')",
            &[&organization,&principal]).await;
        transaction.finish(false).await?;
        let rows = result?;
        let row = rows.first().ok_or(Error::Unavailable)?;
        Ok(UsagePeek {
            member_calls: integer(row, 0)?,
            organization_calls: integer(row, 1)?,
            member_allowance: optional_integer(row, 2)?,
            organization_allowance: optional_integer(row, 3)?,
        })
    }

    /// The organization's stored value for each of `keys`, through
    /// `genui_private.allowance` (the one resolver): one statement.
    pub async fn organization_allowances(
        &self,
        organization: &str,
        keys: &[&str],
    ) -> Result<Vec<(String, Option<i64>)>> {
        require(valid_id(organization))?;
        let transaction = Transaction::begin_nonmember(&self.inner, Some(organization)).await?;
        let result = transaction
            .query(
                "SELECT k,genui_private.allowance($1::text::uuid,k) FROM unnest($2::text[]) AS k",
                &[&organization, &keys],
            )
            .await;
        transaction.finish(false).await?;
        result?
            .iter()
            .map(|row| Ok((text(row, 0)?, optional_integer(row, 1)?)))
            .collect()
    }

    /// The organizations the registry binds: whose allowances the service loads.
    pub fn allowance_organizations(&self) -> Vec<String> {
        self.inner.registry.organizations()
    }

    /// `/admin` (design section 5.4): the organization's AI use today, per
    /// source and per member, its own allowance rows among `keys`, and every
    /// active member's access end. `Denied` unless the caller administers
    /// the organization; then nothing is read.
    pub async fn org_admin_usage(
        &self,
        request: &TrustedRequest,
        keys: &[&str],
    ) -> Result<OrgUsage> {
        let mut transaction = Transaction::begin(&self.inner, request).await?;
        let result = async {
            let precheck = transaction
                .precheck(Action::OrgAdmin, Resource::Organization)
                .await?;
            let permit = transaction.fence(precheck).await?;
            let t = permit.transaction();
            let org = &request.organization;
            let total = t.query("SELECT (now() AT TIME ZONE 'UTC')::date::text,coalesce(max(o.calls),0)::bigint,coalesce(max(o.input_tokens),0)::bigint,coalesce(max(o.output_tokens),0)::bigint FROM genui.model_usage_org_daily o WHERE o.organization_id=$1::text::uuid AND o.day=(now() AT TIME ZONE 'UTC')::date", &[org]).await?;
            let total = total.first().ok_or(Error::Unavailable)?;
            let mut usage = OrgUsage {
                day: text(total, 0)?,
                calls: integer(total, 1)?,
                input_tokens: integer(total, 2)?,
                output_tokens: integer(total, 3)?,
                ..OrgUsage::default()
            };
            for row in &t.query("SELECT u.source,sum(u.calls)::bigint FROM genui.model_usage_daily u WHERE u.organization_id=$1::text::uuid AND u.day=(now() AT TIME ZONE 'UTC')::date GROUP BY u.source ORDER BY u.source", &[org]).await? {
                usage.by_source.push((text(row, 0)?, integer(row, 1)?));
            }
            for row in &t.query("SELECT u.principal_id::text,sum(u.calls)::bigint FROM genui.model_usage_daily u WHERE u.organization_id=$1::text::uuid AND u.day=(now() AT TIME ZONE 'UTC')::date GROUP BY u.principal_id ORDER BY 2 DESC,1", &[org]).await? {
                usage.by_member.push((text(row, 0)?, integer(row, 1)?));
            }
            for row in &t.query("SELECT k,genui_private.allowance($1::text::uuid,k) FROM unnest($2::text[]) AS k", &[org,&keys]).await? {
                usage.allowances.push((text(row, 0)?, optional_integer(row, 1)?));
            }
            for row in &t.query("SELECT e.principal_id::text,to_char(max(e.expires_at) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),max(e.expires_at)<=now(),max(e.expires_at)<=now()+interval '14 days' FROM genui.entitlements e JOIN genui.memberships m ON m.organization_id=e.organization_id AND m.principal_id=e.principal_id WHERE e.organization_id=$1::text::uuid AND e.status='active' AND m.status='active' GROUP BY e.principal_id ORDER BY 1", &[org]).await? {
                usage.memberships.push(MembershipEnd {
                    principal: text(row, 0)?,
                    ends_at: text(row, 1)?,
                    ended: boolean(row, 2)?,
                    within_14_days: boolean(row, 3)?,
                });
            }
            Ok(usage)
        }
        .await;
        transaction.finish(false).await?;
        result
    }
}
