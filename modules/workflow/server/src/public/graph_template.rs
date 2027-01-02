pub use crate::domain::graph_template::{
    CapabilityRemap, GraphTemplate, ImportedTemplate, MAX_BYTES, MAX_CAPABILITIES, MAX_ID_CHARS,
    MAX_NAME_CHARS, SCHEMA_VERSION, TemplateCapability,
};
use crate::application::action_eligibility::InstalledActions;
use crate::domain::graph_action::{ActionBinding, ActionCataloguePort, PublishedAction};
use crate::domain::graph_document::GraphDocument;
use crate::domain::graph_template as domain;
use crate::domain::routing_attention::FlowKind;
use crate::public::graph_action::owner_catalogue;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_INVALID",
        "Provide a valid portable graph template with versioned topology and capabilities.",
    )
}

fn stale() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_TEMPLATE_STALE_ACTION",
        "Map every template capability to the published action schema version.",
    )
}

fn not_installed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ACTION_NOT_INSTALLED",
        "This workflow action is not installed for the target kind.",
    )
}

fn require_canonical(
    owner: FlowKind,
    action: &str,
    published: &PublishedAction,
) -> Result<(), BusinessError> {
    if !matches!(
        owner,
        FlowKind::Journal | FlowKind::Invoice | FlowKind::StockCount
    ) {
        return Ok(());
    }
    let catalogue = owner_catalogue().map_err(|_| stale())?;
    let canonical = catalogue.get(owner, action).ok_or_else(stale)?;
    if published != canonical {
        return Err(stale());
    }
    Ok(())
}

pub fn export_template(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<GraphTemplate, BusinessError> {
    let template = domain::export_template(document, bindings, catalogue, id, name)?;
    for capability in template.capabilities() {
        let owner = FlowKind::parse(capability.owner()).ok_or_else(invalid)?;
        let published = catalogue
            .published(owner, capability.action())
            .ok_or_else(stale)?;
        require_canonical(owner, capability.action(), published)?;
    }
    Ok(template)
}

pub fn export_template_json(
    document: &GraphDocument,
    bindings: &[ActionBinding<'_>],
    catalogue: &dyn ActionCataloguePort,
    id: &str,
    name: &str,
) -> Result<String, BusinessError> {
    export_template(document, bindings, catalogue, id, name)?.encode()
}

pub fn import_template(
    json: &str,
    catalogue: &dyn ActionCataloguePort,
    remaps: &[CapabilityRemap],
) -> Result<ImportedTemplate, BusinessError> {
    let imported = domain::import_template(json, catalogue, remaps)?;
    for bound in imported.compiled().actions() {
        require_canonical(bound.owner(), bound.action(), bound.published())?;
    }
    Ok(imported)
}

pub fn import_template_installed(
    json: &str,
    catalogue: &dyn ActionCataloguePort,
    remaps: &[CapabilityRemap],
    installed: &InstalledActions,
) -> Result<ImportedTemplate, BusinessError> {
    let imported = import_template(json, catalogue, remaps)?;
    for bound in imported.compiled().actions() {
        if !installed.contains(bound.owner(), bound.action()) {
            return Err(not_installed());
        }
    }
    Ok(imported)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::graph_action::{
        ActionCatalogue, FieldKind, FieldSchema, PublishedAction,
    };
    use crate::domain::graph_document::{EdgeKind, GraphEdge, GraphNode, NodeKind};
    use crate::public::graph_action::invoice_settle_action;

    fn doc() -> GraphDocument {
        GraphDocument::new(
            vec![
                GraphNode {
                    id: "s".into(),
                    kind: NodeKind::Start,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "t".into(),
                    kind: NodeKind::Task,
                    label: None,
                    config: None,
                },
                GraphNode {
                    id: "e".into(),
                    kind: NodeKind::End,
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

    fn remaps(template: &GraphTemplate) -> Vec<CapabilityRemap> {
        template
            .capabilities()
            .iter()
            .map(|capability| CapabilityRemap {
                node_id: capability.node_id().to_owned(),
                to_owner: capability.owner().to_owned(),
                to_action: capability.action().to_owned(),
                to_schema_version: capability.schema_version(),
                fields: capability.fields().to_vec(),
                output_fields: capability.output_fields().to_vec(),
            })
            .collect()
    }

    fn settle_binding() -> ActionBinding<'static> {
        ActionBinding {
            node_id: "t",
            owner: "invoice",
            action: "settle",
            schema_version: invoice_settle_action().unwrap().schema_version(),
            fields: &["expectedVersion", "date", "amount", "reference"],
            output_fields: &["id", "outstandingMinor", "paymentId"],
        }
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

    fn forged() -> ActionCatalogue {
        ActionCatalogue::new(vec!["secret".to_owned()], vec![weakened_settle()]).unwrap()
    }

    fn expense_catalogue() -> ActionCatalogue {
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

    #[test]
    fn export_rejects_forged_invoice_catalogue() {
        let error = export_template(&doc(), &[settle_binding()], &forged(), "tpl1", "Settle")
            .unwrap_err();
        assert_eq!(error.code, "GRAPH_TEMPLATE_STALE_ACTION");
    }

    #[test]
    fn import_rejects_forged_invoice_claims() {
        let catalogue = forged();
        let template = crate::domain::graph_template::export_template(
            &doc(),
            &[settle_binding()],
            &catalogue,
            "tpl1",
            "Settle",
        )
        .unwrap();
        let json = template.encode().unwrap();
        let parsed = GraphTemplate::parse(&json).unwrap();
        let error = import_template(&json, &catalogue, &remaps(&parsed)).unwrap_err();
        assert_eq!(error.code, "GRAPH_TEMPLATE_STALE_ACTION");
    }

    #[test]
    fn import_installed_requires_local_install() {
        let catalogue = expense_catalogue();
        let binding = ActionBinding {
            node_id: "t",
            owner: "expense",
            action: "submit",
            schema_version: 1,
            fields: &["amount"],
            output_fields: &["receipt"],
        };
        let template = crate::domain::graph_template::export_template(
            &doc(),
            &[binding],
            &catalogue,
            "tpl1",
            "Submit",
        )
        .unwrap();
        let json = template.encode().unwrap();
        let parsed = GraphTemplate::parse(&json).unwrap();
        let remaps = remaps(&parsed);
        assert!(import_template(&json, &catalogue, &remaps).is_ok());
        let error =
            import_template_installed(&json, &catalogue, &remaps, &InstalledActions::default())
                .unwrap_err();
        assert_eq!(error.code, "FLOW_ACTION_NOT_INSTALLED");
        let installed = InstalledActions::new([(FlowKind::Expense, "submit".to_owned())]);
        assert!(import_template_installed(&json, &catalogue, &remaps, &installed).is_ok());
    }
}
