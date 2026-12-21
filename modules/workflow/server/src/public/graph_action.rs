use crate::application::action_eligibility::{InstalledActions, require_target_eligible};
use crate::application::commands::{CommandActor, CommandEventScope};
pub use crate::application::owner_catalogue::{
    INVOICE_POST_OPERATION, INVOICE_SETTLE_OPERATION, JOURNAL_POST_OPERATION, OwnerActionBinding,
    OwnerActionError, compile_owner_actions, installed_owner_actions, invoice_post_action,
    invoice_settle_action, journal_post_action, owner_actions, owner_catalogue,
    require_owner_action_invocable,
};
use crate::domain::flow_command_target::FlowCommandTarget;
pub use crate::domain::graph_action::SCHEMA_VERSION as GRAPH_ACTION_SCHEMA_VERSION;
use crate::domain::graph_action::compile_actions;
pub use crate::domain::graph_action::{
    ActionBinding, ActionCatalogue, ActionCataloguePort, ActionRecord, BoundAction,
    CompiledActions, FieldKind, FieldSchema, GraphActionError, PublishedAction, owner_action,
    require_invocable, validate_output,
};
use crate::domain::graph_condition::ConditionValue;
use crate::domain::graph_document::GraphDocument;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ActionGateError {
    Gate(GraphActionError),
    Eligibility(BusinessError),
}

impl ActionGateError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Gate(error) => error.code(),
            Self::Eligibility(error) => error.code,
        }
    }

    pub fn business(&self) -> BusinessError {
        match self {
            Self::Eligibility(error) => error.clone(),
            Self::Gate(error) => {
                let kind = match error {
                    GraphActionError::PermissionDenied { .. }
                    | GraphActionError::SeparationDenied => FailureKind::Forbidden,
                    GraphActionError::Unknown { .. } => FailureKind::NotFound,
                    GraphActionError::Stale { .. } => FailureKind::Conflict,
                    _ => FailureKind::InvalidInput,
                };
                BusinessError::new(
                    kind,
                    error.code(),
                    "The workflow action gate rejected this request.",
                )
            }
        }
    }
}

impl From<GraphActionError> for ActionGateError {
    fn from(error: GraphActionError) -> Self {
        Self::Gate(error)
    }
}

impl From<BusinessError> for ActionGateError {
    fn from(error: BusinessError) -> Self {
        Self::Eligibility(error)
    }
}

pub fn compile_graph_actions(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
) -> Result<CompiledActions, ActionGateError> {
    Ok(compile_actions(document, bindings, catalogue)?)
}

