//! Pure steps 6–7 of the retained queued-command authority check
//! (`requireQueuedCommandAuthority` in
//! `adapters/queued-command-authority.ts`):
//!
//! * Step 6 — after `loadIamAuthority` re-reads the current IAM
//!   authority, each captured field (`identityVersion`,
//!   `roleRevision`, `hrAppointmentVersion`, `emergencyUntil`) is
//!   compared **only when the captured value is present**
//!   (TypeScript `!== undefined`); any mismatch is `403
//!   QUEUED_AUTHORITY_CHANGED` ("The original queued IAM authority
//!   changed."). `emergencyUntil` is tri-state exactly as in
//!   TypeScript: captured `undefined` skips, captured `null`
//!   matches only a current `null`, captured number must equal.
//! * Step 7 — with `iam` replaced by the current authority,
//!   `hasPermission(actor, permission)` (identity-access-ui
//!   registry) is re-evaluated; unavailable is `403
//!   QUEUED_AUTHORITY_CHANGED` ("The original queued permission is
//!   unavailable."). The registry semantics are mirrored on the
//!   loaded [`PermissionCatalog`] definitions — no catalog data is
//!   duplicated here: the definition must exist and be `live`; a
//!   present workspace scope must be in `permittedScopes` when the
//!   definition declares them (an absent/empty scope skips the
//!   check, TS truthiness); `identityBased` definitions authorize
//!   on identity presence alone; otherwise the **current**
//!   permission list decides (the TS fallback to actor permissions
//!   or role names never triggers here because the current
//!   authority always carries a list).
//!
//! The current-authority load itself (including its own denials —
//! `ROLE_UNAVAILABLE`, `IDENTITY_SUSPENDED`,
//! `DIRECTORY_ACCESS_UNAVAILABLE`, `EMERGENCY_ACCESS_REQUIRED`)
//! lives in the PG adapter (`crate::adapters::queued_iam_authority`)
//! executing the registered `SQL_IAM_AUTHORITY_COMPANY` /
//! `SQL_IAM_AUTHORITY_PLATFORM` plans verbatim. The loaded snapshot
//! projects 1:1 onto `CommandIamMetadata` via
//! `CurrentIamAuthority::command_iam_metadata` (typed wrappers,
//! admission guards mirroring `command_metadata::project`).

use super::effective_authority::{CommandIamMetadata, authority_error};
use super::permission_catalog::{PermissionAvailability, PermissionCatalog, PermissionEdition};
use erpx_platform_shared_server::public::{BusinessError, RecordId, UserId};
use std::collections::BTreeSet;

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// The IAM snapshot fields captured when the queued work was
/// admitted (`actor.iam`). `None` is TypeScript `undefined`: the
/// comparison for that field is skipped entirely.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CapturedIamAuthority {
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
    /// Tri-state like TS `emergencyUntil`: outer `None` is
    /// `undefined` (skip), `Some(None)` is `null`, `Some(Some(v))`
    /// is the captured expiry.
    pub emergency_until: Option<Option<i64>>,
}

/// The authority freshly loaded inside the queued check — the full
/// `loadIamAuthority` return shape (`PermissionActor['iam']`, the
/// same field set as `CommandIamMetadata` composition projects):
/// `hr_appointment_version` `None` is TS `undefined`;
/// `emergency_until`/`fresh_until` `None` is TS `null`.
/// `principal_id` falls back to `local:{user_id}` when the member
/// row (or its principal) is absent; `grantable_permissions` is the
/// role revision's list verbatim (no HR-appointment adjustment —
/// that applies only to `permissions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrentIamAuthority {
    pub identity_version: i64,
    pub role_revision: i64,
    pub hr_appointment_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub principal_id: String,
    pub person_id: Option<String>,
    pub person_user_ids: Vec<String>,
    pub fresh_until: Option<i64>,
}

