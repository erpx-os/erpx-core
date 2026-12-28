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
pub const STOCK_COUNT_SUBMIT_OPERATION: &str = "inventory.count.submit";
pub const STOCK_COUNT_APPROVE_OPERATION: &str = "inventory.count.approve";
pub const STOCK_COUNT_POST_OPERATION: &str = "inventory.count.post";
pub const STOCK_COUNT_REJECT_OPERATION: &str = "inventory.count.reject";
pub const STOCK_COUNT_CANCEL_OPERATION: &str = "inventory.count.cancel";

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
        vec![
            "finance.approve".to_owned(),
            "finance.read".to_owned(),
            "finance.write".to_owned(),
        ],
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
        vec![
            "finance.approve".to_owned(),
            "finance.read".to_owned(),
            "finance.write".to_owned(),
        ],
        true,
    )
}

fn stock_count_action(
    name: &str,
    permissions: Vec<String>,
    separate_approver: bool,
) -> Result<PublishedAction, BusinessError> {
    PublishedAction::new(
        FlowKind::StockCount,
        name,
        SCHEMA_VERSION,
        vec![
            field("expectedVersion", FieldKind::Integer, true)?,
            field("reason", FieldKind::Text, false)?,
        ],
        vec![
            field("id", FieldKind::Text, true)?,
            field("status", FieldKind::Text, true)?,
            field("version", FieldKind::Integer, true)?,
        ],
        permissions,
        separate_approver,
    )
}

pub fn stock_count_submit_action() -> Result<PublishedAction, BusinessError> {
    stock_count_action(
        "submit",
        vec!["inventory.prepare".to_owned(), "inventory.read".to_owned()],
        false,
    )
}

pub fn stock_count_approve_action() -> Result<PublishedAction, BusinessError> {
    stock_count_action(
        "approve",
        vec!["inventory.approve".to_owned(), "inventory.read".to_owned()],
        true,
    )
}

pub fn stock_count_post_action() -> Result<PublishedAction, BusinessError> {
    stock_count_action(
        "post",
        vec!["inventory.approve".to_owned(), "inventory.read".to_owned()],
        true,
    )
}

pub fn stock_count_reject_action() -> Result<PublishedAction, BusinessError> {
    stock_count_action(
        "reject",
        vec!["inventory.approve".to_owned(), "inventory.read".to_owned()],
        true,
    )
}

pub fn stock_count_cancel_action() -> Result<PublishedAction, BusinessError> {
    stock_count_action(
        "cancel",
        vec!["inventory.prepare".to_owned(), "inventory.read".to_owned()],
        false,
    )
}

pub fn owner_actions() -> Result<Vec<PublishedAction>, BusinessError> {
    Ok(vec![
        journal_post_action()?,
        invoice_post_action()?,
        invoice_settle_action()?,
        stock_count_submit_action()?,
        stock_count_approve_action()?,
        stock_count_post_action()?,
        stock_count_reject_action()?,
        stock_count_cancel_action()?,
    ])
}

pub fn owner_catalogue() -> Result<ActionCatalogue, BusinessError> {
    ActionCatalogue::new(Vec::new(), owner_actions()?)
}

pub fn owner_actions_for(
    installed: &InstalledActions,
) -> Result<Vec<PublishedAction>, BusinessError> {
    Ok(owner_actions()?
        .into_iter()
        .filter(|action| installed.contains(action.owner(), action.name()))
        .collect())
}

pub fn owner_catalogue_for(
    installed: &InstalledActions,
) -> Result<ActionCatalogue, BusinessError> {
    ActionCatalogue::new(Vec::new(), owner_actions_for(installed)?)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OwnerActionBinding<'a> {
    pub node_id: &'a str,
    pub operation: &'a str,
    pub record_id: &'a str,
    pub schema_version: u32,
    pub fields: &'a [&'a str],
    pub output_fields: &'a [&'a str],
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

fn unknown_action(kind: FlowKind, action: &str) -> GraphActionError {
    GraphActionError::Unknown {
        owner: kind.as_str().to_owned(),
        action: action.to_owned(),
    }
}

fn stale_action(kind: FlowKind, action: &str, bound: u32, published: u32) -> GraphActionError {
    GraphActionError::Stale {
        owner: kind.as_str().to_owned(),
        action: action.to_owned(),
        bound,
        published,
    }
}

