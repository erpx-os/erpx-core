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
        return Err(validation("String must contain at most 3000 character(s)"));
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

pub fn branch_capacity() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BRANCH_CAPACITY",
        "This company has reached its branch limit.",
    )
}

pub fn member_capacity() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MEMBER_CAPACITY",
        "This company has reached its member limit.",
    )
}

pub fn branch_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BRANCH_UNAVAILABLE",
        "Choose an active company branch.",
    )
}

pub fn member_exists() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MEMBER_EXISTS",
        "This person already has access. Use IAM to change assignments.",
    )
}

pub fn self_revoke() -> BusinessError {
    BusinessError::invalid("SELF_REVOKE", "Another owner must manage your own access.")
}

pub fn company_authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "A company-authorized HR administrator or owner is required.",
    )
}

pub fn invitation_iam_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_INVITATION_IAM_PORT_UNAVAILABLE",
        "The native beta invitation IAM fact is unavailable.",
    )
}

pub fn invitation_mail_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_INVITATION_MAIL_PORT_UNAVAILABLE",
        "The native beta invitation email fact is unavailable.",
    )
}

fn string_field<'a>(input: &'a Value, field: &str) -> Result<&'a str, BusinessError> {
    let raw = input.get(field).ok_or_else(|| validation("Required"))?;
    raw.as_str().ok_or_else(|| match raw {
        Value::Number(_) => validation("Expected string, received number"),
        Value::Bool(_) => validation("Expected string, received boolean"),
        Value::Array(_) => validation("Expected string, received array"),
        Value::Object(_) => validation("Expected string, received object"),
        _ => validation("Expected string, received null"),
    })
}

/// TS branch branch (`application/team.ts` `addBetaBranch`):
/// `z.string().trim().min(2).max(100).parse(name)` evaluated over
/// `input.name` (api.ts passes it unchecked). The trimmed value is the
/// stored display name, matching the feedback trim precedent.
pub fn parse_branch_name(input: &Value) -> Result<String, BusinessError> {
    let trimmed = string_field(input, "name")?.trim();
    if trimmed.chars().count() < 2 {
        return Err(validation("String must contain at least 2 character(s)"));
    }
    if trimmed.chars().count() > 100 {
        return Err(validation("String must contain at most 100 character(s)"));
    }
    Ok(trimmed.to_owned())
}

/// TS revoke branch (`application/api.ts`): `z.string().min(1).max(160)`
/// over `input.userId`, with no trim.
pub fn parse_revoke_user(input: &Value) -> Result<String, BusinessError> {
    let user = string_field(input, "userId")?;
    if user.chars().count() < 1 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    if user.chars().count() > 160 {
        return Err(validation("String must contain at most 160 character(s)"));
    }
    Ok(user.to_owned())
}

/// TS self-revoke rule (`application/api.ts` POST `revoke`): the target
/// may not be the actor.
pub fn ensure_not_self_revoke(target: &str, actor_user: &str) -> Result<(), BusinessError> {
    if target == actor_user {
        return Err(self_revoke());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationInput {
    pub email: String,
    pub branch_id: String,
    pub role: String,
}

fn valid_email(value: &str) -> bool {
    if value.is_empty()
        || value.chars().count() > 254
        || value.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
    {
        return false;
    }
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty() || local.chars().count() > 64 || domain.is_empty() || domain.contains('@')
    {
        return false;
    }
    if local.starts_with('.') || local.ends_with('.') || local.contains("..") {
        return false;
    }
    if !local.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'.' | b'!'
                    | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'/'
                    | b'='
                    | b'?'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'{'
                    | b'|'
                    | b'}'
                    | b'~'
                    | b'-'
            )
    }) {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return false;
    }
    for label in &labels {
        if label.is_empty()
            || label.chars().count() > 63
            || label.starts_with('-')
            || label.ends_with('-')
            || !label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        {
            return false;
        }
    }
    let tld = labels[labels.len() - 1];
    tld.chars().count() >= 2 && tld.bytes().all(|byte| byte.is_ascii_alphabetic())
}

/// TS invitation branch (`domain/team.ts` `invitationSchema`):
/// `email: z.email()` lowercased by transform (no trim),
/// `branchId: z.string().min(1).max(160)`,
/// `role: z.enum(["employee", "it_admin"]).default("employee")` where
/// the default applies only when the field is absent. Unknown keys are
/// stripped by zod's object default. The email check is a subset of
/// zod's validator (single `@`, bounded local part, dotted domain with
/// an alphabetic TLD); exotic RFC forms zod accepts may differ.
pub fn parse_invitation(input: &Value) -> Result<InvitationInput, BusinessError> {
    let email = string_field(input, "email")?;
    if !valid_email(email) {
        return Err(validation("Invalid email address"));
    }
    let branch_id = string_field(input, "branchId")?;
    if branch_id.chars().count() < 1 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    if branch_id.chars().count() > 160 {
        return Err(validation("String must contain at most 160 character(s)"));
    }
    let role = match input.get("role") {
        None => "employee",
        Some(Value::String(role)) if role == "employee" || role == "it_admin" => {
            if role == "employee" {
                "employee"
            } else {
                "it_admin"
            }
        }
        _ => {
            return Err(validation(
                "Invalid option: expected one of \"employee\"|\"it_admin\"",
            ));
        }
    };
    Ok(InvitationInput {
        email: email.to_lowercase(),
        branch_id: branch_id.to_owned(),
        role: role.to_owned(),
    })
}

