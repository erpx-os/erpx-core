use crate::agent_ai_transport::AiTransport;
use crate::agent_supplementary_menu::{
    ApprovedByScope, CONTEXT_COMPANY, CONTEXT_ROLES, CONTEXT_USER, MENU_MONEY_READ_PERMISSION,
    MENU_PUBLISH_PERMISSION, approved_for, parse_roles, permission_set, sanitize, single_header,
};
use erpx_agent_server::public::credential::CredentialKeys;
use erpx_agent_server::public::guided_intake_ports::{AiProviderEnv, GuidedIntakeError};
use erpx_agent_server::public::menu_generation::{
    MenuGenerationTransport, MenuGenerationTransportFuture, PgMenuGeneration,
};
use erpx_agent_server::public::menu_generation_http::{
    MenuGenerationContext, MenuGenerationHttpBackend, MenuGenerationHttpFuture,
    MenuGenerationHttpRequest, MenuGenerationHttpTarget, generate_http,
    menu_generation_http_router,
};
use erpx_agent_server::public::supplementary_menu::{
    FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftRecord, MenuFieldKind,
    MenuGenerationRecord, MenuPublishGate, PgSupplementaryMenu, SupplementaryMenuError,
    SupplementaryMenuPorts, parse_menu_definition,
};
use erpx_agent_server::public::transport::{AiEndpoint, AiMessage, generate_provider_json};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE",
        "The native supplementary menu generation service is unavailable.",
    )
}

fn into_business(error: GuidedIntakeError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

struct MenuTransport {
    pool: DatabasePool,
}

impl MenuGenerationTransport for MenuTransport {
    fn generate<'a>(
        &'a self,
        endpoint: &'a AiEndpoint,
        messages: &'a [AiMessage],
        max_tokens: i64,
    ) -> MenuGenerationTransportFuture<'a> {
        Box::pin(async move {
            let mut transport = AiTransport::new(self.pool.clone()).map_err(|_| unavailable())?;
            generate_provider_json(&mut transport, endpoint, messages, max_tokens)
                .await
                .map_err(into_business)
        })
    }
}

fn generation_money_read(permissions: &BTreeSet<String>) -> bool {
    permissions.contains(MENU_MONEY_READ_PERMISSION)
}

const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const CONTEXT_BRANCH_ID: HeaderName = HeaderName::from_static("x-erpx-context-branch-id");

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty()
        && !value.trim().is_empty()
        && value.chars().count() <= 256
        && !value.chars().any(char::is_control)
}

fn canonical_stamp(value: &str, minimum: i64) -> Option<i64> {
    let parsed = value.parse::<i64>().ok()?;
    ((minimum..=9_007_199_254_740_991).contains(&parsed) && parsed.to_string() == value)
        .then_some(parsed)
}

#[derive(Debug)]
struct VerifiedGenerationScope {
    actor_id: String,
    company_id: String,
    branch_id: Option<String>,
}

fn verified_generation_scope(headers: &HeaderMap) -> Result<VerifiedGenerationScope, BusinessError> {
    let required = |name: HeaderName| -> Result<String, BusinessError> {
        single_header(headers, name)
            .map_err(|_| changed())?
            .filter(|value| bounded_id(value))
            .ok_or_else(changed)
    };
    let actor_id = required(CONTEXT_USER)?;
    let company_id = required(CONTEXT_COMPANY)?;
    required(CONTEXT_ASSIGNMENT)?;
    let revision = single_header(headers, CONTEXT_REVISION)
        .map_err(|_| changed())?
        .ok_or_else(changed)?;
    canonical_stamp(&revision, 0).ok_or_else(changed)?;
    let version = single_header(headers, CONTEXT_ASSIGNMENT_VERSION)
        .map_err(|_| changed())?
        .ok_or_else(changed)?;
    canonical_stamp(&version, 1).ok_or_else(changed)?;
    let branch_id = match single_header(headers, CONTEXT_BRANCH_ID).map_err(|_| changed())? {
        Some(value) if bounded_id(&value) => Some(value),
        Some(_) => return Err(changed()),
        None => None,
    };
    Ok(VerifiedGenerationScope {
        actor_id,
        company_id,
        branch_id,
    })
}

