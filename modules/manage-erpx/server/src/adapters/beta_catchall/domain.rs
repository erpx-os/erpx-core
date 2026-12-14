//! Pure domain rules for the retained beta settings/feedback paths.
//!
//! Mirrors the TS branches in `application/api.ts`: settings month is
//! `new Date(now).toISOString().slice(0, 7)` (UTC `YYYY-MM`), feedback
//! body is `z.string().trim().min(1).max(3000)`, and settings data keys
//! are `policy, usage, files, invites, feedback, reports, billing` in
//! that assembly order. Zod length counts JS string length; this port
//! counts Unicode scalars, matching the sibling `beta_feed` precedent.
use crate::adapters::beta_settings::domain::BetaSettingsFacts;
use crate::adapters::native_lane_34::domain::{FeedbackItem, InvitationItem};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

pub fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_CATCHALL_REQUEST_INVALID",
        "Use a bounded Company, user and registered Holding target.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANAGE_ERPX_BETA_CATCHALL_UNAVAILABLE",
        "The native Manage ERPX beta settings/feedback service is unavailable.",
    )
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANAGE_ERPX_BETA_CATCHALL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn port_unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

pub fn files_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_SETTINGS_FILES_PORT_UNAVAILABLE",
        "The native beta settings files fact is unavailable.",
    )
}

pub fn reports_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_SETTINGS_REPORTS_PORT_UNAVAILABLE",
        "The native beta settings reports fact is unavailable.",
    )
}

pub fn billing_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_SETTINGS_BILLING_PORT_UNAVAILABLE",
        "The native beta settings billing fact is unavailable.",
    )
}

/// UTC `YYYY-MM` for a millisecond epoch, mirroring
/// `new Date(ms).toISOString().slice(0, 7)`. Civil-from-days algorithm
/// (Howard Hinnant) over the UTC day count; negative epochs fail closed
/// through the caller's clock domain (system time is never negative here).
pub fn month_of(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}")
}

/// TS feedback branch: `z.string().trim().min(1).max(3000).parse(input.body)`.
/// The trimmed value is the stored body. Non-object input, a missing field
/// or a non-string field keep the TS outcomes (`Required` / zod type text).
pub fn parse_feedback_body(input: &Value) -> Result<String, BusinessError> {
    let raw = input.get("body").ok_or_else(|| validation("Required"))?;
    let text = raw.as_str().ok_or_else(|| match raw {
        Value::Number(_) => validation("Expected string, received number"),
        Value::Bool(_) => validation("Expected string, received boolean"),
        Value::Array(_) => validation("Expected string, received array"),
        Value::Object(_) => validation("Expected string, received object"),
        _ => validation("Expected string, received null"),
    })?;
    let trimmed = text.trim();
    if trimmed.chars().count() < 1 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    if trimmed.chars().count() > 3000 {
        return Err(validation(
            "String must contain at most 3000 character(s)",
        ));
    }
    Ok(trimmed.to_owned())
}

