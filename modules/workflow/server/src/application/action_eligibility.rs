use super::commands::{CommandActor, CommandEventScope, CommandField};
use crate::domain::flow_command_target::{FlowCommandTarget, flow_command_target};
use crate::domain::graph_action::PublishedAction;
use crate::domain::routing_attention::FlowKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct InstalledActions {
    items: Vec<(FlowKind, String)>,
}

impl InstalledActions {
    pub fn new(items: impl IntoIterator<Item = (FlowKind, String)>) -> Self {
        let mut items: Vec<(FlowKind, String)> = items.into_iter().collect();
        items.sort_by(|left, right| {
            left.0
                .as_str()
                .cmp(right.0.as_str())
                .then_with(|| left.1.cmp(&right.1))
        });
        items.dedup();
        Self { items }
    }

    pub fn contains(&self, kind: FlowKind, action: &str) -> bool {
        self.items
            .iter()
            .any(|(item_kind, item_action)| *item_kind == kind && item_action == action)
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ACTION_UNAVAILABLE",
        "This workflow action is not available for the target.",
    )
}

fn not_installed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ACTION_NOT_INSTALLED",
        "This workflow action is not installed for the target kind.",
    )
}

fn authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FLOW_ACTION_AUTHORITY_REQUIRED",
        "Current command authority is required for this workflow action.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FLOW_ACTION_SCOPE_MISMATCH",
        "The command authority does not cover the target scope.",
    )
}

fn wide(actor: &CommandActor) -> bool {
    matches!(actor.assignment_scope_kind.as_str(), "platform" | "holding")
        && actor.assignment_scope_node_id.is_none()
}

fn node_is(actor: &CommandActor, kind: &str, node: &str) -> bool {
    actor.assignment_scope_kind == kind && actor.assignment_scope_node_id.as_deref() == Some(node)
}

fn assignment_malformed(actor: &CommandActor) -> bool {
    match actor.assignment_scope_kind.as_str() {
        "platform" | "holding" => actor.assignment_scope_node_id.is_some(),
        "branch" | "department" => actor
            .assignment_scope_node_id
            .as_deref()
            .is_none_or(|node| node.is_empty()),
        _ => true,
    }
}

enum ScopeValue<'a> {
    Absent,
    Empty,
    Value(&'a str),
}

fn scope_value(field: &CommandField<String>) -> ScopeValue<'_> {
    match field {
        CommandField::Omitted | CommandField::Null => ScopeValue::Absent,
        CommandField::Value(value) if value.is_empty() => ScopeValue::Empty,
        CommandField::Value(value) => ScopeValue::Value(value),
    }
}

fn covers_scope(actor: &CommandActor, scope: &CommandEventScope) -> bool {
    if assignment_malformed(actor) {
        return false;
    }
    match (
        scope_value(&scope.branch_id),
        scope_value(&scope.department_id),
    ) {
        (ScopeValue::Empty, _) | (_, ScopeValue::Empty) => false,
        (_, ScopeValue::Value(department)) => {
            wide(actor)
                || node_is(actor, "department", department)
                || matches!(scope_value(&scope.branch_id), ScopeValue::Value(branch) if node_is(actor, "branch", branch))
        }
        (ScopeValue::Value(branch), ScopeValue::Absent) => {
            wide(actor) || node_is(actor, "branch", branch)
        }
        (ScopeValue::Absent, ScopeValue::Absent) => wide(actor),
    }
}

pub fn require_target_eligible(
    actor: &CommandActor,
    scope: &CommandEventScope,
    installed: &InstalledActions,
    target: &FlowCommandTarget,
) -> Result<FlowKind, BusinessError> {
    actor.validate()?;
    if assignment_malformed(actor) || !matches!(actor.authority, CommandField::Value(_)) {
        return Err(authority_required());
    }
    if actor.company_id != scope.company_id || !covers_scope(actor, scope) {
        return Err(scope_mismatch());
    }
    if target.id.is_empty() || target.action.is_empty() {
        return Err(unavailable());
    }
    let kind = FlowKind::parse(&target.kind).ok_or_else(unavailable)?;
    if !installed.contains(kind, &target.action) {
        return Err(not_installed());
    }
    Ok(kind)
}

pub fn require_action_eligible(
    actor: &CommandActor,
    scope: &CommandEventScope,
    installed: &InstalledActions,
    operation: &str,
    record_id: &str,
    input: Option<&Value>,
) -> Result<FlowCommandTarget, BusinessError> {
    let target = flow_command_target(operation, record_id, input).ok_or_else(unavailable)?;
    require_target_eligible(actor, scope, installed, &target)?;
    Ok(target)
}