fn generation_field_access(
    source: &Value,
    approved_extension_fields: &BTreeSet<String>,
    company_id: &str,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> BTreeMap<String, FieldAccess> {
    let Ok(mut definition) = parse_menu_definition(source, approved_extension_fields) else {
        return BTreeMap::new();
    };
    if definition.company_id != company_id {
        return BTreeMap::new();
    }
    definition.materialize_audiences();
    definition
        .fields
        .iter()
        .filter(|field| field.read_permitted(roles))
        .filter(|field| field.kind != MenuFieldKind::Money || money_read)
        .map(|field| {
            (
                field.name.clone(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            )
        })
        .collect()
}

fn published_field_access(
    published: &MenuDefinition,
    source: &MenuDefinition,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> BTreeMap<String, FieldAccess> {
    let mut published = published.clone();
    published.materialize_audiences();
    source
        .fields
        .iter()
        .filter_map(|field| {
            let stored = published.fields.iter().find(|stored| {
                stored.name == field.name && stored.extension_field == field.extension_field
            })?;
            if !stored.read_permitted(roles)
                || (stored.kind == MenuFieldKind::Money && !money_read)
            {
                return None;
            }
            Some((
                field.name.clone(),
                FieldAccess {
                    locked: false,
                    readable: true,
                },
            ))
        })
        .collect()
}

fn intersect_field_access(
    client: BTreeMap<String, FieldAccess>,
    published: BTreeMap<String, FieldAccess>,
) -> BTreeMap<String, FieldAccess> {
    client
        .into_iter()
        .filter(|(name, _)| published.contains_key(name))
        .collect()
}

fn effective_field_access(
    client: BTreeMap<String, FieldAccess>,
    published: Option<BTreeMap<String, FieldAccess>>,
) -> BTreeMap<String, FieldAccess> {
    match published {
        Some(published) => intersect_field_access(client, published),
        None => client,
    }
}

struct DeferredTx {
    connection: sqlx::Transaction<'static, sqlx::Postgres>,
}

impl DeferredTx {
    async fn begin(pool: &DatabasePool) -> Result<Self, SupplementaryMenuError> {
        Ok(Self {
            connection: pool.raw().begin().await?,
        })
    }

    async fn finish<T>(
        self,
        result: Result<T, SupplementaryMenuError>,
    ) -> Result<T, SupplementaryMenuError> {
        match result {
            Ok(value) => {
                self.connection.commit().await?;
                Ok(value)
            }
            Err(error) => {
                let _ = self.connection.rollback().await;
                Err(error)
            }
        }
    }
}

pub struct DeferredPgSupplementaryMenu {
    pool: DatabasePool,
}

impl DeferredPgSupplementaryMenu {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SupplementaryMenuPorts for DeferredPgSupplementaryMenu {
    type Error = SupplementaryMenuError;

    async fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.published(menu_id, company_id).await
        };
        tx.finish(result).await
    }

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.pending_review(menu_id, company_id).await
        };
        tx.finish(result).await
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_pending_review(draft, gate).await
        };
        tx.finish(result).await
    }

    async fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_published(definition, gate).await
        };
        tx.finish(result).await
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_draft(draft).await
        };
        tx.finish(result).await
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.load_draft(menu_id, company_id).await
        };
        tx.finish(result).await
    }
}

async fn holding_id(pool: &DatabasePool) -> Result<String, BusinessError> {
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    let holding: Option<String> =
        sqlx::query_scalar("SELECT holding_id FROM beta_bootstrap WHERE singleton=1")
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    holding.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "AI_GATEWAY_SCOPE",
            "The Holding's AI billing scope is unavailable.",
        )
    })
}

pub struct MenuGenerationHttpBackendImpl {
    holdings: BTreeMap<String, DatabasePool>,
    env: AiProviderEnv,
    credential_keys: Option<CredentialKeys>,
    approved_extension_fields: ApprovedByScope,
    transport: Option<Arc<dyn MenuGenerationTransport>>,
}

impl MenuGenerationHttpBackendImpl {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        env: AiProviderEnv,
        credential_keys: Option<CredentialKeys>,
        approved_extension_fields: ApprovedByScope,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            env,
            credential_keys,
            approved_extension_fields: sanitize(approved_extension_fields),
            transport: None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with_transport(mut self, transport: Arc<dyn MenuGenerationTransport>) -> Self {
        self.transport = Some(transport);
        self
    }
}

