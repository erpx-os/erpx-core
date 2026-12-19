//! Pure domain types for the native beta settings owner facts.
//!
//! The `settings` response in the TypeScript beta application composes
//! `policy` and `usage` from manage_erpx-owned rows alongside cross-owner
//! facts (files, reports, billing) that stay behind composition. This module
//! owns only the two manage_erpx projections: the beta_policy point read and
//! the AI-usage UNION aggregate. Both statements are the byte-identical
//! registered literals in `native_owner_read_sql`; this module pins their
//! bind counts and the response invariants, and carries no executable SQL.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

/// One pinned `beta_policy` row. Field names are part of the wire contract
/// consumed by the TypeScript settings projection.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BetaSettingsPolicy {
    pub company_id: String,
    pub member_limit: i64,
    pub branch_limit: i64,
    pub ai_monthly_limit: i64,
    pub storage_bytes: i64,
    pub created_at: i64,
}

impl BetaSettingsPolicy {
    /// Fail closed on any impossible projection. Limits and the creation
    /// timestamp are non-negative counts and millisecond epochs.
    pub fn validated(self) -> Result<Self, BusinessError> {
        if self.company_id.is_empty()
            || self.company_id.chars().count() > 200
            || self.member_limit < 0
            || self.branch_limit < 0
            || self.ai_monthly_limit < 0
            || self.storage_bytes < 0
            || self.created_at < 0
        {
            return Err(unavailable());
        }
        Ok(self)
    }
}

/// One pinned AI-usage aggregate row. `sum(...)` over an empty set is SQL
/// NULL, so the token totals stay optional; `requests` is a count.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BetaSettingsUsage {
    pub requests: i64,
    #[serde(rename = "inputTokens")]
    pub input_tokens: Option<i64>,
    #[serde(rename = "outputTokens")]
    pub output_tokens: Option<i64>,
}

impl BetaSettingsUsage {
    /// Fail closed on any impossible projection. Counts cannot be negative.
    pub fn validated(self) -> Result<Self, BusinessError> {
        if self.requests < 0
            || self.input_tokens.is_some_and(|value| value < 0)
            || self.output_tokens.is_some_and(|value| value < 0)
        {
            return Err(unavailable());
        }
        Ok(self)
    }
}

/// The owner settings facts before transport shaping. Either fact may be
/// absent: the policy row is optional and the usage aggregate may be NULL.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BetaSettingsFacts {
    pub policy: Option<BetaSettingsPolicy>,
    pub usage: Option<BetaSettingsUsage>,
}

impl BetaSettingsFacts {
    pub fn validated(self) -> Result<Self, BusinessError> {
        let policy = self.policy.map(BetaSettingsPolicy::validated).transpose()?;
        let usage = self.usage.map(BetaSettingsUsage::validated).transpose()?;
        Ok(Self { policy, usage })
    }
}

/// The exact response envelope consumed by the TypeScript settings client.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BetaSettingsResponse {
    pub policy: Option<BetaSettingsPolicy>,
    pub usage: Option<BetaSettingsUsage>,
}

impl From<BetaSettingsFacts> for BetaSettingsResponse {
    fn from(facts: BetaSettingsFacts) -> Self {
        Self {
            policy: facts.policy,
            usage: facts.usage,
        }
    }
}

