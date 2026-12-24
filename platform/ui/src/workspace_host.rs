use std::collections::BTreeSet;
use std::fmt;

use dioxus::prelude::*;
use erpx_contracts::workspace::{
    MAX_FORM_FIELDS, MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_NODES, MAX_PAGES, MAX_ROUTE_CHARS,
    MAX_TEXT_CHARS, MAX_TITLE_CHARS, MAX_VALUES,
};

use crate::workspace_kanban::{KanbanBoardView, KanbanPortHandle, KanbanState};
use crate::workspace_renderer::{
    host_stamp, safe_href, ApprovedHostError, ApprovedWidget, ApprovedWidgetEvent,
    ApprovedWidgetHost, FieldValueView, ProjectedParseError, WorkspaceDocumentView,
    WorkspaceNodeView, WorkspacePageRenderer, WorkspacePageView, WorkspaceRenderContext,
    parse_projected_document,
};
use crate::workspace_form::{FormField, FormPortHandle, FormState};
use crate::workspace_table::{TableColumn, TableGrant, TableRow, TableState};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupplementaryHostError {
    NoContext,
    InvalidContext,
    Expired,
    UnknownPage(String),
    CoreRoute(String),
    WrongPage { host: String, page: String },
    DeniedWidget(String),
    Widgets(ApprovedHostError),
    InvalidDocument(ProjectedParseError),
}

impl fmt::Display for SupplementaryHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoContext => f.write_str("authorized render context required"),
            Self::InvalidContext => f.write_str("invalid render context"),
            Self::Expired => f.write_str("render context expired"),
            Self::UnknownPage(page) => write!(f, "unknown supplementary page: {page}"),
            Self::CoreRoute(route) => write!(f, "not a supplementary page route: {route}"),
            Self::WrongPage { host, page } => {
                write!(f, "approved widget host for {host} cannot render page {page}")
            }
            Self::DeniedWidget(widget) => {
                write!(f, "forged or unauthorized approved widget: {widget}")
            }
            Self::Widgets(error) => write!(f, "{error}"),
            Self::InvalidDocument(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SupplementaryHostError {}

fn supplementary_route(route: &str) -> bool {
    route.len() > 4
        && route.starts_with("ext/")
        && !route.split('/').any(|segment| segment.is_empty() || segment == "..")
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
}

fn title_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_TITLE_CHARS
        && !value.chars().any(char::is_control)
}

fn label_ok(value: &Option<String>) -> bool {
    value
        .as_ref()
        .is_none_or(|label| bounded(label, MAX_LABEL_CHARS))
}

fn value_ok(value: &FieldValueView) -> bool {
    match value {
        FieldValueView::Text(text) => bounded(text, MAX_TEXT_CHARS),
        FieldValueView::Number(_) | FieldValueView::Boolean(_) => true,
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_segment(segment: &str) -> Option<String> {
    let bytes = segment.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                if index + 2 >= bytes.len() {
                    return None;
                }
                decoded.push(hex_value(bytes[index + 1])? * 16 + hex_value(bytes[index + 2])?);
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

fn has_encoded_traversal(path: &str) -> bool {
    path.split('/').any(|segment| {
        if !segment.contains('%') {
            return false;
        }
        match percent_decode_segment(segment) {
            None => true,
            Some(decoded) => {
                decoded == ".."
                    || decoded.contains('/')
                    || decoded.contains('\\')
                    || decoded.contains('%')
                    || decoded
                        .chars()
                        .any(|character| character.is_control() || character.is_whitespace())
            }
        }
    })
}

fn url_path_ok(path: &str) -> bool {
    !path.is_empty()
        && !path.contains("//")
        && !path.contains('\\')
        && !has_encoded_traversal(path)
        && path.split('/').all(|segment| segment != "..")
        && path.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(
                    byte,
                    b'-' | b'.' | b'_' | b'~' | b'/' | b'?' | b'&' | b'=' | b'#' | b'+' | b',' | b':'
                        | b';'
                )
        })
}

fn route_ok(route: &str) -> bool {
    route.chars().count() <= MAX_ROUTE_CHARS
        && !route.chars().any(char::is_whitespace)
        && url_path_ok(route)
}

fn node_ok(node: &WorkspaceNodeView) -> bool {
    if !id_ok(node.id()) {
        return false;
    }
    match node {
        WorkspaceNodeView::Section { label, text, .. } => {
            label_ok(label) && text.as_ref().is_none_or(|text| bounded(text, MAX_TEXT_CHARS))
        }
        WorkspaceNodeView::Text { label, text, .. } => {
            label_ok(label) && bounded(text, MAX_TEXT_CHARS)
        }
        WorkspaceNodeView::FieldValue { label, value, .. } => {
            label_ok(label) && value.as_ref().is_none_or(value_ok)
        }
        WorkspaceNodeView::FieldList { label, values, .. } => {
            label_ok(label) && values.len() <= MAX_VALUES && values.iter().all(value_ok)
        }
        WorkspaceNodeView::Link { label, url, .. } => {
            !label.trim().is_empty()
                && label.trim() == label.as_str()
                && bounded(label, MAX_LABEL_CHARS)
                && safe_href(url)
        }
        WorkspaceNodeView::Status {
            label,
            true_label,
            false_label,
            ..
        } => label_ok(label) && label_ok(true_label) && label_ok(false_label),
        WorkspaceNodeView::Form {
            id,
            label,
            field_ids,
        } => {
            label_ok(label)
                && !field_ids.is_empty()
                && field_ids.len() <= MAX_FORM_FIELDS
                && field_ids.iter().all(|field_id| id_ok(field_id))
                && field_ids.iter().all(|field_id| field_id != id)
                && {
                    let mut seen = BTreeSet::new();
                    field_ids.iter().all(|field_id| seen.insert(field_id))
                }
        }
    }
}

fn invalid_document(message: &str) -> SupplementaryHostError {
    SupplementaryHostError::InvalidDocument(ProjectedParseError::Invalid(message.to_owned()))
}

fn validate_document(document: &WorkspaceDocumentView) -> Result<(), SupplementaryHostError> {
    if !id_ok(&document.id)
        || !title_ok(&document.title)
        || document.version < 1
        || document.pages.len() > MAX_PAGES
    {
        return Err(invalid_document("invalid projected workspace document"));
    }
    let mut page_ids = BTreeSet::new();
    for page in &document.pages {
        if !id_ok(&page.id)
            || !title_ok(&page.title)
            || !route_ok(&page.route)
            || page.nodes.len() > MAX_NODES
            || !page_ids.insert(page.id.clone())
        {
            return Err(invalid_document("invalid projected workspace page"));
        }
        let mut node_ids = BTreeSet::new();
        if page
            .nodes
            .iter()
            .any(|node| !node_ok(node) || !node_ids.insert(node.id().to_owned()))
        {
            return Err(invalid_document("invalid projected workspace node"));
        }
        let field_value_ids: BTreeSet<&str> = page
            .nodes
            .iter()
            .filter_map(|node| match node {
                WorkspaceNodeView::FieldValue { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let mut claimed_field_ids = BTreeSet::new();
        for node in &page.nodes {
            let WorkspaceNodeView::Form { id, field_ids, .. } = node else {
                continue;
            };
            if field_ids.contains(id)
                || field_ids
                    .iter()
                    .any(|field_id| !field_value_ids.contains(field_id.as_str()))
                || field_ids
                    .iter()
                    .any(|field_id| !claimed_field_ids.insert(field_id.clone()))
            {
                return Err(invalid_document("invalid projected workspace form"));
            }
        }
    }
    Ok(())
}

fn denied_widget(id: &str, reason: &str) -> SupplementaryHostError {
    SupplementaryHostError::DeniedWidget(format!("{id}: {reason}"))
}

fn validate_table(
    ctx: &WorkspaceRenderContext,
    id: &str,
    columns: &[TableColumn],
    rows: &[TableRow],
    grant: &TableGrant,
    page_size: u32,
    now_ms: i64,
) -> Result<(), SupplementaryHostError> {
    if !grant.is_live(now_ms) {
        return Err(denied_widget(id, "table grant is not live"));
    }
    if grant
        .permissions()
        .iter()
        .any(|permission| !ctx.has_permission(permission))
    {
        return Err(denied_widget(id, "table grant exceeds render context"));
    }
    for column in columns {
        let held = column
            .permission
            .as_deref()
            .is_none_or(|permission| ctx.has_permission(permission));
        if !held || !grant.allows(column.permission.as_deref()) {
            return Err(denied_widget(id, "table column exceeds grant"));
        }
    }
    for row in rows {
        let held = row
            .permission
            .as_deref()
            .is_none_or(|permission| ctx.has_permission(permission));
        if !held || !grant.allows(row.permission.as_deref()) {
            return Err(denied_widget(id, "table row is hidden"));
        }
        for (column_id, value) in &row.values {
            if value.is_none() {
                continue;
            }
            let Some(column) = columns.iter().find(|column| &column.id == column_id) else {
                return Err(denied_widget(id, "table row references unknown column"));
            };
            if !column.visible {
                return Err(denied_widget(id, "table row carries hidden column data"));
            }
            if !grant.allows(column.permission.as_deref()) {
                return Err(denied_widget(id, "table row carries denied column data"));
            }
        }
    }
    let size = usize::try_from(page_size).unwrap_or(usize::MAX);
    TableState::new(columns.to_vec(), rows.to_vec(), grant.clone(), size)
        .map_err(|error| denied_widget(id, &error.to_string()))?;
    Ok(())
}

fn validate_kanban(
    ctx: &WorkspaceRenderContext,
    width: u32,
    has_port: bool,
    id: &str,
    board: &KanbanBoardView,
    can_move: bool,
    permissions: &[String],
    required_permission: &Option<String>,
) -> Result<(), SupplementaryHostError> {
    if permissions
        .iter()
        .any(|permission| !ctx.has_permission(permission))
    {
        return Err(denied_widget(id, "kanban permissions exceed render context"));
    }
    if can_move {
        if !has_port {
            return Err(denied_widget(id, "kanban move requires a port"));
        }
        if let Some(required) = required_permission.as_deref() {
            if !ctx.has_permission(required) {
                return Err(denied_widget(id, "kanban move permission not held"));
            }
        }
    }
    let state = KanbanState::new(
        board.clone(),
        can_move,
        permissions.to_vec(),
        required_permission.clone(),
        width,
    );
    if let Some(error) = state.schema() {
        return Err(denied_widget(id, &error.to_string()));
    }
    Ok(())
}

fn validate_form(
    ctx: &WorkspaceRenderContext,
    has_port: bool,
    id: &str,
    fields: &[FormField],
    values: &[(String, Option<FieldValueView>)],
    seed: &str,
    grant: &TableGrant,
    now_ms: i64,
) -> Result<(), SupplementaryHostError> {
    if !grant.is_live(now_ms) {
        return Err(denied_widget(id, "form grant is not live"));
    }
    if grant
        .permissions()
        .iter()
        .any(|permission| !ctx.has_permission(permission))
    {
        return Err(denied_widget(id, "form grant exceeds render context"));
    }
    if !has_port {
        return Err(denied_widget(id, "form submission requires a port"));
    }
    if let Some(error) =
        FormState::new(fields.to_vec(), values.to_vec(), seed.to_owned()).schema_error()
    {
        return Err(denied_widget(id, &error.to_string()));
    }
    Ok(())
}

fn validate_widgets(
    ctx: &WorkspaceRenderContext,
    host: &ApprovedWidgetHost,
    now_ms: i64,
) -> Result<(), SupplementaryHostError> {
    for widget in &host.widgets {
        match widget {
            ApprovedWidget::Table {
                id,
                columns,
                rows,
                grant,
                page_size,
                ..
            } => validate_table(ctx, id, columns, rows, grant, *page_size, now_ms)?,
            ApprovedWidget::Kanban {
                id,
                board,
                can_move,
                permissions,
                required_permission,
                ..
            } => validate_kanban(
                ctx,
                host.width,
                host.kanban_port.is_some(),
                id,
                board,
                *can_move,
                permissions,
                required_permission,
            )?,
            ApprovedWidget::Form {
                id,
                fields,
                values,
                seed,
                grant,
                ..
            } => validate_form(
                ctx,
                host.form_port.is_some(),
                id,
                fields,
                values,
                seed,
                grant,
                now_ms,
            )?,
            _ => {}
        }
    }
    Ok(())
}

fn validate_widget_bindings(
    page: &WorkspacePageView,
    widgets: &[ApprovedWidget],
) -> Result<(), SupplementaryHostError> {
    for widget in widgets {
        let ApprovedWidget::Form { id, fields, .. } = widget else {
            continue;
        };
        let node = page.nodes.iter().find(|node| node.id() == id.as_str());
        let Some(WorkspaceNodeView::Form { field_ids, .. }) = node else {
            return Err(denied_widget(id, "unknown form binding"));
        };
        let bound: BTreeSet<&str> = field_ids.iter().map(String::as_str).collect();
        let declared: BTreeSet<&str> = fields.iter().map(|field| field.id.as_str()).collect();
        if bound != declared {
            return Err(denied_widget(id, "form fields do not match projected binding"));
        }
    }
    Ok(())
}

fn mix(hash: &mut u64, bytes: &[u8]) {
    for byte in bytes {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
}

fn fingerprint(
    ctx: &WorkspaceRenderContext,
    document: &WorkspaceDocumentView,
    page: &WorkspacePageView,
    widgets: &Option<ApprovedWidgetHost>,
) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut hash, ctx.scope().as_bytes());
    mix(&mut hash, &[0xff]);
    let generation = ctx.generation().to_le_bytes();
    mix(&mut hash, &generation);
    mix(&mut hash, &[0xff]);
    for permission in ctx.permissions() {
        mix(&mut hash, permission.as_bytes());
        mix(&mut hash, &[0xff]);
    }
    mix(&mut hash, document.id.as_bytes());
    mix(&mut hash, &[0xff]);
    mix(&mut hash, document.title.as_bytes());
    mix(&mut hash, &[0xff]);
    let version = document.version.to_le_bytes();
    mix(&mut hash, &version);
    mix(&mut hash, &[0xff]);
    mix(&mut hash, format!("{page:?}").as_bytes());
    mix(&mut hash, &[0xff]);
    match widgets {
        None => mix(&mut hash, b"none"),
        Some(host) => {
            mix(&mut hash, host_stamp(host).as_bytes());
            mix(&mut hash, &[0xff]);
        }
    }
    format!("{hash:016x}")
}

fn scope_stamp(ctx: &WorkspaceRenderContext) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    mix(&mut hash, ctx.scope().as_bytes());
    mix(&mut hash, &[0xff]);
    mix(&mut hash, &ctx.generation().to_le_bytes());
    mix(&mut hash, &[0xff]);
    for permission in ctx.permissions() {
        mix(&mut hash, permission.as_bytes());
        mix(&mut hash, &[0xff]);
    }
    format!("{hash:016x}")
}

fn arc_port_eq<T: ?Sized>(left: &std::sync::Arc<T>, right: &std::sync::Arc<T>) -> bool {
    std::sync::Arc::ptr_eq(left, right)
        || (std::mem::size_of_val(&**left) == 0
            && std::mem::size_of_val(&**right) == 0
            && std::mem::align_of_val(&**left) == std::mem::align_of_val(&**right))
}

fn form_port_eq(
    left: &Option<FormPortHandle>,
    right: &Option<FormPortHandle>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => arc_port_eq(&left.0, &right.0),
        _ => false,
    }
}

fn kanban_port_eq(
    left: &Option<KanbanPortHandle>,
    right: &Option<KanbanPortHandle>,
) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => arc_port_eq(&left.0, &right.0),
        _ => false,
    }
}

