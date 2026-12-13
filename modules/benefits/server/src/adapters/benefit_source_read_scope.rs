//! Native Benefits source read scope (enforced mode), all surfaces.
//!
//! Rust port of the retained TypeScript `benefitSourceReadScope`
//! (`adapters/record-purchases.ts`): `scopeFacts` (lines 20-27)
//! selects the perm / review / current-assignment shape,
//! `planScopeFragment` (lines 32-39) plans the fragment through the
//! owner registry, and the enforced branch of
//! `benefitSourceReadScope` (lines 42-45) returns it as
//! `{where, args}`. The SQL text itself is the registered owner
//! literal (`benefits_rd_scope_fragment_<surface>_*` in
//! `native_owner_read_sql`, surfaces `records` / `staff` / `inbox`);
//! these fns port the fact computation, the kind selection and the
//! bind order, mirroring the retained `visible()` order:
//! branch/department, current-assignment args, role/company,
//! assignment, user, then the review pair. The bind census is
//! surface-independent; only the registered kind (and therefore
//! the SQL head/column references) differs per surface.
//!
//! Scope limits: this renders only the enforced-mode fragment.
//! The enforcement-mode check and the shadow-mode
//! `readPurchasedAccess` telemetry read (TS lines 43-44) and
//! `requireBenefitWorkspaceRecordRead` stay with the caller. The
//! retained TS `benefitSourceReadScope` remains the caller for the
//! TS collaboration surfaces until those callers cut over to these
//! native fns (records search already has).
//!
//! `scheduled` is the binding-supplied
//! `scheduledFeaturePredicate('benefit_source.company_id', 'benefits')`
//! fragment. Exactly as TS `planScopeFragment`: the fixed `"TRUE"`
//! selects the read kind; any other value selects the
//! `benefits_rd_scope_fragment_eng_records_*` template and is
//! spliced by the registry planner (`plan_eng_statement`), which
//! re-validates the closed `"TRUE"` / `"FALSE"` / engineering-wrapper
//! shapes for `benefit_source.company_id` and fails closed on any
//! other text. Benefits is not a release module, so built/production
//! rollout scheduled forms fail closed here exactly as they do
//! through the TS `validateEngScheduled` mirror.
//!
//! Permission deviation (mirrors `legal_source_read_scope`): TS
//! `hasPermission` also consulted the permission catalog, the
//! selected scope and role fallbacks; here the binding projects the
//! effective permission list, so the port checks membership only
//! (`records.read`, `benefits.review`). `hasModuleAccess` is a plain
//! `modules` membership check for `benefits`.
//!
//! Current-assignment binds mirror the identity-access
//! `currentAssignmentReadScope(actor, 'workforce_actor_scope')`
//! rendering (no mapped permission) as ported in the People payroll
//! `workforce_record_scope`: 16 base binds, +6 with a work authority,
//! +4 with an HR appointment version (`None` = TS `undefined`, arm
//! skipped). Integer pins bind as decimal text (`None` = SQL NULL).

use crate::adapters::native_owner_read_sql::{plan_eng_statement, read_statement};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

/// Retained `WorkAuthority` facts (`sessionId`, `revision`,
/// `assignmentVersion`) the current-assignment scope binds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitSourceReadScopeAuthority {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

/// The actor facts the retained scope binds: company, branch,
/// department, selected assignment, user, role, effective
/// permissions and enabled modules, plus the IAM version pins and
/// optional work authority / HR appointment the retained
/// `currentAssignmentReadScope` reads, flattened (`None` renders the
/// TS `null` bind; `hr_appointment_version: None` is TS `undefined`
/// and skips the HR-seat arm).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BenefitSourceReadScopeActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub authority: Option<BenefitSourceReadScopeAuthority>,
    pub queued_assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

impl BenefitSourceReadScopeActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// `hasModuleAccess(actor.modules, "benefits")`.
    pub fn has_benefits_module(&self) -> bool {
        self.modules.iter().any(|value| value == "benefits")
    }
}

/// TS `ApiError(503, "BENEFIT_OWNER_READ_INVALID", ...)`: the single
/// fail-closed error for an unknown shape, an unregistered kind, a
/// bind-count mismatch or an invalid scheduled fragment.
fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BENEFIT_OWNER_READ_INVALID",
        "Use one bounded Benefits owner read.",
    )
}

