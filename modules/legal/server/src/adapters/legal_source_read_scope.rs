//! Native Legal source read scope for the Records surface (enforced mode).
//!
//! Ports the enforced branch of the former TypeScript
//! `legalSourceReadScope(database, actor, "records")` in
//! `adapters/record-purchases.ts`: the native Legal source EXISTS guard
//! (visibility scope, permission literal, assignment probe, release
//! predicate and history purchase predicate) is spliced into
//! `(NOT(module_id='legal' AND {actualSource}) OR {nativeSource})` over
//! `workspace_records`. The exact `nativeSource` / `actualSource`
//! templates come from the owner contract in `legal_record_sources`; the
//! visibility member guard comes from `legal_access_sources`; the
//! purchase-clock wrapper comes from `legal_read_tail_r29`.
//!
//! Mode gating stays with the caller, exactly as in TS: the enforcement
//! mode check and the shadow-mode `readPurchasedAccesses` telemetry read
//! are not rendered here. This fn renders only the enforced fragment.
//!
//! `scheduled` is the binding-supplied
//! `scheduledFeaturePredicate('legal_native.company_id', 'legal')`
//! fragment (the PMS/platform-administration owned release segment). It
//! is re-validated here against the closed scheduled forms for that
//! subject and fails closed on any other text, mirroring the
//! `native_read_plan` scheduled-slot planners; the release predicate is
//! then composed exactly as `legalReleasePredicate` rendered it.

use crate::adapters::legal_access_sources::legal_access_sources;
use crate::adapters::legal_read_tail_r29::render_legal_purchase_clock_exists;
use crate::adapters::legal_record_sources::legal_record_sources;
use crate::adapters::native_read_plan::{
    artifact_version, validate_built_scheduled, validate_eng_scheduled,
};
use erpx_platform_shared_server::public::BusinessError;

/// Actor facts bound by the enforced Records fragment, in the retained
/// TS `WorkContext` field roles: company, branch, department, selected
/// assignment, user, role, effective permissions and enabled modules.
/// `hasPermission` in TS also consulted the permission catalog, the
/// selected scope and role fallbacks; here the binding projects the
/// effective permission list, so the port checks membership only.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalSourceReadActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

impl LegalSourceReadActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// `hasModuleAccess(actor.modules, "legal")`.
    pub fn has_legal_module(&self) -> bool {
        self.modules.iter().any(|value| value == "legal")
    }

    fn is_requester(&self) -> bool {
        self.role == "legal_requester"
    }
}

fn contract_invalid() -> BusinessError {
    BusinessError::invalid(
        "LEGAL_RECORD_SOURCES_CONTRACT_INVALID",
        "The Legal record-source SQL contract is invalid.",
    )
}

/// Checked template fill, byte-identical in order and effect to the TS
/// `fill` helper: every named token must be present when its turn
/// comes, and every occurrence is replaced. A missing token is a
/// contract error, never a silent pass-through.
fn fill(template: &str, values: &[(&str, &str)]) -> Result<String, BusinessError> {
    let mut rendered = template.to_string();
    for (name, value) in values {
        let token = format!("{{{name}}}");
        if !rendered.contains(&token) {
            return Err(contract_invalid());
        }
        rendered = rendered.replace(&token, value);
    }
    Ok(rendered)
}

/// `visibility(actor, alias)` scope rendering from
/// `adapters/legal/access.ts`: company plus optional branch/department
/// pins, internal classification or membership, and the requester-only
/// own-request tail. Binds are the TS `values` in order.
fn visibility(
    actor: &LegalSourceReadActor,
    alias: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    let guard = fill(
        &legal_access_sources().visibility_member_guard,
        &[("alias", alias)],
    )?;
    let mut sql = format!(
        "{alias}.company_id=? AND (?::text IS NULL OR {alias}.branch_id=?) AND (?::text IS NULL OR {alias}.department_id=?) AND ({alias}.classification='internal' OR {guard})"
    );
    if actor.is_requester() {
        sql.push_str(&format!(
            " AND {alias}.kind='request' AND {alias}.created_by=?"
        ));
    }
    let mut values: Vec<Option<String>> = vec![
        Some(actor.company_id.clone()),
        actor.branch_id.clone(),
        actor.branch_id.clone(),
        actor.department_id.clone(),
        actor.department_id.clone(),
        Some(actor.user_id.clone()),
    ];
    if actor.is_requester() {
        values.push(Some(actor.user_id.clone()));
    }
    Ok((sql, values))
}