impl MenuGenerationHttpBackend for MenuGenerationHttpBackendImpl {
    fn generate<'a>(
        &'a self,
        request: MenuGenerationHttpRequest<'a>,
    ) -> MenuGenerationHttpFuture<'a, MenuGenerationRecord> {
        Box::pin(async move {
            let verified = verified_generation_scope(request.headers)?;
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let company_id = verified.company_id.clone();
            let permissions = permission_set(request.headers)?;
            let roles = parse_roles(single_header(request.headers, CONTEXT_ROLES)?)?;
            let approved = approved_for(
                &self.approved_extension_fields,
                request.holding_slug,
                &company_id,
            );
            let money_read = generation_money_read(&permissions);
            let mut store = DeferredPgSupplementaryMenu::new(pool.clone());
            let parsed_source = parse_menu_definition(&request.input.source, &approved).ok();
            let published_access = match &parsed_source {
                Some(source) => {
                    let stored = store
                        .published(&source.id, &company_id)
                        .await
                        .map_err(into_business)?;
                    match stored {
                        Some(stored)
                            if stored.id == source.id
                                && stored.company_id == company_id
                                && stored.state == MenuDefinitionState::Published =>
                        {
                            Some(published_field_access(&stored, source, &roles, money_read))
                        }
                        Some(_) => Some(BTreeMap::new()),
                        None => None,
                    }
                }
                None => None,
            };
            let client_access = generation_field_access(
                &request.input.source,
                &approved,
                &company_id,
                &roles,
                money_read,
            );
            let field_access = effective_field_access(client_access, published_access);
            let context = MenuGenerationContext {
                actor_id: Some(verified.actor_id.clone()),
                approved_extension_fields: approved.clone(),
                company_id: company_id.clone(),
                holding_id: holding_id(&pool).await?,
                request_id: request.key.to_owned(),
                branch_id: verified.branch_id.clone(),
                has_publish_permission: permissions.contains(MENU_PUBLISH_PERMISSION),
                field_access,
                money_read,
            };
            let mut generation = PgMenuGeneration::new(
                pool.clone(),
                context.company_id.clone(),
                request.holding_slug.to_owned(),
                self.env.clone(),
                self.credential_keys.clone(),
                self.transport
                    .clone()
                    .unwrap_or_else(|| Arc::new(MenuTransport { pool: pool.clone() })),
            );
            generate_http(&mut generation, &mut store, &context, &request.input)
                .await
                .map_err(into_business)
        })
    }
}