/// TS `[...new Set([userId, ...aliases])]`: the actor's own id
/// first, then each alias not already present, order preserved.
pub fn queued_person_user_ids(user_id: &str, aliases: &[String]) -> Vec<String> {
    let mut ids = vec![user_id.to_owned()];
    for alias in aliases {
        if !ids.contains(alias) {
            ids.push(alias.clone());
        }
    }
    ids
}

impl CurrentIamAuthority {
    /// Typed projection onto `CommandIamMetadata` (the metadata
    /// shape composition binds 1:1), applying the same admission
    /// guards as `command_metadata::project` that need no sealed
    /// context: safe-integer bounds on every numeric field,
    /// non-empty principal, non-empty deduped person ids that parse
    /// as typed identifiers, emergency/fresh mutual exclusion, and
    /// the fresh-until expiry guard against `expires_at` when the
    /// caller supplies the queued selection expiry (a directory
    /// freshness deadline already past is unavailable, mirroring
    /// `project`). Any failure is the exact
    /// `COMMAND_IAM_METADATA_UNAVAILABLE` refusal. The snapshot
    /// itself remains data, never a permission proof — composition
    /// must still run the queued checks that produced it.
    pub fn command_iam_metadata(
        &self,
        expires_at: Option<i64>,
    ) -> Result<CommandIamMetadata, BusinessError> {
        let unavailable = || {
            authority_error(
                "COMMAND_IAM_METADATA_UNAVAILABLE",
                "The current command authority metadata is unavailable.",
            )
        };
        let safe = |value: i64, minimum: i64| (minimum..=MAX_SAFE_INTEGER).contains(&value);
        if !safe(self.role_revision, 1)
            || !safe(self.identity_version, 0)
            || self.hr_appointment_version.is_some_and(|v| !safe(v, 1))
            || self.emergency_until.is_some_and(|v| !safe(v, 0))
            || self.fresh_until.is_some_and(|v| !safe(v, 0))
            || self.principal_id.is_empty()
            || self.person_user_ids.is_empty()
            || self.emergency_until.is_some() && self.fresh_until.is_some()
            || self
                .fresh_until
                .is_some_and(|deadline| expires_at.is_some_and(|expiry| deadline < expiry))
        {
            return Err(unavailable());
        }
        let mut person_user_ids = Vec::with_capacity(self.person_user_ids.len());
        for id in &self.person_user_ids {
            person_user_ids.push(UserId::new(id.clone()).map_err(|_| unavailable())?);
        }
        if person_user_ids.iter().collect::<BTreeSet<_>>().len() != person_user_ids.len() {
            return Err(unavailable());
        }
        let person_id = self
            .person_id
            .as_ref()
            .map(|id| RecordId::new(id.clone()))
            .transpose()
            .map_err(|_| unavailable())?;
        Ok(CommandIamMetadata {
            person_user_ids,
            emergency_until: self.emergency_until,
            role_revision: self.role_revision,
            identity_version: self.identity_version,
            permissions: self.permissions.clone(),
            hr_appointment_version: self.hr_appointment_version,
            grantable_permissions: self.grantable_permissions.clone(),
            principal_id: self.principal_id.clone(),
            person_id,
            fresh_until: self.fresh_until,
        })
    }
}

/// TS `freshUntil`: directory members stay fresh for five minutes
/// from the identity observation (`observed_at + 300000`, with a
/// missing observation reading as `Number(null) === 0`); every
/// other login policy has no freshness deadline (`null`).
pub fn queued_fresh_until(login_policy: Option<&str>, observed_at: Option<i64>) -> Option<i64> {
    if login_policy == Some("directory") {
        Some(observed_at.unwrap_or(0) + 300_000)
    } else {
        None
    }
}

