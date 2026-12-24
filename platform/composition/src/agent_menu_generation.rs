use crate::agent_ai_transport::{AiTransport, generate_json};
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
    generate_workspace_http, menu_generation_http_router,
};
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, FieldAccess, MenuDefinition, MenuDefinitionState, MenuDraftRecord,
    MenuFieldKind, MenuGenerationRecord, MenuPublishGate, PgSupplementaryMenu,
    SupplementaryMenuError, SupplementaryMenuPorts, parse_menu_definition,
};
use erpx_agent_server::public::transport::{AiEndpoint, AiMessage};
use erpx_agent_server::public::workspace_generation::{
    PgWorkspaceGeneration, WORKSPACE_GENERATION_FEATURE, WorkspaceDraftRecord,
    WorkspaceGenerationError, WorkspaceGenerationInput,
    WorkspaceGenerationRecord, WorkspaceGenerationStore,
};
use erpx_agent_server::public::workspace_revision::{PgWorkspaceRevision, WorkspaceDocument};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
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
            generate_json(&mut transport, endpoint, messages, max_tokens)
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

fn generation_menu(mut source_menu: MenuDefinition) -> MenuDefinition {
    for field in &mut source_menu.fields {
        field.default = None;
    }
    source_menu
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
        let menu_id = menu_id.to_owned();
        let company_id = company_id.to_owned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let menu_id = menu_id.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.published(&menu_id, &company_id).await
                })
            })
            .await
    }

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        let menu_id = menu_id.to_owned();
        let company_id = company_id.to_owned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let menu_id = menu_id.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.pending_review(&menu_id, &company_id).await
                })
            })
            .await
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let draft = draft.clone();
        let gate = gate.clone();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let draft = draft.clone();
                let gate = gate.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.save_pending_review(&draft, &gate).await
                })
            })
            .await
    }

    async fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let definition = definition.clone();
        let gate = gate.clone();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let definition = definition.clone();
                let gate = gate.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.save_published(&definition, &gate).await
                })
            })
            .await
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), Self::Error> {
        let draft = draft.clone();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let draft = draft.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.save_draft(&draft).await
                })
            })
            .await
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, Self::Error> {
        let menu_id = menu_id.to_owned();
        let company_id = company_id.to_owned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let menu_id = menu_id.clone();
                let company_id = company_id.clone();
                Box::pin(async move {
                    let mut ports = PgSupplementaryMenu::new(&mut *connection);
                    ports.load_draft(&menu_id, &company_id).await
                })
            })
            .await
    }
}

async fn verified_field_access(
    store: &mut DeferredPgSupplementaryMenu,
    source: &Value,
    approved: &BTreeSet<String>,
    company_id: &str,
    roles: &BTreeSet<String>,
    money_read: bool,
) -> Result<BTreeMap<String, FieldAccess>, BusinessError> {
    let parsed_source = parse_menu_definition(source, approved).ok();
    let published_access = match &parsed_source {
        Some(parsed) => {
            let stored = store
                .published(&parsed.id, company_id)
                .await
                .map_err(into_business)?;
            match stored {
                Some(stored)
                    if stored.id == parsed.id
                        && stored.company_id == company_id
                        && stored.state == MenuDefinitionState::Published =>
                {
                    Some(published_field_access(&stored, parsed, roles, money_read))
                }
                Some(_) => Some(BTreeMap::new()),
                None => None,
            }
        }
        None => None,
    };
    let client_access = generation_field_access(source, approved, company_id, roles, money_read);
    Ok(effective_field_access(client_access, published_access))
}

fn workspace_revision_current(
    stored: &WorkspaceDocument,
    candidate: &WorkspaceDocument,
    company_id: &str,
    menu_id: &str,
) -> bool {
    stored.company_id == company_id
        && candidate.company_id == company_id
        && stored.menu_id == menu_id
        && candidate.menu_id == menu_id
        && stored.id == candidate.id
        && stored.version == candidate.version
        && stored.content_hash() == candidate.content_hash()
}

