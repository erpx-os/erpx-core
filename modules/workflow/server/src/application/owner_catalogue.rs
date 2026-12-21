use super::action_eligibility::{InstalledActions, require_target_eligible};
use super::commands::{CommandActor, CommandEventScope};
use crate::domain::flow_command_target::FlowCommandTarget;
use crate::domain::graph_action::{
    ActionBinding, ActionCatalogue, BoundAction, CompiledActions, FieldKind, FieldSchema,
    GraphActionError, PublishedAction, SCHEMA_VERSION, compile_actions, owner_action,
};
use crate::domain::graph_condition::ConditionValue;
use crate::domain::graph_document::GraphDocument;
use crate::domain::routing_attention::FlowKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const JOURNAL_POST_OPERATION: &str = "finance.journal.post";
pub const INVOICE_POST_OPERATION: &str = "finance.invoice.post";
pub const INVOICE_SETTLE_OPERATION: &str = "commerce.invoice.settle";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum OwnerActionError {
    Gate(GraphActionError),
    Eligibility(BusinessError),
}

impl OwnerActionError {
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

impl From<GraphActionError> for OwnerActionError {
    fn from(error: GraphActionError) -> Self {
        Self::Gate(error)
    }
}

impl From<BusinessError> for OwnerActionError {
    fn from(error: BusinessError) -> Self {
        Self::Eligibility(error)
    }
}

fn field(name: &str, kind: FieldKind, required: bool) -> Result<FieldSchema, BusinessError> {
    FieldSchema::new(name, kind, required)
}

pub fn journal_post_action() -> Result<PublishedAction, BusinessError> {
    PublishedAction::new(
        FlowKind::Journal,
        "post",
        SCHEMA_VERSION,
        vec![field("expectedVersion", FieldKind::Integer, true)?],
        vec![
            field("id", FieldKind::Text, true)?,
            field("status", FieldKind::Text, true)?,
            field("version", FieldKind::Integer, true)?,
        ],
        vec!["finance.approve".to_owned(), "finance.write".to_owned()],
        true,
    )
}

pub fn invoice_post_action() -> Result<PublishedAction, BusinessError> {
    PublishedAction::new(
        FlowKind::Invoice,
        "post",
        SCHEMA_VERSION,
        vec![
            field("periodId", FieldKind::Text, true)?,
            field("entryDate", FieldKind::Text, true)?,
            field("expectedVersion", FieldKind::Integer, false)?,
            field("fxRate", FieldKind::Text, false)?,
            field("fxGainAccountId", FieldKind::Text, false)?,
            field("fxLossAccountId", FieldKind::Text, false)?,
        ],
        vec![
            field("id", FieldKind::Text, true)?,
            field("journalId", FieldKind::Text, true)?,
            field("status", FieldKind::Text, true)?,
        ],
        vec![
            "finance.approve".to_owned(),
            "finance.read".to_owned(),
            "finance.write".to_owned(),
        ],
        true,
    )
}

pub fn invoice_settle_action() -> Result<PublishedAction, BusinessError> {
    PublishedAction::new(
        FlowKind::Invoice,
        "settle",
        SCHEMA_VERSION,
        vec![
            field("expectedVersion", FieldKind::Integer, true)?,
            field("date", FieldKind::Text, true)?,
            field("amount", FieldKind::Text, true)?,
            field("reference", FieldKind::Text, true)?,
            field("periodId", FieldKind::Text, false)?,
            field("bankAccountId", FieldKind::Text, false)?,
            field("paymentSlipId", FieldKind::Text, false)?,
        ],
        vec![
            field("id", FieldKind::Text, true)?,
            field("outstandingMinor", FieldKind::Integer, true)?,
            field("paymentId", FieldKind::Text, true)?,
        ],
        vec!["finance.write".to_owned()],
        false,
    )
}

pub fn owner_actions() -> Result<Vec<PublishedAction>, BusinessError> {
    Ok(vec![
        journal_post_action()?,
        invoice_post_action()?,
        invoice_settle_action()?,
    ])
}

pub fn owner_catalogue() -> Result<ActionCatalogue, BusinessError> {
    ActionCatalogue::new(Vec::new(), owner_actions()?)
}

pub fn installed_owner_actions(catalogue: &ActionCatalogue) -> InstalledActions {
    InstalledActions::new(
        catalogue
            .actions()
            .iter()
            .map(|action| (action.owner(), action.name().to_owned())),
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerActionBinding<'a> {
    pub node_id: &'a str,
    pub operation: &'a str,
    pub record_id: &'a str,
    pub schema_version: u32,
    pub fields: &'a [&'a str],
}

fn unknown(operation: &str) -> GraphActionError {
    GraphActionError::Unknown {
        owner: operation.to_owned(),
        action: operation
            .rsplit_once('.')
            .map_or(operation, |(_, action)| action)
            .to_owned(),
    }
}

pub fn compile_owner_actions(
    document: &GraphDocument,
    bindings: &[OwnerActionBinding<'_>],
    catalogue: &ActionCatalogue,
) -> Result<CompiledActions, GraphActionError> {
    let mut resolved: Vec<(FlowKind, String)> = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let (kind, action) = owner_action(binding.operation, binding.record_id, None)
            .ok_or_else(|| unknown(binding.operation))?;
        if !matches!(kind, FlowKind::Journal | FlowKind::Invoice) {
            return Err(GraphActionError::Unknown {
                owner: kind.as_str().to_owned(),
                action,
            });
        }
        resolved.push((kind, action));
    }
    let actions: Vec<ActionBinding<'_>> = bindings
        .iter()
        .zip(resolved.iter())
        .map(|(binding, (kind, action))| ActionBinding {
            node_id: binding.node_id,
            owner: kind.as_str(),
            action,
            schema_version: binding.schema_version,
            fields: binding.fields,
        })
        .collect();
    compile_actions(document, &actions, catalogue)
}

#[allow(clippy::too_many_arguments)]
pub fn require_owner_action_invocable(
    bound: &BoundAction,
    record_id: &str,
    actor: &CommandActor,
    scope: &CommandEventScope,
    installed: &InstalledActions,
    granted_permissions: &[String],
    requester_id: Option<&str>,
    input: &[(String, ConditionValue)],
) -> Result<(), OwnerActionError> {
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
    use crate::domain::graph_action::ActionCataloguePort;
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};