/// TS settings assembly (`application/api.ts` GET `settings`). `files`
/// must be null or an object with a numeric `bytes` (the files-owner
/// storage row), `reports` an array of at most 100 report objects (the
/// collaboration lane-15 cap), and `billing` null or an object (the
/// billing-owner status row). Anything else fails closed.
pub fn assemble_settings(
    facts: BetaSettingsFacts,
    files: Value,
    invites: Vec<InvitationItem>,
    feedback: Vec<FeedbackItem>,
    reports: Value,
    billing: Value,
) -> Result<Value, BusinessError> {
    match &files {
        Value::Null => {}
        Value::Object(row) if row.get("bytes").is_some_and(Value::is_number) => {}
        _ => return Err(unavailable()),
    }
    match &reports {
        Value::Array(rows) if rows.len() <= 100 && rows.iter().all(Value::is_object) => {}
        _ => return Err(unavailable()),
    }
    match &billing {
        Value::Null | Value::Object(_) => {}
        _ => return Err(unavailable()),
    }
    Ok(json!({
        "policy": serde_json::to_value(facts.policy).map_err(|_| unavailable())?,
        "usage": serde_json::to_value(facts.usage).map_err(|_| unavailable())?,
        "files": files,
        "invites": serde_json::to_value(invites).map_err(|_| unavailable())?,
        "feedback": serde_json::to_value(feedback).map_err(|_| unavailable())?,
        "reports": reports,
        "billing": billing,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::beta_settings::domain::{BetaSettingsPolicy, BetaSettingsUsage};

    fn facts() -> BetaSettingsFacts {
        BetaSettingsFacts {
            policy: Some(BetaSettingsPolicy {
                company_id: "acme:co".into(),
                member_limit: 10,
                branch_limit: 3,
                ai_monthly_limit: 100,
                storage_bytes: 1_000,
                created_at: 1_700_000_000_000,
            }),
            usage: Some(BetaSettingsUsage {
                requests: 2,
                input_tokens: Some(11),
                output_tokens: None,
            }),
        }
    }

    fn invite() -> InvitationItem {
        InvitationItem {
            id: "invite-1".into(),
            email: "a@example.test".into(),
            branch_id: "b1".into(),
            expires_at: 1_800_000_000_000,
            accepted_at: None,
            revoked_at: None,
            invitation_state: "Invited".into(),
        }
    }

    #[test]
    fn month_of_matches_iso_month_boundaries() {
        assert_eq!(month_of(0), "1970-01");
        assert_eq!(month_of(1_788_000_000_000), "2026-08");
        assert_eq!(month_of(1_790_000_000_000), "2026-09");
        // 2024-02-29 leap day and 2024-03-01.
        assert_eq!(month_of(1_709_164_800_000), "2024-02");
        assert_eq!(month_of(1_709_251_200_000), "2024-03");
        // 2026-12-31 / 2027-01-01 year rollover.
        assert_eq!(month_of(1_799_020_800_000), "2027-01");
    }

    #[test]
    fn feedback_body_trims_and_bounds_like_zod() {
        assert_eq!(
            parse_feedback_body(&json!({"body": "  hello  "})).unwrap(),
            "hello"
        );
        for (input, message) in [
            (json!({}), "Required"),
            (json!({"body": 3}), "Expected string, received number"),
            (json!({"body": "   "}), "String must contain at least 1 character(s)"),
        ] {
            let error = parse_feedback_body(&input).unwrap_err();
            assert_eq!((error.code, error.message), ("VALIDATION_FAILED", message));
        }
        let long = "x".repeat(3001);
        assert_eq!(
            parse_feedback_body(&json!({"body": long})).unwrap_err().message,
            "String must contain at most 3000 character(s)"
        );
        let exact = "x".repeat(3000);
        assert_eq!(parse_feedback_body(&json!({"body": exact})).unwrap().len(), 3000);
    }

    #[test]
    fn settings_assembly_pins_ts_keys_and_fact_shapes() {
        let data = assemble_settings(
            facts(),
            json!({"bytes": 42}),
            vec![invite()],
            vec![FeedbackItem { id: "k1".into(), body: "hi".into(), created_at: 5 }],
            json!([{"id": "r1", "reason": "spam", "post_id": "p1", "state": "published"}]),
            Value::Null,
        )
        .unwrap();
        assert_eq!(
            data,
            json!({
                "policy": {"company_id": "acme:co", "member_limit": 10, "branch_limit": 3, "ai_monthly_limit": 100, "storage_bytes": 1000, "created_at": 1700000000000_i64},
                "usage": {"requests": 2, "inputTokens": 11, "outputTokens": null},
                "files": {"bytes": 42},
                "invites": [{"id": "invite-1", "email": "a@example.test", "branch_id": "b1", "expires_at": 1800000000000_i64, "accepted_at": null, "revoked_at": null, "invitation_state": "Invited"}],
                "feedback": [{"id": "k1", "body": "hi", "created_at": 5}],
                "reports": [{"id": "r1", "reason": "spam", "post_id": "p1", "state": "published"}],
                "billing": null,
            })
        );
    }

    #[test]
    fn settings_assembly_fails_closed_on_bad_cross_owner_facts() {
        for (files, reports, billing) in [
            (json!({"bytes": "x"}), json!([]), Value::Null),
            (Value::Null, json!({"rows": []}), Value::Null),
            (Value::Null, json!([]), json!([])),
        ] {
            assert_eq!(
                assemble_settings(facts(), files, vec![], vec![], reports, billing).unwrap_err(),
                unavailable()
            );
        }
        let many = Value::Array((0..101).map(|_| json!({"id": "r"})).collect());
        assert_eq!(
            assemble_settings(facts(), Value::Null, vec![], vec![], many, Value::Null).unwrap_err(),
            unavailable()
        );
    }
}