fn int_bind(value: Option<i64>) -> Option<String> {
    value.map(|value| value.to_string())
}

/// Retained `currentAssignmentReadScope(actor,
/// 'workforce_actor_scope')` binds (identity-access
/// `record-source-authority.ts`): the current assignment, user and
/// role, the assignment-version and role-revision pins, the revoked
/// session id, the member-version pin and the emergency window; the
/// work-authority arm (+6) when an authority is present and the
/// HR-seat arm (+4) when an HR appointment version is present. The
/// matching SQL rendering lives in the registered surface templates
/// under the `workforce_actor_scope` lateral.
fn current_assignment_binds(actor: &BenefitSourceReadScopeActor) -> Vec<Option<String>> {
    let assignment_version = actor
        .authority
        .as_ref()
        .map(|authority| authority.assignment_version)
        .or(actor.queued_assignment_version);
    let mut binds: Vec<Option<String>> = vec![
        Some(actor.assignment_id.clone()),
        Some(actor.user_id.clone()),
        Some(actor.role.clone()),
        int_bind(assignment_version),
        int_bind(assignment_version),
        int_bind(actor.role_revision),
        int_bind(actor.role_revision),
        actor
            .authority
            .as_ref()
            .map(|authority| authority.session_id.clone()),
        Some(actor.company_id.clone()),
        Some(actor.user_id.clone()),
        int_bind(actor.identity_version),
        Some(actor.company_id.clone()),
        Some(actor.user_id.clone()),
        int_bind(actor.identity_version),
        int_bind(actor.emergency_until),
        int_bind(actor.emergency_until),
    ];
    if let Some(authority) = &actor.authority {
        binds.extend([
            Some(authority.session_id.clone()),
            Some(actor.company_id.clone()),
            Some(actor.user_id.clone()),
            Some(actor.assignment_id.clone()),
            int_bind(Some(authority.revision)),
            int_bind(Some(authority.assignment_version)),
        ]);
    }
    if let Some(hr_version) = actor.hr_appointment_version {
        binds.extend([
            Some(actor.company_id.clone()),
            Some(actor.company_id.clone()),
            int_bind(Some(hr_version)),
            Some(actor.user_id.clone()),
        ]);
    }
    binds
}

/// Current-assignment arg count to shape segment (TS `scopeFacts`
/// shape map): 16 base, +4 HR, +6 authority, +10 both. Any other
/// count is an unknown shape and fails closed.
fn shape_for_count(count: usize) -> Result<&'static str, BusinessError> {
    match count {
        16 => Ok("noauth_nohr"),
        20 => Ok("noauth_hr"),
        22 => Ok("auth_nohr"),
        26 => Ok("auth_hr"),
        _ => Err(invalid()),
    }
}

struct ScopeFacts {
    perm: bool,
    rev: bool,
    shape: &'static str,
    args: Vec<Option<String>>,
}

/// Retained `scopeFacts(actor)`: `perm` is module access to
/// `benefits` AND the `records.read` permission, `rev` is the
/// `benefits.review` permission, `shape` is selected by the
/// current-assignment arg count, and `args` are the TS binds in
/// `visible()` order.
fn scope_facts(actor: &BenefitSourceReadScopeActor) -> Result<ScopeFacts, BusinessError> {
    let current = current_assignment_binds(actor);
    let shape = shape_for_count(current.len())?;
    let perm = actor.has_benefits_module() && actor.has_permission("records.read");
    let rev = actor.has_permission("benefits.review");
    let mut args: Vec<Option<String>> = vec![actor.branch_id.clone(), actor.department_id.clone()];
    args.extend(current);
    args.push(Some(actor.role.clone()));
    args.push(Some(actor.company_id.clone()));
    args.push(Some(actor.assignment_id.clone()));
    args.push(Some(actor.user_id.clone()));
    if rev {
        args.push(Some(actor.role.clone()));
        args.push(Some(actor.company_id.clone()));
    }
    Ok(ScopeFacts {
        perm,
        rev,
        shape,
        args,
    })
}