    fn node(id: &str, kind: NodeKind) -> GraphNode {
        GraphNode {
            id: id.into(),
            kind,
            label: None,
            config: None,
        }
    }

    fn edge(id: &str, from: &str, to: &str) -> GraphEdge {
        GraphEdge {
            id: id.into(),
            from: from.into(),
            to: to.into(),
            kind: EdgeKind::Next,
            label: None,
            config: None,
        }
    }

    fn document(nodes: &[&str]) -> GraphDocument {
        let mut all = vec![node("s", NodeKind::Start)];
        for id in nodes {
            all.push(node(id, NodeKind::Task));
        }
        all.push(node("e", NodeKind::End));
        let mut edges = vec![edge("e0", "s", nodes[0])];
        for pair in nodes.windows(2) {
            edges.push(edge(
                &format!("e-{}-{}", pair[0], pair[1]),
                pair[0],
                pair[1],
            ));
        }
        edges.push(edge("elast", nodes[nodes.len() - 1], "e"));
        GraphDocument::new(all, edges).unwrap()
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

    fn record(items: &[(&str, ConditionValue)]) -> Vec<(String, ConditionValue)> {
        items
            .iter()
            .map(|(name, value)| (name.to_string(), value.clone()))
            .collect()
    }

    fn journal_bound() -> BoundAction {
        let catalogue = owner_catalogue().unwrap();
        compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
            }],
            &catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone()
    }

    fn granted() -> Vec<String> {
        vec![
            "finance.approve".to_owned(),
            "finance.read".to_owned(),
            "finance.write".to_owned(),
        ]
    }

    #[test]
    fn catalogue_registers_real_journal_and_invoice_actions() {
        let catalogue = owner_catalogue().unwrap();
        assert_eq!(catalogue.version(), SCHEMA_VERSION);
        assert_eq!(catalogue.actions().len(), 3);
        let journal = catalogue.get(FlowKind::Journal, "post").unwrap();
        assert_eq!(journal.permissions(), ["finance.approve", "finance.write"]);
        assert!(journal.requires_separate_approver());
        assert_eq!(journal.input().len(), 1);
        assert_eq!(journal.input()[0].name(), "expectedVersion");
        assert_eq!(journal.input()[0].kind(), FieldKind::Integer);
        assert!(journal.input()[0].required());
        let invoice = catalogue.get(FlowKind::Invoice, "post").unwrap();
        assert_eq!(
            invoice.permissions(),
            ["finance.approve", "finance.read", "finance.write"]
        );
        assert!(invoice.requires_separate_approver());
        let settle = catalogue.get(FlowKind::Invoice, "settle").unwrap();
        assert_eq!(settle.permissions(), ["finance.write"]);
        assert!(!settle.requires_separate_approver());
        assert!(catalogue.get(FlowKind::Expense, "submit").is_none());
        let installed = installed_owner_actions(&catalogue);
        assert!(installed.contains(FlowKind::Journal, "post"));
        assert!(installed.contains(FlowKind::Invoice, "post"));
        assert!(installed.contains(FlowKind::Invoice, "settle"));
        assert!(!installed.contains(FlowKind::Expense, "submit"));
    }

    #[test]
    fn trusted_binding_resolves_real_operations_only() {
        let catalogue = owner_catalogue().unwrap();
        let compiled = compile_owner_actions(
            &document(&["j", "i", "x"]),
            &[
                OwnerActionBinding {
                    node_id: "j",
                    operation: JOURNAL_POST_OPERATION,
                    record_id: "journal-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &["expectedVersion"],
                },
                OwnerActionBinding {
                    node_id: "i",
                    operation: INVOICE_POST_OPERATION,
                    record_id: "invoice-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &["periodId", "entryDate"],
                },
                OwnerActionBinding {
                    node_id: "x",
                    operation: INVOICE_SETTLE_OPERATION,
                    record_id: "invoice-2",
                    schema_version: SCHEMA_VERSION,
                    fields: &["expectedVersion", "date", "amount", "reference"],
                },
            ],
            &catalogue,
        )
        .unwrap();
        assert_eq!(compiled.actions().len(), 3);
        assert_eq!(compiled.get("j").unwrap().owner(), FlowKind::Journal);
        assert_eq!(compiled.get("i").unwrap().action(), "post");
        assert_eq!(compiled.get("x").unwrap().action(), "settle");
        for operation in ["expense.submit", "finance.journal.reverse", "bogus.op"] {
            let error = compile_owner_actions(
                &document(&["t"]),
                &[OwnerActionBinding {
                    node_id: "t",
                    operation,
                    record_id: "record-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &[],
                }],
                &catalogue,
            )
            .unwrap_err();
            assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN", "{operation}");
        }
    }

    #[test]
    fn trusted_binding_rejects_stale_and_unknown_fields() {
        let catalogue = owner_catalogue().unwrap();
        let stale = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: 99,
                fields: &["expectedVersion"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(stale.code(), "GRAPH_ACTION_STALE");
        let unknown = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: INVOICE_POST_OPERATION,
                record_id: "invoice-1",
                schema_version: SCHEMA_VERSION,
                fields: &["periodId", "bogus"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(unknown.code(), "GRAPH_ACTION_UNKNOWN_FIELD");
    }

    #[test]
    fn invocable_preserves_eligibility_then_permission_and_separation() {
        let catalogue = owner_catalogue().unwrap();
        let installed = installed_owner_actions(&catalogue);
        let bound = journal_bound();
        let input = record(&[("expectedVersion", ConditionValue::Integer(2))]);
        assert!(
            require_owner_action_invocable(
                &bound,
                "journal-1",
                &actor(),
                &scope(),
                &installed,
                &granted(),
                Some("requester-1"),
                &input,
            )
            .is_ok()
        );
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &actor(),
            &scope(),
            &InstalledActions::default(),
            &[],
            None,
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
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
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &actor(),
            &scope(),
            &installed,
            &granted(),
            Some("user-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_SEPARATION_DENIED");
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &actor(),
            &scope(),
            &installed,
            &granted(),
            Some("requester-1"),
            &[],
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_MISSING_FIELD");
    }

    #[test]
    fn invoice_post_and_settle_invocable_inputs() {
        let catalogue = owner_catalogue().unwrap();
        let installed = installed_owner_actions(&catalogue);
        let post = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: INVOICE_POST_OPERATION,
                record_id: "invoice-1",
                schema_version: SCHEMA_VERSION,
                fields: &["periodId", "entryDate"],
            }],
            &catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let post_input = record(&[
            ("periodId", ConditionValue::Text("period-1".to_owned())),
            ("entryDate", ConditionValue::Text("2026-12-21".to_owned())),
        ]);
        assert!(
            require_owner_action_invocable(
                &post,
                "invoice-1",
                &actor(),
                &scope(),
                &installed,
                &granted(),
                Some("requester-1"),
                &post_input,
            )
            .is_ok()
        );
        let settle = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: INVOICE_SETTLE_OPERATION,
                record_id: "invoice-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion", "date", "amount", "reference"],
            }],
            &catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let settle_input = record(&[
            ("expectedVersion", ConditionValue::Integer(3)),
            ("date", ConditionValue::Text("2026-12-21".to_owned())),
            ("amount", ConditionValue::Text("100.00".to_owned())),
            ("reference", ConditionValue::Text("ref-1".to_owned())),
        ]);
        assert!(
            require_owner_action_invocable(
                &settle,
                "invoice-1",
                &actor(),
                &scope(),
                &installed,
                &["finance.write".to_owned()],
                None,
                &settle_input,
            )
            .is_ok()
        );
        assert!(catalogue.published(FlowKind::Invoice, "settle").is_some());
    }
}
