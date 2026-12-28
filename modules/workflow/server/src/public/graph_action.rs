use crate::application::action_eligibility::{InstalledActions, require_target_eligible};
use crate::application::commands::{CommandActor, CommandEventScope};
pub use crate::application::owner_catalogue::{
    INVOICE_POST_OPERATION, INVOICE_SETTLE_OPERATION, JOURNAL_POST_OPERATION,
    OwnerActionBinding, OwnerActionError, STOCK_COUNT_APPROVE_OPERATION,
    STOCK_COUNT_CANCEL_OPERATION, STOCK_COUNT_POST_OPERATION, STOCK_COUNT_REJECT_OPERATION,
    STOCK_COUNT_SUBMIT_OPERATION, compile_owner_actions, compile_owner_actions_for_install,
    invoice_post_action, invoice_settle_action, journal_post_action, owner_actions,
    owner_actions_for, owner_catalogue, owner_catalogue_for, require_owner_action_invocable,
    stock_count_approve_action, stock_count_cancel_action, stock_count_post_action,
    stock_count_reject_action, stock_count_submit_action,
};
use crate::domain::flow_command_target::FlowCommandTarget;
pub use crate::domain::graph_action::SCHEMA_VERSION as GRAPH_ACTION_SCHEMA_VERSION;
use crate::domain::graph_action::compile_actions;
pub use crate::domain::graph_action::{
    ActionBinding, ActionCatalogue, ActionCataloguePort, ActionRecord, BoundAction,
    CompiledActions, FieldKind, FieldSchema, GraphActionError, PublishedAction, owner_action,
};
use crate::domain::graph_condition::ConditionValue;
use crate::domain::graph_document::GraphDocument;
use crate::domain::routing_attention::FlowKind;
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

fn require_canonical(
    kind: FlowKind,
    action: &str,
    supplied: &PublishedAction,
) -> Result<(), GraphActionError> {
    if !matches!(
        kind,
        FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
    ) {
        return Ok(());
    }
    let catalogue = owner_catalogue().map_err(|_| GraphActionError::Invalid)?;
    let published = catalogue
        .get(kind, action)
        .ok_or_else(|| GraphActionError::Unknown {
            owner: kind.as_str().to_owned(),
            action: action.to_owned(),
        })?;
    if supplied != published {
        return Err(GraphActionError::Stale {
            owner: kind.as_str().to_owned(),
            action: action.to_owned(),
            bound: supplied.schema_version(),
            published: published.schema_version(),
        });
    }
    Ok(())
}

