//! Release I (docs/planning/RELEASE-I-PLANS-AND-ALLOWANCES.md, sections 5.1
//! and 5.3): the allowance keys and the per-organization map the hourly
//! windows read.
//!
//! The keys are a closed list in code (design D6: the table checks only a
//! key's format). `AllowanceKey` holds the list and each key's range; the
//! operator holds the same list (`ALLOWANCE_KEYS` in
//! `app/runtime/admission_operator.py`) and a test here compares the two.
//!
//! `Allowances` is a map of each organization's own rows, read synchronously
//! and never from the database on a request path. It is loaded once before
//! the process reports ready and reloaded every 60 seconds through
//! `genui_private.allowance` (one statement per organization), so a change
//! by `set-allowance` reaches the hourly windows within 60 seconds with no
//! restart. A failed reload keeps the last good map. A value outside its
//! key's range is ignored (and logged) and the fallback applies. The two AI
//! keys and `membership_days` are judged inside their definers and change at
//! once; they are in the list so the lists stay one, and are not read from
//! this map.
use crate::storage::Stores;
use std::{
    collections::HashMap,
    ops::RangeInclusive,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, OnceLock, PoisonError, RwLock,
    },
};

/// The closed list of allowance keys (design section 5.1).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AllowanceKey {
    AiCallsPerMemberPerDay,
    AiCallsPerDay,
    McpCallsPerTokenPerHour,
    McpCallsPerMemberPerHour,
    AgentTokenMintsPerMemberPerHour,
    AgentTokensPerMember,
    MemberWritesPerHour,
    CommandWritesPerHour,
    MembershipDays,
}
impl AllowanceKey {
    pub const ALL: [Self; 9] = [
        Self::AiCallsPerMemberPerDay,
        Self::AiCallsPerDay,
        Self::McpCallsPerTokenPerHour,
        Self::McpCallsPerMemberPerHour,
        Self::AgentTokenMintsPerMemberPerHour,
        Self::AgentTokensPerMember,
        Self::MemberWritesPerHour,
        Self::CommandWritesPerHour,
        Self::MembershipDays,
    ];
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AiCallsPerMemberPerDay => "ai_calls_per_member_per_day",
            Self::AiCallsPerDay => "ai_calls_per_day",
            Self::McpCallsPerTokenPerHour => "mcp_calls_per_token_per_hour",
            Self::McpCallsPerMemberPerHour => "mcp_calls_per_member_per_hour",
            Self::AgentTokenMintsPerMemberPerHour => "agent_token_mints_per_member_per_hour",
            Self::AgentTokensPerMember => "agent_tokens_per_member",
            Self::MemberWritesPerHour => "member_writes_per_hour",
            Self::CommandWritesPerHour => "command_writes_per_hour",
            Self::MembershipDays => "membership_days",
        }
    }
    /// The values the key may hold. A value of 0 for an AI key turns AI off
    /// for the organization; the hourly keys start at 1 because a zero
    /// window would lock members out of writing.
    pub const fn range(self) -> RangeInclusive<i64> {
        match self {
            Self::AiCallsPerMemberPerDay => 0..=100_000,
            Self::AiCallsPerDay => 0..=1_000_000,
            Self::McpCallsPerTokenPerHour
            | Self::McpCallsPerMemberPerHour
            | Self::AgentTokenMintsPerMemberPerHour
            | Self::MemberWritesPerHour
            | Self::CommandWritesPerHour => 1..=100_000,
            Self::AgentTokensPerMember => 0..=100,
            Self::MembershipDays => 1..=400,
        }
    }
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|key| key.as_str() == name)
    }
    /// Every key's name, in the list's order.
    pub fn names() -> [&'static str; 9] {
        Self::ALL.map(Self::as_str)
    }
}

/// Each organization's own allowance rows, as last loaded.
#[derive(Debug, Default)]
pub struct Allowances {
    map: RwLock<HashMap<String, HashMap<AllowanceKey, i64>>>,
}
impl Allowances {
    /// The organization's value for `key`, when it has a row in range.
    pub fn get(&self, organization: &str, key: AllowanceKey) -> Option<i64> {
        self.map
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(organization)
            .and_then(|values| values.get(&key).copied())
    }
    /// Replaces the organization's values with `rows` (key name and stored
    /// value, `None` for no row). An unknown key or a value outside its
    /// key's range is left out, so the fallback applies; returns how many
    /// were left out.
    pub fn replace(&self, organization: &str, rows: &[(String, Option<i64>)]) -> usize {
        let mut values = HashMap::new();
        let mut ignored = 0;
        for (name, value) in rows {
            let Some(value) = value else { continue };
            match AllowanceKey::parse(name) {
                Some(key) if key.range().contains(value) => {
                    values.insert(key, *value);
                }
                _ => ignored += 1,
            }
        }
        self.map
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(organization.to_owned(), values);
        ignored
    }
}

/// The process's map: every `Limiter` the binary builds reads it.
pub fn process() -> Arc<Allowances> {
    static MAP: OnceLock<Arc<Allowances>> = OnceLock::new();
    MAP.get_or_init(Arc::default).clone()
}

