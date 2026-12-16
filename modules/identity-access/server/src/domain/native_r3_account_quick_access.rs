//! Pure scope and reply rules for `GET|POST /api/v1/account/quick-access/{area}`.
//!
//! Sources ported byte-for-byte (read-only references):
//! - The retired `adapters/account-quick-access-request.ts` scope derivation:
//!   `surface = account-{area}` with `contextKey = account` by default; the
//!   work-role branch replaces both (`account-work-role`, `workspaceBase` of
//!   the validated `from` scope) and rejects a work-role access identity that
//!   differs from the session user with 401 `SESSION_REVOKED`.
//! - `adapters/native-account-entry.ts` `preference(data, true)`: the reply
//!   pin (exact `pinnedIds`/`version` keys, safe non-negative version, null or
//!   at most six unique pins of 1..200 UTF-16 units).
//!
//! The item catalogue itself (`accountQuickAccessItems`, area parsing,
//! `safeReturnPath`, workspace parsing) is already ported in
//! `adapters/native_r3_quick_access_ports.rs` and is not duplicated here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Largest `Number.isSafeInteger` magnitude in the TypeScript reply pin.
const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;

/// The validated preference reply shared by the account quick-access read
/// and save (`{pinnedIds, version}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAccessPreference {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

impl QuickAccessPreference {
    pub fn into_value(self) -> Value {
        serde_json::json!({
            "pinnedIds": self.pinned_ids,
            "version": self.version,
        })
    }
}

/// One validated save change (the retired route's strict body plus the
/// `Idempotency-Key` the command guard extracted).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAccessChange {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub request_key: String,
}

/// Verified preference scope for one account area: the `surface` and
/// `context_key` the retired request derived, plus the domain item ids in
/// `accountQuickAccessItems` order (`availableIds`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DerivedScope {
    pub surface: String,
    pub context_key: String,
    pub available_ids: Vec<String>,
}

/// Work-role facts the caller resolves from the validated `from` page:
/// `workspaceBase(parsed.scope)` and whether `workRoleOptions` found any
/// option (`options.length > 0` feeds `hasRoles`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkRoleScopeFacts {
    pub context_key: String,
    pub has_roles: bool,
}

fn unknown_area() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Unknown account area.")
}

fn invalid_return_path() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INVALID_RETURN_PATH",
        "Choose a valid workspace page.",
    )
}

/// Exact `surface`/`contextKey` derivation of the retired request. Unknown
/// areas keep the route's 404; the work-role branch requires its validated
/// facts and answers the exact 422 for a missing scope. Non-work-role areas
/// never read the work-role facts, as in TypeScript.
pub fn surface_context(
    area: &str,
    work_role: Option<&WorkRoleScopeFacts>,
) -> Result<(String, String), BusinessError> {
    match area {
        "my-access" | "security" => Ok((format!("account-{area}"), "account".to_owned())),
        "work-role" => {
            let facts = work_role.ok_or_else(invalid_return_path)?;
            Ok(("account-work-role".to_owned(), facts.context_key.clone()))
        }
        _ => Err(unknown_area()),
    }
}

/// Assemble the full verified scope once the caller has computed
/// `available_ids` in domain order (the ports item catalogue).
pub fn derive_scope(
    area: &str,
    available_ids: Vec<String>,
    work_role: Option<&WorkRoleScopeFacts>,
) -> Result<DerivedScope, BusinessError> {
    let (surface, context_key) = surface_context(area, work_role)?;
    Ok(DerivedScope {
        surface,
        context_key,
        available_ids,
    })
}

/// The retired work-role identity guard: the access opened for the `from`
/// scope must belong to the current session user, else 401 `SESSION_REVOKED`.
pub fn check_work_role_actor(
    access_user_id: &str,
    session_user_id: &str,
) -> Result<(), BusinessError> {
    if access_user_id != session_user_id {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "The current personal account changed.",
        ));
    }
    Ok(())
}

fn invalid_reply() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID",
        "The native Account entry reply was invalid.",
    )
}

/// Exact port of the `preference(data, true)` reply pin from
/// `native-account-entry.ts`: an object with exactly the `pinnedIds` and
/// `version` keys, a safe non-negative integer version, and pinned ids that
/// are null or at most six unique strings of 1..200 UTF-16 units. Any drift
/// fails closed with the exact 503 reply error.
pub fn pin_preference(value: &Value) -> Result<QuickAccessPreference, BusinessError> {
    let Value::Object(map) = value else {
        return Err(invalid_reply());
    };
    if map.len() != 2 || !map.contains_key("pinnedIds") || !map.contains_key("version") {
        return Err(invalid_reply());
    }
    let version = pin_version(map.get("version").unwrap())?;
    let pinned_ids = pin_ids(map.get("pinnedIds").unwrap())?;
    Ok(QuickAccessPreference {
        pinned_ids,
        version,
    })
}

fn pin_version(value: &Value) -> Result<i64, BusinessError> {
    let Some(number) = value.as_number() else {
        return Err(invalid_reply());
    };
    let Some(version) = number.as_i64() else {
        return Err(invalid_reply());
    };
    if !(0..=MAX_SAFE_VERSION).contains(&version) {
        return Err(invalid_reply());
    }
    Ok(version)
}