fn widget_host_eq(left: &ApprovedWidgetHost, right: &ApprovedWidgetHost) -> bool {
    left.page_id == right.page_id
        && left.width == right.width
        && left.widgets == right.widgets
        && kanban_port_eq(&left.kanban_port, &right.kanban_port)
        && form_port_eq(&left.form_port, &right.form_port)
}

#[derive(Clone)]
pub struct SupplementaryPageHost {
    doc_id: String,
    version: i64,
    revision: String,
    pub_epoch: u64,
    bound: bool,
    page: WorkspacePageView,
    ctx: WorkspaceRenderContext,
    widgets: Option<ApprovedWidgetHost>,
}

impl PartialEq for SupplementaryPageHost {
    fn eq(&self, other: &Self) -> bool {
        self.doc_id == other.doc_id
            && self.version == other.version
            && self.revision == other.revision
            && self.pub_epoch == other.pub_epoch
            && self.bound == other.bound
            && self.page == other.page
            && self.ctx == other.ctx
            && match (&self.widgets, &other.widgets) {
                (None, None) => true,
                (Some(left), Some(right)) => widget_host_eq(left, right),
                _ => false,
            }
    }
}

impl fmt::Debug for SupplementaryPageHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let widgets = self.widgets.as_ref().map(|host| host.ids());
        f.debug_struct("SupplementaryPageHost")
            .field("doc_id", &self.doc_id)
            .field("version", &self.version)
            .field("revision", &self.revision)
            .field("pub_epoch", &self.pub_epoch)
            .field("bound", &self.bound)
            .field("page", &self.page)
            .field("ctx", &self.ctx)
            .field("widgets", &widgets)
            .finish()
    }
}

impl SupplementaryPageHost {
    pub fn resolve(
        document: &WorkspaceDocumentView,
        page_id: &str,
        ctx: Option<WorkspaceRenderContext>,
        widgets: Option<ApprovedWidgetHost>,
        now_ms: i64,
    ) -> Result<Self, SupplementaryHostError> {
        let ctx = ctx.ok_or(SupplementaryHostError::NoContext)?;
        if !ctx.valid() {
            return Err(SupplementaryHostError::InvalidContext);
        }
        if !ctx.is_live(now_ms) {
            return Err(SupplementaryHostError::Expired);
        }
        validate_document(document)?;
        let page = document
            .pages
            .iter()
            .find(|page| page.id == page_id)
            .ok_or_else(|| SupplementaryHostError::UnknownPage(page_id.to_owned()))?
            .clone();
        if !supplementary_route(&page.route) {
            return Err(SupplementaryHostError::CoreRoute(page.route.clone()));
        }
        if let Some(host) = &widgets {
            if !host.applies_to(&page) {
                return Err(SupplementaryHostError::WrongPage {
                    host: host.page_id.clone(),
                    page: page.id.clone(),
                });
            }
            host.validate(&page).map_err(SupplementaryHostError::Widgets)?;
            validate_widgets(&ctx, host, now_ms)?;
        }
        let revision = fingerprint(&ctx, document, &page, &widgets);
        Ok(Self {
            doc_id: document.id.clone(),
            version: document.version,
            revision,
            pub_epoch: 0,
            bound: true,
            page,
            ctx,
            widgets,
        })
    }

    pub fn resolve_wire(
        wire: &str,
        page_id: &str,
        ctx: Option<WorkspaceRenderContext>,
        widgets: Option<ApprovedWidgetHost>,
        now_ms: i64,
    ) -> Result<Self, SupplementaryHostError> {
        let document =
            parse_projected_document(wire).map_err(SupplementaryHostError::InvalidDocument)?;
        Self::resolve(&document, page_id, ctx, widgets, now_ms)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn resolve_with_widgets(
        document: &WorkspaceDocumentView,
        page_id: &str,
        ctx: Option<WorkspaceRenderContext>,
        width: u32,
        widgets: Vec<ApprovedWidget>,
        kanban_port: Option<KanbanPortHandle>,
        form_port: Option<FormPortHandle>,
        now_ms: i64,
    ) -> Result<Self, SupplementaryHostError> {
        if widgets.is_empty() {
            return Self::resolve(document, page_id, ctx, None, now_ms);
        }
        let ctx_ref = ctx.as_ref().ok_or(SupplementaryHostError::NoContext)?;
        if !ctx_ref.valid() {
            return Err(SupplementaryHostError::InvalidContext);
        }
        if !ctx_ref.is_live(now_ms) {
            return Err(SupplementaryHostError::Expired);
        }
        validate_document(document)?;
        let page = document
            .pages
            .iter()
            .find(|page| page.id == page_id)
            .ok_or_else(|| SupplementaryHostError::UnknownPage(page_id.to_owned()))?;
        if !supplementary_route(&page.route) {
            return Err(SupplementaryHostError::CoreRoute(page.route.clone()));
        }
        validate_widget_bindings(page, &widgets)?;
        let mut host = ApprovedWidgetHost::new(page_id, width, widgets);
        if let Some(port) = kanban_port {
            host = host.with_port(port);
        }
        if let Some(port) = form_port {
            host = host.with_form_port(port);
        }
        Self::resolve(document, page_id, ctx, Some(host), now_ms)
    }

    pub fn rebind(
        &mut self,
        document: &WorkspaceDocumentView,
        page_id: &str,
        ctx: Option<WorkspaceRenderContext>,
        widgets: Option<ApprovedWidgetHost>,
        now_ms: i64,
    ) -> Result<(), SupplementaryHostError> {
        let pub_epoch = self.pub_epoch.saturating_add(1);
        match Self::resolve(document, page_id, ctx, widgets, now_ms) {
            Ok(mut candidate) => {
                if self.bound
                    && candidate.ctx == self.ctx
                    && candidate.doc_id == self.doc_id
                    && candidate.version < self.version
                {
                    return Ok(());
                }
                candidate.pub_epoch = pub_epoch;
                *self = candidate;
                Ok(())
            }
            Err(error) => {
                self.clear();
                self.pub_epoch = pub_epoch;
                Err(error)
            }
        }
    }

    fn clear(&mut self) {
        self.doc_id.clear();
        self.version = 0;
        self.revision.clear();
        self.bound = false;
        self.page = WorkspacePageView {
            id: String::new(),
            title: String::new(),
            route: String::new(),
            nodes: Vec::new(),
        };
        self.ctx = WorkspaceRenderContext::new(String::new());
        self.widgets = None;
    }

    pub fn accepts(&self, ctx: &WorkspaceRenderContext, now_ms: i64) -> bool {
        self.bound && ctx == &self.ctx && self.ctx.is_live(now_ms)
    }

    pub fn is_live(&self, now_ms: i64) -> bool {
        self.bound && self.ctx.is_live(now_ms)
    }

    pub fn key(&self) -> String {
        if !self.bound {
            return "unbound".to_owned();
        }
        format!(
            "s{}:v{}:r{}",
            scope_stamp(&self.ctx),
            self.version,
            self.revision
        )
    }

    pub fn version(&self) -> i64 {
        self.version
    }

    pub fn revision(&self) -> &str {
        &self.revision
    }

    pub fn bound(&self) -> bool {
        self.bound
    }

    pub fn page(&self) -> &WorkspacePageView {
        &self.page
    }

    pub fn ctx(&self) -> &WorkspaceRenderContext {
        &self.ctx
    }

    pub fn widgets(&self) -> Option<&ApprovedWidgetHost> {
        self.widgets.as_ref()
    }
}

fn unavailable(message: &str) -> Element {
    rsx! {
        div { class: "fx-empty", role: "alert",
            p { class: "fx-empty-title", "Workspace unavailable" }
            p { class: "fx-error", "{message}" }
        }
    }
}

fn binding_open(
    live: &Option<(WorkspaceRenderContext, String)>,
    cap: &(WorkspaceRenderContext, String),
    now: Option<i64>,
) -> bool {
    live.as_ref() == Some(cap) && now.is_some_and(|now| cap.0.is_live(now))
}

fn binding_token(
    raw: &(WorkspaceRenderContext, String),
    epoch: u64,
) -> (WorkspaceRenderContext, String) {
    (raw.0.clone(), format!("{}@{epoch}", raw.1))
}

fn authorized_binding(
    host: &Option<SupplementaryPageHost>,
    ctx: &Option<WorkspaceRenderContext>,
    now_ms: Option<i64>,
) -> Option<(WorkspaceRenderContext, String)> {
    match (host, ctx) {
        (Some(host), Some(current))
            if host.bound
                && current == &host.ctx
                && host.ctx.valid()
                && now_ms.is_some_and(|now| host.is_live(now)) =>
        {
            Some((host.ctx.clone(), host.revision.clone()))
        }
        _ => None,
    }
}

fn stale_version(
    host: &Option<SupplementaryPageHost>,
    ctx: &Option<WorkspaceRenderContext>,
    prior: &Option<SupplementaryPageHost>,
) -> bool {
    match (host, ctx, prior) {
        (Some(host), Some(current), Some(prior)) => {
            host.bound
                && prior.bound
                && current == &host.ctx
                && prior.ctx == host.ctx
                && prior.doc_id == host.doc_id
                && host.version < prior.version
        }
        _ => false,
    }
}

fn guard<T: 'static>(
    live: &Signal<Option<(WorkspaceRenderContext, String)>>,
    cap: &Option<(WorkspaceRenderContext, String)>,
    on: &Option<EventHandler<T>>,
) -> Option<EventHandler<T>> {
    on.as_ref().map(|handler| {
        let handler = handler.clone();
        let live = live.clone();
        let cap = cap.clone();
        EventHandler::new(move |value: T| {
            let current = live.peek().clone();
            let open = cap
                .as_ref()
                .is_some_and(|cap| binding_open(&current, cap, erpx_client::now_ms()));
            if open {
                handler.call(value);
            }
        })
    })
}

