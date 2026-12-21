use crate::application::supplementary_menu::{MenuGenerationFunding, MenuGenerationPorts};
use crate::domain::quota::FundingSource;
use crate::domain::schema_projection::{FieldAccess, ProjectedSchema, project_schema};
use crate::domain::supplementary_menu::{ApprovedFields, MenuDefinition, MenuDefinitionState};
use crate::domain::synthetic_rows::{SyntheticRow, synthetic_rows};
use crate::domain::transport::{AiGatewayScope, AiMessage, loopback_base_url};
use crate::domain::workspace_document::{DocumentNode, NodePropValue, WorkspaceDocument};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;

pub const WORKSPACE_GENERATION_FEATURE: &str = "workspace-generation";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDraftProvenance {
    pub snapshot_id: String,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub feature: String,
    pub connection_id: Option<String>,
    pub revision: i64,
    pub settings_version: i64,
    pub source_version: i64,
    pub menu_version: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDraftRecord {
    pub definition: WorkspaceDocument,
    pub provenance: WorkspaceDraftProvenance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGenerationInput {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub request_id: String,
    pub source_menu: MenuDefinition,
    pub source_document: WorkspaceDocument,
    pub field_access: BTreeMap<String, FieldAccess>,
    pub money_read: bool,
    pub approved_extension_fields: BTreeSet<String>,
    pub instruction: String,
    pub synthetic_row_count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceGenerationRecord {
    pub draft: WorkspaceDraftRecord,
    pub funding: MenuGenerationFunding,
    pub provider: String,
    pub model: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

pub trait WorkspaceGenerationStore: Send {
    type Error: From<BusinessError> + Send;

    fn save_workspace_draft(
        &mut self,
        draft: &WorkspaceDraftRecord,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

fn generation_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("WORKSPACE_GENERATION_INVALID", message)
}

fn snapshot_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_SNAPSHOT_CHANGED",
        "The AI provider selection changed while the draft was being generated. Review the provider and generate again.",
    )
}

fn identity_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_IDENTITY_MISMATCH",
        "The generated draft does not match the requested supplementary workspace.",
    )
}

fn version_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_GENERATION_VERSION_MISMATCH",
        "The generated draft does not match the requested supplementary workspace version.",
    )
}

fn not_draft() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_GENERATION_NOT_DRAFT",
        "A generated supplementary workspace draft must remain in draft state.",
    )
}

fn unprojected_field() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_GENERATION_UNPROJECTED_FIELD",
        "The generated draft references a field outside the permitted projected schema.",
    )
}

fn funding_source(funding: MenuGenerationFunding) -> Option<FundingSource> {
    match funding {
        MenuGenerationFunding::Erpx => Some(FundingSource::Erpx),
        MenuGenerationFunding::Byok => Some(FundingSource::Byok),
        MenuGenerationFunding::Local => Some(FundingSource::Local),
        MenuGenerationFunding::Simulation => None,
    }
}

const WORKSPACE_GENERATION_SYSTEM_PROMPT: &str = "You are ERPX's supplementary-workspace designer. Return only a valid JSON object, without Markdown fences, describing one declarative supplementary workspace document with id, companyId, title, version, state, menuId, and pages[].id, pages[].title, pages[].route, and pages[].children nodes using only approved section, text, menu_field_value, menu_field_list, menu_link, and menu_status components bound only to fields present in the projected schema. Use only extension routes and field bindings present in the projected schema. Never reference a Core screen, command, route, or table, and never include executable content. Base the draft only on the supplied projected schema and synthetic example rows, which contain no production data.";