#[allow(clippy::too_many_arguments)]
pub fn require_versioned_target_eligible(
    actor: &CommandActor,
    scope: &CommandEventScope,
    installed: &InstalledActions,
    kind: &str,
    id: &str,
    action: &str,
    schema_version: u32,
    published: &PublishedAction,
) -> Result<FlowKind, BusinessError> {
    let target = FlowCommandTarget::rehydrate(kind, id, action, schema_version, published)
        .ok_or_else(unavailable)?;
    require_target_eligible(actor, scope, installed, &target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::commands::WorkAuthority;
    use crate::domain::graph_action::PublishedAction;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use serde_json::json;

    fn actor(scope_kind: &str, node: Option<&str>) -> CommandActor {
        actor_at("company-1", scope_kind, node, None, None)
    }

    fn actor_at(
        company: &str,
        scope_kind: &str,
        node: Option<&str>,
        branch: Option<&str>,
        department: Option<&str>,
    ) -> CommandActor {
        CommandActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "manager".to_owned(),
            company_id: CompanyId::new(company).unwrap(),
            branch_id: branch.map_or(CommandField::Omitted, |value| {
                CommandField::Value(value.to_owned())
            }),
            department_id: department.map_or(CommandField::Omitted, |value| {
                CommandField::Value(value.to_owned())
            }),
            authority: CommandField::Value(WorkAuthority {
                session_id: "session-1".to_owned(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: scope_kind.to_owned(),
            assignment_scope_node_id: node.map(str::to_owned),
        }
    }

    fn scope(company: &str, branch: Option<&str>, department: Option<&str>) -> CommandEventScope {
        CommandEventScope {
            company_id: CompanyId::new(company).unwrap(),
            branch_id: branch.map_or(CommandField::Omitted, |value| {
                CommandField::Value(value.to_owned())
            }),
            department_id: department.map_or(CommandField::Omitted, |value| {
                CommandField::Value(value.to_owned())
            }),
        }
    }

    fn installed() -> InstalledActions {
        InstalledActions::new([
            (FlowKind::Expense, "submit".to_owned()),
            (FlowKind::Leave, "submit".to_owned()),
        ])
    }

    fn target(kind: &str, action: &str) -> FlowCommandTarget {
        FlowCommandTarget {
            kind: kind.to_owned(),
            id: "record-1".to_owned(),
            action: action.to_owned(),
        }
    }

    #[test]
    fn eligible_holding_actor_passes() {
        let result = require_action_eligible(
            &actor("holding", None),
            &scope("company-1", Some("branch-1"), Some("dept-1")),
            &installed(),
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap();
        assert_eq!(result, target("expense", "submit"));
    }

    #[test]
    fn unavailable_targets_are_rejected() {
        let actor = actor("holding", None);
        let scope = scope("company-1", None, None);
        for operation in ["unknown.operation", "expense.create", "leave.self.submit"] {
            let error =
                require_action_eligible(&actor, &scope, &installed(), operation, "record-1", None)
                    .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_UNAVAILABLE", "{operation}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        let input = json!({});
        let error = require_action_eligible(
            &actor,
            &scope,
            &installed(),
            "expense.transition",
            "record-1",
            Some(&input),
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_UNAVAILABLE");
        let error = require_target_eligible(
            &actor,
            &scope,
            &installed(),
            &FlowCommandTarget {
                kind: "landed_cost".to_owned(),
                id: "record-1".to_owned(),
                action: "submit".to_owned(),
            },
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_UNAVAILABLE");
    }

    #[test]
    fn uninstalled_actions_are_rejected() {
        let actor = actor("holding", None);
        let scope = scope("company-1", None, None);
        let error = require_action_eligible(
            &actor,
            &scope,
            &installed(),
            "expense.approve",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        let error = require_action_eligible(
            &actor,
            &scope,
            &InstalledActions::default(),
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
    }

    #[test]
    fn authority_is_required() {
        let scope = scope("company-1", None, None);
        for authority in [CommandField::Omitted, CommandField::Null] {
            let mut actor = actor("holding", None);
            actor.authority = authority;
            let error = require_action_eligible(
                &actor,
                &scope,
                &installed(),
                "expense.submit",
                "record-1",
                None,
            )
            .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_AUTHORITY_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn company_scope_must_match() {
        let error = require_action_eligible(
            &actor("holding", None),
            &scope("company-2", None, None),
            &installed(),
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn cross_company_rejected_regardless_of_installed_state() {
        let foreign = scope("company-2", None, None);
        for installed in [InstalledActions::default(), installed()] {
            let error = require_action_eligible(
                &actor("holding", None),
                &foreign,
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        let error = require_target_eligible(
            &actor("holding", None),
            &foreign,
            &InstalledActions::default(),
            &target("invoice", "post"),
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn branch_and_department_scope_must_cover_target() {
        let installed = installed();
        let branch_scope = scope("company-1", Some("branch-1"), None);
        assert!(
            require_action_eligible(
                &actor("branch", Some("branch-1")),
                &branch_scope,
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .is_ok()
        );
        let error = require_action_eligible(
            &actor("branch", Some("branch-2")),
            &branch_scope,
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        let dept_scope = scope("company-1", Some("branch-1"), Some("dept-1"));
        assert!(
            require_action_eligible(
                &actor("branch", Some("branch-1")),
                &dept_scope,
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .is_ok()
        );
        let error = require_action_eligible(
            &actor_at(
                "company-1",
                "department",
                Some("dept-2"),
                Some("branch-1"),
                Some("dept-2"),
            ),
            &dept_scope,
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        assert!(
            require_action_eligible(
                &actor_at(
                    "company-1",
                    "department",
                    Some("dept-1"),
                    Some("branch-1"),
                    Some("dept-1")
                ),
                &dept_scope,
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn invalid_actor_is_rejected_by_existing_validation() {
        let mut actor = actor("holding", None);
        actor.assignment_scope_kind = "everywhere".to_owned();
        let error = require_action_eligible(
            &actor,
            &scope("company-1", None, None),
            &installed(),
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "COMMAND_ACTOR_INVALID");
    }

    #[test]
    fn empty_scope_values_fail_closed() {
        let installed = installed();
        for scope in [
            scope("company-1", Some(""), None),
            scope("company-1", Some("branch-1"), Some("")),
            scope("company-1", Some(""), Some("")),
        ] {
            let error = require_action_eligible(
                &actor("holding", None),
                &scope,
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        let error = require_action_eligible(
            &actor("branch", Some("branch-1")),
            &scope("company-1", Some(""), None),
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = require_action_eligible(
            &actor("branch", Some("")),
            &scope("company-1", Some("branch-1"), None),
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_AUTHORITY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        let error = require_action_eligible(
            &actor("branch", Some("")),
            &scope("company-1", Some(""), None),
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_AUTHORITY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn company_record_scope_requires_company_match_only() {
        let company_scope = CommandEventScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Null,
            department_id: CommandField::Null,
        };
        assert!(
            require_action_eligible(
                &actor("holding", None),
                &company_scope,
                &installed(),
                "expense.submit",
                "record-1",
                None,
            )
            .is_ok()
        );
        let error = require_action_eligible(
            &actor("holding", None),
            &CommandEventScope {
                company_id: CompanyId::new("company-2").unwrap(),
                ..company_scope
            },
            &installed(),
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn installed_actions_deduplicate_and_match_exactly() {
        let installed = InstalledActions::new([
            (FlowKind::Expense, "submit".to_owned()),
            (FlowKind::Expense, "submit".to_owned()),
        ]);
        assert!(!installed.is_empty());
        assert!(installed.contains(FlowKind::Expense, "submit"));
        assert!(!installed.contains(FlowKind::Expense, "Submit"));
        assert!(!installed.contains(FlowKind::Leave, "submit"));
    }

    #[test]
    fn scoped_actors_are_denied_company_invoice_record() {
        let installed = InstalledActions::new([(FlowKind::Invoice, "post".to_owned())]);
        let target = target("invoice", "post");
        let company_scope = CommandEventScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Null,
            department_id: CommandField::Null,
        };
        assert!(
            require_target_eligible(&actor("holding", None), &company_scope, &installed, &target)
                .is_ok()
        );
        assert!(
            require_target_eligible(
                &actor("platform", None),
                &company_scope,
                &installed,
                &target
            )
            .is_ok()
        );
        for scoped in [
            actor_at(
                "company-1",
                "branch",
                Some("branch-1"),
                Some("branch-1"),
                None,
            ),
            actor_at(
                "company-1",
                "department",
                Some("dept-1"),
                Some("branch-1"),
                Some("dept-1"),
            ),
        ] {
            let error =
                require_target_eligible(&scoped, &company_scope, &installed, &target).unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
            let foreign = CommandEventScope {
                company_id: CompanyId::new("company-2").unwrap(),
                ..company_scope.clone()
            };
            let error =
                require_target_eligible(&scoped, &foreign, &installed, &target).unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        }
        let error = require_target_eligible(
            &actor("holding", None),
            &CommandEventScope {
                company_id: CompanyId::new("company-2").unwrap(),
                ..company_scope
            },
            &installed,
            &target,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn company_only_scope_rejects_malformed_assignment_nodes() {
        let installed = InstalledActions::new([(FlowKind::Invoice, "post".to_owned())]);
        let target = target("invoice", "post");
        let company_scope = CommandEventScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
        };
        for malformed in [
            actor_at("company-1", "holding", Some("branch-1"), None, None),
            actor_at("company-1", "platform", Some("branch-1"), None, None),
            actor_at("company-1", "branch", None, Some("branch-1"), None),
            actor_at("company-1", "branch", Some(""), Some("branch-1"), None),
            actor_at("company-1", "department", None, None, Some("dept-1")),
            actor_at("company-1", "department", Some(""), None, Some("dept-1")),
        ] {
            let error = require_target_eligible(&malformed, &company_scope, &installed, &target)
                .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_AUTHORITY_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn denormalized_actor_fields_do_not_grant_coverage() {
        let installed = installed();
        let branch_scope = scope("company-1", Some("branch-1"), None);
        let forged_branch = actor_at(
            "company-1",
            "department",
            Some("dept-1"),
            Some("branch-1"),
            Some("dept-1"),
        );
        let error = require_action_eligible(
            &forged_branch,
            &branch_scope,
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        let dept_scope = scope("company-1", Some("branch-1"), Some("dept-1"));
        let forged_department = actor_at(
            "company-1",
            "department",
            Some("dept-2"),
            Some("branch-1"),
            Some("dept-1"),
        );
        let error = require_action_eligible(
            &forged_department,
            &dept_scope,
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        let wrong_branch_node = actor_at(
            "company-1",
            "branch",
            Some("branch-2"),
            Some("branch-1"),
            None,
        );
        let error = require_action_eligible(
            &wrong_branch_node,
            &dept_scope,
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn moved_assignment_scope_replaces_stale_workspace_fields() {
        let installed = installed();
        let mut moved = actor_at(
            "company-1",
            "branch",
            Some("branch-2"),
            Some("branch-1"),
            None,
        );
        if let CommandField::Value(authority) = &mut moved.authority {
            authority.assignment_version = 2;
        }
        let error = require_action_eligible(
            &moved,
            &scope("company-1", Some("branch-1"), None),
            &installed,
            "expense.submit",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        assert!(
            require_action_eligible(
                &moved,
                &scope("company-1", Some("branch-2"), None),
                &installed,
                "expense.submit",
                "record-1",
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn same_action_name_requires_exact_kind_installation() {
        let actor = actor("holding", None);
        let scope = scope("company-1", None, None);
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        assert!(
            require_action_eligible(
                &actor,
                &scope,
                &journal_only,
                "finance.journal.post",
                "record-1",
                None,
            )
            .is_ok()
        );
        let error = require_action_eligible(
            &actor,
            &scope,
            &journal_only,
            "finance.invoice.post",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let error = require_target_eligible(
            &actor,
            &scope,
            &journal_only,
            &target("invoice", "post"),
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
        let invoice_only = InstalledActions::new([(FlowKind::Invoice, "post".to_owned())]);
        assert!(
            require_action_eligible(
                &actor,
                &scope,
                &invoice_only,
                "finance.invoice.post",
                "record-1",
                None,
            )
            .is_ok()
        );
        let error = require_action_eligible(
            &actor,
            &scope,
            &invoice_only,
            "finance.journal.post",
            "record-1",
            None,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    fn published(kind: FlowKind, action: &str) -> PublishedAction {
        PublishedAction::new(
            kind,
            action,
            1,
            vec![],
            vec![],
            vec!["finance.write".to_owned()],
            false,
        )
        .unwrap()
    }

    #[test]
    fn versioned_target_requires_exact_pinned_owner() {
        let actor = actor("holding", None);
        let company_scope = scope("company-1", None, None);
        let pinned = published(FlowKind::Invoice, "post");
        let installed = InstalledActions::new([
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "create".to_owned()),
        ]);
        assert_eq!(
            require_versioned_target_eligible(
                &actor,
                &company_scope,
                &installed,
                "invoice",
                "record-1",
                "post",
                1,
                &pinned,
            )
            .unwrap(),
            FlowKind::Invoice
        );
        let denied = published(FlowKind::Invoice, "create");
        for (kind, id, action, version, pinned) in [
            ("journal", "record-1", "post", 1, &pinned),
            ("invoice", "record-1", "settle", 1, &pinned),
            ("invoice", "record-1", "create", 1, &denied),
            ("invoice", "", "post", 1, &pinned),
            ("invoice", "record-1", "post", 0, &pinned),
            ("invoice", "record-1", "post", 2, &pinned),
        ] {
            let error = require_versioned_target_eligible(
                &actor,
                &company_scope,
                &installed,
                kind,
                id,
                action,
                version,
                pinned,
            )
            .unwrap_err();
            assert_eq!(error.code, "FLOW_ACTION_UNAVAILABLE", "{kind} {action} v{version}");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
        let error = require_versioned_target_eligible(
            &actor,
            &company_scope,
            &InstalledActions::default(),
            "invoice",
            "record-1",
            "post",
            1,
            &pinned,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        let error = require_versioned_target_eligible(
            &actor,
            &scope("company-2", None, None),
            &installed,
            "invoice",
            "record-1",
            "post",
            1,
            &pinned,
        )
        .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_SCOPE_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }
}