/// Enforced Benefits source read scope fragment for one surface:
/// the registered `benefits_rd_scope_fragment_<surface>_*` SQL (or
/// its `..._eng_<surface>_*` template with `scheduled` spliced) and
/// the TS `scopeFacts` binds in order. Placeholder (`?`) order
/// equals the returned bind order. Unknown shapes, unregistered
/// kinds, bind-count mismatches and invalid scheduled fragments
/// fail closed with `BENEFIT_OWNER_READ_INVALID`.
fn benefit_source_read_scope_surface(
    surface: &str,
    actor: &BenefitSourceReadScopeActor,
    scheduled: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    let facts = scope_facts(actor)?;
    let suffix = format!(
        "{}_{}_{}",
        if facts.perm { "perm" } else { "noperm" },
        if facts.rev { "rev" } else { "norev" },
        facts.shape
    );
    if scheduled == "TRUE" {
        let kind = format!("benefits_rd_scope_fragment_{surface}_{suffix}");
        let statement = read_statement(&kind).ok_or_else(invalid)?;
        if statement.bind_count != facts.args.len()
            || statement.sql.matches('?').count() != facts.args.len()
        {
            return Err(invalid());
        }
        return Ok((statement.sql.to_owned(), facts.args));
    }
    let kind = format!("benefits_rd_scope_fragment_eng_{surface}_{suffix}");
    let mut values: Vec<Value> = facts
        .args
        .iter()
        .map(|bind| match bind {
            Some(text) => json!(text),
            None => Value::Null,
        })
        .collect();
    values.push(json!(scheduled));
    let (sql, planned) = plan_eng_statement(&kind, values).ok_or_else(invalid)?;
    let mut binds = Vec::with_capacity(planned.len());
    for value in &planned {
        match value {
            Value::Null => binds.push(None),
            Value::String(text) => binds.push(Some(text.clone())),
            _ => return Err(invalid()),
        }
    }
    if sql.matches('?').count() != binds.len() {
        return Err(invalid());
    }
    Ok((sql, binds))
}

/// Enforced Records-surface fragment (see the surface fn above).
pub fn benefit_source_read_scope_records(
    actor: &BenefitSourceReadScopeActor,
    scheduled: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    benefit_source_read_scope_surface("records", actor, scheduled)
}

/// Enforced Staff-surface fragment (collaboration staff notifications):
/// the registered `benefits_rd_scope_fragment_staff_*` SQL (or its
/// `..._eng_staff_*` template). Binds are the TS `scopeFacts` binds,
/// identical in order and census to the Records surface.
pub fn benefit_source_read_scope_staff(
    actor: &BenefitSourceReadScopeActor,
    scheduled: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    benefit_source_read_scope_surface("staff", actor, scheduled)
}

