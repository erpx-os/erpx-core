use crate::agent_supplementary_menu::{MENU_MONEY_READ_PERMISSION, MENU_VISIBLE_PREFIX};
use erpx_agent_server::public::supplementary_menu::{
    ApprovedFields, MenuDefinition, MenuDefinitionState, MenuFieldKind, PgSupplementaryMenu,
    SupplementaryMenuPorts,
};
use erpx_agent_server::public::workspace_revision::{PgWorkspaceRevision, WorkspaceDocument};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub mod assignment;
pub mod assets;
pub mod authority;
pub mod bindings;
pub mod crm;
pub mod finance;
pub mod inventory;
pub mod people;
pub mod pms;
pub mod pos;
pub mod procurement;
pub mod projects;
pub mod registration;
pub mod sales;
pub mod service;
pub mod support;

pub const MAX_FIELDS: usize = 32;
pub const MAX_FILTERS: usize = 8;
pub const MAX_SORTS: usize = 2;
pub const MAX_IN: usize = 50;
pub const MAX_LIMIT: u32 = 100;
pub const MAX_OFFSET: u32 = 10_000;
pub const MAX_GROUPS: usize = 100;
pub const MIN_CELL: u64 = 5;
pub const MAX_ID_LEN: usize = 200;
pub const MAX_TARGET_LEN: usize = 128;
pub const MAX_FIELD_LEN: usize = 64;
pub const MAX_TEXT_LEN: usize = 500;
pub const MAX_ROLES: usize = 32;
pub const MAX_LABEL_LEN: usize = 120;
pub const MAX_DISCOVERY_FIELDS: usize = 100;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_QUERY_INVALID",
        "Choose a valid bounded workspace query.",
    )
}

fn menu_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_MENU_DENIED",
        "This workspace surface is not available in your menu.",
    )
}

fn record_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_RECORD_DENIED",
        "This record scope is not available to your assignment.",
    )
}

fn field_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_FIELD_DENIED",
        "This field is not available for this query.",
    )
}

fn agg_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_AGGREGATE_DENIED",
        "This aggregate would expose restricted field values.",
    )
}

fn owner_down() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKSPACE_QUERY_OWNER_UNAVAILABLE",
        "The owning workspace query is unavailable.",
    )
}

fn expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_QUERY_CONTEXT_EXPIRED",
        "The trusted work context is no longer current.",
    )
}

fn charset_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn valid_id(value: &str) -> bool {
    charset_ok(value, MAX_ID_LEN)
}

fn valid_target_part(value: &str) -> bool {
    charset_ok(value, MAX_TARGET_LEN)
}

