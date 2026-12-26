//! Pure Erpx manage-authority gate: the exact TypeScript
//! `createManageErpxContext` / `createPlatformContext` composition
//! (`application/authorization.ts`) with no SQL, headers or ports.
//!
//! Ordering is part of the contract and mirrors the TS exactly:
//! 1. mutation header guard (`WORK_CONTEXT_CHANGED`),
//! 2. work resolution, with the account-access fallback only for
//!    `WORK_ROLE_REQUIRED` / `WORK_ROLE_UNAVAILABLE` — the fallback maps the
//!    error to `MANAGE_ERPX_FORBIDDEN` when no holding-scope assignment
//!    exists, and otherwise rethrows the original work error unchanged
//!    (the TS catch always rethrows; a passing fallback never proceeds),
//! 3. `h003` + holding scope + `manage_erpx.access`,
//! 4. platform resolution (errors propagate),
//! 5. platform/work user match,
//! 6. stale `x-erpx-platform-assignment` header.
//!
//! Platform selection precedence (`createPlatformContext`): filtered
//! assignments (`platform_*` roles only), then provider-context seed
//! (admin host only) > `erpx_assignment_platform` cookie > saved
//! preference > first assignment. The no-assignment failure is the TS plain
//! `Error('FORBIDDEN')`, which `errorResponse` maps on the wire to
//! `403 FORBIDDEN "This action is unavailable in your current role."`.

use crate::domain::permission_catalog::PermissionCatalog;
use crate::domain::work_context::WorkScopeKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeSet;

pub const ERPX_HOLDING_ID: &str = "h003";
pub const MANAGE_ERPX_PERMISSION: &str = "manage_erpx.access";

/// Wire-exact error constructors. Kinds mirror the TS `ApiError` statuses
/// (`409`/`403`/`401`/`422`) through the crate status mapping.
pub fn work_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Reload Manage ERPX before submitting.",
    )
}

pub fn manage_holding_assignment_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MANAGE_ERPX_FORBIDDEN",
        "An ERPX Holding assignment is required.",
    )
}

pub fn manage_selected_role_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MANAGE_ERPX_FORBIDDEN",
        "The selected ERPX Holding role cannot access Manage ERPX.",
    )
}

pub fn manage_identity_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MANAGE_ERPX_FORBIDDEN",
        "The Platform and Holding identities must match.",
    )
}

pub fn platform_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PLATFORM_CONTEXT_CHANGED",
        "Your Platform role changed. Reload and review.",
    )
}

pub fn platform_session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to continue.",
    )
}

/// TS `throw new Error('FORBIDDEN')` as mapped by `errorResponse`.
pub fn platform_assignment_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FORBIDDEN",
        "This action is unavailable in your current role.",
    )
}

pub fn platform_assignment_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ASSIGNMENT_UNAVAILABLE",
        "That Platform assignment is unavailable.",
    )
}

pub fn platform_origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Choose a Platform role from the current Administration application.",
    )
}

pub fn platform_role_validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Choose a valid Platform role.")
}

/// Same code/message as the provider-context owner `changed()`; used when a
/// stored provider selection belongs to another user in this session.
pub fn provider_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROVIDER_CONTEXT_CHANGED",
        "Your account or Platform role changed. Reload Administration before choosing a role.",
    )
}

/// Header facts for the two guards. `method` is
/// `x-erpx-method ?? x-erpx-request-method` (TS), supplied by the caller;
/// the native router passes the actual method there so the guard keeps its
/// meaning. `platform_assignment` is `Some` iff the header is present
/// (an empty value still counts as present, matching `Headers.has`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ManageHeaders {
    pub method: Option<String>,
    pub has_context_revision: bool,
    pub platform_assignment: Option<String>,
}

/// Resolved Holding work facts for the `erpx` scope. `has_manage_permission`
/// is the catalogue-checked `manage_erpx.access` verdict (see
/// [`has_manage_erpx_access`]); raw permission strings never cross this gate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFacts {
    pub user_id: String,
    pub holding_id: String,
    pub scope_kind: WorkScopeKind,
    pub assignment_id: String,
    pub role: String,
    pub has_manage_permission: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformAssignmentFact {
    pub id: String,
    pub role: String,
    pub modules: Vec<String>,
}

