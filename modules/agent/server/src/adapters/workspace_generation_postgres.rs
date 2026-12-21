use crate::adapters::workspace_revision_postgres::{PgWorkspaceRevision, WorkspaceRevisionRecord};
use crate::application::workspace_generation::{
    WORKSPACE_GENERATION_FEATURE, WorkspaceDraftRecord, WorkspaceGenerationStore,
};
use crate::domain::supplementary_menu::{
    ApprovedFields, MAX_APPROVED_FIELDS, MenuDefinition, MenuDefinitionState,
};
use crate::domain::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

pub type WorkspaceGenerationError = PgTransactionError<BusinessError>;

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_GENERATION_INVALID", message)
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn actor_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_ACTOR_DENIED",
        "The actor is not an active Company member with a current assignment.",
    )
}

fn require_active_actor(member: bool, assigned: bool) -> Result<(), BusinessError> {
    if member && assigned {
        Ok(())
    } else {
        Err(actor_denied())
    }
}

fn stored_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_GENERATION_STORED_INVALID",
        "The stored supplementary menu snapshot is unavailable.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xoxb-", "xoxp-", "xoxa-", "xoxr-"]
            .iter()
            .any(|prefix| lower.contains(prefix))
    {
        return true;
    }
    let mut from = 0;
    while from < lower.len() {
        let start = match (
            lower[from..].find("sk-").map(|at| from + at),
            lower[from..].find("sk_").map(|at| from + at),
        ) {
            (Some(dash), Some(under)) => dash.min(under),
            (Some(start), None) | (None, Some(start)) => start,
            (None, None) => break,
        };
        let tail = lower[start + 3..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .filter(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 16 {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("akia") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    let mut from = 0;
    while let Some(scheme) = lower[from..].find("://") {
        let start = from + scheme;
        let rest = &lower[start + 3..];
        let end = rest.find('/').unwrap_or(rest.len());
        if rest[..end].contains('@') {
            return true;
        }
        from = start + 3;
    }
    const KEYS: [&str; 20] = [
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesskey",
        "auth_token",
        "secret_key",
        "secret-key",
        "secretkey",
        "client_secret",
        "private_key",
        "privatekey",
        "token",
        "secret",
        "authorization",
        "credential",
        "credentials",
    ];
    KEYS.iter().any(|key| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let mut rest = lower[from + at + key.len()..].trim_start();
            if rest.starts_with(['"', '\'', '`']) {
                rest = rest[1..].trim_start();
            }
            if rest.starts_with('=') || rest.starts_with(':') {
                return true;
            }
            from += at + key.len();
        }
        false
    })
}

fn nodes_clean(nodes: &[DocumentNode]) -> bool {
    nodes.iter().all(|node| {
        !credential_shaped(&node.id)
            && !credential_shaped(&node.component)
            && node.field.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.label.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.text.as_deref().map_or(true, |v| !credential_shaped(v))
            && node.props.iter().all(|(key, value)| {
                !credential_shaped(key)
                    && !matches!(value, NodePropValue::Text(text) if credential_shaped(text))
            })
            && nodes_clean(&node.children)
    })
}

fn safe_text(document: &WorkspaceDocument) -> bool {
    !credential_shaped(&document.title)
        && document.pages.iter().all(|page| {
            !credential_shaped(&page.id)
                && !credential_shaped(&page.title)
                && !credential_shaped(&page.route)
                && nodes_clean(&page.children)
        })
}

fn checked(
    draft: &WorkspaceDraftRecord,
    snapshot: &MenuDefinition,
) -> Result<BTreeSet<String>, BusinessError> {
    let document = &draft.definition;
    let provenance = &draft.provenance;
    if document.state != MenuDefinitionState::Draft {
        return Err(conflict(
            "WORKSPACE_GENERATION_NOT_DRAFT",
            "A generated supplementary workspace draft must remain in draft state.",
        ));
    }
    if provenance.feature != WORKSPACE_GENERATION_FEATURE
        || !bounded(&provenance.snapshot_id, 180)
        || !bounded(&provenance.provider, 180)
        || !bounded(&provenance.model, 180)
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(|connection| !bounded(connection, 180))
        || credential_shaped(&provenance.snapshot_id)
        || credential_shaped(&provenance.provider)
        || credential_shaped(&provenance.model)
        || provenance
            .connection_id
            .as_deref()
            .is_some_and(credential_shaped)
        || !(0..=MAX_SAFE).contains(&provenance.revision)
        || !(0..=MAX_SAFE).contains(&provenance.settings_version)
        || credential_shaped(&document.id)
        || credential_shaped(&document.company_id)
        || credential_shaped(&document.menu_id)
        || !safe_text(document)
    {
        return Err(invalid("Provide a valid workspace generation draft."));
    }
    if snapshot.id != document.menu_id || snapshot.company_id != document.company_id {
        return Err(conflict(
            "WORKSPACE_GENERATION_IDENTITY_MISMATCH",
            "The generated draft does not match the requested supplementary workspace.",
        ));
    }
    if provenance.source_version != document.version || provenance.menu_version != snapshot.version
    {
        return Err(conflict(
            "WORKSPACE_GENERATION_VERSION_MISMATCH",
            "The generated draft does not match the requested supplementary workspace version.",
        ));
    }
    let approved: BTreeSet<String> = snapshot
        .fields
        .iter()
        .map(|field| field.extension_field.clone())
        .collect();
    if approved.len() > MAX_APPROVED_FIELDS {
        return Err(invalid("Provide a valid workspace generation draft."));
    }
    document.validate_for_version(
        snapshot,
        &ApprovedFields::new(approved.iter().cloned()),
        document.version,
    )?;
    Ok(approved)
}

pub struct PgWorkspaceGeneration<'c> {
    connection: &'c mut PgConnection,
    actor_id: String,
}