/// Step 6 (pure): every captured field that is present must equal
/// the current value, in the retained field order
/// (`identityVersion`, `roleRevision`, `hrAppointmentVersion`,
/// `emergencyUntil`); a partial capture carrying only one of
/// `identityVersion`/`roleRevision` also denies, since neither
/// revision can be proven unstale alone. One shared code/message
/// for all mismatches.
pub fn compare_queued_iam_fields(
    captured: &CapturedIamAuthority,
    current: &CurrentIamAuthority,
) -> Result<(), BusinessError> {
    let changed = authority_error(
        "QUEUED_AUTHORITY_CHANGED",
        "The original queued IAM authority changed.",
    );
    if captured.identity_version.is_some() != captured.role_revision.is_some()
        || captured
            .identity_version
            .is_some_and(|v| v != current.identity_version)
        || captured
            .role_revision
            .is_some_and(|v| v != current.role_revision)
        || captured
            .hr_appointment_version
            .is_some_and(|v| Some(v) != current.hr_appointment_version)
        || captured
            .emergency_until
            .is_some_and(|v| v != current.emergency_until)
    {
        return Err(changed);
    }
    Ok(())
}

/// Step 7 evaluation (pure): TS `hasPermission({...actor,
/// iam: current}, permission)` against the loaded catalog.
/// `scope` is the actor workspace scope kind (`scope.kind ??
/// assignmentScope`); `None`/empty skips the permitted-scope gate
/// exactly like TS truthiness. Note this intentionally differs
/// from [`PermissionCatalog::allows_current_permissions`], whose
/// mandatory workspace argument fails closed on absent scope.
pub fn has_queued_permission(
    catalog: &PermissionCatalog,
    current: &CurrentIamAuthority,
    permission: &str,
    scope: Option<&str>,
    identity_present: bool,
) -> bool {
    has_queued_permission_in_edition(
        catalog,
        current,
        permission,
        scope,
        identity_present,
        PermissionEdition::Community,
    )
}
pub fn has_queued_permission_in_edition(
    catalog: &PermissionCatalog,
    current: &CurrentIamAuthority,
    permission: &str,
    scope: Option<&str>,
    identity_present: bool,
    deployment: PermissionEdition,
) -> bool {
    let Some(definition) = catalog.definition(permission) else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if !definition.edition.admits(deployment) {
        return false;
    }
    if let Some(scope) = scope.filter(|value| !value.is_empty())
        && let Some(permitted) = &definition.permitted_scopes
            && !permitted.iter().any(|allowed| allowed == scope) {
                return false;
            }
    if definition.identity_based {
        return identity_present;
    }
    current
        .permissions
        .iter()
        .any(|granted| granted == permission)
}

/// Step 7 (pure): the registry re-check as a decision. Only called
/// when the queued branch named a permission (the account branch
/// skips it, exactly as TS `if (permission && ...)`).
pub fn require_queued_permission_in_edition(
    catalog: &PermissionCatalog,
    current: &CurrentIamAuthority,
    permission: &str,
    scope: Option<&str>,
    identity_present: bool,
    deployment: PermissionEdition,
) -> Result<(), BusinessError> {
    if has_queued_permission_in_edition(
        catalog,
        current,
        permission,
        scope,
        identity_present,
        deployment,
    ) {
        Ok(())
    } else {
        Err(authority_error(
            "QUEUED_AUTHORITY_CHANGED",
            "The original queued permission is unavailable.",
        ))
    }
}
pub fn require_queued_permission(
    catalog: &PermissionCatalog,
    current: &CurrentIamAuthority,
    permission: &str,
    scope: Option<&str>,
    identity_present: bool,
) -> Result<(), BusinessError> {
    require_queued_permission_in_edition(
        catalog,
        current,
        permission,
        scope,
        identity_present,
        PermissionEdition::Community,
    )
}

#[cfg(test)]
mod tests {
    use super::super::permission_catalog::{
        PermissionAvailability, PermissionCatalog, PermissionEdition, PermissionMetadata,
        PermissionNamespace,
    };
    use super::*;

    fn meta(id: &str) -> PermissionMetadata {
        PermissionMetadata {
            id: id.to_owned(),
            label: id.to_owned(),
            module: "test".to_owned(),
            roles: vec!["counter".into()],
            conditions: Vec::new(),
            risk: "normal".into(),
            availability: PermissionAvailability::Live,
            namespace: PermissionNamespace::Customer,
            permitted_scopes: None,
            identity_based: false,
            edition: PermissionEdition::Community,
        }
    }