/// Resolved Platform facts. `assignments` is the TS-filtered list
/// (`platform_*` roles only), in stored order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlatformFacts {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub assignments: Vec<PlatformAssignmentFact>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Produced by the spec pipeline below; the adapter uses the step fns.
pub struct ManageErpxContextFacts {
    pub work: WorkFacts,
    pub platform: PlatformFacts,
}

/// TS `isRoleValidAtScope(role, 'platform')`.
pub fn is_role_valid_at_platform_scope(role: &str) -> bool {
    role.starts_with("platform_")
}

/// TS `hasPermission(actor, 'manage_erpx.access')` against current published
/// permissions: catalogue-live, holding-permitted and present in the
/// evaluated permission list. There is no role-name fallback on the native
/// path because the work IAM list is always loaded from the published role.
pub fn has_manage_erpx_access(
    catalog: &PermissionCatalog,
    scope_kind: &WorkScopeKind,
    permissions: &[String],
) -> bool {
    let scope = match scope_kind {
        WorkScopeKind::Holding => "holding",
        WorkScopeKind::Branch => "branch",
        WorkScopeKind::Department => "department",
    };
    let granted: BTreeSet<String> = permissions.iter().cloned().collect();
    catalog.allows_current_permissions(MANAGE_ERPX_PERMISSION, scope, true, &granted)
}

/// Step 1: mutation header guard. Runs before any authority read.
pub fn require_mutation_headers(headers: &ManageHeaders) -> Result<(), BusinessError> {
    let mutation = headers
        .method
        .as_deref()
        .is_some_and(|method| !matches!(method, "GET" | "HEAD" | "OPTIONS"));
    if mutation && (!headers.has_context_revision || headers.platform_assignment.is_none()) {
        return Err(work_context_changed());
    }
    Ok(())
}

pub fn is_work_fallback_code(code: &str) -> bool {
    matches!(code, "WORK_ROLE_REQUIRED" | "WORK_ROLE_UNAVAILABLE")
}

/// Step 2 (error side): the TS catch block. A passing account fallback still
/// rethrows the original work error; only a missing holding-scope
/// assignment replaces it.
pub fn resolve_work_error(error: &BusinessError, account_has_holding: bool) -> BusinessError {
    if is_work_fallback_code(error.code) && !account_has_holding {
        return manage_holding_assignment_required();
    }
    error.clone()
}

/// Step 3: selected-role gate (`h003`, holding scope, permission).
pub fn require_selected_manage_role(work: &WorkFacts) -> Result<(), BusinessError> {
    if work.holding_id != ERPX_HOLDING_ID
        || work.scope_kind != WorkScopeKind::Holding
        || !work.has_manage_permission
    {
        return Err(manage_selected_role_forbidden());
    }
    Ok(())
}

/// Steps 5–6: identity agreement, then the stale platform-assignment header.
pub fn require_platform_agreement(
    work: &WorkFacts,
    platform: &PlatformFacts,
    headers: &ManageHeaders,
) -> Result<(), BusinessError> {
    if platform.user_id != work.user_id {
        return Err(manage_identity_mismatch());
    }
    if let Some(stale) = &headers.platform_assignment
        && *stale != platform.assignment_id {
            return Err(platform_context_changed());
        }
    Ok(())
}

/// Platform selection with TS precedence over the filtered list:
/// provider seed (admin host only; `None` elsewhere) > cookie > saved
/// preference > first assignment. Unknown candidates fall through.
pub fn select_platform_assignment<'a>(
    assignments: &'a [PlatformAssignmentFact],
    provider_selected: Option<&str>,
    cookie: Option<&str>,
    saved_preference: Option<&str>,
) -> Option<&'a PlatformAssignmentFact> {
    let valid: Vec<&PlatformAssignmentFact> = assignments
        .iter()
        .filter(|assignment| is_role_valid_at_platform_scope(&assignment.role))
        .collect();
    for candidate in [provider_selected, cookie, saved_preference]
        .into_iter()
        .flatten()
    {
        if let Some(found) = valid.iter().find(|assignment| assignment.id == candidate) {
            return Some(found);
        }
    }
    valid.first().copied()
}

/// POST body schema (`z.object({assignmentId: string 1..128})`): unknown
/// keys are ignored, length is counted in UTF-16 code units like zod.
pub fn parse_platform_assignment_body(body: &[u8]) -> Result<String, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| platform_role_validation_failed())?;
    let id = value
        .get("assignmentId")
        .and_then(serde_json::Value::as_str)
        .filter(|id| (1..=128).contains(&id.encode_utf16().count()))
        .ok_or_else(platform_role_validation_failed)?;
    Ok(id.to_owned())
}