fn canonical_action(kind: FlowKind, action: &str) -> Result<PublishedAction, GraphActionError> {
    let catalogue = owner_catalogue().map_err(|_| GraphActionError::Invalid)?;
    catalogue
        .get(kind, action)
        .cloned()
        .ok_or_else(|| unknown_action(kind, action))
}

fn require_published_action(
    kind: FlowKind,
    action: &str,
    supplied: &PublishedAction,
) -> Result<PublishedAction, GraphActionError> {
    let published = canonical_action(kind, action)?;
    if supplied != &published {
        return Err(stale_action(
            kind,
            action,
            supplied.schema_version(),
            published.schema_version(),
        ));
    }
    Ok(published)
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
        if !matches!(
            kind,
            FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
        ) {
            return Err(unknown_action(kind, &action));
        }
        let supplied = catalogue
            .get(kind, &action)
            .ok_or_else(|| unknown_action(kind, &action))?;
        let published = require_published_action(kind, &action, supplied)?;
        if binding.schema_version != published.schema_version() {
            return Err(stale_action(
                kind,
                &action,
                binding.schema_version,
                published.schema_version(),
            ));
        }
        for field in published.output() {
            if field.required() && !binding.output_fields.contains(&field.name()) {
                return Err(GraphActionError::MissingField(field.name().to_owned()));
            }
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
            output_fields: binding.output_fields,
        })
        .collect();
    compile_actions(document, &actions, catalogue)
}