    fn catalog() -> PermissionCatalog {
        let mut scoped = meta("scoped.read");
        scoped.permitted_scopes = Some(vec!["holding".into(), "branch".into()]);
        let mut identity = meta("iam.self");
        identity.identity_based = true;
        let mut preview = meta("preview.read");
        preview.availability = PermissionAvailability::Preview;
        PermissionCatalog::new(vec![meta("inventory.read"), scoped, identity, preview]).unwrap()
    }

    fn current() -> CurrentIamAuthority {
        CurrentIamAuthority {
            identity_version: 5,
            role_revision: 2,
            hr_appointment_version: Some(7),
            emergency_until: None,
            permissions: vec!["inventory.read".into(), "scoped.read".into()],
            grantable_permissions: vec!["inventory.write".into()],
            principal_id: "principal-1".into(),
            person_id: Some("person-1".into()),
            person_user_ids: vec!["user-1".into()],
            fresh_until: None,
        }
    }

    #[test]
    fn person_user_ids_dedupe_like_typescript_set() {
        let aliases = vec![
            "alias-a".to_string(),
            "user-1".to_string(),
            "alias-b".to_string(),
            "alias-a".to_string(),
        ];
        assert_eq!(
            queued_person_user_ids("user-1", &aliases),
            vec![
                "user-1".to_string(),
                "alias-a".to_string(),
                "alias-b".to_string()
            ]
        );
        assert_eq!(
            queued_person_user_ids("user-1", &[]),
            vec!["user-1".to_string()]
        );
    }

    #[test]
    fn fresh_until_is_directory_only() {
        assert_eq!(
            queued_fresh_until(Some("directory"), Some(1_700_000_100_000)),
            Some(1_700_000_400_000)
        );
        // Number(null) === 0 in TS when the observation is absent.
        assert_eq!(queued_fresh_until(Some("directory"), None), Some(300_000));
        assert_eq!(
            queued_fresh_until(Some("local"), Some(1_700_000_100_000)),
            None
        );
        assert_eq!(
            queued_fresh_until(Some("emergency"), Some(1_700_000_100_000)),
            None
        );
        assert_eq!(queued_fresh_until(None, Some(1_700_000_100_000)), None);
    }

    #[test]
    fn projection_carries_every_field_typed() {
        let snapshot = current();
        let metadata = snapshot.command_iam_metadata(None).unwrap();
        assert_eq!(metadata.identity_version, 5);
        assert_eq!(metadata.role_revision, 2);
        assert_eq!(metadata.hr_appointment_version, Some(7));
        assert_eq!(metadata.emergency_until, None);
        assert_eq!(metadata.permissions, snapshot.permissions);
        assert_eq!(
            metadata.grantable_permissions,
            snapshot.grantable_permissions
        );
        assert_eq!(metadata.principal_id, "principal-1");
        assert_eq!(
            metadata.person_id.as_ref().map(|id| id.as_str()),
            Some("person-1")
        );
        assert_eq!(
            metadata
                .person_user_ids
                .iter()
                .map(|id| id.as_str())
                .collect::<Vec<_>>(),
            vec!["user-1"]
        );
        assert_eq!(metadata.fresh_until, None);
    }

    #[test]
    fn projection_rejects_each_unavailable_guard() {
        let unavailable = |snapshot: &CurrentIamAuthority, expires_at: Option<i64>| {
            let error = snapshot.command_iam_metadata(expires_at).unwrap_err();
            assert_eq!(error.code, "COMMAND_IAM_METADATA_UNAVAILABLE");
            assert_eq!(
                error.message,
                "The current command authority metadata is unavailable."
            );
        };
        let base = current();
        unavailable(
            &CurrentIamAuthority {
                role_revision: 0,
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                identity_version: -1,
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                hr_appointment_version: Some(0),
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                emergency_until: Some(-1),
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                fresh_until: Some(-1),
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                principal_id: String::new(),
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                person_user_ids: vec![],
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                person_user_ids: vec!["user-1".into(), "user-1".into()],
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                person_user_ids: vec!["user-1".into(), String::new()],
                ..base.clone()
            },
            None,
        );
        unavailable(
            &CurrentIamAuthority {
                person_id: Some(String::new()),
                ..base.clone()
            },
            None,
        );
        // Emergency and directory freshness are mutually exclusive.
        unavailable(
            &CurrentIamAuthority {
                emergency_until: Some(10),
                fresh_until: Some(10),
                ..base.clone()
            },
            None,
        );
    }