pub fn legacy_checkout_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGACY_CHECKOUT_DISABLED",
        "Choose a Support plan in Usage & billing instead.",
    )
}

pub fn billing_link_port_unavailable() -> BusinessError {
    port_unavailable(
        "BETA_BILLING_LINK_PORT_UNAVAILABLE",
        "The native beta billing link fact is unavailable.",
    )
}

/// TS GET dispatch fallthrough (`application/api.ts`): unknown GET
/// sub-paths answer 404 `NOT_FOUND` / "Resource unavailable."
pub fn resource_unavailable() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Resource unavailable.")
}

/// TS POST dispatch fallthrough (`application/api.ts`): unknown POST
/// sub-paths answer 404 `NOT_FOUND` / "Action unavailable." after the
/// Idempotency-Key rule.
pub fn action_unavailable() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Action unavailable.")
}

/// TS billing branch (`application/api.ts` POST `billing`):
/// `z.enum(["checkout", "portal"]).parse(input.action)` after the
/// `holding_owner` authority gate (a composition precondition here).
pub fn parse_billing_action(input: &Value) -> Result<&'static str, BusinessError> {
    let action = string_field(input, "action")?;
    match action {
        "checkout" => Ok("checkout"),
        "portal" => Ok("portal"),
        _ => Err(validation(
            "Invalid option: expected one of \"checkout\"|\"portal\"",
        )),
    }
}

