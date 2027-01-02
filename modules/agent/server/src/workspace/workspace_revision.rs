pub use crate::workspace::workspace_revision_postgres::{
    PgWorkspaceRevision, WorkspaceActivePointer, WorkspacePublishRequest, WorkspaceRevisionError,
    WorkspaceRevisionInsert, WorkspaceRevisionRecord,
};
pub use crate::workspace::workspace_document::{
    DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
};
pub use crate::workspace::workspace_impact::{
    ApprovalRoute, ApprovalRouteKind, WorkspaceChange, WorkspaceChangeKind, WorkspaceDecision,
    WorkspaceImpactAssessment, WorkspaceImpactDecision, WorkspaceImpactReason,
    WorkspaceRevisionDiff, apply_decision, assess_workspace_revision,
};
pub use crate::workspace::workspace_template::{TemplateBinding, WorkspaceTemplate};

use crate::supplementary_menu::supplementary_menu_postgres::PgSupplementaryMenu;
use crate::supplementary_menu::application_supplementary_menu::SupplementaryMenuPorts;
use crate::supplementary_menu::domain_supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState,
};
use crate::workspace::workspace_template::{
    export_template as export_domain, import_template as import_domain,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;
use std::collections::BTreeSet;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_REVISION_INPUT_INVALID", message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_REVISION_STORED_INVALID",
        "The stored workspace document revision is unavailable.",
    )
}