fn pin_ids(value: &Value) -> Result<Option<Vec<String>>, BusinessError> {
    if value.is_null() {
        return Ok(None);
    }
    let Value::Array(items) = value else {
        return Err(invalid_reply());
    };
    if items.len() > 6 {
        return Err(invalid_reply());
    }
    let mut ids: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        let Value::String(text) = item else {
            return Err(invalid_reply());
        };
        let length = text.encode_utf16().count();
        if length == 0 || length > 200 || ids.iter().any(|id| id == text) {
            return Err(invalid_reply());
        }
        ids.push(text.clone());
    }
    Ok(Some(ids))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn work_role_facts() -> WorkRoleScopeFacts {
        WorkRoleScopeFacts {
            context_key: "/holdings/acme/branches/east".to_owned(),
            has_roles: true,
        }
    }

    #[test]
    fn surface_context_defaults_from_area() {
        assert_eq!(
            surface_context("my-access", None).unwrap(),
            ("account-my-access".to_owned(), "account".to_owned())
        );
        assert_eq!(
            surface_context("security", None).unwrap(),
            ("account-security".to_owned(), "account".to_owned())
        );
        // Non-work-role areas ignore work-role facts entirely.
        assert_eq!(
            surface_context("my-access", Some(&work_role_facts())).unwrap(),
            ("account-my-access".to_owned(), "account".to_owned())
        );
    }

    #[test]
    fn surface_context_work_role_uses_validated_facts() {
        assert_eq!(
            surface_context("work-role", Some(&work_role_facts())).unwrap(),
            (
                "account-work-role".to_owned(),
                "/holdings/acme/branches/east".to_owned()
            )
        );
        let missing = surface_context("work-role", None).unwrap_err();
        assert_eq!(missing.kind, FailureKind::InvalidInput);
        assert_eq!(missing.code, "INVALID_RETURN_PATH");
        assert_eq!(missing.message, "Choose a valid workspace page.");
    }

    #[test]
    fn surface_context_unknown_area_is_route_404() {
        for area in ["", "unknown", "My-Access", "workRole"] {
            let error = surface_context(area, Some(&work_role_facts())).unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound, "area={area:?}");
            assert_eq!(error.code, "NOT_FOUND", "area={area:?}");
            assert_eq!(error.message, "Unknown account area.", "area={area:?}");
        }
    }

    #[test]
    fn derive_scope_carries_available_ids_in_order() {
        let scope = derive_scope(
            "work-role",
            vec!["choose-role".to_owned(), "access".to_owned()],
            Some(&work_role_facts()),
        )
        .unwrap();
        assert_eq!(scope.surface, "account-work-role");
        assert_eq!(scope.context_key, "/holdings/acme/branches/east");
        assert_eq!(scope.available_ids, ["choose-role", "access"]);
    }

    #[test]
    fn work_role_actor_must_match_session_user() {
        assert!(check_work_role_actor("user-1", "user-1").is_ok());
        let error = check_work_role_actor("user-2", "user-1").unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "SESSION_REVOKED");
        assert_eq!(error.message, "The current personal account changed.");
    }

    #[test]
    fn pin_preference_accepts_exact_reply_shapes() {
        assert_eq!(
            pin_preference(&json!({"pinnedIds": null, "version": 0})).unwrap(),
            QuickAccessPreference {
                pinned_ids: None,
                version: 0,
            }
        );
        assert_eq!(
            pin_preference(&json!({"pinnedIds": ["access", "security"], "version": 3})).unwrap(),
            QuickAccessPreference {
                pinned_ids: Some(vec!["access".to_owned(), "security".to_owned()]),
                version: 3,
            }
        );
        assert_eq!(
            pin_preference(&json!({"pinnedIds": [], "version": 9007199254740991_i64}))
                .unwrap()
                .version,
            9007199254740991
        );
        let pinned = pin_preference(&json!({"pinnedIds": ["access"], "version": 1})).unwrap();
        assert_eq!(
            pinned.into_value(),
            json!({"pinnedIds": ["access"], "version": 1})
        );
    }

    #[test]
    fn pin_preference_rejects_every_drift() {
        let long = "x".repeat(201);
        for value in [
            json!({"pinnedIds": ["a"], "version": 1, "extra": true}),
            json!({"pinnedIds": ["a"]}),
            json!({"version": 1}),
            json!({"pinnedIds": ["a"], "version": -1}),
            json!({"pinnedIds": ["a"], "version": 1.5}),
            json!({"pinnedIds": ["a"], "version": 9007199254740992_i64}),
            json!({"pinnedIds": ["a"], "version": "1"}),
            json!({"pinnedIds": ["a", "a"], "version": 1}),
            json!({"pinnedIds": [""], "version": 1}),
            json!({"pinnedIds": [long.as_str()], "version": 1}),
            json!({"pinnedIds": ["1", "2", "3", "4", "5", "6", "7"], "version": 1}),
            json!({"pinnedIds": [1], "version": 1}),
            json!({"pinnedIds": "access", "version": 1}),
            json!(["pinnedIds", 1]),
            json!(null),
        ] {
            let error = pin_preference(&value).unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable, "value={value}");
            assert_eq!(
                error.code, "NATIVE_ACCOUNT_ENTRY_RESPONSE_INVALID",
                "value={value}"
            );
            assert_eq!(
                error.message, "The native Account entry reply was invalid.",
                "value={value}"
            );
        }
    }
}