fn valid_field(value: &str) -> bool {
    charset_ok(value, MAX_FIELD_LEN)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Val {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
}

impl Val {
    fn valid(&self) -> bool {
        match self {
            Self::Null | Self::Bool(_) | Self::Int(_) => true,
            Self::Text(value) => value.chars().count() <= MAX_TEXT_LEN && !value.contains('\0'),
        }
    }

    fn ordered(&self) -> bool {
        matches!(self, Self::Int(_) | Self::Text(_))
    }

    fn same_kind(&self, other: &Self) -> bool {
        matches!(
            (self, other),
            (Self::Null, Self::Null)
                | (Self::Bool(_), Self::Bool(_))
                | (Self::Int(_), Self::Int(_))
                | (Self::Text(_), Self::Text(_))
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
    In,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    pub app: String,
    pub module: String,
    pub record_type: String,
}

impl Target {
    fn valid(&self) -> bool {
        valid_target_part(&self.app)
            && valid_target_part(&self.module)
            && valid_target_part(&self.record_type)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Actor {
    user_id: String,
    holding_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    org_wide: bool,
    session_id: String,
    roles: Vec<String>,
    expires_at: i64,
    identity_version: i64,
    assignment_id: String,
    assignment_version: i64,
    assignment_scope: WorkScopeKind,
    assignment_scope_node_id: Option<String>,
}

impl Actor {
    pub fn from_work_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let workspace = current.selection().workspace();
        let assignment = current.selection().assignment();
        if assignment.revoked {
            return Err(record_denied());
        }
        if assignment.company_id != workspace.company_id {
            return Err(invalid());
        }
        match assignment.scope_kind {
            WorkScopeKind::Holding => {}
            WorkScopeKind::Branch => {
                if assignment.scope_node_id.is_none()
                    || assignment.scope_node_id != workspace.branch_id
                {
                    return Err(invalid());
                }
            }
            WorkScopeKind::Department => {
                if assignment.scope_node_id.is_none()
                    || assignment.scope_node_id != workspace.department_id
                {
                    return Err(invalid());
                }
            }
        }
        let org_wide = assignment.scope_kind == WorkScopeKind::Holding;
        let actor = Self {
            user_id: current.user_id().as_str().to_owned(),
            holding_id: current.holding_id().as_str().to_owned(),
            company_id: workspace.company_id.as_str().to_owned(),
            branch_id: if org_wide {
                None
            } else {
                workspace
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            },
            department_id: if org_wide {
                None
            } else {
                workspace
                    .department_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            },
            org_wide,
            session_id: current.session_id().as_str().to_owned(),
            roles: vec![assignment.role.clone()],
            expires_at: current.expires_at(),
            identity_version: current.identity_version(),
            assignment_id: assignment.id.as_str().to_owned(),
            assignment_version: assignment.version,
            assignment_scope: assignment.scope_kind,
            assignment_scope_node_id: assignment
                .scope_node_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        };
        actor.validate()?;
        Ok(actor)
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.user_id)
            || !valid_id(&self.holding_id)
            || !valid_id(&self.company_id)
            || self
                .branch_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
            || self
                .department_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
            || !valid_id(&self.session_id)
            || self.roles.len() > MAX_ROLES
            || self.roles.iter().any(|value| !valid_id(value))
            || self.expires_at <= 0
            || self.identity_version < 0
            || !valid_id(&self.assignment_id)
            || self.assignment_version < 0
            || self
                .assignment_scope_node_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn user_id(&self) -> &str {
        &self.user_id
    }

    pub fn holding_id(&self) -> &str {
        &self.holding_id
    }

    pub fn company_id(&self) -> &str {
        &self.company_id
    }

    pub fn branch_id(&self) -> Option<&str> {
        self.branch_id.as_deref()
    }

    pub fn department_id(&self) -> Option<&str> {
        self.department_id.as_deref()
    }

    pub fn org_wide(&self) -> bool {
        self.org_wide
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn roles(&self) -> &[String] {
        &self.roles
    }

    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    pub fn identity_version(&self) -> i64 {
        self.identity_version
    }

    pub fn assignment_id(&self) -> &str {
        &self.assignment_id
    }

    pub fn assignment_version(&self) -> i64 {
        self.assignment_version
    }

    pub fn assignment_scope(&self) -> WorkScopeKind {
        self.assignment_scope
    }

    pub fn assignment_scope_node_id(&self) -> Option<&str> {
        self.assignment_scope_node_id.as_deref()
    }

    fn current(&self, now: i64) -> Result<(), BusinessError> {
        self.validate()?;
        if now <= 0 {
            return Err(invalid());
        }
        if self.expires_at <= now {
            return Err(expired());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    pub field: String,
    pub op: Op,
    pub values: Vec<Val>,
}

impl Filter {
    fn valid(&self) -> bool {
        if !valid_field(&self.field) || self.values.iter().any(|value| !value.valid()) {
            return false;
        }
        match self.op {
            Op::Eq => self.values.len() == 1,
            Op::Gt | Op::Ge | Op::Lt | Op::Le => {
                self.values.len() == 1 && self.values.iter().all(Val::ordered)
            }
            Op::In => {
                !self.values.is_empty()
                    && self.values.len() <= MAX_IN
                    && self.values.iter().all(|value| *value != Val::Null)
                    && self
                        .values
                        .windows(2)
                        .all(|pair| pair[0].same_kind(&pair[1]))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sort {
    pub field: String,
    pub descending: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AggKind {
    Count,
    Sum,
    Min,
    Max,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agg {
    pub kind: AggKind,
    pub field: Option<String>,
    pub group_by: Option<String>,
}

impl Agg {
    fn valid(&self) -> bool {
        let measure_ok = match self.kind {
            AggKind::Count => self.field.is_none(),
            AggKind::Sum | AggKind::Min | AggKind::Max => {
                self.field.as_deref().is_some_and(valid_field)
            }
        };
        let same = self.field.is_some() && self.field == self.group_by;
        measure_ok && self.group_by.as_deref().is_none_or(valid_field) && !same
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    target: Target,
    fields: Vec<String>,
    filters: Vec<Filter>,
    sorts: Vec<Sort>,
    limit: u32,
    offset: u32,
    agg: Option<Agg>,
}

impl Query {
    pub fn new(
        target: Target,
        fields: Vec<String>,
        filters: Vec<Filter>,
        sorts: Vec<Sort>,
        limit: u32,
        offset: u32,
        agg: Option<Agg>,
    ) -> Result<Self, BusinessError> {
        let query = Self {
            target,
            fields,
            filters,
            sorts,
            limit,
            offset,
            agg,
        };
        query.validate()?;
        Ok(query)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        let projected: BTreeSet<&str> = self.fields.iter().map(String::as_str).collect();
        let sorted: BTreeSet<&str> = self.sorts.iter().map(|sort| sort.field.as_str()).collect();
        let agg_ok = match &self.agg {
            None => true,
            Some(agg) => agg.valid() && self.fields.is_empty() && self.sorts.is_empty(),
        };
        let projection_ok = self.agg.is_some() || !self.fields.is_empty();
        let duplicate_filter = {
            let mut seen: Vec<&Filter> = Vec::new();
            let mut duplicate = false;
            for filter in &self.filters {
                if seen.contains(&filter) {
                    duplicate = true;
                    break;
                }
                seen.push(filter);
            }
            duplicate
        };
        if !self.target.valid()
            || self.fields.len() > MAX_FIELDS
            || self.fields.iter().any(|field| !valid_field(field))
            || projected.len() != self.fields.len()
            || self.filters.len() > MAX_FILTERS
            || self.filters.iter().any(|filter| !filter.valid())
            || self.sorts.len() > MAX_SORTS
            || self.sorts.iter().any(|sort| !valid_field(&sort.field))
            || sorted.len() != self.sorts.len()
            || !sorted.iter().all(|field| projected.contains(field))
            || self.limit == 0
            || self.limit > MAX_LIMIT
            || self.offset > MAX_OFFSET
            || !agg_ok
            || !projection_ok
            || duplicate_filter
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn fields(&self) -> &[String] {
        &self.fields
    }

    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    pub fn sorts(&self) -> &[Sort] {
        &self.sorts
    }

    pub fn limit(&self) -> u32 {
        self.limit
    }

    pub fn offset(&self) -> u32 {
        self.offset
    }

    pub fn agg(&self) -> Option<&Agg> {
        self.agg.as_ref()
    }
}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Share,
    Masked,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuField {
    pub readable: bool,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuFacts {
    pub admitted: bool,
    pub holding_id: String,
    pub company_id: String,
    pub version: i64,
    pub menu_version: i64,
    pub fields: BTreeMap<String, MenuField>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordFacts {
    pub admitted: bool,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldFacts {
    pub decisions: BTreeMap<String, Decision>,
    pub effective_at: i64,
}

pub trait MenuAuth: Send + Sync {
    fn menu<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, MenuFacts>;
}

pub trait RecordAuth: Send + Sync {
    fn record<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, RecordFacts>;
}

pub trait FieldAuth: Send + Sync {
    fn field<'a>(&'a self, actor: &'a Actor, target: &'a Target, now: i64) -> Fut<'a, FieldFacts>;
}

pub trait ActorAuthorityPort: Send + Sync {
    fn resolve<'a>(&'a self, actor: &'a Actor) -> Fut<'a, Option<TrustedActor>>;
}

fn bounded_key(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceBindingKey {
    pub workspace_id: String,
    pub menu_id: String,
}

impl WorkspaceBindingKey {
    fn valid(&self) -> bool {
        bounded_key(&self.workspace_id) && bounded_key(&self.menu_id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PublishedBinding {
    pub key: WorkspaceBindingKey,
    pub company_id: String,
    pub menu: MenuDefinition,
    pub document: WorkspaceDocument,
    pub approved_fields: BTreeSet<String>,
    pub document_version: i64,
    pub pointer_version: i64,
    pub effective_at: i64,
}

pub trait PublishedBindingPort: Send + Sync {
    fn load<'a>(
        &'a self,
        company_id: &'a str,
        key: &'a WorkspaceBindingKey,
    ) -> Fut<'a, Option<PublishedBinding>>;
}

pub struct PgPublishedBindingPort {
    pool: DatabasePool,
    approved_fields: BTreeSet<String>,
}

impl PgPublishedBindingPort {
    pub fn new(pool: DatabasePool, approved_fields: BTreeSet<String>) -> Self {
        Self {
            pool,
            approved_fields,
        }
    }
}

impl PublishedBindingPort for PgPublishedBindingPort {
    fn load<'a>(
        &'a self,
        company_id: &'a str,
        key: &'a WorkspaceBindingKey,
    ) -> Fut<'a, Option<PublishedBinding>> {
        let pool = self.pool.clone();
        let approved = self.approved_fields.clone();
        let company_id = company_id.to_owned();
        let key = key.clone();
        Box::pin(async move {
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let company_id = company_id.clone();
                        let key = key.clone();
                        let approved = approved.clone();
                        Box::pin(async move {
                            let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                            let pointer = revisions.active(&company_id, &key.workspace_id).await?;
                            let Some(pointer) = pointer else {
                                return Ok(None);
                            };
                            if pointer.menu_id != key.menu_id
                                || pointer.company_id != company_id
                            {
                                return Ok(None);
                            }
                            let record = revisions
                                .revision(&company_id, &key.workspace_id, pointer.version)
                                .await?;
                            let Some(record) = record else {
                                return Ok(None);
                            };
                            if record.document.company_id != pointer.company_id
                                || record.document.id != pointer.workspace_id
                                || record.document.menu_id != pointer.menu_id
                                || record.document.version != pointer.version
                            {
                                return Ok(None);
                            }
                            drop(revisions);
                            let mut menus = PgSupplementaryMenu::new(&mut *connection);
                            let menu = menus.published(&key.menu_id, &company_id).await?;
                            let Some(menu) = menu else {
                                return Ok(None);
                            };
                            drop(menus);
                            let mut revisions = PgWorkspaceRevision::new(&mut *connection);
                            let current = revisions.active(&company_id, &key.workspace_id).await?;
                            if current.as_ref() != Some(&pointer) {
                                return Ok(None);
                            }
                            Ok(Some(PublishedBinding {
                                key,
                                company_id: pointer.company_id.clone(),
                                menu,
                                document: record.document,
                                approved_fields: approved,
                                document_version: pointer.version,
                                pointer_version: pointer.pointer_version,
                                effective_at: pointer.updated_at,
                            }))
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => owner_down(),
                })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustedActor {
    user_id: String,
    holding_id: String,
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    org_wide: bool,
    session_id: String,
    roles: BTreeSet<String>,
    permissions: BTreeSet<String>,
    expires_at: i64,
    identity_version: i64,
    assignment_id: String,
    assignment_version: i64,
    assignment_scope: WorkScopeKind,
    assignment_scope_node_id: Option<String>,
}

impl TrustedActor {
    pub fn from_context(current: &AuthorizedWorkContext) -> Result<Self, BusinessError> {
        let workspace = current.selection().workspace();
        let assignment = current.selection().assignment();
        if assignment.revoked || assignment.company_id != workspace.company_id {
            return Err(record_denied());
        }
        match assignment.scope_kind {
            WorkScopeKind::Holding => {}
            WorkScopeKind::Branch => {
                if assignment.scope_node_id.is_none()
                    || assignment.scope_node_id != workspace.branch_id
                {
                    return Err(invalid());
                }
            }
            WorkScopeKind::Department => {
                if assignment.scope_node_id.is_none()
                    || assignment.scope_node_id != workspace.department_id
                {
                    return Err(invalid());
                }
            }
        }
        if !valid_id(&assignment.role) {
            return Err(invalid());
        }
        let org_wide = assignment.scope_kind == WorkScopeKind::Holding;
        let mut permissions: BTreeSet<String> =
            current.command_iam_metadata().permissions.iter().cloned().collect();
        if permissions.len() > 512 {
            permissions.clear();
        }
        let trusted = Self {
            user_id: current.user_id().as_str().to_owned(),
            holding_id: current.holding_id().as_str().to_owned(),
            company_id: workspace.company_id.as_str().to_owned(),
            branch_id: if org_wide {
                None
            } else {
                workspace
                    .branch_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            },
            department_id: if org_wide {
                None
            } else {
                workspace
                    .department_id
                    .as_ref()
                    .map(|value| value.as_str().to_owned())
            },
            org_wide,
            session_id: current.session_id().as_str().to_owned(),
            roles: BTreeSet::from([assignment.role.clone()]),
            permissions,
            expires_at: current.expires_at(),
            identity_version: current.identity_version(),
            assignment_id: assignment.id.as_str().to_owned(),
            assignment_version: assignment.version,
            assignment_scope: assignment.scope_kind,
            assignment_scope_node_id: assignment
                .scope_node_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        };
        if !valid_id(&trusted.user_id)
            || !valid_id(&trusted.holding_id)
            || !valid_id(&trusted.company_id)
            || !valid_id(&trusted.session_id)
            || trusted
                .branch_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
            || trusted
                .department_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
            || trusted.expires_at <= 0
            || trusted.identity_version < 0
            || !valid_id(&trusted.assignment_id)
            || trusted.assignment_version < 0
            || trusted
                .assignment_scope_node_id
                .as_deref()
                .is_some_and(|value| !valid_id(value))
        {
            return Err(invalid());
        }
        Ok(trusted)
    }

    fn matches(&self, actor: &Actor) -> bool {
        actor.user_id == self.user_id
            && actor.holding_id == self.holding_id
            && actor.company_id == self.company_id
            && actor.branch_id == self.branch_id
            && actor.department_id == self.department_id
            && actor.org_wide == self.org_wide
            && actor.session_id == self.session_id
            && actor.expires_at == self.expires_at
            && actor.identity_version == self.identity_version
            && actor.assignment_id == self.assignment_id
            && actor.assignment_version == self.assignment_version
            && actor.assignment_scope == self.assignment_scope
            && actor.assignment_scope_node_id == self.assignment_scope_node_id
            && actor.roles.iter().cloned().collect::<BTreeSet<String>>() == self.roles
    }

    fn same_identity(&self, other: &Self) -> bool {
        self.user_id == other.user_id
            && self.holding_id == other.holding_id
            && self.company_id == other.company_id
            && self.branch_id == other.branch_id
            && self.department_id == other.department_id
            && self.org_wide == other.org_wide
            && self.session_id == other.session_id
            && self.roles == other.roles
            && self.expires_at == other.expires_at
            && self.identity_version == other.identity_version
            && self.assignment_id == other.assignment_id
            && self.assignment_version == other.assignment_version
            && self.assignment_scope == other.assignment_scope
            && self.assignment_scope_node_id == other.assignment_scope_node_id
    }
}

fn validated_binding(
    binding: &PublishedBinding,
    trusted: &TrustedActor,
) -> Option<ApprovedFields> {
    if !binding.key.valid()
        || binding.document_version < 1
        || binding.document.version != binding.document_version
        || binding.menu.version < 0
        || binding.pointer_version < 1
        || binding.effective_at <= 0
        || binding.company_id != trusted.company_id
        || binding.menu.company_id != trusted.company_id
        || binding.menu.id != binding.key.menu_id
        || binding.menu.state != MenuDefinitionState::Published
        || binding.document.company_id != trusted.company_id
        || binding.document.id != binding.key.workspace_id
        || binding.document.menu_id != binding.key.menu_id
        || binding.document.state != MenuDefinitionState::Published
    {
        return None;
    }
    let approved = ApprovedFields::new(binding.approved_fields.iter().cloned());
    if approved.len() != binding.approved_fields.len() {
        return None;
    }
    if binding
        .document
        .validate_for_version(&binding.menu, &approved, binding.document_version)
        .is_err()
    {
        return None;
    }
    Some(approved)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredField {
    pub name: String,
    pub label: String,
    pub kind: MenuFieldKind,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveredBinding {
    pub target: Target,
    pub key: WorkspaceBindingKey,
    pub fields: Vec<DiscoveredField>,
    pub document_version: i64,
    pub menu_version: i64,
    pub pointer_version: i64,
    pub effective_at: i64,
}

pub struct WorkspaceQueryAuthorizer {
    trusted: TrustedActor,
    bindings: BTreeMap<Target, WorkspaceBindingKey>,
    policy: Arc<dyn PublishedBindingPort>,
    live: Option<Arc<dyn ActorAuthorityPort>>,
}

impl WorkspaceQueryAuthorizer {
    pub fn new(
        trusted: TrustedActor,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        policy: Arc<dyn PublishedBindingPort>,
    ) -> Result<Self, BusinessError> {
        Self::with_live_authority(trusted, bindings, policy, None)
    }

    pub fn new_with_live_authority(
        trusted: TrustedActor,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        policy: Arc<dyn PublishedBindingPort>,
        live: Arc<dyn ActorAuthorityPort>,
    ) -> Result<Self, BusinessError> {
        Self::with_live_authority(trusted, bindings, policy, Some(live))
    }

    fn with_live_authority(
        trusted: TrustedActor,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        policy: Arc<dyn PublishedBindingPort>,
        live: Option<Arc<dyn ActorAuthorityPort>>,
    ) -> Result<Self, BusinessError> {
        if bindings.is_empty() {
            return Err(invalid());
        }
        let mut keys: Vec<&WorkspaceBindingKey> = Vec::with_capacity(bindings.len());
        let mut workspace_id: Option<&str> = None;
        for (target, key) in &bindings {
            if !target.valid() || !key.valid() || keys.contains(&key) {
                return Err(invalid());
            }
            match workspace_id {
                None => workspace_id = Some(key.workspace_id.as_str()),
                Some(expected) if expected != key.workspace_id => return Err(invalid()),
                _ => {}
            }
            keys.push(key);
        }
        Ok(Self {
            trusted,
            bindings,
            policy,
            live,
        })
    }

    pub fn try_from_context(
        current: &AuthorizedWorkContext,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        policy: Arc<dyn PublishedBindingPort>,
    ) -> Result<Self, BusinessError> {
        Self::new(TrustedActor::from_context(current)?, bindings, policy)
    }

    pub fn try_from_context_with_live_authority(
        current: &AuthorizedWorkContext,
        bindings: BTreeMap<Target, WorkspaceBindingKey>,
        policy: Arc<dyn PublishedBindingPort>,
        live: Arc<dyn ActorAuthorityPort>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_live_authority(
            TrustedActor::from_context(current)?,
            bindings,
            policy,
            live,
        )
    }

    fn visible(trusted: &TrustedActor, menu_id: &str) -> bool {
        trusted
            .permissions
            .contains(&format!("{MENU_VISIBLE_PREFIX}{menu_id}"))
            || trusted
                .permissions
                .contains(&format!("{MENU_VISIBLE_PREFIX}*"))
    }

    fn money_read(trusted: &TrustedActor) -> bool {
        trusted.permissions.contains(MENU_MONEY_READ_PERMISSION)
    }

    fn query_read(trusted: &TrustedActor) -> bool {
        trusted.permissions.contains(authority::QUERY_READ)
    }

    async fn load(
        &self,
        actor: &Actor,
        target: &Target,
    ) -> Result<Option<(PublishedBinding, TrustedActor)>, BusinessError> {
        if !self.trusted.matches(actor) {
            return Ok(None);
        }
        let Some(key) = self.bindings.get(target) else {
            return Ok(None);
        };
        let Some(live) = &self.live else {
            return Ok(None);
        };
        let fresh = match live.resolve(actor).await {
            Ok(Some(fresh)) => fresh,
            Ok(None) => return Ok(None),
            Err(_) => return Err(owner_down()),
        };
        if !fresh.matches(actor) || !self.trusted.same_identity(&fresh) {
            return Ok(None);
        }
        if !Self::query_read(&fresh) {
            return Ok(None);
        }
        let loaded = self.policy.load(&fresh.company_id, key).await;
        let binding = match loaded {
            Ok(Some(binding)) => binding,
            Ok(None) => return Ok(None),
            Err(_) => return Err(owner_down()),
        };
        if binding.key != *key || validated_binding(&binding, &fresh).is_none() {
            return Ok(None);
        }
        Ok(Some((binding, fresh)))
    }

    pub async fn discover(
        &self,
        actor: &Actor,
        target: &Target,
        expected: &WorkspaceBindingKey,
        now: i64,
    ) -> Result<Option<DiscoveredBinding>, BusinessError> {
        if now <= 0 || !expected.valid() || !target.valid() {
            return Err(invalid());
        }
        actor.current(now)?;
        let Some(configured) = self.bindings.get(target) else {
            return Ok(None);
        };
        if configured != expected {
            return Ok(None);
        }
        let Some((binding, fresh)) = self.load(actor, target).await? else {
            return Ok(None);
        };
        if binding.key != *expected || !Self::visible(&fresh, &binding.menu.id) {
            return Ok(None);
        }
        let mut menu = binding.menu.clone();
        menu.materialize_audiences();
        let money_read = Self::money_read(&fresh);
        let mut fields: Vec<DiscoveredField> = Vec::new();
        let mut names: BTreeSet<&str> = BTreeSet::new();
        for field in &menu.fields {
            if !field.read_permitted(&fresh.roles) {
                continue;
            }
            let label_ok = !field.label.trim().is_empty()
                && field.label.chars().count() <= MAX_LABEL_LEN
                && !field.label.chars().any(char::is_control);
            if !valid_field(&field.name) || !label_ok || !names.insert(field.name.as_str()) {
                return Ok(None);
            }
            fields.push(DiscoveredField {
                name: field.name.clone(),
                label: field.label.clone(),
                kind: field.kind,
                masked: field.kind == MenuFieldKind::Money && !money_read,
            });
            if fields.len() > MAX_DISCOVERY_FIELDS {
                return Ok(None);
            }
        }
        if fields.is_empty() {
            return Ok(None);
        }
        Ok(Some(DiscoveredBinding {
            target: target.clone(),
            key: expected.clone(),
            fields,
            document_version: binding.document_version,
            menu_version: binding.menu.version,
            pointer_version: binding.pointer_version,
            effective_at: binding.effective_at,
        }))
    }
}

impl MenuAuth for WorkspaceQueryAuthorizer {
    fn menu<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, MenuFacts> {
        Box::pin(async move {
            let denied = MenuFacts {
                admitted: false,
                holding_id: self.trusted.holding_id.clone(),
                company_id: self.trusted.company_id.clone(),
                version: 0,
                menu_version: 0,
                fields: BTreeMap::new(),
            };
            let Some((binding, fresh)) = self.load(actor, target).await? else {
                return Ok(denied);
            };
            if !Self::visible(&fresh, &binding.menu.id) {
                return Ok(MenuFacts {
                    version: binding.pointer_version,
                    menu_version: binding.menu.version,
                    ..denied
                });
            }
            let mut menu = binding.menu.clone();
            menu.materialize_audiences();
            let money_read = Self::money_read(&fresh);
            let fields = menu
                .fields
                .iter()
                .map(|field| {
                    let role_read = field.read_permitted(&fresh.roles);
                    let masked = role_read
                        && field.kind == MenuFieldKind::Money
                        && !money_read;
                    (
                        field.name.clone(),
                        MenuField {
                            readable: role_read,
                            masked,
                        },
                    )
                })
                .collect();
            Ok(MenuFacts {
                admitted: true,
                holding_id: self.trusted.holding_id.clone(),
                company_id: self.trusted.company_id.clone(),
                version: binding.pointer_version,
                menu_version: binding.menu.version,
                fields,
            })
        })
    }
}

impl RecordAuth for WorkspaceQueryAuthorizer {
    fn record<'a>(&'a self, actor: &'a Actor, target: &'a Target) -> Fut<'a, RecordFacts> {
        Box::pin(async move {
            let denied = RecordFacts {
                admitted: false,
                holding_id: self.trusted.holding_id.clone(),
                company_id: self.trusted.company_id.clone(),
                branch_id: self.trusted.branch_id.clone(),
                department_id: self.trusted.department_id.clone(),
                version: 0,
            };
            let Some((binding, fresh)) = self.load(actor, target).await? else {
                return Ok(denied);
            };
            if !Self::query_read(&fresh) || !Self::visible(&fresh, &binding.menu.id) {
                return Ok(denied);
            }
            Ok(RecordFacts {
                admitted: true,
                holding_id: self.trusted.holding_id.clone(),
                company_id: self.trusted.company_id.clone(),
                branch_id: self.trusted.branch_id.clone(),
                department_id: self.trusted.department_id.clone(),
                version: binding.pointer_version,
            })
        })
    }
}

impl FieldAuth for WorkspaceQueryAuthorizer {
    fn field<'a>(
        &'a self,
        actor: &'a Actor,
        target: &'a Target,
        now: i64,
    ) -> Fut<'a, FieldFacts> {
        Box::pin(async move {
            let Some((binding, fresh)) = self.load(actor, target).await? else {
                return Ok(FieldFacts {
                    decisions: BTreeMap::new(),
                    effective_at: 0,
                });
            };
            if !Self::visible(&fresh, &binding.menu.id) {
                return Ok(FieldFacts {
                    decisions: BTreeMap::new(),
                    effective_at: 0,
                });
            }
            if now <= 0 {
                return Err(invalid());
            }
            if now >= fresh.expires_at {
                return Err(expired());
            }
            let mut menu = binding.menu.clone();
            menu.materialize_audiences();
            let money_read = Self::money_read(&fresh);
            let decisions = menu
                .fields
                .iter()
                .map(|field| {
                    let decision = if !field.read_permitted(&fresh.roles) {
                        Decision::Deny
                    } else if field.kind == MenuFieldKind::Money && !money_read {
                        Decision::Masked
                    } else {
                        Decision::Share
                    };
                    (field.name.clone(), decision)
                })
                .collect();
            Ok(FieldFacts {
                decisions,
                effective_at: binding.effective_at,
            })
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldPlan {
    pub field: String,
    pub masked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub target: Target,
    pub user_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub org_wide: bool,
    pub record_version: i64,
    pub session_id: String,
    pub roles: Vec<String>,
    pub identity_version: i64,
    pub assignment_id: String,
    pub assignment_version: i64,
    pub assignment_scope: WorkScopeKind,
    pub assignment_scope_node_id: Option<String>,
    pub prepared_at: i64,
    pub fields: Vec<FieldPlan>,
    pub filters: Vec<Filter>,
    pub sorts: Vec<Sort>,
    pub limit: u32,
    pub offset: u32,
    pub agg: Option<Agg>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub group: Option<Val>,
    pub count: u64,
    pub value: Option<Val>,
}

pub enum OwnerReply {
    Rows(Vec<BTreeMap<String, Val>>),
    Cells(Vec<Cell>),
}

#[cfg(test)]
impl std::fmt::Debug for OwnerReply {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rows(_) => formatter.write_str("Rows(<redacted>)"),
            Self::Cells(_) => formatter.write_str("Cells(<redacted>)"),
        }
    }
}

pub trait OwnerQuery: Send + Sync {
    fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub values: BTreeMap<String, Val>,
    pub masked: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cells {
    pub items: Vec<Cell>,
    pub suppressed: bool,
}

#[derive(Debug)]
pub enum Answer {
    Rows(Vec<Row>),
    Cells(Cells),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eff {
    Share,
    Masked,
    Menu,
    Field,
}

fn effective(menu: &MenuFacts, field: &FieldFacts, name: &str) -> Eff {
    let Some(entry) = menu.fields.get(name) else {
        return Eff::Menu;
    };
    if !entry.readable {
        return Eff::Menu;
    }
    match field.decisions.get(name) {
        Some(Decision::Share) if !entry.masked => Eff::Share,
        Some(Decision::Share) | Some(Decision::Masked) => Eff::Masked,
        _ => Eff::Field,
    }
}

fn require_share(eff: Eff, agg_mode: bool) -> Result<(), BusinessError> {
    match eff {
        Eff::Share => Ok(()),
        Eff::Menu => Err(menu_denied()),
        Eff::Field | Eff::Masked => Err(if agg_mode {
            agg_denied()
        } else {
            field_denied()
        }),
    }
}

fn filter_matches(filter: &Filter, value: &Val) -> bool {
    match filter.op {
        Op::Eq => filter.values.len() == 1 && &filter.values[0] == value,
        Op::In => filter.values.contains(value),
        Op::Gt | Op::Ge | Op::Lt | Op::Le => {
            let Some(expected) = filter.values.first() else {
                return false;
            };
            let ordering = match (value, expected) {
                (Val::Int(left), Val::Int(right)) => left.cmp(right),
                (Val::Text(left), Val::Text(right)) => left.cmp(right),
                _ => return false,
            };
            match filter.op {
                Op::Gt => ordering == std::cmp::Ordering::Greater,
                Op::Ge => ordering != std::cmp::Ordering::Less,
                Op::Lt => ordering == std::cmp::Ordering::Less,
                _ => ordering != std::cmp::Ordering::Greater,
            }
        }
    }
}

fn stage_filter_matches(filter: &Filter, row: &Row) -> bool {
    if filter.op == Op::Eq
        && filter.values.len() == 1
        && matches!(&filter.values[0], Val::Text(value) if value.is_empty())
    {
        return true;
    }
    if filter.op != Op::Eq {
        return row
            .values
            .get(&filter.field)
            .is_none_or(|value| filter_matches(filter, value));
    }
    let Some(stage) = row.values.get("stage") else {
        return true;
    };
    if row.masked.contains("stage") {
        return true;
    }
    let effective = if *stage != Val::Null {
        stage
    } else if row.values.contains_key("status") && !row.masked.contains("status") {
        &row.values["status"]
    } else {
        return true;
    };
    filter_matches(filter, effective)
}

fn val_order(left: &Val, right: &Val) -> std::cmp::Ordering {
    match (left, right) {
        (Val::Null, Val::Null) => std::cmp::Ordering::Equal,
        (Val::Null, _) => std::cmp::Ordering::Greater,
        (_, Val::Null) => std::cmp::Ordering::Less,
        _ => left.cmp(&right),
    }
}

fn sort_order_matches(sorts: &[Sort], left: &Row, right: &Row) -> bool {
    for sort in sorts {
        if left.masked.contains(&sort.field) || right.masked.contains(&sort.field) {
            return false;
        }
        let (Some(left_value), Some(right_value)) =
            (left.values.get(&sort.field), right.values.get(&sort.field))
        else {
            return false;
        };
        match val_order(left_value, right_value) {
            std::cmp::Ordering::Equal => {}
            std::cmp::Ordering::Less if !sort.descending => return true,
            std::cmp::Ordering::Greater if sort.descending => return true,
            _ => return false,
        }
    }
    true
}

fn scope_ok(actor: Option<&str>, granted: Option<&str>, org_wide: bool) -> bool {
    match (actor, granted) {
        (Some(actor), Some(granted)) => granted == actor,
        (Some(_), None) => false,
        (None, None) => true,
        (None, Some(granted)) => org_wide && valid_id(granted),
    }
}

async fn admit(
    menu: &dyn MenuAuth,
    record: &dyn RecordAuth,
    field: &dyn FieldAuth,
    actor: &Actor,
    query: &Query,
    now: i64,
) -> Result<(MenuFacts, RecordFacts, FieldFacts, Vec<FieldPlan>), BusinessError> {
    actor.current(now)?;
    let menu_facts = menu.menu(actor, query.target()).await?;
    if !menu_facts.admitted
        || menu_facts.version < 1
        || menu_facts.menu_version < 0
        || menu_facts.holding_id != actor.holding_id
        || menu_facts.company_id != actor.company_id
    {
        return Err(menu_denied());
    }
    let record_facts = record.record(actor, query.target()).await?;
    if !record_facts.admitted
        || record_facts.version < 1
        || record_facts.holding_id != actor.holding_id
        || record_facts.company_id != actor.company_id
        || !scope_ok(
            actor.branch_id.as_deref(),
            record_facts.branch_id.as_deref(),
            actor.org_wide,
        )
        || !scope_ok(
            actor.department_id.as_deref(),
            record_facts.department_id.as_deref(),
            actor.org_wide,
        )
    {
        return Err(record_denied());
    }
    let field_facts = field.field(actor, query.target(), now).await?;
    if field_facts.effective_at > now {
        return Err(field_denied());
    }
    let agg_mode = query.agg.is_some();
    for filter in query.filters() {
        require_share(
            effective(&menu_facts, &field_facts, &filter.field),
            agg_mode,
        )?;
    }
    for sort in query.sorts() {
        require_share(effective(&menu_facts, &field_facts, &sort.field), agg_mode)?;
    }
    let mut plan: Vec<FieldPlan> = Vec::new();
    if let Some(agg) = query.agg() {
        if let Some(measure) = &agg.field {
            require_share(effective(&menu_facts, &field_facts, measure), true)?;
        }
        if let Some(group) = &agg.group_by {
            require_share(effective(&menu_facts, &field_facts, group), true)?;
        }
    } else {
        for name in query.fields() {
            let masked = match effective(&menu_facts, &field_facts, name) {
                Eff::Share => false,
                Eff::Masked => true,
                Eff::Menu => return Err(menu_denied()),
                Eff::Field => return Err(field_denied()),
            };
            plan.push(FieldPlan {
                field: name.clone(),
                masked,
            });
        }
    }
    Ok((menu_facts, record_facts, field_facts, plan))
}

pub struct Broker {
    owners: BTreeMap<Target, Arc<dyn OwnerQuery>>,
}

impl Broker {
    pub fn new(owners: BTreeMap<Target, Arc<dyn OwnerQuery>>) -> Self {
        Self {
            owners: owners
                .into_iter()
                .filter(|(target, _owner)| target.valid())
                .collect(),
        }
    }

    pub fn try_new(owners: BTreeMap<Target, Arc<dyn OwnerQuery>>) -> Result<Self, BusinessError> {
        if owners.keys().any(|target| !target.valid()) {
            return Err(invalid());
        }
        Ok(Self { owners })
    }

    pub async fn run(
        &self,
        menu: &dyn MenuAuth,
        record: &dyn RecordAuth,
        field: &dyn FieldAuth,
        actor: &Actor,
        query: &Query,
        clock: &(dyn Clock + Sync),
    ) -> Result<Answer, BusinessError> {
        actor.validate()?;
        let prepared_at = clock.now().get();
        let (menu_facts, record_facts, field_facts, plan) =
            admit(menu, record, field, actor, query, prepared_at).await?;
        let owner = self.owners.get(query.target()).ok_or_else(owner_down)?;
        let agg_mode = query.agg.is_some();
        let admitted = Admitted {
            target: query.target().clone(),
            user_id: actor.user_id.clone(),
            holding_id: actor.holding_id.clone(),
            company_id: record_facts.company_id.clone(),
            branch_id: record_facts.branch_id.clone(),
            department_id: record_facts.department_id.clone(),
            org_wide: actor.org_wide,
            record_version: record_facts.version,
            session_id: actor.session_id.clone(),
            roles: actor.roles.clone(),
            identity_version: actor.identity_version,
            assignment_id: actor.assignment_id.clone(),
            assignment_version: actor.assignment_version,
            assignment_scope: actor.assignment_scope,
            assignment_scope_node_id: actor.assignment_scope_node_id.clone(),
            prepared_at,
            fields: plan,
            filters: query.filters().to_vec(),
            sorts: query.sorts().to_vec(),
            limit: query.limit(),
            offset: query.offset(),
            agg: query.agg().cloned(),
        };
        assignment::validate_assignment(&admitted)?;
        let reply = owner.query(&admitted).await?;
        let fresh_now = clock.now().get();
        let (fresh_menu, fresh_record, fresh_field, fresh_plan) =
            admit(menu, record, field, actor, query, fresh_now).await?;
        if fresh_menu.version != menu_facts.version
            || fresh_menu.menu_version != menu_facts.menu_version
        {
            return Err(menu_denied());
        }
        if fresh_record.version != admitted.record_version {
            return Err(record_denied());
        }
        if fresh_field.effective_at != field_facts.effective_at {
            return Err(field_denied());
        }
        if fresh_record.company_id != admitted.company_id
            || fresh_record.branch_id != admitted.branch_id
            || fresh_record.department_id != admitted.department_id
        {
            return Err(record_denied());
        }
        match (agg_mode, reply) {
            (false, OwnerReply::Rows(rows)) => {
                let fresh: BTreeMap<&str, bool> = fresh_plan
                    .iter()
                    .map(|entry| (entry.field.as_str(), entry.masked))
                    .collect();
                let plan: BTreeMap<&str, bool> = admitted
                    .fields
                    .iter()
                    .map(|entry| {
                        (
                            entry.field.as_str(),
                            entry.masked
                                || fresh.get(entry.field.as_str()).copied().unwrap_or(true),
                        )
                    })
                    .collect();
                let crm = *query.target() == crm::CrmOwnerQuery::target();
                let mut out: Vec<Row> = Vec::new();
                for raw in rows.into_iter().take(query.limit() as usize) {
                    if plan.keys().any(|name| !raw.contains_key(*name)) {
                        return Err(owner_down());
                    }
                    let mut row = Row {
                        values: BTreeMap::new(),
                        masked: BTreeSet::new(),
                    };
                    for (name, value) in raw {
                        match plan.get(name.as_str()) {
                            Some(false) => {
                                if !value.valid() {
                                    return Err(owner_down());
                                }
                                row.values.insert(name, value);
                            }
                            Some(true) => {
                                row.values.insert(name.clone(), Val::Null);
                                row.masked.insert(name);
                            }
                            None => {}
                        }
                    }
                    if query.filters().iter().any(|filter| {
                        if crm && matches!(filter.field.as_str(), "stage" | "status") {
                            !stage_filter_matches(filter, &row)
                        } else {
                            row.values
                                .get(&filter.field)
                                .is_some_and(|value| !filter_matches(filter, value))
                        }
                    }) {
                        return Err(owner_down());
                    }
                    out.push(row);
                }
                if out
                    .windows(2)
                    .any(|pair| !sort_order_matches(query.sorts(), &pair[0], &pair[1]))
                {
                    return Err(owner_down());
                }
                Ok(Answer::Rows(out))
            }
            (true, OwnerReply::Cells(cells)) => {
                let Some(agg) = query.agg() else {
                    return Err(owner_down());
                };
                let cap = (query.limit() as usize).min(MAX_GROUPS);
                let mut kept: Vec<Cell> = Vec::new();
                let mut seen: BTreeSet<Option<Val>> = BTreeSet::new();
                let mut suppressed = false;
                for cell in cells {
                    let group_ok = match (&agg.group_by, &cell.group) {
                        (None, None) => true,
                        (Some(_), Some(value)) => {
                            value.valid() && matches!(value, Val::Int(_) | Val::Text(_))
                        }
                        _ => false,
                    };
                    let value_ok = match (&agg.field, &agg.kind) {
                        (None, _) => cell.value.is_none(),
                        (Some(_), AggKind::Sum) => matches!(cell.value, Some(Val::Int(_))),
                        (Some(_), _) => cell.value.as_ref().is_some_and(|value| {
                            value.valid() && matches!(value, Val::Int(_) | Val::Text(_))
                        }),
                    };
                    if !group_ok || !value_ok {
                        return Err(owner_down());
                    }
                    if !seen.insert(cell.group.clone()) {
                        return Err(owner_down());
                    }
                    if cell.count < MIN_CELL {
                        suppressed = true;
                        continue;
                    }
                    if kept.len() >= cap {
                        suppressed = true;
                        continue;
                    }
                    kept.push(cell);
                }
                Ok(Answer::Cells(Cells {
                    items: kept,
                    suppressed,
                }))
            }
            _ => Err(owner_down()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
    use std::sync::Mutex;
    use std::task::{Context, Poll, Waker};

    struct FixedClock(i64);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    struct StepClock {
        current: AtomicI64,
        step: i64,
    }

    impl StepClock {
        fn new(start: i64, step: i64) -> Self {
            Self {
                current: AtomicI64::new(start),
                step,
            }
        }
    }

    impl Clock for StepClock {
        fn now(&self) -> TimestampMillis {
            let value = self.current.load(Ordering::SeqCst);
            self.current.store(value + self.step, Ordering::SeqCst);
            TimestampMillis::new(value)
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        let mut context = Context::from_waker(Waker::noop());
        match std::pin::pin!(future).poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("fixture future must complete immediately"),
        }
    }

    #[derive(Default)]
    struct Counts {
        menu: AtomicUsize,
        record: AtomicUsize,
        field: AtomicUsize,
        owner: AtomicUsize,
    }

    struct Fix {
        counts: Arc<Counts>,
        menu_admitted: bool,
        record_admitted: bool,
        record_company: String,
        menu_holding: String,
        record_holding: String,
        menu_version: i64,
        record_version: i64,
        menu_fields: BTreeMap<String, MenuField>,
        decisions: BTreeMap<String, Decision>,
        record_branch: Option<String>,
        record_department: Option<String>,
        second_menu_admitted: Option<bool>,
        second_record_admitted: Option<bool>,
        second_record_branch: Option<Option<String>>,
        second_record_department: Option<Option<String>>,
        second_decisions: Option<BTreeMap<String, Decision>>,
        second_menu_version: Option<i64>,
        second_record_version: Option<i64>,
        menu_definition_version: i64,
        second_menu_definition_version: Option<i64>,
        effective_at: i64,
        second_effective_at: Option<i64>,
        admitted_log: Arc<Mutex<Vec<Admitted>>>,
        reply_rows: Vec<BTreeMap<String, Val>>,
        reply_cells: Vec<Cell>,
        reply_is_cells: bool,
    }

    impl Fix {
        fn broker(&self) -> Broker {
            let mut owners: BTreeMap<Target, Arc<dyn OwnerQuery>> = BTreeMap::new();
            owners.insert(
                target(),
                Arc::new(Fix {
                    counts: self.counts.clone(),
                    menu_admitted: self.menu_admitted,
                    record_admitted: self.record_admitted,
                    record_company: self.record_company.clone(),
                    menu_holding: self.menu_holding.clone(),
                    record_holding: self.record_holding.clone(),
                    menu_version: self.menu_version,
                    record_version: self.record_version,
                    menu_fields: self.menu_fields.clone(),
                    decisions: self.decisions.clone(),
                    record_branch: self.record_branch.clone(),
                    record_department: self.record_department.clone(),
                    second_menu_admitted: self.second_menu_admitted,
                    second_record_admitted: self.second_record_admitted,
                    second_record_branch: self.second_record_branch.clone(),
                    second_record_department: self.second_record_department.clone(),
                    second_decisions: self.second_decisions.clone(),
                    second_menu_version: self.second_menu_version,
                    second_record_version: self.second_record_version,
                    menu_definition_version: self.menu_definition_version,
                    second_menu_definition_version: self.second_menu_definition_version,
                    effective_at: self.effective_at,
                    second_effective_at: self.second_effective_at,
                    admitted_log: self.admitted_log.clone(),
                    reply_rows: self.reply_rows.clone(),
                    reply_cells: self.reply_cells.clone(),
                    reply_is_cells: self.reply_is_cells,
                }),
            );
            Broker::new(owners)
        }
    }

    impl MenuAuth for Fix {
        fn menu<'a>(&'a self, _actor: &'a Actor, _target: &'a Target) -> Fut<'a, MenuFacts> {
            let call = self.counts.menu.fetch_add(1, Ordering::SeqCst) + 1;
            let admitted = if call >= 2 {
                self.second_menu_admitted.unwrap_or(self.menu_admitted)
            } else {
                self.menu_admitted
            };
            let version = if call >= 2 {
                self.second_menu_version.unwrap_or(self.menu_version)
            } else {
                self.menu_version
            };
            let menu_version = if call >= 2 {
                self.second_menu_definition_version
                    .unwrap_or(self.menu_definition_version)
            } else {
                self.menu_definition_version
            };
            Box::pin(async move {
                Ok(MenuFacts {
                    admitted,
                    holding_id: self.menu_holding.clone(),
                    company_id: "c1".to_string(),
                    version,
                    menu_version,
                    fields: self.menu_fields.clone(),
                })
            })
        }
    }

    impl RecordAuth for Fix {
        fn record<'a>(&'a self, _actor: &'a Actor, _target: &'a Target) -> Fut<'a, RecordFacts> {
            let call = self.counts.record.fetch_add(1, Ordering::SeqCst) + 1;
            let admitted = if call >= 2 {
                self.second_record_admitted.unwrap_or(self.record_admitted)
            } else {
                self.record_admitted
            };
            let branch_id = if call >= 2 {
                self.second_record_branch
                    .clone()
                    .unwrap_or_else(|| self.record_branch.clone())
            } else {
                self.record_branch.clone()
            };
            let department_id = if call >= 2 {
                self.second_record_department
                    .clone()
                    .unwrap_or_else(|| self.record_department.clone())
            } else {
                self.record_department.clone()
            };
            let version = if call >= 2 {
                self.second_record_version.unwrap_or(self.record_version)
            } else {
                self.record_version
            };
            Box::pin(async move {
                Ok(RecordFacts {
                    admitted,
                    holding_id: self.record_holding.clone(),
                    company_id: self.record_company.clone(),
                    branch_id,
                    department_id,
                    version,
                })
            })
        }
    }

    impl FieldAuth for Fix {
        fn field<'a>(
            &'a self,
            _actor: &'a Actor,
            _target: &'a Target,
            _now: i64,
        ) -> Fut<'a, FieldFacts> {
            let call = self.counts.field.fetch_add(1, Ordering::SeqCst) + 1;
            let decisions = if call >= 2 {
                self.second_decisions
                    .clone()
                    .unwrap_or_else(|| self.decisions.clone())
            } else {
                self.decisions.clone()
            };
            let effective_at = if call >= 2 {
                self.second_effective_at.unwrap_or(self.effective_at)
            } else {
                self.effective_at
            };
            Box::pin(async move {
                Ok(FieldFacts {
                    decisions,
                    effective_at,
                })
            })
        }
    }

    impl OwnerQuery for Fix {
        fn query<'a>(&'a self, admitted: &'a Admitted) -> Fut<'a, OwnerReply> {
            self.counts.owner.fetch_add(1, Ordering::SeqCst);
            self.admitted_log
                .lock()
                .unwrap()
                .push(admitted.clone());
            let reply = if self.reply_is_cells {
                OwnerReply::Cells(self.reply_cells.clone())
            } else {
                OwnerReply::Rows(self.reply_rows.clone())
            };
            Box::pin(async move { Ok(reply) })
        }
    }

    fn target() -> Target {
        Target {
            app: "ops".to_string(),
            module: "visits".to_string(),
            record_type: "visit".to_string(),
        }
    }

    fn actor() -> Actor {
        Actor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: vec!["tech".to_string()],
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn text(value: &str) -> Val {
        Val::Text(value.to_string())
    }

    fn row(pairs: Vec<(&str, Val)>) -> BTreeMap<String, Val> {
        pairs
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect()
    }

    fn fix() -> Fix {
        let mut menu_fields: BTreeMap<String, MenuField> = BTreeMap::new();
        for name in ["title", "amount", "secret", "hidden"] {
            menu_fields.insert(
                name.to_string(),
                MenuField {
                    readable: true,
                    masked: false,
                },
            );
        }
        menu_fields.insert(
            "unreadable".to_string(),
            MenuField {
                readable: false,
                masked: false,
            },
        );
        let mut decisions: BTreeMap<String, Decision> = BTreeMap::new();
        decisions.insert("title".to_string(), Decision::Share);
        decisions.insert("amount".to_string(), Decision::Share);
        decisions.insert("secret".to_string(), Decision::Masked);
        decisions.insert("hidden".to_string(), Decision::Deny);
        decisions.insert("unreadable".to_string(), Decision::Share);
        Fix {
            counts: Arc::new(Counts::default()),
            menu_admitted: true,
            record_admitted: true,
            record_company: "c1".to_string(),
            menu_holding: "h1".to_string(),
            record_holding: "h1".to_string(),
            menu_version: 1,
            record_version: 1,
            record_branch: None,
            record_department: None,
            second_menu_admitted: None,
            second_record_admitted: None,
            second_record_branch: None,
            second_record_department: None,
            second_decisions: None,
            second_menu_version: None,
            second_record_version: None,
            menu_definition_version: 1,
            second_menu_definition_version: None,
            effective_at: 100,
            second_effective_at: None,
            admitted_log: Arc::new(Mutex::new(Vec::new())),
            menu_fields,
            decisions,
            reply_rows: vec![row(vec![
                ("title", text("Desk")),
                ("secret", Val::Int(9)),
                ("hidden", Val::Int(1)),
            ])],
            reply_cells: Vec::new(),
            reply_is_cells: false,
        }
    }

    fn rows_query(fields: Vec<&str>) -> Query {
        Query::new(
            target(),
            fields.into_iter().map(ToString::to_string).collect(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap()
    }

    fn agg_query(kind: AggKind, field: Option<&str>, group_by: Option<&str>) -> Query {
        Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind,
                field: field.map(ToString::to_string),
                group_by: group_by.map(ToString::to_string),
            }),
        )
        .unwrap()
    }

    fn run(fix: &Fix, query: &Query) -> Result<Answer, BusinessError> {
        block_on(fix.broker().run(fix, fix, fix, &actor(), query, &FixedClock(100)))
    }

    fn run_as(fix: &Fix, actor: &Actor, query: &Query) -> Result<Answer, BusinessError> {
        block_on(fix.broker().run(fix, fix, fix, actor, query, &FixedClock(100)))
    }

    fn run_clock(
        fix: &Fix,
        actor: &Actor,
        query: &Query,
        clock: &(dyn Clock + Sync),
    ) -> Result<Answer, BusinessError> {
        block_on(fix.broker().run(fix, fix, fix, actor, query, clock))
    }

    fn rows(answer: Result<Answer, BusinessError>) -> Vec<Row> {
        match answer {
            Ok(Answer::Rows(rows)) => rows,
            Ok(Answer::Cells(_)) => panic!("expected rows"),
            Err(error) => panic!("expected rows, got {}", error.code),
        }
    }

    fn cells(answer: Result<Answer, BusinessError>) -> Cells {
        match answer {
            Ok(Answer::Cells(cells)) => cells,
            Ok(Answer::Rows(_)) => panic!("expected cells"),
            Err(error) => panic!("expected cells, got {}", error.code),
        }
    }

    fn code(answer: Result<Answer, BusinessError>) -> &'static str {
        match answer {
            Ok(_) => panic!("expected error"),
            Err(error) => error.code,
        }
    }

    #[test]
    fn rows_strip_unplanned_and_mask_masked_fields() {
        let fix = fix();
        let out = rows(run(&fix, &rows_query(vec!["title", "secret"])));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].values.get("title"), Some(&text("Desk")));
        assert_eq!(out[0].values.get("secret"), Some(&Val::Null));
        assert!(!out[0].values.contains_key("hidden"));
        assert!(out[0].masked.contains("secret"));
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn authorities_are_reread_before_and_after_every_owner_query() {
        let fix = fix();
        let query = rows_query(vec!["title"]);
        let _ = rows(run(&fix, &query));
        let _ = rows(run(&fix, &query));
        assert_eq!(fix.counts.menu.load(Ordering::SeqCst), 4);
        assert_eq!(fix.counts.record.load(Ordering::SeqCst), 4);
        assert_eq!(fix.counts.field.load(Ordering::SeqCst), 4);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn menu_denial_blocks_owner_and_later_authorities() {
        let mut fix = fix();
        fix.menu_admitted = false;
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(fix.counts.record.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn record_denial_blocks_owner_before_field_read() {
        let mut fix = fix();
        fix.record_admitted = false;
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.field.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn record_company_mismatch_is_denied() {
        let mut fix = fix();
        fix.record_company = "c2".to_string();
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn denied_missing_and_unreadable_projections_are_rejected() {
        let fix = fix();
        assert_eq!(
            code(run(&fix, &rows_query(vec!["hidden"]))),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        assert_eq!(
            code(run(&fix, &rows_query(vec!["offmenu"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(
            code(run(&fix, &rows_query(vec!["unreadable"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn masked_filter_and_sort_fields_are_rejected() {
        let fix = fix();
        let filtered = Query::new(
            target(),
            vec!["title".to_string()],
            vec![Filter {
                field: "secret".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(9)],
            }],
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(code(run(&fix, &filtered)), "WORKSPACE_QUERY_FIELD_DENIED");
        let sorted = Query::new(
            target(),
            vec!["secret".to_string()],
            Vec::new(),
            vec![Sort {
                field: "secret".to_string(),
                descending: false,
            }],
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(code(run(&fix, &sorted)), "WORKSPACE_QUERY_FIELD_DENIED");
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn grouped_aggregate_suppresses_small_cells() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![
            Cell {
                group: Some(text("A")),
                count: 3,
                value: None,
            },
            Cell {
                group: Some(text("B")),
                count: 9,
                value: None,
            },
        ];
        let query = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: Some("title".to_string()),
            }),
        )
        .unwrap();
        let out = cells(run(&fix, &query));
        assert_eq!(out.items.len(), 1);
        assert_eq!(out.items[0].group, Some(text("B")));
        assert!(out.suppressed);
    }

    #[test]
    fn ungrouped_small_aggregate_is_fully_suppressed() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![Cell {
            group: None,
            count: 2,
            value: Some(Val::Int(50)),
        }];
        let query = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Sum,
                field: Some("amount".to_string()),
                group_by: None,
            }),
        )
        .unwrap();
        let out = cells(run(&fix, &query));
        assert!(out.items.is_empty());
        assert!(out.suppressed);
    }

    #[test]
    fn aggregate_over_masked_measure_group_or_filter_is_denied() {
        let fix = fix();
        let measure = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Sum,
                field: Some("secret".to_string()),
                group_by: None,
            }),
        )
        .unwrap();
        assert_eq!(
            code(run(&fix, &measure)),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let group = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: Some("secret".to_string()),
            }),
        )
        .unwrap();
        assert_eq!(code(run(&fix, &group)), "WORKSPACE_QUERY_AGGREGATE_DENIED");
        let filtered = Query::new(
            target(),
            Vec::new(),
            vec![Filter {
                field: "secret".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(9)],
            }],
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: None,
            }),
        )
        .unwrap();
        assert_eq!(
            code(run(&fix, &filtered)),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn unknown_owner_and_reply_mismatch_fail_closed() {
        let fix = fix();
        let empty = Broker::new(BTreeMap::new());
        let blocked = block_on(
            empty.run(&fix, &fix, &fix, &actor(), &rows_query(vec!["title"]), &FixedClock(100)),
        );
        assert_eq!(code(blocked), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        let agg = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: None,
            }),
        )
        .unwrap();
        assert_eq!(code(run(&fix, &agg)), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
    }

    #[test]
    fn invalid_actor_fails_before_any_authority_read() {
        let fix = fix();
        let mut bad = actor();
        bad.company_id.clear();
        let blocked = block_on(fix.broker().run(
            &fix,
            &fix,
            &fix,
            &bad,
            &rows_query(vec!["title"]),
            &FixedClock(100),
        ));
        assert_eq!(code(blocked), "WORKSPACE_QUERY_INVALID");
        assert_eq!(fix.counts.menu.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_menu_revocation_after_owner_query_blocks_rows() {
        let mut fix = fix();
        fix.second_menu_admitted = Some(false);
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_record_revocation_after_owner_query_blocks_chart() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![Cell {
            group: Some(text("B")),
            count: 9,
            value: None,
        }];
        fix.second_record_admitted = Some(false);
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_record_scope_change_after_owner_query_blocks_rows() {
        let mut fix = fix();
        let mut trusted = actor();
        trusted.org_wide = true;
        fix.record_branch = Some("b1".to_string());
        fix.second_record_branch = Some(Some("b2".to_string()));
        assert_eq!(
            code(run_as(&fix, &trusted, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
        let log = fix.admitted_log.lock().unwrap();
        assert_eq!(log[0].branch_id.as_deref(), Some("b1"));
        assert!(log[0].org_wide);
        assert_eq!(log[0].record_version, 1);
    }

    #[test]
    fn stale_field_masking_after_owner_query_masks_rows() {
        let mut fix = fix();
        let mut second = fix.decisions.clone();
        second.insert("title".to_string(), Decision::Masked);
        fix.second_decisions = Some(second);
        let out = rows(run(&fix, &rows_query(vec!["title"])));
        assert_eq!(out[0].values.get("title"), Some(&Val::Null));
        assert!(out[0].masked.contains("title"));
    }

    #[test]
    fn newly_shared_field_stays_masked_on_stale_reply() {
        let mut fix = fix();
        let mut second = fix.decisions.clone();
        second.insert("secret".to_string(), Decision::Share);
        fix.second_decisions = Some(second);
        let out = rows(run(&fix, &rows_query(vec!["secret"])));
        assert_eq!(out[0].values.get("secret"), Some(&Val::Null));
        assert!(out[0].masked.contains("secret"));
    }

    #[test]
    fn stale_measure_masking_after_owner_query_blocks_chart() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: Some(Val::Int(50)),
        }];
        let mut second = fix.decisions.clone();
        second.insert("amount".to_string(), Decision::Masked);
        fix.second_decisions = Some(second);
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Sum, Some("amount"), None))),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
    }

    #[test]
    fn aggregate_on_redacted_fields_is_denied_through_broker() {
        let fix = fix();
        for (query, expected) in [
            (
                agg_query(AggKind::Min, Some("secret"), None),
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                agg_query(AggKind::Max, Some("secret"), None),
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                agg_query(AggKind::Sum, Some("hidden"), None),
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                agg_query(AggKind::Count, None, Some("hidden")),
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                agg_query(AggKind::Sum, Some("offmenu"), None),
                "WORKSPACE_QUERY_MENU_DENIED",
            ),
            (
                agg_query(AggKind::Count, None, Some("offmenu")),
                "WORKSPACE_QUERY_MENU_DENIED",
            ),
        ] {
            assert_eq!(code(run(&fix, &query)), expected);
        }
        for (field, op, values, expected) in [
            (
                "secret",
                Op::Gt,
                vec![Val::Int(1)],
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                "secret",
                Op::In,
                vec![Val::Int(1), Val::Int(2)],
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                "hidden",
                Op::Eq,
                vec![Val::Int(1)],
                "WORKSPACE_QUERY_AGGREGATE_DENIED",
            ),
            (
                "offmenu",
                Op::Eq,
                vec![Val::Int(1)],
                "WORKSPACE_QUERY_MENU_DENIED",
            ),
        ] {
            let query = Query::new(
                target(),
                Vec::new(),
                vec![Filter {
                    field: field.to_string(),
                    op,
                    values,
                }],
                Vec::new(),
                10,
                0,
                Some(Agg {
                    kind: AggKind::Count,
                    field: None,
                    group_by: None,
                }),
            )
            .unwrap();
            assert_eq!(code(run(&fix, &query)), expected);
        }
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn menu_masked_field_is_denied_for_aggregate_and_sort_through_broker() {
        let mut fix = fix();
        fix.menu_fields.insert(
            "menumasked".to_string(),
            MenuField {
                readable: true,
                masked: true,
            },
        );
        fix.decisions
            .insert("menumasked".to_string(), Decision::Share);
        for query in [
            agg_query(AggKind::Sum, Some("menumasked"), None),
            agg_query(AggKind::Count, None, Some("menumasked")),
        ] {
            assert_eq!(
                code(run(&fix, &query)),
                "WORKSPACE_QUERY_AGGREGATE_DENIED"
            );
        }
        let filtered = Query::new(
            target(),
            Vec::new(),
            vec![Filter {
                field: "menumasked".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            }],
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: None,
            }),
        )
        .unwrap();
        assert_eq!(
            code(run(&fix, &filtered)),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        let sorted = Query::new(
            target(),
            vec!["menumasked".to_string()],
            Vec::new(),
            vec![Sort {
                field: "menumasked".to_string(),
                descending: false,
            }],
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(code(run(&fix, &sorted)), "WORKSPACE_QUERY_FIELD_DENIED");
        let row_filtered = Query::new(
            target(),
            vec!["title".to_string()],
            vec![Filter {
                field: "menumasked".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            }],
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(
            code(run(&fix, &row_filtered)),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn stale_masking_of_group_filter_and_sort_blocks_delivery_through_broker() {
        let mut grouped = fix();
        grouped.reply_is_cells = true;
        grouped.reply_cells = vec![Cell {
            group: Some(text("B")),
            count: 9,
            value: None,
        }];
        let mut second = grouped.decisions.clone();
        second.insert("title".to_string(), Decision::Masked);
        grouped.second_decisions = Some(second);
        assert_eq!(
            code(run(
                &grouped,
                &agg_query(AggKind::Count, None, Some("title"))
            )),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        assert_eq!(grouped.counts.owner.load(Ordering::SeqCst), 1);
        let mut filtered = fix();
        filtered.reply_is_cells = true;
        filtered.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: None,
        }];
        let mut second = filtered.decisions.clone();
        second.insert("amount".to_string(), Decision::Masked);
        filtered.second_decisions = Some(second);
        let query = Query::new(
            target(),
            Vec::new(),
            vec![Filter {
                field: "amount".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(5)],
            }],
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: None,
            }),
        )
        .unwrap();
        assert_eq!(
            code(run(&filtered, &query)),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        assert_eq!(filtered.counts.owner.load(Ordering::SeqCst), 1);
        let mut sorted = fix();
        let mut second = sorted.decisions.clone();
        second.insert("title".to_string(), Decision::Masked);
        sorted.second_decisions = Some(second);
        let query = Query::new(
            target(),
            vec!["title".to_string()],
            Vec::new(),
            vec![Sort {
                field: "title".to_string(),
                descending: false,
            }],
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(
            code(run(&sorted, &query)),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        assert_eq!(sorted.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn rows_are_capped_at_the_query_limit() {
        let mut fix = fix();
        fix.reply_rows = (0..150)
            .map(|index| row(vec![("title", text(&format!("t{index}")))]))
            .collect();
        let query = Query::new(
            target(),
            vec!["title".to_string()],
            Vec::new(),
            Vec::new(),
            MAX_LIMIT,
            0,
            None,
        )
        .unwrap();
        assert_eq!(rows(run(&fix, &query)).len(), MAX_LIMIT as usize);
    }

    #[test]
    fn record_scope_outside_actor_scope_is_denied() {
        let mut fix = fix();
        let mut scoped = actor();
        scoped.branch_id = Some("b1".to_string());
        scoped.department_id = Some("d1".to_string());
        scoped.assignment_scope = WorkScopeKind::Branch;
        scoped.assignment_scope_node_id = Some("b1".to_string());
        scoped.org_wide = false;
        fix.record_branch = Some("b2".to_string());
        fix.record_department = Some("d1".to_string());
        assert_eq!(
            code(run_as(&fix, &scoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.field.load(Ordering::SeqCst), 0);
        fix.record_branch = Some("b1".to_string());
        fix.record_department = Some("d2".to_string());
        assert_eq!(
            code(run_as(&fix, &scoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        fix.record_department = None;
        assert_eq!(
            code(run_as(&fix, &scoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
        fix.record_department = Some("d1".to_string());
        assert_eq!(
            rows(run_as(&fix, &scoped, &rows_query(vec!["title"]))).len(),
            1
        );
    }

    #[test]
    fn chart_reply_shape_mismatch_fails_closed() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![Cell {
            group: Some(text("A")),
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, None))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: Some(text("A")),
            count: 9,
            value: Some(Val::Int(7)),
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: Some(Val::Bool(true)),
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Sum, Some("amount"), None))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Sum, Some("amount"), None))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: Some(text(&"x".repeat(MAX_TEXT_LEN + 1))),
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn rows_reject_invalid_planned_values() {
        let mut fix = fix();
        fix.reply_rows = vec![row(vec![("title", text(&"x".repeat(MAX_TEXT_LEN + 1)))])];
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows = vec![row(vec![("title", text("a\0b"))])];
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn rows_missing_planned_field_fails_closed() {
        let mut fix = fix();
        fix.reply_rows = vec![row(vec![("title", text("Desk"))])];
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title", "secret"]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn rows_violating_projected_filter_identity_fails_closed() {
        let mut fix = fix();
        let query = Query::new(
            target(),
            vec!["title".to_string(), "amount".to_string()],
            vec![Filter {
                field: "amount".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            }],
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap();
        fix.reply_rows = vec![row(vec![
            ("title", text("Desk")),
            ("amount", Val::Int(1)),
        ])];
        assert_eq!(
            rows(run(&fix, &query))[0].values.get("amount"),
            Some(&Val::Int(1))
        );
        fix.reply_rows = vec![row(vec![
            ("title", text("Desk")),
            ("amount", Val::Int(2)),
        ])];
        assert_eq!(code(run(&fix, &query)), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        let in_query = Query::new(
            target(),
            vec!["title".to_string(), "amount".to_string()],
            vec![Filter {
                field: "title".to_string(),
                op: Op::In,
                values: vec![text("Desk")],
            }],
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap();
        fix.reply_rows = vec![row(vec![
            ("title", text("Other")),
            ("amount", Val::Int(1)),
        ])];
        assert_eq!(
            code(run(&fix, &in_query)),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn rows_violating_approved_sort_order_fails_closed() {
        fn sorted_query(sorts: Vec<(bool, &str)>) -> Query {
            Query::new(
                target(),
                vec!["title".to_string(), "amount".to_string()],
                Vec::new(),
                sorts
                    .into_iter()
                    .map(|(descending, field)| Sort {
                        field: field.to_string(),
                        descending,
                    })
                    .collect(),
                10,
                0,
                None,
            )
            .unwrap()
        }
        let mut fix = fix();
        fix.reply_rows = vec![
            row(vec![("title", text("Desk")), ("amount", Val::Int(2))]),
            row(vec![("title", text("Chair")), ("amount", Val::Int(1))]),
        ];
        assert_eq!(
            code(run(&fix, &sorted_query(vec![(false, "amount")]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
        fix.reply_rows.reverse();
        assert_eq!(rows(run(&fix, &sorted_query(vec![(false, "amount")]))).len(), 2);
        assert_eq!(
            code(run(&fix, &sorted_query(vec![(true, "amount")]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows = vec![
            row(vec![("title", text("B")), ("amount", Val::Int(1))]),
            row(vec![("title", text("A")), ("amount", Val::Int(1))]),
        ];
        assert_eq!(
            code(run(
                &fix,
                &sorted_query(vec![(false, "amount"), (false, "title")])
            )),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows.reverse();
        assert_eq!(
            rows(run(
                &fix,
                &sorted_query(vec![(false, "amount"), (false, "title")])
            ))
            .len(),
            2
        );
        fix.reply_rows = vec![
            row(vec![("title", text("Desk")), ("amount", Val::Null)]),
            row(vec![("title", text("Chair")), ("amount", Val::Int(1))]),
        ];
        assert_eq!(
            code(run(&fix, &sorted_query(vec![(false, "amount")]))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows.reverse();
        assert_eq!(rows(run(&fix, &sorted_query(vec![(false, "amount")]))).len(), 2);
    }

    #[test]
    fn crm_stage_status_filters_follow_owner_coalesce_semantics() {
        fn crm_run(fix: &Fix, query: &Query) -> Result<Answer, BusinessError> {
            let mut broker = fix.broker();
            let owner = broker.owners.values().next().unwrap().clone();
            broker
                .owners
                .insert(super::crm::CrmOwnerQuery::target(), owner);
            block_on(broker.run(fix, fix, fix, &actor(), query, &FixedClock(100)))
        }
        fn crm_query(fields: Vec<&str>, field: &str, value: &str) -> Query {
            Query::new(
                super::crm::CrmOwnerQuery::target(),
                fields.into_iter().map(ToString::to_string).collect(),
                vec![Filter {
                    field: field.to_string(),
                    op: Op::Eq,
                    values: vec![text(value)],
                }],
                Vec::new(),
                10,
                0,
                None,
            )
            .unwrap()
        }
        let mut fix = fix();
        for name in ["stage", "status"] {
            fix.menu_fields.insert(
                name.to_string(),
                MenuField {
                    readable: true,
                    masked: false,
                },
            );
            fix.decisions.insert(name.to_string(), Decision::Share);
        }
        fix.reply_rows = vec![row(vec![("stage", Val::Null)])];
        assert_eq!(
            rows(crm_run(&fix, &crm_query(vec!["stage"], "stage", "open"))).len(),
            1
        );
        fix.reply_rows = vec![row(vec![("status", text("qualified"))])];
        assert_eq!(
            rows(crm_run(
                &fix,
                &crm_query(vec!["status"], "status", "discovery")
            ))
            .len(),
            1
        );
        fix.reply_rows = vec![row(vec![
            ("stage", text("discovery")),
            ("status", text("qualified")),
        ])];
        assert_eq!(
            rows(crm_run(
                &fix,
                &crm_query(vec!["stage", "status"], "status", "discovery")
            ))
            .len(),
            1
        );
        fix.reply_rows = vec![row(vec![
            ("stage", Val::Null),
            ("status", text("open")),
        ])];
        assert_eq!(
            rows(crm_run(
                &fix,
                &crm_query(vec!["stage", "status"], "stage", "open")
            ))
            .len(),
            1
        );
        fix.reply_rows = vec![row(vec![("stage", text("closed"))])];
        assert_eq!(
            rows(crm_run(&fix, &crm_query(vec!["stage"], "stage", ""))).len(),
            1
        );
        fix.reply_rows = vec![row(vec![
            ("stage", text("closed")),
            ("status", text("qualified")),
        ])];
        assert_eq!(
            code(crm_run(
                &fix,
                &crm_query(vec!["stage", "status"], "stage", "open")
            )),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows = vec![row(vec![("stage", text("closed"))])];
        assert_eq!(
            code(crm_run(&fix, &crm_query(vec!["stage"], "stage", "open"))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_rows = vec![row(vec![
            ("stage", Val::Null),
            ("status", text("open")),
        ])];
        assert_eq!(
            code(crm_run(
                &fix,
                &crm_query(vec!["stage", "status"], "status", "discovery")
            )),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn query_constructor_enforces_bounds() {
        let bad = |query: Result<Query, BusinessError>| {
            assert_eq!(query.unwrap_err().code, "WORKSPACE_QUERY_INVALID");
        };
        bad(Query::new(
            target(),
            vec!["title".into()],
            Vec::new(),
            Vec::new(),
            0,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            Vec::new(),
            Vec::new(),
            101,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            Vec::new(),
            Vec::new(),
            10,
            10_001,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into(), "title".into()],
            Vec::new(),
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            (0..33).map(|index| format!("f{index}")).collect(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            Vec::new(),
            vec![Sort {
                field: "amount".into(),
                descending: false,
            }],
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            vec![Filter {
                field: "title".into(),
                op: Op::In,
                values: Vec::new(),
            }],
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            vec![Filter {
                field: "amount".into(),
                op: Op::Gt,
                values: vec![Val::Null],
            }],
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            vec![Filter {
                field: "amount".into(),
                op: Op::In,
                values: (0..51).map(Val::Int).collect(),
            }],
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Sum,
                field: None,
                group_by: None,
            }),
        ));
        bad(Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: Some("amount".into()),
                group_by: None,
            }),
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: None,
            }),
        ));
        assert!(
            Query::new(
                target(),
                vec!["title".into()],
                vec![Filter {
                    field: "title".into(),
                    op: Op::Eq,
                    values: vec![Val::Null],
                }],
                Vec::new(),
                10,
                0,
                None,
            )
            .is_ok()
        );
    }

    #[test]
    fn expired_actor_fails_before_any_authority_read() {
        let fix = fix();
        let mut stale = actor();
        stale.expires_at = 100;
        assert_eq!(
            code(run_as(&fix, &stale, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_CONTEXT_EXPIRED"
        );
        assert_eq!(fix.counts.menu.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn holding_mismatch_is_denied_at_menu_and_record() {
        let mut fix = fix();
        fix.menu_holding = "h2".to_string();
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        fix.menu_holding = "h1".to_string();
        fix.record_holding = "h2".to_string();
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn admitted_carries_actor_identity_roles_and_prepared_at() {
        let fix = fix();
        let _ = rows(run(&fix, &rows_query(vec!["title"])));
        let log = fix.admitted_log.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].user_id, "u1");
        assert_eq!(log[0].holding_id, "h1");
        assert_eq!(log[0].session_id, "s1");
        assert_eq!(log[0].roles, vec!["tech".to_string()]);
        assert_eq!(log[0].identity_version, 1);
        assert_eq!(log[0].assignment_id, "a1");
        assert_eq!(log[0].assignment_version, 1);
        assert_eq!(log[0].assignment_scope, WorkScopeKind::Holding);
        assert_eq!(log[0].assignment_scope_node_id, None);
        assert_eq!(log[0].prepared_at, 100);
        assert!(log[0].org_wide);
        assert_eq!(log[0].record_version, 1);
    }

    #[test]
    fn scope_ok_never_widens_an_unscoped_actor_without_trusted_org_wide() {
        assert!(!scope_ok(None, Some("b1"), false));
        assert!(scope_ok(None, Some("b1"), true));
        assert!(!scope_ok(None, Some("b 1"), true));
        assert!(scope_ok(None, None, false));
        assert!(scope_ok(Some("b1"), Some("b1"), false));
        assert!(!scope_ok(Some("b1"), Some("b2"), true));
        assert!(!scope_ok(Some("b1"), None, true));
    }

    #[test]
    fn unscoped_actor_without_trusted_org_wide_is_denied_branch_and_department_grants() {
        let mut fix = fix();
        let mut unscoped = actor();
        unscoped.org_wide = false;
        fix.record_branch = Some("b1".to_string());
        assert_eq!(
            code(run_as(&fix, &unscoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.field.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
        fix.record_branch = None;
        fix.record_department = Some("d1".to_string());
        assert_eq!(
            code(run_as(&fix, &unscoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.field.load(Ordering::SeqCst), 0);
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn trusted_org_wide_actor_rejects_malformed_grant_and_keeps_valid_snapshot() {
        let mut fix = fix();
        let mut trusted = actor();
        trusted.org_wide = true;
        fix.record_branch = Some("b 1".to_string());
        assert_eq!(
            code(run_as(&fix, &trusted, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
        fix.record_branch = Some("b1".to_string());
        fix.record_department = Some("d1".to_string());
        assert_eq!(
            rows(run_as(&fix, &trusted, &rows_query(vec!["title"]))).len(),
            1
        );
        let log = fix.admitted_log.lock().unwrap();
        assert_eq!(log.len(), 1);
        assert_eq!(log[0].branch_id.as_deref(), Some("b1"));
        assert_eq!(log[0].department_id.as_deref(), Some("d1"));
        assert!(log[0].org_wide);
        assert_eq!(log[0].record_version, 1);
    }

    #[test]
    fn trusted_org_wide_grant_revoked_after_owner_query_blocks_delivery() {
        let mut fix = fix();
        let mut trusted = actor();
        trusted.org_wide = true;
        fix.record_branch = Some("b1".to_string());
        fix.second_record_branch = Some(None);
        assert_eq!(
            code(run_as(&fix, &trusted, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stale_record_department_change_after_owner_query_blocks_rows() {
        let mut fix = fix();
        let mut scoped = actor();
        scoped.branch_id = Some("b1".to_string());
        scoped.department_id = Some("d1".to_string());
        scoped.assignment_scope = WorkScopeKind::Branch;
        scoped.assignment_scope_node_id = Some("b1".to_string());
        scoped.org_wide = false;
        fix.record_branch = Some("b1".to_string());
        fix.record_department = Some("d1".to_string());
        fix.second_record_department = Some(Some("d2".to_string()));
        assert_eq!(
            code(run_as(&fix, &scoped, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
        let log = fix.admitted_log.lock().unwrap();
        assert_eq!(log[0].department_id.as_deref(), Some("d1"));
        assert!(!log[0].org_wide);
    }

    #[test]
    fn unbound_menu_and_record_versions_are_denied_before_owner() {
        let mut record = fix();
        record.record_version = 0;
        assert_eq!(
            code(run(&record, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(record.counts.field.load(Ordering::SeqCst), 0);
        assert_eq!(record.counts.owner.load(Ordering::SeqCst), 0);
        let mut menu = fix();
        menu.menu_version = 0;
        assert_eq!(
            code(run(&menu, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(menu.counts.record.load(Ordering::SeqCst), 0);
        assert_eq!(menu.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn regressed_authority_version_at_delivery_is_denied() {
        let mut menu = fix();
        menu.second_menu_version = Some(0);
        assert_eq!(
            code(run(&menu, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(menu.counts.owner.load(Ordering::SeqCst), 1);
        let mut record = fix();
        record.second_record_version = Some(0);
        assert_eq!(
            code(run(&record, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        let mut fix = fix();
        fix.second_effective_at = Some(90);
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
    }

    #[test]
    fn advanced_authority_version_at_delivery_is_denied() {
        let mut menu = fix();
        menu.second_menu_version = Some(2);
        assert_eq!(
            code(run(&menu, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(menu.counts.owner.load(Ordering::SeqCst), 1);
        let mut record = fix();
        record.second_record_version = Some(2);
        assert_eq!(
            code(run(&record, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_RECORD_DENIED"
        );
        assert_eq!(record.counts.owner.load(Ordering::SeqCst), 1);
        let mut fix = fix();
        fix.second_effective_at = Some(110);
        assert_eq!(
            code(run(&fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn menu_only_version_advance_after_owner_query_blocks_delivery() {
        let mut rows_fix = fix();
        rows_fix.second_menu_definition_version = Some(2);
        assert_eq!(
            code(run(&rows_fix, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(rows_fix.counts.owner.load(Ordering::SeqCst), 1);
        let mut chart_fix = fix();
        chart_fix.reply_is_cells = true;
        chart_fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: Some(Val::Int(50)),
        }];
        chart_fix.second_menu_definition_version = Some(2);
        assert_eq!(
            code(run(
                &chart_fix,
                &agg_query(AggKind::Sum, Some("amount"), None)
            )),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
        assert_eq!(chart_fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn actor_expiry_between_admission_and_delivery_blocks_rows() {
        let fix = fix();
        let mut short_lived = actor();
        short_lived.expires_at = 120;
        let clock = StepClock::new(100, 50);
        assert_eq!(
            code(run_clock(
                &fix,
                &short_lived,
                &rows_query(vec!["title"]),
                &clock
            )),
            "WORKSPACE_QUERY_CONTEXT_EXPIRED"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn aggregate_cell_shapes_are_strict_for_every_cell() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: Some(text("nine")),
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Sum, Some("amount"), None))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: Some(Val::Bool(true)),
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: Some(Val::Null),
            count: 9,
            value: None,
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: None,
            count: 2,
            value: Some(Val::Bool(true)),
        }];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Sum, Some("amount"), None))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![
            Cell {
                group: Some(text("A")),
                count: 9,
                value: None,
            },
            Cell {
                group: Some(text("A")),
                count: 9,
                value: None,
            },
        ];
        assert_eq!(
            code(run(&fix, &agg_query(AggKind::Count, None, Some("title")))),
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
        fix.reply_cells = vec![Cell {
            group: None,
            count: 9,
            value: Some(text("2026-01-01")),
        }];
        assert_eq!(
            cells(run(&fix, &agg_query(AggKind::Min, Some("title"), None))).items.len(),
            1
        );
    }

    #[test]
    fn aggregate_cells_honour_limit_and_signal_truncation() {
        let mut fix = fix();
        fix.reply_is_cells = true;
        fix.reply_cells = vec![
            Cell {
                group: Some(text("A")),
                count: 9,
                value: None,
            },
            Cell {
                group: Some(text("B")),
                count: 9,
                value: None,
            },
            Cell {
                group: Some(text("C")),
                count: 9,
                value: None,
            },
        ];
        let query = Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            2,
            0,
            Some(Agg {
                kind: AggKind::Count,
                field: None,
                group_by: Some("title".to_string()),
            }),
        )
        .unwrap();
        let out = cells(run(&fix, &query));
        assert_eq!(out.items.len(), 2);
        assert!(out.suppressed);
    }

    #[test]
    fn query_rejects_empty_projection_mixed_in_duplicate_filter_and_group_measure() {
        let bad = |query: Result<Query, BusinessError>| {
            assert_eq!(query.unwrap_err().code, "WORKSPACE_QUERY_INVALID");
        };
        bad(Query::new(target(), Vec::new(), Vec::new(), Vec::new(), 10, 0, None));
        bad(Query::new(
            target(),
            vec!["title".into()],
            vec![Filter {
                field: "amount".into(),
                op: Op::In,
                values: vec![Val::Int(1), text("a")],
            }],
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            vec!["title".into()],
            vec![
                Filter {
                    field: "title".into(),
                    op: Op::Eq,
                    values: vec![Val::Int(1)],
                },
                Filter {
                    field: "title".into(),
                    op: Op::Eq,
                    values: vec![Val::Int(1)],
                },
            ],
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            target(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            10,
            0,
            Some(Agg {
                kind: AggKind::Sum,
                field: Some("amount".into()),
                group_by: Some("amount".into()),
            }),
        ));
        bad(Query::new(
            target(),
            vec!["title!".into()],
            Vec::new(),
            Vec::new(),
            10,
            0,
            None,
        ));
        bad(Query::new(
            Target {
                app: "bad app".to_string(),
                module: "visits".to_string(),
                record_type: "visit".to_string(),
            },
            vec!["title".into()],
            Vec::new(),
            Vec::new(),
            10,
            0,
            None,
        ));
    }

    #[test]
    fn broker_rejects_or_drops_owner_targets_outside_the_charset() {
        let fix = fix();
        let broker = fix.broker();
        let any_owner = broker.owners.values().next().unwrap().clone();
        let bad_target = Target {
            app: "bad app".to_string(),
            module: "visits".to_string(),
            record_type: "visit".to_string(),
        };
        let mut owners: BTreeMap<Target, Arc<dyn OwnerQuery>> = BTreeMap::new();
        owners.insert(bad_target.clone(), any_owner.clone());
        assert_eq!(
            Broker::try_new(owners).err().unwrap().code,
            "WORKSPACE_QUERY_INVALID"
        );
        let mut owners: BTreeMap<Target, Arc<dyn OwnerQuery>> = BTreeMap::new();
        owners.insert(bad_target, any_owner);
        let dropped = Broker::new(owners);
        let blocked = block_on(dropped.run(
            &fix,
            &fix,
            &fix,
            &actor(),
            &rows_query(vec!["title"]),
            &FixedClock(100),
        ));
        assert_eq!(code(blocked), "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    use erpx_agent_server::public::supplementary_menu::{
        MenuField as OwnerMenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_agent_server::public::workspace_revision::{
        DocumentNode, NodePropValue, PageDocument,
    };

    struct FakePort {
        binding: Option<PublishedBinding>,
        fail: bool,
    }

    impl PublishedBindingPort for FakePort {
        fn load<'a>(
            &'a self,
            _company_id: &'a str,
            _key: &'a WorkspaceBindingKey,
        ) -> Fut<'a, Option<PublishedBinding>> {
            let binding = self.binding.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    Err(owner_down())
                } else {
                    Ok(binding)
                }
            })
        }
    }

    fn trusted_actor() -> TrustedActor {
        TrustedActor {
            user_id: "u1".to_string(),
            holding_id: "h1".to_string(),
            company_id: "c1".to_string(),
            branch_id: None,
            department_id: None,
            org_wide: true,
            session_id: "s1".to_string(),
            roles: BTreeSet::from(["tech".to_string()]),
            permissions: BTreeSet::from([
                "workspace.query.read".to_string(),
                format!("{MENU_VISIBLE_PREFIX}menu1"),
                MENU_MONEY_READ_PERMISSION.to_string(),
            ]),
            expires_at: 1000,
            identity_version: 1,
            assignment_id: "a1".to_string(),
            assignment_version: 1,
            assignment_scope: WorkScopeKind::Holding,
            assignment_scope_node_id: None,
        }
    }

    fn binding_key() -> WorkspaceBindingKey {
        WorkspaceBindingKey {
            workspace_id: "ws1".to_string(),
            menu_id: "menu1".to_string(),
        }
    }

    fn owner_field(
        name: &str,
        kind: MenuFieldKind,
        read_audience: Vec<String>,
        extension_field: &str,
    ) -> OwnerMenuField {
        OwnerMenuField {
            name: name.to_string(),
            label: name.to_string(),
            kind,
            required: false,
            validation: None,
            default: None,
            audience: Vec::new(),
            read_audience,
            export_audience: Vec::new(),
            extension_field: extension_field.to_string(),
        }
    }

    fn published_binding() -> PublishedBinding {
        let menu = MenuDefinition {
            id: "menu1".to_string(),
            company_id: "c1".to_string(),
            title: "Visits".to_string(),
            version: 1,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_records".to_string(),
            },
            fields: vec![
                owner_field(
                    "title",
                    MenuFieldKind::Text,
                    vec!["tech".to_string()],
                    "ext.title",
                ),
                owner_field(
                    "amount",
                    MenuFieldKind::Money,
                    vec!["tech".to_string()],
                    "ext.amount",
                ),
                owner_field(
                    "secret",
                    MenuFieldKind::Text,
                    vec!["managers".to_string()],
                    "ext.secret",
                ),
            ],
        };
        let mut field_node = DocumentNode {
            id: "node-title".to_string(),
            component: "menu_field_value".to_string(),
            field: Some("title".to_string()),
            label: Some("Title".to_string()),
            text: None,
            props: BTreeMap::new(),
            children: Vec::new(),
        };
        field_node
            .props
            .insert("show_empty".to_string(), NodePropValue::Boolean(false));
        field_node
            .props
            .insert("label".to_string(), NodePropValue::Text("Title".to_string()));
        let document = WorkspaceDocument {
            id: "ws1".to_string(),
            company_id: "c1".to_string(),
            title: "Visits workspace".to_string(),
            version: 1,
            state: MenuDefinitionState::Published,
            menu_id: "menu1".to_string(),
            pages: vec![PageDocument {
                id: "page-main".to_string(),
                title: "Main".to_string(),
                route: "ext/visits".to_string(),
                children: vec![DocumentNode {
                    id: "node-main".to_string(),
                    component: "section".to_string(),
                    field: None,
                    label: None,
                    text: None,
                    props: BTreeMap::new(),
                    children: vec![field_node],
                }],
            }],
        };
        PublishedBinding {
            key: binding_key(),
            company_id: "c1".to_string(),
            menu,
            document,
            approved_fields: BTreeSet::from([
                "ext.title".to_string(),
                "ext.amount".to_string(),
                "ext.secret".to_string(),
            ]),
            document_version: 1,
            pointer_version: 3,
            effective_at: 50,
        }
    }

    struct FakeLive {
        trusted: Option<TrustedActor>,
        fail: bool,
    }

    impl ActorAuthorityPort for FakeLive {
        fn resolve<'a>(&'a self, _actor: &'a Actor) -> Fut<'a, Option<TrustedActor>> {
            let trusted = self.trusted.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    Err(owner_down())
                } else {
                    Ok(trusted)
                }
            })
        }
    }

    fn authorizer(
        trusted: TrustedActor,
        binding: Option<PublishedBinding>,
        fail: bool,
    ) -> WorkspaceQueryAuthorizer {
        let mut bindings = BTreeMap::new();
        bindings.insert(target(), binding_key());
        WorkspaceQueryAuthorizer::new_with_live_authority(
            trusted.clone(),
            bindings,
            Arc::new(FakePort { binding, fail }),
            Arc::new(FakeLive {
                trusted: Some(trusted),
                fail: false,
            }),
        )
        .unwrap()
    }

    fn authorizer_with_live(
        trusted: TrustedActor,
        binding: Option<PublishedBinding>,
        live: Option<TrustedActor>,
    ) -> WorkspaceQueryAuthorizer {
        let mut bindings = BTreeMap::new();
        bindings.insert(target(), binding_key());
        WorkspaceQueryAuthorizer::new_with_live_authority(
            trusted,
            bindings,
            Arc::new(FakePort {
                binding,
                fail: false,
            }),
            Arc::new(FakeLive {
                trusted: live,
                fail: false,
            }),
        )
        .unwrap()
    }

    #[test]
    fn discovery_returns_only_authorized_fields_for_exact_identity() {
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let found = block_on(auth.discover(&actor(), &target(), &binding_key(), 100))
            .unwrap()
            .unwrap();
        assert_eq!(found.key, binding_key());
        assert_eq!(found.target, target());
        let names: Vec<&str> = found.fields.iter().map(|field| field.name.as_str()).collect();
        assert_eq!(names, ["title", "amount"]);
        assert!(!found.fields[0].masked);
        assert!(!found.fields[1].masked);
        assert_eq!(found.fields[0].kind, MenuFieldKind::Text);
        assert_eq!(found.fields[1].kind, MenuFieldKind::Money);
        let wrong_menu = WorkspaceBindingKey {
            workspace_id: "ws1".to_string(),
            menu_id: "menu2".to_string(),
        };
        assert!(
            block_on(auth.discover(&actor(), &target(), &wrong_menu, 100))
                .unwrap()
                .is_none()
        );
        let wrong_workspace = WorkspaceBindingKey {
            workspace_id: "ws2".to_string(),
            menu_id: "menu1".to_string(),
        };
        assert!(
            block_on(auth.discover(&actor(), &target(), &wrong_workspace, 100))
                .unwrap()
                .is_none()
        );
        let other_target = Target {
            app: "ops".to_string(),
            module: "people".to_string(),
            record_type: "person".to_string(),
        };
        assert!(
            block_on(auth.discover(&actor(), &other_target, &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let mut other_actor = actor();
        other_actor.user_id = "u2".to_string();
        assert!(
            block_on(auth.discover(&other_actor, &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn discovery_masks_money_and_denies_narrowed_permissions() {
        let mut no_money = trusted_actor();
        no_money.permissions.remove(MENU_MONEY_READ_PERMISSION);
        let auth = authorizer(no_money, Some(published_binding()), false);
        let found = block_on(auth.discover(&actor(), &target(), &binding_key(), 100))
            .unwrap()
            .unwrap();
        assert!(found
            .fields
            .iter()
            .find(|field| field.name == "amount")
            .unwrap()
            .masked);
        assert!(!found
            .fields
            .iter()
            .find(|field| field.name == "title")
            .unwrap()
            .masked);
        let mut no_visible = trusted_actor();
        no_visible
            .permissions
            .remove(&format!("{MENU_VISIBLE_PREFIX}menu1"));
        let denied = authorizer(no_visible, Some(published_binding()), false);
        assert!(
            block_on(denied.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let mut no_query = trusted_actor();
        no_query.permissions.remove("workspace.query.read");
        let denied = authorizer(no_query, Some(published_binding()), false);
        assert!(
            block_on(denied.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn discovery_denies_revoked_expired_unpublished_and_propagates_failure() {
        let revoked = authorizer_with_live(trusted_actor(), Some(published_binding()), None);
        assert!(
            block_on(revoked.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let mut bindings = BTreeMap::new();
        bindings.insert(target(), binding_key());
        let without_live = WorkspaceQueryAuthorizer::new(
            trusted_actor(),
            bindings,
            Arc::new(FakePort {
                binding: Some(published_binding()),
                fail: false,
            }),
        )
        .unwrap();
        assert!(
            block_on(without_live.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let expired = block_on(auth.discover(&actor(), &target(), &binding_key(), 1000))
            .unwrap_err();
        assert_eq!(expired.code, "WORKSPACE_QUERY_CONTEXT_EXPIRED");
        let mut draft = published_binding();
        draft.menu.state = MenuDefinitionState::Draft;
        let unpublished = authorizer(trusted_actor(), Some(draft), false);
        assert!(
            block_on(unpublished.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let failing = authorizer(trusted_actor(), None, true);
        let down = block_on(failing.discover(&actor(), &target(), &binding_key(), 100))
            .unwrap_err();
        assert_eq!(down.code, "WORKSPACE_QUERY_OWNER_UNAVAILABLE");
    }

    #[test]
    fn discovery_denies_tampered_labels_and_bindings_without_authorized_fields() {
        let mut tampered = published_binding();
        tampered.menu.fields[0].label = "Bad\u{1}label".to_string();
        let auth = authorizer(trusted_actor(), Some(tampered), false);
        assert!(
            block_on(auth.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
        let mut unavailable = published_binding();
        for field in &mut unavailable.menu.fields {
            field.read_audience = vec!["managers".to_string()];
        }
        let auth = authorizer(trusted_actor(), Some(unavailable), false);
        assert!(
            block_on(auth.discover(&actor(), &target(), &binding_key(), 100))
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn adapter_admits_trusted_visible_actor_with_publication_facts() {
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let menu = block_on(auth.menu(&actor(), &target())).unwrap();
        assert!(menu.admitted);
        assert_eq!(menu.version, 3);
        assert!(menu.fields["title"].readable);
        assert!(!menu.fields["title"].masked);
        assert!(menu.fields["amount"].readable);
        assert!(!menu.fields["amount"].masked);
        assert!(!menu.fields["secret"].readable);
        let record = block_on(auth.record(&actor(), &target())).unwrap();
        assert!(record.admitted);
        assert_eq!(record.version, 3);
        assert_eq!(record.company_id, "c1");
        let fields = block_on(auth.field(&actor(), &target(), 100)).unwrap();
        assert_eq!(fields.decisions["title"], Decision::Share);
        assert_eq!(fields.decisions["amount"], Decision::Share);
        assert_eq!(fields.decisions["secret"], Decision::Deny);
        assert_eq!(fields.effective_at, 50);
        let expired = block_on(auth.field(&actor(), &target(), 1000)).unwrap_err();
        assert_eq!(expired.code, "WORKSPACE_QUERY_CONTEXT_EXPIRED");
    }

    #[test]
    fn adapter_denies_without_visible_grant_or_query_permission() {
        let mut no_visible = trusted_actor();
        no_visible
            .permissions
            .remove(&format!("{MENU_VISIBLE_PREFIX}menu1"));
        let auth = authorizer(no_visible, Some(published_binding()), false);
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        let mut no_query = trusted_actor();
        no_query.permissions.remove("workspace.query.read");
        let auth = authorizer(no_query, Some(published_binding()), false);
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
        let mut no_money = trusted_actor();
        no_money.permissions.remove(MENU_MONEY_READ_PERMISSION);
        let auth = authorizer(no_money, Some(published_binding()), false);
        let menu = block_on(auth.menu(&actor(), &target())).unwrap();
        assert!(menu.fields["amount"].readable);
        assert!(menu.fields["amount"].masked);
        assert!(!menu.fields["secret"].readable);
        let fields = block_on(auth.field(&actor(), &target(), 100)).unwrap();
        assert_eq!(fields.decisions["amount"], Decision::Masked);
        assert_eq!(fields.decisions["title"], Decision::Share);
        assert_eq!(fields.decisions["secret"], Decision::Deny);
    }

    #[test]
    fn adapter_record_and_field_require_exact_visible_grant() {
        let mut other_menu = trusted_actor();
        other_menu
            .permissions
            .remove(&format!("{MENU_VISIBLE_PREFIX}menu1"));
        other_menu
            .permissions
            .insert(format!("{MENU_VISIBLE_PREFIX}menu2"));
        let auth = authorizer(other_menu, Some(published_binding()), false);
        assert!(!block_on(auth.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
    }

    #[test]
    fn adapter_denies_missing_unpublished_and_mismatched_actor() {
        let empty = match WorkspaceQueryAuthorizer::new(
            trusted_actor(),
            BTreeMap::new(),
            Arc::new(FakePort {
                binding: Some(published_binding()),
                fail: false,
            }),
        ) {
            Ok(_) => panic!("expected error"),
            Err(e) => e,
        };
        assert_eq!(empty.code, "WORKSPACE_QUERY_INVALID");
        let mut draft = published_binding();
        draft.menu.state = MenuDefinitionState::Draft;
        let auth = authorizer(trusted_actor(), Some(draft), false);
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let mut other = actor();
        other.user_id = "u2".to_string();
        assert!(!block_on(auth.menu(&other, &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&other, &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&other, &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
    }

    #[test]
    fn adapter_rejects_shared_key_and_mixed_workspace_bindings() {
        fn port() -> Arc<FakePort> {
            Arc::new(FakePort {
                binding: None,
                fail: false,
            })
        }
        fn other_target() -> Target {
            Target {
                app: "ops".to_string(),
                module: "people".to_string(),
                record_type: "person".to_string(),
            }
        }
        fn key(workspace_id: &str, menu_id: &str) -> WorkspaceBindingKey {
            WorkspaceBindingKey {
                workspace_id: workspace_id.to_string(),
                menu_id: menu_id.to_string(),
            }
        }
        let distinct = BTreeMap::from([
            (target(), key("ws1", "menu1")),
            (other_target(), key("ws1", "menu2")),
        ]);
        assert!(WorkspaceQueryAuthorizer::new(trusted_actor(), distinct, port()).is_ok());
        let shared = BTreeMap::from([
            (target(), key("ws1", "menu1")),
            (other_target(), key("ws1", "menu1")),
        ]);
        let shared = match WorkspaceQueryAuthorizer::new(trusted_actor(), shared, port()) {
            Ok(_) => panic!("expected error"),
            Err(e) => e,
        };
        assert_eq!(shared.code, "WORKSPACE_QUERY_INVALID");
        let mixed = BTreeMap::from([
            (target(), key("ws1", "menu1")),
            (other_target(), key("ws2", "menu2")),
        ]);
        let mixed = match WorkspaceQueryAuthorizer::new(trusted_actor(), mixed, port()) {
            Ok(_) => panic!("expected error"),
            Err(e) => e,
        };
        assert_eq!(mixed.code, "WORKSPACE_QUERY_INVALID");
    }

    #[test]
    fn cross_assignment_override_is_denied_by_trusted_actor() {
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        assert!(block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        let mut other_assignment = actor();
        other_assignment.assignment_id = "a2".to_string();
        assert!(!block_on(auth.menu(&other_assignment, &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&other_assignment, &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&other_assignment, &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
        let mut other_version = actor();
        other_version.assignment_version = 2;
        assert!(!block_on(auth.menu(&other_version, &target())).unwrap().admitted);
        let mut other_scope = actor();
        other_scope.assignment_scope = WorkScopeKind::Branch;
        other_scope.assignment_scope_node_id = Some("b1".to_string());
        assert!(!block_on(auth.menu(&other_scope, &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&other_scope, &target())).unwrap().admitted);
        let fix = fix();
        let mut missing_assignment = actor();
        missing_assignment.assignment_id.clear();
        assert_eq!(
            code(run_as(&fix, &missing_assignment, &rows_query(vec!["title"]))),
            "WORKSPACE_QUERY_INVALID"
        );
        assert_eq!(fix.counts.owner.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn adapter_propagates_policy_failure_as_unavailable() {
        let auth = authorizer(trusted_actor(), None, true);
        let blocked = block_on(auth.menu(&actor(), &target()));
        assert_eq!(
            blocked.unwrap_err().code,
            "WORKSPACE_QUERY_OWNER_UNAVAILABLE"
        );
    }

    #[test]
    fn adapter_without_live_authority_fails_closed() {
        let mut bindings = BTreeMap::new();
        bindings.insert(target(), binding_key());
        let auth = WorkspaceQueryAuthorizer::new(
            trusted_actor(),
            bindings,
            Arc::new(FakePort {
                binding: Some(published_binding()),
                fail: false,
            }),
        )
        .unwrap();
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
    }

    #[test]
    fn adapter_denies_when_live_authority_revokes_actor_or_permissions() {
        let revoked = authorizer_with_live(trusted_actor(), Some(published_binding()), None);
        assert!(!block_on(revoked.menu(&actor(), &target())).unwrap().admitted);
        assert!(!block_on(revoked.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(revoked.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
        let mut narrowed = trusted_actor();
        narrowed
            .permissions
            .remove(&format!("{MENU_VISIBLE_PREFIX}menu1"));
        narrowed.permissions.remove(MENU_MONEY_READ_PERMISSION);
        narrowed.permissions.remove("workspace.query.read");
        let auth = authorizer_with_live(
            trusted_actor(),
            Some(published_binding()),
            Some(narrowed),
        );
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
    }

    #[test]
    fn adapter_denies_extended_dto_expiry_and_pointer_version_mismatch() {
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let mut extended = actor();
        extended.expires_at = 2000;
        assert!(!block_on(auth.menu(&extended, &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&extended, &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&extended, &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
        let mut mismatched = published_binding();
        mismatched.document_version = 2;
        let auth = authorizer(trusted_actor(), Some(mismatched), false);
        assert!(!block_on(auth.menu(&actor(), &target())).unwrap().admitted);
        assert!(!block_on(auth.record(&actor(), &target())).unwrap().admitted);
        assert!(
            block_on(auth.field(&actor(), &target(), 100))
                .unwrap()
                .decisions
                .is_empty()
        );
    }

    #[test]
    fn broker_runs_end_to_end_with_concrete_adapter() {
        let fix = fix();
        let auth = authorizer(trusted_actor(), Some(published_binding()), false);
        let out = rows(block_on(
            fix.broker()
                .run(&auth, &auth, &auth, &actor(), &rows_query(vec!["title"]), &FixedClock(100)),
        ));
        assert_eq!(out[0].values.get("title"), Some(&text("Desk")));
        assert_eq!(
            code(block_on(fix.broker().run(
                &auth,
                &auth,
                &auth,
                &actor(),
                &rows_query(vec!["secret"]),
                &FixedClock(100),
            ))),
            "WORKSPACE_QUERY_MENU_DENIED"
        );
    }

    #[test]
    fn adapter_masks_money_without_money_read_through_broker() {
        let mut no_money = trusted_actor();
        no_money.permissions.remove(MENU_MONEY_READ_PERMISSION);
        let auth = authorizer(no_money, Some(published_binding()), false);
        let mut masked_fix = fix();
        masked_fix.reply_rows = vec![row(vec![
            ("title", text("Desk")),
            ("amount", Val::Int(42)),
        ])];
        let out = rows(block_on(masked_fix.broker().run(
            &auth,
            &auth,
            &auth,
            &actor(),
            &rows_query(vec!["amount"]),
            &FixedClock(100),
        )));
        assert_eq!(out[0].values.get("amount"), Some(&Val::Null));
        assert!(out[0].masked.contains("amount"));
        assert_eq!(masked_fix.counts.owner.load(Ordering::SeqCst), 1);
        let filtered_fix = fix();
        let filtered = Query::new(
            target(),
            vec!["title".to_string()],
            vec![Filter {
                field: "amount".to_string(),
                op: Op::Eq,
                values: vec![Val::Int(1)],
            }],
            Vec::new(),
            10,
            0,
            None,
        )
        .unwrap();
        assert_eq!(
            code(block_on(filtered_fix.broker().run(
                &auth,
                &auth,
                &auth,
                &actor(),
                &filtered,
                &FixedClock(100),
            ))),
            "WORKSPACE_QUERY_FIELD_DENIED"
        );
        assert_eq!(filtered_fix.counts.owner.load(Ordering::SeqCst), 0);
        let agg_fix = fix();
        assert_eq!(
            code(block_on(agg_fix.broker().run(
                &auth,
                &auth,
                &auth,
                &actor(),
                &agg_query(AggKind::Sum, Some("amount"), None),
                &FixedClock(100),
            ))),
            "WORKSPACE_QUERY_AGGREGATE_DENIED"
        );
        assert_eq!(agg_fix.counts.owner.load(Ordering::SeqCst), 0);
    }
}