impl<'c> PgWorkspaceGeneration<'c> {
    pub fn new(connection: &'c mut PgConnection, actor_id: impl Into<String>) -> Self {
        Self {
            connection,
            actor_id: actor_id.into(),
        }
    }

    async fn db_now(connection: &mut PgConnection) -> Result<i64, WorkspaceGenerationError> {
        let now: i64 =
            sqlx::query_scalar("SELECT floor(extract(epoch from clock_timestamp())*1000)::bigint")
                .fetch_one(&mut *connection)
                .await?;
        if !(1..=MAX_SAFE).contains(&now) {
            return Err(stored_invalid().into());
        }
        Ok(now)
    }

    async fn reload_actor(
        connection: &mut PgConnection,
        company_id: &str,
        actor_id: &str,
        now: i64,
    ) -> Result<(), WorkspaceGenerationError> {
        let member: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.iam_members m WHERE m.company_id=$1 AND m.user_id=$2 AND m.status='active')",
        )
        .bind(company_id)
        .bind(actor_id)
        .fetch_one(&mut *connection)
        .await?;
        let assigned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND public.iam_assignment_active(a.id,$3) AND public.iam_principal_active($2,$1,$3))",
        )
        .bind(company_id)
        .bind(actor_id)
        .bind(now)
        .fetch_one(&mut *connection)
        .await?;
        require_active_actor(member, assigned).map_err(WorkspaceGenerationError::from)
    }

    async fn lock_workspace(
        connection: &mut PgConnection,
        company_id: &str,
        workspace_id: &str,
    ) -> Result<(), WorkspaceGenerationError> {
        let key = format!("workspace-document:{company_id}:{workspace_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn require_transaction(
        connection: &mut PgConnection,
    ) -> Result<(), WorkspaceGenerationError> {
        if !connection.is_in_transaction() {
            return Err(PersistenceError::new("WORKSPACE_GENERATION_TRANSACTION_REQUIRED").into());
        }
        Ok(())
    }

    async fn lock_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<(), WorkspaceGenerationError> {
        let key = format!("supplementary-menu:{company_id}:{menu_id}");
        sqlx::query("SELECT pg_catalog.pg_advisory_xact_lock(pg_catalog.hashtextextended($1,0))")
            .bind(key)
            .execute(&mut *connection)
            .await?;
        Ok(())
    }

    async fn pending_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceGenerationError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_pending_review WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn published_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<Option<MenuDefinition>, WorkspaceGenerationError> {
        let row = sqlx::query(
            "SELECT definition_json FROM public.supplementary_menu_published WHERE company_id=$1 AND menu_id=$2 FOR UPDATE",
        )
        .bind(company_id)
        .bind(menu_id)
        .fetch_optional(&mut *connection)
        .await?;
        match row {
            Some(row) => {
                let value: Value = row.try_get("definition_json")?;
                MenuDefinition::parse(&value)
                    .map(Some)
                    .map_err(|_| stored_invalid().into())
            }
            None => Ok(None),
        }
    }

    async fn snapshot_menu(
        connection: &mut PgConnection,
        company_id: &str,
        menu_id: &str,
    ) -> Result<MenuDefinition, WorkspaceGenerationError> {
        Self::lock_menu(connection, company_id, menu_id).await?;
        if let Some(pending) = Self::pending_menu(connection, company_id, menu_id).await? {
            return Ok(pending);
        }
        Self::published_menu(connection, company_id, menu_id)
            .await?
            .ok_or_else(|| {
                not_found(
                    "WORKSPACE_GENERATION_MENU_NOT_FOUND",
                    "No supplementary menu exists for this workspace document.",
                )
                .into()
            })
    }
}

