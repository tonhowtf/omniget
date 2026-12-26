use std::sync::RwLock;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentRules {
    pub social_actions_per_window: u32,
    pub approve_telegram: bool,
    pub approve_whatsapp_rules: bool,
    pub approve_cleanup: bool,
    pub media_budget_required: bool,
    pub mission_time_limit: bool,
    pub company_owner_only: bool,
    pub company_no_self_review: bool,
    pub company_own_branch_only: bool,
}

pub const STRICT: AgentRules = AgentRules {
    social_actions_per_window: 20,
    approve_telegram: true,
    approve_whatsapp_rules: true,
    approve_cleanup: true,
    media_budget_required: true,
    mission_time_limit: true,
    company_owner_only: true,
    company_no_self_review: true,
    company_own_branch_only: true,
};

impl Default for AgentRules {
    fn default() -> Self {
        STRICT
    }
}

static RULES: RwLock<AgentRules> = RwLock::new(STRICT);

#[cfg(test)]
thread_local! {
    static TEST_RULES: std::cell::Cell<Option<AgentRules>> = const { std::cell::Cell::new(None) };
}

pub fn get() -> AgentRules {
    #[cfg(test)]
    if let Some(rules) = TEST_RULES.get() {
        return rules;
    }
    RULES.read().map(|r| *r).unwrap_or(STRICT)
}

pub fn set(rules: AgentRules) {
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = rules;
}

#[cfg(test)]
pub(crate) fn with_rules<T>(rules: AgentRules, f: impl FnOnce() -> T) -> T {
    TEST_RULES.set(Some(rules));
    let out = f();
    TEST_RULES.set(None);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_field_keeps_the_strict_rule() {
        let r: AgentRules = serde_json::from_str(r#"{"socialActionsPerWindow":0}"#).unwrap();
        assert_eq!(
            r,
            AgentRules {
                social_actions_per_window: 0,
                ..STRICT
            }
        );
        assert_eq!(serde_json::from_str::<AgentRules>("{}").unwrap(), STRICT);
    }
}
