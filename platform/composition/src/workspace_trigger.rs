use crate::graph_event::{Delivery, EventSubscription, EventSubscriptions, OwnerEvent, plan};
use erpx_agent_server::public::supplementary_menu::{MenuDefinition, MenuDefinitionState};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use erpx_workflow_server::public::graph_action::{
    ActionCataloguePort, BoundAction, FieldKind, PublishedAction,
};
use erpx_workflow_server::public::graph_run::{GraphRunScope, PgGraphRunStore};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::{BTreeSet, HashSet};

type Error = PgTransactionError<BusinessError>;

const MAX_FIELDS: usize = 64;
const MAX_ROLES: usize = 64;
const MAX_PERMISSIONS: usize = 128;
const MAX_VISIBLE_MENUS: usize = 512;
const MAX_TEXT_BYTES: usize = 4096;

const FORBIDDEN_FIELDS: [&str; 12] = [
    "url",
    "href",
    "target",
    "uri",
    "link",
    "redirect",
    "callback",
    "script",
    "expression",
    "eval",
    "code",
    "html",
];

const UNSAFE_TEXT: [&str; 5] = [
    "javascript:",
    "vbscript:",
    "<script",
    "<iframe",
    "data:text/html",
];

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TRIGGER_INVALID",
        "A bounded workspace trigger with valid ids, fields, and values is required.",
    )
}

fn expired() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_CONTEXT_EXPIRED",
        "The trusted work context is no longer current.",
    )
}

fn approval_stale() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_TRIGGER_APPROVAL_STALE",
        "The planned action no longer matches the current approval, record revision, or permissions.",
    )
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_SCOPE_MISMATCH",
        "The trigger scope does not match the trusted company, menu, or record scope.",
    )
}

fn menu_not_published() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED",
        "Only a published supplementary menu may bind a workspace trigger.",
    )
}

fn menu_not_visible() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_MENU_NOT_VISIBLE",
        "The actor has no visible grant or readable field for this menu.",
    )
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_PERMISSION_REQUIRED",
        "The trusted work context does not grant this workspace button.",
    )
}

fn field_not_permitted() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED",
        "The submitted field is not a writable menu field bound to this button.",
    )
}

fn button_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_TRIGGER_BUTTON_NOT_FOUND",
        "No workspace button binding exists for this request.",
    )
}

fn binding_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORKSPACE_TRIGGER_BINDING_CONFLICT",
        "A different workspace button binding already exists for this id or scope.",
    )
}

fn binding_invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TRIGGER_BINDING_INVALID",
        "A workspace button binding must target a trusted graph event or action in scope.",
    )
}

fn ok_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn ok_label(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 120
        && !value.chars().any(char::is_control)
        && !value.contains(['<', '>'])
        && !unsafe_text(value)
}

fn field_forbidden(name: &str) -> bool {
    FORBIDDEN_FIELDS
        .iter()
        .any(|blocked| name.eq_ignore_ascii_case(blocked))
}

fn unsafe_text(value: &str) -> bool {
    let lowered = value.to_ascii_lowercase();
    UNSAFE_TEXT.iter().any(|blocked| lowered.contains(blocked))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TriggerValue {
    Bool(bool),
    Integer(i64),
    Text(String),
}

impl TriggerValue {
    fn matches(&self, kind: FieldKind) -> bool {
        matches!(
            (self, kind),
            (TriggerValue::Bool(_), FieldKind::Bool)
                | (TriggerValue::Integer(_), FieldKind::Integer)
                | (TriggerValue::Text(_), FieldKind::Text)
        )
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if let TriggerValue::Text(text) = self {
            if text.len() > MAX_TEXT_BYTES
                || text.chars().any(char::is_control)
                || unsafe_text(text)
            {
                return Err(unsafe_value());
            }
        }
        Ok(())
    }
}

fn unsafe_value() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TRIGGER_VALUE_UNSAFE",
        "A workspace trigger value must be plain bounded data without markup or script content.",
    )
}