/// Full TS pipeline over already-resolved ports. `account` and `platform`
/// are lazy: `account` runs only for fallback-coded work errors and
/// `platform` only after the selected-role gate passes. This is the
/// executable spec exercised by the unit tests; the async adapter calls
/// the same step functions in the same order.
#[allow(dead_code)]
pub fn evaluate_manage_erpx(
    headers: &ManageHeaders,
    work: Result<WorkFacts, BusinessError>,
    account: impl FnOnce() -> Result<bool, BusinessError>,
    platform: impl FnOnce() -> Result<PlatformFacts, BusinessError>,
) -> Result<ManageErpxContextFacts, BusinessError> {
    require_mutation_headers(headers)?;
    let work = match work {
        Ok(work) => work,
        Err(error) => {
            if is_work_fallback_code(error.code) {
                let has_holding = account()?;
                return Err(resolve_work_error(&error, has_holding));
            }
            return Err(error);
        }
    };
    require_selected_manage_role(&work)?;
    let platform = platform()?;
    require_platform_agreement(&work, &platform, headers)?;
    Ok(ManageErpxContextFacts { work, platform })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::permission_catalog::{
        PermissionAvailability, PermissionEdition, PermissionMetadata, PermissionNamespace,
    };

    fn work() -> WorkFacts {
        WorkFacts {
            user_id: "user".into(),
            holding_id: "h003".into(),
            scope_kind: WorkScopeKind::Holding,
            assignment_id: "grant".into(),
            role: "holding_owner".into(),
            has_manage_permission: true,
        }
    }

    fn platform() -> PlatformFacts {
        PlatformFacts {
            user_id: "user".into(),
            assignment_id: "pa1".into(),
            role: "platform_admin".into(),
            assignments: vec![PlatformAssignmentFact {
                id: "pa1".into(),
                role: "platform_admin".into(),
                modules: vec!["iam".into()],
            }],
        }
    }

    fn headers() -> ManageHeaders {
        ManageHeaders {
            method: Some("POST".into()),
            has_context_revision: true,
            platform_assignment: Some("pa1".into()),
        }
    }

    fn assert_error(error: &BusinessError, kind: FailureKind, code: &str, message: &str) {
        assert_eq!(error.kind, kind);
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    #[test]
    fn mutation_guard_requires_both_headers_before_any_read() {
        for (has_revision, assignment) in [(false, Some("pa1")), (true, None), (false, None)] {
            let error = require_mutation_headers(&ManageHeaders {
                method: Some("POST".into()),
                has_context_revision: has_revision,
                platform_assignment: assignment.map(str::to_owned),
            })
            .expect_err("guard");
            assert_error(
                &error,
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Reload Manage ERPX before submitting.",
            );
        }
        // Safe methods and absent method metadata never trip the guard.
        for method in [None, Some("GET"), Some("HEAD"), Some("OPTIONS")] {
            require_mutation_headers(&ManageHeaders {
                method: method.map(str::to_owned),
                has_context_revision: false,
                platform_assignment: None,
            })
            .expect("safe");
        }
        // Empty-but-present platform header counts as present (TS has()).
        require_mutation_headers(&ManageHeaders {
            method: Some("DELETE".into()),
            has_context_revision: true,
            platform_assignment: Some(String::new()),
        })
        .expect("present");
        // Method matching is exact; lowercase is a mutation in TS too.
        assert!(
            require_mutation_headers(&ManageHeaders {
                method: Some("post".into()),
                has_context_revision: false,
                platform_assignment: None,
            })
            .is_err()
        );
    }

    #[test]
    fn fallback_without_holding_assignment_maps_to_manage_forbidden() {
        let original = BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_REQUIRED",
            "Choose a work role to continue.",
        );
        let error = evaluate_manage_erpx(
            &headers(),
            Err(original),
            || Ok(false),
            || panic!("platform must not run"),
        )
        .expect_err("denied");
        assert_error(
            &error,
            FailureKind::Forbidden,
            "MANAGE_ERPX_FORBIDDEN",
            "An ERPX Holding assignment is required.",
        );
    }

    #[test]
    fn fallback_with_holding_assignment_rethrows_original_work_error() {
        for (code, message) in [
            ("WORK_ROLE_REQUIRED", "Choose a work role to continue."),
            (
                "WORK_ROLE_UNAVAILABLE",
                "Your selected role no longer covers this workspace. Choose an available role.",
            ),
        ] {
            let original = BusinessError::new(FailureKind::Conflict, code, message);
            let error = evaluate_manage_erpx(
                &headers(),
                Err(original.clone()),
                || Ok(true),
                || panic!("platform must not run"),
            )
            .expect_err("rethrown");
            assert_eq!(error, original);
        }
    }

    #[test]
    fn non_fallback_work_error_propagates_without_account_read() {
        let original = BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "The current account changed.",
        );
        let error = evaluate_manage_erpx(
            &headers(),
            Err(original.clone()),
            || panic!("account must not run"),
            || panic!("platform must not run"),
        )
        .expect_err("propagated");
        assert_eq!(error, original);
    }

    #[test]
    fn account_failure_propagates_instead_of_work_error() {
        let work_error = BusinessError::new(
            FailureKind::Conflict,
            "WORK_ROLE_UNAVAILABLE",
            "Your selected role no longer covers this workspace. Choose an available role.",
        );
        let account_error = BusinessError::new(
            FailureKind::Forbidden,
            "SESSION_REVOKED",
            "Sign in again to continue.",
        );
        let error = evaluate_manage_erpx(
            &headers(),
            Err(work_error),
            || Err(account_error.clone()),
            || panic!("platform must not run"),
        )
        .expect_err("account error wins");
        assert_eq!(error, account_error);
    }

    #[test]
    fn selected_role_gate_rejects_wrong_holding_scope_and_permission() {
        for mutate in [
            |w: &mut WorkFacts| w.holding_id = "h001".into(),
            |w: &mut WorkFacts| w.scope_kind = WorkScopeKind::Branch,
            |w: &mut WorkFacts| w.scope_kind = WorkScopeKind::Department,
            |w: &mut WorkFacts| w.has_manage_permission = false,
        ] {
            let mut facts = work();
            mutate(&mut facts);
            let error = evaluate_manage_erpx(
                &headers(),
                Ok(facts),
                || panic!("account must not run"),
                || panic!("platform must not run before the role gate"),
            )
            .expect_err("denied");
            assert_error(
                &error,
                FailureKind::Forbidden,
                "MANAGE_ERPX_FORBIDDEN",
                "The selected ERPX Holding role cannot access Manage ERPX.",
            );
        }
    }

    #[test]
    fn platform_errors_and_identity_agreement_keep_ts_order() {
        // Platform resolution failures propagate unchanged.
        let revoked = platform_session_revoked();
        let error = evaluate_manage_erpx(
            &headers(),
            Ok(work()),
            || panic!("account must not run"),
            || Err(revoked.clone()),
        )
        .expect_err("revoked");
        assert_eq!(error, revoked);

        // User mismatch beats the stale-header check.
        let mut mismatched = platform();
        mismatched.user_id = "other".into();
        let error = evaluate_manage_erpx(
            &headers(),
            Ok(work()),
            || panic!("account must not run"),
            || Ok(mismatched),
        )
        .expect_err("mismatch");
        assert_error(
            &error,
            FailureKind::Forbidden,
            "MANAGE_ERPX_FORBIDDEN",
            "The Platform and Holding identities must match.",
        );
    }

    #[test]
    fn stale_platform_header_is_conflict_and_matching_header_passes() {
        let mut stale_headers = headers();
        stale_headers.platform_assignment = Some("pa-old".into());
        let error = evaluate_manage_erpx(
            &stale_headers,
            Ok(work()),
            || panic!("account must not run"),
            || Ok(platform()),
        )
        .expect_err("stale");
        assert_error(
            &error,
            FailureKind::Conflict,
            "PLATFORM_CONTEXT_CHANGED",
            "Your Platform role changed. Reload and review.",
        );

        // Absent header skips the stale check entirely (GET, so the
        // mutation guard cannot mask the stale-skip assertion).
        let context = evaluate_manage_erpx(
            &ManageHeaders {
                method: Some("GET".into()),
                platform_assignment: None,
                ..headers()
            },
            Ok(work()),
            || panic!("account must not run"),
            || Ok(platform()),
        )
        .expect("allowed");
        assert_eq!(context.platform.assignment_id, "pa1");
        assert_eq!(context.work.assignment_id, "grant");
    }

    #[test]
    fn full_allow_returns_both_contexts() {
        let context = evaluate_manage_erpx(
            &headers(),
            Ok(work()),
            || panic!("account must not run"),
            || Ok(platform()),
        )
        .expect("allowed");
        assert_eq!(context.work.user_id, "user");
        assert_eq!(context.platform.user_id, "user");
        assert_eq!(context.platform.role, "platform_admin");
    }

    #[test]
    fn platform_selection_precedence_and_scope_filter() {
        let assignments = vec![
            PlatformAssignmentFact {
                id: "staff".into(),
                role: "staff".into(),
                modules: vec![],
            },
            PlatformAssignmentFact {
                id: "pa1".into(),
                role: "platform_admin".into(),
                modules: vec![],
            },
            PlatformAssignmentFact {
                id: "pa2".into(),
                role: "platform_support".into(),
                modules: vec![],
            },
        ];
        let pick = |provider: Option<&str>, cookie: Option<&str>, saved: Option<&str>| {
            select_platform_assignment(&assignments, provider, cookie, saved).map(|a| a.id.as_str())
        };
        assert_eq!(pick(Some("pa2"), Some("pa1"), Some("pa1")), Some("pa2"));
        assert_eq!(pick(None, Some("pa2"), Some("pa1")), Some("pa2"));
        assert_eq!(pick(None, None, Some("pa2")), Some("pa2"));
        assert_eq!(pick(None, None, None), Some("pa1"));
        // Unknown or scope-invalid candidates fall through in order.
        assert_eq!(
            pick(Some("missing"), Some("staff"), Some("pa2")),
            Some("pa2")
        );
        assert_eq!(pick(Some("staff"), None, None), Some("pa1"));
        assert!(select_platform_assignment(&assignments[..1], None, None, None).is_none());
        assert!(select_platform_assignment(&[], None, None, None).is_none());
    }

    fn catalog(
        availability: PermissionAvailability,
        scopes: Option<Vec<String>>,
    ) -> PermissionCatalog {
        PermissionCatalog::new(vec![PermissionMetadata {
            id: MANAGE_ERPX_PERMISSION.into(),
            label: "Access Manage ERPX".into(),
            module: "manage_erpx".into(),
            roles: vec!["holding_owner".into()],
            conditions: vec![],
            risk: "privileged".into(),
            availability,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: scopes,
            identity_based: false,
            edition: PermissionEdition::Community,
        }])
        .expect("catalog")
    }

    #[test]
    fn manage_permission_requires_live_holding_catalogue_grant() {
        let granted = vec![MANAGE_ERPX_PERMISSION.to_owned()];
        let live = catalog(PermissionAvailability::Live, Some(vec!["holding".into()]));
        assert!(has_manage_erpx_access(
            &live,
            &WorkScopeKind::Holding,
            &granted
        ));
        assert!(!has_manage_erpx_access(
            &live,
            &WorkScopeKind::Branch,
            &granted
        ));
        assert!(!has_manage_erpx_access(&live, &WorkScopeKind::Holding, &[]));
        assert!(!has_manage_erpx_access(
            &catalog(
                PermissionAvailability::Preview,
                Some(vec!["holding".into()])
            ),
            &WorkScopeKind::Holding,
            &granted
        ));
        assert!(!has_manage_erpx_access(
            &catalog(PermissionAvailability::Live, Some(vec!["branch".into()])),
            &WorkScopeKind::Holding,
            &granted
        ));
    }

    #[test]
    fn platform_body_schema_strips_unknown_keys_and_bounds_utf16_length() {
        assert_eq!(
            parse_platform_assignment_body(br#"{"assignmentId":"pa1","extra":true}"#)
                .expect("valid"),
            "pa1"
        );
        for body in [
            &br#"{}"#[..],
            &br#"{"assignmentId":""}"#[..],
            &br#"{"assignmentId":1}"#[..],
            &br#"{"assignmentId":null}"#[..],
            &br#"[]"#[..],
            &br#"not json"#[..],
        ] {
            let error = parse_platform_assignment_body(body).expect_err("invalid");
            assert_error(
                &error,
                FailureKind::InvalidInput,
                "VALIDATION_FAILED",
                "Choose a valid Platform role.",
            );
        }
        let too_long = format!(r#"{{"assignmentId":"{}"}}"#, "a".repeat(129));
        assert!(parse_platform_assignment_body(too_long.as_bytes()).is_err());
        let at_limit = format!(r#"{{"assignmentId":"{}"}}"#, "a".repeat(128));
        assert!(parse_platform_assignment_body(at_limit.as_bytes()).is_ok());
    }
}