/// `assignmentReadSql(alias, permission)` rendering from the
/// identity-access record-source authority: the selected assignment
/// must be that of the actor, active, principal-active, role-allowed
/// for `permission`, and scoped over the alias row.
fn assignment_read_sql(alias: &str, permission: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id={alias}.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))"
    )
}

/// History-purpose `purchasedCapabilityPredicate` for the single `legal`
/// v1 package candidate shared by `legal.contracts`, `legal.matters`
/// and `legal.obligations` (closed package definitions, no
/// dependencies), at the sampled purchase clock. Byte-identical to the
/// Commercial history rendering.
fn legal_history_purchase_predicate(company: &str, now: &str) -> String {
    let grants = format!(
        "SELECT package_id,package_version FROM company_package_grants WHERE company_id={company} AND starts_at<={now} AND state<>'inactive'"
    );
    let history = format!(
        "SELECT package_id,package_version FROM company_package_history_rights WHERE company_id={company} AND retained_at<={now}\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
    );
    let sources = format!("{grants}\n      UNION {history}");
    let probe = format!(
        "EXISTS(SELECT 1 FROM ({sources}) purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)"
    );
    format!("(({probe}))")
}

/// `legalItemPurchasePredicate(alias)` at the default `history`
/// purpose: the three kind-group disjunction under the sampled
/// `legal_purchase_clock` EXISTS wrapper.
fn legal_item_purchase_predicate(alias: &str) -> String {
    let purchased = legal_history_purchase_predicate(
        &format!("{alias}.company_id"),
        "legal_purchase_clock.now_ms",
    );
    let group = |kinds: &[&str]| {
        let list: Vec<String> = kinds.iter().map(|kind| format!("'{kind}'")).collect();
        format!("({alias}.kind IN ({}) AND {purchased})", list.join(","))
    };
    let item = format!(
        "({} OR {} OR {})",
        group(&["contract", "template"]),
        group(&["request", "matter", "counsel", "ip"]),
        group(&[
            "obligation",
            "compliance",
            "license",
            "corporate",
            "privacy",
            "rule"
        ]),
    );
    render_legal_purchase_clock_exists("legal_purchase_clock", &item)
}

/// Unbuilt-production scheduled segment for the `legal_native` subject
/// (the `METRIC_PROD_SCHEDULED_I` const in `native_read_plan` with its
/// subject substituted).
const UNBUILT_PROD_SCHEDULED_LEGAL_NATIVE: &str = "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=legal_native.company_id AND f.module_id='legal' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";

fn valid_scheduled(scheduled: &str, artifact: &str) -> bool {
    scheduled == "TRUE"
        || scheduled == UNBUILT_PROD_SCHEDULED_LEGAL_NATIVE
        || validate_built_scheduled(scheduled, artifact, "legal_native.company_id")
        || validate_eng_scheduled(scheduled, artifact, "legal_native.company_id")
}