fn bounded(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn approved_fields(fields: &BTreeSet<String>) -> Result<ApprovedFields, WorkspaceRevisionError> {
    let approved = ApprovedFields::new(fields.iter().cloned());
    if approved.len() != fields.len() {
        return Err(invalid(
            "Provide only approved extension fields for the supplementary workspace document.",
        )
        .into());
    }
    Ok(approved)
}

fn require_menu(
    menu: &MenuDefinition,
    company_id: &str,
    menu_id: &str,
) -> Result<(), WorkspaceRevisionError> {
    if menu.company_id != company_id || menu.id != menu_id {
        return Err(not_found(
            "WORKSPACE_REVISION_MENU_NOT_FOUND",
            "No supplementary menu exists for this workspace document.",
        )
        .into());
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTemplateExportRequest {
    pub company_id: String,
    pub workspace_id: String,
    pub version: i64,
    pub approved_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTemplateImportRequest {
    pub company_id: String,
    pub menu_id: String,
    pub actor_id: String,
    pub now: i64,
    pub template: WorkspaceTemplate,
    pub binding: TemplateBinding,
    pub approved_fields: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTemplateImportOutcome {
    pub revision: WorkspaceRevisionRecord,
    pub insert: WorkspaceRevisionInsert,
}

fn export_document(
    document: &WorkspaceDocument,
    menu: &MenuDefinition,
    approved: &BTreeSet<String>,
) -> Result<WorkspaceTemplate, WorkspaceRevisionError> {
    require_menu(menu, &document.company_id, &document.menu_id)?;
    let approved = approved_fields(approved)?;
    menu.validate_approved(&approved)
        .map_err(WorkspaceRevisionError::from)?;
    export_domain(document, menu, &approved).map_err(WorkspaceRevisionError::from)
}

fn import_document(
    template: &WorkspaceTemplate,
    binding: &TemplateBinding,
    menu: &MenuDefinition,
    company_id: &str,
    approved: &BTreeSet<String>,
    actor_id: &str,
    now: i64,
) -> Result<WorkspaceRevisionRecord, WorkspaceRevisionError> {
    if !bounded(company_id) || !bounded(actor_id) || !(1..=MAX_SAFE).contains(&now) {
        return Err(invalid("Provide a bounded workspace document template import.").into());
    }
    require_menu(menu, company_id, &menu.id)?;
    let approved = approved_fields(approved)?;
    menu.validate_approved(&approved)
        .map_err(WorkspaceRevisionError::from)?;
    let document =
        import_domain(template, binding, menu, &approved).map_err(WorkspaceRevisionError::from)?;
    if document.state != MenuDefinitionState::Draft
        || document.company_id != company_id
        || document.menu_id != menu.id
    {
        return Err(stored_invalid().into());
    }
    Ok(WorkspaceRevisionRecord {
        document,
        created_by: actor_id.to_owned(),
        created_at: now,
    })
}

pub struct WorkspaceRevisionTemplates<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> WorkspaceRevisionTemplates<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn menu(
        &mut self,
        company_id: &str,
        menu_id: &str,
        published_only: bool,
    ) -> Result<MenuDefinition, WorkspaceRevisionError> {
        if !published_only {
            let pending = {
                let mut menus = PgSupplementaryMenu::new(&mut *self.connection);
                menus.pending_review(menu_id, company_id).await?
            };
            if let Some((menu, _gate)) = pending {
                require_menu(&menu, company_id, menu_id)?;
                return Ok(menu);
            }
        }
        let menu = {
            let mut menus = PgSupplementaryMenu::new(&mut *self.connection);
            menus.published(menu_id, company_id).await?
        };
        let menu = menu.ok_or_else(|| {
            not_found(
                "WORKSPACE_REVISION_MENU_NOT_FOUND",
                "No supplementary menu exists for this workspace document.",
            )
        })?;
        require_menu(&menu, company_id, menu_id)?;
        Ok(menu)
    }

    pub async fn export_template(
        &mut self,
        request: &WorkspaceTemplateExportRequest,
    ) -> Result<WorkspaceTemplate, WorkspaceRevisionError> {
        if !bounded(&request.company_id)
            || !bounded(&request.workspace_id)
            || !(1..=MAX_SAFE).contains(&request.version)
            || request.approved_fields.len() > MAX_APPROVED_FIELDS
        {
            return Err(invalid("Provide a bounded workspace document template export.").into());
        }
        let record = {
            let mut revisions = PgWorkspaceRevision::new(&mut *self.connection);
            revisions
                .revision(&request.company_id, &request.workspace_id, request.version)
                .await?
        };
        let Some(record) = record else {
            return Err(not_found(
                "WORKSPACE_REVISION_NOT_FOUND",
                "The workspace document revision does not exist in this scope.",
            )
            .into());
        };
        let menu = self
            .menu(
                &request.company_id,
                &record.document.menu_id,
                record.document.state == MenuDefinitionState::Published,
            )
            .await?;
        export_document(&record.document, &menu, &request.approved_fields)
    }

    pub async fn import_template(
        &mut self,
        request: &WorkspaceTemplateImportRequest,
    ) -> Result<WorkspaceTemplateImportOutcome, WorkspaceRevisionError> {
        if !bounded(&request.company_id)
            || !bounded(&request.menu_id)
            || !bounded(&request.actor_id)
            || !(1..=MAX_SAFE).contains(&request.now)
            || request.approved_fields.len() > MAX_APPROVED_FIELDS
        {
            return Err(invalid("Provide a bounded workspace document template import.").into());
        }
        let menu = self.menu(&request.company_id, &request.menu_id, false).await?;
        let record = import_document(
            &request.template,
            &request.binding,
            &menu,
            &request.company_id,
            &request.approved_fields,
            &request.actor_id,
            request.now,
        )?;
        let insert = {
            let mut revisions = PgWorkspaceRevision::new(&mut *self.connection);
            revisions.insert_revision(&record, &request.approved_fields).await?
        };
        Ok(WorkspaceTemplateImportOutcome { revision: record, insert })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supplementary_menu::domain_supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use std::collections::BTreeMap;

    fn code(error: &WorkspaceRevisionError) -> String {
        match error {
            PgTransactionError::Business(error) => error.code.to_owned(),
            PgTransactionError::Persistence(error) => error.code.to_owned(),
        }
    }

    fn menu() -> MenuDefinition {
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company-a".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![MenuField {
                name: "note".to_owned(),
                label: "note".to_owned(),
                kind: MenuFieldKind::Text,
                required: false,
                validation: None,
                default: None,
                audience: Vec::new(),
                read_audience: Vec::new(),
                export_audience: Vec::new(),
                extension_field: "shift.note".to_owned(),
            }],
        }
    }

    fn approved() -> BTreeSet<String> {
        ["shift.note".to_owned()].into_iter().collect()
    }

    fn document() -> WorkspaceDocument {
        let mut leaf = DocumentNode {
            id: "node-note".to_owned(),
            component: "menu_field_value".to_owned(),
            field: Some("note".to_owned()),
            label: Some("Note".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        leaf.props
            .insert("show_empty".to_owned(), NodePropValue::Boolean(false));
        leaf.props
            .insert("label".to_owned(), NodePropValue::Text("Note".to_owned()));
        let section = DocumentNode {
            id: "node-main".to_owned(),
            component: "section".to_owned(),
            field: None,
            label: Some("Main".to_owned()),
            text: None,
            props: BTreeMap::new(),
            children: vec![leaf],
        };
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company-a".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 3,
            state: MenuDefinitionState::Published,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![section],
            }],
        }
    }

    fn binding() -> TemplateBinding {
        TemplateBinding {
            document_id: "workspace-shift".to_owned(),
            page_ids: BTreeMap::from([("page-main".to_owned(), "page-main".to_owned())]),
            node_ids: BTreeMap::from([
                ("node-main".to_owned(), "node-main".to_owned()),
                ("node-note".to_owned(), "node-note".to_owned()),
            ]),
            field_names: BTreeMap::from([("note".to_owned(), "note".to_owned())]),
            routes: BTreeMap::from([(
                "ext/shift-record".to_owned(),
                "ext/shift-record".to_owned(),
            )]),
        }
    }

    #[test]
    fn template_round_trip_imports_as_stripped_draft_record() {
        let source = document();
        let template = export_document(&source, &menu(), &approved()).unwrap();
        let encoded = serde_json::to_string(&template).unwrap();
        for carried in ["company-a", "menu-shift-record", "shift.note", "\"state\""] {
            assert!(!encoded.contains(carried), "{carried}");
        }
        let record =
            import_document(&template, &binding(), &menu(), "company-a", &approved(), "editor-1", 10)
                .unwrap();
        let mut draft = source.clone();
        draft.version = 1;
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(record.document, draft);
        assert_eq!(record.created_by, "editor-1");
        assert_eq!(record.created_at, 10);
    }

    #[test]
    fn template_export_rejects_foreign_company_menu() {
        let mut foreign = menu();
        foreign.company_id = "company-b".to_owned();
        assert_eq!(
            code(&export_document(&document(), &foreign, &approved()).unwrap_err()),
            "WORKSPACE_REVISION_MENU_NOT_FOUND"
        );
    }

    #[test]
    fn template_import_rejects_foreign_company_and_unmapped_binding() {
        let template = export_document(&document(), &menu(), &approved()).unwrap();
        assert_eq!(
            code(
                &import_document(&template, &binding(), &menu(), "company-b", &approved(), "editor-1", 10)
                    .unwrap_err(),
            ),
            "WORKSPACE_REVISION_MENU_NOT_FOUND"
        );
        let mut unmapped = binding();
        unmapped.node_ids.remove("node-note");
        assert_eq!(
            code(
                &import_document(&template, &unmapped, &menu(), "company-a", &approved(), "editor-1", 10)
                    .unwrap_err(),
            ),
            "WORKSPACE_TEMPLATE_UNMAPPED_ID"
        );
    }

    #[test]
    fn template_operations_reject_unapproved_fields() {
        let unapproved: BTreeSet<String> = BTreeSet::new();
        assert!(export_document(&document(), &menu(), &unapproved).is_err());
        let malformed: BTreeSet<String> = ["core.note".to_owned()].into_iter().collect();
        assert_eq!(
            code(&approved_fields(&malformed).unwrap_err()),
            "WORKSPACE_REVISION_INPUT_INVALID"
        );
    }
}