    #[test]
    fn projection_fresh_guard_uses_expiry_input() {
        let snapshot = CurrentIamAuthority {
            fresh_until: Some(1_000),
            ..current()
        };
        // Deadline already past the queued selection expiry refuses.
        assert!(snapshot.command_iam_metadata(Some(1_001)).is_err());
        // Equal is not past (retained `<` guard), later expiry passes.
        assert!(snapshot.command_iam_metadata(Some(1_000)).is_ok());
        assert!(snapshot.command_iam_metadata(Some(999)).is_ok());
        assert!(snapshot.command_iam_metadata(None).is_ok());
    }

    #[test]
    fn undefined_captured_fields_skip_every_comparison() {
        let captured = CapturedIamAuthority::default();
        assert!(compare_queued_iam_fields(&captured, &current()).is_ok());
    }

    #[test]
    fn identity_capture_without_role_revision_denies() {
        let captured = CapturedIamAuthority {
            identity_version: Some(5),
            ..Default::default()
        };
        let error = compare_queued_iam_fields(&captured, &current()).unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(error.message, "The original queued IAM authority changed.");
        let captured = CapturedIamAuthority {
            role_revision: Some(2),
            ..Default::default()
        };
        let error = compare_queued_iam_fields(&captured, &current()).unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(error.message, "The original queued IAM authority changed.");
        let captured = CapturedIamAuthority {
            identity_version: Some(5),
            role_revision: Some(2),
            ..Default::default()
        };
        assert!(compare_queued_iam_fields(&captured, &current()).is_ok());
    }

    #[test]
    fn matching_captured_fields_pass_and_each_mismatch_denies_exactly() {
        let matching = CapturedIamAuthority {
            identity_version: Some(5),
            role_revision: Some(2),
            hr_appointment_version: Some(7),
            emergency_until: Some(None),
        };
        assert!(compare_queued_iam_fields(&matching, &current()).is_ok());
        for captured in [
            CapturedIamAuthority {
                identity_version: Some(4),
                ..matching
            },
            CapturedIamAuthority {
                role_revision: Some(1),
                ..matching
            },
            CapturedIamAuthority {
                hr_appointment_version: Some(6),
                ..matching
            },
            // Captured number vs current null (not emergency login).
            CapturedIamAuthority {
                emergency_until: Some(Some(1_700_000_000_000)),
                ..matching
            },
        ] {
            let error = compare_queued_iam_fields(&captured, &current()).unwrap_err();
            assert_eq!(
                error.kind,
                erpx_platform_shared_server::public::FailureKind::Forbidden
            );
            assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
            assert_eq!(error.message, "The original queued IAM authority changed.");
        }
    }

    #[test]
    fn emergency_until_is_tri_state() {
        let mut now = current();
        now.emergency_until = Some(1_700_000_000_000);
        // Captured null vs current number denies.
        let captured = CapturedIamAuthority {
            emergency_until: Some(None),
            ..Default::default()
        };
        assert!(compare_queued_iam_fields(&captured, &now).is_err());
        // Captured number vs current number must match exactly.
        let captured = CapturedIamAuthority {
            emergency_until: Some(Some(1_700_000_000_000)),
            ..Default::default()
        };
        assert!(compare_queued_iam_fields(&captured, &now).is_ok());
        // Captured undefined skips even against a current number.
        let captured = CapturedIamAuthority::default();
        assert!(compare_queued_iam_fields(&captured, &now).is_ok());
        // Captured hr number vs current undefined denies.
        let captured = CapturedIamAuthority {
            hr_appointment_version: Some(7),
            ..Default::default()
        };
        let mut no_hr = current();
        no_hr.hr_appointment_version = None;
        assert!(compare_queued_iam_fields(&captured, &no_hr).is_err());
    }

