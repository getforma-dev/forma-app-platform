//! Release I (design section 5.2): the model client's usage ledger over the
//! tenant stores. The binary installs one `StoreLedger` before it builds any
//! model client (`model::install_ledger`), so every model call is admitted
//! and counted by `genui_private.admit_model_call` (migration 0027) and its
//! tokens recorded by `genui_private.record_model_usage`.
//!
//! Outcomes, as the client reads them (`model::AdmitError`): a used-up limit
//! is `Refused` with the limit and its number (none for the deployment
//! ceiling); a member or organization that is no longer active is
//! `Inactive`; no row from the definer and any database error are
//! `Unavailable`. No row is never treated as admitted (design D11).
use super::model::{
    Admission, AdmitError, Admitted, LedgerFuture, Refusal, Scope, Threshold, UsageLedger,
};
use crate::storage::{Error, Stores, UsageCall, UsageOutcome};
use std::sync::Arc;

/// The durable ledger: the workspace pool of `stores`.
pub struct StoreLedger {
    stores: Arc<Stores>,
}
impl StoreLedger {
    pub fn new(stores: Arc<Stores>) -> Self {
        Self { stores }
    }
}

fn call<'a>(admission: &'a Admission<'a>) -> UsageCall<'a> {
    UsageCall {
        organization: admission.organization,
        principal: admission.principal,
        source: admission.source.as_str(),
        model: admission.model,
        member_default: i64::from(admission.member_default),
        organization_default: i64::from(admission.organization_default),
        deployment_limit: i64::from(admission.deployment_limit),
    }
}
fn count(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}
/// The percents the definer reported for one scope, as thresholds. The
/// count that reached a percent of `limit` is the least count at or over the
/// line (the definer reports a percent on exactly that call).
fn thresholds(percents: &[i32], limit: u64) -> Vec<Threshold> {
    percents
        .iter()
        .filter_map(|percent| u32::try_from(*percent).ok())
        .map(|percent| Threshold {
            percent,
            count: u32::try_from((u128::from(limit) * u128::from(percent)).div_ceil(100))
                .unwrap_or(u32::MAX),
        })
        .collect()
}

impl UsageLedger for StoreLedger {
    fn admit<'a>(
        &'a self,
        admission: &'a Admission<'a>,
    ) -> LedgerFuture<'a, Result<Admitted, AdmitError>> {
        Box::pin(async move {
            let answer = match self
                .stores
                .workspace
                .admit_model_call(&call(admission))
                .await
            {
                Ok(answer) => answer,
                Err(Error::Denied) => return Err(AdmitError::Inactive),
                Err(_) => return Err(AdmitError::Unavailable),
            };
            let refused = |scope, allowance| Err(AdmitError::Refused(Refusal { scope, allowance }));
            match answer.outcome {
                UsageOutcome::Admitted => Ok(Admitted {
                    member_limit: count(answer.member_limit),
                    organization_limit: count(answer.organization_limit),
                    member: thresholds(&answer.member_thresholds, count(answer.member_limit)),
                    organization: thresholds(
                        &answer.organization_thresholds,
                        count(answer.organization_limit),
                    ),
                    deployment: thresholds(
                        &answer.deployment_thresholds,
                        u64::from(admission.deployment_limit),
                    ),
                    day: answer.day,
                }),
                UsageOutcome::MemberLimit => {
                    refused(Scope::Member, Some(count(answer.member_limit)))
                }
                UsageOutcome::OrganizationLimit => {
                    refused(Scope::Organization, Some(count(answer.organization_limit)))
                }
                UsageOutcome::DeploymentLimit => refused(Scope::Deployment, None),
            }
        })
    }
    fn record<'a>(
        &'a self,
        admission: &'a Admission<'a>,
        day: &'a str,
        input_tokens: u64,
        output_tokens: u64,
    ) -> LedgerFuture<'a, bool> {
        Box::pin(async move {
            let tokens = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
            self.stores
                .workspace
                .record_model_usage(
                    &call(admission),
                    day,
                    tokens(input_tokens),
                    tokens(output_tokens),
                )
                .await
                .unwrap_or(false)
        })
    }
    fn peek<'a>(&'a self, admission: &'a Admission<'a>) -> LedgerFuture<'a, Option<Refusal>> {
        Box::pin(async move {
            let peek = self
                .stores
                .workspace
                .peek_model_usage(admission.organization, admission.principal)
                .await
                .ok()?;
            let member = peek
                .member_allowance
                .unwrap_or(i64::from(admission.member_default));
            let organization = peek
                .organization_allowance
                .unwrap_or(i64::from(admission.organization_default));
            if peek.member_calls >= member {
                Some(Refusal {
                    scope: Scope::Member,
                    allowance: Some(count(member)),
                })
            } else if peek.organization_calls >= organization {
                Some(Refusal {
                    scope: Scope::Organization,
                    allowance: Some(count(organization)),
                })
            } else {
                None
            }
        })
    }
}