fn provenance_bounded(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn workspace_draft_value(
    draft: &WorkspaceDraftRecord,
    menu_version: i64,
) -> Result<Value, BusinessError> {
    let provenance = &draft.provenance;
    let connection_valid = match provenance.connection_id.as_deref() {
        None => true,
        Some(value) => provenance_bounded(value),
    };
    let valid = matches!(
        provenance.funding.as_str(),
        "erpx" | "byok" | "local" | "simulation"
    ) && provenance_bounded(&provenance.snapshot_id)
        && provenance_bounded(&provenance.provider)
        && provenance_bounded(&provenance.model)
        && provenance.feature == WORKSPACE_GENERATION_FEATURE
        && provenance.source_version == draft.definition.version
        && provenance.menu_version == menu_version
        && connection_valid
        && draft.definition.state == MenuDefinitionState::Draft;
    if !valid {
        return Err(unavailable());
    }
    let mut projected = serde_json::Map::new();
    projected.insert(
        "snapshotId".to_owned(),
        Value::String(provenance.snapshot_id.clone()),
    );
    projected.insert(
        "funding".to_owned(),
        Value::String(provenance.funding.as_str().to_owned()),
    );
    projected.insert(
        "provider".to_owned(),
        Value::String(provenance.provider.clone()),
    );
    projected.insert("model".to_owned(), Value::String(provenance.model.clone()));
    projected.insert(
        "feature".to_owned(),
        Value::String(provenance.feature.clone()),
    );
    projected.insert(
        "connectionId".to_owned(),
        match &provenance.connection_id {
            Some(value) => Value::String(value.clone()),
            None => Value::Null,
        },
    );
    projected.insert("revision".to_owned(), Value::from(provenance.revision));
    projected.insert(
        "settingsVersion".to_owned(),
        Value::from(provenance.settings_version),
    );
    projected.insert(
        "sourceVersion".to_owned(),
        Value::from(provenance.source_version),
    );
    projected.insert("menuVersion".to_owned(), Value::from(provenance.menu_version));
    let mut root = serde_json::Map::new();
    root.insert(
        "definition".to_owned(),
        serde_json::to_value(&draft.definition).map_err(|_| unavailable())?,
    );
    root.insert("provenance".to_owned(), Value::Object(projected));
    Ok(Value::Object(root))
}

pub struct DeferredPgWorkspaceGeneration {
    pool: DatabasePool,
    actor_id: String,
    money_read: bool,
}

impl DeferredPgWorkspaceGeneration {
    pub fn new(pool: DatabasePool, actor_id: impl Into<String>, money_read: bool) -> Self {
        Self {
            pool,
            actor_id: actor_id.into(),
            money_read,
        }
    }
}

impl WorkspaceGenerationStore for DeferredPgWorkspaceGeneration {
    type Error = WorkspaceGenerationError;

    async fn save_workspace_draft(
        &mut self,
        draft: &WorkspaceDraftRecord,
    ) -> Result<(), Self::Error> {
        let draft = draft.clone();
        let actor_id = self.actor_id.clone();
        let money_read = self.money_read;
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let draft = draft.clone();
                let actor_id = actor_id.clone();
                Box::pin(async move {
                    let mut ports =
                        PgWorkspaceGeneration::new(&mut *connection, actor_id, money_read);
                    ports.save_workspace_draft(&draft).await
                })
            })
            .await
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

    pub async fn generate_workspace(
        &self,
        holding_slug: &str,
        headers: &HeaderMap,
        key: &str,
        source_menu: MenuDefinition,
        source_document: WorkspaceDocument,
        instruction: String,
        synthetic_row_count: usize,
    ) -> Result<WorkspaceGenerationRecord, BusinessError> {
        let verified = verified_generation_scope(headers)?;
        let pool = self
            .holdings
            .get(holding_slug)
            .ok_or_else(unavailable)?
            .clone();
        let company_id = verified.company_id.clone();
        let permissions = permission_set(headers)?;
        if !permissions.contains(MENU_PUBLISH_PERMISSION) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED",
                "Generating a supplementary workspace draft requires menu publish permission.",
            ));
        }
        let roles = parse_roles(single_header(headers, CONTEXT_ROLES)?)?;
        let approved = approved_for(&self.approved_extension_fields, holding_slug, &company_id);
        let money_read = generation_money_read(&permissions);
        let source = serde_json::to_value(&source_menu).map_err(|_| unavailable())?;
        let mut store = DeferredPgSupplementaryMenu::new(pool.clone());
        let field_access = verified_field_access(
            &mut store,
            &source,
            &approved,
            &company_id,
            &roles,
            money_read,
        )
        .await?;
        let source_menu = generation_menu(source_menu);
        let input = WorkspaceGenerationInput {
            holding_id: holding_id(&pool).await?,
            company_id: company_id.clone(),
            branch_id: verified.branch_id.clone(),
            request_id: key.to_owned(),
            source_menu,
            source_document,
            field_access,
            money_read,
            approved_extension_fields: approved,
            instruction,
            synthetic_row_count,
        };
        let mut generation = PgMenuGeneration::new(
            pool.clone(),
            company_id,
            holding_slug.to_owned(),
            self.env.clone(),
            self.credential_keys.clone(),
            Arc::new(MenuTransport { pool: pool.clone() }),
        );
        let mut workspace_store =
            DeferredPgWorkspaceGeneration::new(pool, verified.actor_id.clone(), money_read);
        generate_workspace_http(&mut generation, &mut workspace_store, &input)
            .await
            .map_err(into_business)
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
            let field_access = verified_field_access(
                &mut store,
                &request.input.source,
                &approved,
                &company_id,
                &roles,
                money_read,
            )
            .await?;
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

    fn generate_workspace_draft<'a>(
        &'a self,
        request: MenuGenerationHttpRequest<'a>,
        document: Value,
    ) -> MenuGenerationHttpFuture<'a, Value> {
        Box::pin(async move {
            let verified = verified_generation_scope(request.headers)?;
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let company_id = verified.company_id.clone();
            let permissions = permission_set(request.headers)?;
            if !permissions.contains(MENU_PUBLISH_PERMISSION) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "MENU_GENERATION_PUBLISH_PERMISSION_REQUIRED",
                    "Generating a supplementary workspace draft requires menu publish permission.",
                ));
            }
            let approved = approved_for(
                &self.approved_extension_fields,
                request.holding_slug,
                &company_id,
            );
            let wire_menu = parse_menu_definition(&request.input.source, &approved)?;
            if wire_menu.company_id != company_id {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "MENU_GENERATION_REQUEST_COMPANY_MISMATCH",
                    "The supplementary menu belongs to another Company scope.",
                ));
            }
            let document = WorkspaceDocument::parse(&document)?;
            if document.company_id != company_id || document.menu_id != wire_menu.id {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "MENU_GENERATION_REQUEST_COMPANY_MISMATCH",
                    "The supplementary workspace belongs to another Company scope.",
                ));
            }
            let mut store = DeferredPgSupplementaryMenu::new(pool.clone());
            let stored_menu = store
                .published(&wire_menu.id, &company_id)
                .await
                .map_err(into_business)?;
            let stored_menu = stored_menu
                .filter(|stored| {
                    stored.id == wire_menu.id
                        && stored.company_id == company_id
                        && stored.version == wire_menu.version
                        && stored.state == MenuDefinitionState::Published
                })
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Forbidden,
                        "MENU_GENERATION_WORKSPACE_MENU_NOT_PUBLISHED",
                        "Generate a supplementary workspace draft only for the published menu revision.",
                    )
                })?;
            let approved_fields =
                ApprovedFields::new(approved.iter().cloned());
            document.validate(&stored_menu, &approved_fields)?;
            let workspace_id = document.id.clone();
            let version = document.version;
            let revision_company = company_id.clone();
            let stored_revision = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = revision_company.clone();
                    let workspace_id = workspace_id.clone();
                    Box::pin(async move {
                        let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                        revisions
                            .revision(&company_id, &workspace_id, version)
                            .await
                    })
                })
                .await
                .map_err(into_business)?;
            if let Some(stored_revision) = stored_revision {
                if !workspace_revision_current(
                    &stored_revision.document,
                    &document,
                    &company_id,
                    &stored_menu.id,
                ) {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "MENU_GENERATION_WORKSPACE_REVISION_STALE",
                        "The supplementary workspace draft changed. Reload and review before generating.",
                    ));
                }
            }
            let menu_version = stored_menu.version;
            let record = MenuGenerationHttpBackendImpl::generate_workspace(
                self,
                request.holding_slug,
                request.headers,
                request.key,
                stored_menu,
                document,
                request.input.instruction.clone(),
                request.input.synthetic_row_count,
            )
            .await?;
            workspace_draft_value(&record.draft, menu_version)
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
        MenuGenerationHttpBackendImpl, MenuGenerationTransport, MenuGenerationTransportFuture,
        MenuTransport, PgMenuGeneration, effective_field_access, generation_field_access,
        generation_menu, generation_money_read, intersect_field_access, published_field_access,
        verified_generation_scope, workspace_draft_value, workspace_revision_current,
    };
    use crate::agent_supplementary_menu::sanitize;
    use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
    use erpx_agent_server::public::providers::AiProtocol;
    use erpx_agent_server::public::supplementary_menu::{
        ApprovedFields, MenuGenerationPorts, project_schema,
    };
    use erpx_agent_server::public::transport::{
        AiEndpoint, AiMessage, AiMessageContent, AiRole, GeneratedJson,
    };
    use erpx_agent_server::public::workspace_generation::{
        WorkspaceGenerationInput, workspace_generation_messages_with_key,
        workspace_generation_request_with_key,
    };
    use erpx_agent_server::public::workspace_revision::WorkspaceDocument;
    use serde_json::{Value, json};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex};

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
    fn generation_menu_clears_stored_defaults_before_projection() {
        use erpx_agent_server::public::supplementary_menu::parse_menu_definition;
        let mut stored = source();
        stored["state"] = json!("published");
        stored["fields"][0]["default"] = json!("live-note-value-918273");
        stored["fields"][2]["default"] = json!("live-audit-value-918273");
        let stored_menu = parse_menu_definition(&stored, &approved()).unwrap();
        assert!(stored_menu.fields.iter().any(|field| field.default.is_some()));
        let generation = generation_menu(stored_menu.clone());
        assert!(generation.fields.iter().all(|field| field.default.is_none()));
        assert_eq!(generation.id, stored_menu.id);
        assert_eq!(generation.company_id, stored_menu.company_id);
        assert_eq!(generation.version, stored_menu.version);
        assert_eq!(generation.state, stored_menu.state);
        assert_eq!(
            generation
                .fields
                .iter()
                .map(|field| (field.name.as_str(), field.extension_field.as_str()))
                .collect::<Vec<_>>(),
            stored_menu
                .fields
                .iter()
                .map(|field| (field.name.as_str(), field.extension_field.as_str()))
                .collect::<Vec<_>>()
        );
        let approved_fields = ApprovedFields::new(approved());
        let document = WorkspaceDocument::parse(&json!({
            "id": "workspace-shift",
            "companyId": "co-1",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "menu-shift",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift",
                "children": [{
                    "id": "node-bound",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "props": {"field": "note", "label": "Note", "show_empty": false}
                }]
            }]
        }))
        .unwrap();
        document.validate(&generation, &approved_fields).unwrap();
        let access =
            generation_field_access(&stored, &approved(), "co-1", &set(&["managers"]), true);
        let projected = project_schema(&generation, &approved_fields, &access, true).unwrap();
        assert!(projected.fields.iter().all(|field| field.default.is_none()));
        let payload = serde_json::to_string(&projected).unwrap();
        for forbidden in ["live-note-value-918273", "live-audit-value-918273"] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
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

    struct CapturingTransport {
        seen: Arc<Mutex<Vec<(String, i64, String)>>>,
    }

    impl MenuGenerationTransport for CapturingTransport {
        fn generate<'a>(
            &'a self,
            endpoint: &'a AiEndpoint,
            messages: &'a [AiMessage],
            max_tokens: i64,
        ) -> MenuGenerationTransportFuture<'a> {
            let user = messages
                .iter()
                .find_map(|message| match &message.content {
                    AiMessageContent::Text(text) if message.role == AiRole::User => {
                        Some(text.clone())
                    }
                    _ => None,
                })
                .unwrap_or_default();
            self.seen.lock().unwrap().push((
                endpoint.protocol.as_str().to_owned(),
                max_tokens,
                user,
            ));
            Box::pin(async move {
                Ok(GeneratedJson {
                    result: json!({"ok": true}),
                    input_tokens: 3,
                    output_tokens: 2,
                })
            })
        }
    }

    fn lazy_pool() -> erpx_platform_runtime_server::public::postgres::DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://unused.invalid/agent_menu_generation_capture")
                .unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    #[tokio::test]
    async fn menu_transport_preserves_outbound_rejection() {
        let transport = MenuTransport { pool: lazy_pool() };
        let endpoint = AiEndpoint::new("http://127.0.0.1:9/v1", "fixture-model");
        let messages = vec![AiMessage::user("Bearer abcdefghijklmnop")];
        let error = transport
            .generate(&endpoint, &messages, 1_000)
            .await
            .expect_err("guard rejection");
        assert_eq!(error.code, "AI_OUTBOUND_REJECTED");
    }

    fn workspace_input() -> (WorkspaceGenerationInput, Vec<AiMessage>) {
        use erpx_agent_server::public::supplementary_menu::parse_menu_definition;
        let mut with_default = source();
        with_default["fields"][0]["default"] = json!("live-note-value-918273");
        let menu = parse_menu_definition(&with_default, &approved()).unwrap();
        let approved_fields = ApprovedFields::new(approved());
        let document = WorkspaceDocument::parse(&json!({
            "id": "workspace-shift",
            "companyId": "co-1",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "menu-shift",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift",
                "children": [{
                    "id": "node-bound",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "props": {"field": "note", "label": "Note", "show_empty": false}
                }]
            }]
        }))
        .unwrap();
        document.validate(&menu, &approved_fields).unwrap();
        let access = generation_field_access(
            &with_default,
            &approved(),
            "co-1",
            &set(&["managers"]),
            true,
        );
        let input = WorkspaceGenerationInput {
            holding_id: "holding-1".to_owned(),
            company_id: "co-1".to_owned(),
            branch_id: None,
            request_id: "req-1".to_owned(),
            source_menu: menu.clone(),
            source_document: document,
            field_access: access.clone(),
            money_read: true,
            approved_extension_fields: approved(),
            instruction: "Add a compact cost summary section.".to_owned(),
            synthetic_row_count: 0,
        };
        let projected = project_schema(&menu, &approved_fields, &access, true).unwrap();
        let messages = workspace_generation_messages_with_key(&input, &projected, &[], None);
        (input, messages)
    }

    #[tokio::test]
    async fn workspace_schema_only_request_reaches_all_three_provider_adapters() {
        let (input, messages) = workspace_input();
        assert_eq!(input.company_id, "co-1");
        for protocol in [
            AiProtocol::ChatCompletions,
            AiProtocol::Responses,
            AiProtocol::Messages,
        ] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let mut generation = PgMenuGeneration::new(
                lazy_pool(),
                "co-1",
                "acme",
                AiProviderEnv::default(),
                None,
                Arc::new(CapturingTransport { seen: seen.clone() }),
            );
            let mut endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
            endpoint.protocol = protocol;
            let generated = generation.generate(&endpoint, &messages).await.unwrap();
            assert_eq!(generated.result, json!({"ok": true}));
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            let (captured_protocol, max_tokens, user) = &seen[0];
            assert_eq!(captured_protocol, protocol.as_str());
            assert_eq!(*max_tokens, 2_000);
            let payload: Value = serde_json::from_str(user).unwrap();
            assert_eq!(payload["workspaceId"], json!("workspace-shift"));
            assert_eq!(payload["menuId"], json!("menu-shift"));
            assert_eq!(payload["companyId"], json!("co-1"));
            assert_eq!(payload["syntheticRows"], json!([]));
            let names: BTreeSet<String> = payload["projectedSchema"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .map(|field| field["name"].as_str().unwrap().to_owned())
                .collect();
            assert_eq!(names, set(&["cost", "note"]));
            for forbidden in ["live-note-value-918273", "shift.audit", "\"audit\""] {
                assert!(!user.contains(forbidden), "{forbidden} in {user}");
            }
        }
    }

    #[tokio::test]
    async fn workspace_live_rows_are_rejected_before_provider_call() {
        let (input, mut messages) = workspace_input();
        let projected = project_schema(
            &input.source_menu,
            &ApprovedFields::new(approved()),
            &input.field_access,
            true,
        )
        .unwrap();
        let mut payload = workspace_generation_request_with_key(&input, &projected, &[], None);
        payload["syntheticRows"] = json!([{
            "id": "live-918273",
            "synthetic": false,
            "values": {"note": "live-note-value-918273"}
        }]);
        messages[1] = AiMessage::user(payload.to_string());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut generation = PgMenuGeneration::new(
            lazy_pool(),
            "co-1",
            "acme",
            AiProviderEnv::default(),
            None,
            Arc::new(CapturingTransport { seen: seen.clone() }),
        );
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let error = generation.generate(&endpoint, &messages).await.unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn deferred_store_uses_managed_transactions_not_raw_begin() {
        let source = include_str!("agent_menu_generation.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(!production.contains("DeferredTx"));
        for verb in ["BEGIN", "COMMIT", "ROLLBACK"] {
            assert!(
                !production.contains(&format!("sqlx::query(\"{verb}\")")),
                "raw {verb} transaction handling returned"
            );
        }
        assert_eq!(
            production.matches("PgUnitOfWork::new(self.pool.clone())").count(),
            7
        );
    }

    #[test]
    fn workspace_revision_binding_rejects_tampered_or_foreign_document() {
        let stored = WorkspaceDocument::parse(&json!({
            "id": "workspace-shift",
            "companyId": "co-1",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "menu-shift",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift",
                "children": [{
                    "id": "node-bound",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "props": {"field": "note", "label": "Note", "show_empty": false}
                }]
            }]
        }))
        .unwrap();
        assert!(workspace_revision_current(
            &stored,
            &stored.clone(),
            "co-1",
            "menu-shift"
        ));
        let mut tampered = stored.clone();
        tampered.title = "Tampered workspace".to_owned();
        assert!(!workspace_revision_current(
            &stored,
            &tampered,
            "co-1",
            "menu-shift"
        ));
        let mut foreign = stored.clone();
        foreign.menu_id = "menu-other".to_owned();
        assert!(!workspace_revision_current(
            &stored,
            &foreign,
            "co-1",
            "menu-shift"
        ));
        assert!(!workspace_revision_current(
            &stored,
            &stored,
            "co-2",
            "menu-shift"
        ));
    }

    #[test]
    fn workspace_generation_uses_verified_scope_owner_draft_and_pg_store() {
        let source = include_str!("agent_menu_generation.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(production.contains("verified_generation_scope(headers)?"));
        assert!(production.contains("verified_field_access("));
        assert!(production.contains("PgWorkspaceGeneration::new(&mut *connection, actor_id, money_read)"));
        assert!(production.contains("generate_workspace_http(&mut generation, &mut workspace_store, &input)"));
        assert!(!production.contains("generate_workspace_draft(&mut generation, &mut workspace_store, &input)"));
        assert!(production.contains("DeferredPgWorkspaceGeneration::new(pool, verified.actor_id.clone(), money_read)"));
    }

    #[test]
    fn stored_workspace_generation_routes_through_fenced_entry() {
        let source = include_str!("agent_menu_generation.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(production.contains("generate_workspace_http, menu_generation_http_router"));
        let inherent = production
            .split("pub async fn generate_workspace(")
            .nth(1)
            .unwrap()
            .split("impl MenuGenerationHttpBackend for MenuGenerationHttpBackendImpl")
            .next()
            .unwrap();
        assert!(inherent.contains("generate_workspace_http(&mut generation, &mut workspace_store, &input)"));
        assert!(!inherent.contains("generate_workspace_draft(&mut generation"));
        assert!(inherent.contains("let source_menu = generation_menu(source_menu);"));
        assert!(inherent.contains("source_menu,"));
        assert!(inherent.contains("field_access,"));
    }

    #[test]
    fn workspace_http_backend_delegates_to_inherent_and_returns_approved_projection() {
        let source = include_str!("agent_menu_generation.rs");
        let production = source.split("#[cfg(test)]").next().unwrap();
        assert!(production.contains("fn generate_workspace_draft<'a>("));
        assert!(production.contains("MenuGenerationHttpBackendImpl::generate_workspace(\n                self,"));
        assert!(production.contains("document.validate(&stored_menu, &approved_fields)?"));
        assert!(production.contains("workspace_revision_current("));
        assert!(production.contains("workspace_draft_value(&record.draft, menu_version)"));
        assert!(!production.contains("serde_json::to_value(&record.draft.definition)"));
        let workspace = production
            .split("fn generate_workspace_draft<'a>(")
            .last()
            .unwrap();
        assert!(workspace.contains("workspace_draft_value(&record.draft, menu_version)"));
        assert!(!workspace.contains("save_published"));
    }

    #[test]
    fn workspace_draft_projection_matches_dioxus_wire_contract() {
        use erpx_agent_server::public::supplementary_menu::MenuGenerationFunding;
        use erpx_agent_server::public::workspace_generation::{
            WORKSPACE_GENERATION_FEATURE, WorkspaceDraftProvenance, WorkspaceDraftRecord,
        };
        let definition = WorkspaceDocument::parse(&json!({
            "id": "workspace-shift",
            "companyId": "co-1",
            "title": "Shift workspace",
            "version": 1,
            "state": "draft",
            "menuId": "menu-shift",
            "pages": [{
                "id": "page-main",
                "title": "Main",
                "route": "ext/shift",
                "children": [{
                    "id": "node-bound",
                    "component": "menu_field_value",
                    "field": "note",
                    "label": "Note",
                    "props": {"field": "note", "label": "Note", "show_empty": false}
                }]
            }]
        }))
        .unwrap();
        let provenance = |mutate: &dyn Fn(&mut WorkspaceDraftProvenance)| {
            let mut provenance = WorkspaceDraftProvenance {
                snapshot_id: "snap-1".to_owned(),
                funding: MenuGenerationFunding::Byok,
                provider: "prov".to_owned(),
                model: "m1".to_owned(),
                feature: WORKSPACE_GENERATION_FEATURE.to_owned(),
                connection_id: None,
                revision: 3,
                settings_version: 1,
                source_version: 1,
                menu_version: 1,
            };
            mutate(&mut provenance);
            WorkspaceDraftRecord {
                definition: definition.clone(),
                provenance,
            }
        };
        let projected = workspace_draft_value(&provenance(&|_| {}), 1).unwrap();
        let root: BTreeSet<String> = projected.as_object().unwrap().keys().cloned().collect();
        assert_eq!(root, set(&["definition", "provenance"]));
        let keys: BTreeSet<String> = projected["provenance"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        assert_eq!(
            keys,
            set(&[
                "snapshotId",
                "funding",
                "provider",
                "model",
                "feature",
                "connectionId",
                "revision",
                "settingsVersion",
                "sourceVersion",
                "menuVersion",
            ])
        );
        assert_eq!(projected["provenance"]["funding"], json!("byok"));
        assert_eq!(projected["provenance"]["feature"], json!("workspace-generation"));
        assert_eq!(projected["provenance"]["sourceVersion"], json!(1));
        assert_eq!(projected["provenance"]["menuVersion"], json!(1));
        assert_eq!(projected["definition"]["id"], json!("workspace-shift"));
        assert_eq!(projected["definition"]["menuId"], json!("menu-shift"));
        let payload = projected.to_string();
        for forbidden in ["requestId", "actorId", "holdingId", "instruction", "apiKey"] {
            assert!(!payload.contains(forbidden), "{forbidden} in {payload}");
        }
        assert!(workspace_draft_value(&provenance(&|value| value.provider.clear()), 1).is_err());
        assert!(workspace_draft_value(&provenance(&|value| value.model = " ".to_owned()), 1).is_err());
        assert!(workspace_draft_value(
            &provenance(&|value| value.feature = "menu-generation".to_owned()),
            1
        )
        .is_err());
        assert!(workspace_draft_value(
            &provenance(&|value| value.snapshot_id = "s".repeat(181)),
            1
        )
        .is_err());
        assert!(workspace_draft_value(&provenance(&|value| value.source_version = 2), 1).is_err());
        assert!(workspace_draft_value(&provenance(&|value| value.menu_version = 2), 1).is_err());
        assert!(workspace_draft_value(
            &provenance(&|value| value.connection_id = Some("c".repeat(181))),
            1
        )
        .is_err());
        assert!(workspace_draft_value(&provenance(&|_| {}), 2).is_err());
    }
}