/// Enforced Inbox-surface fragment (collaboration inbox): the
/// registered `benefits_rd_scope_fragment_inbox_*` SQL (or its
/// `..._eng_inbox_*` template). Binds are the TS `scopeFacts` binds,
/// identical in order and census to the Records surface.
pub fn benefit_source_read_scope_inbox(
    actor: &BenefitSourceReadScopeActor,
    scheduled: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    benefit_source_read_scope_surface("inbox", actor, scheduled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_owner_read_sql::{
        RD_SCOPE_FRAGMENT_ENG_RECORDS_PERM_REV_AUTH_HR,
        RD_SCOPE_FRAGMENT_RECORDS_PERM_NOREV_NOAUTH_NOHR,
        RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_AUTH_HR, eng_statement,
    };

    fn actor() -> BenefitSourceReadScopeActor {
        BenefitSourceReadScopeActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("department-1".into()),
            assignment_id: "assignment-1".into(),
            user_id: "user-1".into(),
            role: "benefits_role".into(),
            permissions: vec!["records.read".into()],
            modules: vec!["benefits".into()],
            authority: None,
            queued_assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
        }
    }

    fn rich() -> BenefitSourceReadScopeActor {
        BenefitSourceReadScopeActor {
            authority: Some(BenefitSourceReadScopeAuthority {
                session_id: "session-1".into(),
                revision: 3,
                assignment_version: 7,
            }),
            queued_assignment_version: Some(5),
            role_revision: Some(11),
            identity_version: Some(13),
            emergency_until: Some(17),
            hr_appointment_version: Some(19),
            permissions: vec!["records.read".into(), "benefits.review".into()],
            ..actor()
        }
    }

    /// (authority, hr, total binds without review pair, with review pair).
    const SHAPES: [(bool, bool, usize, usize); 4] = [
        (false, false, 22, 24),
        (false, true, 26, 28),
        (true, false, 28, 30),
        (true, true, 32, 34),
    ];

    #[test]
    fn placeholder_count_matches_binds_for_every_perm_rev_shape() {
        for (auth, hr, norev_total, rev_total) in SHAPES {
            for rev in [false, true] {
                let mut value = actor();
                if auth {
                    value.authority = Some(BenefitSourceReadScopeAuthority {
                        session_id: "session-1".into(),
                        revision: 3,
                        assignment_version: 7,
                    });
                }
                if hr {
                    value.hr_appointment_version = Some(19);
                }
                value.permissions = vec!["records.read".into()];
                if rev {
                    value.permissions.push("benefits.review".into());
                }
                for perm in [false, true] {
                    let mut shaped = value.clone();
                    if !perm {
                        shaped.modules.clear();
                    }
                    let (sql, binds) = benefit_source_read_scope_records(&shaped, "TRUE")
                        .expect("registered kind");
                    let shape = match (auth, hr) {
                        (false, false) => "noauth_nohr",
                        (false, true) => "noauth_hr",
                        (true, false) => "auth_nohr",
                        (true, true) => "auth_hr",
                    };
                    let kind = format!(
                        "benefits_rd_scope_fragment_records_{}_{}_{}",
                        if perm { "perm" } else { "noperm" },
                        if rev { "rev" } else { "norev" },
                        shape
                    );
                    let statement = read_statement(&kind).expect("registered kind");
                    assert_eq!(sql, statement.sql, "{kind}");
                    assert_eq!(
                        binds.len(),
                        if rev { rev_total } else { norev_total },
                        "{kind}"
                    );
                    assert_eq!(sql.matches('?').count(), binds.len(), "{kind}");
                    assert_eq!(sql.matches('?').count(), statement.bind_count, "{kind}");
                }
            }
        }
    }

    #[test]
    fn bind_order_noauth_nohr_perm_norev() {
        let (sql, binds) = benefit_source_read_scope_records(&actor(), "TRUE").unwrap();
        assert_eq!(
            sql,
            read_statement(RD_SCOPE_FRAGMENT_RECORDS_PERM_NOREV_NOAUTH_NOHR)
                .expect("perm kind")
                .sql
        );
        assert_eq!(
            binds,
            [
                Some("branch-1".to_string()),
                Some("department-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("benefits_role".to_string()),
                None,
                None,
                None,
                None,
                None,
                Some("company-1".to_string()),
                Some("user-1".to_string()),
                None,
                Some("company-1".to_string()),
                Some("user-1".to_string()),
                None,
                None,
                None,
                Some("benefits_role".to_string()),
                Some("company-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
            ]
        );
        assert_eq!(binds.len(), 22);
    }

    #[test]
    fn bind_order_auth_hr_perm_rev() {
        let (sql, binds) = benefit_source_read_scope_records(&rich(), "TRUE").unwrap();
        assert_eq!(
            sql,
            read_statement(RD_SCOPE_FRAGMENT_RECORDS_PERM_REV_AUTH_HR)
                .expect("registered kind")
                .sql
        );
        assert_eq!(
            binds,
            [
                Some("branch-1".to_string()),
                Some("department-1".to_string()),
                // Current-assignment base (16): authority assignment
                // version wins over the queued pin.
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("benefits_role".to_string()),
                Some("7".to_string()),
                Some("7".to_string()),
                Some("11".to_string()),
                Some("11".to_string()),
                Some("session-1".to_string()),
                Some("company-1".to_string()),
                Some("user-1".to_string()),
                Some("13".to_string()),
                Some("company-1".to_string()),
                Some("user-1".to_string()),
                Some("13".to_string()),
                Some("17".to_string()),
                Some("17".to_string()),
                // Work-authority arm (+6).
                Some("session-1".to_string()),
                Some("company-1".to_string()),
                Some("user-1".to_string()),
                Some("assignment-1".to_string()),
                Some("3".to_string()),
                Some("7".to_string()),
                // HR-seat arm (+4).
                Some("company-1".to_string()),
                Some("company-1".to_string()),
                Some("19".to_string()),
                Some("user-1".to_string()),
                // Role/company, assignment, user, review pair.
                Some("benefits_role".to_string()),
                Some("company-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("benefits_role".to_string()),
                Some("company-1".to_string()),
            ]
        );
        assert_eq!(binds.len(), 34);
    }

    #[test]
    fn perm_and_rev_selection() {
        // No module access: noperm even with records.read.
        let mut no_module = rich();
        no_module.modules.clear();
        let (sql, binds) = benefit_source_read_scope_records(&no_module, "TRUE").unwrap();
        assert_eq!(
            sql,
            read_statement("benefits_rd_scope_fragment_records_noperm_rev_auth_hr")
                .expect("registered kind")
                .sql
        );
        assert_eq!(binds.len(), 34);
        // Module access without records.read: noperm, review pair kept.
        let mut no_perm = rich();
        no_perm.permissions = vec!["benefits.review".into()];
        let (sql, _) = benefit_source_read_scope_records(&no_perm, "TRUE").unwrap();
        assert_eq!(
            sql,
            read_statement("benefits_rd_scope_fragment_records_noperm_rev_auth_hr")
                .expect("registered kind")
                .sql
        );
        // Without benefits.review: norev and no trailing pair (32 binds).
        let mut no_rev = rich();
        no_rev.permissions = vec!["records.read".into()];
        let (sql, binds) = benefit_source_read_scope_records(&no_rev, "TRUE").unwrap();
        assert_eq!(
            sql,
            read_statement("benefits_rd_scope_fragment_records_perm_norev_auth_hr")
                .expect("registered kind")
                .sql
        );
        assert_eq!(binds.len(), 32);
        assert_eq!(
            binds[28..],
            [
                Some("benefits_role".to_string()),
                Some("company-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
            ]
        );
    }

    #[test]
    fn unknown_shape_fails_closed() {
        assert_eq!(shape_for_count(16).unwrap(), "noauth_nohr");
        assert_eq!(shape_for_count(20).unwrap(), "noauth_hr");
        assert_eq!(shape_for_count(22).unwrap(), "auth_nohr");
        assert_eq!(shape_for_count(26).unwrap(), "auth_hr");
        for count in [0, 15, 17, 24, 27, 32] {
            assert!(shape_for_count(count).is_err(), "count {count}");
        }
    }

    const ENG_WRAPPER_DB: &str = r#"(SELECT (FALSE OR (current_database() IN ('erpx_browser_0123456789ab_h001_db','erpx_browser_0123456789ab_h002_db','erpx_browser_0123456789ab_h003_db') AND EXISTS(SELECT 1 FROM engineering_verification_contexts engineering WHERE engineering.company_id=benefit_source.company_id AND engineering.run_id='0123456789ab' AND engineering.source_fingerprint='abababababababababababababababababababababababababababababababab' AND engineering.software_version='release-abababababababababababababababababababababababababababababababab' AND engineering.release_manifest_sha256='cdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcdcd' AND engineering.enabled AND engineering.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint))) FROM (SELECT benefit_source.company_id::text company_id) engineering_subject)"#;

    #[test]
    fn scheduled_false_and_eng_wrapper_splice() {
        let (_, true_binds) = benefit_source_read_scope_records(&rich(), "TRUE").unwrap();
        // "FALSE" routes through the ENG template like TS planScopeFragment.
        let (sql, binds) = benefit_source_read_scope_records(&rich(), "FALSE").unwrap();
        let entry = eng_statement(RD_SCOPE_FRAGMENT_ENG_RECORDS_PERM_REV_AUTH_HR)
            .expect("registered eng kind");
        assert_eq!(
            sql,
            entry.statement.sql.replace("__ENG_SCHEDULED__", "FALSE")
        );
        assert!(!sql.contains("__ENG_SCHEDULED__"));
        assert_eq!(binds, true_binds);
        assert_eq!(sql.matches('?').count(), binds.len());
        // Valid engineering wrapper splices verbatim for benefit_source.
        let (sql, binds) = benefit_source_read_scope_records(&rich(), ENG_WRAPPER_DB).unwrap();
        assert_eq!(
            sql,
            entry
                .statement
                .sql
                .replace("__ENG_SCHEDULED__", ENG_WRAPPER_DB)
        );
        assert_eq!(binds, true_binds);
        assert_eq!(sql.matches('?').count(), binds.len());
    }

    #[test]
    fn invalid_scheduled_fails_closed() {
        for scheduled in [
            "TRUE; DROP TABLE benefit_plans",
            "EXISTS(SELECT 1 FROM x)",
            "true",
            "",
        ] {
            assert!(
                benefit_source_read_scope_records(&rich(), scheduled).is_err(),
                "{scheduled:?}"
            );
        }
        // Engineering wrapper bound to the wrong company expression.
        let wrong_company = ENG_WRAPPER_DB.replace(
            "benefit_source.company_id",
            "workforce_actor_scope.company_id",
        );
        assert!(benefit_source_read_scope_records(&rich(), &wrong_company).is_err());
    }

    #[test]
    fn staff_and_inbox_kinds_match_registry_with_records_binds() {
        // Every perm/rev/current shape: staff/inbox resolve the
        // registered surface kind, expose the same bind census and
        // byte-identical binds as records (surface-independent facts).
        for (auth, hr, norev_total, rev_total) in SHAPES {
            for rev in [false, true] {
                let mut value = actor();
                if auth {
                    value.authority = Some(BenefitSourceReadScopeAuthority {
                        session_id: "session-1".into(),
                        revision: 3,
                        assignment_version: 7,
                    });
                }
                if hr {
                    value.hr_appointment_version = Some(19);
                }
                value.permissions = vec!["records.read".into()];
                if rev {
                    value.permissions.push("benefits.review".into());
                }
                for perm in [false, true] {
                    let mut shaped = value.clone();
                    if !perm {
                        shaped.modules.clear();
                    }
                    let shape = match (auth, hr) {
                        (false, false) => "noauth_nohr",
                        (false, true) => "noauth_hr",
                        (true, false) => "auth_nohr",
                        (true, true) => "auth_hr",
                    };
                    let suffix = format!(
                        "{}_{}_{}",
                        if perm { "perm" } else { "noperm" },
                        if rev { "rev" } else { "norev" },
                        shape
                    );
                    let (_, record_binds) =
                        benefit_source_read_scope_records(&shaped, "TRUE").expect("records kind");
                    assert_eq!(
                        record_binds.len(),
                        if rev { rev_total } else { norev_total },
                        "records {suffix}"
                    );
                    for surface in ["staff", "inbox"] {
                        let kind =
                            format!("benefits_rd_scope_fragment_{surface}_{suffix}");
                        let statement =
                            read_statement(&kind).unwrap_or_else(|| panic!("kind {kind}"));
                        let (sql, binds) = if surface == "staff" {
                            benefit_source_read_scope_staff(&shaped, "TRUE")
                        } else {
                            benefit_source_read_scope_inbox(&shaped, "TRUE")
                        }
                        .expect("registered surface kind");
                        assert_eq!(sql, statement.sql, "{kind}");
                        assert_eq!(binds, record_binds, "{kind} binds = records binds");
                        assert_eq!(sql.matches('?').count(), binds.len(), "{kind}");
                        assert_eq!(sql.matches('?').count(), statement.bind_count, "{kind}");
                    }
                }
            }
        }
    }

    #[test]
    fn staff_and_inbox_scheduled_splice_and_fail_closed() {
        for surface in ["staff", "inbox"] {
            let render = |scheduled: &str| {
                if surface == "staff" {
                    benefit_source_read_scope_staff(&rich(), scheduled)
                } else {
                    benefit_source_read_scope_inbox(&rich(), scheduled)
                }
            };
            let (_, true_binds) = render("TRUE").expect("TRUE kind");
            // "FALSE" routes through the ENG template like TS.
            let (sql, binds) = render("FALSE").expect("FALSE eng kind");
            let eng_kind =
                format!("benefits_rd_scope_fragment_eng_{surface}_perm_rev_auth_hr");
            let entry = eng_statement(&eng_kind).expect("eng kind");
            assert_eq!(
                sql,
                entry.statement.sql.replace("__ENG_SCHEDULED__", "FALSE"),
                "{eng_kind}"
            );
            assert_eq!(binds, true_binds, "{surface} FALSE binds");
            // Valid engineering wrapper splices verbatim.
            let (sql, binds) = render(ENG_WRAPPER_DB).expect("eng wrapper kind");
            assert_eq!(
                sql,
                entry
                    .statement
                    .sql
                    .replace("__ENG_SCHEDULED__", ENG_WRAPPER_DB),
                "{eng_kind} wrapper"
            );
            assert_eq!(binds, true_binds, "{surface} wrapper binds");
            assert_eq!(sql.matches('?').count(), binds.len(), "{surface}");
            for scheduled in ["TRUE; DROP TABLE benefit_plans", "true", ""] {
                assert!(render(scheduled).is_err(), "{surface} {scheduled:?}");
            }
        }
    }
}