pub fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_SETTINGS_REQUEST_INVALID",
        "Use a bounded Company, month and registered Holding target.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANAGE_ERPX_BETA_SETTINGS_UNAVAILABLE",
        "The native Manage ERPX beta settings read is unavailable.",
    )
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_SETTINGS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Usage months are `YYYY-MM` strings, mirroring the TypeScript settings
/// projection `clock.now().toISOString().slice(0, 7)`.
pub fn valid_month(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 7 || bytes[4] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit) || !bytes[5..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let month: u32 = value[5..].parse().unwrap_or(0);
    (1..=12).contains(&month)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_owner_read_sql::{
        ME_RD_BETA_AI_USAGE, ME_RD_BETA_POLICY_POINT_ALL, read_statement,
    };

    fn policy() -> BetaSettingsPolicy {
        BetaSettingsPolicy {
            company_id: "acme:co".to_owned(),
            member_limit: 10,
            branch_limit: 3,
            ai_monthly_limit: 100,
            storage_bytes: 1_000,
            created_at: 1_700_000_000_000,
        }
    }

    #[test]
    fn registered_statements_keep_their_bind_counts() {
        let policy = read_statement(ME_RD_BETA_POLICY_POINT_ALL).expect("policy read");
        assert_eq!(policy.sql, "SELECT * FROM beta_policy WHERE company_id=?");
        assert_eq!(policy.bind_count, 1);
        assert_eq!(policy.sql.matches('?').count(), 1);
        let usage = read_statement(ME_RD_BETA_AI_USAGE).expect("usage read");
        assert_eq!(usage.bind_count, 4);
        assert_eq!(usage.sql.matches('?').count(), 4);
        assert!(usage.sql.starts_with("SELECT count(*) requests"));
        assert!(usage.sql.contains("sum(input_tokens) inputTokens"));
        assert!(usage.sql.contains("sum(output_tokens) outputTokens"));
    }

    #[test]
    fn validates_the_pinned_facts_and_envelope() {
        let facts = BetaSettingsFacts {
            policy: Some(policy()),
            usage: Some(BetaSettingsUsage {
                requests: 4,
                input_tokens: Some(120),
                output_tokens: None,
            }),
        };
        assert_eq!(facts.clone().validated(), Ok(facts.clone()));
        let body = serde_json::to_string(&BetaSettingsResponse::from(facts)).expect("json");
        assert!(body.contains(r#""policy":{"company_id":"acme:co""#));
        assert!(body.contains(r#""member_limit":10"#));
        assert!(body.contains(r#""storage_bytes":1000"#));
        assert!(body.contains(r#""usage":{"requests":4,"inputTokens":120,"outputTokens":null}"#));
        let empty = BetaSettingsResponse::from(BetaSettingsFacts {
            policy: None,
            usage: None,
        });
        assert_eq!(
            serde_json::to_string(&empty).expect("json"),
            r#"{"policy":null,"usage":null}"#
        );
    }

    #[test]
    fn company_id_bound_counts_unicode_scalars() {
        assert!(BetaSettingsPolicy {
            company_id: "ก".repeat(200),
            ..policy()
        }
        .validated()
        .is_ok());
        assert!(BetaSettingsPolicy {
            company_id: "😀".repeat(200),
            ..policy()
        }
        .validated()
        .is_ok());
        assert!(BetaSettingsPolicy {
            company_id: "ก".repeat(201),
            ..policy()
        }
        .validated()
        .is_err());
    }

    #[test]
    fn rejects_negative_limits_counts_and_timestamps() {
        assert_eq!(
            BetaSettingsPolicy {
                member_limit: -1,
                ..policy()
            }
            .validated()
            .unwrap_err(),
            unavailable()
        );
        assert_eq!(
            BetaSettingsPolicy {
                storage_bytes: -1,
                ..policy()
            }
            .validated()
            .unwrap_err(),
            unavailable()
        );
        assert_eq!(
            BetaSettingsUsage {
                requests: -1,
                input_tokens: None,
                output_tokens: None,
            }
            .validated()
            .unwrap_err(),
            unavailable()
        );
        assert_eq!(
            BetaSettingsUsage {
                requests: 0,
                input_tokens: Some(-5),
                output_tokens: None,
            }
            .validated()
            .unwrap_err(),
            unavailable()
        );
    }

    #[test]
    fn accepts_only_bounded_yyyy_mm_months() {
        assert!(valid_month("2026-01"));
        assert!(valid_month("2026-12"));
        assert!(valid_month("1999-09"));
        assert!(!valid_month("2026-00"));
        assert!(!valid_month("2026-13"));
        assert!(!valid_month("2026-1"));
        assert!(!valid_month("26-01"));
        assert!(!valid_month("2026/01"));
        assert!(!valid_month("abcd-ef"));
        assert!(!valid_month(&"ก".repeat(7)));
        assert!(!valid_month(&"😀".repeat(7)));
        assert!(!valid_month("2026-0ก"));
        assert!(!valid_month(""));
    }
}