pub fn compile_graph_actions(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
) -> Result<CompiledActions, ActionGateError> {
    for binding in bindings {
        if let Some(kind) = FlowKind::parse(binding.owner)
            && matches!(
                kind,
                FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
            )
        {
            let supplied = catalogue.published(kind, binding.action).ok_or_else(|| {
                GraphActionError::Unknown {
                    owner: binding.owner.to_owned(),
                    action: binding.action.to_owned(),
                }
            })?;
            require_canonical(kind, binding.action, supplied)?;
        }
    }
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
    require_canonical(bound.owner(), bound.action(), bound.published())?;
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
            output_fields: &["receipt"],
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
            output_fields: &["receipt"],
        };
        let error = compile_graph_actions(&document(), &[binding], &catalogue()).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
    }

    #[test]
    fn owner_catalogue_exposed_with_settle_approve_gate() {
        assert_eq!(JOURNAL_POST_OPERATION, "finance.journal.post");
        assert_eq!(INVOICE_POST_OPERATION, "finance.invoice.post");
        assert_eq!(INVOICE_SETTLE_OPERATION, "commerce.invoice.settle");
        assert_eq!(STOCK_COUNT_POST_OPERATION, "inventory.count.post");
        assert_eq!(owner_actions().unwrap().len(), 8);
        assert!(journal_post_action().is_ok());
        assert!(invoice_post_action().is_ok());
        assert!(invoice_settle_action().is_ok());
        assert!(stock_count_post_action().is_ok());
        let exposed = owner_catalogue().unwrap();
        assert_eq!(exposed.actions().len(), 8);
        let settle = exposed.get(FlowKind::Invoice, "settle").unwrap();
        assert_eq!(
            settle.permissions(),
            ["finance.approve", "finance.read", "finance.write"]
        );
        assert!(settle.requires_separate_approver());
        let installed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        assert!(installed.contains(FlowKind::Invoice, "settle"));
        assert!(!InstalledActions::default().contains(FlowKind::Invoice, "settle"));
        let binding = OwnerActionBinding {
            node_id: "t",
            operation: INVOICE_SETTLE_OPERATION,
            record_id: "invoice-1",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        };
        let compiled = compile_owner_actions(&document(), &[binding], &exposed).unwrap();
        let bound = compiled.get("t").unwrap().clone();
        assert_eq!(bound.action(), "settle");
        assert_eq!(
            bound.output_fields(),
            ["id", "outstandingMinor", "paymentId"]
        );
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
        let full = [
            "finance.approve".to_owned(),
            "finance.read".to_owned(),
            "finance.write".to_owned(),
        ];
        assert!(
            require_owner_action_invocable(
                &bound,
                "invoice-1",
                &actor(),
                &scope(),
                &installed,
                &full,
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
            &["finance.write".to_owned()],
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        assert_eq!(error.business().kind, FailureKind::Forbidden);
        let owner_error: OwnerActionError = error;
        assert_eq!(owner_error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        let error = require_owner_action_invocable(
            &bound,
            "invoice-1",
            &actor(),
            &scope(),
            &installed,
            &full,
            Some("user-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_SEPARATION_DENIED");
        let error = require_owner_action_invocable(
            &bound,
            "invoice-1",
            &actor(),
            &scope(),
            &InstalledActions::default(),
            &full,
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
    }

    fn weakened_settle() -> PublishedAction {
        let canonical = invoice_settle_action().unwrap();
        PublishedAction::new(
            FlowKind::Invoice,
            "settle",
            canonical.schema_version(),
            canonical.input().to_vec(),
            canonical.output().to_vec(),
            vec!["finance.write".to_owned()],
            false,
        )
        .unwrap()
    }

    fn settle_binding() -> ActionBinding<'static> {
        ActionBinding {
            node_id: "t",
            owner: "invoice",
            action: "settle",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        }
    }

    fn settle_input() -> Vec<(String, ConditionValue)> {
        vec![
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
        ]
    }

    #[test]
    fn generic_compile_rejects_weakened_canonical_settle() {
        let forged = ActionCatalogue::new(vec![], vec![weakened_settle()]).unwrap();
        let error = compile_graph_actions(&document(), &[settle_binding()], &forged).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
        let canonical = owner_catalogue().unwrap();
        let compiled = compile_graph_actions(&document(), &[settle_binding()], &canonical).unwrap();
        assert_eq!(compiled.get("t").unwrap().action(), "settle");
    }

    #[test]
    fn generic_compile_rejects_unpublished_invoice_action() {
        let void = PublishedAction::new(
            FlowKind::Invoice,
            "void",
            1,
            vec![FieldSchema::new("expectedVersion", FieldKind::Integer, true).unwrap()],
            vec![FieldSchema::new("id", FieldKind::Text, true).unwrap()],
            vec!["finance.write".to_owned()],
            false,
        )
        .unwrap();
        let forged = ActionCatalogue::new(vec![], vec![void]).unwrap();
        let binding = ActionBinding {
            node_id: "t",
            owner: "invoice",
            action: "void",
            schema_version: 1,
            fields: &["expectedVersion"],
            output_fields: &["id"],
        };
        let error = compile_graph_actions(&document(), &[binding], &forged).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
        assert_eq!(error.business().kind, FailureKind::NotFound);
    }

    #[test]
    fn generic_invocation_rejects_forged_canonical_bound() {
        let forged = ActionCatalogue::new(vec![], vec![weakened_settle()]).unwrap();
        let bound =
            crate::domain::graph_action::compile_actions(&document(), &[settle_binding()], &forged)
                .unwrap()
                .get("t")
                .unwrap()
                .clone();
        let installed = InstalledActions::new([(FlowKind::Invoice, "settle".to_owned())]);
        let error = require_bound_invocable(
            &bound,
            "invoice-1",
            &actor(),
            &scope(),
            &installed,
            &["finance.write".to_owned()],
            None,
            &settle_input(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
    }

    #[test]
    fn public_owner_contract_pin_agrees_with_catalogue() {
        let catalogue = owner_catalogue().unwrap();
        assert_eq!(catalogue.version(), GRAPH_ACTION_SCHEMA_VERSION);
        assert_eq!(catalogue.actions().len(), 8);
        assert_eq!(owner_actions().unwrap().len(), 8);
        for action in catalogue.actions() {
            assert_eq!(action.schema_version(), GRAPH_ACTION_SCHEMA_VERSION);
        }
        let journal = journal_post_action().unwrap();
        let post = invoice_post_action().unwrap();
        let settle = invoice_settle_action().unwrap();
        assert_eq!(journal.schema_version(), GRAPH_ACTION_SCHEMA_VERSION);
        assert_eq!(post.schema_version(), GRAPH_ACTION_SCHEMA_VERSION);
        assert_eq!(settle.schema_version(), GRAPH_ACTION_SCHEMA_VERSION);
        assert_eq!(catalogue.get(FlowKind::Journal, "post").unwrap(), &journal);
        assert_eq!(catalogue.get(FlowKind::Invoice, "post").unwrap(), &post);
        assert_eq!(catalogue.get(FlowKind::Invoice, "settle").unwrap(), &settle);
        let count_post = stock_count_post_action().unwrap();
        assert_eq!(
            catalogue.get(FlowKind::StockCount, "post").unwrap(),
            &count_post
        );
    }

    #[test]
    fn public_consumer_rejects_mismatched_owner_version_and_unknown_action() {
        let canonical = owner_catalogue().unwrap();
        let stale_pin = ActionBinding {
            schema_version: GRAPH_ACTION_SCHEMA_VERSION + 1,
            ..settle_binding()
        };
        let error = compile_graph_actions(&document(), &[stale_pin], &canonical).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
        let base = invoice_settle_action().unwrap();
        let forged = PublishedAction::new(
            FlowKind::Invoice,
            "settle",
            GRAPH_ACTION_SCHEMA_VERSION + 1,
            base.input().to_vec(),
            base.output().to_vec(),
            base.permissions().to_vec(),
            base.requires_separate_approver(),
        )
        .unwrap();
        let forged = ActionCatalogue::new(vec![], vec![forged]).unwrap();
        let error = compile_graph_actions(&document(), &[settle_binding()], &forged).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
        let error = compile_owner_actions(
            &document(),
            &[OwnerActionBinding {
                node_id: "t",
                operation: INVOICE_SETTLE_OPERATION,
                record_id: "invoice-1",
                schema_version: GRAPH_ACTION_SCHEMA_VERSION + 1,
                fields: &["expectedVersion", "date", "amount", "reference"],
                output_fields: &["id", "outstandingMinor", "paymentId"],
            }],
            &canonical,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        let misowned = PublishedAction::new(
            FlowKind::Journal,
            "settle",
            GRAPH_ACTION_SCHEMA_VERSION,
            base.input().to_vec(),
            base.output().to_vec(),
            base.permissions().to_vec(),
            base.requires_separate_approver(),
        )
        .unwrap();
        let forged = ActionCatalogue::new(vec![], vec![misowned]).unwrap();
        let binding = ActionBinding {
            owner: "journal",
            ..settle_binding()
        };
        let error = compile_graph_actions(&document(), &[binding], &forged).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
        assert_eq!(error.business().kind, FailureKind::NotFound);
        let binding = ActionBinding {
            owner: "journal",
            ..settle_binding()
        };
        let error = compile_graph_actions(&document(), &[binding], &canonical).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
        assert_eq!(error.business().kind, FailureKind::NotFound);
        let unknown = ActionBinding {
            node_id: "t",
            owner: "invoice",
            action: "void",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion"],
            output_fields: &["id"],
        };
        let error = compile_graph_actions(&document(), &[unknown], &canonical).unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
        assert_eq!(error.business().kind, FailureKind::NotFound);
        let error = compile_owner_actions(
            &document(),
            &[OwnerActionBinding {
                node_id: "t",
                operation: "finance.invoice.void",
                record_id: "invoice-1",
                schema_version: GRAPH_ACTION_SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id"],
            }],
            &canonical,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
    }

    #[test]
    fn public_install_gate_rejects_uninstalled_settle_before_activation() {
        let catalogue = owner_catalogue().unwrap();
        let settle = OwnerActionBinding {
            node_id: "t",
            operation: INVOICE_SETTLE_OPERATION,
            record_id: "invoice-1",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        };
        let error = compile_owner_actions_for_install(
            &document(),
            &[settle],
            &catalogue,
            &InstalledActions::default(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.business().kind, FailureKind::Unavailable);
        let journal = OwnerActionBinding {
            node_id: "t",
            operation: JOURNAL_POST_OPERATION,
            record_id: "journal-1",
            schema_version: GRAPH_ACTION_SCHEMA_VERSION,
            fields: &["expectedVersion"],
            output_fields: &["id", "status", "version"],
        };
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let error = compile_owner_actions_for_install(
            &document(),
            &[journal, settle],
            &catalogue,
            &journal_only,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert!(
            compile_owner_actions_for_install(&document(), &[journal], &catalogue, &journal_only,)
                .is_ok()
        );
        let deployed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
        ]);
        assert!(
            compile_owner_actions_for_install(&document(), &[settle], &catalogue, &deployed)
                .is_ok()
        );
    }

    #[test]
    fn public_installed_discovery_never_returns_uninstalled_actions() {
        assert!(owner_actions_for(&InstalledActions::default())
            .unwrap()
            .is_empty());
        assert!(owner_catalogue_for(&InstalledActions::default()).is_err());
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let discovered = owner_actions_for(&journal_only).unwrap();
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].owner(), FlowKind::Journal);
        assert_eq!(discovered[0].name(), "post");
        let catalogue = owner_catalogue_for(&journal_only).unwrap();
        assert!(catalogue.get(FlowKind::Journal, "post").is_some());
        assert!(catalogue.get(FlowKind::Invoice, "post").is_none());
        assert!(catalogue.get(FlowKind::Invoice, "settle").is_none());
        let stale = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Journal, "reverse".to_owned()),
            (FlowKind::Invoice, "void".to_owned()),
            (FlowKind::Expense, "submit".to_owned()),
        ]);
        let discovered = owner_actions_for(&stale).unwrap();
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].name(), "post");
        assert!(
            discovered
                .iter()
                .all(|action| action.schema_version() == GRAPH_ACTION_SCHEMA_VERSION)
        );
        assert!(owner_catalogue_for(&stale)
            .unwrap()
            .get(FlowKind::Journal, "reverse")
            .is_none());
        let deployed = InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
            (FlowKind::StockCount, "submit".to_owned()),
            (FlowKind::StockCount, "approve".to_owned()),
            (FlowKind::StockCount, "post".to_owned()),
            (FlowKind::StockCount, "reject".to_owned()),
            (FlowKind::StockCount, "cancel".to_owned()),
        ]);
        assert_eq!(owner_actions_for(&deployed).unwrap(), owner_actions().unwrap());
    }
}