/// TS `billingLink` result guard (`application/beta-billing.ts` in the
/// billing owner): the Stripe session URL host must be
/// `checkout.stripe.com` or `billing.stripe.com` and the result is
/// `{url, testMode: true}`. Anything else fails closed; the normalized
/// two-key object is the wire result.
pub fn validate_billing_link(value: &Value) -> Result<Value, BusinessError> {
    let url = value
        .get("url")
        .and_then(Value::as_str)
        .ok_or_else(unavailable)?;
    let host = url
        .strip_prefix("https://")
        .ok_or_else(unavailable)?
        .split(['/', '?', '#', ':'])
        .next()
        .ok_or_else(unavailable)?;
    if !matches!(host, "checkout.stripe.com" | "billing.stripe.com")
        || value.get("testMode") != Some(&Value::Bool(true))
    {
        return Err(unavailable());
    }
    Ok(json!({"url": url, "testMode": true}))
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
            (
                json!({"body": "   "}),
                "String must contain at least 1 character(s)",
            ),
        ] {
            let error = parse_feedback_body(&input).unwrap_err();
            assert_eq!((error.code, error.message), ("VALIDATION_FAILED", message));
        }
        let long = "x".repeat(3001);
        assert_eq!(
            parse_feedback_body(&json!({"body": long}))
                .unwrap_err()
                .message,
            "String must contain at most 3000 character(s)"
        );
        let exact = "x".repeat(3000);
        assert_eq!(
            parse_feedback_body(&json!({"body": exact})).unwrap().len(),
            3000
        );
    }

    #[test]
    fn settings_assembly_pins_ts_keys_and_fact_shapes() {
        let data = assemble_settings(
            facts(),
            json!({"bytes": 42}),
            vec![invite()],
            vec![FeedbackItem {
                id: "k1".into(),
                body: "hi".into(),
                created_at: 5,
            }],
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

    #[test]
    fn branch_name_trims_and_bounds_like_zod() {
        assert_eq!(parse_branch_name(&json!({"name": "  HQ  "})).unwrap(), "HQ");
        for (input, message) in [
            (json!({}), "Required"),
            (json!({"name": 3}), "Expected string, received number"),
            (
                json!({"name": " x "}),
                "String must contain at least 2 character(s)",
            ),
        ] {
            let error = parse_branch_name(&input).unwrap_err();
            assert_eq!((error.code, error.message), ("VALIDATION_FAILED", message));
        }
        let long = "x".repeat(101);
        assert_eq!(
            parse_branch_name(&json!({"name": long}))
                .unwrap_err()
                .message,
            "String must contain at most 100 character(s)"
        );
        let exact = "x".repeat(100);
        assert_eq!(
            parse_branch_name(&json!({"name": exact})).unwrap().len(),
            100
        );
    }

    #[test]
    fn invitation_parses_email_branch_and_role_like_schema() {
        let parsed = parse_invitation(&json!({
            "email": "New.Person@Example.TEST",
            "branchId": "branch-1",
            "extra": "stripped",
        }))
        .unwrap();
        assert_eq!(
            parsed,
            InvitationInput {
                email: "new.person@example.test".into(),
                branch_id: "branch-1".into(),
                role: "employee".into(),
            }
        );
        assert_eq!(
            parse_invitation(
                &json!({"email": "a@example.test", "branchId": "b", "role": "it_admin"})
            )
            .unwrap()
            .role,
            "it_admin"
        );
        for bad_email in [
            "plain",
            "a@b",
            "a b@example.test",
            "@example.test",
            "a@example",
            "a@.test",
            "a@example..test",
            "a@example.t",
            ".a@example.test",
            "a..b@example.test",
            "a@-example.test",
        ] {
            let error =
                parse_invitation(&json!({"email": bad_email, "branchId": "b"})).unwrap_err();
            assert_eq!(
                (error.code, error.message),
                ("VALIDATION_FAILED", "Invalid email address"),
                "{bad_email}"
            );
        }
        assert_eq!(
            parse_invitation(&json!({"branchId": "b"}))
                .unwrap_err()
                .message,
            "Required"
        );
        assert_eq!(
            parse_invitation(&json!({"email": "a@example.test", "branchId": ""}))
                .unwrap_err()
                .message,
            "String must contain at least 1 character(s)"
        );
        for bad_role in [json!(null), json!("owner"), json!(3)] {
            assert_eq!(
                parse_invitation(
                    &json!({"email": "a@example.test", "branchId": "b", "role": bad_role})
                )
                .unwrap_err()
                .message,
                "Invalid option: expected one of \"employee\"|\"it_admin\""
            );
        }
    }

    #[test]
    fn revoke_user_bounds_and_self_rule_match_ts() {
        assert_eq!(
            parse_revoke_user(&json!({"userId": " user-2 "})).unwrap(),
            " user-2 "
        );
        assert_eq!(
            parse_revoke_user(&json!({"userId": ""}))
                .unwrap_err()
                .message,
            "String must contain at least 1 character(s)"
        );
        let long = "x".repeat(161);
        assert_eq!(
            parse_revoke_user(&json!({"userId": long}))
                .unwrap_err()
                .message,
            "String must contain at most 160 character(s)"
        );
        assert_eq!(
            parse_revoke_user(&json!({})).unwrap_err().message,
            "Required"
        );
        let error = ensure_not_self_revoke("user-1", "user-1").unwrap_err();
        assert_eq!(
            (error.code, error.message),
            ("SELF_REVOKE", "Another owner must manage your own access.")
        );
        assert!(ensure_not_self_revoke("user-2", "user-1").is_ok());
        assert_eq!(member_capacity().code, "MEMBER_CAPACITY");
        assert_eq!(branch_capacity().code, "BRANCH_CAPACITY");
        assert_eq!(branch_unavailable().code, "BRANCH_UNAVAILABLE");
        assert_eq!(member_exists().code, "MEMBER_EXISTS");
    }

    #[test]
    fn billing_action_and_link_match_billing_owner() {
        assert_eq!(
            parse_billing_action(&json!({"action": "checkout"})).unwrap(),
            "checkout"
        );
        assert_eq!(
            parse_billing_action(&json!({"action": "portal"})).unwrap(),
            "portal"
        );
        for (input, message) in [
            (json!({}), "Required"),
            (json!({"action": 3}), "Expected string, received number"),
            (
                json!({"action": "subscribe"}),
                "Invalid option: expected one of \"checkout\"|\"portal\"",
            ),
        ] {
            let error = parse_billing_action(&input).unwrap_err();
            assert_eq!((error.code, error.message), ("VALIDATION_FAILED", message));
        }
        let error = legacy_checkout_disabled();
        assert_eq!(
            (error.code, error.message),
            (
                "LEGACY_CHECKOUT_DISABLED",
                "Choose a Support plan in Usage & billing instead."
            )
        );
        assert_eq!(
            validate_billing_link(&json!({
                "url": "https://billing.stripe.com/p/session_1",
                "testMode": true,
                "extra": "dropped",
            }))
            .unwrap(),
            json!({"url": "https://billing.stripe.com/p/session_1", "testMode": true})
        );
        assert!(
            validate_billing_link(&json!({
                "url": "https://checkout.stripe.com/c/pay/cs_1?x=1",
                "testMode": true,
            }))
            .is_ok()
        );
        for bad in [
            json!({"url": "https://evil.example.test/x", "testMode": true}),
            json!({"url": "http://billing.stripe.com/x", "testMode": true}),
            json!({"url": "https://billing.stripe.com.evil.test/x", "testMode": true}),
            json!({"url": "https://billing.stripe.com/x", "testMode": false}),
            json!({"url": "https://billing.stripe.com/x"}),
            json!({"testMode": true}),
        ] {
            assert_eq!(
                validate_billing_link(&bad).unwrap_err(),
                unavailable(),
                "{bad}"
            );
        }
        assert_eq!(
            billing_link_port_unavailable().code,
            "BETA_BILLING_LINK_PORT_UNAVAILABLE"
        );
        assert_eq!(
            (resource_unavailable().code, resource_unavailable().message),
            ("NOT_FOUND", "Resource unavailable.")
        );
        assert_eq!(
            (action_unavailable().code, action_unavailable().message),
            ("NOT_FOUND", "Action unavailable.")
        );
    }
}