pub fn workspace_generation_request(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Value {
    json!({
        "instruction": input.instruction,
        "workspaceId": input.source_document.id,
        "companyId": input.company_id,
        "menuId": input.source_menu.id,
        "sourceVersion": input.source_document.version,
        "menuVersion": input.source_menu.version,
        "projectedSchema": projected,
        "syntheticRows": rows,
    })
}

pub fn workspace_generation_messages(
    input: &WorkspaceGenerationInput,
    projected: &ProjectedSchema,
    rows: &[SyntheticRow],
) -> Vec<AiMessage> {
    vec![
        AiMessage::system(WORKSPACE_GENERATION_SYSTEM_PROMPT),
        AiMessage::user(workspace_generation_request(input, projected, rows).to_string()),
    ]
}

fn bound_fields(nodes: &[DocumentNode], bound: &mut BTreeSet<String>) {
    for node in nodes {
        if let Some(field) = &node.field {
            bound.insert(field.clone());
        }
        if let Some(NodePropValue::Text(field)) = node.props.get("field") {
            bound.insert(field.clone());
        }
        bound_fields(&node.children, bound);
    }
}

pub fn validate_workspace_draft(
    draft: &WorkspaceDocument,
    source_document: &WorkspaceDocument,
    source_menu: &MenuDefinition,
    approved: &ApprovedFields,
    projected: &ProjectedSchema,
) -> Result<(), BusinessError> {
    if draft.id != source_document.id
        || draft.company_id != source_document.company_id
        || draft.menu_id != source_menu.id
    {
        return Err(identity_mismatch());
    }
    if draft.version != source_document.version {
        return Err(version_mismatch());
    }
    if draft.state != MenuDefinitionState::Draft {
        return Err(not_draft());
    }
    draft.validate(source_menu, approved)?;
    let permitted: BTreeSet<&str> = projected
        .fields
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    let mut bound = BTreeSet::new();
    for page in &draft.pages {
        bound_fields(&page.children, &mut bound);
    }
    if bound
        .iter()
        .any(|field| !permitted.contains(field.as_str()))
    {
        return Err(unprojected_field());
    }
    Ok(())
}

pub async fn generate_workspace_draft<G: MenuGenerationPorts, S: WorkspaceGenerationStore>(
    generation: &mut G,
    store: &mut S,
    input: &WorkspaceGenerationInput,
) -> Result<WorkspaceGenerationRecord, S::Error> {
    let bounded = |value: &str, max: usize| {
        !value.trim().is_empty()
            && value.chars().count() <= max
            && !value.chars().any(char::is_control)
    };
    if !bounded(&input.holding_id, 180)
        || !bounded(&input.company_id, 180)
        || !bounded(&input.request_id, 180)
        || input.instruction.trim().is_empty()
        || input.instruction.chars().count() > 4000
        || input.instruction.chars().any(char::is_control)
        || input.source_menu.company_id != input.company_id
        || input.source_document.company_id != input.company_id
        || input.source_document.menu_id != input.source_menu.id
    {
        return Err(generation_invalid(
            "Provide a bounded workspace generation request for the selected Company.",
        )
        .into());
    }
    let approved = ApprovedFields::new(input.approved_extension_fields.iter().cloned());
    input
        .source_document
        .validate(&input.source_menu, &approved)?;
    let projected = project_schema(
        &input.source_menu,
        &approved,
        &input.field_access,
        input.money_read,
    )?;
    if projected.fields.is_empty() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_NO_PERMITTED_FIELDS",
            "No readable supplementary menu fields are available to base a draft on.",
        )
        .into());
    }
    let rows = synthetic_rows(&projected.fields, input.synthetic_row_count)?;
    let resolved = generation.resolve().await?;
    if resolved.snapshot.company_id != input.company_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_COMPANY_MISMATCH",
            "The selected AI provider belongs to another Company scope.",
        )
        .into());
    }
    let endpoint_mismatch = match resolved.snapshot.funding {
        MenuGenerationFunding::Local => loopback_base_url(&resolved.endpoint.base_url).is_err(),
        MenuGenerationFunding::Byok | MenuGenerationFunding::Erpx => {
            loopback_base_url(&resolved.endpoint.base_url).is_ok()
        }
        MenuGenerationFunding::Simulation => false,
    };
    if endpoint_mismatch {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKSPACE_GENERATION_ENDPOINT_MISMATCH",
            "The AI provider endpoint does not match the selected provider funding.",
        )
        .into());
    }
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let mut endpoint = resolved.endpoint.clone();
    if let Some(funding) = funding_source(resolved.snapshot.funding) {
        endpoint = endpoint.with_gateway(AiGatewayScope {
            holding_id: input.holding_id.clone(),
            company_id: input.company_id.clone(),
            branch_id: input.branch_id.clone(),
            connection_id: resolved.snapshot.connection_id.clone(),
            funding_source: funding,
            feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
            request_id: input.request_id.clone(),
            usage_id: None,
        });
    }
    let messages = workspace_generation_messages(input, &projected, &rows);
    let generated = generation.generate(&endpoint, &messages).await?;
    if !generation.snapshot_holds(&resolved.snapshot).await? {
        return Err(snapshot_changed().into());
    }
    let draft = WorkspaceDocument::parse(&generated.result)?;
    validate_workspace_draft(
        &draft,
        &input.source_document,
        &input.source_menu,
        &approved,
        &projected,
    )?;
    let provenance = WorkspaceDraftProvenance {
        snapshot_id: resolved.snapshot.snapshot_id.clone(),
        funding: resolved.snapshot.funding,
        provider: resolved.snapshot.provider.clone(),
        model: resolved.snapshot.model.clone(),
        feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
        connection_id: resolved.snapshot.connection_id.clone(),
        revision: resolved.snapshot.revision,
        settings_version: resolved.snapshot.settings_version,
        source_version: input.source_document.version,
        menu_version: input.source_menu.version,
    };
    let record = WorkspaceDraftRecord {
        definition: draft,
        provenance,
    };
    store.save_workspace_draft(&record).await?;
    Ok(WorkspaceGenerationRecord {
        funding: record.provenance.funding,
        provider: record.provenance.provider.clone(),
        model: record.provenance.model.clone(),
        input_tokens: generated.input_tokens,
        output_tokens: generated.output_tokens,
        draft: record,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::supplementary_menu::{MenuProviderSnapshot, MenuResolvedEndpoint};
    use crate::application::transport::GeneratedJson;
    use crate::domain::schema_projection::FieldAccess;
    use crate::domain::supplementary_menu::{
        MenuDefinitionState, MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use crate::domain::transport::{AiEndpoint, AiMessageContent, host_of};
    use serde_json::json;

    struct MockGeneration {
        resolved: MenuResolvedEndpoint,
        holds: Vec<bool>,
        result: Value,
        resolve_calls: usize,
        endpoints: Vec<AiEndpoint>,
        messages: Vec<Vec<AiMessage>>,
    }

    impl MenuGenerationPorts for MockGeneration {
        async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
            self.resolve_calls += 1;
            Ok(self.resolved.clone())
        }

        async fn snapshot_holds(
            &mut self,
            _snapshot: &MenuProviderSnapshot,
        ) -> Result<bool, BusinessError> {
            if self.holds.is_empty() {
                Ok(true)
            } else {
                Ok(self.holds.remove(0))
            }
        }

        async fn generate(
            &mut self,
            endpoint: &AiEndpoint,
            messages: &[AiMessage],
        ) -> Result<GeneratedJson, BusinessError> {
            self.endpoints.push(endpoint.clone());
            self.messages.push(messages.to_vec());
            Ok(GeneratedJson {
                result: self.result.clone(),
                input_tokens: 11,
                output_tokens: 7,
            })
        }
    }

    #[derive(Default)]
    struct MockStore {
        saved: Vec<WorkspaceDraftRecord>,
    }

    impl WorkspaceGenerationStore for MockStore {
        type Error = BusinessError;

        async fn save_workspace_draft(
            &mut self,
            draft: &WorkspaceDraftRecord,
        ) -> Result<(), BusinessError> {
            self.saved.push(draft.clone());
            Ok(())
        }
    }

    fn menu() -> MenuDefinition {
        let field =
            |name: &str, label: &str, kind: MenuFieldKind, extension_field: &str| -> MenuField {
                MenuField {
                    name: name.to_owned(),
                    label: label.to_owned(),
                    kind,
                    required: false,
                    validation: None,
                    default: None,
                    audience: Vec::new(),
                    read_audience: Vec::new(),
                    export_audience: Vec::new(),
                    extension_field: extension_field.to_owned(),
                }
            };
        let mut note = field("note", "Note", MenuFieldKind::Text, "shift.note");
        note.default = Some(json!("PRODUCTION-SECRET-918273"));
        note.audience = vec!["managers".to_owned()];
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
                note,
                field(
                    "secret_note",
                    "Locked Secret Label",
                    MenuFieldKind::Text,
                    "shift.secret",
                ),
                field("hours", "Hours", MenuFieldKind::Number, "shift.hours"),
                field(
                    "amount",
                    "Amount Label",
                    MenuFieldKind::Money,
                    "shift.amount",
                ),
            ],
        }
    }

    fn draft_value(field: &str, label: &str) -> Value {
        json!({
            "id": "workspace-shift",
            "companyId": "company",
            "title": "Shift workspace",
            "version": 2,
            "state": "draft",
            "menuId": "menu-shift-record",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift-record",
                "children": [{
                    "id": "node-main",
                    "component": "section",
                    "children": [{
                        "id": "node-bound",
                        "component": "menu_field_value",
                        "field": field,
                        "label": label,
                        "props": {"field": field, "label": label, "show_empty": false}
                    }]
                }]
            }]
        })
    }

    fn access(name: &str, locked: bool, readable: bool) -> (String, FieldAccess) {
        (name.to_owned(), FieldAccess { locked, readable })
    }

    fn input() -> WorkspaceGenerationInput {
        WorkspaceGenerationInput {
            holding_id: "holding".to_owned(),
            company_id: "company".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            request_id: "req-1".to_owned(),
            source_menu: menu(),
            source_document: WorkspaceDocument::parse(&draft_value("note", "Note")).unwrap(),
            field_access: BTreeMap::from([
                access("note", false, true),
                access("secret_note", true, true),
                access("hours", false, true),
                access("amount", false, true),
            ]),
            money_read: false,
            approved_extension_fields: [
                "shift.note",
                "shift.secret",
                "shift.hours",
                "shift.amount",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect(),
            instruction: "Add a compact hours summary section.".to_owned(),
            synthetic_row_count: 2,
        }
    }

    fn resolved(
        funding: MenuGenerationFunding,
        base_url: &str,
        company_id: &str,
    ) -> MenuResolvedEndpoint {
        let connection_id = match funding {
            MenuGenerationFunding::Simulation => None,
            MenuGenerationFunding::Local => None,
            MenuGenerationFunding::Erpx | MenuGenerationFunding::Byok => Some("conn-1".to_owned()),
        };
        let mut endpoint = AiEndpoint::new(base_url, "fixture-model");
        endpoint.api_key = Some("sk-test-secret".to_owned());
        MenuResolvedEndpoint {
            snapshot: MenuProviderSnapshot {
                snapshot_id: "conn:conn-1:r3:s5".to_owned(),
                company_id: company_id.to_owned(),
                funding,
                provider: host_of(base_url).to_owned(),
                model: "fixture-model".to_owned(),
                connection_id,
                revision: 3,
                settings_version: 5,
                deployment_digest: None,
            },
            endpoint,
        }
    }

    fn generation(funding: MenuGenerationFunding, base_url: &str, result: Value) -> MockGeneration {
        MockGeneration {
            resolved: resolved(funding, base_url, "company"),
            holds: Vec::new(),
            result,
            resolve_calls: 0,
            endpoints: Vec::new(),
            messages: Vec::new(),
        }
    }

    fn text(message: &AiMessage) -> &str {
        match &message.content {
            AiMessageContent::Text(text) => text,
            AiMessageContent::Parts(_) => "",
        }
    }

    fn user_payload(messages: &[AiMessage]) -> Value {
        serde_json::from_str(text(&messages[1])).unwrap()
    }

    #[tokio::test]
    async fn erpx_draft_sends_only_projected_schema_and_synthetic_rows() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("hours", "Hours"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .expect("workspace draft");
        assert_eq!(record.draft.definition.id, "workspace-shift");
        assert_eq!(record.draft.definition.version, 2);
        assert_eq!(record.funding, MenuGenerationFunding::Erpx);
        assert_eq!(record.provider, "api.example.com");
        assert_eq!(record.model, "fixture-model");
        assert_eq!(record.input_tokens, 11);
        assert_eq!(record.output_tokens, 7);
        assert_eq!(
            record.draft.provenance.feature,
            WORKSPACE_GENERATION_FEATURE
        );
        assert_eq!(record.draft.provenance.source_version, 2);
        assert_eq!(record.draft.provenance.menu_version, 1);
        assert_eq!(
            record.draft.provenance.connection_id.as_deref(),
            Some("conn-1")
        );
        assert_eq!(store.saved, vec![record.draft.clone()]);
        let scope = generation.endpoints[0]
            .gateway
            .as_ref()
            .expect("gateway scope");
        assert_eq!(scope.holding_id, "holding");
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(scope.connection_id.as_deref(), Some("conn-1"));
        assert_eq!(scope.funding_source, FundingSource::Erpx);
        assert_eq!(scope.feature, WORKSPACE_GENERATION_FEATURE);
        assert_eq!(scope.request_id, "req-1");
        let messages = &generation.messages[0];
        assert_eq!(messages.len(), 2);
        let payload = user_payload(messages);
        let mut keys: Vec<&str> = payload
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "companyId",
                "instruction",
                "menuId",
                "menuVersion",
                "projectedSchema",
                "sourceVersion",
                "syntheticRows",
                "workspaceId",
            ]
        );
        assert_eq!(payload["workspaceId"], json!("workspace-shift"));
        assert_eq!(payload["menuId"], json!("menu-shift-record"));
        assert_eq!(payload["sourceVersion"], json!(2));
        assert_eq!(payload["menuVersion"], json!(1));
        let projected: Vec<&str> = payload["projectedSchema"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap())
            .collect();
        assert_eq!(projected, ["note", "hours"]);
        let rows = payload["syntheticRows"].as_array().unwrap();
        assert_eq!(rows.len(), 2);
        for (index, row) in rows.iter().enumerate() {
            assert_eq!(row["synthetic"], json!(true));
            assert_eq!(row["id"], json!(format!("synthetic-{:04}", index + 1)));
        }
        let outbound = format!("{} {}", text(&messages[0]), text(&messages[1]));
        for forbidden in [
            "PRODUCTION-SECRET-918273",
            "Locked Secret Label",
            "secret_note",
            "shift.secret",
            "Amount Label",
            "shift.amount",
            "managers",
            "sk-test-secret",
        ] {
            assert!(!outbound.contains(forbidden), "{forbidden} in {outbound}");
        }
    }

    #[tokio::test]
    async fn byok_and_local_funding_attach_their_gateway_scope() {
        let mut byok = generation(
            MenuGenerationFunding::Byok,
            "https://byok.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut byok, &mut store, &input())
            .await
            .expect("byok draft");
        assert_eq!(record.funding, MenuGenerationFunding::Byok);
        assert_eq!(
            byok.endpoints[0].gateway.as_ref().unwrap().funding_source,
            FundingSource::Byok
        );
        let mut local = generation(
            MenuGenerationFunding::Local,
            "http://127.0.0.1:11434/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut local, &mut store, &input())
            .await
            .expect("local draft");
        assert_eq!(record.funding, MenuGenerationFunding::Local);
        assert_eq!(record.draft.provenance.connection_id, None);
        let scope = local.endpoints[0].gateway.as_ref().unwrap();
        assert_eq!(scope.funding_source, FundingSource::Local);
        assert_eq!(scope.connection_id, None);
    }

    #[tokio::test]
    async fn simulation_funding_skips_the_gateway_scope() {
        let mut generation = generation(
            MenuGenerationFunding::Simulation,
            "https://sim.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let record = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .expect("simulation draft");
        assert_eq!(record.funding, MenuGenerationFunding::Simulation);
        assert!(generation.endpoints[0].gateway.is_none());
        assert_eq!(store.saved.len(), 1);
    }

    #[tokio::test]
    async fn funding_endpoint_mismatch_fails_before_any_model_call() {
        for (funding, url) in [
            (MenuGenerationFunding::Local, "https://api.example.com/v1"),
            (MenuGenerationFunding::Erpx, "http://127.0.0.1:11434/v1"),
            (MenuGenerationFunding::Byok, "http://localhost:11434/v1"),
        ] {
            let mut generation = generation(funding, url, draft_value("note", "Note"));
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut generation, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, "WORKSPACE_GENERATION_ENDPOINT_MISMATCH");
            assert!(generation.messages.is_empty());
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn company_mismatch_and_snapshot_change_discard_the_draft() {
        let mut mock = MockGeneration {
            resolved: resolved(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                "other-company",
            ),
            ..generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                draft_value("note", "Note"),
            )
        };
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_COMPANY_MISMATCH");
        assert!(mock.messages.is_empty());
        assert!(store.saved.is_empty());
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        mock.holds = vec![true, false];
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut mock, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_SNAPSHOT_CHANGED");
        assert_eq!(mock.messages.len(), 1);
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn forged_identity_version_and_state_are_rejected() {
        let mut wrong_id = draft_value("note", "Note");
        wrong_id["id"] = json!("workspace-other");
        let mut wrong_version = draft_value("note", "Note");
        wrong_version["version"] = json!(3);
        let mut published = draft_value("note", "Note");
        published["state"] = json!("published");
        for (result, code) in [
            (wrong_id, "WORKSPACE_GENERATION_IDENTITY_MISMATCH"),
            (wrong_version, "WORKSPACE_GENERATION_VERSION_MISMATCH"),
            (published, "WORKSPACE_GENERATION_NOT_DRAFT"),
        ] {
            let mut generation = generation(
                MenuGenerationFunding::Erpx,
                "https://api.example.com/v1",
                result,
            );
            let mut store = MockStore::default();
            let error = generate_workspace_draft(&mut generation, &mut store, &input())
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert!(store.saved.is_empty());
        }
    }

    #[tokio::test]
    async fn unprojected_money_field_is_rejected() {
        let mut generation = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("amount", "Amount Label"),
        );
        let mut store = MockStore::default();
        let error = generate_workspace_draft(&mut generation, &mut store, &input())
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_UNPROJECTED_FIELD");
        assert!(store.saved.is_empty());
    }

    #[tokio::test]
    async fn no_permitted_fields_and_invalid_instruction_fail_before_resolve() {
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut denied = input();
        denied.field_access.clear();
        let error = generate_workspace_draft(&mut mock, &mut store, &denied)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_NO_PERMITTED_FIELDS");
        assert_eq!(mock.resolve_calls, 0);
        assert!(store.saved.is_empty());
        let mut mock = generation(
            MenuGenerationFunding::Erpx,
            "https://api.example.com/v1",
            draft_value("note", "Note"),
        );
        let mut store = MockStore::default();
        let mut invalid = input();
        invalid.instruction = "   ".to_owned();
        let error = generate_workspace_draft(&mut mock, &mut store, &invalid)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_GENERATION_INVALID");
        assert_eq!(mock.resolve_calls, 0);
        assert!(store.saved.is_empty());
    }
}