impl WorkspaceGenerationStore for PgWorkspaceGeneration<'_> {
    type Error = WorkspaceGenerationError;

    async fn save_workspace_draft(
        &mut self,
        draft: &WorkspaceDraftRecord,
    ) -> Result<(), WorkspaceGenerationError> {
        Self::require_transaction(&mut *self.connection).await?;
        let document = &draft.definition;
        if !bounded(&self.actor_id, 180)
            || !bounded(&document.company_id, 180)
            || !bounded(&document.id, 180)
            || !bounded(&document.menu_id, 180)
            || !(1..=MAX_SAFE).contains(&document.version)
        {
            return Err(invalid("Provide a valid workspace generation draft.").into());
        }
        let now = Self::db_now(&mut *self.connection).await?;
        Self::reload_actor(
            &mut *self.connection,
            &document.company_id,
            &self.actor_id,
            now,
        )
        .await?;
        Self::lock_workspace(&mut *self.connection, &document.company_id, &document.id).await?;
        let snapshot = Self::snapshot_menu(
            &mut *self.connection,
            &document.company_id,
            &document.menu_id,
        )
        .await?;
        let approved = checked(draft, &snapshot)?;
        PgWorkspaceRevision::new(&mut *self.connection)
            .insert_revision(
                &WorkspaceRevisionRecord {
                    document: document.clone(),
                    created_by: self.actor_id.clone(),
                    created_at: now,
                },
                &approved,
            )
            .await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::MenuGenerationFunding;
    use crate::application::workspace_generation::WorkspaceDraftProvenance;
    use crate::domain::supplementary_menu::{MenuField, MenuFieldKind, MenuStorageBinding};
    use crate::domain::workspace_document::{
        DocumentNode, NodePropValue, PageDocument, WorkspaceDocument,
    };
    use std::collections::BTreeMap;

    fn menu() -> MenuDefinition {
        let field = |name: &str, label: &str, kind: MenuFieldKind, extension: &str| MenuField {
            name: name.to_owned(),
            label: label.to_owned(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience: Vec::new(),
            export_audience: Vec::new(),
            extension_field: extension.to_owned(),
        };
        MenuDefinition {
            id: "menu-shift-record".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift record".to_owned(),
            version: 1,
            state: MenuDefinitionState::Draft,
            storage: MenuStorageBinding {
                collection: "ext_shift_records".to_owned(),
            },
            fields: vec![
                field("note", "Note", MenuFieldKind::Text, "shift.note"),
                field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
            ],
        }
    }

    fn document(field: &str, label: &str, state: MenuDefinitionState) -> WorkspaceDocument {
        WorkspaceDocument {
            id: "workspace-shift".to_owned(),
            company_id: "company".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 2,
            state,
            menu_id: "menu-shift-record".to_owned(),
            pages: vec![PageDocument {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                children: vec![DocumentNode {
                    id: "node-main".to_owned(),
                    component: "section".to_owned(),
                    field: None,
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: vec![DocumentNode {
                        id: "node-bound".to_owned(),
                        component: "menu_field_value".to_owned(),
                        field: Some(field.to_owned()),
                        label: Some(label.to_owned()),
                        text: None,
                        props: BTreeMap::from([
                            ("field".to_owned(), NodePropValue::Text(field.to_owned())),
                            ("label".to_owned(), NodePropValue::Text(label.to_owned())),
                            ("show_empty".to_owned(), NodePropValue::Boolean(false)),
                        ]),
                        children: Vec::new(),
                    }],
                }],
            }],
        }
    }

    fn draft(document: WorkspaceDocument) -> WorkspaceDraftRecord {
        WorkspaceDraftRecord {
            definition: document,
            provenance: WorkspaceDraftProvenance {
                snapshot_id: "conn:conn-1:r3:s5".to_owned(),
                funding: MenuGenerationFunding::Erpx,
                provider: "api.example.com".to_owned(),
                model: "fixture-model".to_owned(),
                feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
                connection_id: Some("conn-1".to_owned()),
                revision: 3,
                settings_version: 5,
                source_version: 2,
                menu_version: 1,
            },
        }
    }

    fn valid() -> WorkspaceDraftRecord {
        draft(document("note", "Note", MenuDefinitionState::Draft))
    }

    #[test]
    fn valid_draft_derives_approved_fields_from_the_snapshot() {
        let approved = checked(&valid(), &menu()).unwrap();
        assert_eq!(
            approved,
            BTreeSet::from(["shift.hours".to_owned(), "shift.note".to_owned()])
        );
    }

    #[test]
    fn non_draft_states_are_rejected() {
        for state in [
            MenuDefinitionState::Published,
            MenuDefinitionState::Disabled,
        ] {
            let error = checked(&draft(document("note", "Note", state)), &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_NOT_DRAFT");
        }
    }

    #[test]
    fn forged_provenance_is_rejected_without_leaking_facts() {
        let mut wrong_feature = valid();
        wrong_feature.provenance.feature = "menu-generation".to_owned();
        let mut empty_snapshot = valid();
        empty_snapshot.provenance.snapshot_id = "  ".to_owned();
        let mut negative_revision = valid();
        negative_revision.provenance.revision = -1;
        for record in [wrong_feature, empty_snapshot, negative_revision] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("shift.note"));
        }
    }

    #[test]
    fn snapshot_identity_and_version_mismatches_are_rejected() {
        let mut other_company = menu();
        other_company.company_id = "other-company".to_owned();
        let error = checked(&valid(), &other_company).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_IDENTITY_MISMATCH");
        let mut stale_source = valid();
        stale_source.provenance.source_version = 1;
        let error = checked(&stale_source, &menu()).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
        let mut moved_menu = menu();
        moved_menu.version = 2;
        let error = checked(&valid(), &moved_menu).unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_VERSION_MISMATCH");
    }

    #[test]
    fn actor_gate_rejects_inactive_or_unassigned_actors() {
        require_active_actor(true, true).unwrap();
        for (member, assigned) in [(false, true), (true, false), (false, false)] {
            let error = require_active_actor(member, assigned).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_ACTOR_DENIED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn field_outside_the_snapshot_is_rejected_without_naming_it() {
        let record = draft(document(
            "locked_note",
            "Locked Secret Label",
            MenuDefinitionState::Draft,
        ));
        let error = checked(&record, &menu()).unwrap_err();
        assert!(!error.message.contains("locked_note"));
        assert!(!format!("{error:?}").contains("Locked Secret Label"));
    }

    #[test]
    fn credential_shaped_draft_text_is_rejected_without_leaking_it() {
        let mut labelled = draft(document(
            "note",
            "api_key=sk-live-918273645abcdef",
            MenuDefinitionState::Draft,
        ));
        let mut titled = valid();
        titled.definition.title = "Bearer abcdefghij918273645".to_owned();
        let mut prop = valid();
        prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("password: hunter2value918273".to_owned()),
            );
        for record in [labelled, titled, prop] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("hunter2value918273"));
        }
    }

    #[test]
    fn credential_shaped_provenance_is_rejected_without_leaking_it() {
        let mut provider = valid();
        provider.provenance.provider =
            "https://user:hunter2value918273@example.com".to_owned();
        let mut model = valid();
        model.provenance.model = "sk-live-918273645abcdef".to_owned();
        let mut connection = valid();
        connection.provenance.connection_id = Some("ghp_918273645abcdef".to_owned());
        for record in [provider, model, connection] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
    }

    #[test]
    fn quoted_json_credential_assignments_are_rejected_without_leaking_them() {
        let json_label = draft(document(
            "note",
            "{\"api_key\":\"hunter2value918273\"}",
            MenuDefinitionState::Draft,
        ));
        let mut quoted_text = valid();
        quoted_text.definition.pages[0].children[0].children[0].text =
            Some("\"password\" = \"hunter2value918273\"".to_owned());
        let mut single_quoted_prop = valid();
        single_quoted_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("'secret_key' : 'hunter2value918273'".to_owned()),
            );
        let mut token_title = valid();
        token_title.definition.title =
            "{\"token\":\"hunter2value918273\"}".to_owned();
        for record in [json_label, quoted_text, single_quoted_prop, token_title] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!error.message.contains("918273"));
            assert!(!format!("{error:?}").contains("hunter2value918273"));
        }
        let clean = draft(document(
            "note",
            "\"Password\" reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&clean, &menu()).unwrap();
    }

    #[test]
    fn credential_detection_covers_later_matches_and_prop_keys() {
        let later_sk = draft(document(
            "note",
            "sk-short then sk-AAAAAAAAAAAAAAAA1",
            MenuDefinitionState::Draft,
        ));
        let later_akia = draft(document(
            "note",
            "akiaXY then AKIA1234567890AB",
            MenuDefinitionState::Draft,
        ));
        let later_url = draft(document(
            "note",
            "https://example.com/path https://user:latevalue918273@example.com",
            MenuDefinitionState::Draft,
        ));
        let mut prop_key = valid();
        prop_key.definition.pages[0].children[0].children[0].props.insert(
            "api_key=latevalue918273".to_owned(),
            NodePropValue::Boolean(true),
        );
        let mut prop_key_sk = valid();
        prop_key_sk.definition.pages[0].children[0].children[0].props.insert(
            "sk-short sk-AAAAAAAAAAAAAAAA1".to_owned(),
            NodePropValue::Text("Note".to_owned()),
        );
        for record in [later_sk, later_akia, later_url, prop_key, prop_key_sk] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
            assert!(!format!("{error:?}").contains("AAAAAAAAAAAAAAAA"));
        }
        assert!(!credential_shaped(
            "sk-short akiaXY https://example.com/path Password reset help"
        ));
        let clean = draft(document(
            "note",
            "sk-short akiaXY example.com/path Password reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&clean, &menu()).unwrap();
    }

    #[test]
    fn credential_shaped_identifiers_routes_and_components_are_rejected() {
        let mut document_id = valid();
        document_id.definition.id = "Bearer token918273value".to_owned();
        let mut page_id = valid();
        page_id.definition.pages[0].id = "api_key=token918273".to_owned();
        let mut route = valid();
        route.definition.pages[0].route =
            "https://user:token918273value@example.com/leak".to_owned();
        let mut node_id = valid();
        node_id.definition.pages[0].children[0].id = "Bearer token918273value".to_owned();
        let mut component = valid();
        component.definition.pages[0].children[0].component =
            "Bearer token918273value".to_owned();
        let mut field = valid();
        field.definition.pages[0].children[0].children[0].field =
            Some("api_key=token918273".to_owned());
        for record in [document_id, page_id, route, node_id, component, field] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
    }

    #[test]
    fn underscore_sk_collapsed_keys_and_tab_bearer_are_rejected() {
        let underscored_sk = draft(document(
            "note",
            "sk_live_51H7examplevalue918273",
            MenuDefinitionState::Draft,
        ));
        let mut access_key_title = valid();
        access_key_title.definition.title = "accesskey=latevalue918273".to_owned();
        let mut secret_key_prop = valid();
        secret_key_prop.definition.pages[0].children[0].children[0]
            .props
            .insert(
                "label".to_owned(),
                NodePropValue::Text("secretKey=latevalue918273".to_owned()),
            );
        let mut private_key_text = valid();
        private_key_text.definition.pages[0].children[0].children[0].text =
            Some("privateKey: latevalue918273".to_owned());
        let mut tab_bearer = valid();
        tab_bearer.definition.pages[0].children[0].children[0].text =
            Some("Bearer\tlatevalue918273".to_owned());
        for record in [
            underscored_sk,
            access_key_title,
            secret_key_prop,
            private_key_text,
            tab_bearer,
        ] {
            let error = checked(&record, &menu()).unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
            assert!(!format!("{error:?}").contains("918273"));
        }
        assert!(!credential_shaped("sk_live_short"));
        assert!(!credential_shaped("accesskey login help"));
    }

    #[test]
    fn plain_credential_words_without_values_still_pass() {
        let record = draft(document(
            "note",
            "Password reset help",
            MenuDefinitionState::Draft,
        ));
        checked(&record, &menu()).unwrap();
    }
}