/// `legalReleasePredicate(actor, alias)`: the scheduled segment, plus
/// the rule/template release for a branch/department-free
/// `legal.manage` holder. The scheduled segment is validated against
/// the closed forms for `{alias}.company_id` and fails closed.
fn legal_release_predicate(
    actor: &LegalSourceReadActor,
    alias: &str,
    scheduled: &str,
    artifact: &str,
) -> Result<String, BusinessError> {
    if !valid_scheduled(scheduled, artifact) {
        return Err(BusinessError::invalid(
            "LEGAL_RECORD_SOURCES_CONTRACT_INVALID",
            "The Legal scheduled release fragment is invalid.",
        ));
    }
    if actor.branch_id.is_none()
        && actor.department_id.is_none()
        && actor.has_permission("legal.manage")
    {
        Ok(format!(
            "({scheduled} OR {alias}.kind IN ('rule','template'))"
        ))
    } else {
        Ok(scheduled.to_string())
    }
}

/// Enforced Records-surface Legal source read scope: the exact TS
/// `(NOT(module_id='legal' AND {actualSource}) OR {nativeSource})`
/// fragment over `workspace_records`, with binds in TS `args` order
/// (`[...visibility binds, assignmentId, userId, role]`).
pub fn legal_source_read_scope(
    actor: &LegalSourceReadActor,
    scheduled: &str,
) -> Result<(String, Vec<Option<String>>), BusinessError> {
    let alias = "legal_native";
    let (scope, mut binds) = visibility(actor, alias)?;
    let permission = if actor.has_legal_module() && actor.has_permission("legal.read") {
        "TRUE"
    } else {
        "FALSE"
    };
    let assignment = assignment_read_sql(alias, "legal.read");
    let release = legal_release_predicate(actor, alias, scheduled, artifact_version())?;
    let purchase = format!("AND {}", legal_item_purchase_predicate(alias));
    let sources = legal_record_sources();
    let native = fill(
        &sources.native_source,
        &[
            ("id", "workspace_records.id"),
            ("company", "workspace_records.company_id"),
            ("scope", &scope),
            ("permission", permission),
            ("assignment", &assignment),
            ("release", &release),
            ("purchase", &purchase),
        ],
    )?;
    let actual = fill(&sources.actual_source, &[("id", "workspace_records.id")])?;
    binds.push(Some(actor.assignment_id.clone()));
    binds.push(Some(actor.user_id.clone()));
    binds.push(Some(actor.role.clone()));
    Ok((
        format!("(NOT(module_id='legal' AND {actual}) OR {native})"),
        binds,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LegalSourceReadActor {
        LegalSourceReadActor {
            company_id: "company-1".to_string(),
            branch_id: Some("branch-1".to_string()),
            department_id: None,
            assignment_id: "assignment-1".to_string(),
            user_id: "user-1".to_string(),
            role: "legal_manager".to_string(),
            permissions: vec!["legal.read".to_string(), "legal.manage".to_string()],
            modules: vec!["legal".to_string()],
        }
    }

    #[test]
    fn fill_rejects_missing_token() {
        assert!(fill("EXISTS({scope})", &[("missing", "x")]).is_err());
        assert!(fill("EXISTS({scope})", &[("scope", "s"), ("extra", "y")]).is_err());
        assert_eq!(
            fill("EXISTS({scope} {scope})", &[("scope", "?")]).unwrap(),
            "EXISTS(? ?)"
        );
    }

    #[test]
    fn bind_count_matches_placeholder_count_for_sample_actor() {
        let (sql, binds) = legal_source_read_scope(&actor(), "TRUE").unwrap();
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 9);
        assert_eq!(
            binds,
            [
                Some("company-1".to_string()),
                Some("branch-1".to_string()),
                Some("branch-1".to_string()),
                None,
                None,
                Some("user-1".to_string()),
                Some("assignment-1".to_string()),
                Some("user-1".to_string()),
                Some("legal_manager".to_string()),
            ]
        );
        let mut requester = actor();
        requester.role = "legal_requester".to_string();
        let (sql, binds) = legal_source_read_scope(&requester, "TRUE").unwrap();
        assert_eq!(sql.matches('?').count(), binds.len());
        assert_eq!(binds.len(), 10);
        assert_eq!(binds[6], Some("user-1".to_string()));
        assert!(sql.contains("legal_native.kind='request' AND legal_native.created_by=?"));
    }

    #[test]
    fn permission_false_branch_renders_false_literal() {
        let mut denied = actor();
        denied.permissions.retain(|value| value != "legal.read");
        let (sql, _) = legal_source_read_scope(&denied, "TRUE").unwrap();
        assert!(sql.contains("AND FALSE AND"), "{sql}");
        let mut no_module = actor();
        no_module.modules.clear();
        let (sql, _) = legal_source_read_scope(&no_module, "TRUE").unwrap();
        assert!(sql.contains("AND FALSE AND"), "{sql}");
        let (sql, _) = legal_source_read_scope(&actor(), "TRUE").unwrap();
        assert!(sql.contains("AND TRUE AND"), "{sql}");
    }

    #[test]
    fn records_wrapper_and_native_fragments_are_ts_shaped() {
        let (sql, _) = legal_source_read_scope(&actor(), "TRUE").unwrap();
        assert!(sql.starts_with(
            "(NOT(module_id='legal' AND EXISTS(SELECT 1 FROM legal_items actual_legal_source WHERE actual_legal_source.id=workspace_records.id)) OR EXISTS(SELECT 1 FROM legal_items legal_native WHERE legal_native.id=workspace_records.id AND legal_native.company_id=workspace_records.company_id AND "
        ));
        assert!(sql.contains(
            "legal_native.company_id=? AND (?::text IS NULL OR legal_native.branch_id=?) AND (?::text IS NULL OR legal_native.department_id=?) AND (legal_native.classification='internal' OR EXISTS(SELECT 1 FROM legal_members lm WHERE lm.item_id=legal_native.id AND lm.user_id=?))"
        ));
        assert!(sql.contains(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=legal_native.company_id"
        ));
        assert!(sql.contains("iam_role_allows(g.role,g.company_id,'legal.read')"));
        // Branch-scoped actor: no manager release suffix despite legal.manage.
        assert!(sql.contains(" AND TRUE AND EXISTS(WITH legal_purchase_clock AS MATERIALIZED"));
        assert!(!sql.contains(";"));
        assert!(!sql.contains("--"));
    }

    #[test]
    fn manager_release_and_scheduled_validation() {
        let mut manager = actor();
        manager.branch_id = None;
        let (sql, _) = legal_source_read_scope(&manager, "TRUE").unwrap();
        assert!(sql.contains("AND (TRUE OR legal_native.kind IN ('rule','template')) AND EXISTS(WITH legal_purchase_clock"));
        assert!(legal_source_read_scope(&actor(), "TRUE; DROP TABLE legal_items").is_err());
        assert!(legal_source_read_scope(&actor(), "EXISTS(SELECT 1 FROM x)").is_err());
        let (sql, _) =
            legal_source_read_scope(&actor(), UNBUILT_PROD_SCHEDULED_LEGAL_NATIVE).unwrap();
        assert!(sql.contains(UNBUILT_PROD_SCHEDULED_LEGAL_NATIVE));
    }

    #[test]
    fn purchase_predicate_is_byte_identical_to_metric_proc_for_alias_i() {
        const METRIC_PROC: &str = r#"EXISTS(WITH legal_purchase_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM legal_purchase_clock WHERE ((i.kind IN ('contract','template') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('request','matter','counsel','ip') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1)))) OR (i.kind IN ('obligation','compliance','license','corporate','privacy','rule') AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=i.company_id AND starts_at<=legal_purchase_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=i.company_id AND retained_at<=legal_purchase_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='legal' AND purchase.package_version=1))))))"#;
        assert_eq!(legal_item_purchase_predicate("i"), METRIC_PROC);
        let native = legal_item_purchase_predicate("legal_native");
        assert!(native.contains("legal_native.kind IN ('contract','template')"));
        assert!(native.contains("company_id=legal_native.company_id"));
        assert_eq!(native.matches('?').count(), 0);
    }
}