    #[test]
    fn step7_requires_live_definition_and_current_grant() {
        let catalog = catalog();
        let now = current();
        assert!(has_queued_permission(
            &catalog,
            &now,
            "inventory.read",
            Some("holding"),
            true
        ));
        // Not in the current list: denied even though the definition
        // names the actor role (no role fallback with iam present).
        let mut other = current();
        other.permissions = vec!["records.read".into()];
        assert!(!has_queued_permission(
            &catalog,
            &other,
            "inventory.read",
            Some("holding"),
            true
        ));
        // Unknown and non-live definitions deny.
        assert!(!has_queued_permission(
            &catalog,
            &now,
            "unknown.perm",
            Some("holding"),
            true
        ));
        assert!(!has_queued_permission(
            &catalog,
            &now,
            "preview.read",
            Some("holding"),
            true
        ));
    }

    #[test]
    fn step7_identity_based_authorizes_on_presence_alone() {
        let catalog = catalog();
        let now = current();
        // `iam.self` is not in the permission list, yet identity decides.
        assert!(has_queued_permission(
            &catalog,
            &now,
            "iam.self",
            Some("holding"),
            true
        ));
        assert!(!has_queued_permission(
            &catalog,
            &now,
            "iam.self",
            Some("holding"),
            false
        ));
    }

    #[test]
    fn step7_scope_gate_skips_when_scope_absent() {
        let catalog = catalog();
        let now = current();
        assert!(!has_queued_permission(
            &catalog,
            &now,
            "scoped.read",
            Some("department"),
            true
        ));
        assert!(has_queued_permission(
            &catalog,
            &now,
            "scoped.read",
            Some("branch"),
            true
        ));
        // Absent or empty scope (TS undefined/"") skips the gate.
        assert!(has_queued_permission(
            &catalog,
            &now,
            "scoped.read",
            None,
            true
        ));
        assert!(has_queued_permission(
            &catalog,
            &now,
            "scoped.read",
            Some(""),
            true
        ));
    }

    #[test]
    fn step7_denial_carries_exact_code_and_message() {
        let catalog = catalog();
        let error = require_queued_permission(&catalog, &current(), "records.read", None, true)
            .unwrap_err();
        assert_eq!(error.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(
            error.message,
            "The original queued permission is unavailable."
        );
        assert!(
            require_queued_permission(&catalog, &current(), "inventory.read", None, true).is_ok()
        );
    }

    #[test]
    fn step7_enterprise_permission_denied_in_community_admitted_in_enterprise() {
        let mut enterprise = meta("enterprise.read");
        enterprise.edition = PermissionEdition::Enterprise;
        let catalog =
            PermissionCatalog::new(vec![meta("inventory.read"), enterprise]).unwrap();
        let mut current = current();
        current.permissions = vec!["inventory.read".into(), "enterprise.read".into()];
        assert!(has_queued_permission(
            &catalog,
            &current,
            "inventory.read",
            Some("holding"),
            true
        ));
        assert!(!has_queued_permission(
            &catalog,
            &current,
            "enterprise.read",
            Some("holding"),
            true
        ));
        assert!(has_queued_permission_in_edition(
            &catalog,
            &current,
            "enterprise.read",
            Some("holding"),
            true,
            PermissionEdition::Enterprise,
        ));
        assert!(require_queued_permission_in_edition(
            &catalog,
            &current,
            "enterprise.read",
            Some("holding"),
            true,
            PermissionEdition::Enterprise,
        )
        .is_ok());
        assert!(require_queued_permission(
            &catalog,
            &current,
            "enterprise.read",
            Some("holding"),
            true
        )
        .is_err());
    }
}