#[allow(clippy::too_many_arguments)]
pub fn require_bound_invocable(
    bound: &BoundAction,
    record_id: &str,
    actor: &CommandActor,
    scope: &CommandEventScope,
    installed: &InstalledActions,
    granted_permissions: &[String],
    requester_id: Option<&str>,
    input: &[(String, ConditionValue)],
) -> Result<(), ActionGateError> {
    let target = FlowCommandTarget {
        kind: bound.owner().as_str().to_owned(),
        id: record_id.to_owned(),
        action: bound.action().to_owned(),
    };
    require_target_eligible(actor, scope, installed, &target)?;
    bound.require_invocable(
        granted_permissions,
        actor.user_id.as_str(),
        requester_id,
        input,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::commands::{CommandField, WorkAuthority};
    use crate::domain::graph_action::{FieldKind, FieldSchema};
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode};
    use crate::domain::routing_attention::FlowKind;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};

    fn catalogue() -> ActionCatalogue {
        let submit = PublishedAction::new(
            FlowKind::Expense,
            "submit",
            1,
            vec![FieldSchema::new("amount", FieldKind::Integer, true).unwrap()],
            vec![FieldSchema::new("receipt", FieldKind::Text, true).unwrap()],
            vec!["expense.submit".to_owned()],
            false,
        )
        .unwrap();
        ActionCatalogue::new(vec!["secret".to_owned()], vec![submit]).unwrap()
    }

    fn document() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: crate::domain::graph_document::NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "t".into(),
                    kind: crate::domain::graph_document::NodeKind::Task,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".into(),
                    kind: crate::domain::graph_document::NodeKind::End,
                    label: None,
                    config: None,
                },
            ],
            vec![
                GraphEdge {
                    id: "e1".into(),
                    from: "s".into(),
                    to: "t".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
                GraphEdge {
                    id: "e2".into(),
                    from: "t".into(),
                    to: "e".into(),
                    kind: EdgeKind::Next,
                    label: None,
                    config: None,
                },
            ],
        )
        .unwrap()
    }

    fn bound() -> BoundAction {
        let binding = ActionBinding {
            node_id: "t",
            owner: "expense",
            action: "submit",
            schema_version: 1,
            fields: &["amount"],
        };
        compile_graph_actions(&document(), &[binding], &catalogue())
            .unwrap()
            .get("t")
            .unwrap()
            .clone()
    }

    fn actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("user-1").unwrap(),
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: "manager".to_owned(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
            authority: CommandField::Value(WorkAuthority {
                session_id: "session-1".to_owned(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        }
    }

    fn scope() -> CommandEventScope {
        CommandEventScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
        }
    }

    fn installed() -> InstalledActions {
        InstalledActions::new([(FlowKind::Expense, "submit".to_owned())])
    }

    fn input() -> Vec<(String, ConditionValue)> {
        vec![("amount".to_owned(), ConditionValue::Integer(42))]
    }

    fn granted() -> Vec<String> {
        vec!["expense.submit".to_owned()]
    }

    #[test]
    fn bound_action_invocable_when_eligible_and_permitted() {
        assert_eq!(GRAPH_ACTION_SCHEMA_VERSION, 1);
        let bound = bound();
        assert!(
            require_bound_invocable(
                &bound,
                "record-1",
                &actor(),
                &scope(),
                &installed(),
                &granted(),
                None,
                &input(),
            )
            .is_ok()
        );
    }

    #[test]
    fn eligibility_runs_before_permissions_at_invocation() {
        let bound = bound();
        let error = require_bound_invocable(
            &bound,
            "record-1",
            &actor(),
            &scope(),
            &InstalledActions::default(),
            &[],
            None,
            &input(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        let error = require_bound_invocable(
            &bound,
            "record-1",
            &actor(),
            &scope(),
            &installed(),
            &[],
            None,
            &input(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        assert_eq!(error.business().kind, FailureKind::Forbidden);
    }

    #[test]
    fn scope_mismatch_blocks_invocation_despite_permission() {
        let bound = bound();
        let foreign = CommandEventScope {
            company_id: CompanyId::new("company-2").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
        };
        let error = require_bound_invocable(
            &bound,
            "record-1",
            &actor(),
            &foreign,
            &installed(),
            &granted(),
            None,
            &input(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn compile_through_port_rejects_stale_binding() {
        let binding = ActionBinding {
            node_id: "t",
            owner: "expense",
            action: "submit",
            schema_version: 99,
            fields: &["amount"],
        };
        let error = compile_graph_actions(&document(), &[binding], &catalogue()).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
    }

    #[test]
    fn owner_catalogue_exposed_with_settle_write_gate() {
        assert_eq!(JOURNAL_POST_OPERATION, "finance.journal.post");
        assert_eq!(INVOICE_POST_OPERATION, "finance.invoice.post");
        assert_eq!(INVOICE_SETTLE_OPERATION, "commerce.invoice.settle");
        assert_eq!(owner_actions().unwrap().len(), 3);
        assert!(journal_post_action().is_ok());
        assert!(invoice_post_action().is_ok());
        assert!(invoice_settle_action().is_ok());
        let exposed = owner_catalogue().unwrap();
        assert_eq!(exposed.actions().len(), 3);
        let settle = exposed.get(FlowKind::Invoice, "settle").unwrap();
        assert_eq!(settle.permissions(), ["finance.write"]);
        assert!(!settle.requires_separate_approver());
        let installed = installed_owner_actions(&exposed);
        assert!(installed.contains(FlowKind::Invoice, "settle"));
        let binding = OwnerActionBinding {
            node_id: "t",
            operation: INVOICE_SETTLE_OPERATION,
            record_id: "invoice-1",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion", "date", "amount", "reference"],
        };
        let compiled = compile_owner_actions(&document(), &[binding], &exposed).unwrap();
        let bound = compiled.get("t").unwrap().clone();
        assert_eq!(bound.action(), "settle");
        let input = vec![
            ("expectedVersion".to_owned(), ConditionValue::Integer(3)),
            (
                "date".to_owned(),
                ConditionValue::Text("2026-12-21".to_owned()),
            ),
            (
                "amount".to_owned(),
                ConditionValue::Text("100.00".to_owned()),
            ),
            (
                "reference".to_owned(),
                ConditionValue::Text("ref-1".to_owned()),
            ),
        ];
        assert!(
            require_owner_action_invocable(
                &bound,
                "invoice-1",
                &actor(),
                &scope(),
                &installed,
                &["finance.write".to_owned()],
                Some("requester-1"),
                &input,
            )
            .is_ok()
        );
        let error = require_owner_action_invocable(
            &bound,
            "invoice-1",
            &actor(),
            &scope(),
            &installed,
            &[],
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        assert_eq!(error.business().kind, FailureKind::Forbidden);
        let owner_error: OwnerActionError = error;
        assert_eq!(owner_error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
    }
}