pub fn compile_owner_actions_for_install(
    document: &GraphDocument,
    bindings: &[OwnerActionBinding<'_>],
    catalogue: &ActionCatalogue,
    installed: &InstalledActions,
) -> Result<CompiledActions, OwnerActionError> {
    for binding in bindings {
        let (kind, action) = owner_action(binding.operation, binding.record_id, None)
            .ok_or_else(|| OwnerActionError::Gate(unknown(binding.operation)))?;
        if !matches!(
            kind,
            FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
        ) {
            return Err(OwnerActionError::Gate(unknown_action(kind, &action)));
        }
        if !installed.contains(kind, &action) {
            return Err(OwnerActionError::Eligibility(BusinessError::new(
                FailureKind::Unavailable,
                "FLOW_ACTION_NOT_INSTALLED",
                "This workflow action is not installed for the target kind.",
            )));
        }
    }
    Ok(compile_owner_actions(document, bindings, catalogue)?)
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
    require_published_action(bound.owner(), bound.action(), bound.published())?;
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
                output_fields: &["id", "status", "version"],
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

    fn deployment() -> InstalledActions {
        InstalledActions::new([
            (FlowKind::Journal, "post".to_owned()),
            (FlowKind::Invoice, "post".to_owned()),
            (FlowKind::Invoice, "settle".to_owned()),
            (FlowKind::StockCount, "submit".to_owned()),
            (FlowKind::StockCount, "approve".to_owned()),
            (FlowKind::StockCount, "post".to_owned()),
            (FlowKind::StockCount, "reject".to_owned()),
            (FlowKind::StockCount, "cancel".to_owned()),
        ])
    }

    #[test]
    fn catalogue_registers_real_journal_and_invoice_actions() {
        let catalogue = owner_catalogue().unwrap();
        assert_eq!(catalogue.version(), SCHEMA_VERSION);
        assert_eq!(catalogue.actions().len(), 8);
        let journal = catalogue.get(FlowKind::Journal, "post").unwrap();
        assert_eq!(
            journal.permissions(),
            ["finance.approve", "finance.read", "finance.write"]
        );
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
        assert_eq!(
            settle.permissions(),
            ["finance.approve", "finance.read", "finance.write"]
        );
        assert!(settle.requires_separate_approver());
        let count_post = catalogue.get(FlowKind::StockCount, "post").unwrap();
        assert_eq!(
            count_post.permissions(),
            ["inventory.approve", "inventory.read"]
        );
        assert!(count_post.requires_separate_approver());
        assert_eq!(count_post.input().len(), 2);
        assert_eq!(count_post.input()[0].name(), "expectedVersion");
        assert_eq!(count_post.input()[0].kind(), FieldKind::Integer);
        assert!(count_post.input()[0].required());
        assert_eq!(count_post.input()[1].name(), "reason");
        assert_eq!(count_post.input()[1].kind(), FieldKind::Text);
        assert!(!count_post.input()[1].required());
        let count_submit = catalogue.get(FlowKind::StockCount, "submit").unwrap();
        assert_eq!(
            count_submit.permissions(),
            ["inventory.prepare", "inventory.read"]
        );
        assert!(!count_submit.requires_separate_approver());
        let count_approve = catalogue.get(FlowKind::StockCount, "approve").unwrap();
        assert_eq!(
            count_approve.permissions(),
            ["inventory.approve", "inventory.read"]
        );
        assert!(count_approve.requires_separate_approver());
        let count_reject = catalogue.get(FlowKind::StockCount, "reject").unwrap();
        assert_eq!(
            count_reject.permissions(),
            ["inventory.approve", "inventory.read"]
        );
        assert!(count_reject.requires_separate_approver());
        let count_cancel = catalogue.get(FlowKind::StockCount, "cancel").unwrap();
        assert_eq!(
            count_cancel.permissions(),
            ["inventory.prepare", "inventory.read"]
        );
        assert!(!count_cancel.requires_separate_approver());
        assert!(catalogue.get(FlowKind::Expense, "submit").is_none());
        let installed = deployment();
        assert!(installed.contains(FlowKind::Journal, "post"));
        assert!(installed.contains(FlowKind::Invoice, "post"));
        assert!(installed.contains(FlowKind::Invoice, "settle"));
        assert!(!installed.contains(FlowKind::Expense, "submit"));
        assert!(!InstalledActions::default().contains(FlowKind::Invoice, "settle"));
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
                    output_fields: &["id", "status", "version"],
                },
                OwnerActionBinding {
                    node_id: "i",
                    operation: INVOICE_POST_OPERATION,
                    record_id: "invoice-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &["periodId", "entryDate"],
                    output_fields: &["id", "journalId", "status"],
                },
                OwnerActionBinding {
                    node_id: "x",
                    operation: INVOICE_SETTLE_OPERATION,
                    record_id: "invoice-2",
                    schema_version: SCHEMA_VERSION,
                    fields: &["expectedVersion", "date", "amount", "reference"],
                    output_fields: &["id", "outstandingMinor", "paymentId"],
                },
            ],
            &catalogue,
        )
        .unwrap();
        assert_eq!(compiled.actions().len(), 3);
        assert_eq!(compiled.get("j").unwrap().owner(), FlowKind::Journal);
        assert_eq!(compiled.get("i").unwrap().action(), "post");
        assert_eq!(compiled.get("x").unwrap().action(), "settle");
        assert_eq!(
            compiled.get("j").unwrap().output_fields(),
            ["id", "status", "version"]
        );
        assert_eq!(
            compiled.get("i").unwrap().output_fields(),
            ["id", "journalId", "status"]
        );
        assert_eq!(
            compiled.get("x").unwrap().output_fields(),
            ["id", "outstandingMinor", "paymentId"]
        );
        for operation in ["expense.submit", "finance.journal.reverse", "bogus.op"] {
            let error = compile_owner_actions(
                &document(&["t"]),
                &[OwnerActionBinding {
                    node_id: "t",
                    operation,
                    record_id: "record-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &[],
                    output_fields: &["id"],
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
                output_fields: &["id", "status", "version"],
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
                output_fields: &["id", "journalId", "status"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(unknown.code(), "GRAPH_ACTION_UNKNOWN_FIELD");
    }

    #[test]
    fn owner_binding_requires_every_required_output() {
        let catalogue = owner_catalogue().unwrap();
        let missing_status = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id", "version"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(missing_status.code(), "GRAPH_ACTION_MISSING_FIELD");
        assert!(matches!(
            &missing_status,
            GraphActionError::MissingField(field) if field == "status"
        ));
        let missing_version = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id", "status"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(missing_version.code(), "GRAPH_ACTION_MISSING_FIELD");
        assert!(matches!(
            &missing_version,
            GraphActionError::MissingField(field) if field == "version"
        ));
        let missing_status_and_version = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(
            missing_status_and_version.code(),
            "GRAPH_ACTION_MISSING_FIELD"
        );
        assert!(matches!(
            &missing_status_and_version,
            GraphActionError::MissingField(field) if field == "status"
        ));
        assert!(
            compile_owner_actions(
                &document(&["t"]),
                &[OwnerActionBinding {
                    node_id: "t",
                    operation: JOURNAL_POST_OPERATION,
                    record_id: "journal-1",
                    schema_version: SCHEMA_VERSION,
                    fields: &["expectedVersion"],
                    output_fields: &["id", "status", "version"],
                }],
                &catalogue,
            )
            .is_ok()
        );
    }

    #[test]
    fn invocable_preserves_eligibility_then_permission_and_separation() {
        let installed = deployment();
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
    fn stock_count_binding_compiles_and_gate_enforces_owner_spec() {
        let catalogue = owner_catalogue().unwrap();
        let post = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: STOCK_COUNT_POST_OPERATION,
                record_id: "count-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        assert_eq!(post.owner(), FlowKind::StockCount);
        assert_eq!(post.action(), "post");
        let create = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: "inventory.count.create",
                record_id: "count-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(create.code(), "GRAPH_ACTION_UNKNOWN");
        let installed = InstalledActions::new([(FlowKind::StockCount, "post".to_owned())]);
        let input = record(&[("expectedVersion", ConditionValue::Integer(2))]);
        assert!(
            require_owner_action_invocable(
                &post,
                "count-1",
                &actor(),
                &scope(),
                &installed,
                &[
                    "inventory.approve".to_owned(),
                    "inventory.read".to_owned(),
                ],
                Some("requester-1"),
                &input,
            )
            .is_ok()
        );
        let denied = require_owner_action_invocable(
            &post,
            "count-1",
            &actor(),
            &scope(),
            &installed,
            &["inventory.read".to_owned()],
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(denied.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        let self_approved = require_owner_action_invocable(
            &post,
            "count-1",
            &actor(),
            &scope(),
            &installed,
            &[
                "inventory.approve".to_owned(),
                "inventory.read".to_owned(),
            ],
            Some("user-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(self_approved.code(), "GRAPH_ACTION_SEPARATION_DENIED");
        let submit = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: STOCK_COUNT_SUBMIT_OPERATION,
                record_id: "count-1",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let submit_installed =
            InstalledActions::new([(FlowKind::StockCount, "submit".to_owned())]);
        assert!(
            require_owner_action_invocable(
                &submit,
                "count-1",
                &actor(),
                &scope(),
                &submit_installed,
                &[
                    "inventory.prepare".to_owned(),
                    "inventory.read".to_owned(),
                ],
                None,
                &input,
            )
            .is_ok()
        );
        let post_binding = OwnerActionBinding {
            node_id: "t",
            operation: STOCK_COUNT_POST_OPERATION,
            record_id: "count-1",
            schema_version: SCHEMA_VERSION,
            fields: &["expectedVersion"],
            output_fields: &["id", "status", "version"],
        };
        let not_installed = compile_owner_actions_for_install(
            &document(&["t"]),
            &[post_binding],
            &catalogue,
            &InstalledActions::default(),
        )
        .unwrap_err();
        assert_eq!(not_installed.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(not_installed.business().kind, FailureKind::Unavailable);
        assert!(
            compile_owner_actions_for_install(
                &document(&["t"]),
                &[post_binding],
                &catalogue,
                &installed,
            )
            .is_ok()
        );
    }

    #[test]
    fn stale_catalogue_and_tenant_scope_are_rejected() {
        fn binding(schema_version: u32) -> OwnerActionBinding<'static> {
            OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }
        }
        fn forged(version: u32, permissions: &[&str], separate: bool) -> ActionCatalogue {
            ActionCatalogue::new(
                Vec::new(),
                vec![PublishedAction::new(
                    FlowKind::Journal,
                    "post",
                    version,
                    vec![field("expectedVersion", FieldKind::Integer, true).unwrap()],
                    vec![
                        field("id", FieldKind::Text, true).unwrap(),
                        field("status", FieldKind::Text, true).unwrap(),
                        field("version", FieldKind::Integer, true).unwrap(),
                    ],
                    permissions.iter().map(|permission| (*permission).to_owned()).collect(),
                    separate,
                )
                .unwrap()],
            )
            .unwrap()
        }
        for (catalogue, bound_binding) in [
            (forged(1, &["finance.write"], false), binding(1)),
            (
                forged(
                    99,
                    &["finance.approve", "finance.read", "finance.write"],
                    true,
                ),
                binding(99),
            ),
        ] {
            let error = compile_owner_actions(
                &document(&["t"]),
                &[bound_binding],
                &catalogue,
            )
            .unwrap_err();
            assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        }
        let bound = compile_actions(
            &document(&["t"]),
            &[ActionBinding {
                node_id: "t",
                owner: "journal",
                action: "post",
                schema_version: 1,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &forged(1, &["finance.write"], false),
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let input = record(&[("expectedVersion", ConditionValue::Integer(2))]);
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &actor(),
            &scope(),
            &deployment(),
            &["finance.write".to_owned()],
            Some("user-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
        let bound = journal_bound();
        let foreign = CommandEventScope {
            company_id: CompanyId::new("company-2").unwrap(),
            branch_id: CommandField::Omitted,
            department_id: CommandField::Omitted,
        };
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &actor(),
            &foreign,
            &deployment(),
            &granted(),
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_SCOPE_MISMATCH");
        assert_eq!(error.business().kind, FailureKind::Forbidden);
        let mut branch_actor = actor();
        branch_actor.assignment_scope_kind = "branch".to_owned();
        branch_actor.assignment_scope_node_id = Some("branch-2".to_owned());
        let branch_scope = CommandEventScope {
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: CommandField::Value("branch-1".to_owned()),
            department_id: CommandField::Omitted,
        };
        let error = require_owner_action_invocable(
            &bound,
            "journal-1",
            &branch_actor,
            &branch_scope,
            &deployment(),
            &granted(),
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_SCOPE_MISMATCH");
    }

    #[test]
    fn invoice_post_and_settle_invocable_inputs() {
        let catalogue = owner_catalogue().unwrap();
        let installed = deployment();
        let post = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: INVOICE_POST_OPERATION,
                record_id: "invoice-1",
                schema_version: SCHEMA_VERSION,
                fields: &["periodId", "entryDate"],
                output_fields: &["id", "journalId", "status"],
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
                output_fields: &["id", "outstandingMinor", "paymentId"],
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
                &granted(),
                Some("requester-1"),
                &settle_input,
            )
            .is_ok()
        );
        let error = require_owner_action_invocable(
            &settle,
            "invoice-1",
            &actor(),
            &scope(),
            &installed,
            &["finance.write".to_owned()],
            Some("requester-1"),
            &settle_input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_PERMISSION_DENIED");
        let error = require_owner_action_invocable(
            &settle,
            "invoice-1",
            &actor(),
            &scope(),
            &installed,
            &granted(),
            Some("user-1"),
            &settle_input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_SEPARATION_DENIED");
        let error = require_owner_action_invocable(
            &settle,
            "invoice-1",
            &actor(),
            &scope(),
            &InstalledActions::default(),
            &granted(),
            Some("requester-1"),
            &settle_input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert!(catalogue.published(FlowKind::Invoice, "settle").is_some());
    }

    #[test]
    fn wrong_version_and_unpublished_cannot_execute_after_new_publication() {
        let catalogue = owner_catalogue().unwrap();
        let pin = SCHEMA_VERSION + 1;
        let error = compile_owner_actions(
            &document(&["t"]),
            &[OwnerActionBinding {
                node_id: "t",
                operation: JOURNAL_POST_OPERATION,
                record_id: "journal-1",
                schema_version: pin,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &catalogue,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert!(matches!(
            &error,
            GraphActionError::Stale {
                owner,
                action,
                bound,
                published
            } if owner == "journal"
                && action == "post"
                && *bound == pin
                && *published == SCHEMA_VERSION
        ));
        fn old_journal(version: u32) -> ActionCatalogue {
            ActionCatalogue::new(
                Vec::new(),
                vec![PublishedAction::new(
                    FlowKind::Journal,
                    "post",
                    version,
                    vec![field("expectedVersion", FieldKind::Integer, true).unwrap()],
                    vec![
                        field("id", FieldKind::Text, true).unwrap(),
                        field("status", FieldKind::Text, true).unwrap(),
                        field("version", FieldKind::Integer, true).unwrap(),
                    ],
                    granted(),
                    true,
                )
                .unwrap()],
            )
            .unwrap()
        }
        let old_catalogue = old_journal(pin);
        let old_bound = compile_actions(
            &document(&["t"]),
            &[ActionBinding {
                node_id: "t",
                owner: "journal",
                action: "post",
                schema_version: pin,
                fields: &["expectedVersion"],
                output_fields: &["id", "status", "version"],
            }],
            &old_catalogue,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let input = record(&[("expectedVersion", ConditionValue::Integer(2))]);
        let error = require_owner_action_invocable(
            &old_bound,
            "journal-1",
            &actor(),
            &scope(),
            &deployment(),
            &granted(),
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
        assert!(matches!(
            &error,
            OwnerActionError::Gate(GraphActionError::Stale {
                owner,
                action,
                bound,
                published
            }) if owner == "journal"
                && action == "post"
                && *bound == pin
                && *published == SCHEMA_VERSION
        ));
        let old_unpublished = ActionCatalogue::new(
            Vec::new(),
            vec![PublishedAction::new(
                FlowKind::Journal,
                "reverse",
                SCHEMA_VERSION,
                vec![field("expectedVersion", FieldKind::Integer, true).unwrap()],
                vec![field("id", FieldKind::Text, true).unwrap()],
                vec!["finance.write".to_owned()],
                false,
            )
            .unwrap()],
        )
        .unwrap();
        let unpublished = compile_actions(
            &document(&["t"]),
            &[ActionBinding {
                node_id: "t",
                owner: "journal",
                action: "reverse",
                schema_version: SCHEMA_VERSION,
                fields: &["expectedVersion"],
                output_fields: &["id"],
            }],
            &old_unpublished,
        )
        .unwrap()
        .get("t")
        .unwrap()
        .clone();
        let installed = InstalledActions::new([(FlowKind::Journal, "reverse".to_owned())]);
        let error = require_owner_action_invocable(
            &unpublished,
            "journal-1",
            &actor(),
            &scope(),
            &installed,
            &granted(),
            Some("requester-1"),
            &input,
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_UNKNOWN");
        assert_eq!(error.business().kind, FailureKind::NotFound);
    }

    #[test]
    fn default_install_rejects_missing_optional_action_before_activation() {
        let catalogue = owner_catalogue().unwrap();
        assert_eq!(catalogue.version(), SCHEMA_VERSION);
        for action in catalogue.actions() {
            assert_eq!(action.schema_version(), SCHEMA_VERSION);
        }
        assert_eq!(JOURNAL_POST_OPERATION, "finance.journal.post");
        assert_eq!(INVOICE_POST_OPERATION, "finance.invoice.post");
        assert_eq!(INVOICE_SETTLE_OPERATION, "commerce.invoice.settle");
        let settle = OwnerActionBinding {
            node_id: "x",
            operation: INVOICE_SETTLE_OPERATION,
            record_id: "invoice-1",
            schema_version: SCHEMA_VERSION,
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        };
        let error = compile_owner_actions_for_install(
            &document(&["x"]),
            &[settle],
            &catalogue,
            &InstalledActions::default(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert_eq!(error.business().kind, FailureKind::Unavailable);
        let journal = OwnerActionBinding {
            node_id: "j",
            operation: JOURNAL_POST_OPERATION,
            record_id: "journal-1",
            schema_version: SCHEMA_VERSION,
            fields: &["expectedVersion"],
            output_fields: &["id", "status", "version"],
        };
        let journal_only = InstalledActions::new([(FlowKind::Journal, "post".to_owned())]);
        let error = compile_owner_actions_for_install(
            &document(&["j", "x"]),
            &[journal, settle],
            &catalogue,
            &journal_only,
        )
        .unwrap_err();
        assert_eq!(error.code(), "FLOW_ACTION_NOT_INSTALLED");
        assert!(
            compile_owner_actions_for_install(
                &document(&["j"]),
                &[journal],
                &catalogue,
                &journal_only,
            )
            .is_ok()
        );
        assert!(
            compile_owner_actions_for_install(
                &document(&["x"]),
                &[settle],
                &catalogue,
                &deployment(),
            )
            .is_ok()
        );
        let canonical = journal_post_action().unwrap();
        let forged = ActionCatalogue::new(
            Vec::new(),
            vec![PublishedAction::new(
                FlowKind::Journal,
                "post",
                SCHEMA_VERSION,
                canonical.input().to_vec(),
                canonical.output().to_vec(),
                vec!["finance.write".to_owned()],
                false,
            )
            .unwrap()],
        )
        .unwrap();
        let error = compile_owner_actions_for_install(
            &document(&["j"]),
            &[journal],
            &forged,
            &deployment(),
        )
        .unwrap_err();
        assert_eq!(error.code(), "GRAPH_ACTION_STALE");
        assert_eq!(error.business().kind, FailureKind::Conflict);
    }

    #[test]
    fn discovery_bound_to_installed_set_never_returns_withdrawn_or_uninstalled() {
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
        assert!(discovered
            .iter()
            .all(|action| action.schema_version() == SCHEMA_VERSION));
        assert!(owner_catalogue_for(&stale)
            .unwrap()
            .get(FlowKind::Journal, "reverse")
            .is_none());
        let discovered = owner_actions_for(&deployment()).unwrap();
        assert_eq!(discovered, owner_actions().unwrap());
    }
}