/// One load of every registry organization's allowances into `map`. `false`
/// when any organization could not be read: its last good values stay, and
/// `allowances.refresh_failed` is logged.
pub async fn load_into(stores: &Stores, map: &Allowances) -> bool {
    let names = AllowanceKey::names();
    let mut loaded = true;
    for organization in stores.workspace.allowance_organizations() {
        match stores
            .workspace
            .organization_allowances(&organization, &names)
            .await
        {
            Ok(rows) => {
                let ignored = map.replace(&organization, &rows);
                if ignored > 0 {
                    tracing::warn!(
                        event = "allowances.value_ignored",
                        organization,
                        ignored,
                        "an allowance value outside its key's range is ignored; the default applies"
                    );
                }
            }
            Err(_) => {
                loaded = false;
                tracing::warn!(
                    event = "allowances.refresh_failed",
                    organization,
                    "allowances could not be read; the last loaded values stay"
                );
            }
        }
    }
    loaded
}
/// Whether one load of every organization has succeeded in this process.
static LOADED: AtomicBool = AtomicBool::new(false);
/// [`load_into`] the process's map; the first full success marks the process
/// loaded, which `/health/ready` requires (design section 5.3: a lowered
/// hourly key never reads as the default after a restart).
pub async fn load(stores: &Stores) -> bool {
    let loaded = load_into(stores, &process()).await;
    if loaded {
        LOADED.store(true, Ordering::Release);
    }
    loaded
}
/// See [`LOADED`].
pub fn loaded() -> bool {
    LOADED.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The operator's closed list (`ALLOWANCE_KEYS`), read from its source:
    /// key name, least and greatest value.
    fn operator_keys() -> Vec<(String, i64, i64)> {
        let source = include_str!("../../runtime/admission_operator.py");
        let start = source
            .find("ALLOWANCE_KEYS = {")
            .expect("the operator's list");
        let block = &source[start..start + source[start..].find("\n}\n").unwrap()];
        block
            .lines()
            .skip(1)
            .map(|line| {
                let (key, rest) = line.trim().split_once(": (").expect("one key per line");
                let mut numbers = rest.split(',').map(str::trim);
                (
                    key.trim_matches('"').to_owned(),
                    numbers.next().unwrap().parse().unwrap(),
                    numbers.next().unwrap().parse().unwrap(),
                )
            })
            .collect()
    }

    #[test]
    fn the_service_and_the_operator_hold_the_same_keys_and_ranges() {
        let service: Vec<(String, i64, i64)> = AllowanceKey::ALL
            .into_iter()
            .map(|key| {
                (
                    key.as_str().to_owned(),
                    *key.range().start(),
                    *key.range().end(),
                )
            })
            .collect();
        assert_eq!(service, operator_keys());
        assert_eq!(service.len(), 9);
        for key in AllowanceKey::ALL {
            assert_eq!(AllowanceKey::parse(key.as_str()), Some(key));
            // The table's own format check (migration 0027).
            let name = key.as_str();
            assert!(
                (3..=63).contains(&name.len())
                    && name.starts_with(|c: char| c.is_ascii_lowercase())
            );
            assert!(name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'));
        }
        assert_eq!(AllowanceKey::parse("seats_total"), None);
    }

    #[test]
    fn an_unknown_key_and_a_value_out_of_range_are_ignored_and_a_reload_replaces() {
        let map = Allowances::default();
        const ORG: &str = "00000000-0000-4000-8000-0000000000a1";
        assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), None);
        let rows = |pairs: &[(&str, Option<i64>)]| -> Vec<(String, Option<i64>)> {
            pairs.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect()
        };
        let ignored = map.replace(
            ORG,
            &rows(&[
                ("member_writes_per_hour", Some(5)),
                ("command_writes_per_hour", Some(0)),
                ("mcp_calls_per_member_per_hour", Some(100_001)),
                ("seats_total", Some(3)),
                ("agent_tokens_per_member", Some(0)),
                ("membership_days", None),
            ]),
        );
        assert_eq!(ignored, 3);
        assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), Some(5));
        assert_eq!(map.get(ORG, AllowanceKey::CommandWritesPerHour), None);
        assert_eq!(map.get(ORG, AllowanceKey::McpCallsPerMemberPerHour), None);
        assert_eq!(map.get(ORG, AllowanceKey::AgentTokensPerMember), Some(0));
        assert_eq!(map.get(ORG, AllowanceKey::MembershipDays), None);
        assert_eq!(
            map.get(
                "00000000-0000-4000-8000-0000000000a2",
                AllowanceKey::MemberWritesPerHour
            ),
            None,
            "another organization keeps its defaults"
        );
        // A reload replaces the organization's values whole: a removed row is the default again.
        assert_eq!(
            map.replace(ORG, &rows(&[("member_writes_per_hour", None)])),
            0
        );
        assert_eq!(map.get(ORG, AllowanceKey::MemberWritesPerHour), None);
        assert_eq!(map.get(ORG, AllowanceKey::AgentTokensPerMember), None);
    }
}