fn field_denied() -> BusinessError {
    BusinessError::invalid(
        "WORKSPACE_TRIGGER_FIELD_FORBIDDEN",
        "A workspace button cannot carry a URL target or executable script field.",
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct TriggerContext {
    pub user: String,
    pub company: CompanyId,
    pub product: String,
    pub permissions: Vec<String>,
    pub roles: Vec<String>,
    pub visible_menus: Vec<String>,
    pub expires_at: i64,
}

impl TriggerContext {
    pub fn from_work(current: &AuthorizedWorkContext, product: String) -> Self {
        Self {
            user: current.user_id().as_str().to_owned(),
            company: current.selection().workspace().company_id.clone(),
            product,
            permissions: current.command_iam_metadata().permissions.clone(),
            roles: vec![current.selection().assignment().role.clone()],
            visible_menus: Vec::new(),
            expires_at: current.expires_at(),
        }
    }

    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(&self.user)
            && ok_id(self.company.as_str())
            && ok_id(&self.product)
            && self.expires_at > 0
            && self.permissions.len() <= MAX_PERMISSIONS
            && self.permissions.iter().all(|v| ok_id(v))
            && self.roles.len() <= MAX_ROLES
            && self.roles.iter().all(|v| ok_id(v))
            && self.visible_menus.len() <= MAX_VISIBLE_MENUS
            && self.visible_menus.iter().all(|v| v == "*" || ok_id(v))
        {
            Ok(())
        } else {
            Err(invalid())
        }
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

    fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|v| v == permission)
    }

    fn role_set(&self) -> BTreeSet<String> {
        self.roles.iter().cloned().collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrustedRecord {
    pub company: CompanyId,
    pub menu_id: String,
    pub record_id: String,
    pub version: i64,
}

impl TrustedRecord {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if ok_id(self.company.as_str())
            && ok_id(&self.menu_id)
            && ok_id(&self.record_id)
            && self.version >= 0
        {
            Ok(())
        } else {
            Err(invalid())
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TriggerTarget {
    Event { subscription: EventSubscription },
    Action { bound: BoundAction },
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceButton {
    pub id: String,
    pub company: CompanyId,
    pub product: String,
    pub menu_id: String,
    pub button_id: String,
    pub label: String,
    pub fields: Vec<String>,
    pub permission: String,
    pub target: TriggerTarget,
}

impl WorkspaceButton {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !ok_id(&self.id)
            || !ok_id(self.company.as_str())
            || !ok_id(&self.product)
            || !ok_id(&self.menu_id)
            || !ok_id(&self.button_id)
            || !ok_label(&self.label)
            || !ok_id(&self.permission)
            || self.fields.len() > MAX_FIELDS
        {
            return Err(binding_invalid());
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for field in &self.fields {
            if !ok_id(field) || !seen.insert(field.as_str()) {
                return Err(binding_invalid());
            }
            if field_forbidden(field) {
                return Err(field_denied());
            }
        }
        match &self.target {
            TriggerTarget::Event { subscription } => {
                subscription.validate().map_err(|_| binding_invalid())?;
                if subscription.company != self.company || subscription.product != self.product {
                    return Err(binding_invalid());
                }
            }
            TriggerTarget::Action { bound } => {
                let published = bound.published();
                if !ok_id(bound.node_id()) || !ok_id(bound.action()) || bound.schema_version() == 0
                {
                    return Err(binding_invalid());
                }
                for field in bound.fields() {
                    if !self.fields.iter().any(|v| v == field)
                        || !published.input().iter().any(|s| &s.name == field)
                    {
                        return Err(binding_invalid());
                    }
                }
                for field in &self.fields {
                    if !published.input().iter().any(|s| &s.name == field) {
                        return Err(binding_invalid());
                    }
                }
                if bound.output_fields().is_empty() && !published.output().is_empty() {
                    return Err(binding_invalid());
                }
                let mut seen_outputs: HashSet<&str> = HashSet::new();
                for field in bound.output_fields() {
                    if field == "*" || !ok_id(field) || !seen_outputs.insert(field.as_str()) {
                        return Err(binding_invalid());
                    }
                    if field_forbidden(field) {
                        return Err(field_denied());
                    }
                    if !published.output().iter().any(|s| &s.name == field) {
                        return Err(binding_invalid());
                    }
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceTriggers {
    buttons: Vec<WorkspaceButton>,
}

impl WorkspaceTriggers {
    pub fn new(buttons: Vec<WorkspaceButton>) -> Result<Self, BusinessError> {
        let mut ids: HashSet<String> = HashSet::new();
        let mut keys: HashSet<(String, String, String, String)> = HashSet::new();
        for button in &buttons {
            button.validate()?;
            if !ids.insert(button.id.clone())
                || !keys.insert((
                    button.company.as_str().to_owned(),
                    button.product.clone(),
                    button.menu_id.clone(),
                    button.button_id.clone(),
                ))
            {
                return Err(binding_conflict());
            }
        }
        Ok(Self { buttons })
    }

    fn resolve(
        &self,
        company: &CompanyId,
        product: &str,
        menu_id: &str,
        button_id: &str,
    ) -> Result<&WorkspaceButton, BusinessError> {
        let mut id_seen = false;
        for button in &self.buttons {
            if button.button_id != button_id {
                continue;
            }
            id_seen = true;
            if button.company == *company && button.product == product && button.menu_id == menu_id
            {
                return Ok(button);
            }
        }
        if id_seen {
            Err(scope_mismatch())
        } else {
            Err(button_not_found())
        }
    }

    fn plan_inner(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: Option<&dyn ActionCataloguePort>,
    ) -> Result<Planned, BusinessError> {
        let button = self.resolve(
            &context.company,
            &context.product,
            &definition.id,
            &input.button_id,
        )?;
        button.plan_inner(definition, context, input, now, catalogue)
    }

    pub(crate) fn plan(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<Planned, BusinessError> {
        self.plan_inner(definition, context, input, now, None)
    }

    pub fn plan_published(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<Planned, BusinessError> {
        self.plan_inner(definition, context, input, now, Some(catalogue))
    }

    pub(crate) fn live_subscription(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
    ) -> Result<&EventSubscription, BusinessError> {
        let button = self.resolve(
            &context.company,
            &context.product,
            &definition.id,
            &input.button_id,
        )?;
        if definition.state != MenuDefinitionState::Published {
            return Err(menu_not_published());
        }
        if definition.version < 1 {
            return Err(invalid());
        }
        if definition.id != button.menu_id
            || definition.company_id != context.company.as_str()
            || button.company != context.company
            || button.product != context.product
            || input.record.company != context.company
            || input.record.menu_id != definition.id
            || input.button_id != button.button_id
        {
            return Err(scope_mismatch());
        }
        button.validate()?;
        let TriggerTarget::Event { subscription } = &button.target else {
            return Err(scope_mismatch());
        };
        Ok(subscription)
    }

    fn bind_event(
        &self,
        subscriptions: &EventSubscriptions,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        planned: &PlannedEvent,
    ) -> Result<(), BusinessError> {
        let subscription = self.live_subscription(definition, context, input)?;
        let live = subscriptions.resolve(&planned.event)?;
        if live != subscription || plan(live, &planned.event)? != planned.scope {
            return Err(approval_stale());
        }
        Ok(())
    }

    pub async fn deliver(
        &self,
        subscriptions: &EventSubscriptions,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<Delivered, Error> {
        match self.plan(definition, context, input, now)? {
            Planned::Event(planned) => {
                self.bind_event(subscriptions, definition, context, input, &planned)?;
                Ok(Delivered::Event(
                    subscriptions
                        .deliver(store, connection, &planned.event, now)
                        .await?,
                ))
            }
            Planned::Action(planned) => Ok(Delivered::Action(
                self.dispatch_action(&planned, definition, context, input, now)?,
            )),
        }
    }

    pub async fn deliver_published(
        &self,
        subscriptions: &EventSubscriptions,
        store: &PgGraphRunStore,
        connection: &mut PgConnection,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<Delivered, Error> {
        match self.plan_published(definition, context, input, now, catalogue)? {
            Planned::Event(planned) => {
                self.bind_event(subscriptions, definition, context, input, &planned)?;
                Ok(Delivered::Event(
                    subscriptions
                        .deliver(store, connection, &planned.event, now)
                        .await?,
                ))
            }
            Planned::Action(planned) => Ok(Delivered::Action(
                self.dispatch_action_published(
                    &planned, definition, context, input, now, catalogue,
                )?,
            )),
        }
    }

    fn revalidate_inner(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: Option<&dyn ActionCataloguePort>,
    ) -> Result<(), BusinessError> {
        let button = self.resolve(
            &context.company,
            &context.product,
            &definition.id,
            &planned.button_id,
        )?;
        button.revalidate_inner(planned, definition, context, input, now, catalogue)
    }

    pub fn revalidate_action(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<(), BusinessError> {
        self.revalidate_inner(planned, definition, context, input, now, None)
    }

    pub fn revalidate_action_published(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<(), BusinessError> {
        self.revalidate_inner(
            planned, definition, context, input, now, Some(catalogue),
        )
    }

    fn dispatch_inner(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: Option<&dyn ActionCataloguePort>,
    ) -> Result<PlannedAction, BusinessError> {
        self.revalidate_inner(planned, definition, context, input, now, catalogue)?;
        Ok(planned.clone())
    }

    pub fn dispatch_action(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedAction, BusinessError> {
        self.dispatch_inner(planned, definition, context, input, now, None)
    }

    pub fn dispatch_action_published(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<PlannedAction, BusinessError> {
        self.dispatch_inner(
            planned, definition, context, input, now, Some(catalogue),
        )
    }

    pub fn revalidate_event(
        &self,
        subscriptions: &EventSubscriptions,
        planned: &PlannedEvent,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<(), BusinessError> {
        if planned.delivery_id != planned.event.id {
            return Err(approval_stale());
        }
        let Planned::Event(fresh) = self.plan(definition, context, input, now)? else {
            return Err(approval_stale());
        };
        if planned.delivery_id != fresh.delivery_id
            || planned.event != fresh.event
            || planned.scope != fresh.scope
        {
            return Err(approval_stale());
        }
        self.bind_event(subscriptions, definition, context, input, planned)
    }

    pub fn dispatch_event(
        &self,
        subscriptions: &EventSubscriptions,
        planned: &PlannedEvent,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<PlannedEvent, BusinessError> {
        self.revalidate_event(subscriptions, planned, definition, context, input, now)?;
        Ok(planned.clone())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TriggerInput {
    pub button_id: String,
    pub record: TrustedRecord,
    pub idempotency_key: String,
    pub fields: Vec<(String, TriggerValue)>,
    pub requester_id: Option<String>,
}

impl TriggerInput {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !ok_id(&self.button_id) || !ok_id(&self.idempotency_key) {
            return Err(invalid());
        }
        self.record.validate()?;
        if self.fields.len() > MAX_FIELDS {
            return Err(invalid());
        }
        if let Some(requester) = &self.requester_id {
            if !ok_id(requester) {
                return Err(invalid());
            }
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for (name, value) in &self.fields {
            if !ok_id(name) || !seen.insert(name.as_str()) {
                return Err(invalid());
            }
            if field_forbidden(name) {
                return Err(field_denied());
            }
            value.validate()?;
        }
        Ok(())
    }

    fn sorted(&self) -> Vec<(String, TriggerValue)> {
        let mut fields = self.fields.clone();
        fields.sort_by(|left, right| left.0.cmp(&right.0));
        fields
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedEvent {
    pub delivery_id: String,
    pub event: OwnerEvent,
    pub scope: GraphRunScope,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlannedAction {
    pub delivery_id: String,
    pub company: CompanyId,
    pub revision: i64,
    pub button_id: String,
    pub record_id: String,
    pub owner: String,
    pub action: String,
    pub schema_version: u32,
    pub fields: Vec<(String, TriggerValue)>,
    pub output_fields: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Planned {
    Event(PlannedEvent),
    Action(PlannedAction),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Delivered {
    Event(Delivery),
    Action(PlannedAction),
}

fn delivery_id(
    button: &WorkspaceButton,
    menu_version: i64,
    context: &TriggerContext,
    input: &TriggerInput,
) -> String {
    let version = input.record.version.to_string();
    let mut parts: Vec<String> = vec![
        context.company.as_str().to_owned(),
        button.product.clone(),
        button.menu_id.clone(),
        menu_version.to_string(),
        button.id.clone(),
        button.button_id.clone(),
        input.record.record_id.clone(),
        version,
        context.user.clone(),
        input.idempotency_key.clone(),
    ];
    parts.push("permission".to_owned());
    parts.push(button.permission.clone());
    parts.push("fields".to_owned());
    for field in &button.fields {
        parts.push(field.clone());
    }
    match &button.target {
        TriggerTarget::Event { subscription } => {
            parts.push("event".to_owned());
            parts.push(subscription.id.clone());
            parts.push(subscription.event_type.clone());
            parts.push(subscription.workflow.clone());
            parts.push(subscription.start_node.clone());
            parts.push(subscription.company.as_str().to_owned());
            parts.push(subscription.product.clone());
        }
        TriggerTarget::Action { bound } => {
            parts.push("action".to_owned());
            parts.push(bound.node_id().to_owned());
            parts.push(bound.owner().as_str().to_owned());
            parts.push(bound.action().to_owned());
            parts.push(bound.schema_version().to_string());
            parts.push("contract".to_owned());
            let kind_label = |kind: FieldKind| match kind {
                FieldKind::Bool => "bool",
                FieldKind::Integer => "int",
                FieldKind::Text => "text",
            };
            for schema in bound.published().input() {
                parts.push(schema.name.clone());
                parts.push(kind_label(schema.kind).to_owned());
                parts.push(schema.required.to_string());
            }
            parts.push("contract-output".to_owned());
            for schema in bound.published().output() {
                parts.push(schema.name.clone());
                parts.push(kind_label(schema.kind).to_owned());
                parts.push(schema.required.to_string());
            }
            parts.push("contract-permissions".to_owned());
            for permission in bound.published().permissions() {
                parts.push(permission.clone());
            }
            parts.push(
                bound
                    .published()
                    .requires_separate_approver()
                    .to_string(),
            );
            parts.push("requester".to_owned());
            parts.push(input.requester_id.clone().unwrap_or_default());
            parts.push("input".to_owned());
            for field in bound.fields() {
                parts.push(field.clone());
            }
            parts.push("output".to_owned());
            for field in bound.output_fields() {
                parts.push(field.clone());
            }
        }
    }
    for (name, value) in input.sorted() {
        parts.push(name);
        match value {
            TriggerValue::Bool(v) => {
                parts.push("bool".to_owned());
                parts.push(v.to_string());
            }
            TriggerValue::Integer(v) => {
                parts.push("int".to_owned());
                parts.push(v.to_string());
            }
            TriggerValue::Text(v) => {
                parts.push("text".to_owned());
                parts.push(v);
            }
        }
    }
    let mut bytes: Vec<u8> = Vec::new();
    for part in &parts {
        bytes.extend_from_slice(part.as_bytes());
        bytes.push(0);
    }
    let digest = Sha256::digest(&bytes);
    let mut key = String::with_capacity(68);
    key.push_str("wst:");
    for byte in digest.iter() {
        key.push_str(&format!("{byte:02x}"));
    }
    key
}

fn read_fields(definition: &MenuDefinition, roles: &BTreeSet<String>) -> BTreeSet<String> {
    let mut materialized = definition.clone();
    materialized.materialize_audiences();
    materialized
        .fields
        .iter()
        .filter(|field| field.read_permitted(roles))
        .map(|field| field.name.clone())
        .collect()
}

fn authorize_menu(
    button: &WorkspaceButton,
    definition: &MenuDefinition,
    context: &TriggerContext,
    input: &TriggerInput,
) -> Result<(), BusinessError> {
    if definition.state != MenuDefinitionState::Published {
        return Err(menu_not_published());
    }
    if definition.version < 1 {
        return Err(invalid());
    }
    if definition.id != button.menu_id
        || definition.company_id != context.company.as_str()
        || button.company != context.company
        || button.product != context.product
        || input.record.company != context.company
        || input.record.menu_id != definition.id
        || input.button_id != button.button_id
    {
        return Err(scope_mismatch());
    }
    let roles = context.role_set();
    let visible = context
        .visible_menus
        .iter()
        .any(|v| v == "*" || v == &definition.id)
        || !read_fields(definition, &roles).is_empty();
    if !visible {
        return Err(menu_not_visible());
    }
    if !context.has_permission(&button.permission) {
        return Err(permission_required());
    }
    let permitted: BTreeSet<String> = definition
        .fields
        .iter()
        .filter(|field| field.write_permitted(&roles))
        .map(|field| field.name.clone())
        .collect();
    for (name, _) in &input.fields {
        if !button.fields.iter().any(|v| v == name) || !permitted.contains(name) {
            return Err(field_not_permitted());
        }
    }
    Ok(())
}

fn action_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

pub fn check_action_input(
    published: &PublishedAction,
    bound_fields: &[String],
    granted_permissions: &[String],
    actor_id: &str,
    requester_id: Option<&str>,
    input: &[(String, TriggerValue)],
) -> Result<(), BusinessError> {
    if !ok_id(actor_id) {
        return Err(invalid());
    }
    let mut bound_seen: HashSet<&str> = HashSet::new();
    for field in bound_fields {
        if field == "*"
            || !ok_id(field)
            || !bound_seen.insert(field.as_str())
            || !published.input().iter().any(|s| &s.name == field)
        {
            return Err(action_error(
                "GRAPH_ACTION_UNKNOWN_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    for permission in published.permissions() {
        if !granted_permissions.iter().any(|v| v == permission) {
            return Err(action_error(
                "GRAPH_ACTION_PERMISSION_DENIED",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    if published.requires_separate_approver() {
        let separated =
            requester_id.is_some_and(|requester| ok_id(requester) && requester != actor_id);
        if !separated {
            return Err(action_error(
                "GRAPH_ACTION_SEPARATION_DENIED",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in input {
        if !ok_id(name) || !seen.insert(name.as_str()) {
            return Err(invalid());
        }
        if !bound_fields.iter().any(|v| v == name) {
            return Err(action_error(
                "GRAPH_ACTION_UNKNOWN_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
        let schema = published
            .input()
            .iter()
            .find(|schema| &schema.name == name)
            .ok_or_else(|| {
                action_error(
                    "GRAPH_ACTION_UNKNOWN_FIELD",
                    "The workflow action gate rejected this request.",
                )
            })?;
        if !value.matches(schema.kind) {
            return Err(action_error(
                "GRAPH_ACTION_TYPE_MISMATCH",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    for schema in published.input() {
        if schema.required
            && bound_fields.iter().any(|v| v == &schema.name)
            && !input.iter().any(|(name, _)| name == &schema.name)
        {
            return Err(action_error(
                "GRAPH_ACTION_MISSING_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    Ok(())
}

fn field_norm(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn live_published<'a>(
    bound: &BoundAction,
    catalogue: &'a dyn ActionCataloguePort,
) -> Result<&'a PublishedAction, BusinessError> {
    let live = catalogue
        .published(bound.owner(), bound.action())
        .ok_or_else(approval_stale)?;
    if live.owner() != bound.owner()
        || live.name() != bound.action()
        || live != bound.published()
    {
        return Err(approval_stale());
    }
    Ok(live)
}

pub fn check_action_input_published(
    bound: &BoundAction,
    catalogue: &dyn ActionCataloguePort,
    granted_permissions: &[String],
    actor_id: &str,
    requester_id: Option<&str>,
    input: &[(String, TriggerValue)],
) -> Result<(), BusinessError> {
    let live = live_published(bound, catalogue)?;
    let denied: HashSet<String> = catalogue
        .denied_fields()
        .iter()
        .map(|field| field_norm(field))
        .collect();
    for name in bound.fields() {
        if denied.contains(&field_norm(name)) {
            return Err(action_error(
                "GRAPH_ACTION_FIELD_DENIED",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    for (name, _) in input {
        if denied.contains(&field_norm(name)) {
            return Err(action_error(
                "GRAPH_ACTION_FIELD_DENIED",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    check_action_input(
        live,
        bound.fields(),
        granted_permissions,
        actor_id,
        requester_id,
        input,
    )
}

pub fn check_action_output(
    published: &PublishedAction,
    bound_output_fields: &[String],
    output: &[(String, TriggerValue)],
) -> Result<(), BusinessError> {
    let mut bound_seen: HashSet<&str> = HashSet::new();
    for field in bound_output_fields {
        if field == "*"
            || !ok_id(field)
            || !bound_seen.insert(field.as_str())
            || !published.output().iter().any(|s| &s.name == field)
        {
            return Err(action_error(
                "GRAPH_ACTION_UNKNOWN_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for (name, value) in output {
        if !ok_id(name) || !seen.insert(name.as_str()) {
            return Err(invalid());
        }
        if !bound_output_fields.iter().any(|v| v == name) {
            return Err(action_error(
                "GRAPH_ACTION_UNKNOWN_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
        let schema = published
            .output()
            .iter()
            .find(|schema| &schema.name == name)
            .ok_or_else(|| {
                action_error(
                    "GRAPH_ACTION_UNKNOWN_FIELD",
                    "The workflow action gate rejected this request.",
                )
            })?;
        if !value.matches(schema.kind) {
            return Err(action_error(
                "GRAPH_ACTION_TYPE_MISMATCH",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    for schema in published.output() {
        if schema.required
            && bound_output_fields.iter().any(|v| v == &schema.name)
            && !output.iter().any(|(name, _)| name == &schema.name)
        {
            return Err(action_error(
                "GRAPH_ACTION_MISSING_FIELD",
                "The workflow action gate rejected this request.",
            ));
        }
    }
    Ok(())
}

impl WorkspaceButton {
    pub(crate) fn plan(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<Planned, BusinessError> {
        self.plan_inner(definition, context, input, now, None)
    }

    pub(crate) fn plan_published(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<Planned, BusinessError> {
        self.plan_inner(definition, context, input, now, Some(catalogue))
    }

    fn plan_inner(
        &self,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: Option<&dyn ActionCataloguePort>,
    ) -> Result<Planned, BusinessError> {
        self.validate()?;
        context.current(now)?;
        input.validate()?;
        authorize_menu(self, definition, context, input)?;
        let fields = input.sorted();
        let delivery_id = delivery_id(self, definition.version, context, input);
        match &self.target {
            TriggerTarget::Event { subscription } => {
                let event = OwnerEvent {
                    id: delivery_id.clone(),
                    event_type: subscription.event_type.clone(),
                    company: context.company.clone(),
                    product: self.product.clone(),
                };
                let scope = plan(subscription, &event)?;
                Ok(Planned::Event(PlannedEvent {
                    delivery_id,
                    event,
                    scope,
                }))
            }
            TriggerTarget::Action { bound } => {
                let Some(catalogue) = catalogue else {
                    return Err(approval_stale());
                };
                check_action_input_published(
                    bound,
                    catalogue,
                    &context.permissions,
                    &context.user,
                    input.requester_id.as_deref(),
                    &fields,
                )?;
                Ok(Planned::Action(PlannedAction {
                    delivery_id,
                    company: context.company.clone(),
                    revision: input.record.version,
                    button_id: self.button_id.clone(),
                    record_id: input.record.record_id.clone(),
                    owner: bound.owner().as_str().to_owned(),
                    action: bound.action().to_owned(),
                    schema_version: bound.schema_version(),
                    fields,
                    output_fields: bound.output_fields().to_vec(),
                }))
            }
        }
    }

    pub(crate) fn revalidate_action(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
    ) -> Result<(), BusinessError> {
        self.revalidate_inner(planned, definition, context, input, now, None)
    }

    pub(crate) fn revalidate_action_published(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: &dyn ActionCataloguePort,
    ) -> Result<(), BusinessError> {
        self.revalidate_inner(planned, definition, context, input, now, Some(catalogue))
    }

    fn revalidate_inner(
        &self,
        planned: &PlannedAction,
        definition: &MenuDefinition,
        context: &TriggerContext,
        input: &TriggerInput,
        now: i64,
        catalogue: Option<&dyn ActionCataloguePort>,
    ) -> Result<(), BusinessError> {
        if !matches!(self.target, TriggerTarget::Action { .. }) {
            return Err(scope_mismatch());
        }
        let Planned::Action(fresh) =
            self.plan_inner(definition, context, input, now, catalogue)? else {
            return Err(approval_stale());
        };
        if planned.delivery_id != fresh.delivery_id
            || planned.company != fresh.company
            || planned.revision != fresh.revision
            || planned.button_id != fresh.button_id
            || planned.record_id != fresh.record_id
            || planned.owner != fresh.owner
            || planned.action != fresh.action
            || planned.schema_version != fresh.schema_version
            || planned.fields != fresh.fields
            || planned.output_fields != fresh.output_fields
        {
            return Err(approval_stale());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_agent_server::public::supplementary_menu::{
        MenuField, MenuFieldKind, MenuStorageBinding,
    };
    use erpx_workflow_server::public::graph::{
        EdgeKind, GraphDocument, GraphEdge, GraphNode, NodeKind,
    };
    use erpx_workflow_server::public::graph_action::{
        ActionBinding, ActionCatalogue, ActionCataloguePort, FieldSchema,
        compile_graph_actions,
    };
    use erpx_workflow_server::public::routing_attention::FlowKind;

    const NOW: i64 = 1000;

    fn company(id: &str) -> CompanyId {
        CompanyId::new(id).unwrap()
    }

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn field(name: &str, audience: &[&str]) -> MenuField {
        let tags: Vec<String> = audience.iter().map(|v| (*v).to_owned()).collect();
        MenuField {
            name: name.to_owned(),
            label: name.to_owned(),
            kind: MenuFieldKind::Text,
            required: false,
            validation: None,
            default: None,
            audience: tags.clone(),
            read_audience: tags.clone(),
            export_audience: tags,
            extension_field: format!("ext_{name}"),
        }
    }

    fn definition() -> MenuDefinition {
        MenuDefinition {
            id: "menu-1".into(),
            company_id: "company-1".into(),
            title: "Shift".into(),
            version: 3,
            state: MenuDefinitionState::Published,
            storage: MenuStorageBinding {
                collection: "ext_shift".into(),
            },
            fields: vec![
                field("status", &[]),
                field("amount", &[]),
                field("note", &["managers"]),
            ],
        }
    }

    fn context() -> TriggerContext {
        TriggerContext {
            user: "user-1".into(),
            company: company("company-1"),
            product: "finance".into(),
            permissions: vec!["workspace.trigger".into(), "expense.submit".into()],
            roles: vec!["staff".into()],
            visible_menus: vec!["menu-1".into()],
            expires_at: 2000,
        }
    }

    fn subscription() -> EventSubscription {
        EventSubscription {
            id: "shift-started".into(),
            event_type: "workspace.shift.started".into(),
            company: company("company-1"),
            product: "finance".into(),
            workflow: "shift".into(),
            start_node: "s".into(),
        }
    }

    fn button() -> WorkspaceButton {
        WorkspaceButton {
            id: "bind-1".into(),
            company: company("company-1"),
            product: "finance".into(),
            menu_id: "menu-1".into(),
            button_id: "start-shift".into(),
            label: "Start shift".into(),
            fields: vec!["status".into(), "note".into()],
            permission: "workspace.trigger".into(),
            target: TriggerTarget::Event {
                subscription: subscription(),
            },
        }
    }

    fn input() -> TriggerInput {
        TriggerInput {
            button_id: "start-shift".into(),
            record: TrustedRecord {
                company: company("company-1"),
                menu_id: "menu-1".into(),
                record_id: "record-1".into(),
                version: 2,
            },
            idempotency_key: "click-1".into(),
            fields: vec![("status".into(), TriggerValue::Text("open".into()))],
            requester_id: None,
        }
    }

    fn triggers() -> WorkspaceTriggers {
        WorkspaceTriggers::new(vec![button()]).unwrap()
    }

    #[test]
    fn event_plan_is_stable_and_dedupes_by_delivery_key() {
        let planned = triggers()
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap();
        let Planned::Event(first) = &planned else {
            panic!("expected event plan");
        };
        assert_eq!(first.delivery_id.len(), 68);
        assert!(first.delivery_id.starts_with("wst:"));
        assert_eq!(first.event.id, first.delivery_id);
        assert_eq!(first.event.event_type, "workspace.shift.started");
        assert_eq!(first.scope.workflow, "shift");
        assert_eq!(first.scope.run_key.len(), 68);
        let replay = triggers()
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap();
        assert_eq!(planned, replay);
        let mut other_click = input();
        other_click.idempotency_key = "click-2".into();
        let Planned::Event(other) = triggers()
            .plan(&definition(), &context(), &other_click, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(first.delivery_id, other.delivery_id);
        assert_ne!(first.scope.run_key, other.scope.run_key);
        let mut advanced = input();
        advanced.record.version = 3;
        let Planned::Event(other) = triggers()
            .plan(&definition(), &context(), &advanced, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(first.delivery_id, other.delivery_id);
    }

    #[test]
    fn event_plan_rejects_scope_and_expiry_mismatches() {
        let mut foreign = context();
        foreign.company = company("company-2");
        assert_eq!(
            code(triggers().plan(&definition(), &foreign, &input(), NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut foreign_record = input();
        foreign_record.record.company = company("company-2");
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &foreign_record, NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut foreign_menu = input();
        foreign_menu.record.menu_id = "menu-2".into();
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &foreign_menu, NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut stale = context();
        stale.expires_at = NOW;
        assert_eq!(
            code(triggers().plan(&definition(), &stale, &input(), NOW)),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
        let mut bad_record = input();
        bad_record.record.version = -1;
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &bad_record, NOW)),
            "WORKSPACE_TRIGGER_INVALID"
        );
    }

    #[test]
    fn event_plan_requires_published_visible_menu_and_permission() {
        let mut draft = definition();
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(
            code(triggers().plan(&draft, &context(), &input(), NOW)),
            "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED"
        );
        let mut disabled = definition();
        disabled.state = MenuDefinitionState::Disabled;
        assert_eq!(
            code(triggers().plan(&disabled, &context(), &input(), NOW)),
            "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED"
        );
        let mut hidden = definition();
        hidden.fields = vec![field("note", &["managers"])];
        let mut no_grant = context();
        no_grant.visible_menus = Vec::new();
        assert_eq!(
            code(triggers().plan(&hidden, &no_grant, &input(), NOW)),
            "WORKSPACE_TRIGGER_MENU_NOT_VISIBLE"
        );
        let mut no_permission = context();
        no_permission.permissions = vec!["expense.submit".into()];
        assert_eq!(
            code(triggers().plan(&definition(), &no_permission, &input(), NOW)),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        let wildcard = {
            let mut ctx = context();
            ctx.visible_menus = vec!["*".into()];
            ctx
        };
        assert!(
            triggers()
                .plan(&definition(), &wildcard, &input(), NOW)
                .is_ok()
        );
    }

    #[test]
    fn event_plan_rejects_unpermitted_and_forbidden_fields_and_values() {
        let mut note = input();
        note.fields = vec![("note".into(), TriggerValue::Text("hi".into()))];
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &note, NOW)),
            "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED"
        );
        let mut unbound = input();
        unbound.fields = vec![("amount".into(), TriggerValue::Text("10".into()))];
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &unbound, NOW)),
            "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED"
        );
        for name in ["url", "href", "target", "script", "eval", "code"] {
            let mut bad = input();
            bad.fields = vec![(name.into(), TriggerValue::Text("x".into()))];
            assert_eq!(
                code(triggers().plan(&definition(), &context(), &bad, NOW)),
                "WORKSPACE_TRIGGER_FIELD_FORBIDDEN",
                "{name}"
            );
        }
        for value in ["javascript:alert(1)", "<script>alert(1)</script>"] {
            let mut bad = input();
            bad.fields = vec![("status".into(), TriggerValue::Text(value.into()))];
            assert_eq!(
                code(triggers().plan(&definition(), &context(), &bad, NOW)),
                "WORKSPACE_TRIGGER_VALUE_UNSAFE",
                "{value}"
            );
        }
        let mut duplicate = input();
        duplicate
            .fields
            .push(("status".into(), TriggerValue::Text("closed".into())));
        assert_eq!(
            code(triggers().plan(&definition(), &context(), &duplicate, NOW)),
            "WORKSPACE_TRIGGER_INVALID"
        );
    }

    #[test]
    fn registry_rejects_duplicates_and_unknown_or_cross_scope_buttons() {
        let mut same_id = button();
        same_id.button_id = "other-button".into();
        assert_eq!(
            code(WorkspaceTriggers::new(vec![button(), same_id])),
            "WORKSPACE_TRIGGER_BINDING_CONFLICT"
        );
        let mut same_key = button();
        same_key.id = "bind-2".into();
        assert_eq!(
            code(WorkspaceTriggers::new(vec![button(), same_key])),
            "WORKSPACE_TRIGGER_BINDING_CONFLICT"
        );
        let mut missing = input();
        missing.button_id = "missing".into();
        let error = triggers()
            .plan(&definition(), &context(), &missing, NOW)
            .unwrap_err();
        assert_eq!(error.code, "WORKSPACE_TRIGGER_BUTTON_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        let mut foreign = button();
        foreign.id = "bind-9".into();
        foreign.company = company("company-2");
        foreign.target = TriggerTarget::Event {
            subscription: EventSubscription {
                company: company("company-2"),
                ..subscription()
            },
        };
        let foreign_only = WorkspaceTriggers::new(vec![foreign]).unwrap();
        assert_eq!(
            code(foreign_only.plan(&definition(), &context(), &input(), NOW)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn binding_rejects_subscription_scope_mismatch_and_unsafe_label() {
        let mut bad_subscription = button();
        bad_subscription.target = TriggerTarget::Event {
            subscription: EventSubscription {
                company: company("company-2"),
                ..subscription()
            },
        };
        assert_eq!(
            code(WorkspaceTriggers::new(vec![bad_subscription])),
            "WORKSPACE_TRIGGER_BINDING_INVALID"
        );
        let mut bad_label = button();
        bad_label.label = "javascript:alert(1)".into();
        assert_eq!(
            code(WorkspaceTriggers::new(vec![bad_label])),
            "WORKSPACE_TRIGGER_BINDING_INVALID"
        );
        let mut url_field = button();
        url_field.fields = vec!["url".into()];
        assert_eq!(
            code(WorkspaceTriggers::new(vec![url_field])),
            "WORKSPACE_TRIGGER_FIELD_FORBIDDEN"
        );
    }

    fn published_submit() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "submit",
            1,
            vec![
                FieldSchema::new("amount", FieldKind::Integer, true).unwrap(),
                FieldSchema::new("note", FieldKind::Text, false).unwrap(),
                FieldSchema::new("memo", FieldKind::Text, false).unwrap(),
            ],
            vec![FieldSchema::new("receipt", FieldKind::Text, true).unwrap()],
            vec!["expense.submit".into()],
            false,
        )
        .unwrap()
    }

    fn published_approve() -> PublishedAction {
        PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![FieldSchema::new("decision", FieldKind::Bool, true).unwrap()],
            vec![FieldSchema::new("receipt", FieldKind::Text, true).unwrap()],
            vec!["expense.approve".into()],
            true,
        )
        .unwrap()
    }

    fn bound_fields() -> Vec<String> {
        vec!["amount".into(), "note".into()]
    }

    #[test]
    fn action_gate_accepts_valid_bound_input() {
        let input = vec![
            ("amount".into(), TriggerValue::Integer(42)),
            ("note".into(), TriggerValue::Text("ready".into())),
        ];
        assert!(
            check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &input,
            )
            .is_ok()
        );
        let approve = vec![("decision".into(), TriggerValue::Bool(true))];
        assert!(
            check_action_input(
                &published_approve(),
                &["decision".into()],
                &["expense.approve".into()],
                "approver-1",
                Some("requester-1"),
                &approve,
            )
            .is_ok()
        );
    }

    #[test]
    fn action_gate_rejects_missing_type_unknown_permission_and_separation() {
        let missing = vec![("note".into(), TriggerValue::Text("ready".into()))];
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &missing,
            )),
            "GRAPH_ACTION_MISSING_FIELD"
        );
        let mistyped = vec![("amount".into(), TriggerValue::Text("42".into()))];
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &mistyped,
            )),
            "GRAPH_ACTION_TYPE_MISMATCH"
        );
        let unknown = vec![
            ("amount".into(), TriggerValue::Integer(42)),
            ("secret".into(), TriggerValue::Text("x".into())),
        ];
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &unknown,
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        let unbound = vec![
            ("amount".into(), TriggerValue::Integer(42)),
            ("memo".into(), TriggerValue::Text("x".into())),
        ];
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &unbound,
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        let valid = vec![("amount".into(), TriggerValue::Integer(42))];
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &[],
                "user-1",
                None,
                &valid,
            )),
            "GRAPH_ACTION_PERMISSION_DENIED"
        );
        let approve = vec![("decision".into(), TriggerValue::Bool(true))];
        for requester in [
            None,
            Some("approver-1"),
            Some(""),
            Some(" "),
            Some(" requester-1"),
            Some("requester-1 "),
            Some("\trequester-1"),
        ] {
            assert_eq!(
                code(check_action_input(
                    &published_approve(),
                    &["decision".into()],
                    &["expense.approve".into()],
                    "approver-1",
                    requester,
                    &approve,
                )),
                "GRAPH_ACTION_SEPARATION_DENIED",
                "{requester:?}"
            );
        }
    }

    #[test]
    fn delivery_identity_binds_fields_type_and_target() {
        let mut wide = button();
        wide.fields = vec!["status".into(), "amount".into()];
        let wide = WorkspaceTriggers::new(vec![wide]).unwrap();
        let mut first = input();
        first.fields = vec![
            ("status".into(), TriggerValue::Text("open".into())),
            ("amount".into(), TriggerValue::Text("10".into())),
        ];
        let Planned::Event(base) = wide
            .plan(&definition(), &context(), &first, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        let mut reordered = first.clone();
        reordered.fields.reverse();
        let Planned::Event(same) = wide
            .plan(&definition(), &context(), &reordered, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_eq!(base.delivery_id, same.delivery_id);
        assert_eq!(base.scope.run_key, same.scope.run_key);
        let mut changed = first.clone();
        changed.fields = vec![
            ("status".into(), TriggerValue::Text("open".into())),
            ("amount".into(), TriggerValue::Text("11".into())),
        ];
        let Planned::Event(other) = wide
            .plan(&definition(), &context(), &changed, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(base.delivery_id, other.delivery_id);
        assert_ne!(base.scope.run_key, other.scope.run_key);
        let mut mistyped = first.clone();
        mistyped.fields = vec![
            ("status".into(), TriggerValue::Text("open".into())),
            ("amount".into(), TriggerValue::Integer(10)),
        ];
        let Planned::Event(other) = wide
            .plan(&definition(), &context(), &mistyped, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(base.delivery_id, other.delivery_id);
        let mut other_target = button();
        other_target.target = TriggerTarget::Event {
            subscription: EventSubscription {
                workflow: "other".into(),
                ..subscription()
            },
        };
        let Planned::Event(bound) = other_target
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        let Planned::Event(original) = button()
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(bound.delivery_id, original.delivery_id);
    }

    #[test]
    fn action_gate_requires_only_bound_required_fields() {
        let note_only = vec![("note".into(), TriggerValue::Text("ready".into()))];
        assert!(
            check_action_input(
                &published_submit(),
                &["note".into()],
                &["expense.submit".into()],
                "user-1",
                None,
                &note_only,
            )
            .is_ok()
        );
        assert_eq!(
            code(check_action_input(
                &published_submit(),
                &bound_fields(),
                &["expense.submit".into()],
                "user-1",
                None,
                &note_only,
            )),
            "GRAPH_ACTION_MISSING_FIELD"
        );
    }

    #[test]
    fn action_gate_rejects_malformed_bound_fields() {
        let valid = vec![("amount".into(), TriggerValue::Integer(42))];
        for bound in [
            vec!["amount".to_owned(), "secret".to_owned()],
            vec!["amount".to_owned(), "amount".to_owned()],
            vec!["*".to_owned()],
            vec!["amount".to_owned(), "".to_owned()],
        ] {
            assert_eq!(
                code(check_action_input(
                    &published_submit(),
                    &bound,
                    &["expense.submit".into()],
                    "user-1",
                    None,
                    &valid,
                )),
                "GRAPH_ACTION_UNKNOWN_FIELD",
                "{bound:?}"
            );
        }
        assert!(
            check_action_input(
                &published_submit(),
                &["amount".to_owned(), "memo".to_owned()],
                &["expense.submit".into()],
                "user-1",
                None,
                &valid,
            )
            .is_ok()
        );
        let denied_cat = LiveCat {
            actions: vec![bound_approve(1).published().clone()],
            denied: vec!["decision".into()],
        };
        assert_eq!(
            code(check_action_input_published(
                &bound_approve(1),
                &denied_cat,
                &["expense.approve".into()],
                "approver-1",
                Some("requester-1"),
                &[],
            )),
            "GRAPH_ACTION_FIELD_DENIED"
        );
        assert_eq!(
            code(check_action_input_published(
                &bound_approve(1),
                &live_cat(&bound_approve(1)),
                &["expense.approve".into()],
                "approver-1",
                Some(" "),
                &[("decision".into(), TriggerValue::Bool(true))],
            )),
            "GRAPH_ACTION_SEPARATION_DENIED"
        );
    }

    fn bound_approve(version: u32) -> BoundAction {
        bound_approve_outputs(version, &["receipt"])
    }

    fn bound_approve_outputs(version: u32, output_fields: &[&str]) -> BoundAction {
        bound_approve_owner(version, output_fields, FlowKind::Expense)
    }

    fn bound_approve_owner(version: u32, output_fields: &[&str], owner: FlowKind) -> BoundAction {
        let published = PublishedAction::new(
            owner,
            "approve",
            version,
            vec![FieldSchema::new("decision", FieldKind::Bool, true).unwrap()],
            vec![
                FieldSchema::new("receipt", FieldKind::Text, true).unwrap(),
                FieldSchema::new("audit", FieldKind::Text, false).unwrap(),
            ],
            vec!["expense.approve".into()],
            true,
        )
        .unwrap();
        let catalogue = ActionCatalogue::new(vec!["secret".into()], vec![published]).unwrap();
        let document = GraphDocument::new(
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
        .unwrap();
        let binding = ActionBinding {
            node_id: "t",
            owner: owner.as_str(),
            action: "approve",
            schema_version: version,
            fields: &["decision"],
            output_fields,
        };
        compile_graph_actions(&document, &[binding], &catalogue)
            .unwrap()
            .get("t")
            .unwrap()
            .clone()
    }

    fn bound_approve_contract(permissions: &[&str], separate: bool) -> BoundAction {
        let published = PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![FieldSchema::new("decision", FieldKind::Bool, true).unwrap()],
            vec![
                FieldSchema::new("receipt", FieldKind::Text, true).unwrap(),
                FieldSchema::new("audit", FieldKind::Text, false).unwrap(),
            ],
            permissions.iter().map(|v| (*v).to_owned()).collect(),
            separate,
        )
        .unwrap();
        let catalogue = ActionCatalogue::new(vec!["secret".into()], vec![published]).unwrap();
        let document = GraphDocument::new(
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
        .unwrap();
        let binding = ActionBinding {
            node_id: "t",
            owner: FlowKind::Expense.as_str(),
            action: "approve",
            schema_version: 1,
            fields: &["decision"],
            output_fields: &["receipt"],
        };
        compile_graph_actions(&document, &[binding], &catalogue)
            .unwrap()
            .get("t")
            .unwrap()
            .clone()
    }

    fn action_button(id: &str, company_id: &str) -> WorkspaceButton {
        WorkspaceButton {
            id: id.into(),
            company: company(company_id),
            product: "finance".into(),
            menu_id: "menu-1".into(),
            button_id: "approve-expense".into(),
            label: "Approve expense".into(),
            fields: vec!["decision".into()],
            permission: "workspace.trigger".into(),
            target: TriggerTarget::Action {
                bound: bound_approve(1),
            },
        }
    }

    fn action_definition(company_id: &str) -> MenuDefinition {
        let mut def = definition();
        def.company_id = company_id.into();
        def.fields = vec![field("decision", &[])];
        def
    }

    fn action_context(company_id: &str) -> TriggerContext {
        let mut ctx = context();
        ctx.company = company(company_id);
        ctx.permissions.push("expense.approve".into());
        ctx
    }

    fn action_input(company_id: &str) -> TriggerInput {
        TriggerInput {
            button_id: "approve-expense".into(),
            record: TrustedRecord {
                company: company(company_id),
                menu_id: "menu-1".into(),
                record_id: "record-1".into(),
                version: 2,
            },
            idempotency_key: "click-1".into(),
            fields: vec![("decision".into(), TriggerValue::Bool(true))],
            requester_id: Some("requester-1".into()),
        }
    }

    fn event_button(id: &str, company_id: &str) -> WorkspaceButton {
        let mut button = button();
        button.id = id.into();
        button.company = company(company_id);
        button.target = TriggerTarget::Event {
            subscription: EventSubscription {
                company: company(company_id),
                ..subscription()
            },
        };
        button
    }

    #[test]
    fn approved_action_cannot_rebind_company_or_revision_by_reusing_key() {
        let live = live_cat(&bound_approve(1));
        let triggers = WorkspaceTriggers::new(vec![
            action_button("bind-1", "company-1"),
            action_button("bind-2", "company-2"),
        ])
        .unwrap();
        let Planned::Action(first) = triggers
            .plan_published(
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW,
                &live,
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        let Planned::Action(second) = triggers
            .plan_published(
                &action_definition("company-2"),
                &action_context("company-2"),
                &action_input("company-2"),
                NOW,
                &live,
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(first.action, "approve");
        assert_eq!(second.action, "approve");
        assert_eq!(first.company, company("company-1"));
        assert_eq!(second.company, company("company-2"));
        assert_eq!(first.revision, 2);
        assert_eq!(second.revision, 2);
        assert_ne!(first.delivery_id, second.delivery_id);
        let foreign_only =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert_eq!(
            code(foreign_only.plan_published(
                &action_definition("company-2"),
                &action_context("company-2"),
                &action_input("company-2"),
                NOW,
                &live,
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut moved = action_input("company-1");
        moved.record.version = 3;
        let Planned::Action(revised) = triggers
            .plan_published(
                &action_definition("company-1"),
                &action_context("company-1"),
                &moved,
                NOW,
                &live,
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(revised.company, company("company-1"));
        assert_eq!(revised.revision, 3);
        assert_ne!(revised.delivery_id, first.delivery_id);
        let mut next_schema = action_button("bind-9", "company-1");
        next_schema.target = TriggerTarget::Action {
            bound: bound_approve(2),
        };
        let Planned::Action(next) = next_schema
            .plan_published(
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW,
                &live_cat(&bound_approve(2)),
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(next.schema_version, 2);
        assert_ne!(next.delivery_id, first.delivery_id);
    }

    #[test]
    fn action_output_gate_rejects_unpublished_unbound_and_wildcard_fields() {
        let published = PublishedAction::new(
            FlowKind::Expense,
            "submit",
            1,
            vec![FieldSchema::new("amount", FieldKind::Integer, true).unwrap()],
            vec![
                FieldSchema::new("receipt", FieldKind::Text, true).unwrap(),
                FieldSchema::new("audit", FieldKind::Text, false).unwrap(),
            ],
            vec!["expense.submit".into()],
            false,
        )
        .unwrap();
        let receipt = vec![("receipt".into(), TriggerValue::Text("r1".into()))];
        assert!(check_action_output(&published, &["receipt".into()], &receipt).is_ok());
        assert!(
            check_action_output(
                &published,
                &["receipt".into(), "audit".into()],
                &receipt,
            )
            .is_ok()
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into()],
                &[
                    ("receipt".into(), TriggerValue::Text("r1".into())),
                    ("audit".into(), TriggerValue::Text("a1".into())),
                ],
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into()],
                &[("secret".into(), TriggerValue::Text("x".into()))],
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into()],
                &[("*".into(), TriggerValue::Text("x".into()))],
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(&published, &["*".into()], &receipt)),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(&published, &[], &receipt)),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into(), "secret".into()],
                &receipt,
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into(), "receipt".into()],
                &receipt,
            )),
            "GRAPH_ACTION_UNKNOWN_FIELD"
        );
        assert_eq!(
            code(check_action_output(&published, &["receipt".into()], &[])),
            "GRAPH_ACTION_MISSING_FIELD"
        );
        assert_eq!(
            code(check_action_output(
                &published,
                &["receipt".into()],
                &[("receipt".into(), TriggerValue::Integer(1))],
            )),
            "GRAPH_ACTION_TYPE_MISMATCH"
        );
    }

    #[test]
    fn approved_action_output_allowlist_is_carried_and_binds_delivery() {
        let Planned::Action(first) = action_button("bind-1", "company-1").plan_published(
            &action_definition("company-1"),
            &action_context("company-1"),
            &action_input("company-1"),
            NOW,
            &live_cat(&bound_approve(1)),
        )
        .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(first.output_fields, vec!["receipt".to_owned()]);
        let mut wide = action_button("bind-1", "company-1");
        wide.target = TriggerTarget::Action {
            bound: bound_approve_outputs(1, &["receipt", "audit"]),
        };
        let Planned::Action(second) = wide
            .plan_published(
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW,
                &live_cat(&bound_approve_outputs(1, &["receipt", "audit"])),
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            second.output_fields,
            vec!["receipt".to_owned(), "audit".to_owned()]
        );
        assert_eq!(first.action, second.action);
        assert_ne!(first.delivery_id, second.delivery_id);
    }

    #[test]
    fn same_slug_event_keys_bind_own_company() {
        let triggers = WorkspaceTriggers::new(vec![
            event_button("bind-1", "company-1"),
            event_button("bind-2", "company-2"),
        ])
        .unwrap();
        let Planned::Event(first) = triggers
            .plan(&definition(), &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        let mut foreign_definition = definition();
        foreign_definition.company_id = "company-2".into();
        let mut foreign_context = context();
        foreign_context.company = company("company-2");
        let mut foreign_input = input();
        foreign_input.record.company = company("company-2");
        let Planned::Event(second) = triggers
            .plan(&foreign_definition, &foreign_context, &foreign_input, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert!(first.delivery_id.starts_with("wst:"));
        assert_eq!(first.event.id, first.delivery_id);
        assert_eq!(second.event.id, second.delivery_id);
        assert_ne!(first.delivery_id, second.delivery_id);
        assert_ne!(first.scope.run_key, second.scope.run_key);
        assert_eq!(first.event.company, company("company-1"));
        assert_eq!(second.event.company, company("company-2"));
        assert_eq!(first.scope.company, company("company-1"));
        assert_eq!(second.scope.company, company("company-2"));
    }

    #[test]
    fn action_revalidation_rejects_revoked_stale_and_changed_approval() {
        let button = action_button("bind-1", "company-1");
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let live = live_cat(&bound_approve(1));
        let Planned::Action(planned) = button
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert!(
            button
                .revalidate_action_published(&planned, &definition, &context, &input, NOW + 1, &live)
                .is_ok()
        );
        let triggers = WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert!(
            triggers
                .revalidate_action_published(
                    &planned, &definition, &context, &input, NOW + 1, &live,
                )
                .is_ok()
        );
        assert!(
            triggers
                .dispatch_action_published(
                    &planned, &definition, &context, &input, NOW + 1, &live,
                )
                .is_ok()
        );
        let mut revoked_action = context.clone();
        revoked_action.permissions.retain(|v| v != "expense.approve");
        assert_eq!(
            code(
                button.revalidate_action_published(&planned, &definition, &revoked_action, &input, NOW + 1, &live)
            ),
            "GRAPH_ACTION_PERMISSION_DENIED"
        );
        let mut revoked_button = context.clone();
        revoked_button.permissions.retain(|v| v != "workspace.trigger");
        assert_eq!(
            code(
                button.revalidate_action_published(&planned, &definition, &revoked_button, &input, NOW + 1, &live)
            ),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(
                button.revalidate_action_published(
                    &planned,
                    &definition,
                    &context,
                    &input,
                    context.expires_at,
                    &live
                )
            ),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
        let mut moved = input.clone();
        moved.record.version = 3;
        assert_eq!(
            code(button.revalidate_action_published(&planned, &definition, &context, &moved, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut substituted = input.clone();
        substituted.requester_id = Some("requester-2".into());
        assert_eq!(
            code(
                button.revalidate_action_published(&planned, &definition, &context, &substituted, NOW + 1, &live)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut self_approved = input.clone();
        self_approved.requester_id = Some(context.user.clone());
        assert_eq!(
            code(
                button.revalidate_action_published(&planned, &definition, &context, &self_approved, NOW + 1, &live)
            ),
            "GRAPH_ACTION_SEPARATION_DENIED"
        );
        let mut narrowed = definition.clone();
        narrowed.fields = vec![field("decision", &["managers"])];
        assert_eq!(
            code(button.revalidate_action_published(&planned, &narrowed, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_FIELD_NOT_PERMITTED"
        );
        let mut draft = definition.clone();
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(
            code(button.revalidate_action_published(&planned, &draft, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED"
        );
        let mut tampered = planned.clone();
        tampered.revision = 9;
        assert_eq!(
            code(button.revalidate_action_published(&tampered, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn dispatch_rejects_action_version_bump_and_stale_payload() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let live = live_cat(&bound_approve(1));
        let Planned::Action(planned) = action_button("bind-1", "company-1")
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        let current =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert!(
            current
                .dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)
                .is_ok()
        );
        let mut bumped = action_button("bind-1", "company-1");
        bumped.target = TriggerTarget::Action {
            bound: bound_approve(2),
        };
        let bumped_triggers = WorkspaceTriggers::new(vec![bumped.clone()]).unwrap();
        assert_eq!(
            code(
                bumped_triggers.dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(bumped.revalidate_action_published(&planned, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut changed_payload = input.clone();
        changed_payload.fields = vec![("decision".into(), TriggerValue::Bool(false))];
        assert_eq!(
            code(current.dispatch_action_published(
                &planned,
                &definition,
                &context,
                &changed_payload,
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_version = planned.clone();
        wrong_version.schema_version = 2;
        assert_eq!(
            code(
                current.dispatch_action_published(&wrong_version, &definition, &context, &input, NOW + 1, &live)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_owner = planned.clone();
        wrong_owner.owner = "other".into();
        assert_eq!(
            code(current.dispatch_action_published(&wrong_owner, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_action = planned.clone();
        wrong_action.action = "submit".into();
        assert_eq!(
            code(current.dispatch_action_published(&wrong_action, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_outputs = planned.clone();
        wrong_outputs.output_fields = vec!["audit".into()];
        assert_eq!(
            code(current.dispatch_action_published(&wrong_outputs, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_fields = planned.clone();
        wrong_fields.fields = vec![("decision".into(), TriggerValue::Bool(false))];
        assert_eq!(
            code(current.dispatch_action_published(&wrong_fields, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut wrong_delivery = planned.clone();
        wrong_delivery.delivery_id = "wst:00".into();
        assert_eq!(
            code(
                current.dispatch_action_published(&wrong_delivery, &definition, &context, &input, NOW + 1, &live)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn menu_version_bump_stales_approved_action_and_event() {
        let event_definition = definition();
        let Planned::Event(before) = triggers()
            .plan(&event_definition, &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        let mut bumped_definition = event_definition.clone();
        bumped_definition.version = 4;
        let Planned::Event(after) = triggers()
            .plan(&bumped_definition, &context(), &input(), NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_ne!(before.delivery_id, after.delivery_id);
        assert_eq!(before.event.event_type, after.event.event_type);
        assert_eq!(before.event.company, after.event.company);
        let act_definition = action_definition("company-1");
        let act_context = action_context("company-1");
        let act_input = action_input("company-1");
        let live = live_cat(&bound_approve(1));
        let registry = WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        let Planned::Action(planned) = registry
            .plan_published(&act_definition, &act_context, &act_input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        let mut republished = act_definition.clone();
        republished.version = 4;
        let Planned::Action(current) = registry
            .plan_published(&republished, &act_context, &act_input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_ne!(current.delivery_id, planned.delivery_id);
        assert_eq!(current.action, planned.action);
        assert_eq!(current.company, planned.company);
        assert_eq!(current.revision, planned.revision);
        assert_eq!(current.schema_version, planned.schema_version);
        assert_eq!(
            code(registry.revalidate_action_published(
                &planned,
                &republished,
                &act_context,
                &act_input,
                NOW + 1,
                &live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(registry.dispatch_action_published(
                &planned,
                &republished,
                &act_context,
                &act_input,
                NOW + 1,
                &live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            registry
                .dispatch_action_published(
                    &planned,
                    &act_definition,
                    &act_context,
                    &act_input,
                    NOW + 1,
                    &live,
                )
                .unwrap(),
            planned
        );
        let mut versionless = act_definition.clone();
        versionless.version = 0;
        assert_eq!(
            code(registry.plan_published(&versionless, &act_context, &act_input, NOW, &live)),
            "WORKSPACE_TRIGGER_INVALID"
        );
    }

    #[test]
    fn workspace_role_authorizes_audience_gated_action() {
        let mut definition = action_definition("company-1");
        definition.fields = vec![field("decision", &["managers"])];
        let button = action_button("bind-1", "company-1");
        let input = action_input("company-1");
        let mut manager = action_context("company-1");
        manager.roles = vec!["managers".into()];
        manager.visible_menus = Vec::new();
        let Planned::Action(planned) = button
            .plan_published(&definition, &manager, &input, NOW, &live_cat(&bound_approve(1)))
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(planned.action, "approve");
        let mut staff = action_context("company-1");
        staff.roles = vec!["staff".into()];
        staff.visible_menus = Vec::new();
        assert_eq!(
            code(button.plan_published(&definition, &staff, &input, NOW, &live_cat(&bound_approve(1)))),
            "WORKSPACE_TRIGGER_MENU_NOT_VISIBLE"
        );
    }

    #[test]
    fn dispatch_rejects_workspace_switch_and_revoked_binding() {
        let live = live_cat(&bound_approve(1));
        let triggers = WorkspaceTriggers::new(vec![
            action_button("bind-1", "company-1"),
            action_button("bind-2", "company-2"),
        ])
        .unwrap();
        let Planned::Action(planned) = triggers
            .plan_published(
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW,
                &live,
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned,
                &action_definition("company-2"),
                &action_context("company-2"),
                &action_input("company-2"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned,
                &action_definition("company-2"),
                &action_context("company-2"),
                &action_input("company-1"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned,
                &action_definition("company-1"),
                &action_context("company-2"),
                &action_input("company-1"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let foreign_only =
            WorkspaceTriggers::new(vec![action_button("bind-2", "company-2")]).unwrap();
        assert_eq!(
            code(foreign_only.dispatch_action_published(
                &planned,
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let revoked = WorkspaceTriggers::new(Vec::new()).unwrap();
        assert_eq!(
            code(revoked.dispatch_action_published(
                &planned,
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_BUTTON_NOT_FOUND"
        );
        let mut wrong_company = planned.clone();
        wrong_company.company = company("company-2");
        assert_eq!(
            code(triggers.dispatch_action_published(
                &wrong_company,
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(action_button("bind-1", "company-1").revalidate_action_published(
                &planned,
                &action_definition("company-2"),
                &action_context("company-2"),
                &action_input("company-2"),
                NOW + 1,
                &live
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    #[test]
    fn dispatch_rejects_rebound_id_owner_and_event_target() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let live = live_cat(&bound_approve(1));
        let Planned::Action(planned) = action_button("bind-1", "company-1")
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        let rebound =
            WorkspaceTriggers::new(vec![action_button("bind-2", "company-1")]).unwrap();
        assert_eq!(
            code(rebound.dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut other_owner = action_button("bind-1", "company-1");
        other_owner.target = TriggerTarget::Action {
            bound: bound_approve_owner(1, &["receipt"], FlowKind::Payroll),
        };
        let other_owner = WorkspaceTriggers::new(vec![other_owner]).unwrap();
        assert_eq!(
            code(other_owner.dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut event_target = button();
        event_target.id = "bind-9".into();
        event_target.button_id = "approve-expense".into();
        event_target.fields = vec!["decision".into()];
        let event_target = WorkspaceTriggers::new(vec![event_target]).unwrap();
        assert_eq!(
            code(event_target.dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }

    struct LiveCat {
        actions: Vec<PublishedAction>,
        denied: Vec<String>,
    }

    impl ActionCataloguePort for LiveCat {
        fn published(
            &self,
            owner: FlowKind,
            action: &str,
        ) -> Option<&PublishedAction> {
            self.actions
                .iter()
                .find(|item| item.owner() == owner && item.name() == action)
        }

        fn denied_fields(&self) -> &[String] {
            &self.denied
        }
    }

    fn live_cat(bound: &BoundAction) -> LiveCat {
        LiveCat {
            actions: vec![bound.published().clone()],
            denied: Vec::new(),
        }
    }

    #[test]
    fn dispatch_published_rejects_changed_live_revision_revoked_denied_and_principal() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let base = bound_approve(1).published().clone();
        let live = LiveCat {
            actions: vec![base.clone()],
            denied: Vec::new(),
        };
        let triggers =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        let Planned::Action(planned) = triggers
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            triggers
                .dispatch_action_published(
                    &planned, &definition, &context, &input, NOW + 1, &live,
                )
                .unwrap(),
            planned
        );
        let bumped = LiveCat {
            actions: vec![bound_approve(2).published().clone()],
            denied: Vec::new(),
        };
        assert_eq!(
            code(triggers.plan_published(
                &definition, &context, &input, NOW, &bumped,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &context, &input, NOW + 1, &bumped,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let revoked = LiveCat {
            actions: vec![published_submit()],
            denied: Vec::new(),
        };
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &context, &input, NOW + 1, &revoked,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let denied = LiveCat {
            actions: vec![base],
            denied: vec!["Decision".into()],
        };
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &context, &input, NOW + 1, &denied,
            )),
            "GRAPH_ACTION_FIELD_DENIED"
        );
        let mut other_actor = context.clone();
        other_actor.user = "user-2".into();
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &other_actor, &input, NOW + 1, &live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &other_actor, &input, NOW + 1, &live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut moved = input.clone();
        moved.record.version = 3;
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &context, &moved, NOW + 1, &live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut self_approved = input.clone();
        self_approved.requester_id = Some(context.user.clone());
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned,
                &definition,
                &context,
                &self_approved,
                NOW + 1,
                &live,
            )),
            "GRAPH_ACTION_SEPARATION_DENIED"
        );
    }

    #[test]
    fn replay_after_catalogue_removal_fails_without_second_dispatch() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let base = bound_approve(1).published().clone();
        let live = LiveCat {
            actions: vec![base],
            denied: Vec::new(),
        };
        let triggers =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        let Planned::Action(planned) = triggers
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            triggers
                .dispatch_action_published(
                    &planned, &definition, &context, &input, NOW + 1, &live,
                )
                .unwrap(),
            planned
        );
        let removed = LiveCat {
            actions: Vec::new(),
            denied: Vec::new(),
        };
        assert_eq!(
            code(triggers.plan_published(
                &definition, &context, &input, NOW + 1, &removed,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.revalidate_action_published(
                &planned, &definition, &context, &input, NOW + 1, &removed,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.dispatch_action_published(
                &planned, &definition, &context, &input, NOW + 1, &removed,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let bumped = LiveCat {
            actions: vec![bound_approve(2).published().clone()],
            denied: Vec::new(),
        };
        assert_eq!(
            code(triggers.revalidate_action_published(
                &planned, &definition, &context, &input, NOW + 1, &bumped,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn replay_across_republished_contract_same_version_is_stale() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let triggers =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        let Planned::Action(planned) = triggers
            .plan_published(
                &definition,
                &context,
                &input,
                NOW,
                &live_cat(&bound_approve(1)),
            )
            .unwrap()
        else {
            panic!("expected action plan");
        };
        let identical =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert_eq!(
            identical
                .dispatch_action_published(
                    &planned,
                    &definition,
                    &context,
                    &input,
                    NOW + 1,
                    &live_cat(&bound_approve(1)),
                )
                .unwrap(),
            planned
        );
        let weakened = bound_approve_contract(&["expense.submit"], false);
        let mut weakened_button = action_button("bind-1", "company-1");
        weakened_button.target = TriggerTarget::Action { bound: weakened.clone() };
        let weakened_triggers = WorkspaceTriggers::new(vec![weakened_button]).unwrap();
        let weakened_live = live_cat(&weakened);
        let Planned::Action(current) = weakened_triggers
            .plan_published(&definition, &context, &input, NOW, &weakened_live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_ne!(current.delivery_id, planned.delivery_id);
        assert_eq!(current.action, planned.action);
        assert_eq!(current.schema_version, planned.schema_version);
        assert_eq!(
            code(weakened_triggers.revalidate_action_published(
                &planned,
                &definition,
                &context,
                &input,
                NOW + 1,
                &weakened_live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(weakened_triggers.dispatch_action_published(
                &planned,
                &definition,
                &context,
                &input,
                NOW + 1,
                &weakened_live,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn snapshot_action_variants_fail_closed_without_live_catalogue() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let live = live_cat(&bound_approve(1));
        let triggers =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert_eq!(
            code(triggers.plan(&definition, &context, &input, NOW)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(action_button("bind-1", "company-1").plan(&definition, &context, &input, NOW)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let Planned::Action(planned) = triggers
            .plan_published(&definition, &context, &input, NOW, &live)
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            code(triggers.revalidate_action(&planned, &definition, &context, &input, NOW + 1)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(triggers.dispatch_action(&planned, &definition, &context, &input, NOW + 1)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            triggers
                .dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live)
                .unwrap(),
            planned
        );
    }

    #[test]
    fn event_binding_rejects_stale_live_subscription_before_staging() {
        let triggers = triggers();
        let definition = definition();
        let context = context();
        let input = input();
        let Planned::Event(planned) = triggers.plan(&definition, &context, &input, NOW).unwrap()
        else {
            panic!("expected event plan");
        };
        let matching = EventSubscriptions::new(vec![subscription()]).unwrap();
        assert!(
            triggers
                .bind_event(&matching, &definition, &context, &input, &planned)
                .is_ok()
        );
        let mut moved = subscription();
        moved.workflow = "other".into();
        let stale_workflow = EventSubscriptions::new(vec![moved]).unwrap();
        assert_eq!(
            code(triggers.bind_event(
                &stale_workflow,
                &definition,
                &context,
                &input,
                &planned
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut renoded = subscription();
        renoded.start_node = "x".into();
        let stale_node = EventSubscriptions::new(vec![renoded]).unwrap();
        assert_eq!(
            code(triggers.bind_event(
                &stale_node,
                &definition,
                &context,
                &input,
                &planned
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let missing = EventSubscriptions::new(Vec::new()).unwrap();
        assert_eq!(
            code(triggers.bind_event(
                &missing,
                &definition,
                &context,
                &input,
                &planned
            )),
            "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND"
        );
    }

    #[test]
    fn live_subscription_scoped_to_event_buttons() {
        let triggers = triggers();
        let definition = definition();
        let context = context();
        let input = input();
        assert_eq!(
            triggers
                .live_subscription(&definition, &context, &input)
                .unwrap(),
            &subscription()
        );
        let actions = WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert_eq!(
            code(actions.live_subscription(
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
            )),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut foreign = self::context();
        foreign.company = company("company-2");
        assert_eq!(
            code(triggers.live_subscription(&definition, &foreign, &input)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut other_menu = self::definition();
        other_menu.id = "menu-2".into();
        assert_eq!(
            code(triggers.live_subscription(&other_menu, &context, &input)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut missing = self::input();
        missing.button_id = "missing".into();
        assert_eq!(
            code(triggers.live_subscription(&definition, &context, &missing)),
            "WORKSPACE_TRIGGER_BUTTON_NOT_FOUND"
        );
    }

    #[test]
    fn event_replay_dispatch_rejects_field_and_sale_substitution() {
        let definition = definition();
        let context = context();
        let input = input();
        let live = EventSubscriptions::new(vec![subscription()]).unwrap();
        let triggers = triggers();
        let Planned::Event(planned) = triggers.plan(&definition, &context, &input, NOW).unwrap()
        else {
            panic!("expected event plan");
        };
        assert_eq!(
            triggers
                .dispatch_event(&live, &planned, &definition, &context, &input, NOW + 1)
                .unwrap(),
            planned
        );
        assert!(
            triggers
                .revalidate_event(&live, &planned, &definition, &context, &input, NOW + 1)
                .is_ok()
        );
        let mut changed = input.clone();
        changed.fields = vec![("status".into(), TriggerValue::Text("closed".into()))];
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &changed, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut omitted = input.clone();
        omitted.fields = Vec::new();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &omitted, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut manager = context.clone();
        manager.roles = vec!["managers".into()];
        let mut rewarded = input.clone();
        rewarded.fields = vec![
            ("status".into(), TriggerValue::Text("open".into())),
            ("note".into(), TriggerValue::Text("party-1".into())),
        ];
        let Planned::Event(rewarded_plan) = triggers
            .plan(&definition, &manager, &rewarded, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        let mut substituted = rewarded.clone();
        substituted.fields = vec![
            ("status".into(), TriggerValue::Text("open".into())),
            ("note".into(), TriggerValue::Text("party-2".into())),
        ];
        assert_eq!(
            code(triggers.dispatch_event(
                &live,
                &rewarded_plan,
                &definition,
                &manager,
                &substituted,
                NOW + 1,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut moved_sale = input.clone();
        moved_sale.record.record_id = "record-2".into();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &moved_sale, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut moved_version = input.clone();
        moved_version.record.version = 3;
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &moved_version, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut foreign_company = input.clone();
        foreign_company.record.company = company("company-2");
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &foreign_company, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut other_actor = context.clone();
        other_actor.user = "user-2".into();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &other_actor, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut other_click = input.clone();
        other_click.idempotency_key = "click-2".into();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &other_click, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut tampered = planned.clone();
        tampered.delivery_id = "wst:00".into();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &tampered, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut tampered = planned.clone();
        tampered.event.company = company("company-2");
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &tampered, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut tampered = planned.clone();
        tampered.scope.run_key = "evt:00".into();
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &tampered, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut moved = subscription();
        moved.workflow = "other".into();
        let stale_live = EventSubscriptions::new(vec![moved]).unwrap();
        assert_eq!(
            code(
                triggers.dispatch_event(&stale_live, &planned, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let missing = EventSubscriptions::new(Vec::new()).unwrap();
        assert_eq!(
            code(
                triggers.dispatch_event(&missing, &planned, &definition, &context, &input, NOW + 1)
            ),
            "GRAPH_EVENT_SUBSCRIPTION_NOT_FOUND"
        );
        let mut denied = context.clone();
        denied.permissions = vec!["expense.submit".into()];
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &denied, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_PERMISSION_REQUIRED"
        );
        assert_eq!(
            code(triggers.dispatch_event(
                &live,
                &planned,
                &definition,
                &context,
                &input,
                context.expires_at,
            )),
            "WORKSPACE_TRIGGER_CONTEXT_EXPIRED"
        );
        let mut draft = definition.clone();
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &draft, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED"
        );
        let mut bumped = definition.clone();
        bumped.version = 4;
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &bumped, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let actions =
            WorkspaceTriggers::new(vec![action_button("bind-1", "company-1")]).unwrap();
        assert_eq!(
            code(actions.dispatch_event(
                &live,
                &planned,
                &action_definition("company-1"),
                &action_context("company-1"),
                &action_input("company-1"),
                NOW + 1,
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn event_dispatch_rejects_workspace_rollback() {
        let definition = definition();
        let context = context();
        let input = input();
        let live = EventSubscriptions::new(vec![subscription()]).unwrap();
        let triggers = triggers();
        let Planned::Event(planned) = triggers.plan(&definition, &context, &input, NOW).unwrap()
        else {
            panic!("expected event plan");
        };
        assert_eq!(
            triggers
                .dispatch_event(&live, &planned, &definition, &context, &input, NOW + 1)
                .unwrap(),
            planned
        );
        let mut rolled_record = input.clone();
        rolled_record.record.version = 1;
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &planned, &definition, &context, &rolled_record, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(
                triggers.revalidate_event(&live, &planned, &definition, &context, &rolled_record, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut forward = definition.clone();
        forward.version = 4;
        let Planned::Event(forward_plan) = triggers
            .plan(&forward, &context, &input, NOW)
            .unwrap()
        else {
            panic!("expected event plan");
        };
        assert_eq!(
            code(
                triggers.dispatch_event(&live, &forward_plan, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    fn bound_decision_note(fields: &[&str]) -> BoundAction {
        let published = PublishedAction::new(
            FlowKind::Expense,
            "approve",
            1,
            vec![
                FieldSchema::new("decision", FieldKind::Bool, true).unwrap(),
                FieldSchema::new("note", FieldKind::Text, false).unwrap(),
            ],
            vec![FieldSchema::new("receipt", FieldKind::Text, true).unwrap()],
            vec!["expense.approve".into()],
            true,
        )
        .unwrap();
        let catalogue = ActionCatalogue::new(vec!["secret".into()], vec![published]).unwrap();
        let document = GraphDocument::new(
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
        .unwrap();
        let binding = ActionBinding {
            node_id: "t",
            owner: FlowKind::Expense.as_str(),
            action: "approve",
            schema_version: 1,
            fields,
            output_fields: &["receipt"],
        };
        compile_graph_actions(&document, &[binding], &catalogue)
            .unwrap()
            .get("t")
            .unwrap()
            .clone()
    }

    fn decision_note_button(fields: &[&str]) -> WorkspaceButton {
        let mut button = action_button("bind-1", "company-1");
        button.fields = fields.iter().map(|field| (*field).to_owned()).collect();
        button.target = TriggerTarget::Action {
            bound: bound_decision_note(fields),
        };
        button
    }

    #[test]
    fn stale_action_approval_rejects_new_published_input_scope() {
        let definition = action_definition("company-1");
        let context = action_context("company-1");
        let input = action_input("company-1");
        let narrow = bound_decision_note(&["decision"]);
        let triggers = WorkspaceTriggers::new(vec![decision_note_button(&["decision"])]).unwrap();
        let Planned::Action(planned) = triggers
            .plan_published(&definition, &context, &input, NOW, &live_cat(&narrow))
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_eq!(
            triggers
                .dispatch_action_published(&planned, &definition, &context, &input, NOW + 1, &live_cat(&narrow))
                .unwrap(),
            planned
        );
        let wide = bound_decision_note(&["decision", "note"]);
        let wide_triggers =
            WorkspaceTriggers::new(vec![decision_note_button(&["decision", "note"])]).unwrap();
        let Planned::Action(current) = wide_triggers
            .plan_published(&definition, &context, &input, NOW, &live_cat(&wide))
            .unwrap()
        else {
            panic!("expected action plan");
        };
        assert_ne!(current.delivery_id, planned.delivery_id);
        assert_eq!(
            code(wide_triggers.revalidate_action_published(
                &planned,
                &definition,
                &context,
                &input,
                NOW + 1,
                &live_cat(&wide),
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        assert_eq!(
            code(wide_triggers.dispatch_action_published(
                &planned,
                &definition,
                &context,
                &input,
                NOW + 1,
                &live_cat(&wide),
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut repermitted = decision_note_button(&["decision"]);
        repermitted.permission = "expense.submit".into();
        let repermitted_triggers = WorkspaceTriggers::new(vec![repermitted]).unwrap();
        assert_eq!(
            code(repermitted_triggers.dispatch_action_published(
                &planned,
                &definition,
                &context,
                &input,
                NOW + 1,
                &live_cat(&narrow),
            )),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn stale_event_approval_rejects_new_button_scope() {
        let definition = definition();
        let context = context();
        let input = input();
        let live = EventSubscriptions::new(vec![subscription()]).unwrap();
        let Planned::Event(planned) = triggers().plan(&definition, &context, &input, NOW).unwrap()
        else {
            panic!("expected event plan");
        };
        assert_eq!(
            triggers()
                .dispatch_event(&live, &planned, &definition, &context, &input, NOW + 1)
                .unwrap(),
            planned
        );
        let mut narrowed = button();
        narrowed.fields = vec!["status".into()];
        let narrowed = WorkspaceTriggers::new(vec![narrowed]).unwrap();
        assert_eq!(
            code(narrowed.dispatch_event(&live, &planned, &definition, &context, &input, NOW + 1)),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
        let mut repermitted = button();
        repermitted.permission = "expense.submit".into();
        let repermitted = WorkspaceTriggers::new(vec![repermitted]).unwrap();
        assert_eq!(
            code(
                repermitted.dispatch_event(&live, &planned, &definition, &context, &input, NOW + 1)
            ),
            "WORKSPACE_TRIGGER_APPROVAL_STALE"
        );
    }

    #[test]
    fn live_subscription_enforces_exact_published_scope() {
        let triggers = triggers();
        let definition = definition();
        let context = context();
        let input = input();
        assert!(triggers.live_subscription(&definition, &context, &input).is_ok());
        let mut draft = self::definition();
        draft.state = MenuDefinitionState::Draft;
        assert_eq!(
            code(triggers.live_subscription(&draft, &context, &input)),
            "WORKSPACE_TRIGGER_MENU_NOT_PUBLISHED"
        );
        let mut versionless = self::definition();
        versionless.version = 0;
        assert_eq!(
            code(triggers.live_subscription(&versionless, &context, &input)),
            "WORKSPACE_TRIGGER_INVALID"
        );
        let mut foreign_definition = self::definition();
        foreign_definition.company_id = "company-2".into();
        assert_eq!(
            code(triggers.live_subscription(&foreign_definition, &context, &input)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut foreign_record = self::input();
        foreign_record.record.company = company("company-2");
        assert_eq!(
            code(triggers.live_subscription(&definition, &context, &foreign_record)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
        let mut foreign_menu = self::input();
        foreign_menu.record.menu_id = "menu-2".into();
        assert_eq!(
            code(triggers.live_subscription(&definition, &context, &foreign_menu)),
            "WORKSPACE_TRIGGER_SCOPE_MISMATCH"
        );
    }
}