#[component]
pub fn SupplementaryPageHostView(
    host: Option<SupplementaryPageHost>,
    cols: u32,
    max_rows: u32,
    ctx: Option<WorkspaceRenderContext>,
    on_move: Option<EventHandler<String>>,
    on_action: Option<EventHandler<String>>,
    on_widget_event: Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let mut live = use_signal(|| None::<(WorkspaceRenderContext, String)>);
    let mut seen = use_signal(|| None::<(WorkspaceRenderContext, String)>);
    let mut seen_host = use_signal(|| None::<SupplementaryPageHost>);
    let mut seen_ctx = use_signal(|| None::<Option<WorkspaceRenderContext>>);
    let mut rendered = use_signal(|| None::<SupplementaryPageHost>);
    let mut mounted_key = use_signal(|| None::<String>);
    let mut epoch = use_signal(|| 0u64);
    let prior = rendered.peek().clone();
    let host = if stale_version(&host, &ctx, &prior) {
        prior.or(host)
    } else {
        host
    };
    let raw = authorized_binding(&host, &ctx, erpx_client::now_ms());
    if *seen.peek() != raw || *seen_host.peek() != host || *seen_ctx.peek() != Some(ctx.clone()) {
        let next_epoch = (*epoch.peek()).saturating_add(1);
        *epoch.write() = next_epoch;
        *seen.write() = raw.clone();
        *seen_host.write() = host.clone();
        *seen_ctx.write() = Some(ctx.clone());
    }
    let token = raw.as_ref().map(|pair| binding_token(pair, *epoch.peek()));
    if *live.peek() != token {
        *live.write() = token.clone();
    }
    if raw.is_some() && *rendered.peek() != host {
        *rendered.write() = host.clone();
    }
    let Some(host) = host else {
        return unavailable("Authorized supplementary page required");
    };
    if !host.bound {
        return unavailable("Authorized supplementary page required");
    }
    let Some(current) = ctx else {
        return unavailable("Authorized render context required");
    };
    if current != host.ctx {
        return unavailable("Render scope changed");
    }
    if !host.ctx.valid() {
        return unavailable("Invalid render context");
    }
    if erpx_client::now_ms().is_none_or(|now| !host.is_live(now)) {
        return unavailable("Render context expired");
    }
    let key = format!("{}@{}", host.key(), *epoch.peek());
    let mounted = mounted_key.read().clone();
    if mounted.as_deref() != Some(key.as_str()) {
        *mounted_key.write() = Some(key.clone());
        if mounted.is_some() {
            return rsx! {
                div {}
            };
        }
    }
    let move_ev = guard(&live, &token, &on_move);
    let action_ev = guard(&live, &token, &on_action);
    let widget_ev = guard(&live, &token, &on_widget_event);
    let page = host.page.clone();
    let widgets = host.widgets.clone();
    let captured = host.ctx.clone();
    rsx! {
        WorkspacePageRenderer {
            key: "{key}",
            page: page,
            cols: cols,
            max_rows: max_rows,
            ctx: Some(captured),
            widgets: widgets,
            on_move: move_ev,
            on_action: action_ev,
            on_widget_event: widget_ev,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_chart::ChartState;
    use crate::workspace_renderer::{ApprovedWidget, WorkspaceNodeView};
    use crate::workspace_table::{FormFieldKind, TableColumn, TableGrant, TableRow};

    fn ctx(role: &str) -> WorkspaceRenderContext {
        ctx_perm(role, &[])
    }

    fn ctx_perm(role: &str, perms: &[&str]) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            perms.iter().map(|perm| (*perm).to_owned()).collect(),
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(10_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn page(route: &str) -> WorkspacePageView {
        WorkspacePageView {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: route.to_owned(),
            nodes: vec![WorkspaceNodeView::Text {
                id: "node-intro".to_owned(),
                label: None,
                text: "Shift summary".to_owned(),
            }],
        }
    }

    fn document(route: &str) -> WorkspaceDocumentView {
        WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![page(route)],
        }
    }

    fn chart_widget(id: &str) -> ApprovedWidget {
        use crate::workspace_chart::{Chart, Point, Series};
        let chart = Chart::new(
            "sales",
            "Sales",
            None,
            vec![Series::new("income", "Income", vec![Point::new("Jan", 10).unwrap()]).unwrap()],
        )
        .unwrap();
        ApprovedWidget::Chart {
            id: id.to_owned(),
            state: ChartState::Ready(chart),
        }
    }

    fn table_widget(id: &str) -> ApprovedWidget {
        ApprovedWidget::Table {
            id: id.to_owned(),
            dom_id: format!("table-{id}"),
            title: "Notes".to_owned(),
            columns: vec![TableColumn::new("name", "Name", FormFieldKind::Text)],
            rows: vec![
                TableRow::new("row-1").value("name", FieldValueView::Text("first".to_owned()))
            ],
            grant: TableGrant::live(vec![]),
            page_size: 25,
            now_ms: 0,
        }
    }

    fn kanban_widget(id: &str) -> ApprovedWidget {
        use crate::workspace_kanban::{KanbanBoardView, KanbanCard, KanbanColumn};
        ApprovedWidget::Kanban {
            id: id.to_owned(),
            dom_id: format!("board-{id}"),
            board: KanbanBoardView {
                id: "board-main".to_owned(),
                title: "Board".to_owned(),
                version: 1,
                columns: vec![KanbanColumn::new("todo", "To do")],
                cards: vec![KanbanCard::new("card-1", "todo", "Task")],
            },
            can_move: false,
            permissions: vec![],
            required_permission: None,
        }
    }

    struct DummyPort;

    impl crate::workspace_kanban::KanbanPort for DummyPort {
        fn transition(
            &self,
            _transition: &crate::workspace_kanban::KanbanTransition,
        ) -> Result<
            crate::workspace_kanban::KanbanReceipt,
            crate::workspace_kanban::KanbanError,
        > {
            Err(crate::workspace_kanban::KanbanError::Pending)
        }
    }

    struct DummyFormPort;

    impl crate::workspace_form::FormPort for DummyFormPort {
        fn submit(
            &self,
            _submission: &crate::workspace_form::FormSubmission,
        ) -> Result<(), String> {
            Err("pending".to_owned())
        }
    }

    struct OkFormPort;

    impl crate::workspace_form::FormPort for OkFormPort {
        fn submit(
            &self,
            _submission: &crate::workspace_form::FormSubmission,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    struct RecordFormPort(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl crate::workspace_form::FormPort for RecordFormPort {
        fn submit(
            &self,
            submission: &crate::workspace_form::FormSubmission,
        ) -> Result<(), String> {
            self.0
                .lock()
                .expect("record lock")
                .push(submission.key.clone());
            Ok(())
        }
    }

    fn form_widget(id: &str) -> ApprovedWidget {
        ApprovedWidget::Form {
            id: id.to_owned(),
            dom_id: format!("form-{id}"),
            title: "Shift note".to_owned(),
            fields: vec![
                crate::workspace_form::FormField::new(
                    "note",
                    "Note",
                    crate::workspace_form::FormFieldKind::Text,
                )
                .required(true),
                crate::workspace_form::FormField::new(
                    "qty",
                    "Quantity",
                    crate::workspace_form::FormFieldKind::Number,
                ),
            ],
            values: vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("first".to_owned())),
            )],
            seed: "menu-1:record-9".to_owned(),
            presentation: crate::workspace_form::FormPresentation::Inline,
            grant: TableGrant::live(vec![]),
            now_ms: 0,
        }
    }

    fn form_document(field_ids: Vec<String>) -> WorkspaceDocumentView {
        let mut doc = document("ext/shift-record");
        doc.pages[0].nodes = vec![
            WorkspaceNodeView::FieldValue {
                id: "node-field".to_owned(),
                label: Some("Note".to_owned()),
                value: Some(FieldValueView::Text("first".to_owned())),
                show_empty: true,
            },
            WorkspaceNodeView::Form {
                id: "node-form".to_owned(),
                label: Some("Shift note".to_owned()),
                field_ids,
            },
        ];
        doc
    }

    fn resolve(
        doc: &WorkspaceDocumentView,
        widgets: Option<ApprovedWidgetHost>,
    ) -> Result<SupplementaryPageHost, SupplementaryHostError> {
        SupplementaryPageHost::resolve(doc, "page-main", Some(ctx("admin")), widgets, 1_000)
    }

    #[test]
    fn resolve_binds_the_projected_page_context_and_widgets() {
        let doc = document("ext/shift-record");
        let host = ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("cht")]);
        let resolved = resolve(&doc, Some(host)).unwrap();
        assert_eq!(resolved.page(), &doc.pages[0]);
        assert_eq!(resolved.ctx(), &ctx("admin"));
        assert_eq!(resolved.widgets().map(|widgets| widgets.ids()), Some(vec!["cht"]));
        assert_ne!(resolved.key(), resolve(&doc, None).unwrap().key());
        assert_eq!(
            resolved.key(),
            resolve(
                &doc,
                Some(ApprovedWidgetHost::new(
                    "page-main",
                    1_200,
                    vec![chart_widget("cht")]
                ))
            )
            .unwrap()
            .key()
        );
        assert!(supplementary_route("ext/shift-record"));
        assert!(!supplementary_route("ext/"));
        assert!(!supplementary_route("ext/../secret"));
        assert!(!supplementary_route("menus/shift"));
    }

    #[test]
    fn resolve_denies_missing_expired_unknown_and_core_pages() {
        let doc = document("ext/shift-record");
        assert_eq!(
            SupplementaryPageHost::resolve(&doc, "page-main", None, None, 1_000),
            Err(SupplementaryHostError::NoContext)
        );
        assert_eq!(
            SupplementaryPageHost::resolve(&doc, "page-main", Some(ctx("admin")), None, 10_000),
            Err(SupplementaryHostError::Expired)
        );
        assert_eq!(
            SupplementaryPageHost::resolve(&doc, "nope", Some(ctx("admin")), None, 1_000),
            Err(SupplementaryHostError::UnknownPage("nope".to_owned()))
        );
        assert_eq!(
            resolve(&document("menus/shift"), None),
            Err(SupplementaryHostError::CoreRoute("menus/shift".to_owned()))
        );
        let empty = WorkspaceDocumentView {
            pages: vec![],
            ..document("ext/shift-record")
        };
        assert_eq!(
            resolve(&empty, None),
            Err(SupplementaryHostError::UnknownPage("page-main".to_owned()))
        );
    }

    #[test]
    fn resolve_denies_cross_page_and_invalid_widget_hosts() {
        let doc = document("ext/shift-record");
        let wrong_page = ApprovedWidgetHost::new("page-other", 1_200, vec![chart_widget("cht")]);
        assert_eq!(
            resolve(&doc, Some(wrong_page)),
            Err(SupplementaryHostError::WrongPage {
                host: "page-other".to_owned(),
                page: "page-main".to_owned(),
            })
        );
        let colliding = ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("node-intro")]);
        assert_eq!(
            resolve(&doc, Some(colliding)),
            Err(SupplementaryHostError::Widgets(
                ApprovedHostError::CollidesWithNode("node-intro".to_owned())
            ))
        );
        let duplicate =
            ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("cht"), chart_widget("cht")]);
        assert_eq!(
            resolve(&doc, Some(duplicate)),
            Err(SupplementaryHostError::Widgets(ApprovedHostError::Duplicate(
                "cht".to_owned()
            )))
        );
    }

    #[test]
    fn accepts_invalidates_on_scope_change_bump_and_expiry() {
        let doc = document("ext/shift-record");
        let host = resolve(&doc, None).unwrap();
        let captured = ctx("admin");
        assert!(host.accepts(&captured, 9_999));
        assert!(!host.accepts(&captured, 10_000));
        assert!(!host.accepts(&captured.bump(), 1_000));
        assert!(!host.accepts(&ctx("viewer"), 1_000));
        assert!(host.is_live(9_999));
        assert!(!host.is_live(10_000));
    }

    #[test]
    fn isolated_contexts_resolve_the_same_page_independently() {
        let doc = document("ext/shift-record");
        let admin = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_perm("admin", &["payroll.read"])),
            None,
            1_000,
        )
        .unwrap();
        let viewer =
            SupplementaryPageHost::resolve(&doc, "page-main", Some(ctx("viewer")), None, 1_000)
                .unwrap();
        let revoked = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_perm("admin", &[])),
            None,
            1_000,
        )
        .unwrap();
        assert_eq!(admin.page(), viewer.page());
        assert_eq!(admin.page(), revoked.page());
        assert_eq!(admin.version(), revoked.version());
        assert_ne!(admin.key(), viewer.key());
        assert_ne!(admin.key(), revoked.key());
        assert_ne!(revoked.key(), viewer.key());
        assert!(admin.accepts(admin.ctx(), 1_000));
        assert!(!admin.accepts(viewer.ctx(), 1_000));
        assert!(!admin.accepts(revoked.ctx(), 1_000));
        assert!(!viewer.accepts(admin.ctx(), 1_000));
        assert!(!revoked.accepts(admin.ctx(), 1_000));
        assert!(!revoked.accepts(viewer.ctx(), 1_000));
    }

    #[test]
    fn resolve_rejects_externally_built_invalid_documents() {
        let mut duplicate_nodes = document("ext/shift-record");
        duplicate_nodes.pages[0].nodes.push(WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: None,
            text: "Duplicate".to_owned(),
        });
        assert_eq!(
            resolve(&duplicate_nodes, None),
            Err(invalid_document("invalid projected workspace node"))
        );
        let mut unsafe_link = page("ext/shift-record");
        unsafe_link.nodes = vec![WorkspaceNodeView::Link {
            id: "node-open".to_owned(),
            label: "Open".to_owned(),
            url: "/core/secret".to_owned(),
            new_tab: false,
        }];
        let unsafe_doc = WorkspaceDocumentView {
            pages: vec![unsafe_link],
            ..document("ext/shift-record")
        };
        assert_eq!(
            resolve(&unsafe_doc, None),
            Err(invalid_document("invalid projected workspace node"))
        );
        let mut duplicate_pages = document("ext/shift-record");
        duplicate_pages.pages.push(page("ext/other-record"));
        assert_eq!(
            resolve(&duplicate_pages, None),
            Err(invalid_document("invalid projected workspace page"))
        );
        let mut bad_version = document("ext/shift-record");
        bad_version.version = 0;
        assert_eq!(
            resolve(&bad_version, None),
            Err(invalid_document("invalid projected workspace document"))
        );
    }

    fn calendar_widget(id: &str) -> ApprovedWidget {
        use crate::workspace_calendar::{CalendarEvent, CalendarView, Date, Zone};
        ApprovedWidget::Calendar {
            id: id.to_owned(),
            events: vec![CalendarEvent::new("evt-1", "Shift", 0, 3_600)],
            zone: Zone::fixed("UTC", 0).unwrap(),
            anchor: Date::new(2026, 1, 1).unwrap(),
            view: CalendarView::Week,
            reschedule_grant: None,
            now_ms: 0,
        }
    }

    fn ctx_live(role: &str) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            vec![],
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn ctx_live_perm(role: &str, perms: &[&str]) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            perms.iter().map(|perm| (*perm).to_owned()).collect(),
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn ctx_company(role: &str, company: &str) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            vec![],
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some(company.to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn ctx_company_perm(role: &str, company: &str, perms: &[&str]) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            perms.iter().map(|perm| (*perm).to_owned()).collect(),
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some(company.to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn ctx_expiry(role: &str, expires_at: i64) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            vec![],
            vec![],
            Some(role.to_owned()),
            None,
            None,
            Some(expires_at),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn wire_json() -> &'static str {
        r#"{"id":"workspace-shift","title":"Shift workspace","version":1,"pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","nodes":[{"kind":"text","id":"node-intro","label":null,"text":"Shift summary"}]}]}"#
    }

    #[test]
    fn calendar_widget_resolves_through_supplementary_host() {
        let doc = document("ext/shift-record");
        let host = ApprovedWidgetHost::new(
            "page-main",
            1_200,
            vec![calendar_widget("cal"), chart_widget("cht")],
        );
        let resolved = resolve(&doc, Some(host)).unwrap();
        assert_eq!(
            resolved.widgets().map(|widgets| widgets.ids()),
            Some(vec!["cal", "cht"])
        );
        assert_eq!(resolved.page().route, "ext/shift-record");
    }

    #[test]
    fn wire_projection_resolves_only_with_trusted_in_code_widgets() {
        let chart_host = || ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("cht")]);
        let resolved = SupplementaryPageHost::resolve_wire(
            wire_json(),
            "page-main",
            Some(ctx("admin")),
            Some(chart_host()),
            1_000,
        )
        .unwrap();
        assert_eq!(resolved.page().id, "page-main");
        assert_eq!(
            resolved.widgets().map(|widgets| widgets.ids()),
            Some(vec!["cht"])
        );
        for wire in [
            wire_json().replace("\"kind\":\"text\"", "\"kind\":\"chart\""),
            wire_json().replace("\"kind\":\"text\"", "\"kind\":\"calendar\""),
            wire_json().replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"permission\":\"sales.read\"",
            ),
        ] {
            let error = SupplementaryPageHost::resolve_wire(
                &wire,
                "page-main",
                Some(ctx("admin")),
                Some(chart_host()),
                1_000,
            )
            .unwrap_err();
            assert!(
                matches!(error, SupplementaryHostError::InvalidDocument(_)),
                "{wire}"
            );
        }
        let smuggled_calendar = wire_json().replace("\"kind\":\"text\"", "\"kind\":\"calendar\"");
        let calendar_host =
            ApprovedWidgetHost::new("page-main", 1_200, vec![calendar_widget("cal")]);
        let error = SupplementaryPageHost::resolve_wire(
            &smuggled_calendar,
            "page-main",
            Some(ctx("admin")),
            Some(calendar_host),
            1_000,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            SupplementaryHostError::InvalidDocument(_)
        ));
    }

    #[derive(Clone, PartialEq)]
    struct HostProps {
        host: Option<SupplementaryPageHost>,
        ctx: Option<WorkspaceRenderContext>,
    }

    fn host_root(props: HostProps) -> Element {
        let on_move: Option<EventHandler<String>> = None;
        let on_action: Option<EventHandler<String>> = None;
        let on_widget_event: Option<EventHandler<ApprovedWidgetEvent>> = None;
        rsx! {
            SupplementaryPageHostView {
                host: props.host,
                cols: 4,
                max_rows: 0,
                ctx: props.ctx,
                on_move: on_move,
                on_action: on_action,
                on_widget_event: on_widget_event,
            }
        }
    }

    #[test]
    fn supplementary_host_view_renders_real_approved_chart_entrypoint() {
        let doc = document("ext/shift-record");
        let ctx = ctx_live("admin");
        let widgets = ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("cht")]);
        let resolved = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx.clone()),
            Some(widgets),
            1_000,
        )
        .unwrap();
        let mut ready = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: Some(resolved),
                ctx: Some(ctx.clone()),
            },
        );
        let ready_text = format!("{:?}", ready.rebuild_to_vec());
        assert!(ready_text.contains("Shift summary"), "{ready_text}");
        assert!(ready_text.contains("Sales"), "{ready_text}");
        let mut denied = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: None,
                ctx: Some(ctx),
            },
        );
        let denied_text = format!("{:?}", denied.rebuild_to_vec());
        assert!(denied_text.contains("Authorized supplementary page required"));
        assert!(!denied_text.contains("Sales"));
        assert!(!denied_text.contains("Shift summary"));
    }

    #[test]
    fn resolve_denies_forged_table_grants_and_hidden_rows() {
        let doc = document("ext/shift-record");
        let host_of = |widget: ApprovedWidget| {
            ApprovedWidgetHost::new("page-main", 1_200, vec![widget])
        };
        assert!(resolve(&doc, Some(host_of(table_widget("tbl")))).is_ok());
        let mut forged_grant = table_widget("tbl");
        if let ApprovedWidget::Table {
            columns,
            rows,
            grant,
            ..
        } = &mut forged_grant
        {
            columns.push(
                TableColumn::new("salary", "Salary", FormFieldKind::Number)
                    .permission("payroll.read"),
            );
            rows[0]
                .values
                .push(("salary".to_owned(), Some(FieldValueView::Number(999))));
            *grant = TableGrant::live(vec!["payroll.read".to_owned()]);
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_grant))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut dead_grant = table_widget("tbl");
        if let ApprovedWidget::Table { grant, .. } = &mut dead_grant {
            *grant = TableGrant::dead();
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(dead_grant))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut ungranted_column = table_widget("tbl");
        if let ApprovedWidget::Table {
            columns,
            rows,
            ..
        } = &mut ungranted_column
        {
            columns.push(
                TableColumn::new("salary", "Salary", FormFieldKind::Number)
                    .permission("payroll.read"),
            );
            rows[0]
                .values
                .push(("salary".to_owned(), Some(FieldValueView::Number(999))));
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(ungranted_column))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut hidden_column = table_widget("tbl");
        if let ApprovedWidget::Table {
            columns,
            rows,
            ..
        } = &mut hidden_column
        {
            columns.push(
                TableColumn::new("salary", "Salary", FormFieldKind::Number).visible(false),
            );
            rows[0]
                .values
                .push(("salary".to_owned(), Some(FieldValueView::Number(999))));
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(hidden_column))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut hidden_row = table_widget("tbl");
        if let ApprovedWidget::Table { rows, .. } = &mut hidden_row {
            rows.push(
                TableRow::new("row-secret")
                    .value("name", FieldValueView::Text("secret".to_owned()))
                    .permission("payroll.read"),
            );
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(hidden_row))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut allowed = table_widget("tbl");
        if let ApprovedWidget::Table {
            columns,
            rows,
            grant,
            ..
        } = &mut allowed
        {
            columns.push(
                TableColumn::new("salary", "Salary", FormFieldKind::Number)
                    .permission("payroll.read"),
            );
            rows[0]
                .values
                .push(("salary".to_owned(), Some(FieldValueView::Number(999))));
            rows[0].permission = Some("payroll.read".to_owned());
            *grant = TableGrant::live(vec!["payroll.read".to_owned()]);
        }
        let resolved = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_perm("admin", &["payroll.read"])),
            Some(host_of(allowed)),
            1_000,
        )
        .unwrap();
        assert_eq!(
            resolved.widgets().map(|widgets| widgets.ids()),
            Some(vec!["tbl"])
        );
    }

    #[test]
    fn resolve_denies_forged_kanban_move_authority() {
        let doc = document("ext/shift-record");
        let host_of = |widget: ApprovedWidget| {
            ApprovedWidgetHost::new("page-main", 1_200, vec![widget])
        };
        assert!(resolve(&doc, Some(host_of(kanban_widget("kan")))).is_ok());
        let mut forged_move = kanban_widget("kan");
        if let ApprovedWidget::Kanban {
            can_move,
            permissions,
            required_permission,
            ..
        } = &mut forged_move
        {
            *can_move = true;
            *permissions = vec!["kanban.move".to_owned()];
            *required_permission = Some("kanban.move".to_owned());
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_move))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut forged_required = kanban_widget("kan");
        if let ApprovedWidget::Kanban {
            can_move,
            required_permission,
            ..
        } = &mut forged_required
        {
            *can_move = true;
            *required_permission = Some("kanban.move".to_owned());
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_required))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut forged_portless = kanban_widget("kan");
        if let ApprovedWidget::Kanban { can_move, .. } = &mut forged_portless {
            *can_move = true;
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_portless))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut forged_permissions = kanban_widget("kan");
        if let ApprovedWidget::Kanban { permissions, .. } = &mut forged_permissions {
            *permissions = vec!["kanban.move".to_owned()];
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_permissions))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut bad_board = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, .. } = &mut bad_board {
            board.cards[0].column_id = "missing".to_owned();
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(bad_board))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
                | SupplementaryHostError::Widgets(ApprovedHostError::BadKanban(_))
        ));
        let mut allowed_move = kanban_widget("kan");
        if let ApprovedWidget::Kanban {
            can_move,
            permissions,
            required_permission,
            ..
        } = &mut allowed_move
        {
            *can_move = true;
            *permissions = vec!["kanban.move".to_owned()];
            *required_permission = Some("kanban.move".to_owned());
        }
        let host = host_of(allowed_move).with_port(crate::workspace_kanban::KanbanPortHandle(
            std::sync::Arc::new(DummyPort),
        ));
        let resolved = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_perm("admin", &["kanban.move"])),
            Some(host),
            1_000,
        )
        .unwrap();
        assert_eq!(
            resolved.widgets().map(|widgets| widgets.ids()),
            Some(vec!["kan"])
        );
    }

    #[test]
    fn resolve_denies_forged_form_field_references() {
        assert!(resolve(&form_document(vec!["node-field".to_owned()]), None).is_ok());
        let mut reordered = form_document(vec!["node-field".to_owned()]);
        reordered.pages[0].nodes.reverse();
        assert!(resolve(&reordered, None).is_ok());
        for field_ids in [
            vec!["node-missing".to_owned()],
            vec!["node-field".to_owned(), "node-missing".to_owned()],
        ] {
            assert_eq!(
                resolve(&form_document(field_ids), None),
                Err(invalid_document("invalid projected workspace form"))
            );
        }
        let mut text_ref = form_document(vec!["node-intro".to_owned()]);
        text_ref.pages[0].nodes.insert(
            0,
            WorkspaceNodeView::Text {
                id: "node-intro".to_owned(),
                label: None,
                text: "Shift summary".to_owned(),
            },
        );
        assert_eq!(
            resolve(&text_ref, None),
            Err(invalid_document("invalid projected workspace form"))
        );
        let mut cross_page = form_document(vec!["node-field".to_owned()]);
        cross_page.pages[0].nodes.remove(0);
        cross_page.pages.push(WorkspacePageView {
            id: "page-other".to_owned(),
            title: "Other".to_owned(),
            route: "ext/other-record".to_owned(),
            nodes: vec![WorkspaceNodeView::FieldValue {
                id: "node-field".to_owned(),
                label: Some("Note".to_owned()),
                value: Some(FieldValueView::Text("other".to_owned())),
                show_empty: true,
            }],
        });
        assert_eq!(
            resolve(&cross_page, None),
            Err(invalid_document("invalid projected workspace form"))
        );
        let mut reused = form_document(vec!["node-field".to_owned()]);
        reused.pages[0].nodes.push(WorkspaceNodeView::Form {
            id: "node-form-2".to_owned(),
            label: None,
            field_ids: vec!["node-field".to_owned()],
        });
        assert_eq!(
            resolve(&reused, None),
            Err(invalid_document("invalid projected workspace form"))
        );
        for field_ids in [
            vec![],
            vec!["node-field".to_owned(), "node-field".to_owned()],
            vec!["node-form".to_owned()],
            vec![" node-field".to_owned()],
        ] {
            assert_eq!(
                resolve(&form_document(field_ids), None),
                Err(invalid_document("invalid projected workspace node"))
            );
        }
        let mut wide = document("ext/shift-record");
        wide.pages[0].nodes = (0..=MAX_FORM_FIELDS)
            .map(|index| WorkspaceNodeView::FieldValue {
                id: format!("field-{index}"),
                label: None,
                value: None,
                show_empty: true,
            })
            .collect();
        wide.pages[0].nodes.push(WorkspaceNodeView::Form {
            id: "node-wide-form".to_owned(),
            label: None,
            field_ids: (0..=MAX_FORM_FIELDS)
                .map(|index| format!("field-{index}"))
                .collect(),
        });
        assert_eq!(
            resolve(&wide, None),
            Err(invalid_document("invalid projected workspace node"))
        );
        let mut host = resolve(&form_document(vec!["node-field".to_owned()]), None).unwrap();
        let captured = ctx("admin");
        assert!(host.accepts(&captured, 1_000));
        assert_eq!(
            host.rebind(
                &form_document(vec!["node-missing".to_owned()]),
                "page-main",
                Some(captured.clone()),
                None,
                1_000,
            ),
            Err(invalid_document("invalid projected workspace form"))
        );
        assert!(!host.bound());
        assert!(host.widgets().is_none());
        assert!(!host.accepts(&captured, 1_000));
    }

    #[test]
    fn resolve_denies_forged_form_widget_bindings() {
        let doc = document("ext/shift-record");
        let host_of = |widget: ApprovedWidget| {
            ApprovedWidgetHost::new("page-main", 1_200, vec![widget]).with_form_port(
                crate::workspace_form::FormPortHandle(std::sync::Arc::new(DummyFormPort)),
            )
        };
        let resolved = resolve(&doc, Some(host_of(form_widget("frm")))).unwrap();
        assert_eq!(resolved.widgets().map(|widgets| widgets.ids()), Some(vec!["frm"]));
        assert!(matches!(
            resolve(
                &doc,
                Some(ApprovedWidgetHost::new("page-main", 1_200, vec![form_widget("frm")]))
            )
            .unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut dead_grant = form_widget("frm");
        if let ApprovedWidget::Form { grant, .. } = &mut dead_grant {
            *grant = TableGrant::dead();
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(dead_grant))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut forged_grant = form_widget("frm");
        if let ApprovedWidget::Form { grant, .. } = &mut forged_grant {
            *grant = TableGrant::live(vec!["record.edit".to_owned()]);
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(forged_grant))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut hidden_value = form_widget("frm");
        if let ApprovedWidget::Form { values, .. } = &mut hidden_value {
            values.push(("core_salary".to_owned(), Some(FieldValueView::Number(10))));
        }
        assert!(matches!(
            resolve(&doc, Some(host_of(hidden_value))).unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
                | SupplementaryHostError::Widgets(ApprovedHostError::BadForm(_))
        ));
        let mut allowed = form_widget("frm");
        if let ApprovedWidget::Form { grant, .. } = &mut allowed {
            *grant = TableGrant::live(vec!["record.edit".to_owned()]);
        }
        let resolved = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_perm("admin", &["record.edit"])),
            Some(host_of(allowed)),
            1_000,
        )
        .unwrap();
        assert_eq!(resolved.widgets().map(|widgets| widgets.ids()), Some(vec!["frm"]));
    }

    #[test]
    fn revision_change_rebinds_host_and_clears_obsolete_widgets() {
        let live_ctx = ctx_live("admin");
        let doc_v1 = document("ext/shift-record");
        let host_v1 = SupplementaryPageHost::resolve(
            &doc_v1,
            "page-main",
            Some(live_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![chart_widget("cht")],
            )),
            1_000,
        )
        .unwrap();
        let mut doc_v2 = document("ext/shift-record");
        doc_v2.version = 2;
        doc_v2.pages[0].nodes[0] = WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: None,
            text: "Revision two summary".to_owned(),
        };
        let mut host = host_v1.clone();
        let stale = (host_v1.ctx().clone(), host_v1.revision().to_owned());
        host.rebind(
            &doc_v2,
            "page-main",
            Some(live_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![table_widget("tbl")],
            )),
            1_000,
        )
        .unwrap();
        assert_eq!(host.version(), 2);
        assert_ne!(host.key(), host_v1.key());
        assert_ne!(host.revision(), host_v1.revision());
        assert_eq!(host.widgets().map(|widgets| widgets.ids()), Some(vec!["tbl"]));
        assert!(format!("{:?}", host.page()).contains("Revision two summary"));
        assert!(host.accepts(&live_ctx, 1_000));
        let current = (host.ctx().clone(), host.revision().to_owned());
        assert!(!binding_open(&Some(stale), &current, Some(1_000)));
        assert!(binding_open(
            &Some(current.clone()),
            &current,
            Some(1_000)
        ));
        assert!(!binding_open(
            &Some(current.clone()),
            &current,
            Some(9_000_000_000_000)
        ));
        let key = host.key();
        host.rebind(
            &doc_v2,
            "page-main",
            Some(live_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![table_widget("tbl")],
            )),
            1_000,
        )
        .unwrap();
        assert_eq!(host.key(), key);
    }

    #[test]
    fn failed_revision_transition_clears_host_without_preview() {
        let live_ctx = ctx_live("admin");
        let doc = document("ext/shift-record");
        let mut host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(live_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![chart_widget("cht")],
            )),
            1_000,
        )
        .unwrap();
        let old_key = host.key();
        let mut bad = document("ext/shift-record");
        bad.version = 0;
        assert_eq!(
            host.rebind(&bad, "page-main", Some(live_ctx.clone()), None, 1_000),
            Err(invalid_document("invalid projected workspace document"))
        );
        assert!(!host.bound());
        assert!(host.widgets().is_none());
        assert!(host.page().id.is_empty());
        assert!(!host.accepts(&live_ctx, 1_000));
        assert!(!host.is_live(1_000));
        assert_ne!(host.key(), old_key);
        assert_eq!(
            host.rebind(
                &document("menus/shift"),
                "page-main",
                Some(live_ctx.clone()),
                None,
                1_000
            ),
            Err(SupplementaryHostError::CoreRoute(
                "menus/shift".to_owned()
            ))
        );
        assert!(!host.bound());
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: Some(host),
                ctx: Some(live_ctx),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Authorized supplementary page required"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!text.contains("Sales"), "{text}");
    }

    #[test]
    fn supplementary_host_view_renders_new_revision_without_obsolete_widget() {
        let live_ctx = ctx_live("admin");
        let mut doc_v2 = document("ext/shift-record");
        doc_v2.version = 2;
        doc_v2.pages[0].nodes[0] = WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: None,
            text: "Revision two summary".to_owned(),
        };
        let resolved = SupplementaryPageHost::resolve(
            &doc_v2,
            "page-main",
            Some(live_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![table_widget("tbl")],
            )),
            1_000,
        )
        .unwrap();
        assert_eq!(resolved.version(), 2);
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: Some(resolved),
                ctx: Some(live_ctx),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Revision two summary"), "{text}");
        assert!(text.contains("first"), "{text}");
        assert!(!text.contains("Sales"), "{text}");
    }

    #[test]
    fn two_window_role_revocation_at_current_version_purges_stale_widget() {
        let doc = document("ext/shift-record");
        let admin_ctx = ctx_live_perm("admin", &["payroll.read"]);
        let revoked_ctx = ctx_live_perm("admin", &[]);
        let viewer_ctx = ctx_live("viewer");
        let payroll_widget = || {
            let mut widget = table_widget("tbl");
            if let ApprovedWidget::Table {
                columns,
                rows,
                grant,
                ..
            } = &mut widget
            {
                columns.push(
                    TableColumn::new("salary", "Salary", FormFieldKind::Number)
                        .permission("payroll.read"),
                );
                rows[0]
                    .values
                    .push(("salary".to_owned(), Some(FieldValueView::Number(999))));
                rows[0].permission = Some("payroll.read".to_owned());
                *grant = TableGrant::live(vec!["payroll.read".to_owned()]);
            }
            widget
        };
        let mut window_a = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(admin_ctx.clone()),
            Some(ApprovedWidgetHost::new(
                "page-main",
                1_200,
                vec![payroll_widget()],
            )),
            1_000,
        )
        .unwrap();
        let window_b = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(viewer_ctx.clone()),
            Some(ApprovedWidgetHost::new("page-main", 1_200, vec![chart_widget("cht")])),
            1_000,
        )
        .unwrap();
        assert_eq!(window_a.version(), window_b.version());
        assert_ne!(window_a.key(), window_b.key());
        assert!(!window_a.accepts(window_b.ctx(), 1_000));
        assert!(!window_b.accepts(window_a.ctx(), 1_000));
        let render = |host: SupplementaryPageHost, ctx: WorkspaceRenderContext| {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                host_root,
                HostProps {
                    host: Some(host),
                    ctx: Some(ctx),
                },
            );
            format!("{:?}", dom.rebuild_to_vec())
        };
        let text_a = render(window_a.clone(), admin_ctx.clone());
        assert!(text_a.contains("Shift summary"), "{text_a}");
        assert!(text_a.contains("first"), "{text_a}");
        let text_b = render(window_b.clone(), viewer_ctx.clone());
        assert!(text_b.contains("Shift summary"), "{text_b}");
        assert!(text_b.contains("Sales"), "{text_b}");
        assert!(!text_b.contains("first"), "{text_b}");
        let stale = (window_a.ctx().clone(), window_a.revision().to_owned());
        let old_key = window_a.key();
        assert!(matches!(
            window_a.rebind(
                &doc,
                "page-main",
                Some(revoked_ctx.clone()),
                Some(ApprovedWidgetHost::new(
                    "page-main",
                    1_200,
                    vec![payroll_widget()],
                )),
                1_000,
            ),
            Err(SupplementaryHostError::DeniedWidget(_))
        ));
        assert!(!window_a.bound());
        assert!(window_a.widgets().is_none());
        assert!(window_a.page().id.is_empty());
        assert!(!window_a.accepts(&admin_ctx, 1_000));
        assert!(!window_a.accepts(&revoked_ctx, 1_000));
        assert_ne!(window_a.key(), old_key);
        let current = (window_a.ctx().clone(), window_a.revision().to_owned());
        assert!(!binding_open(&Some(stale), &current, Some(1_000)));
        let revoked_text = render(window_a, revoked_ctx.clone());
        assert!(
            revoked_text.contains("Authorized supplementary page required"),
            "{revoked_text}"
        );
        assert!(!revoked_text.contains("Shift summary"), "{revoked_text}");
        assert!(!revoked_text.contains("first"), "{revoked_text}");
        assert!(!revoked_text.contains("Sales"), "{revoked_text}");
        assert!(window_b.accepts(&viewer_ctx, 1_000));
        let text_b_after = render(window_b, viewer_ctx);
        assert!(text_b_after.contains("Shift summary"), "{text_b_after}");
        assert!(text_b_after.contains("Sales"), "{text_b_after}");
        assert!(!text_b_after.contains("first"), "{text_b_after}");
    }

    #[test]
    fn revision_stable_on_time_only_widget_refresh() {
        let doc = document("ext/shift-record");
        let host_of = |widget: ApprovedWidget| {
            ApprovedWidgetHost::new("page-main", 1_200, vec![widget])
        };
        let base = resolve(&doc, Some(host_of(table_widget("tbl")))).unwrap();
        let mut refreshed_widget = table_widget("tbl");
        if let ApprovedWidget::Table { now_ms, .. } = &mut refreshed_widget {
            *now_ms = 999_999;
        }
        let refreshed = resolve(&doc, Some(host_of(refreshed_widget))).unwrap();
        assert_eq!(refreshed.revision(), base.revision());
        assert_eq!(refreshed.key(), base.key());
        let mut refreshed_calendar = calendar_widget("cal");
        if let ApprovedWidget::Calendar { now_ms, .. } = &mut refreshed_calendar {
            *now_ms = 999_999;
        }
        let calendar_base = resolve(&doc, Some(host_of(calendar_widget("cal")))).unwrap();
        let calendar_refreshed = resolve(&doc, Some(host_of(refreshed_calendar))).unwrap();
        assert_eq!(calendar_refreshed.revision(), calendar_base.revision());
        assert_eq!(calendar_refreshed.key(), calendar_base.key());
        assert!(!format!("{:?}", base).contains("first"));
    }

    #[test]
    fn revision_invalidates_when_kanban_port_toggles() {
        let doc = document("ext/shift-record");
        let host_of = |with_port: bool| {
            let host = ApprovedWidgetHost::new("page-main", 1_200, vec![kanban_widget("kan")]);
            if with_port {
                host.with_port(crate::workspace_kanban::KanbanPortHandle(
                    std::sync::Arc::new(DummyPort),
                ))
            } else {
                host
            }
        };
        let detached = resolve(&doc, Some(host_of(false))).unwrap();
        let attached = resolve(&doc, Some(host_of(true))).unwrap();
        assert_ne!(attached.revision(), detached.revision());
        assert_ne!(attached.key(), detached.key());
        let attached_again = resolve(&doc, Some(host_of(true))).unwrap();
        assert_eq!(attached_again.revision(), attached.revision());
        assert_eq!(attached_again.key(), attached.key());
        let stale = (detached.ctx().clone(), detached.revision().to_owned());
        let current = (attached.ctx().clone(), attached.revision().to_owned());
        assert!(!binding_open(&Some(stale), &current, Some(1_000)));
    }

    #[test]
    fn role_or_company_change_resets_render_identity_without_exposing_scope() {
        let doc = document("ext/shift-record");
        let resolve_with = |ctx: WorkspaceRenderContext| {
            SupplementaryPageHost::resolve(&doc, "page-main", Some(ctx), None, 1_000).unwrap()
        };
        let admin_co1 = resolve_with(ctx_company("admin", "company-1"));
        let viewer_co1 = resolve_with(ctx_company("viewer", "company-1"));
        let admin_co2 = resolve_with(ctx_company("admin", "company-2"));
        assert_ne!(admin_co1.key(), viewer_co1.key());
        assert_ne!(admin_co1.key(), admin_co2.key());
        assert_ne!(viewer_co1.key(), admin_co2.key());
        assert_ne!(admin_co1.revision(), viewer_co1.revision());
        assert_ne!(admin_co1.revision(), admin_co2.revision());
        for key in [admin_co1.key(), viewer_co1.key(), admin_co2.key()] {
            assert!(!key.contains("company-1"), "{key}");
            assert!(!key.contains("company-2"), "{key}");
            assert!(!key.contains("admin"), "{key}");
            assert!(!key.contains("viewer"), "{key}");
            assert!(!key.contains("user-1"), "{key}");
        }
        assert!(!admin_co1.accepts(viewer_co1.ctx(), 1_000));
        assert!(!admin_co1.accepts(admin_co2.ctx(), 1_000));
        assert_eq!(
            resolve_with(ctx_company("admin", "company-1")).key(),
            admin_co1.key()
        );
        let raw = (admin_co1.ctx().clone(), admin_co1.revision().to_owned());
        let first_activation = binding_token(&raw, 1);
        let returned_activation = binding_token(&raw, 3);
        assert!(!binding_open(
            &Some(returned_activation.clone()),
            &first_activation,
            Some(1_000)
        ));
        assert!(binding_open(
            &Some(returned_activation.clone()),
            &returned_activation,
            Some(1_000)
        ));
    }

    #[test]
    fn supplementary_host_view_hides_cached_page_when_company_scope_changes() {
        let doc = document("ext/shift-record");
        let host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_company("admin", "company-1")),
            None,
            1_000,
        )
        .unwrap();
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: Some(host),
                ctx: Some(ctx_company("admin", "company-2")),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
    }

    fn bound_form_widget() -> ApprovedWidget {
        ApprovedWidget::Form {
            id: "node-form".to_owned(),
            dom_id: "form-node-form".to_owned(),
            title: "Shift note".to_owned(),
            fields: vec![crate::workspace_form::FormField::new(
                "node-field",
                "Note",
                crate::workspace_form::FormFieldKind::Text,
            )],
            values: vec![(
                "node-field".to_owned(),
                Some(FieldValueView::Text("first".to_owned())),
            )],
            seed: "menu-1:record-9".to_owned(),
            presentation: crate::workspace_form::FormPresentation::Inline,
            grant: TableGrant::live(vec!["record.edit".to_owned()]),
            now_ms: 0,
        }
    }

    #[test]
    fn resolve_with_widgets_allows_bound_form_and_supplementary_widget() {
        let doc = form_document(vec!["node-field".to_owned()]);
        let ctx = ctx_perm("admin", &["record.edit"]);
        let form_port = || {
            Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                DummyFormPort,
            )))
        };
        let resolved = SupplementaryPageHost::resolve_with_widgets(
            &doc,
            "page-main",
            Some(ctx.clone()),
            1_200,
            vec![bound_form_widget()],
            None,
            form_port(),
            1_000,
        )
        .unwrap();
        assert_eq!(resolved.widgets().map(|host| host.ids()), Some(vec!["node-form"]));
        assert!(resolved.accepts(&ctx, 1_000));
        assert!(!resolved.accepts(&ctx.bump(), 1_000));
        let with_chart = SupplementaryPageHost::resolve_with_widgets(
            &doc,
            "page-main",
            Some(ctx.clone()),
            1_200,
            vec![bound_form_widget(), chart_widget("cht")],
            None,
            form_port(),
            1_000,
        )
        .unwrap();
        assert_eq!(
            with_chart.widgets().map(|host| host.ids()),
            Some(vec!["node-form", "cht"])
        );
        let bare = SupplementaryPageHost::resolve_with_widgets(
            &doc,
            "page-main",
            Some(ctx),
            1_200,
            vec![],
            None,
            None,
            1_000,
        )
        .unwrap();
        assert!(bare.widgets().is_none());
    }

    #[test]
    fn resolve_with_widgets_denies_unknown_binding_and_scope_change() {
        let doc = form_document(vec!["node-field".to_owned()]);
        let ctx = ctx_perm("admin", &["record.edit"]);
        let form_port = || {
            Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                DummyFormPort,
            )))
        };
        let mut unknown = bound_form_widget();
        if let ApprovedWidget::Form { id, .. } = &mut unknown {
            *id = "frm".to_owned();
        }
        assert!(matches!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx.clone()),
                1_200,
                vec![unknown],
                None,
                form_port(),
                1_000,
            )
            .unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        let mut mismatch = bound_form_widget();
        if let ApprovedWidget::Form { fields, values, .. } = &mut mismatch {
            *fields = vec![crate::workspace_form::FormField::new(
                "other",
                "Other",
                crate::workspace_form::FormFieldKind::Text,
            )];
            *values =
                vec![("other".to_owned(), Some(FieldValueView::Text("x".to_owned())))];
        }
        assert!(matches!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx.clone()),
                1_200,
                vec![mismatch],
                None,
                form_port(),
                1_000,
            )
            .unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        assert!(matches!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx_perm("admin", &[])),
                1_200,
                vec![bound_form_widget()],
                None,
                form_port(),
                1_000,
            )
            .unwrap_err(),
            SupplementaryHostError::DeniedWidget(_)
        ));
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                None,
                1_200,
                vec![bound_form_widget()],
                None,
                form_port(),
                1_000,
            ),
            Err(SupplementaryHostError::NoContext)
        );
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx),
                1_200,
                vec![bound_form_widget()],
                None,
                form_port(),
                10_000,
            ),
            Err(SupplementaryHostError::Expired)
        );
        let unknown = || {
            let mut widget = bound_form_widget();
            if let ApprovedWidget::Form { id, .. } = &mut widget {
                *id = "frm".to_owned();
            }
            widget
        };
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                None,
                1_200,
                vec![unknown()],
                None,
                form_port(),
                1_000,
            ),
            Err(SupplementaryHostError::NoContext)
        );
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx_perm("admin", &["record.edit"])),
                1_200,
                vec![unknown()],
                None,
                form_port(),
                10_000,
            ),
            Err(SupplementaryHostError::Expired)
        );
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(WorkspaceRenderContext::new(String::new())),
                1_200,
                vec![unknown()],
                None,
                form_port(),
                1_000,
            ),
            Err(SupplementaryHostError::InvalidContext)
        );
        let mut invalid = form_document(vec!["node-field".to_owned()]);
        invalid.version = 0;
        assert_eq!(
            SupplementaryPageHost::resolve_with_widgets(
                &invalid,
                "page-main",
                None,
                1_200,
                vec![unknown()],
                None,
                form_port(),
                1_000,
            ),
            Err(SupplementaryHostError::NoContext)
        );
    }

    #[test]
    fn authorized_binding_rejects_stale_response_after_role_switch() {
        let doc = document("ext/shift-record");
        let admin_ctx = ctx_live("admin");
        let viewer_ctx = ctx_live("viewer");
        let admin_host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(admin_ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        let viewer_host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(viewer_ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        let admin_binding = authorized_binding(
            &Some(admin_host.clone()),
            &Some(admin_ctx.clone()),
            Some(1_000),
        )
        .unwrap();
        assert_eq!(admin_binding.0, admin_ctx);
        assert_eq!(admin_binding.1, admin_host.revision());
        assert!(authorized_binding(
            &Some(admin_host.clone()),
            &Some(viewer_ctx.clone()),
            Some(1_000),
        )
        .is_none());
        assert!(authorized_binding(
            &Some(viewer_host.clone()),
            &Some(admin_ctx.clone()),
            Some(1_000),
        )
        .is_none());
        let viewer_binding = authorized_binding(
            &Some(viewer_host.clone()),
            &Some(viewer_ctx.clone()),
            Some(1_000),
        )
        .unwrap();
        assert_eq!(viewer_binding.1, viewer_host.revision());
        assert!(authorized_binding(&None, &Some(admin_ctx.clone()), Some(1_000)).is_none());
        assert!(authorized_binding(&Some(admin_host.clone()), &None, Some(1_000)).is_none());
        assert!(authorized_binding(
            &Some(admin_host.clone()),
            &Some(admin_ctx.clone()),
            None,
        )
        .is_none());
        assert!(authorized_binding(
            &Some(admin_host),
            &Some(admin_ctx),
            Some(9_000_000_000_000),
        )
        .is_none());
    }

    #[test]
    fn authorized_binding_rejects_refreshed_ctx_with_same_revision() {
        let doc = document("ext/shift-record");
        let early = ctx_expiry("admin", 10_000);
        let late = ctx_expiry("admin", 20_000);
        let early_host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(early.clone()),
            None,
            1_000,
        )
        .unwrap();
        let late_host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(late.clone()),
            None,
            1_000,
        )
        .unwrap();
        assert_eq!(early_host.key(), late_host.key());
        assert_eq!(early_host.revision(), late_host.revision());
        assert!(authorized_binding(
            &Some(early_host.clone()),
            &Some(late.clone()),
            Some(1_000),
        )
        .is_none());
        assert!(authorized_binding(
            &Some(late_host.clone()),
            &Some(early.clone()),
            Some(1_000),
        )
        .is_none());
        assert!(authorized_binding(&Some(late_host), &Some(late), Some(1_000)).is_some());
    }

    #[test]
    fn supplementary_host_view_hides_stale_response_after_role_switch() {
        let doc = document("ext/shift-record");
        let host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(ctx_live("admin")),
            None,
            1_000,
        )
        .unwrap();
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: Some(host),
                ctx: Some(ctx_live("viewer")),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
    }

    type SwitchHeld = std::rc::Rc<std::cell::RefCell<Option<Signal<SwitchPayload>>>>;

    #[derive(Clone, PartialEq)]
    struct SwitchPayload {
        host: Option<SupplementaryPageHost>,
        ctx: Option<WorkspaceRenderContext>,
    }

    #[derive(Clone, PartialEq)]
    struct SwitchProps {
        held: SwitchHeld,
        initial: SwitchPayload,
    }

    fn switch_root(props: SwitchProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            SupplementaryPageHostView {
                host: payload.host,
                cols: 4,
                max_rows: 0,
                ctx: payload.ctx,
                on_move: None,
                on_action: None,
                on_widget_event: None,
            }
        }
    }

    type GuardHeld = std::rc::Rc<std::cell::RefCell<Option<Signal<GuardPayload>>>>;

    #[derive(Clone, PartialEq)]
    struct GuardPayload {
        live: Option<(WorkspaceRenderContext, String)>,
        cap: Option<(WorkspaceRenderContext, String)>,
    }

    #[derive(Clone, PartialEq)]
    struct GuardProps {
        held: GuardHeld,
        initial: GuardPayload,
        calls: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    fn guard_root(props: GuardProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        let mut live = use_signal(|| props.initial.live.clone());
        if *live.peek() != payload.live {
            *live.write() = payload.live.clone();
        }
        let calls = props.calls.clone();
        let on = Some(EventHandler::new(move |value: String| {
            calls.borrow_mut().push(value);
        }));
        let guarded = guard(&live, &payload.cap, &on);
        rsx! {
            button {
                onclick: move |_| {
                    if let Some(handler) = guarded.as_ref() {
                        handler.call("ping".to_owned());
                    }
                },
                "Fire"
            }
        }
    }

    #[test]
    fn mounted_host_view_clears_cached_page_on_company_and_role_switch() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = document("ext/shift-record");
        let admin_co1 = ctx_company("admin", "company-1");
        let admin_co2 = ctx_company("admin", "company-2");
        let viewer_co1 = ctx_company("viewer", "company-1");
        let host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(admin_co1.clone()),
            None,
            1_000,
        )
        .unwrap();
        let stale = binding_token(&(host.ctx().clone(), host.revision().to_owned()), 1);
        let held: SwitchHeld = held();
        let mut live = Live::start(
            switch_root,
            SwitchProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host.clone()),
                    ctx: Some(admin_co1.clone()),
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift summary"), "{text}");
        assert!(host.accepts(&admin_co1, 1_000));
        assert!(authorized_binding(
            &Some(host.clone()),
            &Some(admin_co1.clone()),
            Some(1_000),
        )
        .is_some());
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(admin_co2.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!host.accepts(&admin_co2, 1_000));
        assert!(authorized_binding(
            &Some(host.clone()),
            &Some(admin_co2.clone()),
            Some(1_000),
        )
        .is_none());
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(viewer_co1.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!host.accepts(&viewer_co1, 1_000));
        assert!(authorized_binding(
            &Some(host.clone()),
            &Some(viewer_co1.clone()),
            Some(1_000),
        )
        .is_none());
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(admin_co1.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift summary"), "{text}");
        assert!(host.accepts(&admin_co1, 1_000));
        assert!(binding_open(&Some(stale.clone()), &stale, Some(1_000)));
        let returned = binding_token(&(admin_co1.clone(), host.revision().to_owned()), 3);
        assert!(!binding_open(&Some(stale.clone()), &returned, Some(1_000)));
        assert!(binding_open(&Some(returned.clone()), &returned, Some(1_000)));
        assert!(authorized_binding(&Some(host), &Some(admin_co1), Some(1_000)).is_some());
    }

    #[test]
    fn mounted_stale_read_never_populates_new_company_workspace() {
        use crate::graph_editor::render_harness::{held, Live};
        let ctx_a = ctx_company("admin", "company-1");
        let ctx_b = ctx_company("admin", "company-2");
        let host_a = SupplementaryPageHost::resolve(
            &document("ext/shift-record"),
            "page-main",
            Some(ctx_a.clone()),
            None,
            1_000,
        )
        .unwrap();
        let mut doc_b = document("ext/shift-record");
        doc_b.pages[0].nodes[0] = WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: None,
            text: "Company two summary".to_owned(),
        };
        let host_b = SupplementaryPageHost::resolve(
            &doc_b,
            "page-main",
            Some(ctx_b.clone()),
            None,
            1_000,
        )
        .unwrap();
        let held: SwitchHeld = held();
        let mut live = Live::start(
            switch_root,
            SwitchProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_a.clone()),
                    ctx: Some(ctx_a.clone()),
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift summary"), "{text}");
        live.set(SwitchPayload {
            host: None,
            ctx: Some(ctx_b.clone()),
        });
        let text = live.text();
        assert!(
            text.contains("Authorized supplementary page required"),
            "{text}"
        );
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!text.contains("Company two summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_a.clone()),
            ctx: Some(ctx_b.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!text.contains("Company two summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b.clone()),
            ctx: Some(ctx_b.clone()),
        });
        let text = live.text();
        assert!(text.contains("Company two summary"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_a),
            ctx: Some(ctx_b.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        assert!(!text.contains("Company two summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b),
            ctx: Some(ctx_b),
        });
        let text = live.text();
        assert!(text.contains("Company two summary"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
    }

    #[test]
    fn guard_blocks_stale_epoch_handler_after_return_to_same_scope() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = document("ext/shift-record");
        let admin_co1 = ctx_company("admin", "company-1");
        let host = SupplementaryPageHost::resolve(
            &doc,
            "page-main",
            Some(admin_co1.clone()),
            None,
            1_000,
        )
        .unwrap();
        let raw = (admin_co1, host.revision().to_owned());
        let stale = binding_token(&raw, 1);
        let returned = binding_token(&raw, 3);
        assert!(binding_open(&Some(stale.clone()), &stale, Some(1_000)));
        assert!(!binding_open(&Some(stale.clone()), &returned, Some(1_000)));
        assert!(binding_open(&Some(returned.clone()), &returned, Some(1_000)));
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let held: GuardHeld = held();
        let mut live = Live::start(
            guard_root,
            GuardProps {
                held: held.clone(),
                initial: GuardPayload {
                    live: Some(stale.clone()),
                    cap: Some(stale.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        live.click("Fire");
        assert_eq!(*calls.borrow(), vec!["ping".to_owned()]);
        live.set(GuardPayload {
            live: Some(returned.clone()),
            cap: Some(stale.clone()),
        });
        live.click("Fire");
        assert_eq!(*calls.borrow(), vec!["ping".to_owned()]);
        live.set(GuardPayload {
            live: Some(returned.clone()),
            cap: Some(returned.clone()),
        });
        live.click("Fire");
        assert_eq!(
            *calls.borrow(),
            vec!["ping".to_owned(), "ping".to_owned()]
        );
    }

    #[derive(Clone, PartialEq)]
    struct ActionProps {
        held: SwitchHeld,
        initial: SwitchPayload,
        calls: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    fn action_root(props: ActionProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        let calls = props.calls.clone();
        let on_widget_event = Some(EventHandler::new(
            move |event: ApprovedWidgetEvent| {
                if let ApprovedWidgetEvent::FormSubmitted { widget, submission } = event {
                    calls
                        .borrow_mut()
                        .push(format!("{widget}:{}", submission.key));
                }
            },
        ));
        rsx! {
            SupplementaryPageHostView {
                host: payload.host,
                cols: 4,
                max_rows: 0,
                ctx: payload.ctx,
                on_move: None,
                on_action: None,
                on_widget_event: on_widget_event,
            }
        }
    }

    #[test]
    fn mounted_form_action_discards_submitted_state_on_company_and_role_switch() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let admin_co1 = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let admin_co2 = ctx_company_perm("admin", "company-2", &["record.edit"]);
        let viewer_co1 = ctx_company_perm("viewer", "company-1", &["record.edit"]);
        let port_keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let host = SupplementaryPageHost::resolve_with_widgets(
            &doc,
            "page-main",
            Some(admin_co1.clone()),
            1_200,
            vec![bound_form_widget()],
            None,
            Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                RecordFormPort(port_keys.clone()),
            ))),
            1_000,
        )
        .unwrap();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host.clone()),
                    ctx: Some(admin_co1.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 1);
        let first = calls.borrow()[0].clone();
        assert!(first.starts_with("node-form:"), "{first}");
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(admin_co2.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift note"), "{text}");
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(viewer_co1.clone()),
        });
        let text = live.text();
        assert!(text.contains("Render scope changed"), "{text}");
        assert!(!text.contains("Shift note"), "{text}");
        live.set(SwitchPayload {
            host: Some(host.clone()),
            ctx: Some(admin_co1.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 2);
    }

    #[test]
    fn mounted_same_revision_tenant_swap_discards_submitted_form_state() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let admin_co1 = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let admin_co2 = ctx_company_perm("admin", "company-2", &["record.edit"]);
        let port_keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let resolve_host = |ctx: WorkspaceRenderContext| {
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx),
                1_200,
                vec![bound_form_widget()],
                None,
                Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                    RecordFormPort(port_keys.clone()),
                ))),
                1_000,
            )
            .unwrap()
        };
        let host_a = resolve_host(admin_co1.clone());
        let host_b = resolve_host(admin_co2.clone());
        assert_eq!(host_a.version(), host_b.version());
        assert_ne!(host_a.revision(), host_b.revision());
        assert_ne!(host_a.key(), host_b.key());
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_a.clone()),
                    ctx: Some(admin_co1.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b),
            ctx: Some(admin_co2),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 2);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_a),
            ctx: Some(admin_co1),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 3);
        assert_eq!(calls.borrow().len(), 3);
    }

    #[test]
    fn rebind_publication_stamp_advances_while_revision_stays_stable() {
        let doc = document("ext/shift-record");
        let ctx = ctx("admin");
        let mut host =
            SupplementaryPageHost::resolve(&doc, "page-main", Some(ctx.clone()), None, 1_000).unwrap();
        let key = host.key();
        let revision = host.revision().to_owned();
        assert_eq!(host.pub_epoch, 0);
        host.rebind(&doc, "page-main", Some(ctx.clone()), None, 1_000)
            .unwrap();
        assert_eq!(host.pub_epoch, 1);
        assert_eq!(host.key(), key);
        assert_eq!(host.revision(), revision);
        let mut bad = document("ext/shift-record");
        bad.version = 0;
        assert!(host.rebind(&bad, "page-main", Some(ctx.clone()), None, 1_000).is_err());
        assert!(!host.bound());
        assert_eq!(host.pub_epoch, 2);
        host.rebind(&doc, "page-main", Some(ctx), None, 1_000).unwrap();
        assert_eq!(host.pub_epoch, 3);
        assert_eq!(host.key(), key);
        assert_eq!(host.revision(), revision);
    }

    #[test]
    fn mounted_publication_rollback_discards_submitted_form_state() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let ctx = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let port_keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let host_widgets = || {
            ApprovedWidgetHost::new("page-main", 1_200, vec![bound_form_widget()]).with_form_port(
                crate::workspace_form::FormPortHandle(std::sync::Arc::new(RecordFormPort(
                    port_keys.clone(),
                ))),
            )
        };
        let host = SupplementaryPageHost::resolve_with_widgets(
            &doc,
            "page-main",
            Some(ctx.clone()),
            1_200,
            vec![bound_form_widget()],
            None,
            Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                RecordFormPort(port_keys.clone()),
            ))),
            1_000,
        )
        .unwrap();
        let original_key = host.key();
        let original_revision = host.revision().to_owned();
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host.clone()),
                    ctx: Some(ctx.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        let mut rolled = host.clone();
        let mut bad = doc.clone();
        bad.version = 0;
        assert!(rolled
            .rebind(&bad, "page-main", Some(ctx.clone()), Some(host_widgets()), 1_000)
            .is_err());
        assert!(!rolled.bound());
        rolled
            .rebind(&doc, "page-main", Some(ctx.clone()), Some(host_widgets()), 1_000)
            .unwrap();
        assert_eq!(rolled.key(), original_key);
        assert_eq!(rolled.revision(), original_revision);
        assert!(rolled.pub_epoch > host.pub_epoch);
        live.set(SwitchPayload {
            host: Some(rolled),
            ctx: Some(ctx),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 2);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
    }

    #[test]
    fn mounted_fresh_resolve_rollback_discards_submitted_form_state() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let ctx = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let keys_a = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let keys_b = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let resolve_host =
            |keys: std::sync::Arc<std::sync::Mutex<Vec<String>>>| {
                SupplementaryPageHost::resolve_with_widgets(
                    &doc,
                    "page-main",
                    Some(ctx.clone()),
                    1_200,
                    vec![bound_form_widget()],
                    None,
                    Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                        RecordFormPort(keys),
                    ))),
                    1_000,
                )
                .unwrap()
            };
        let host_a = resolve_host(keys_a.clone());
        let host_b = resolve_host(keys_b.clone());
        assert_eq!(host_a.key(), host_b.key());
        assert_eq!(host_a.revision(), host_b.revision());
        assert_ne!(host_a, host_b);
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_a.clone()),
                    ctx: Some(ctx.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(keys_a.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b),
            ctx: Some(ctx.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(keys_b.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 2);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        let restored = resolve_host(keys_a.clone());
        assert_eq!(restored.key(), host_a.key());
        assert_ne!(restored, host_a);
        live.set(SwitchPayload {
            host: Some(restored),
            ctx: Some(ctx),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(keys_a.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 3);
    }

    #[test]
    fn mounted_fresh_unit_port_resolve_preserves_submitted_form_state() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let ctx = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let resolve_host = || {
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx.clone()),
                1_200,
                vec![bound_form_widget()],
                None,
                Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                    OkFormPort,
                ))),
                1_000,
            )
            .unwrap()
        };
        let host_a = resolve_host();
        let host_b = resolve_host();
        assert_eq!(host_a, host_b);
        assert_eq!(host_a.key(), host_b.key());
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_a),
                    ctx: Some(ctx.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b),
            ctx: Some(ctx),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(text.contains("Saved."), "{text}");
        assert_eq!(calls.borrow().len(), 1);
        assert!(live.button_disabled("Save"), "{text}");
        live.click("Save");
        assert_eq!(calls.borrow().len(), 1);
    }

    #[test]
    fn mounted_fresh_role_and_company_switch_discards_submitted_form_state() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc = form_document(vec!["node-field".to_owned()]);
        let admin_co1 = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let viewer_co2 = ctx_company_perm("viewer", "company-2", &["record.edit"]);
        let resolve_host = |ctx: WorkspaceRenderContext| {
            SupplementaryPageHost::resolve_with_widgets(
                &doc,
                "page-main",
                Some(ctx),
                1_200,
                vec![bound_form_widget()],
                None,
                Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                    OkFormPort,
                ))),
                1_000,
            )
            .unwrap()
        };
        let host_a = resolve_host(admin_co1.clone());
        let host_b = resolve_host(viewer_co2.clone());
        assert_eq!(host_a.page().id, host_b.page().id);
        assert_eq!(host_a.version(), host_b.version());
        assert_ne!(host_a.revision(), host_b.revision());
        assert_ne!(host_a.key(), host_b.key());
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_a.clone()),
                    ctx: Some(admin_co1.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_b),
            ctx: Some(viewer_co2.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(calls.borrow().len(), 2);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(resolve_host(admin_co1.clone())),
            ctx: Some(admin_co1),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(calls.borrow().len(), 3);
    }

    #[test]
    fn rebind_ignores_out_of_order_older_version_for_same_scope() {
        let ctx = ctx_company("admin", "company-1");
        let mut doc_v2 = document("ext/shift-record");
        doc_v2.version = 2;
        let mut host = SupplementaryPageHost::resolve(
            &doc_v2,
            "page-main",
            Some(ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        let key = host.key();
        host.rebind(
            &document("ext/shift-record"),
            "page-main",
            Some(ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        assert_eq!(host.version(), 2);
        assert_eq!(host.key(), key);
        assert_eq!(host.pub_epoch, 0);
        assert!(host.accepts(&ctx, 1_000));
        let mut doc_v3 = document("ext/shift-record");
        doc_v3.version = 3;
        host.rebind(&doc_v3, "page-main", Some(ctx.clone()), None, 1_000)
            .unwrap();
        assert_eq!(host.version(), 3);
        assert_eq!(host.pub_epoch, 1);
        host.rebind(
            &document("ext/shift-record"),
            "page-main",
            Some(ctx_company("admin", "company-2")),
            None,
            1_000,
        )
        .unwrap();
        assert_eq!(host.version(), 1);
        assert!(host.accepts(host.ctx(), 1_000));
    }

    #[test]
    fn mounted_out_of_order_older_version_never_replaces_newer_workspace() {
        use crate::graph_editor::render_harness::{held, Live};
        let ctx = ctx_company("admin", "company-1");
        let host_v1 = SupplementaryPageHost::resolve(
            &document("ext/shift-record"),
            "page-main",
            Some(ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        let mut doc_v2 = document("ext/shift-record");
        doc_v2.version = 2;
        doc_v2.pages[0].nodes[0] = WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: None,
            text: "Revision two summary".to_owned(),
        };
        let host_v2 = SupplementaryPageHost::resolve(
            &doc_v2,
            "page-main",
            Some(ctx.clone()),
            None,
            1_000,
        )
        .unwrap();
        let held: SwitchHeld = held();
        let mut live = Live::start(
            switch_root,
            SwitchProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_v1.clone()),
                    ctx: Some(ctx.clone()),
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_v2.clone()),
            ctx: Some(ctx.clone()),
        });
        let text = live.text();
        assert!(text.contains("Revision two summary"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_v1),
            ctx: Some(ctx.clone()),
        });
        let text = live.text();
        assert!(text.contains("Revision two summary"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
        live.set(SwitchPayload {
            host: Some(host_v2),
            ctx: Some(ctx),
        });
        let text = live.text();
        assert!(text.contains("Revision two summary"), "{text}");
        assert!(!text.contains("Shift summary"), "{text}");
    }

    #[test]
    fn mounted_version_switch_discards_pending_and_stale_version_preserves_newer() {
        use crate::graph_editor::render_harness::{held, Live};
        let doc_v1 = form_document(vec!["node-field".to_owned()]);
        let mut doc_v2 = doc_v1.clone();
        doc_v2.version = 2;
        let ctx = ctx_company_perm("admin", "company-1", &["record.edit"]);
        let port_keys = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let resolve_host = |doc: &WorkspaceDocumentView| {
            SupplementaryPageHost::resolve_with_widgets(
                doc,
                "page-main",
                Some(ctx.clone()),
                1_200,
                vec![bound_form_widget()],
                None,
                Some(crate::workspace_form::FormPortHandle(std::sync::Arc::new(
                    RecordFormPort(port_keys.clone()),
                ))),
                1_000,
            )
            .unwrap()
        };
        let host_v1 = resolve_host(&doc_v1);
        let host_v2 = resolve_host(&doc_v2);
        assert_ne!(host_v1.key(), host_v2.key());
        let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let held: SwitchHeld = held();
        let mut live = Live::start(
            action_root,
            ActionProps {
                held: held.clone(),
                initial: SwitchPayload {
                    host: Some(host_v1.clone()),
                    ctx: Some(ctx.clone()),
                },
                calls: calls.clone(),
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 1);
        assert_eq!(calls.borrow().len(), 1);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_v2.clone()),
            ctx: Some(ctx.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(!text.contains("Saved."), "{text}");
        live.click("Save");
        assert_eq!(port_keys.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 2);
        let text = live.text();
        assert!(text.contains("Saved."), "{text}");
        live.set(SwitchPayload {
            host: Some(host_v1),
            ctx: Some(ctx.clone()),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(text.contains("Saved."), "{text}");
        assert_eq!(port_keys.lock().expect("record lock").len(), 2);
        assert_eq!(calls.borrow().len(), 2);
        live.set(SwitchPayload {
            host: Some(host_v2),
            ctx: Some(ctx),
        });
        let text = live.text();
        assert!(text.contains("Shift note"), "{text}");
        assert!(text.contains("Saved."), "{text}");
    }
}