pub fn supplementary_menu_generation_router(
    backend: Arc<dyn MenuGenerationHttpBackend>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    menu_generation_http_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| MenuGenerationHttpTarget {
                host,
                holding_slug,
                origin,
                backend: backend.clone(),
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::{
        MenuGenerationHttpBackendImpl, effective_field_access, generation_field_access,
        generation_money_read, intersect_field_access, published_field_access,
        verified_generation_scope,
    };
    use crate::agent_supplementary_menu::sanitize;
    use erpx_agent_server::public::supplementary_menu::{ApprovedFields, project_schema};
    use serde_json::{Value, json};
    use std::collections::{BTreeMap, BTreeSet};

    fn set(values: &[&str]) -> BTreeSet<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    fn approved() -> BTreeSet<String> {
        set(&["shift.note", "shift.cost", "shift.audit"])
    }

    fn source() -> Value {
        json!({
            "id": "menu-shift",
            "companyId": "co-1",
            "title": "Shift",
            "version": 1,
            "state": "draft",
            "storage": {"collection": "ext_shift"},
            "fields": [
                {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"},
                {"name": "cost", "label": "Cost", "kind": "money", "required": false, "readAudience": ["managers"], "extensionField": "shift.cost"},
                {"name": "audit", "label": "Audit", "kind": "text", "required": false, "readAudience": ["auditors"], "extensionField": "shift.audit"}
            ]
        })
    }

    #[test]
    fn field_access_grants_only_read_permitted_fields() {
        let managers =
            generation_field_access(&source(), &approved(), "co-1", &set(&["managers"]), true);
        assert_eq!(managers.keys().cloned().collect::<BTreeSet<_>>(), set(&["cost", "note"]));
        assert!(managers.values().all(|access| !access.locked && access.readable));
        let anonymous = generation_field_access(&source(), &approved(), "co-1", &BTreeSet::new(), true);
        assert_eq!(anonymous.keys().cloned().collect::<BTreeSet<_>>(), set(&["note"]));
        let auditors =
            generation_field_access(&source(), &approved(), "co-1", &set(&["auditors"]), true);
        assert_eq!(auditors.keys().cloned().collect::<BTreeSet<_>>(), set(&["audit", "note"]));
        let managers_without_money =
            generation_field_access(&source(), &approved(), "co-1", &set(&["managers"]), false);
        assert_eq!(
            managers_without_money.keys().cloned().collect::<BTreeSet<_>>(),
            set(&["note"])
        );
    }

    #[test]
    fn field_access_materializes_legacy_audience_before_filtering() {
        let mut legacy = source();
        legacy["fields"][2].as_object_mut().unwrap().remove("readAudience");
        legacy["fields"][2]["audience"] = json!(["auditors"]);
        let managers = generation_field_access(&legacy, &approved(), "co-1", &set(&["managers"]), true);
        assert_eq!(managers.keys().cloned().collect::<BTreeSet<_>>(), set(&["cost", "note"]));
        let anonymous = generation_field_access(&legacy, &approved(), "co-1", &BTreeSet::new(), true);
        assert_eq!(anonymous.keys().cloned().collect::<BTreeSet<_>>(), set(&["note"]));
        let auditors = generation_field_access(&legacy, &approved(), "co-1", &set(&["auditors"]), true);
        assert_eq!(auditors.keys().cloned().collect::<BTreeSet<_>>(), set(&["audit", "note"]));
    }

    #[test]
    fn field_access_fails_closed_for_foreign_or_invalid_source() {
        assert!(generation_field_access(&source(), &approved(), "co-2", &set(&["managers"]), true).is_empty());
        let mut executable = source();
        executable["fields"][0]["script"] = json!("alert(1)");
        assert!(generation_field_access(&executable, &approved(), "co-1", &set(&["managers"]), true).is_empty());
        assert!(generation_field_access(&source(), &BTreeSet::new(), "co-1", &set(&["managers"]), true).is_empty());
        let mut unapproved = source();
        unapproved["fields"][0]["extensionField"] = json!("shift.unknown");
        assert!(generation_field_access(&unapproved, &approved(), "co-1", &set(&["managers"]), true).is_empty());
    }

    fn scoped_headers(pairs: &[(&str, &str)]) -> erpx_platform_runtime_server::public::http_support::HeaderMap {
        use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, HeaderValue};
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn complete_scope() -> Vec<(&'static str, &'static str)> {
        vec![
            ("x-erpx-context-user", "editor-1"),
            ("x-erpx-context-company", "company"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
        ]
    }

    #[test]
    fn verified_scope_accepts_complete_stamps_with_authoritative_branch() {
        let mut pairs = complete_scope();
        pairs.push(("x-erpx-context-branch-id", "branch-9"));
        pairs.push(("x-erpx-workspace-branch", "forged-slug"));
        let scope = verified_generation_scope(&scoped_headers(&pairs)).unwrap();
        assert_eq!(scope.actor_id, "editor-1");
        assert_eq!(scope.company_id, "company");
        assert_eq!(scope.branch_id.as_deref(), Some("branch-9"));
        let without_branch = verified_generation_scope(&scoped_headers(&complete_scope())).unwrap();
        assert_eq!(without_branch.branch_id, None);
    }

    #[test]
    fn verified_scope_rejects_absent_partial_and_malformed_stamps() {
        let cases: Vec<Vec<(&str, &str)>> = vec![
            vec![],
            vec![("x-erpx-context-user", "editor-1")],
            complete_scope()
                .into_iter()
                .filter(|(name, _)| *name != "x-erpx-context-assignment")
                .collect(),
            complete_scope()
                .into_iter()
                .filter(|(name, _)| *name != "x-erpx-context-revision")
                .collect(),
            complete_scope()
                .into_iter()
                .map(|(name, value)| {
                    if name == "x-erpx-context-revision" {
                        (name, "007")
                    } else {
                        (name, value)
                    }
                })
                .collect(),
            complete_scope()
                .into_iter()
                .map(|(name, value)| {
                    if name == "x-erpx-context-assignment-version" {
                        (name, "0")
                    } else {
                        (name, value)
                    }
                })
                .collect(),
            complete_scope()
                .into_iter()
                .map(|(name, value)| {
                    if name == "x-erpx-context-company" {
                        (name, " ")
                    } else {
                        (name, value)
                    }
                })
                .collect(),
        ];
        for pairs in cases {
            let error = verified_generation_scope(&scoped_headers(&pairs)).unwrap_err();
            assert_eq!(error.code, "WORK_CONTEXT_CHANGED", "{pairs:?}");
            assert_eq!(error.kind, erpx_platform_shared_server::public::FailureKind::Conflict);
        }
        let mut duplicate = complete_scope();
        duplicate.push(("x-erpx-context-user", "editor-2"));
        assert!(verified_generation_scope(&scoped_headers(&duplicate)).is_err());
        let mut bad_branch = complete_scope();
        bad_branch.push(("x-erpx-context-branch-id", "bad\tbranch"));
        let error = verified_generation_scope(&scoped_headers(&bad_branch)).unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let mut long_branch = complete_scope();
        let long = "a".repeat(257);
        long_branch.push(("x-erpx-context-branch-id", long.as_str()));
        assert!(verified_generation_scope(&scoped_headers(&long_branch)).is_err());
    }

    #[test]
    fn money_read_requires_the_money_permission() {
        assert!(generation_money_read(&set(&["agent.menu.money.read"])));
        assert!(!generation_money_read(&set(&["agent.menu.publish"])));
        assert!(!generation_money_read(&set(&["agent.menu.money.write"])));
        assert!(!generation_money_read(&set(&["agent.menu.money.read.extra"])));
        assert!(!generation_money_read(&set(&["Agent.Menu.Money.Read"])));
        assert!(!generation_money_read(&BTreeSet::new()));
    }

    #[test]
    fn projected_schema_honours_derived_access_and_money_gate() {
        use erpx_agent_server::public::supplementary_menu::parse_menu_definition;
        let mut with_default = source();
        with_default["fields"][0]["default"] = json!("live-note-value");
        let definition = parse_menu_definition(&with_default, &approved()).unwrap();
        let access = generation_field_access(&with_default, &approved(), "co-1", &set(&["managers"]), true);
        let approved_fields = ApprovedFields::new(approved());
        let without_money = project_schema(&definition, &approved_fields, &access, false).unwrap();
        let names: Vec<_> = without_money.fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, vec!["note"]);
        let with_money = project_schema(&definition, &approved_fields, &access, true).unwrap();
        let names: Vec<_> = with_money.fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, vec!["note", "cost"]);
        let payload = serde_json::to_string(&with_money).unwrap();
        for forbidden in ["live-note-value", "audit", "shift.audit", "auditors"] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
        assert!(with_money.fields.iter().all(|field| field.default.is_none()));
    }

    #[test]
    fn published_access_ignores_client_audience_and_kind_tampering() {
        use erpx_agent_server::public::supplementary_menu::parse_menu_definition;
        let stored = parse_menu_definition(&source(), &approved()).unwrap();
        let mut tampered = source();
        tampered["fields"][1]["kind"] = json!("text");
        tampered["fields"][1]
            .as_object_mut()
            .unwrap()
            .remove("readAudience");
        tampered["fields"][2]
            .as_object_mut()
            .unwrap()
            .remove("readAudience");
        let client_source = parse_menu_definition(&tampered, &approved()).unwrap();
        let roles = set(&["managers"]);
        let client_denied = generation_field_access(&tampered, &approved(), "co-1", &roles, false);
        assert_eq!(
            client_denied.keys().cloned().collect::<BTreeSet<_>>(),
            set(&["audit", "cost", "note"])
        );
        let published_denied = published_field_access(&stored, &client_source, &roles, false);
        assert_eq!(
            intersect_field_access(client_denied, published_denied)
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            set(&["note"])
        );
        let client_money = generation_field_access(&tampered, &approved(), "co-1", &roles, true);
        let published_money = published_field_access(&stored, &client_source, &roles, true);
        assert_eq!(
            intersect_field_access(client_money, published_money)
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            set(&["cost", "note"])
        );
    }

    #[test]
    fn first_draft_without_stored_definition_uses_server_derived_access() {
        use erpx_agent_server::public::supplementary_menu::parse_menu_definition;
        let mut with_default = source();
        with_default["fields"][0]["default"] = json!("live-note-value-918273");
        let definition = parse_menu_definition(&with_default, &approved()).unwrap();
        let approved_fields = ApprovedFields::new(approved());
        let client = generation_field_access(
            &with_default,
            &approved(),
            "co-1",
            &set(&["managers"]),
            true,
        );
        let effective = effective_field_access(client, None);
        let projected = project_schema(&definition, &approved_fields, &effective, true).unwrap();
        let names: Vec<_> = projected
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "cost"]);
        let payload = serde_json::to_string(&projected).unwrap();
        for forbidden in ["live-note-value-918273", "audit", "shift.audit", "auditors"] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
        let auditors = generation_field_access(
            &with_default,
            &approved(),
            "co-1",
            &set(&["auditors"]),
            true,
        );
        let projected = project_schema(
            &definition,
            &approved_fields,
            &effective_field_access(auditors, None),
            true,
        )
        .unwrap();
        let names: Vec<_> = projected
            .fields
            .iter()
            .map(|field| field.name.as_str())
            .collect();
        assert_eq!(names, vec!["note", "audit"]);
    }

    #[test]
    fn effective_access_fails_closed_for_missing_rights_and_stored_mismatch() {
        let mut unapproved = source();
        unapproved["fields"][0]["extensionField"] = json!("shift.unknown");
        let client =
            generation_field_access(&unapproved, &approved(), "co-1", &set(&["managers"]), true);
        assert!(effective_field_access(client, None).is_empty());
        let client =
            generation_field_access(&source(), &approved(), "co-1", &set(&["managers"]), true);
        assert!(effective_field_access(client, Some(BTreeMap::new())).is_empty());
        let no_money =
            generation_field_access(&source(), &approved(), "co-1", &set(&["managers"]), false);
        assert_eq!(
            effective_field_access(no_money, None)
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            set(&["note"])
        );
        let foreign =
            generation_field_access(&source(), &approved(), "co-2", &set(&["managers"]), true);
        assert!(effective_field_access(foreign, None).is_empty());
    }

    #[test]
    fn sanitize_keeps_only_owner_registry_fields_per_scope() {
        let scoped = BTreeMap::from([
            (
                ("acme".to_owned(), "co-1".to_owned()),
                set(&["shift.note", "shift.core.note", "core_shift.note", "Bad Field"]),
            ),
            (
                ("acme".to_owned(), "co-2".to_owned()),
                set(&["shift.core.note"]),
            ),
            (("".to_owned(), "co-1".to_owned()), set(&["shift.note"])),
        ]);
        let sanitized = sanitize(scoped);
        assert_eq!(sanitized.len(), 1);
        assert_eq!(
            sanitized[&("acme".to_owned(), "co-1".to_owned())],
            set(&["shift.note"])
        );
    }

    #[test]
    fn field_access_fails_closed_for_core_extension_even_if_approved() {
        for core_field in ["shift.core.note", "core_shift.note", "shift.core", "a.core.b"] {
            let mut core_source = source();
            core_source["fields"][0]["extensionField"] = json!(core_field);
            let mut core_approved = approved();
            core_approved.insert(core_field.to_owned());
            assert!(
                generation_field_access(
                    &core_source,
                    &core_approved,
                    "co-1",
                    &set(&["managers"]),
                    true
                )
                .is_empty(),
                "{core_field}"
            );
        }
    }

    #[test]
    fn generation_backend_uses_shared_sanitized_registry() {
        use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
        let oversize: BTreeSet<String> =
            (0..101).map(|index| format!("shift.f{index:03}")).collect();
        let scoped = BTreeMap::from([
            (
                ("acme".to_owned(), "co-1".to_owned()),
                set(&["shift.note", "shift.core.note", "Bad Field"]),
            ),
            (("acme".to_owned(), "co-9".to_owned()), oversize),
            (("".to_owned(), "co-1".to_owned()), set(&["shift.note"])),
        ]);
        let backend = MenuGenerationHttpBackendImpl::new(
            [],
            AiProviderEnv::default(),
            None,
            scoped.clone(),
        );
        assert_eq!(backend.approved_extension_fields, sanitize(scoped));
        assert_eq!(
            backend.approved_extension_fields,
            BTreeMap::from([(("acme".to_owned(), "co-1".to_owned()), set(&["shift.note"]))])
        );
    }
}
