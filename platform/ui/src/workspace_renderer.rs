use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_contracts::workspace::{
    MAX_FIELD_LIST_ITEMS, MAX_FORM_FIELDS, MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_NODES, MAX_PAGES,
    MAX_ROUTE_CHARS, MAX_TEXT_CHARS, MAX_TITLE_CHARS, MAX_VALUES,
};

use crate::workspace_calendar::{
    can_reschedule, validate_events, CalendarEvent, CalendarView, Date, RescheduleRequest,
    WorkspaceCalendar, Zone,
};
use crate::workspace_chart::{authorized_chart, Chart, ChartGrant, ChartState, WorkspaceChartView};
use crate::workspace_form::{
    dom_id_ok, FormField, FormPort, FormPortHandle, FormPresentation, FormState, FormSubmission,
    SubmitOutcome, WorkspaceForm,
};
use crate::workspace_grid::{
    columns_for_width, compact_layout, keyboard_order, Layout, Widget as GridWidget, MAX_WIDGETS,
};
use crate::workspace_kanban::{
    KanbanBoardView, KanbanError, KanbanPort, KanbanPortHandle, KanbanReceipt, KanbanState,
    KanbanTransition, WorkspaceKanban,
};
use crate::workspace_table::{TableColumn, TableGrant, TableRow, TableState, WorkspaceTable};

pub use erpx_contracts::workspace::{
    parse_projected_document, safe_href, ProjectedFieldValue as FieldValueView,
    ProjectedParseError, ProjectedWorkspaceDocument as WorkspaceDocumentView,
    ProjectedWorkspaceNode as WorkspaceNodeView, ProjectedWorkspacePage as WorkspacePageView,
    PublishedWorkspace,
};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorkspaceRenderContext {
    scope: String,
    generation: u64,
    expires_at: Option<i64>,
    permissions: Vec<String>,
}

impl WorkspaceRenderContext {
    pub fn new(scope: impl Into<String>) -> Self {
        Self {
            scope: scope.into(),
            generation: 0,
            expires_at: None,
            permissions: Vec::new(),
        }
    }

    pub fn from_work(work: &erpx_client::WorkContext, now_ms: i64) -> Option<Self> {
        let expires_at = work.expires_at()?;
        if !work.valid() || expires_at <= now_ms {
            return None;
        }
        let company = work.company_id().or_else(|| work.company_slug());
        let parts = [
            work.user_id(),
            company,
            work.role(),
            work.branch_slug(),
            work.department_slug(),
        ];
        let mut scope = String::new();
        for part in parts.into_iter().flatten() {
            if part.trim().is_empty() {
                return None;
            }
            scope.push_str(&part.len().to_string());
            scope.push(':');
            scope.push_str(part);
            scope.push(':');
        }
        if scope.is_empty() {
            return None;
        }
        let ctx = Self {
            scope,
            generation: 0,
            expires_at: Some(expires_at),
            permissions: work.permissions().to_vec(),
        };
        ctx.valid().then_some(ctx)
    }

    pub fn from_work_now(work: &erpx_client::WorkContext) -> Option<Self> {
        Self::from_work(work, dynamic_now()?)
    }

    pub fn bump(&self) -> Self {
        Self {
            scope: self.scope.clone(),
            generation: self.generation.saturating_add(1),
            expires_at: self.expires_at,
            permissions: self.permissions.clone(),
        }
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.expires_at
    }

    pub fn is_live(&self, now_ms: i64) -> bool {
        self.valid() && self.expires_at.is_some_and(|expires| expires > now_ms)
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn valid(&self) -> bool {
        approved_id(&self.scope).is_ok()
    }

    pub fn key(&self, page: &str, id: &str) -> String {
        let mut stamp = format!("{:?}", self.expires_at);
        for permission in &self.permissions {
            stamp.push(':');
            stamp.push_str(&permission.len().to_string());
            stamp.push(':');
            stamp.push_str(permission);
        }
        format!(
            "{}:{}:{}:{}:{}:{}:{}",
            self.generation,
            self.scope.len(),
            page.len(),
            self.scope,
            page,
            id,
            stamp
        )
    }
}

fn fresh(live: &WorkspaceRenderContext, cap: &WorkspaceRenderContext) -> bool {
    live == cap
}

fn dynamic_now() -> Option<i64> {
    erpx_client::now_ms()
}

fn live_now(ctx: &WorkspaceRenderContext, now: Option<i64>) -> Option<i64> {
    now.filter(|instant| ctx.is_live(*instant))
}

fn context_open(
    live: &WorkspaceRenderContext,
    cap: &WorkspaceRenderContext,
    now: Option<i64>,
) -> bool {
    fresh(live, cap) && live_now(live, now).is_some()
}

fn still_live(live: &Signal<WorkspaceRenderContext>, cap: &WorkspaceRenderContext) -> bool {
    let cur = live.peek();
    context_open(&*cur, cap, dynamic_now())
}

fn still_live_sync(
    live: &dioxus::signals::SyncSignal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
) -> bool {
    let cur = live.peek();
    context_open(&*cur, cap, dynamic_now())
}

fn permission_held(ctx: &WorkspaceRenderContext, required: Option<&str>) -> bool {
    required.is_none_or(|permission| ctx.has_permission(permission))
}

fn chart_grant(ctx: &WorkspaceRenderContext) -> ChartGrant {
    let valid = ctx.valid() && ctx.expires_at().is_some();
    ChartGrant::new(ctx.permissions().to_vec(), valid, ctx.expires_at())
        .scope_key(ctx.scope().to_owned())
}

fn table_grant(ctx: &WorkspaceRenderContext, grant: TableGrant) -> Option<TableGrant> {
    if grant.clone().scope_key(ctx.scope().to_owned()) == grant {
        return Some(grant);
    }
    let unscoped = TableGrant::new(
        grant.permissions().to_vec(),
        grant.valid(),
        grant.expires_at(),
    );
    if unscoped == grant {
        return Some(grant.scope_key(ctx.scope().to_owned()));
    }
    None
}

fn narrowed_chart(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Result<Option<Chart>, ApprovedHostError> {
    match authorized_chart(chart, grant, now_ms) {
        Some(allowed) => allowed
            .validate()
            .map_err(|error| ApprovedHostError::BadChart(error.to_string()))
            .map(|()| Some(allowed)),
        None => Ok(None),
    }
}

fn table_open(
    ctx: &WorkspaceRenderContext,
    columns: &[TableColumn],
    rows: &[TableRow],
    grant: &TableGrant,
    page_size: u32,
    now_ms: i64,
) -> bool {
    if !grant.is_live(now_ms) {
        return false;
    }
    if grant.permissions().iter().any(|p| !ctx.has_permission(p)) {
        return false;
    }
    if !columns.iter().all(|c| {
        permission_held(ctx, c.permission.as_deref()) && grant.allows(c.permission.as_deref())
    }) {
        return false;
    }
    let rows_ok = rows.iter().all(|r| {
        permission_held(ctx, r.permission.as_deref())
            && grant.allows(r.permission.as_deref())
            && r.values.iter().all(|(column_id, value)| {
                value.is_none()
                    || columns
                        .iter()
                        .find(|c| &c.id == column_id)
                        .is_some_and(|c| c.visible && grant.allows(c.permission.as_deref()))
            })
    });
    rows_ok
        && TableState::new(
            columns.to_vec(),
            rows.to_vec(),
            grant.clone(),
            usize::try_from(page_size).unwrap_or(usize::MAX),
        )
        .is_ok()
}

fn form_title_ok(title: &str) -> bool {
    !title.trim().is_empty()
        && title.trim() == title
        && title.chars().count() <= MAX_TITLE_CHARS
        && !title.chars().any(char::is_control)
}

#[allow(clippy::too_many_arguments)]
fn form_authorized(
    ctx: &WorkspaceRenderContext,
    fields: &[FormField],
    values: &[(String, Option<FieldValueView>)],
    seed: &str,
    dom_id: &str,
    title: &str,
    grant: &TableGrant,
    now_ms: i64,
) -> bool {
    ctx.is_live(now_ms)
        && grant.is_live(now_ms)
        && grant
            .permissions()
            .iter()
            .all(|permission| ctx.has_permission(permission))
        && dom_id_ok(dom_id)
        && form_title_ok(title)
        && FormState::new(fields.to_vec(), values.to_vec(), seed.to_owned())
            .schema_error()
            .is_none()
}

#[allow(clippy::too_many_arguments)]
fn form_can_submit(
    ctx: &WorkspaceRenderContext,
    fields: &[FormField],
    values: &[(String, Option<FieldValueView>)],
    seed: &str,
    dom_id: &str,
    title: &str,
    grant: &TableGrant,
    now_ms: i64,
    has_handler: bool,
    has_port: bool,
) -> bool {
    has_handler
        && has_port
        && form_authorized(ctx, fields, values, seed, dom_id, title, grant, now_ms)
}

fn form_submit_allowed(cap: &WorkspaceRenderContext, grant: &TableGrant, now_ms: i64) -> bool {
    cap.is_live(now_ms)
        && grant.is_live(now_ms)
        && grant
            .permissions()
            .iter()
            .all(|permission| cap.has_permission(permission))
}

struct GuardedFormPort {
    inner: FormPortHandle,
    live: dioxus::signals::SyncSignal<WorkspaceRenderContext>,
    cap: WorkspaceRenderContext,
    grant: TableGrant,
    widget: String,
}

impl GuardedFormPort {
    fn check(&self) -> Result<(), String> {
        if !still_live_sync(&self.live, &self.cap) {
            return Err("Render context expired".to_owned());
        }
        let now_ms = dynamic_now().ok_or_else(|| "Render context expired".to_owned())?;
        if !form_submit_allowed(&self.cap, &self.grant, now_ms) {
            return Err("Form is not authorized for this context".to_owned());
        }
        Ok(())
    }
}

impl FormPort for GuardedFormPort {
    fn submit(&self, submission: &FormSubmission) -> Result<(), String> {
        self.check()?;
        self.inner.0.submit(submission)
    }

    fn submit_outcome(&self, submission: &FormSubmission) -> SubmitOutcome {
        match self.check() {
            Ok(()) => self.inner.0.submit_outcome(submission),
            Err(message) => SubmitOutcome::Rejected(message),
        }
    }

    fn submit_widget(
        &self,
        _widget: &str,
        submission: &FormSubmission,
        complete: Box<dyn FnOnce(SubmitOutcome)>,
    ) {
        match self.check() {
            Ok(()) => self.inner.0.submit_widget(&self.widget, submission, complete),
            Err(message) => complete(SubmitOutcome::Rejected(message)),
        }
    }
}

fn guarded_form_port(
    port: FormPortHandle,
    live: &dioxus::signals::SyncSignal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    grant: TableGrant,
    widget: &str,
) -> FormPortHandle {
    FormPortHandle(Arc::new(GuardedFormPort {
        inner: port,
        live: live.clone(),
        cap: cap.clone(),
        grant,
        widget: widget.to_owned(),
    }))
}

struct GuardedKanbanPort {
    inner: KanbanPortHandle,
    live: dioxus::signals::SyncSignal<WorkspaceRenderContext>,
    cap: WorkspaceRenderContext,
    required_permission: Option<String>,
}

impl KanbanPort for GuardedKanbanPort {
    fn transition(
        &self,
        transition: &KanbanTransition,
    ) -> Result<KanbanReceipt, KanbanError> {
        if !still_live_sync(&self.live, &self.cap) {
            return Err(KanbanError::Denied(transition.card_id.clone()));
        }
        let now_ms =
            dynamic_now().ok_or_else(|| KanbanError::Denied(transition.card_id.clone()))?;
        if !kanban_move_allowed(&self.cap, self.required_permission.as_deref(), now_ms) {
            return Err(KanbanError::Denied(transition.card_id.clone()));
        }
        self.inner.0.transition(transition)
    }
}

fn guarded_kanban_port(
    port: KanbanPortHandle,
    live: &dioxus::signals::SyncSignal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    required_permission: Option<String>,
) -> KanbanPortHandle {
    KanbanPortHandle(Arc::new(GuardedKanbanPort {
        inner: port,
        live: live.clone(),
        cap: cap.clone(),
        required_permission,
    }))
}

fn unavailable(message: &str) -> Element {
    rsx! {
        div { class: "fx-empty", role: "alert",
            p { class: "fx-empty-title", "Workspace unavailable" }
            p { class: "fx-error", "{message}" }
        }
    }
}

pub fn status_text(
    value: Option<bool>,
    true_label: Option<&str>,
    false_label: Option<&str>,
) -> String {
    match value {
        Some(true) => true_label.map_or_else(|| "Yes".to_owned(), str::to_owned),
        Some(false) => false_label.map_or_else(|| "No".to_owned(), str::to_owned),
        None => "—".to_owned(),
    }
}

fn limited_values<'a>(
    values: &'a [FieldValueView],
    max_items: Option<i64>,
) -> &'a [FieldValueView] {
    let Some(max_items) = max_items else {
        return values;
    };
    let count = usize::try_from(max_items).unwrap_or(0).min(values.len());
    &values[..count]
}

fn tile_span(node: &WorkspaceNodeView, cols: u32) -> (u32, u32) {
    let cols = cols.max(1);
    match node {
        WorkspaceNodeView::Section { .. } | WorkspaceNodeView::Form { .. } => (cols, 1),
        WorkspaceNodeView::Text { .. } | WorkspaceNodeView::FieldValue { .. } => (2.min(cols), 1),
        WorkspaceNodeView::FieldList { .. } => (2.min(cols), 2),
        WorkspaceNodeView::Link { .. } | WorkspaceNodeView::Status { .. } => (1, 1),
    }
}

pub fn node_widget(node: &WorkspaceNodeView, order: u32, cols: u32) -> GridWidget {
    let (col_span, row_span) = tile_span(node, cols);
    GridWidget::spanned(node.id().to_owned(), col_span, row_span, order)
        .interactive(matches!(node, WorkspaceNodeView::Link { .. }))
}

pub fn page_widgets(page: &WorkspacePageView, cols: u32) -> Vec<GridWidget> {
    page.nodes
        .iter()
        .enumerate()
        .map(|(index, node)| node_widget(node, u32::try_from(index).unwrap_or(u32::MAX), cols))
        .collect()
}

pub const CALENDAR_RESCHEDULE_PERMISSION: &str = "calendar.reschedule";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovedWidget {
    Calendar {
        id: String,
        events: Vec<CalendarEvent>,
        zone: Zone,
        anchor: Date,
        view: CalendarView,
        reschedule_grant: Option<TableGrant>,
        now_ms: i64,
    },
    Chart {
        id: String,
        state: ChartState,
    },
    Table {
        id: String,
        dom_id: String,
        title: String,
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        grant: TableGrant,
        page_size: u32,
        now_ms: i64,
    },
    Kanban {
        id: String,
        dom_id: String,
        board: KanbanBoardView,
        can_move: bool,
        permissions: Vec<String>,
        required_permission: Option<String>,
    },
    Form {
        id: String,
        dom_id: String,
        title: String,
        fields: Vec<FormField>,
        values: Vec<(String, Option<FieldValueView>)>,
        seed: String,
        presentation: FormPresentation,
        grant: TableGrant,
        now_ms: i64,
    },
}

impl ApprovedWidget {
    pub fn id(&self) -> &str {
        match self {
            Self::Calendar { id, .. }
            | Self::Chart { id, .. }
            | Self::Table { id, .. }
            | Self::Kanban { id, .. }
            | Self::Form { id, .. } => id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovedWidgetEvent {
    CalendarSelected {
        widget: String,
        event_id: String,
    },
    CalendarReschedule {
        widget: String,
        request: RescheduleRequest,
    },
    ChartRetry {
        widget: String,
    },
    TableExport {
        widget: String,
        csv: String,
    },
    TableRow {
        widget: String,
        row_id: String,
    },
    TableRevoked {
        widget: String,
        row_ids: Vec<String>,
    },
    KanbanMoved {
        widget: String,
        transition: KanbanTransition,
    },
    FormSubmitted {
        widget: String,
        submission: FormSubmission,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovedHostError {
    EmptyId,
    BadId(String),
    BadChart(String),
    BadCalendar(String),
    BadForm(String),
    BadTable(String),
    BadKanban(String),
    Duplicate(String),
    CollidesWithNode(String),
    TooLarge(String),
    BadPublished(String),
}

impl fmt::Display for ApprovedHostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyId => f.write_str("approved widget id is empty"),
            Self::BadId(id) => write!(f, "approved widget id is invalid: {id}"),
            Self::BadChart(message) => write!(f, "approved chart widget is invalid: {message}"),
            Self::BadCalendar(message) => {
                write!(f, "approved calendar widget is invalid: {message}")
            }
            Self::BadForm(message) => write!(f, "approved form widget is invalid: {message}"),
            Self::BadTable(message) => write!(f, "approved table widget is invalid: {message}"),
            Self::BadKanban(message) => {
                write!(f, "approved kanban widget is invalid: {message}")
            }
            Self::Duplicate(id) => write!(f, "duplicate approved widget id: {id}"),
            Self::CollidesWithNode(id) => {
                write!(f, "approved widget id collides with a projected node: {id}")
            }
            Self::TooLarge(part) => write!(f, "workspace layout is too large: {part}"),
            Self::BadPublished(message) => {
                write!(f, "published workspace is invalid: {message}")
            }
        }
    }
}

impl std::error::Error for ApprovedHostError {}

#[derive(Clone, PartialEq)]
pub struct ApprovedWidgetHost {
    pub page_id: String,
    pub width: u32,
    pub widgets: Vec<ApprovedWidget>,
    pub kanban_port: Option<KanbanPortHandle>,
    pub form_port: Option<FormPortHandle>,
}

impl ApprovedWidgetHost {
    pub fn new(page_id: impl Into<String>, width: u32, widgets: Vec<ApprovedWidget>) -> Self {
        Self {
            page_id: page_id.into(),
            width,
            widgets,
            kanban_port: None,
            form_port: None,
        }
    }

    pub fn with_port(mut self, port: KanbanPortHandle) -> Self {
        self.kanban_port = Some(port);
        self
    }

    pub fn with_form_port(mut self, port: FormPortHandle) -> Self {
        self.form_port = Some(port);
        self
    }

    pub fn set_width(&mut self, width: u32) {
        self.width = width;
    }

    pub fn with_width(mut self, width: u32) -> Self {
        self.width = width;
        self
    }

    pub fn refresh(
        &mut self,
        width: u32,
        widgets: Vec<ApprovedWidget>,
        kanban_port: Option<KanbanPortHandle>,
    ) -> Result<(), ApprovedHostError> {
        self.refresh_with_form_port(width, widgets, kanban_port, None)
    }

    pub fn refresh_with_form_port(
        &mut self,
        width: u32,
        widgets: Vec<ApprovedWidget>,
        kanban_port: Option<KanbanPortHandle>,
        form_port: Option<FormPortHandle>,
    ) -> Result<(), ApprovedHostError> {
        let candidate = Self {
            page_id: self.page_id.clone(),
            width,
            widgets,
            kanban_port,
            form_port,
        };
        candidate.validate_standalone()?;
        *self = candidate;
        Ok(())
    }

    pub fn applies_to(&self, page: &WorkspacePageView) -> bool {
        self.page_id == page.id
    }

    pub fn widget(&self, id: &str) -> Option<&ApprovedWidget> {
        self.widgets.iter().find(|widget| widget.id() == id)
    }

    pub fn ids(&self) -> Vec<&str> {
        self.widgets.iter().map(ApprovedWidget::id).collect()
    }

    pub fn validate(&self, page: &WorkspacePageView) -> Result<(), ApprovedHostError> {
        self.validate_with(Some(page), None, None)
    }

    pub fn validate_standalone(&self) -> Result<(), ApprovedHostError> {
        self.validate_with(None, None, None)
    }

    fn validate_with(
        &self,
        page: Option<&WorkspacePageView>,
        chart_grant: Option<&ChartGrant>,
        chart_now: Option<i64>,
    ) -> Result<(), ApprovedHostError> {
        if self.widgets.len() > MAX_WIDGETS {
            return Err(ApprovedHostError::TooLarge("approved widgets".to_owned()));
        }
        if let Some(page) = page {
            let bound = self
                .widgets
                .iter()
                .filter(|widget| {
                    matches!(widget, ApprovedWidget::Form { .. })
                        && matches!(
                            find_node(page, widget.id()),
                            Some(WorkspaceNodeView::Form { .. })
                        )
                })
                .count();
            let combined = page
                .nodes
                .len()
                .saturating_add(self.widgets.len())
                .saturating_sub(bound);
            if combined > MAX_WIDGETS {
                return Err(ApprovedHostError::TooLarge("page widgets".to_owned()));
            }
        }
        approved_id(&self.page_id)?;
        let node_ids: BTreeSet<&str> = page
            .map(|page| page.nodes.iter().map(WorkspaceNodeView::id).collect())
            .unwrap_or_default();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for widget in &self.widgets {
            approved_id(widget.id())?;
            if node_ids.contains(widget.id()) {
                let bound = matches!(widget, ApprovedWidget::Form { .. })
                    && page.is_some_and(|page| {
                        matches!(
                            find_node(page, widget.id()),
                            Some(WorkspaceNodeView::Form { .. })
                        )
                    });
                if !bound {
                    return Err(ApprovedHostError::CollidesWithNode(widget.id().to_owned()));
                }
            }
            if !seen.insert(widget.id()) {
                return Err(ApprovedHostError::Duplicate(widget.id().to_owned()));
            }
        }
        let widget_ids: BTreeSet<&str> = self.widgets.iter().map(ApprovedWidget::id).collect();
        validate_inner_ids(&self.widgets, &widget_ids, &node_ids, chart_grant, chart_now)
    }
}

fn widget_inner_ids(widget: &ApprovedWidget) -> Vec<&str> {
    match widget {
        ApprovedWidget::Table { dom_id, .. } => vec![dom_id.as_str()],
        ApprovedWidget::Kanban { dom_id, board, .. } => {
            vec![dom_id.as_str(), board.id.as_str()]
        }
        ApprovedWidget::Form { dom_id, .. } => vec![dom_id.as_str()],
        ApprovedWidget::Chart {
            state: ChartState::Ready(chart),
            ..
        } => vec![chart.id.as_str()],
        _ => vec![],
    }
}

fn validate_inner_ids(
    widgets: &[ApprovedWidget],
    widget_ids: &BTreeSet<&str>,
    node_ids: &BTreeSet<&str>,
    chart_grant: Option<&ChartGrant>,
    chart_now: Option<i64>,
) -> Result<(), ApprovedHostError> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for widget in widgets {
        if let ApprovedWidget::Chart {
            state: ChartState::Ready(chart),
            ..
        } = widget
        {
            narrowed_chart(chart, chart_grant, chart_now)?;
        }
        if let ApprovedWidget::Calendar {
            events,
            zone,
            anchor,
            ..
        } = widget
        {
            let visible: Vec<CalendarEvent> =
                events.iter().filter(|event| event.visible).cloned().collect();
            validate_events(&visible)
                .map_err(|error| ApprovedHostError::BadCalendar(error.to_string()))?;
            zone.validate()
                .map_err(|error| ApprovedHostError::BadCalendar(error.to_string()))?;
            if !anchor.is_valid() {
                let message = match Date::new(anchor.year, anchor.month, anchor.day) {
                    Ok(_) => "invalid anchor date".to_owned(),
                    Err(error) => error.to_string(),
                };
                return Err(ApprovedHostError::BadCalendar(message));
            }
        }
        if let ApprovedWidget::Form {
            dom_id,
            title,
            fields,
            values,
            seed,
            ..
        } = widget
        {
            if !dom_id_ok(dom_id) {
                return Err(ApprovedHostError::BadForm("invalid form dom id".to_owned()));
            }
            if !form_title_ok(title) {
                return Err(ApprovedHostError::BadForm("invalid form title".to_owned()));
            }
            if let Some(error) =
                FormState::new(fields.clone(), values.clone(), seed.clone()).schema_error()
            {
                return Err(ApprovedHostError::BadForm(error.to_string()));
            }
        }
        if let ApprovedWidget::Table {
            title,
            columns,
            rows,
            grant,
            page_size,
            ..
        } = widget
        {
            if !title_ok(title) {
                return Err(ApprovedHostError::BadTable("invalid table title".to_owned()));
            }
            TableState::new(
                columns.clone(),
                rows.clone(),
                grant.clone(),
                usize::try_from(*page_size).unwrap_or(usize::MAX),
            )
            .map_err(|error| ApprovedHostError::BadTable(error.to_string()))?;
        }
        if let ApprovedWidget::Kanban {
            board,
            can_move,
            permissions,
            required_permission,
            ..
        } = widget
        {
            for inner in widget_inner_ids(widget) {
                approved_id(inner)?;
            }
            if let Some(error) = KanbanState::new(
                board.clone(),
                *can_move,
                permissions.clone(),
                required_permission.clone(),
                0,
            )
            .schema()
            {
                return Err(ApprovedHostError::BadKanban(error.to_string()));
            }
        }
        for inner in widget_inner_ids(widget) {
            approved_id(inner)?;
            if node_ids.contains(inner) {
                return Err(ApprovedHostError::CollidesWithNode(inner.to_owned()));
            }
            if widget_ids.contains(inner) || !seen.insert(inner) {
                return Err(ApprovedHostError::Duplicate(inner.to_owned()));
            }
        }
    }
    Ok(())
}

fn validate_widget_with(
    widget: &ApprovedWidget,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Result<(), ApprovedHostError> {
    approved_id(widget.id())?;
    let widget_ids: BTreeSet<&str> = BTreeSet::from([widget.id()]);
    let node_ids: BTreeSet<&str> = BTreeSet::new();
    validate_inner_ids(
        std::slice::from_ref(widget),
        &widget_ids,
        &node_ids,
        grant,
        now_ms,
    )
}

fn validate_widget(widget: &ApprovedWidget) -> Result<(), ApprovedHostError> {
    validate_widget_with(widget, None, None)
}

fn validate_widget_for(
    widget: &ApprovedWidget,
    grant: &ChartGrant,
    now_ms: i64,
) -> Result<(), ApprovedHostError> {
    validate_widget_with(widget, Some(grant), Some(now_ms))
}

fn kept_widgets(
    host: &ApprovedWidgetHost,
    page: Option<&WorkspacePageView>,
) -> Option<Vec<bool>> {
    if host.widgets.len() > MAX_WIDGETS || approved_id(&host.page_id).is_err() {
        return None;
    }
    if let Some(page) = page {
        let bound = host
            .widgets
            .iter()
            .filter(|widget| {
                matches!(widget, ApprovedWidget::Form { .. })
                    && matches!(
                        find_node(page, widget.id()),
                        Some(WorkspaceNodeView::Form { .. })
                    )
            })
            .count();
        let combined = page
            .nodes
            .len()
            .saturating_add(host.widgets.len())
            .saturating_sub(bound);
        if combined > MAX_WIDGETS {
            return None;
        }
    }
    let node_ids: BTreeSet<&str> = page
        .map(|page| page.nodes.iter().map(WorkspaceNodeView::id).collect())
        .unwrap_or_default();
    let widget_ids: BTreeSet<&str> = host.widgets.iter().map(ApprovedWidget::id).collect();
    let mut seen_ids: BTreeSet<&str> = BTreeSet::new();
    let mut seen_inner: BTreeSet<&str> = BTreeSet::new();
    let mut keep = Vec::with_capacity(host.widgets.len());
    for widget in &host.widgets {
        let id = widget.id();
        if approved_id(id).is_err() {
            keep.push(false);
            continue;
        }
        if !seen_ids.insert(id) || seen_inner.contains(id) {
            return None;
        }
        if node_ids.contains(id) {
            let bound = matches!(widget, ApprovedWidget::Form { .. })
                && page.is_some_and(|page| {
                    matches!(
                        find_node(page, id),
                        Some(WorkspaceNodeView::Form { .. })
                    )
                });
            if !bound {
                return None;
            }
        }
        let inners = widget_inner_ids(widget);
        if inners.iter().any(|inner| approved_id(*inner).is_err()) {
            keep.push(false);
            continue;
        }
        let mut fresh_inner: BTreeSet<&str> = BTreeSet::new();
        if inners.iter().any(|inner| {
            node_ids.contains(*inner)
                || widget_ids.contains(*inner)
                || seen_inner.contains(*inner)
                || !fresh_inner.insert(*inner)
        }) {
            return None;
        }
        seen_inner.extend(inners);
        keep.push(true);
    }
    Some(keep)
}

fn widget_stamp(widget: &ApprovedWidget) -> String {
    match widget {
        ApprovedWidget::Calendar {
            id,
            events,
            zone,
            anchor,
            view,
            reschedule_grant,
            ..
        } => format!("calendar:{id}:{events:?}:{zone:?}:{anchor:?}:{view:?}:{reschedule_grant:?}"),
        ApprovedWidget::Chart { id, state } => format!("chart:{id}:{state:?}"),
        ApprovedWidget::Table {
            id,
            dom_id,
            title,
            columns,
            rows,
            grant,
            page_size,
            ..
        } => format!("table:{id}:{dom_id}:{title}:{columns:?}:{rows:?}:{grant:?}:{page_size}"),
        ApprovedWidget::Kanban {
            id,
            dom_id,
            board,
            can_move,
            permissions,
            required_permission,
        } => format!(
            "kanban:{id}:{dom_id}:{board:?}:{can_move}:{permissions:?}:{required_permission:?}"
        ),
        ApprovedWidget::Form {
            id,
            dom_id,
            title,
            fields,
            values,
            seed,
            presentation,
            grant,
            ..
        } => format!(
            "form:{id}:{dom_id}:{title}:{fields:?}:{values:?}:{seed}:{presentation:?}:{grant:?}"
        ),
    }
}

fn form_key(widget: &ApprovedWidget) -> Option<String> {
    let ApprovedWidget::Form {
        id,
        dom_id,
        title,
        seed,
        presentation,
        grant,
        ..
    } = widget else {
        return None;
    };
    Some(format!(
        "form:{id}:{dom_id}:{title}:{seed}:{presentation:?}:{grant:?}"
    ))
}

pub(crate) fn host_stamp(host: &ApprovedWidgetHost) -> String {
    let widgets: Vec<String> = host.widgets.iter().map(widget_stamp).collect();
    format!(
        "{}:{}:{}:{}:{}",
        host.page_id,
        host.width,
        host.kanban_port.is_some(),
        host.form_port.is_some(),
        widgets.join("|")
    )
}

fn calendar_permitted(
    grant: Option<&TableGrant>,
    events: &[CalendarEvent],
    now_ms: i64,
    has_handler: bool,
) -> bool {
    has_handler
        && grant
            .is_some_and(|grant| grant.is_live(now_ms) && grant.has(CALENDAR_RESCHEDULE_PERMISSION))
        && events.iter().any(|event| can_reschedule(event, true))
}

fn calendar_effective_permitted(
    grant: Option<&TableGrant>,
    events: &[CalendarEvent],
    now_ms: i64,
    has_handler: bool,
    ctx: &WorkspaceRenderContext,
) -> bool {
    calendar_permitted(grant, events, now_ms, has_handler)
        && permission_held(ctx, Some(CALENDAR_RESCHEDULE_PERMISSION))
}

fn kanban_effective_can_move(
    can_move: bool,
    permissions: &[String],
    required_permission: Option<&str>,
    has_port: bool,
) -> bool {
    can_move
        && has_port
        && required_permission
            .is_none_or(|required| permissions.iter().any(|held| held == required))
}

fn kanban_scoped_permissions(
    ctx: &WorkspaceRenderContext,
    permissions: &[String],
) -> Option<Vec<String>> {
    if permissions.iter().any(|permission| !ctx.has_permission(permission)) {
        return None;
    }
    Some(
        permissions
            .iter()
            .filter(|permission| ctx.has_permission(permission))
            .cloned()
            .collect(),
    )
}

fn kanban_move_allowed(
    cap: &WorkspaceRenderContext,
    required_permission: Option<&str>,
    now_ms: i64,
) -> bool {
    cap.is_live(now_ms) && permission_held(cap, required_permission)
}

fn calendar_reschedule_allowed(
    cap: &WorkspaceRenderContext,
    grant: Option<&TableGrant>,
    now_ms: i64,
) -> bool {
    cap.is_live(now_ms)
        && grant.is_some_and(|grant| {
            grant.is_live(now_ms) && grant.has(CALENDAR_RESCHEDULE_PERMISSION)
        })
        && permission_held(cap, Some(CALENDAR_RESCHEDULE_PERMISSION))
}

fn approved_id(id: &str) -> Result<(), ApprovedHostError> {
    if id.is_empty() {
        return Err(ApprovedHostError::EmptyId);
    }
    if id.trim() != id || id.chars().count() > MAX_ID_CHARS || id.chars().any(char::is_control) {
        return Err(ApprovedHostError::BadId(id.to_owned()));
    }
    Ok(())
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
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
                let high = hex_value(bytes[index + 1])?;
                let low = hex_value(bytes[index + 2])?;
                decoded.push(high * 16 + low);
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

fn node_content_ok(node: &WorkspaceNodeView) -> bool {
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
        WorkspaceNodeView::FieldList {
            label,
            max_items,
            values,
            ..
        } => {
            label_ok(label)
                && max_items
                    .is_none_or(|items| (1..=MAX_FIELD_LIST_ITEMS).contains(&items))
                && values.len() <= MAX_VALUES
                && values.iter().all(value_ok)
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
                && field_ids
                    .iter()
                    .all(|field_id| approved_id(field_id).is_ok())
                && field_ids.iter().all(|field_id| field_id != id)
                && {
                    let mut seen = BTreeSet::new();
                    field_ids
                        .iter()
                        .all(|field_id| seen.insert(field_id.as_str()))
                }
        }
    }
}

fn validate_page(page: &WorkspacePageView) -> Result<(), ApprovedHostError> {
    approved_id(&page.id)?;
    if page.nodes.len() > MAX_NODES {
        return Err(ApprovedHostError::TooLarge("page nodes".to_owned()));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for node in &page.nodes {
        approved_id(node.id())?;
        if let WorkspaceNodeView::FieldList { values, .. } = node {
            if values.len() > MAX_VALUES {
                return Err(ApprovedHostError::TooLarge("field list values".to_owned()));
            }
        }
        if !seen.insert(node.id()) {
            return Err(ApprovedHostError::Duplicate(node.id().to_owned()));
        }
    }
    let field_value_ids: BTreeSet<&str> = page
        .nodes
        .iter()
        .filter_map(|node| match node {
            WorkspaceNodeView::FieldValue { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    let mut claimed_field_ids: BTreeSet<&str> = BTreeSet::new();
    for node in &page.nodes {
        let WorkspaceNodeView::Form { id, field_ids, .. } = node else {
            continue;
        };
        if field_ids.is_empty() || field_ids.len() > MAX_FORM_FIELDS {
            return Err(ApprovedHostError::BadForm(
                "invalid projected workspace form".to_owned(),
            ));
        }
        let mut seen_field_ids: BTreeSet<&str> = BTreeSet::new();
        for field_id in field_ids {
            approved_id(field_id)?;
            if field_id == id
                || !field_value_ids.contains(field_id.as_str())
                || !seen_field_ids.insert(field_id.as_str())
                || !claimed_field_ids.insert(field_id.as_str())
            {
                return Err(ApprovedHostError::BadForm(
                    "invalid projected workspace form".to_owned(),
                ));
            }
        }
    }
    if !title_ok(&page.title) || !route_ok(&page.route) {
        return Err(ApprovedHostError::BadPublished(
            "invalid projected workspace page".to_owned(),
        ));
    }
    if page.nodes.iter().any(|node| !node_content_ok(node)) {
        return Err(ApprovedHostError::BadPublished(
            "invalid projected workspace node".to_owned(),
        ));
    }
    Ok(())
}

fn validate_document(document: &WorkspaceDocumentView) -> Result<(), ApprovedHostError> {
    approved_id(&document.id)?;
    if document.pages.len() > MAX_PAGES {
        return Err(ApprovedHostError::TooLarge("document pages".to_owned()));
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for page in &document.pages {
        validate_page(page)?;
        if !seen.insert(page.id.as_str()) {
            return Err(ApprovedHostError::Duplicate(page.id.clone()));
        }
    }
    if document.version < 1 || !title_ok(&document.title) {
        return Err(ApprovedHostError::BadPublished(
            "invalid projected workspace document".to_owned(),
        ));
    }
    Ok(())
}

pub fn published_document(
    workspace: &PublishedWorkspace,
) -> Result<(WorkspaceDocumentView, i64, String), ApprovedHostError> {
    if workspace.menu_version < 1 {
        return Err(ApprovedHostError::BadPublished(
            "invalid published workspace envelope".to_owned(),
        ));
    }
    approved_id(&workspace.page_id)?;
    validate_document(&workspace.document)?;
    if !workspace
        .document
        .pages
        .iter()
        .any(|page| page.id == workspace.page_id)
    {
        return Err(ApprovedHostError::BadPublished(
            "published workspace page not found".to_owned(),
        ));
    }
    Ok((
        workspace.document.clone(),
        workspace.menu_version,
        workspace.page_id.clone(),
    ))
}

fn approved_span(widget: &ApprovedWidget, cols: u32) -> (u32, u32) {
    let cols = cols.max(1);
    match widget {
        ApprovedWidget::Calendar { .. }
        | ApprovedWidget::Table { .. }
        | ApprovedWidget::Kanban { .. }
        | ApprovedWidget::Form { .. } => (cols, 3),
        ApprovedWidget::Chart { .. } => ((cols / 2).max(1), 2),
    }
}

pub fn approved_grid_widget(widget: &ApprovedWidget, order: u32, cols: u32) -> GridWidget {
    let (col_span, row_span) = approved_span(widget, cols);
    GridWidget::spanned(widget.id().to_owned(), col_span, row_span, order)
        .interactive(!matches!(widget, ApprovedWidget::Chart { .. }))
}

fn page_stamp(page: &WorkspacePageView) -> String {
    format!("{}:{}:{}:{:?}", page.id, page.title, page.route, page.nodes)
}

#[derive(Clone, PartialEq)]
struct BoundCapture {
    ctx: WorkspaceRenderContext,
    page: String,
    widget: String,
}

fn bound_capture(
    ctx: &WorkspaceRenderContext,
    page: &str,
    widget: &str,
) -> BoundCapture {
    BoundCapture {
        ctx: ctx.clone(),
        page: page.to_owned(),
        widget: widget.to_owned(),
    }
}

fn bound_open(
    cap: &BoundCapture,
    ctx: &WorkspaceRenderContext,
    page: &str,
    widget: &str,
    now: Option<i64>,
) -> bool {
    cap.widget != widget
        || (cap.page == page && fresh(ctx, &cap.ctx) && live_now(ctx, now).is_some())
}

fn bound_form_ids<'a>(
    page: &'a WorkspacePageView,
    host: &'a ApprovedWidgetHost,
) -> BTreeSet<&'a str> {
    let form_node_ids: BTreeSet<&str> = page
        .nodes
        .iter()
        .filter_map(|node| match node {
            WorkspaceNodeView::Form { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect();
    host.widgets
        .iter()
        .filter(|widget| {
            matches!(widget, ApprovedWidget::Form { .. }) && form_node_ids.contains(widget.id())
        })
        .map(ApprovedWidget::id)
        .collect()
}

fn bound_form<'a>(
    page: &WorkspacePageView,
    host: Option<&'a ApprovedWidgetHost>,
    node: &WorkspaceNodeView,
) -> Option<&'a ApprovedWidget> {
    let WorkspaceNodeView::Form { id, .. } = node else {
        return None;
    };
    let host = host?;
    if !host.applies_to(page) {
        return None;
    }
    host.widgets.iter().find(
        |widget| matches!(widget, ApprovedWidget::Form { id: widget_id, .. } if widget_id == id),
    )
}

pub fn page_widgets_with_approved(
    page: &WorkspacePageView,
    host: Option<&ApprovedWidgetHost>,
    cols: u32,
) -> Vec<GridWidget> {
    let mut widgets = page_widgets(page, cols);
    if let Some(host) = host {
        let bound = bound_form_ids(page, host);
        for widget in &mut widgets {
            if bound.contains(widget.id.as_str()) {
                widget.col_span = cols.max(1);
                widget.row_span = 3;
                widget.interactive = true;
            }
        }
        let offset = u32::try_from(widgets.len()).unwrap_or(u32::MAX);
        widgets.extend(
            host.widgets
                .iter()
                .enumerate()
                .filter(|(_, widget)| !bound.contains(widget.id()))
                .map(|(index, widget)| {
                    let step = u32::try_from(index).unwrap_or(u32::MAX);
                    approved_grid_widget(widget, offset.saturating_add(step), cols)
                }),
        );
    }
    widgets
}

fn calendar_selected(widget: &str, event_id: String) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::CalendarSelected {
        widget: widget.to_owned(),
        event_id,
    }
}

fn calendar_reschedule(widget: &str, request: RescheduleRequest) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::CalendarReschedule {
        widget: widget.to_owned(),
        request,
    }
}

fn chart_retry(widget: &str) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::ChartRetry {
        widget: widget.to_owned(),
    }
}

fn table_export(widget: &str, csv: String) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::TableExport {
        widget: widget.to_owned(),
        csv,
    }
}

fn table_row(widget: &str, row_id: String) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::TableRow {
        widget: widget.to_owned(),
        row_id,
    }
}

fn table_revoked(widget: &str, row_ids: Vec<String>) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::TableRevoked {
        widget: widget.to_owned(),
        row_ids,
    }
}

fn kanban_moved(widget: &str, transition: KanbanTransition) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::KanbanMoved {
        widget: widget.to_owned(),
        transition,
    }
}

fn form_submitted(widget: &str, submission: FormSubmission) -> ApprovedWidgetEvent {
    ApprovedWidgetEvent::FormSubmitted {
        widget: widget.to_owned(),
        submission,
    }
}

fn chart_retry_unit(widget: &str, _unit: ()) -> ApprovedWidgetEvent {
    chart_retry(widget)
}

fn mapped_event<T: 'static>(
    live: &Signal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    widget: &str,
    on_event: &Option<EventHandler<ApprovedWidgetEvent>>,
    make: fn(&str, T) -> ApprovedWidgetEvent,
) -> Option<EventHandler<T>> {
    on_event.as_ref().map(|handler| {
        let handler = handler.clone();
        let widget = widget.to_owned();
        let live = live.clone();
        let cap = cap.clone();
        EventHandler::new(move |value: T| {
            if still_live(&live, &cap) {
                handler.call(make(&widget, value));
            }
        })
    })
}

fn take_revoked(
    queue: &mut Vec<(WorkspaceRenderContext, ApprovedWidgetEvent)>,
    live: &WorkspaceRenderContext,
    now_ms: Option<i64>,
) -> Vec<ApprovedWidgetEvent> {
    queue
        .drain(..)
        .filter_map(|(cap, event)| context_open(live, &cap, now_ms).then_some(event))
        .collect()
}

fn deferred_table_revoked(
    live: &Signal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    widget: &str,
    queue: &Signal<Vec<(WorkspaceRenderContext, ApprovedWidgetEvent)>>,
    on_event: &Option<EventHandler<ApprovedWidgetEvent>>,
) -> Option<EventHandler<Vec<String>>> {
    on_event.as_ref().map(|_| {
        let live = live.clone();
        let cap = cap.clone();
        let widget = widget.to_owned();
        let mut queue = queue.clone();
        EventHandler::new(move |row_ids: Vec<String>| {
            if still_live(&live, &cap) {
                queue
                    .write()
                    .push((cap.clone(), table_revoked(&widget, row_ids)));
            }
        })
    })
}

fn mapped_calendar_reschedule(
    live: &Signal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    widget: &str,
    grant: &Option<TableGrant>,
    on_event: &Option<EventHandler<ApprovedWidgetEvent>>,
) -> Option<EventHandler<RescheduleRequest>> {
    on_event.as_ref().map(|handler| {
        let handler = handler.clone();
        let widget = widget.to_owned();
        let live = live.clone();
        let cap = cap.clone();
        let grant = grant.clone();
        EventHandler::new(move |request: RescheduleRequest| {
            if !still_live(&live, &cap) {
                return;
            }
            let Some(now_ms) = dynamic_now() else {
                return;
            };
            if calendar_reschedule_allowed(&cap, grant.as_ref(), now_ms) {
                handler.call(calendar_reschedule(&widget, request));
            }
        })
    })
}

fn guard_str(
    live: &Signal<WorkspaceRenderContext>,
    cap: &WorkspaceRenderContext,
    on: &Option<EventHandler<String>>,
) -> Option<EventHandler<String>> {
    on.as_ref().map(|handler| {
        let handler = handler.clone();
        let live = live.clone();
        let cap = cap.clone();
        EventHandler::new(move |value: String| {
            if still_live(&live, &cap) {
                handler.call(value);
            }
        })
    })
}

fn find_node<'a>(page: &'a WorkspacePageView, id: &str) -> Option<&'a WorkspaceNodeView> {
    page.nodes.iter().find(|node| node.id() == id)
}

#[component]
pub fn WorkspaceNode(node: WorkspaceNodeView, on_action: Option<EventHandler<String>>) -> Element {
    if approved_id(node.id()).is_err() || !node_content_ok(&node) {
        return unavailable("invalid workspace node");
    }
    match node {
        WorkspaceNodeView::Section { label, text, .. } => rsx! {
            div { class: "workspace-node workspace-node-section",
                if let Some(heading) = label.as_deref() {
                    h3 { class: "workspace-node-label", "{heading}" }
                }
                if let Some(body) = text.as_deref() {
                    p { "{body}" }
                }
            }
        },
        WorkspaceNodeView::Text { label, text, .. } => rsx! {
            div { class: "workspace-node workspace-node-text",
                if let Some(heading) = label.as_deref() {
                    h3 { class: "workspace-node-label", "{heading}" }
                }
                p { "{text}" }
            }
        },
        WorkspaceNodeView::FieldValue {
            label,
            value,
            show_empty,
            ..
        } => {
            let body = value.as_ref().map(FieldValueView::display);
            rsx! {
                div { class: "workspace-node workspace-node-field-value",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    if let Some(text) = body.as_deref() {
                        p { "{text}" }
                    }
                    if body.is_none() && show_empty {
                        p { class: "fx-muted", "—" }
                    }
                }
            }
        }
        WorkspaceNodeView::FieldList {
            label,
            max_items,
            values,
            ..
        } => {
            let lines: Vec<String> = limited_values(&values, max_items)
                .iter()
                .map(FieldValueView::display)
                .collect();
            rsx! {
                div { class: "workspace-node workspace-node-field-list",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    if lines.is_empty() {
                        p { class: "fx-muted", "—" }
                    }
                    if !lines.is_empty() {
                        ul { class: "workspace-node-list",
                            for line in &lines {
                                li { "{line}" }
                            }
                        }
                    }
                }
            }
        }
        WorkspaceNodeView::Link {
            id,
            label,
            url,
            new_tab,
            ..
        } => {
            let scoped = id.clone();
            let action = on_action.clone();
            if safe_href(&url) {
                if new_tab {
                    rsx! {
                        div { class: "workspace-node workspace-node-link",
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{url}",
                                target: "_blank",
                                rel: "noopener noreferrer",
                                onclick: move |_| {
                                    if let Some(handler) = action.as_ref() {
                                        handler.call(scoped.clone());
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                } else {
                    rsx! {
                        div { class: "workspace-node workspace-node-link",
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{url}",
                                onclick: move |_| {
                                    if let Some(handler) = action.as_ref() {
                                        handler.call(scoped.clone());
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                }
            } else {
                rsx! {
                    div { class: "workspace-node workspace-node-link",
                        span { class: "fx-muted", "{label}" }
                    }
                }
            }
        }
        WorkspaceNodeView::Form { label, .. } => rsx! {
            div { class: "workspace-node workspace-node-form",
                if let Some(heading) = label.as_deref() {
                    h3 { class: "workspace-node-label", "{heading}" }
                }
            }
        },
        WorkspaceNodeView::Status {
            label,
            true_label,
            false_label,
            value,
            ..
        } => {
            let text = status_text(value, true_label.as_deref(), false_label.as_deref());
            rsx! {
                div { class: "workspace-node workspace-node-status",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    p {
                        span { class: "workspace-node-status-value", "{text}" }
                    }
                }
            }
        }
    }
}

#[component]
pub fn ApprovedWidgetView(
    widget: ApprovedWidget,
    width: u32,
    ctx: Option<WorkspaceRenderContext>,
    kanban_port: Option<KanbanPortHandle>,
    form_port: Option<FormPortHandle>,
    on_event: Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let Some(eff) = ctx else {
        return unavailable("Authorized render context required");
    };
    let mut live = use_signal(|| eff.clone());
    if *live.peek() != eff {
        *live.write() = eff.clone();
    }
    let mut live_sync = use_signal_sync(|| eff.clone());
    if *live_sync.peek() != eff {
        *live_sync.write() = eff.clone();
    }
    let mut pending_revoked =
        use_signal(Vec::<(WorkspaceRenderContext, ApprovedWidgetEvent)>::new);
    let mut delivered = use_signal(|| on_event.clone());
    *delivered.write() = on_event.clone();
    let effect_live = live.clone();
    use_effect(move || {
        let queued = pending_revoked.read().len();
        if queued == 0 {
            return;
        }
        let live_now = (*effect_live.peek()).clone();
        let pending = take_revoked(
            &mut *pending_revoked.write(),
            &live_now,
            dynamic_now(),
        );
        let handler = delivered.read().clone();
        if let Some(handler) = handler {
            for event in pending {
                handler.call(event);
            }
        }
    });
    if !eff.valid() {
        return unavailable("Invalid render context");
    }
    let Some(now) = live_now(&eff, dynamic_now()) else {
        return unavailable("Render context expired");
    };
    let grant = chart_grant(&eff);
    if validate_widget_for(&widget, &grant, now).is_err() {
        return unavailable("Widget is not available");
    }
    match widget {
        ApprovedWidget::Calendar {
            id,
            events,
            zone,
            anchor,
            view,
            reschedule_grant,
            now_ms: _frozen_now_ms,
        } => {
            let select = mapped_event(&live, &eff, &id, &on_event, calendar_selected);
            let visible: Vec<CalendarEvent> = events
                .into_iter()
                .filter(|event| event.visible)
                .collect();
            let permitted = calendar_effective_permitted(
                reschedule_grant.as_ref(),
                &visible,
                now,
                on_event.is_some(),
                &eff,
            );
            let nudge = if permitted {
                mapped_calendar_reschedule(&live, &eff, &id, &reschedule_grant, &on_event)
            } else {
                None
            };
            rsx! {
                div { class: "workspace-approved-widget workspace-approved-widget-calendar",
                    WorkspaceCalendar {
                        events: visible,
                        zone: zone,
                        anchor: anchor,
                        view: view,
                        width: width,
                        can_reschedule: permitted,
                        on_nudge: nudge,
                        on_select: select,
                    }
                }
            }
        }
        ApprovedWidget::Chart { id, state } => {
            let retry = mapped_event(&live, &eff, &id, &on_event, chart_retry_unit);
            let state = match state {
                ChartState::Ready(chart) => match narrowed_chart(&chart, Some(&grant), Some(now)) {
                    Ok(Some(allowed)) => ChartState::Ready(allowed),
                    Ok(None) => return unavailable("Chart is not authorized for this context"),
                    Err(_) => return unavailable("Widget is not available"),
                },
                state => state,
            };
            rsx! {
                div { class: "workspace-approved-widget workspace-approved-widget-chart",
                    WorkspaceChartView {
                        state: state,
                        on_retry: retry,
                        grant: Some(grant),
                        now_ms: Some(now),
                    }
                }
            }
        }
        ApprovedWidget::Table {
            id,
            dom_id,
            title,
            columns,
            rows,
            grant,
            page_size,
            now_ms: _frozen_now_ms,
        } => {
            let Some(grant) = table_grant(&eff, grant) else {
                return unavailable("Table is not authorized for this context");
            };
            if !table_open(&eff, &columns, &rows, &grant, page_size, now) {
                return unavailable("Table is not authorized for this context");
            }
            let export = mapped_event(&live, &eff, &id, &on_event, table_export);
            let row = mapped_event(&live, &eff, &id, &on_event, table_row);
            let revoked =
                deferred_table_revoked(&live, &eff, &id, &pending_revoked, &on_event);
            rsx! {
                div { class: "workspace-approved-widget workspace-approved-widget-table",
                    WorkspaceTable {
                        dom_id: dom_id,
                        title: title,
                        columns: columns,
                        rows: rows,
                        grant: grant,
                        width: width,
                        page_size: page_size,
                        now_ms: now,
                        on_export: export,
                        on_row: row,
                        on_revoked: revoked,
                    }
                }
            }
        }
        ApprovedWidget::Kanban {
            id,
            dom_id,
            board,
            can_move,
            permissions,
            required_permission,
        } => {
            let Some(scoped_permissions) = kanban_scoped_permissions(&eff, &permissions) else {
                return unavailable("Kanban is not authorized for this context");
            };
            let change = mapped_event(&live, &eff, &id, &on_event, kanban_moved);
            let effective_can_move = kanban_effective_can_move(
                can_move,
                eff.permissions(),
                required_permission.as_deref(),
                kanban_port.is_some(),
            );
            let port = if effective_can_move {
                kanban_port.map(|port| {
                    guarded_kanban_port(port, &live_sync, &eff, required_permission.clone())
                })
            } else {
                None
            };
            rsx! {
                div { class: "workspace-approved-widget workspace-approved-widget-kanban",
                    WorkspaceKanban {
                        dom_id: dom_id,
                        board: board,
                        width: width,
                        can_move: effective_can_move,
                        permissions: scoped_permissions,
                        required_permission: required_permission,
                        port: port,
                        on_change: change,
                    }
                }
            }
        }
        ApprovedWidget::Form {
            id,
            dom_id,
            title,
            fields,
            values,
            seed,
            presentation,
            grant,
            now_ms: _frozen_now_ms,
        } => {
            if !form_authorized(&eff, &fields, &values, &seed, &dom_id, &title, &grant, now) {
                return unavailable("Form is not authorized for this context");
            }
            let can_submit = form_can_submit(
                &eff,
                &fields,
                &values,
                &seed,
                &dom_id,
                &title,
                &grant,
                now,
                on_event.is_some(),
                form_port.is_some(),
            );
            let submit = if can_submit {
                mapped_event(&live, &eff, &id, &on_event, form_submitted)
            } else {
                None
            };
            let port = if can_submit {
                form_port.map(|port| guarded_form_port(port, &live_sync, &eff, grant.clone(), &id))
            } else {
                None
            };
            rsx! {
                div { class: "workspace-approved-widget workspace-approved-widget-form",
                    WorkspaceForm {
                        dom_id: dom_id,
                        title: title,
                        fields: fields,
                        values: values,
                        seed: seed,
                        presentation: presentation,
                        port: port,
                        on_submit: submit,
                        on_close: None,
                    }
                }
            }
        }
    }
}

#[component]
pub fn ApprovedWidgetHostView(
    host: ApprovedWidgetHost,
    ctx: Option<WorkspaceRenderContext>,
    on_event: Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let Some(eff) = ctx else {
        return unavailable("Authorized render context required");
    };
    if !eff.valid() {
        return unavailable("Invalid render context");
    }
    if live_now(&eff, dynamic_now()).is_none() {
        return unavailable("Render context expired");
    }
    let Some(keep) = kept_widgets(&host, None) else {
        return unavailable("Widget is not available");
    };
    let width = host.width;
    let page_id = host.page_id.clone();
    let port = host.kanban_port.clone();
    let form_port = host.form_port.clone();
    let stamp = host_stamp(&host);
    rsx! {
        div { class: "workspace-approved-host",
            for (index, widget) in host.widgets.iter().enumerate() {
                {
                    let key = format!(
                        "{}:{}",
                        eff.key(&page_id, widget.id()),
                        form_key(widget).unwrap_or_else(|| stamp.clone())
                    );
                    if keep[index] {
                        rsx! {
                            ApprovedWidgetView {
                                key: "{key}",
                                widget: widget.clone(),
                                width: width,
                                ctx: Some(eff.clone()),
                                kanban_port: port.clone(),
                                form_port: form_port.clone(),
                                on_event: on_event.clone(),
                            }
                        }
                    } else {
                        rsx! {
                            div { key: "{key}",
                                { unavailable("Widget is not available") }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn move_buttons(
    id: &str,
    position: usize,
    total: usize,
    on_move: &Option<EventHandler<String>>,
) -> Element {
    if on_move.is_none() {
        return rsx! {};
    }
    let earlier_label = format!("Move {id} earlier");
    let later_label = format!("Move {id} later");
    let earlier = on_move.clone();
    let later = on_move.clone();
    let early_id = id.to_owned();
    let late_id = id.to_owned();
    rsx! {
        button {
            class: "fx-btn fx-btn-ghost",
            r#type: "button",
            aria_label: "{earlier_label}",
            disabled: position == 0,
            onclick: move |_| {
                if let Some(handler) = earlier.as_ref() {
                    handler.call(format!("{early_id}:earlier"));
                }
            },
            "Earlier"
        }
        button {
            class: "fx-btn fx-btn-ghost",
            r#type: "button",
            aria_label: "{later_label}",
            disabled: position + 1 >= total,
            onclick: move |_| {
                if let Some(handler) = later.as_ref() {
                    handler.call(format!("{late_id}:later"));
                }
            },
            "Later"
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn tile(
    node: &WorkspaceNodeView,
    page_id: &str,
    ctx: &WorkspaceRenderContext,
    live: &Signal<WorkspaceRenderContext>,
    style: &str,
    position: usize,
    total: usize,
    on_move: &Option<EventHandler<String>>,
    on_action: &Option<EventHandler<String>>,
) -> Element {
    let id = node.id().to_owned();
    let key = ctx.key(page_id, &id);
    let action = guard_str(live, ctx, on_action);
    let mv = guard_str(live, ctx, on_move);
    rsx! {
        div { key: "{key}", class: "workspace-grid-tile workspace-node-tile", style: "{style}",
            WorkspaceNode { node: node.clone(), on_action: action }
            { move_buttons(&id, position, total, &mv) }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn approved_tile(
    widget: &ApprovedWidget,
    page_id: &str,
    stamp: &str,
    ctx: &WorkspaceRenderContext,
    live: &Signal<WorkspaceRenderContext>,
    width: u32,
    kanban_port: &Option<KanbanPortHandle>,
    form_port: &Option<FormPortHandle>,
    style: &str,
    position: usize,
    total: usize,
    on_move: &Option<EventHandler<String>>,
    on_event: &Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let id = widget.id().to_owned();
    let key = format!(
        "{}:{width}:{stamp}:{}",
        ctx.key(page_id, &id),
        form_key(widget).unwrap_or_else(|| widget_stamp(widget))
    );
    let mv = guard_str(live, ctx, on_move);
    rsx! {
        div { key: "{key}", class: "workspace-grid-tile workspace-approved-tile", style: "{style}",
            ApprovedWidgetView {
                widget: widget.clone(),
                width: width,
                ctx: Some(ctx.clone()),
                kanban_port: kanban_port.clone(),
                form_port: form_port.clone(),
                on_event: on_event.clone(),
            }
            { move_buttons(&id, position, total, &mv) }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn placed_tile(
    page: &WorkspacePageView,
    host: Option<&ApprovedWidgetHost>,
    ctx: &WorkspaceRenderContext,
    live: &Signal<WorkspaceRenderContext>,
    id: &str,
    style: &str,
    position: usize,
    total: usize,
    on_move: &Option<EventHandler<String>>,
    on_action: &Option<EventHandler<String>>,
    on_event: &Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    if let Some(node) = find_node(page, id) {
        if let Some(widget) = bound_form(page, host, node) {
            let host = host.expect("bound form requires a host");
            return approved_tile(
                widget,
                &page.id,
                &page_stamp(page),
                ctx,
                live,
                host.width,
                &host.kanban_port,
                &host.form_port,
                style,
                position,
                total,
                on_move,
                on_event,
            );
        }
        return tile(
            node, &page.id, ctx, live, style, position, total, on_move, on_action,
        );
    }
    if let Some(host) = host {
        if let Some(widget) = host.widget(id) {
            return approved_tile(
                widget,
                &page.id,
                &page_stamp(page),
                ctx,
                live,
                host.width,
                &host.kanban_port,
                &host.form_port,
                style,
                position,
                total,
                on_move,
                on_event,
            );
        }
    }
    rsx! {
        div {}
    }
}

fn dom_tiles(layout: &Layout) -> Vec<(String, String)> {
    let styles: BTreeMap<String, String> = layout
        .placed
        .iter()
        .map(|placed| {
            (
                placed.id.clone(),
                format!(
                    "grid-column:{} / span {};grid-row:{} / span {};",
                    placed.col.saturating_add(1),
                    placed.col_span,
                    placed.row.saturating_add(1),
                    placed.row_span
                ),
            )
        })
        .collect();
    keyboard_order(layout)
        .into_iter()
        .map(|id| {
            let style = styles
                .get(&id)
                .cloned()
                .unwrap_or_else(|| "grid-column:1 / -1;".to_owned());
            (id, style)
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn page_section(
    page: &WorkspacePageView,
    ctx: &WorkspaceRenderContext,
    live: &Signal<WorkspaceRenderContext>,
    cols: u32,
    max_rows: u32,
    widgets: &Option<ApprovedWidgetHost>,
    on_move: &Option<EventHandler<String>>,
    on_action: &Option<EventHandler<String>>,
    on_widget_event: &Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    if validate_page(page).is_err() {
        return unavailable("Invalid workspace page");
    }
    let host = widgets
        .as_ref()
        .filter(|host| host.applies_to(page))
        .and_then(|host| {
            kept_widgets(host, Some(page)).map(|keep| {
                let mut host = host.clone();
                host.widgets = host
                    .widgets
                    .into_iter()
                    .zip(keep)
                    .filter(|(_, keep)| *keep)
                    .map(|(widget, _)| widget)
                    .collect();
                host
            })
        });
    let grid_widgets = page_widgets_with_approved(page, host.as_ref(), cols);
    match compact_layout(&grid_widgets, cols, max_rows) {
        Err(_) => unavailable("Invalid workspace page"),
        Ok(layout) => {
            let title = page.title.clone();
            let tiles = dom_tiles(&layout);
            let total = tiles.len();
            let has_widgets = host.as_ref().is_some_and(|host| !host.widgets.is_empty());
            rsx! {
                section { class: "workspace-page", aria_label: "{title}",
                    h2 { class: "workspace-page-title", "{title}" }
                    if page.nodes.is_empty() && !has_widgets {
                        p { class: "fx-muted", "Nothing to show" }
                    }
                    if !page.nodes.is_empty() || has_widgets {
                        div {
                            class: "workspace-grid",
                            style: format!(
                                "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;"
                            ),
                            for (position, tile) in tiles.iter().enumerate() {
                                {
                                    placed_tile(
                                        page,
                                        host.as_ref(),
                                        ctx,
                                        live,
                                        &tile.0,
                                        &tile.1,
                                        position,
                                        total,
                                        on_move,
                                        on_action,
                                        on_widget_event,
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn WorkspacePageRenderer(
    page: WorkspacePageView,
    cols: u32,
    max_rows: u32,
    ctx: Option<WorkspaceRenderContext>,
    widgets: Option<ApprovedWidgetHost>,
    on_move: Option<EventHandler<String>>,
    on_action: Option<EventHandler<String>>,
    on_widget_event: Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let Some(eff) = ctx else {
        return unavailable("Authorized render context required");
    };
    let mut live = use_signal(|| eff.clone());
    let mut caps = use_signal(|| BTreeMap::<String, BoundCapture>::new());
    if *live.peek() != eff {
        *live.write() = eff.clone();
    }
    if !eff.valid() {
        return unavailable("Invalid render context");
    }
    if live_now(&eff, dynamic_now()).is_none() {
        return unavailable("Render context expired");
    }
    let bound_stamp = page_stamp(&page);
    let stamp_now = dynamic_now();
    let mut stale: BTreeSet<String> = BTreeSet::new();
    let mut bound_ids: BTreeSet<String> = BTreeSet::new();
    if let Some(host) = &widgets {
        let mut held = caps.write();
        for widget in &host.widgets {
            let id = widget.id();
            if !matches!(widget, ApprovedWidget::Form { .. }) {
                continue;
            }
            let bindable = host.applies_to(&page)
                && matches!(
                    find_node(&page, id),
                    Some(WorkspaceNodeView::Form { .. })
                );
            if !bindable {
                stale.insert(id.to_owned());
                continue;
            }
            bound_ids.insert(id.to_owned());
            let capture = bound_capture(&eff, &bound_stamp, &widget_stamp(widget));
            let prev = held.get(id).cloned();
            match prev {
                None => {
                    held.insert(id.to_owned(), capture);
                }
                Some(prev)
                    if bound_open(&prev, &eff, &bound_stamp, &capture.widget, stamp_now) =>
                {
                    if prev.widget != capture.widget {
                        held.insert(id.to_owned(), capture);
                    }
                }
                Some(_) => {
                    held.insert(id.to_owned(), capture);
                }
            }
        }
        held.retain(|id, _| bound_ids.contains(id));
    } else {
        caps.write().clear();
    }
    let widgets = if stale.is_empty() {
        widgets
    } else {
        widgets.map(|mut host| {
            host.widgets.retain(|widget| !stale.contains(widget.id()));
            host
        })
    };
    page_section(
        &page,
        &eff,
        &live,
        cols,
        max_rows,
        &widgets,
        &on_move,
        &on_action,
        &on_widget_event,
    )
}

#[component]
pub fn WorkspaceRenderer(
    document: WorkspaceDocumentView,
    cols: u32,
    max_rows: u32,
    ctx: Option<WorkspaceRenderContext>,
    widgets: Option<ApprovedWidgetHost>,
    on_move: Option<EventHandler<String>>,
    on_action: Option<EventHandler<String>>,
    on_widget_event: Option<EventHandler<ApprovedWidgetEvent>>,
) -> Element {
    let Some(eff) = ctx else {
        return unavailable("Authorized render context required");
    };
    if !eff.valid() {
        return unavailable("Invalid render context");
    }
    if live_now(&eff, dynamic_now()).is_none() {
        return unavailable("Render context expired");
    }
    if validate_document(&document).is_err() {
        return unavailable("Invalid workspace document");
    }
    let title = document.title.clone();
    let doc_id = document.id.clone();
    let version = document.version;
    let widgets_stamp = widgets.as_ref().map_or_else(String::new, host_stamp);
    rsx! {
        div { class: "workspace-renderer",
            h1 { class: "workspace-renderer-title", "{title}" }
            if document.pages.is_empty() {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Nothing to show" }
                }
            }
            for page in &document.pages {
                {
                    let key = format!(
                        "{}:v{}:{}:{}",
                        eff.key(&doc_id, &page.id),
                        version,
                        page_stamp(page),
                        widgets_stamp
                    );
                    rsx! {
                        WorkspacePageRenderer {
                            key: "{key}",
                            page: page.clone(),
                            cols: cols,
                            max_rows: max_rows,
                            ctx: Some(eff.clone()),
                            widgets: widgets.clone(),
                            on_move: on_move.clone(),
                            on_action: on_action.clone(),
                            on_widget_event: on_widget_event.clone(),
                        }
                    }
                }
            }
        }
    }
}

fn preview_node(node: &WorkspaceNodeView) -> Element {
    if approved_id(node.id()).is_err() || !node_content_ok(node) {
        return unavailable("invalid workspace node");
    }
    if let WorkspaceNodeView::Link { label, .. } = node {
        return rsx! {
            div { class: "workspace-node workspace-node-link",
                span { class: "fx-muted", "{label}" }
            }
        };
    }
    rsx! {
        WorkspaceNode {
            node: node.clone(),
            on_action: Option::<EventHandler<String>>::None,
        }
    }
}

fn preview_page(page: &WorkspacePageView, cols: u32, max_rows: u32) -> Element {
    if validate_page(page).is_err() {
        return unavailable("Invalid workspace page");
    }
    let mut grid_widgets = page_widgets(page, cols);
    for widget in &mut grid_widgets {
        widget.interactive = false;
    }
    match compact_layout(&grid_widgets, cols, max_rows) {
        Err(_) => unavailable("Invalid workspace page"),
        Ok(layout) => {
            let title = page.title.clone();
            let tiles = dom_tiles(&layout);
            rsx! {
                section { class: "workspace-page", aria_label: "{title}",
                    h2 { class: "workspace-page-title", "{title}" }
                    if page.nodes.is_empty() {
                        p { class: "fx-muted", "Nothing to show" }
                    }
                    if !page.nodes.is_empty() {
                        div {
                            class: "workspace-grid",
                            style: format!(
                                "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;"
                            ),
                            for (id, style) in &tiles {
                                {
                                    match find_node(page, id) {
                                        Some(node) => rsx! {
                                            div { key: "{id}", class: "workspace-grid-tile workspace-node-tile", style: "{style}",
                                                { preview_node(node) }
                                            }
                                        },
                                        None => rsx! {
                                            div {}
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn WorkspaceDraftPreview(
    document: WorkspaceDocumentView,
    width: u32,
    max_rows: u32,
) -> Element {
    if validate_document(&document).is_err() {
        return unavailable("Invalid workspace document");
    }
    let cols = columns_for_width(width);
    let title = document.title.clone();
    let doc_id = document.id.clone();
    rsx! {
        div { class: "workspace-renderer workspace-draft-preview",
            h1 { class: "workspace-renderer-title", "{title}" }
            if document.pages.is_empty() {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Nothing to show" }
                }
            }
            for page in &document.pages {
                {
                    let key = format!("preview:{}:{}", doc_id, page_stamp(page));
                    let page = preview_page(page, cols, max_rows);
                    rsx! {
                        div { key: "{key}",
                            { page }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_grid::{
        keyboard_order, validate as grid_validate, GridError, Widget as GridWidget,
    };

    fn section(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Section {
            id: id.to_owned(),
            label: Some("Details".to_owned()),
            text: None,
        }
    }

    fn text(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Text {
            id: id.to_owned(),
            label: None,
            text: "Shift note".to_owned(),
        }
    }

    fn field_value(id: &str, value: Option<FieldValueView>) -> WorkspaceNodeView {
        WorkspaceNodeView::FieldValue {
            id: id.to_owned(),
            label: Some("Note".to_owned()),
            value,
            show_empty: true,
        }
    }

    fn field_list(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::FieldList {
            id: id.to_owned(),
            label: Some("Notes".to_owned()),
            max_items: Some(2),
            values: vec![
                FieldValueView::Text("first".to_owned()),
                FieldValueView::Number(2),
                FieldValueView::Boolean(true),
            ],
        }
    }

    fn link(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Link {
            id: id.to_owned(),
            label: "Open record".to_owned(),
            url: "/menus/shift".to_owned(),
            new_tab: false,
        }
    }

    fn status(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Status {
            id: id.to_owned(),
            label: Some("Reviewed".to_owned()),
            true_label: None,
            false_label: None,
            value: Some(true),
        }
    }

    fn form_node(id: &str, field_ids: Vec<String>) -> WorkspaceNodeView {
        WorkspaceNodeView::Form {
            id: id.to_owned(),
            label: Some("Shift note".to_owned()),
            field_ids,
        }
    }

    fn page(nodes: Vec<WorkspaceNodeView>) -> WorkspacePageView {
        WorkspacePageView {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            nodes,
        }
    }

    #[test]
    fn field_display_formats_each_typed_value() {
        assert_eq!(FieldValueView::Text("plain".to_owned()).display(), "plain");
        assert_eq!(FieldValueView::Number(-42).display(), "-42");
        assert_eq!(FieldValueView::Boolean(true).display(), "Yes");
        assert_eq!(FieldValueView::Boolean(false).display(), "No");
    }

    #[test]
    fn status_text_uses_projected_labels_then_defaults() {
        assert_eq!(status_text(Some(true), Some("Done"), Some("Open")), "Done");
        assert_eq!(status_text(Some(false), Some("Done"), Some("Open")), "Open");
        assert_eq!(status_text(Some(true), None, None), "Yes");
        assert_eq!(status_text(Some(false), None, None), "No");
        assert_eq!(status_text(None, Some("Done"), Some("Open")), "—");
    }

    #[test]
    fn limited_values_applies_the_projected_max_items() {
        let values = vec![
            FieldValueView::Text("a".to_owned()),
            FieldValueView::Text("b".to_owned()),
            FieldValueView::Text("c".to_owned()),
        ];
        assert_eq!(limited_values(&values, Some(2)).len(), 2);
        assert_eq!(limited_values(&values, None).len(), 3);
        assert_eq!(limited_values(&values, Some(0)).len(), 0);
        assert_eq!(limited_values(&values, Some(-1)).len(), 0);
        assert_eq!(limited_values(&values, Some(99)).len(), 3);
    }

    #[test]
    fn safe_href_accepts_only_https_and_rooted_paths() {
        for url in [
            "https://example.com/menus/shift?x=1#top",
            "https://sub.example.com:8443/a-b_c.d~e",
            "/menus/shift",
            "/",
        ] {
            assert!(safe_href(url), "{url}");
        }
        for url in [
            "",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>x</b>",
            "http://example.com/menus",
            "//evil.example/menus",
            "https://user:pass@example.com/menus",
            "https://",
            "menus/shift",
            "https://exa mple.com/menus",
            "/menus/../secret",
            "/menus\\shift",
        ] {
            assert!(!safe_href(url), "{url}");
        }
    }

    #[test]
    fn tile_spans_and_interactive_follow_the_node_kind() {
        let section_widget = node_widget(&section("s"), 0, 4);
        assert_eq!((section_widget.col_span, section_widget.row_span), (4, 1));
        assert!(!section_widget.interactive);
        assert_eq!(node_widget(&section("s"), 0, 12).col_span, 12);
        let text_widget = node_widget(&text("t"), 1, 4);
        assert_eq!((text_widget.col_span, text_widget.row_span), (2, 1));
        let value_widget = node_widget(&field_value("v", None), 2, 4);
        assert_eq!((value_widget.col_span, value_widget.row_span), (2, 1));
        let list_widget = node_widget(&field_list("l"), 3, 4);
        assert_eq!((list_widget.col_span, list_widget.row_span), (2, 2));
        let link_widget = node_widget(&link("k"), 4, 4);
        assert_eq!((link_widget.col_span, link_widget.row_span), (1, 1));
        assert!(link_widget.interactive);
        let status_widget = node_widget(&status("r"), 5, 4);
        assert_eq!((status_widget.col_span, status_widget.row_span), (1, 1));
        assert!(!status_widget.interactive);
        assert_eq!(node_widget(&text("t"), 0, 1).col_span, 1);
        assert_eq!(node_widget(&section("s"), 0, 0).col_span, 1);
    }

    #[test]
    fn projected_form_is_inert_without_exact_host_binding() {
        let projected = page(vec![
            form_node("node-form", vec!["node-field".to_owned()]),
            field_value("node-field", Some(FieldValueView::Text("first".to_owned()))),
        ]);
        assert_eq!(validate_page(&projected), Ok(()));
        let form_widget_entry = node_widget(&projected.nodes[0], 0, 4);
        assert_eq!(
            (form_widget_entry.col_span, form_widget_entry.row_span),
            (4, 1)
        );
        assert!(!form_widget_entry.interactive);
        let bound_host = host(vec![form_widget("node-form")]);
        assert_eq!(bound_host.validate(&projected), Ok(()));
        let node = find_node(&projected, "node-form").unwrap();
        assert!(matches!(
            bound_form(&projected, Some(&bound_host), node),
            Some(ApprovedWidget::Form { .. })
        ));
        let other_host = host(vec![form_widget("other")]);
        assert_eq!(bound_form(&projected, Some(&other_host), node), None);
        let other_page_host =
            ApprovedWidgetHost::new("page-other", 1_200, vec![form_widget("node-form")]);
        assert_eq!(bound_form(&projected, Some(&other_page_host), node), None);
        assert_eq!(bound_form(&projected, None, node), None);
        let bound_widgets = page_widgets_with_approved(&projected, Some(&bound_host), 4);
        assert_eq!(
            bound_widgets
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec!["node-form", "node-field"]
        );
        let bound_entry = bound_widgets
            .iter()
            .find(|widget| widget.id == "node-form")
            .unwrap();
        assert_eq!((bound_entry.col_span, bound_entry.row_span), (4, 3));
        assert!(bound_entry.interactive);
        let unbound_widgets = page_widgets_with_approved(&projected, Some(&other_host), 4);
        assert_eq!(
            unbound_widgets
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec!["node-form", "node-field", "other"]
        );
        let unbound_entry = unbound_widgets
            .iter()
            .find(|widget| widget.id == "node-form")
            .unwrap();
        assert_eq!((unbound_entry.col_span, unbound_entry.row_span), (4, 1));
        assert!(!unbound_entry.interactive);
        assert_eq!(
            host(vec![chart_widget("node-form")]).validate(&projected),
            Err(ApprovedHostError::CollidesWithNode("node-form".to_owned()))
        );
    }

    #[test]
    fn validate_page_rejects_forged_projected_form_references() {
        let bad_form = Err(ApprovedHostError::BadForm(
            "invalid projected workspace form".to_owned(),
        ));
        for nodes in [
            page(vec![form_node(
                "node-form",
                vec!["node-missing".to_owned()],
            )]),
            page(vec![
                text("node-intro"),
                form_node("node-form", vec!["node-intro".to_owned()]),
            ]),
            page(vec![form_node("node-form", vec!["node-form".to_owned()])]),
            page(vec![form_node("node-form", vec![])]),
            page(vec![
                field_value("node-field", None),
                form_node(
                    "node-form",
                    vec!["node-field".to_owned(), "node-field".to_owned()],
                ),
            ]),
            page(vec![
                field_value("node-field", None),
                form_node("node-form", vec!["node-field".to_owned()]),
                form_node("node-form-2", vec!["node-field".to_owned()]),
            ]),
        ] {
            assert_eq!(validate_page(&nodes), bad_form);
        }
        assert_eq!(
            validate_page(&page(vec![
                field_value("node-field", None),
                form_node("node-form", vec![" node-field".to_owned()]),
            ])),
            Err(ApprovedHostError::BadId(" node-field".to_owned()))
        );
    }

    #[test]
    fn page_widgets_preserve_projection_order() {
        let projected = page(vec![
            status("r"),
            section("s"),
            link("k"),
            field_value("v", Some(FieldValueView::Number(3))),
        ]);
        let widgets = page_widgets(&projected, 4);
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec!["r", "s", "k", "v"]
        );
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        assert_eq!(
            find_node(&projected, "k").map(WorkspaceNodeView::id),
            Some("k")
        );
        assert_eq!(find_node(&projected, "missing"), None);
    }

    #[test]
    fn page_layout_reuses_the_grid_without_overlap_or_loss() {
        let projected = page(vec![
            section("s"),
            field_value("v", Some(FieldValueView::Text("note".to_owned()))),
            field_list("l"),
            link("k"),
            status("r"),
            text("t"),
        ]);
        let layout = compact_layout(&page_widgets(&projected, 4), 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(grid_validate(&layout.placed, 4), Ok(()));
        let head = layout
            .placed
            .iter()
            .find(|placed| placed.id == "s")
            .unwrap();
        assert_eq!((head.col, head.row, head.col_span), (0, 0, 4));
        let mut reachable = keyboard_order(&layout);
        reachable.sort();
        assert_eq!(reachable, vec!["k", "l", "r", "s", "t", "v"]);
    }

    #[test]
    fn dom_tiles_follow_keyboard_order_when_overflow_interleaves() {
        let widgets = vec![
            GridWidget::spanned("a", 2, 1, 0),
            GridWidget::spanned("b", 3, 1, 1),
            GridWidget::spanned("c", 1, 1, 2),
        ];
        let layout = compact_layout(&widgets, 4, 1).unwrap();
        assert_eq!(layout.overflow, vec!["b".to_owned()]);
        let tiles = dom_tiles(&layout);
        assert_eq!(
            tiles.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            keyboard_order(&layout)
        );
        assert_eq!(
            tiles,
            vec![
                (
                    "a".to_owned(),
                    "grid-column:1 / span 2;grid-row:1 / span 1;".to_owned()
                ),
                ("b".to_owned(), "grid-column:1 / -1;".to_owned()),
                (
                    "c".to_owned(),
                    "grid-column:3 / span 1;grid-row:1 / span 1;".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn combined_page_and_host_widgets_respect_the_grid_cap() {
        let wide_page = page(
            (0..MAX_NODES)
                .map(|index| text(&format!("node-{index}")))
                .collect(),
        );
        let at_cap = host(
            (0..MAX_WIDGETS - MAX_NODES)
                .map(|index| table_widget(&format!("w{index}")))
                .collect(),
        );
        assert_eq!(at_cap.validate(&wide_page), Ok(()));
        assert_eq!(
            kept_widgets(&at_cap, Some(&wide_page))
                .map(|keep| keep.iter().all(|keep| *keep)),
            Some(true)
        );
        let over_cap = host(
            (0..=MAX_WIDGETS - MAX_NODES)
                .map(|index| table_widget(&format!("w{index}")))
                .collect(),
        );
        assert_eq!(
            over_cap.validate(&wide_page),
            Err(ApprovedHostError::TooLarge("page widgets".to_owned()))
        );
        assert_eq!(kept_widgets(&over_cap, Some(&wide_page)), None);
        let mut bound_nodes: Vec<_> = (0..MAX_NODES - 2)
            .map(|index| text(&format!("node-{index}")))
            .collect();
        bound_nodes.push(form_node("node-form", vec!["node-field".to_owned()]));
        bound_nodes.push(field_value(
            "node-field",
            Some(FieldValueView::Text("first".to_owned())),
        ));
        let bound_page = page(bound_nodes);
        let mut bound_widgets = vec![form_widget("node-form")];
        bound_widgets.extend(
            (0..MAX_WIDGETS - MAX_NODES).map(|index| table_widget(&format!("w{index}"))),
        );
        assert_eq!(host(bound_widgets).validate(&bound_page), Ok(()));
    }

    #[test]
    fn duplicate_node_ids_surface_as_a_grid_error() {
        let projected = page(vec![text("same"), text("same")]);
        assert_eq!(
            compact_layout(&page_widgets(&projected, 4), 4, 0),
            Err(GridError::Duplicate("same".to_owned()))
        );
    }

    fn wire_json() -> &'static str {
        r#"{
  "id":"workspace-shift",
  "title":"Shift workspace",
  "version":1,
  "pages":[
    {
      "id":"page-main",
      "title":"Main",
      "route":"ext/shift-record",
      "nodes":[
        {"kind":"section","id":"node-details","label":"Public details","text":"Summary"},
        {"kind":"text","id":"node-intro","label":null,"text":"Shift summary"},
        {"kind":"fieldValue","id":"node-hours","label":"Hours worked","value":987,"showEmpty":false},
        {"kind":"fieldList","id":"node-notes","label":"Notes","maxItems":2,"values":["first",2,true]},
        {"kind":"link","id":"node-open","label":"Open record","url":"/menus/shift","newTab":false},
        {"kind":"status","id":"node-reviewed","label":"Reviewed","trueLabel":"Done","falseLabel":"Open","value":true}
      ]
    }
  ]
}"#
    }

    #[test]
    fn contract_wire_parses_to_renderer_document() {
        let document: WorkspaceDocumentView = parse_projected_document(wire_json()).unwrap();
        let expected = WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![WorkspacePageView {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                nodes: vec![
                    WorkspaceNodeView::Section {
                        id: "node-details".to_owned(),
                        label: Some("Public details".to_owned()),
                        text: Some("Summary".to_owned()),
                    },
                    WorkspaceNodeView::Text {
                        id: "node-intro".to_owned(),
                        label: None,
                        text: "Shift summary".to_owned(),
                    },
                    WorkspaceNodeView::FieldValue {
                        id: "node-hours".to_owned(),
                        label: Some("Hours worked".to_owned()),
                        value: Some(FieldValueView::Number(987)),
                        show_empty: false,
                    },
                    WorkspaceNodeView::FieldList {
                        id: "node-notes".to_owned(),
                        label: Some("Notes".to_owned()),
                        max_items: Some(2),
                        values: vec![
                            FieldValueView::Text("first".to_owned()),
                            FieldValueView::Number(2),
                            FieldValueView::Boolean(true),
                        ],
                    },
                    WorkspaceNodeView::Link {
                        id: "node-open".to_owned(),
                        label: "Open record".to_owned(),
                        url: "/menus/shift".to_owned(),
                        new_tab: false,
                    },
                    WorkspaceNodeView::Status {
                        id: "node-reviewed".to_owned(),
                        label: Some("Reviewed".to_owned()),
                        true_label: Some("Done".to_owned()),
                        false_label: Some("Open".to_owned()),
                        value: Some(true),
                    },
                ],
            }],
        };
        assert_eq!(document, expected);
        let projected = &document.pages[0];
        assert_eq!(
            page_widgets(projected, 4)
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "node-details",
                "node-intro",
                "node-hours",
                "node-notes",
                "node-open",
                "node-reviewed"
            ]
        );
        let layout = compact_layout(&page_widgets(projected, 4), 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(grid_validate(&layout.placed, 4), Ok(()));
        assert_eq!(
            find_node(projected, "node-hours").map(WorkspaceNodeView::id),
            Some("node-hours")
        );
        if let Some(WorkspaceNodeView::FieldValue { value, .. }) =
            find_node(projected, "node-hours")
        {
            assert_eq!(
                value.as_ref().map(FieldValueView::display).as_deref(),
                Some("987")
            );
        } else {
            panic!("node-hours must parse as a field value");
        }
    }

    #[test]
    fn contract_parser_rejects_unknown_fields_and_unsafe_wire() {
        let valid = wire_json();
        for wire in [
            valid.replace("\"kind\":\"text\"", "\"kind\":\"bogus\""),
            valid.replace("{\"kind\":\"text\"", "{\"kind\":\"text\",\"extra\":\"x\""),
            valid.replace(
                "\"title\":\"Shift workspace\"",
                "\"title\":\"Shift workspace\",\"extra\":{}",
            ),
            valid.replace(
                "\"url\":\"/menus/shift\"",
                "\"url\":\"javascript:alert(1)\"",
            ),
            valid.replace("\"value\":987", "\"value\":1.5"),
        ] {
            assert!(parse_projected_document(&wire).is_err(), "{wire}");
        }
        assert!(parse_projected_document("").is_err());
        assert!(parse_projected_document("[]").is_err());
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
            title: "Notes table".to_owned(),
            columns: vec![TableColumn::new(
                "name",
                "Name",
                crate::workspace_table::FormFieldKind::Text,
            )],
            rows: vec![
                TableRow::new("row-1").value("name", FieldValueView::Text("first".to_owned()))
            ],
            grant: TableGrant::live(vec![]),
            page_size: 25,
            now_ms: 0,
        }
    }

    fn calendar_widget(id: &str) -> ApprovedWidget {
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

    fn work_ctx(
        valid: bool,
        role: Option<&str>,
        expires_at: Option<i64>,
    ) -> erpx_client::WorkContext {
        let work = erpx_client::WorkContext::new(
            valid,
            vec![CALENDAR_RESCHEDULE_PERMISSION.to_owned()],
            vec![],
            role.map(str::to_owned),
            None,
            None,
            expires_at,
        );
        work.with_user_id(Some("user-1".to_owned())).with_company(
            Some("company-1".to_owned()),
            None,
            None,
        )
    }

    fn kanban_widget(id: &str) -> ApprovedWidget {
        use crate::workspace_kanban::{KanbanCard, KanbanColumn};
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

    fn form_widget(id: &str) -> ApprovedWidget {
        use crate::workspace_form::{FormField, FormFieldKind};
        ApprovedWidget::Form {
            id: id.to_owned(),
            dom_id: format!("form-{id}"),
            title: "Shift note".to_owned(),
            fields: vec![
                FormField::new("note", "Note", FormFieldKind::Text).required(true),
                FormField::new("qty", "Quantity", FormFieldKind::Number),
            ],
            values: vec![(
                "note".to_owned(),
                Some(FieldValueView::Text("first".to_owned())),
            )],
            seed: "menu-1:record-9".to_owned(),
            presentation: FormPresentation::Inline,
            grant: TableGrant::live_until(vec!["record.edit".to_owned()], 10_000),
            now_ms: 0,
        }
    }

    struct DummyFormPort;

    impl FormPort for DummyFormPort {
        fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
            Err("pending".to_owned())
        }
    }

    fn host(widgets: Vec<ApprovedWidget>) -> ApprovedWidgetHost {
        ApprovedWidgetHost::new("page-main", 1_200, widgets)
    }

    struct DummyPort;

    impl crate::workspace_kanban::KanbanPort for DummyPort {
        fn transition(
            &self,
            _transition: &crate::workspace_kanban::KanbanTransition,
        ) -> Result<crate::workspace_kanban::KanbanReceipt, crate::workspace_kanban::KanbanError>
        {
            Err(crate::workspace_kanban::KanbanError::Pending)
        }
    }

    #[test]
    fn approved_spans_and_interactive_follow_the_widget_kind() {
        let cal = approved_grid_widget(&calendar_widget("cal"), 0, 4);
        assert_eq!((cal.col_span, cal.row_span), (4, 3));
        assert!(cal.interactive);
        let tbl = approved_grid_widget(&table_widget("tbl"), 1, 4);
        assert_eq!((tbl.col_span, tbl.row_span), (4, 3));
        assert!(tbl.interactive);
        let kan = approved_grid_widget(&kanban_widget("kan"), 2, 4);
        assert_eq!((kan.col_span, kan.row_span), (4, 3));
        assert!(kan.interactive);
        let chart = approved_grid_widget(&chart_widget("cht"), 3, 4);
        assert_eq!((chart.col_span, chart.row_span), (2, 2));
        assert!(!chart.interactive);
        assert_eq!(
            approved_grid_widget(&chart_widget("cht"), 0, 12).col_span,
            6
        );
        assert_eq!(approved_grid_widget(&chart_widget("cht"), 0, 1).col_span, 1);
        assert_eq!(
            approved_grid_widget(&calendar_widget("cal"), 0, 1).col_span,
            1
        );
        assert_eq!(approved_grid_widget(&table_widget("tbl"), 0, 0).col_span, 1);
        assert_eq!(approved_grid_widget(&kanban_widget("kan"), 7, 4).order, 7);
    }

    #[test]
    fn page_widgets_with_approved_keeps_nodes_first_then_widgets() {
        let projected = page(vec![text("a"), link("b")]);
        let bare_ids: Vec<String> = page_widgets(&projected, 4)
            .iter()
            .map(|widget| widget.id.clone())
            .collect();
        assert_eq!(bare_ids, vec!["a", "b"]);
        let none_ids: Vec<String> = page_widgets_with_approved(&projected, None, 4)
            .iter()
            .map(|widget| widget.id.clone())
            .collect();
        assert_eq!(none_ids, bare_ids);
        let owned = host(vec![chart_widget("cht"), table_widget("tbl")]);
        let widgets = page_widgets_with_approved(&projected, Some(&owned), 4);
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec!["a", "b", "cht", "tbl"]
        );
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
    }

    #[test]
    fn host_validate_rejects_empty_bad_duplicate_and_colliding_ids() {
        let projected = page(vec![text("a")]);
        let valid = host(vec![chart_widget("cht"), table_widget("tbl")]);
        assert_eq!(valid.validate(&projected), Ok(()));
        assert!(valid.applies_to(&projected));
        assert_eq!(valid.ids(), vec!["cht", "tbl"]);
        assert_eq!(valid.widget("tbl").map(ApprovedWidget::id), Some("tbl"));
        assert_eq!(valid.widget("missing"), None);
        let other_page = WorkspacePageView {
            id: "page-other".to_owned(),
            ..page(vec![])
        };
        assert!(!valid.applies_to(&other_page));
        let empty = host(vec![chart_widget("")]);
        assert_eq!(empty.validate(&projected), Err(ApprovedHostError::EmptyId));
        let bad = host(vec![chart_widget(" padded")]);
        assert_eq!(
            bad.validate(&projected),
            Err(ApprovedHostError::BadId(" padded".to_owned()))
        );
        let duplicate = host(vec![chart_widget("same"), table_widget("same")]);
        assert_eq!(
            duplicate.validate(&projected),
            Err(ApprovedHostError::Duplicate("same".to_owned()))
        );
        let colliding = host(vec![chart_widget("a")]);
        assert_eq!(
            colliding.validate(&projected),
            Err(ApprovedHostError::CollidesWithNode("a".to_owned()))
        );
        let no_page = ApprovedWidgetHost::new("", 1_200, vec![chart_widget("cht")]);
        assert_eq!(
            no_page.validate(&projected),
            Err(ApprovedHostError::EmptyId)
        );
    }

    #[test]
    fn approved_layout_places_widgets_without_loss() {
        let projected = page(vec![section("s"), text("t")]);
        let owned = host(vec![table_widget("tbl"), chart_widget("cht")]);
        let widgets = page_widgets_with_approved(&projected, Some(&owned), 4);
        let layout = compact_layout(&widgets, 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(grid_validate(&layout.placed, 4), Ok(()));
        let mut reachable = keyboard_order(&layout);
        reachable.sort();
        assert_eq!(reachable, vec!["cht", "s", "t", "tbl"]);
        let head = layout
            .placed
            .iter()
            .find(|placed| placed.id == "s")
            .unwrap();
        assert_eq!((head.col, head.row, head.col_span), (0, 0, 4));
    }

    #[test]
    fn colliding_widget_and_node_ids_surface_as_grid_duplicates() {
        let projected = page(vec![text("same")]);
        let owned = host(vec![chart_widget("same")]);
        assert_eq!(
            compact_layout(
                &page_widgets_with_approved(&projected, Some(&owned), 4),
                4,
                0
            ),
            Err(GridError::Duplicate("same".to_owned()))
        );
    }

    #[test]
    fn approved_event_constructors_carry_typed_payloads() {
        assert_eq!(
            calendar_selected("cal", "evt-1".to_owned()),
            ApprovedWidgetEvent::CalendarSelected {
                widget: "cal".to_owned(),
                event_id: "evt-1".to_owned(),
            }
        );
        let request = RescheduleRequest {
            id: "evt-1".to_owned(),
            new_start_utc: 900,
            new_end_utc: 4_500,
        };
        assert_eq!(
            calendar_reschedule("cal", request.clone()),
            ApprovedWidgetEvent::CalendarReschedule {
                widget: "cal".to_owned(),
                request,
            }
        );
        assert_eq!(
            chart_retry("cht"),
            ApprovedWidgetEvent::ChartRetry {
                widget: "cht".to_owned(),
            }
        );
        assert_eq!(
            table_export("tbl", "a,b\n1,2".to_owned()),
            ApprovedWidgetEvent::TableExport {
                widget: "tbl".to_owned(),
                csv: "a,b\n1,2".to_owned(),
            }
        );
        assert_eq!(
            table_row("tbl", "row-1".to_owned()),
            ApprovedWidgetEvent::TableRow {
                widget: "tbl".to_owned(),
                row_id: "row-1".to_owned(),
            }
        );
        assert_eq!(
            table_revoked("tbl", vec!["row-1".to_owned(), "row-2".to_owned()]),
            ApprovedWidgetEvent::TableRevoked {
                widget: "tbl".to_owned(),
                row_ids: vec!["row-1".to_owned(), "row-2".to_owned()],
            }
        );
        let transition = KanbanTransition {
            key: "move-1".to_owned(),
            card_id: "card-1".to_owned(),
            from_column: "todo".to_owned(),
            to_column: "done".to_owned(),
            to_index: 0,
            expected_board_version: 1,
            expected_card_version: 1,
        };
        assert_eq!(
            kanban_moved("kan", transition.clone()),
            ApprovedWidgetEvent::KanbanMoved {
                widget: "kan".to_owned(),
                transition,
            }
        );
    }

    #[test]
    fn projected_wire_cannot_smuggle_approved_widgets() {
        let valid = wire_json();
        for kind in ["chart", "table", "calendar", "kanban", "form"] {
            let wire = valid.replace("\"kind\":\"text\"", &format!("\"kind\":\"{kind}\""));
            assert!(parse_projected_document(&wire).is_err(), "{kind}");
        }
        let smuggled = valid.replace(
            "{\"kind\":\"text\"",
            "{\"kind\":\"text\",\"widget\":\"chart\"",
        );
        assert!(parse_projected_document(&smuggled).is_err());
        let with_calendar = host(vec![calendar_widget("cal"), kanban_widget("kan")]);
        assert_eq!(with_calendar.ids(), vec!["cal", "kan"]);
        assert_eq!(
            with_calendar.widget("kan").map(ApprovedWidget::id),
            Some("kan")
        );
    }

    #[test]
    fn chart_wire_payloads_cannot_smuggle_data_or_permission() {
        let valid = wire_json();
        for wire in [
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"chart\",\"series\":[{\"id\":\"income\",\"points\":[{\"label\":\"Jan\",\"value\":10}]}]",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"chart\":{\"id\":\"sales\",\"series\":[]}",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"series\":[{\"id\":\"income\",\"points\":[]}]",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"permission\":\"sales.read\"",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"points\":[{\"label\":\"Jan\",\"value\":10}]",
            ),
        ] {
            assert!(parse_projected_document(&wire).is_err(), "{wire}");
        }
        let document: WorkspaceDocumentView = parse_projected_document(valid).unwrap();
        assert_eq!(document.pages[0].nodes.len(), 6);
        assert!(!page_widgets(&document.pages[0], 4)
            .iter()
            .any(|widget| widget.id == "cht"));
        assert_eq!(
            host(vec![chart_widget("cht")]).validate(&document.pages[0]),
            Ok(())
        );
    }

    #[test]
    fn ctx_keys_remount_on_scope_gen_page_and_id_change() {
        let admin = WorkspaceRenderContext::new("win-1:admin");
        let key = admin.key("page-main", "node-hours");
        assert_eq!(key, admin.key("page-main", "node-hours"));
        assert_ne!(key, admin.bump().key("page-main", "node-hours"));
        assert_ne!(
            key,
            WorkspaceRenderContext::new("win-1:viewer").key("page-main", "node-hours")
        );
        assert_ne!(
            key,
            WorkspaceRenderContext::new("win-2:admin").key("page-main", "node-hours")
        );
        assert_ne!(key, admin.key("page-other", "node-hours"));
        assert_ne!(key, admin.key("page-main", "node-notes"));
    }

    #[test]
    fn ctx_keys_remount_on_permission_downgrade_and_expiry_change() {
        let admin = live_ctx(&["sales.read", "payroll.read"]);
        let downgraded = live_ctx(&["sales.read"]);
        assert_eq!(admin.scope(), downgraded.scope());
        assert_eq!(admin.generation(), downgraded.generation());
        assert_eq!(admin.expires_at(), downgraded.expires_at());
        assert_ne!(
            admin.key("page-main", "tbl"),
            downgraded.key("page-main", "tbl")
        );
        assert_eq!(
            admin.key("page-main", "tbl"),
            live_ctx(&["sales.read", "payroll.read"]).key("page-main", "tbl")
        );
        let refreshed = WorkspaceRenderContext::from_work(
            &work_ctx(true, Some("admin"), Some(20_000)),
            1_000,
        )
        .unwrap();
        let current = WorkspaceRenderContext::from_work(
            &work_ctx(true, Some("admin"), Some(10_000)),
            1_000,
        )
        .unwrap();
        assert_eq!(current.scope(), refreshed.scope());
        assert_eq!(current.permissions(), refreshed.permissions());
        assert_ne!(
            current.key("page-main", "tbl"),
            refreshed.key("page-main", "tbl")
        );
    }

    #[test]
    fn ctx_role_switch_denies_stale_captures() {
        let admin = WorkspaceRenderContext::new("win-1:admin");
        let viewer = WorkspaceRenderContext::new("win-1:viewer");
        assert_eq!(admin.scope(), "win-1:admin");
        assert_eq!(admin.generation(), 0);
        assert_eq!(admin.bump().generation(), 1);
        assert_eq!(admin.bump().scope(), "win-1:admin");
        assert!(fresh(&admin, &admin));
        assert!(fresh(&admin.bump(), &admin.bump()));
        assert!(!fresh(&viewer, &admin));
        assert!(!fresh(&admin, &viewer));
        assert!(!fresh(&admin.bump(), &admin));
        assert!(!fresh(&admin, &admin.bump()));
    }

    #[test]
    fn ctx_rejects_empty_padded_control_and_long_scopes() {
        assert!(WorkspaceRenderContext::new("win-1:admin").valid());
        assert!(WorkspaceRenderContext::new("page-main").valid());
        assert!(!WorkspaceRenderContext::new("").valid());
        assert!(!WorkspaceRenderContext::new(" padded").valid());
        assert!(!WorkspaceRenderContext::new("padded ").valid());
        assert!(!WorkspaceRenderContext::new("a\u{1}b").valid());
        assert!(!WorkspaceRenderContext::new("x".repeat(MAX_ID_CHARS + 1)).valid());
    }

    #[test]
    fn role_switch_remounts_same_node_and_widget_ids() {
        let projected = page(vec![
            link("k"),
            field_value("v", Some(FieldValueView::Text("admin note".to_owned()))),
        ]);
        let other = WorkspacePageView {
            id: "page-other".to_owned(),
            ..page(vec![
                link("k"),
                field_value("v", Some(FieldValueView::Text("admin note".to_owned()))),
            ])
        };
        let admin = WorkspaceRenderContext::new("win-1:admin");
        let viewer = admin.bump();
        for node in &projected.nodes {
            assert_ne!(
                admin.key(&projected.id, node.id()),
                viewer.key(&projected.id, node.id())
            );
            assert_ne!(
                admin.key(&projected.id, node.id()),
                admin.key(&other.id, node.id())
            );
            assert_eq!(
                admin.key(&projected.id, node.id()),
                admin.key(&projected.id, node.id())
            );
        }
        assert_ne!(
            admin.key("page-main", "tbl"),
            viewer.key("page-main", "tbl")
        );
        assert_ne!(
            admin.key("page-main", "tbl"),
            admin.key("page-other", "tbl")
        );
        assert_eq!(
            page_widgets(&projected, 4)
                .iter()
                .map(|widget| widget.id.clone())
                .collect::<Vec<_>>(),
            vec!["k", "v"]
        );
    }

    #[test]
    fn ctx_from_work_binds_identity_role_and_expiry() {
        let work = work_ctx(true, Some("admin"), Some(10_000));
        let ctx = WorkspaceRenderContext::from_work(&work, 1_000).unwrap();
        assert!(ctx.valid());
        assert!(ctx.is_live(9_999));
        assert!(!ctx.is_live(10_000));
        assert_eq!(ctx.expires_at(), Some(10_000));
        assert_eq!(ctx.generation(), 0);
        assert_eq!(ctx.bump().generation(), 1);
        assert_eq!(ctx.bump().expires_at(), Some(10_000));
        let viewer =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("viewer"), Some(10_000)), 1_000)
                .unwrap();
        assert_ne!(ctx.scope(), viewer.scope());
        assert_ne!(ctx.key("page-main", "tbl"), viewer.key("page-main", "tbl"));
        let again =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), Some(10_000)), 1_000)
                .unwrap();
        assert_eq!(ctx, again);
    }

    #[test]
    fn ctx_from_work_fails_closed() {
        assert_eq!(
            WorkspaceRenderContext::from_work(&work_ctx(false, Some("admin"), Some(10_000)), 0),
            None
        );
        assert_eq!(
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), Some(1_000)), 1_000),
            None
        );
        assert_eq!(
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), None), 0),
            None
        );
        assert_eq!(
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("a\u{1}b"), Some(10_000)), 0),
            None
        );
        let anonymous =
            erpx_client::WorkContext::new(true, vec![], vec![], None, None, None, Some(10_000));
        assert_eq!(WorkspaceRenderContext::from_work(&anonymous, 0), None);
        let long = work_ctx(true, Some(&"r".repeat(MAX_ID_CHARS)), Some(10_000));
        assert_eq!(WorkspaceRenderContext::from_work(&long, 0), None);
        assert!(!WorkspaceRenderContext::new("win-1:admin").is_live(i64::MAX));
    }

    #[test]
    fn live_now_and_context_open_fail_closed_without_clock_or_expiry() {
        let ctx =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), Some(10_000)), 1_000)
                .unwrap();
        assert_eq!(live_now(&ctx, Some(9_999)), Some(9_999));
        assert_eq!(live_now(&ctx, Some(10_000)), None);
        assert_eq!(live_now(&ctx, None), None);
        let forged = WorkspaceRenderContext::new("win-1:admin");
        assert_eq!(live_now(&forged, Some(0)), None);
        assert!(context_open(&ctx, &ctx, Some(1_000)));
        assert!(!context_open(&ctx.bump(), &ctx, Some(1_000)));
        assert!(!context_open(&ctx, &ctx, Some(10_000)));
        assert!(!context_open(&ctx, &ctx, None));
        assert!(ctx.has_permission(CALENDAR_RESCHEDULE_PERMISSION));
        assert!(!ctx.has_permission("calendar.admin"));
        assert!(!forged.has_permission(CALENDAR_RESCHEDULE_PERMISSION));
        assert!(permission_held(&ctx, Some(CALENDAR_RESCHEDULE_PERMISSION)));
        assert!(!permission_held(&ctx, Some("calendar.admin")));
        assert!(permission_held(&forged, None));
        assert_eq!(ctx.bump().permissions(), ctx.permissions());
    }

    #[test]
    fn chart_grant_binds_ctx_permissions_and_expiry() {
        let ctx =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), Some(10_000)), 1_000)
                .unwrap();
        let grant = chart_grant(&ctx);
        assert!(grant.is_bound());
        assert!(grant.has(CALENDAR_RESCHEDULE_PERMISSION));
        assert!(!grant.has("sales.read"));
        assert_eq!(grant.expires_at(), Some(10_000));
        assert!(grant.is_live(9_999));
        assert!(!grant.is_live(10_000));
        let forged = chart_grant(&WorkspaceRenderContext::new("win-1:admin"));
        assert!(!forged.valid());
        assert!(forged.permissions().is_empty());
        assert_eq!(forged.expires_at(), None);
        assert!(!forged.is_live(0));
    }

    #[test]
    fn trusted_chart_renders_only_authorized_series() {
        use crate::workspace_chart::{authorized_chart, Chart, Point, Series};
        let work = erpx_client::WorkContext::new(
            true,
            vec!["sales.read".to_owned()],
            vec![],
            Some("admin".to_owned()),
            None,
            None,
            Some(10_000),
        )
        .with_user_id(Some("user-1".to_owned()))
        .with_company(Some("company-1".to_owned()), None, None);
        let ctx = WorkspaceRenderContext::from_work(&work, 1_000).unwrap();
        let grant = chart_grant(&ctx);
        let points = || {
            vec![
                Point::new("Jan", 10).unwrap(),
                Point::new("Feb", 20).unwrap(),
            ]
        };
        let chart = Chart::new(
            "sales",
            "Sales",
            None,
            vec![
                Series::new("public", "Public", points()).unwrap(),
                Series::new("income", "Income", points())
                    .unwrap()
                    .permission("sales.read"),
                Series::new("secret", "Secret", points())
                    .unwrap()
                    .permission("sales.admin"),
            ],
        )
        .unwrap();
        let widget = ApprovedWidget::Chart {
            id: "cht".to_owned(),
            state: ChartState::Ready(chart.clone()),
        };
        assert_eq!(validate_widget(&widget), Ok(()));
        assert_eq!(host(vec![widget]).validate_standalone(), Ok(()));
        let allowed = authorized_chart(&chart, Some(&grant), Some(1_000)).unwrap();
        assert_eq!(
            allowed
                .series
                .iter()
                .map(|series| series.id.as_str())
                .collect::<Vec<_>>(),
            vec!["public", "income"]
        );
        let gated = chart.clone().permission("sales.admin");
        assert_eq!(authorized_chart(&gated, Some(&grant), Some(1_000)), None);
        assert_eq!(authorized_chart(&chart, Some(&grant), Some(10_000)), None);
        let forged = chart_grant(&WorkspaceRenderContext::new("win-1:admin"));
        assert_eq!(authorized_chart(&chart, Some(&forged), Some(1_000)), None);
        let invalid = Chart {
            id: "sales".to_owned(),
            title: "Sales".to_owned(),
            unit: None,
            series: vec![
                Series {
                    id: "income".to_owned(),
                    label: "Income".to_owned(),
                    points: vec![Point {
                        label: "Jan".to_owned(),
                        value: 10,
                    }],
                    permission: None,
                },
                Series {
                    id: "refunds".to_owned(),
                    label: "Refunds".to_owned(),
                    points: vec![Point {
                        label: "Feb".to_owned(),
                        value: 4,
                    }],
                    permission: None,
                },
            ],
            permission: None,
        };
        let bad_widget = ApprovedWidget::Chart {
            id: "bad".to_owned(),
            state: ChartState::Ready(invalid),
        };
        assert!(matches!(
            validate_widget(&bad_widget),
            Err(ApprovedHostError::BadChart(_))
        ));
        assert!(matches!(
            host(vec![bad_widget]).validate_standalone(),
            Err(ApprovedHostError::BadChart(_))
        ));
    }

    #[test]
    fn chart_widget_hides_denied_series_from_every_render_surface() {
        use crate::workspace_chart::{
            accessible_text_for, summary_for, table_rows_for, Chart, Point, Series,
        };

        #[derive(Clone, PartialEq)]
        struct ChartProps {
            widget: ApprovedWidget,
            ctx: WorkspaceRenderContext,
        }

        fn chart_root(props: ChartProps) -> Element {
            rsx! {
                ApprovedWidgetView {
                    widget: props.widget,
                    width: 1_200,
                    ctx: Some(props.ctx),
                    kanban_port: None::<KanbanPortHandle>,
                    form_port: None::<FormPortHandle>,
                    on_event: Option::<EventHandler<ApprovedWidgetEvent>>::None,
                }
            }
        }

        let chart = Chart {
            id: "sales".to_owned(),
            title: "Sales".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                Series {
                    id: "income".to_owned(),
                    label: "Income".to_owned(),
                    points: vec![
                        Point {
                            label: "Jan".to_owned(),
                            value: 3,
                        },
                        Point {
                            label: "Feb".to_owned(),
                            value: 5,
                        },
                    ],
                    permission: None,
                },
                Series {
                    id: "secret".to_owned(),
                    label: "Secret".to_owned(),
                    points: vec![
                        Point {
                            label: "Jan".to_owned(),
                            value: 987_654,
                        },
                        Point {
                            label: "HiddenCat".to_owned(),
                            value: 888_777,
                        },
                    ],
                    permission: Some("refunds.read".to_owned()),
                },
            ],
        };
        let widget = ApprovedWidget::Chart {
            id: "cht".to_owned(),
            state: ChartState::Ready(chart.clone()),
        };
        assert_eq!(validate_widget(&widget), Ok(()));
        assert_eq!(host(vec![widget.clone()]).validate_standalone(), Ok(()));
        let work = erpx_client::WorkContext::new(
            true,
            vec!["sales.read".to_owned()],
            vec![],
            Some("admin".to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        )
        .with_user_id(Some("user-1".to_owned()))
        .with_company(Some("company-1".to_owned()), None, None);
        let ctx = WorkspaceRenderContext::from_work(&work, 1_000).unwrap();
        let grant = chart_grant(&ctx);
        assert_eq!(validate_widget_for(&widget, &grant, 1_000), Ok(()));
        let allowed = narrowed_chart(&chart, Some(&grant), Some(1_000))
            .unwrap()
            .unwrap();
        assert_eq!(allowed.series.len(), 1);
        assert_eq!(allowed.series[0].label, "Income");
        assert_eq!(
            summary_for(&chart, Some(&grant), Some(1_000)).as_deref(),
            Some("Sales: 1 series, 2 points")
        );
        let text = accessible_text_for(&chart, Some(&grant), Some(1_000)).unwrap();
        assert_eq!(text, "Sales: 1 series, 2 points; Income: Jan 3, Feb 5");
        assert!(!text.contains("Secret"), "{text}");
        assert!(!text.contains("HiddenCat"), "{text}");
        assert!(!text.contains("987654"), "{text}");
        let rows = table_rows_for(&chart, Some(&grant), Some(1_000)).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.series == "Income"));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            chart_root,
            ChartProps {
                widget,
                ctx: ctx.clone(),
            },
        );
        let rendered = format!("{:?}", dom.rebuild_to_vec());
        assert!(rendered.contains("Income"), "{rendered}");
        assert!(rendered.contains("1 series, 2 points"), "{rendered}");
        assert!(rendered.contains("Shown range: 3 to 5"), "{rendered}");
        assert!(!rendered.contains("Workspace unavailable"), "{rendered}");
        assert!(!rendered.contains("Secret"), "{rendered}");
        assert!(!rendered.contains("HiddenCat"), "{rendered}");
        assert!(!rendered.contains("987654"), "{rendered}");
        assert!(!rendered.contains("888777"), "{rendered}");
        assert!(!rendered.contains("2 series, 4 points"), "{rendered}");
        let denied_chart = Chart {
            permission: Some("sales.admin".to_owned()),
            ..chart.clone()
        };
        assert_eq!(
            narrowed_chart(&denied_chart, Some(&grant), Some(1_000)),
            Ok(None)
        );
        let denied_widget = ApprovedWidget::Chart {
            id: "cht".to_owned(),
            state: ChartState::Ready(denied_chart),
        };
        assert_eq!(validate_widget_for(&denied_widget, &grant, 1_000), Ok(()));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            chart_root,
            ChartProps {
                widget: denied_widget,
                ctx,
            },
        );
        let denied = format!("{:?}", dom.rebuild_to_vec());
        assert!(denied.contains("Workspace unavailable"), "{denied}");
        assert!(!denied.contains("Sales"), "{denied}");
        assert!(!denied.contains("Income"), "{denied}");
        assert!(!denied.contains("Secret"), "{denied}");
        assert!(!denied.contains("HiddenCat"), "{denied}");
    }

    #[test]
    fn host_refresh_replaces_width_widgets_and_port_atomically() {
        let mut owned = host(vec![chart_widget("cht")]);
        assert_eq!(owned.width, 1_200);
        owned.set_width(800);
        assert_eq!(owned.width, 800);
        assert_eq!(owned.clone().with_width(600).width, 600);
        assert_eq!(owned.width, 800);
        owned
            .refresh(1_024, vec![table_widget("tbl")], None)
            .unwrap();
        assert_eq!(owned.width, 1_024);
        assert_eq!(owned.ids(), vec!["tbl"]);
        let duplicate = owned.refresh(320, vec![chart_widget("same"), table_widget("same")], None);
        assert_eq!(
            duplicate,
            Err(ApprovedHostError::Duplicate("same".to_owned()))
        );
        assert_eq!(owned.width, 1_024);
        assert_eq!(owned.ids(), vec!["tbl"]);
    }

    #[test]
    fn host_stamp_changes_on_width_and_widget_data_refresh() {
        let base = host(vec![table_widget("tbl")]);
        assert_eq!(
            host_stamp(&base),
            host_stamp(&host(vec![table_widget("tbl")]))
        );
        assert_ne!(host_stamp(&base), host_stamp(&base.clone().with_width(800)));
        let mut changed = table_widget("tbl");
        if let ApprovedWidget::Table { title, .. } = &mut changed {
            *title = "Renamed table".to_owned();
        }
        assert_ne!(host_stamp(&base), host_stamp(&host(vec![changed])));
        let mut frozen_widget = table_widget("tbl");
        if let ApprovedWidget::Table { now_ms, .. } = &mut frozen_widget {
            *now_ms = 999_999;
        }
        let frozen = host(vec![frozen_widget]);
        assert_eq!(host_stamp(&base), host_stamp(&frozen));
        let with_port = base
            .clone()
            .with_port(KanbanPortHandle(std::sync::Arc::new(DummyPort)));
        assert_ne!(host_stamp(&base), host_stamp(&with_port));
        let other_port = base
            .clone()
            .with_port(KanbanPortHandle(std::sync::Arc::new(DummyPort)));
        assert_eq!(host_stamp(&with_port), host_stamp(&other_port));
    }

    #[test]
    fn inner_ids_colliding_with_widgets_or_nodes_are_rejected() {
        let mut own = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut own {
            *dom_id = "tbl".to_owned();
        }
        assert_eq!(
            host(vec![own]).validate_standalone(),
            Err(ApprovedHostError::Duplicate("tbl".to_owned()))
        );
        let mut other = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut other {
            *dom_id = "sales".to_owned();
        }
        assert_eq!(
            host(vec![chart_widget("cht"), other]).validate_standalone(),
            Err(ApprovedHostError::Duplicate("sales".to_owned()))
        );
        let mut node_clash = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut node_clash {
            *dom_id = "a".to_owned();
        }
        assert_eq!(
            host(vec![node_clash]).validate(&page(vec![text("a")])),
            Err(ApprovedHostError::CollidesWithNode("a".to_owned()))
        );
        let mut bad = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut bad {
            *dom_id = " padded".to_owned();
        }
        assert!(host(vec![bad]).validate_standalone().is_err());
    }

    #[test]
    fn duplicate_identities_across_nested_containers_are_rejected_before_mount() {
        #[derive(Clone, PartialEq)]
        struct HostProps {
            host: ApprovedWidgetHost,
            ctx: WorkspaceRenderContext,
        }

        fn host_root(props: HostProps) -> Element {
            rsx! {
                ApprovedWidgetHostView {
                    host: props.host,
                    ctx: Some(props.ctx),
                    on_event: Option::<EventHandler<ApprovedWidgetEvent>>::None,
                }
            }
        }

        let mut clash_inner = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut clash_inner {
            *dom_id = "cht".to_owned();
        }
        let clash = host(vec![clash_inner.clone(), chart_widget("cht")]);
        assert_eq!(
            clash.validate_standalone(),
            Err(ApprovedHostError::Duplicate("cht".to_owned()))
        );
        assert_eq!(kept_widgets(&clash, None), None);
        assert_eq!(
            kept_widgets(&host(vec![chart_widget("cht"), clash_inner]), None),
            None
        );
        assert_eq!(
            kept_widgets(&host(vec![chart_widget("same"), table_widget("same")]), None),
            None
        );
        let mut clash_self = kanban_widget("kan");
        if let ApprovedWidget::Kanban { dom_id, .. } = &mut clash_self {
            *dom_id = "board-main".to_owned();
        }
        assert_eq!(kept_widgets(&host(vec![clash_self]), None), None);
        assert_eq!(
            kept_widgets(&host(vec![chart_widget("a")]), Some(&page(vec![text("a")]))),
            None
        );
        let ctx = WorkspaceRenderContext::from_work(
            &work_ctx(true, Some("admin"), Some(9_000_000_000_000)),
            1_000,
        )
        .unwrap();
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps { host: clash, ctx },
        );
        let rendered = format!("{:?}", dom.rebuild_to_vec());
        assert!(rendered.contains("Workspace unavailable"), "{rendered}");
        assert!(rendered.contains("Widget is not available"), "{rendered}");
        assert!(!rendered.contains("Sales"), "{rendered}");
        assert!(!rendered.contains("Income"), "{rendered}");
        assert!(!rendered.contains("Notes table"), "{rendered}");
    }

    #[test]
    fn calendar_permission_requires_live_grant_and_reschedulable_event() {
        let movable = vec![CalendarEvent::new("evt-1", "Shift", 0, 3_600).reschedulable(true)];
        let live = TableGrant::new(
            vec![CALENDAR_RESCHEDULE_PERMISSION.to_owned()],
            true,
            Some(10_000),
        );
        assert!(calendar_permitted(Some(&live), &movable, 1_000, true));
        assert!(!calendar_permitted(Some(&live), &movable, 10_000, true));
        assert!(!calendar_permitted(Some(&live), &movable, 1_000, false));
        assert!(!calendar_permitted(None, &movable, 1_000, true));
        let wrong = TableGrant::live(vec!["calendar.read".to_owned()]);
        assert!(!calendar_permitted(Some(&wrong), &movable, 1_000, true));
        let dead = TableGrant::dead();
        assert!(!calendar_permitted(Some(&dead), &movable, 1_000, true));
        let fixed = vec![CalendarEvent::new("evt-1", "Shift", 0, 3_600)];
        assert!(!calendar_permitted(Some(&live), &fixed, 1_000, true));
        let hidden = vec![CalendarEvent::new("evt-1", "Shift", 0, 3_600)
            .reschedulable(true)
            .visible(false)];
        assert!(!calendar_permitted(Some(&live), &hidden, 1_000, true));
        assert!(!calendar_permitted(Some(&live), &[], 1_000, true));
        let work = work_ctx(true, Some("admin"), Some(10_000));
        let derived = TableGrant::from_work(&work, 1_000).unwrap();
        assert!(calendar_permitted(Some(&derived), &movable, 1_000, true));
        assert_eq!(TableGrant::from_work(&work, 10_000), None);
    }

    #[test]
    fn calendar_wire_payloads_cannot_smuggle_privileged_events() {
        let valid = wire_json();
        for wire in [
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"calendar\",\"events\":[{\"id\":\"evt-1\",\"title\":\"Shift\",\"startUtc\":0,\"endUtc\":3600,\"reschedulable\":true}]",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"reschedulable\":true",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"canReschedule\":true",
            ),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"permission\":\"calendar.reschedule\"",
            ),
            valid.replace("{\"kind\":\"text\"", "{\"kind\":\"text\",\"events\":[]"),
            valid.replace(
                "{\"kind\":\"text\"",
                "{\"kind\":\"text\",\"onReschedule\":\"evt-1\"",
            ),
        ] {
            assert!(parse_projected_document(&wire).is_err(), "{wire}");
        }
        let document: WorkspaceDocumentView = parse_projected_document(valid).unwrap();
        assert_eq!(document.pages[0].nodes.len(), 6);
        assert!(!page_widgets(&document.pages[0], 4)
            .iter()
            .any(|widget| widget.id == "cal"));
        assert_eq!(
            host(vec![calendar_widget("cal")]).validate(&document.pages[0]),
            Ok(())
        );
    }

    #[test]
    fn calendar_registry_rejects_forged_events_and_forged_grant() {
        let mut good = calendar_widget("cal");
        if let ApprovedWidget::Calendar { events, .. } = &mut good {
            events[0].reschedulable = true;
        }
        assert_eq!(validate_widget(&good), Ok(()));
        assert_eq!(host(vec![good]).validate_standalone(), Ok(()));
        let mut dup = calendar_widget("cal");
        if let ApprovedWidget::Calendar { events, .. } = &mut dup {
            events.push(CalendarEvent::new("evt-1", "Copy", 7_200, 10_800));
        }
        assert!(matches!(
            validate_widget(&dup),
            Err(ApprovedHostError::BadCalendar(_))
        ));
        assert!(matches!(
            host(vec![dup]).validate_standalone(),
            Err(ApprovedHostError::BadCalendar(_))
        ));
        let mut bad_range = calendar_widget("cal");
        if let ApprovedWidget::Calendar { events, .. } = &mut bad_range {
            events[0].end_utc = events[0].start_utc;
        }
        assert!(matches!(
            validate_widget(&bad_range),
            Err(ApprovedHostError::BadCalendar(_))
        ));
        let mut bad_anchor = calendar_widget("cal");
        if let ApprovedWidget::Calendar { anchor, .. } = &mut bad_anchor {
            *anchor = Date {
                year: 2026,
                month: 13,
                day: 40,
            };
        }
        assert!(matches!(
            host(vec![bad_anchor]).validate(&page(vec![text("a")])),
            Err(ApprovedHostError::BadCalendar(_))
        ));
        let forged_grant = TableGrant::live(vec![CALENDAR_RESCHEDULE_PERMISSION.to_owned()]);
        let movable = vec![CalendarEvent::new("evt-1", "Shift", 0, 3_600).reschedulable(true)];
        let forged_ctx = WorkspaceRenderContext::new("win-1:admin");
        assert!(!calendar_effective_permitted(
            Some(&forged_grant),
            &movable,
            1_000,
            true,
            &forged_ctx
        ));
        let work = work_ctx(true, Some("admin"), Some(10_000));
        let ctx = WorkspaceRenderContext::from_work(&work, 1_000).unwrap();
        assert!(!calendar_effective_permitted(
            Some(&forged_grant),
            &movable,
            1_000,
            false,
            &ctx
        ));
        assert!(calendar_effective_permitted(
            Some(&forged_grant),
            &movable,
            1_000,
            true,
            &ctx
        ));
        assert!(!calendar_effective_permitted(
            None, &movable, 1_000, true, &ctx
        ));
    }

    #[test]
    fn calendar_validation_conceals_invisible_events() {
        let mut widget = calendar_widget("cal");
        if let ApprovedWidget::Calendar { events, .. } = &mut widget {
            events.push(
                CalendarEvent::new("hidden", "x".repeat(201), 3_600, 7_200).visible(false),
            );
            events.push(CalendarEvent::new("evt-1", "Copy", 7_200, 10_800).visible(false));
            events.push(
                CalendarEvent::new("hidden-range", "Hidden", 10_800, 10_800).visible(false),
            );
        }
        assert_eq!(validate_widget(&widget), Ok(()));
        assert_eq!(host(vec![widget.clone()]).validate_standalone(), Ok(()));
        let mut visible_bad = calendar_widget("cal");
        if let ApprovedWidget::Calendar { events, .. } = &mut visible_bad {
            events[0].title = "x".repeat(201);
        }
        assert!(matches!(
            validate_widget(&visible_bad),
            Err(ApprovedHostError::BadCalendar(_))
        ));
        let mut bad_anchor = widget;
        if let ApprovedWidget::Calendar { anchor, .. } = &mut bad_anchor {
            *anchor = Date {
                year: 2026,
                month: 13,
                day: 40,
            };
        }
        assert!(matches!(
            validate_widget(&bad_anchor),
            Err(ApprovedHostError::BadCalendar(_))
        ));
    }

    #[test]
    fn kanban_move_requires_port_and_permission() {
        let held = vec!["kanban.move".to_owned()];
        assert!(kanban_effective_can_move(
            true,
            &held,
            Some("kanban.move"),
            true
        ));
        assert!(kanban_effective_can_move(true, &[], None, true));
        assert!(!kanban_effective_can_move(
            true,
            &held,
            Some("kanban.move"),
            false
        ));
        assert!(!kanban_effective_can_move(
            true,
            &[],
            Some("kanban.move"),
            true
        ));
        assert!(!kanban_effective_can_move(
            false,
            &held,
            Some("kanban.move"),
            true
        ));
        assert!(!kanban_effective_can_move(false, &[], None, false));
    }

    #[test]
    fn kanban_scoped_permissions_deny_forged_grants() {
        let ctx = live_ctx(&["kanban.move"]);
        assert_eq!(
            kanban_scoped_permissions(&ctx, &["kanban.move".to_owned()]),
            Some(vec!["kanban.move".to_owned()])
        );
        assert_eq!(kanban_scoped_permissions(&ctx, &[]), Some(vec![]));
        assert_eq!(
            kanban_scoped_permissions(&ctx, &["kanban.admin".to_owned()]),
            None
        );
        assert_eq!(
            kanban_scoped_permissions(
                &ctx,
                &["kanban.move".to_owned(), "kanban.admin".to_owned()]
            ),
            None
        );
        assert!(kanban_move_allowed(&ctx, Some("kanban.move"), 1_000));
        assert!(kanban_move_allowed(&ctx, None, 1_000));
        assert!(!kanban_move_allowed(&ctx, Some("kanban.admin"), 1_000));
        assert!(!kanban_move_allowed(&ctx, None, 10_000));
        assert!(!kanban_move_allowed(
            &WorkspaceRenderContext::new("win-1:admin"),
            None,
            1_000
        ));
    }

    #[test]
    fn calendar_reschedule_rechecks_grant_at_dispatch() {
        let ctx = live_ctx(&[CALENDAR_RESCHEDULE_PERMISSION]);
        let grant =
            TableGrant::live_until(vec![CALENDAR_RESCHEDULE_PERMISSION.to_owned()], 5_000);
        assert!(calendar_reschedule_allowed(&ctx, Some(&grant), 1_000));
        assert!(!calendar_reschedule_allowed(&ctx, Some(&grant), 5_000));
        assert!(!calendar_reschedule_allowed(&ctx, None, 1_000));
        assert!(!calendar_reschedule_allowed(
            &ctx,
            Some(&TableGrant::dead()),
            1_000
        ));
        let viewer = live_ctx(&[]);
        assert!(!calendar_reschedule_allowed(&viewer, Some(&grant), 1_000));
        let wrong = TableGrant::live(vec!["calendar.read".to_owned()]);
        assert!(!calendar_reschedule_allowed(&ctx, Some(&wrong), 1_000));
    }

    #[test]
    fn host_validate_rejects_bad_and_duplicate_inner_ids() {
        let projected = page(vec![text("a")]);
        let mut bad_dom = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut bad_dom {
            dom_id.clear();
        }
        assert_eq!(
            host(vec![bad_dom]).validate(&projected),
            Err(ApprovedHostError::EmptyId)
        );
        let mut dup_dom = kanban_widget("kan");
        if let ApprovedWidget::Kanban { dom_id, .. } = &mut dup_dom {
            *dom_id = "table-tbl".to_owned();
        }
        assert_eq!(
            host(vec![table_widget("tbl"), dup_dom]).validate(&projected),
            Err(ApprovedHostError::Duplicate("table-tbl".to_owned()))
        );
        let mut bad_board = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, .. } = &mut bad_board {
            board.id = " padded".to_owned();
        }
        assert_eq!(
            host(vec![bad_board]).validate(&projected),
            Err(ApprovedHostError::BadId(" padded".to_owned()))
        );
        let mut bad_chart = chart_widget("cht");
        if let ApprovedWidget::Chart {
            state: ChartState::Ready(chart),
            ..
        } = &mut bad_chart
        {
            chart.id = "table-tbl".to_owned();
        }
        assert_eq!(
            host(vec![table_widget("tbl"), bad_chart]).validate(&projected),
            Err(ApprovedHostError::Duplicate("table-tbl".to_owned()))
        );
        let mut same_inner = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, dom_id, .. } = &mut same_inner {
            board.id = dom_id.clone();
        }
        assert_eq!(
            host(vec![same_inner]).validate(&projected),
            Err(ApprovedHostError::Duplicate("board-kan".to_owned()))
        );
    }

    #[test]
    fn host_validate_standalone_and_widget_checks_run_without_a_page() {
        let valid = host(vec![chart_widget("cht"), table_widget("tbl")]);
        assert_eq!(valid.validate_standalone(), Ok(()));
        let mut dup_dom = kanban_widget("kan");
        if let ApprovedWidget::Kanban { dom_id, .. } = &mut dup_dom {
            *dom_id = "table-tbl".to_owned();
        }
        let owned = host(vec![table_widget("tbl"), dup_dom]);
        assert_eq!(
            owned.validate_standalone(),
            Err(ApprovedHostError::Duplicate("table-tbl".to_owned()))
        );
        let mut bad_dom = table_widget("tbl");
        if let ApprovedWidget::Table { dom_id, .. } = &mut bad_dom {
            dom_id.push(' ');
        }
        assert_eq!(
            validate_widget(&bad_dom),
            Err(ApprovedHostError::BadId("table-tbl ".to_owned()))
        );
        assert_eq!(validate_widget(&chart_widget("cht")), Ok(()));
        assert_eq!(
            validate_widget(&chart_widget("")),
            Err(ApprovedHostError::EmptyId)
        );
    }

    #[test]
    fn host_validate_rejects_malformed_versions_and_unsupported_nested_definitions() {
        assert_eq!(validate_widget(&table_widget("tbl")), Ok(()));
        assert_eq!(validate_widget(&kanban_widget("kan")), Ok(()));
        let projected = page(vec![text("a")]);
        let mut bad_board = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, .. } = &mut bad_board {
            board.version = 0;
        }
        assert!(matches!(
            validate_widget(&bad_board),
            Err(ApprovedHostError::BadKanban(_))
        ));
        assert!(matches!(
            host(vec![bad_board.clone()]).validate(&projected),
            Err(ApprovedHostError::BadKanban(_))
        ));
        assert!(matches!(
            host(vec![bad_board]).validate_standalone(),
            Err(ApprovedHostError::BadKanban(_))
        ));
        let mut bad_card = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, .. } = &mut bad_card {
            board.cards[0].version = 0;
        }
        assert!(matches!(
            validate_widget(&bad_card),
            Err(ApprovedHostError::BadKanban(_))
        ));
        let mut stray_card = kanban_widget("kan");
        if let ApprovedWidget::Kanban { board, .. } = &mut stray_card {
            board.cards[0].column_id = "missing".to_owned();
        }
        assert!(matches!(
            validate_widget(&stray_card),
            Err(ApprovedHostError::BadKanban(_))
        ));
        let mut unknown_column = table_widget("tbl");
        if let ApprovedWidget::Table { rows, .. } = &mut unknown_column {
            rows.push(
                TableRow::new("row-2")
                    .value("missing", FieldValueView::Text("second".to_owned())),
            );
        }
        assert!(matches!(
            validate_widget(&unknown_column),
            Err(ApprovedHostError::BadTable(_))
        ));
        assert!(matches!(
            host(vec![unknown_column]).validate_standalone(),
            Err(ApprovedHostError::BadTable(_))
        ));
        let mut duplicate_column = table_widget("tbl");
        if let ApprovedWidget::Table { columns, .. } = &mut duplicate_column {
            columns.push(columns[0].clone());
        }
        assert!(matches!(
            validate_widget(&duplicate_column),
            Err(ApprovedHostError::BadTable(_))
        ));
    }

    #[test]
    fn host_validate_rejects_invalid_table_titles() {
        assert_eq!(validate_widget(&table_widget("tbl")), Ok(()));
        for title in [
            String::new(),
            " padded".to_owned(),
            "padded ".to_owned(),
            "bad\u{1}title".to_owned(),
            "x".repeat(MAX_TITLE_CHARS + 1),
        ] {
            let mut forged = table_widget("tbl");
            if let ApprovedWidget::Table { title: slot, .. } = &mut forged {
                *slot = title;
            }
            assert!(matches!(
                validate_widget(&forged),
                Err(ApprovedHostError::BadTable(_))
            ));
            assert!(matches!(
                host(vec![forged]).validate_standalone(),
                Err(ApprovedHostError::BadTable(_))
            ));
        }
        let mut boundary = table_widget("tbl");
        if let ApprovedWidget::Table { title, .. } = &mut boundary {
            *title = "x".repeat(MAX_TITLE_CHARS);
        }
        assert_eq!(validate_widget(&boundary), Ok(()));
    }

    #[test]
    fn renderer_rejects_malicious_layout_depth_and_duplicate_ids() {
        let document: WorkspaceDocumentView = parse_projected_document(wire_json()).unwrap();
        assert_eq!(validate_document(&document), Ok(()));
        assert_eq!(validate_page(&document.pages[0]), Ok(()));
        let duplicate_page = WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![page(vec![]), page(vec![])],
        };
        assert_eq!(
            validate_document(&duplicate_page),
            Err(ApprovedHostError::Duplicate("page-main".to_owned()))
        );
        let deep = WorkspaceDocumentView {
            pages: (0..=MAX_PAGES)
                .map(|index| WorkspacePageView {
                    id: format!("page-{index}"),
                    ..page(vec![])
                })
                .collect(),
            ..duplicate_page.clone()
        };
        assert_eq!(
            validate_document(&deep),
            Err(ApprovedHostError::TooLarge("document pages".to_owned()))
        );
        let wide = page(
            (0..=MAX_NODES)
                .map(|index| text(&format!("node-{index}")))
                .collect(),
        );
        assert_eq!(
            validate_page(&wide),
            Err(ApprovedHostError::TooLarge("page nodes".to_owned()))
        );
        assert_eq!(
            validate_page(&page(vec![text("same"), text("same")])),
            Err(ApprovedHostError::Duplicate("same".to_owned()))
        );
        assert_eq!(
            validate_page(&page(vec![text(" padded")])),
            Err(ApprovedHostError::BadId(" padded".to_owned()))
        );
        let mut swollen = field_list("notes");
        if let WorkspaceNodeView::FieldList { values, .. } = &mut swollen {
            values.resize(MAX_VALUES + 1, FieldValueView::Text("x".to_owned()));
        }
        assert_eq!(
            validate_page(&page(vec![swollen])),
            Err(ApprovedHostError::TooLarge("field list values".to_owned()))
        );
        let swollen_host = host(
            (0..=MAX_WIDGETS)
                .map(|index| chart_widget(&format!("chart-{index}")))
                .collect(),
        );
        assert_eq!(
            swollen_host.validate_standalone(),
            Err(ApprovedHostError::TooLarge("approved widgets".to_owned()))
        );
    }

    #[test]
    fn published_document_rejects_unchecked_envelope() {
        let document = WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![page(vec![])],
        };
        let valid = PublishedWorkspace {
            menu_version: 3,
            page_id: "page-main".to_owned(),
            document: document.clone(),
        };
        assert_eq!(
            published_document(&valid),
            Ok((document.clone(), 3, "page-main".to_owned()))
        );
        for menu_version in [0, -1] {
            let unchecked = PublishedWorkspace {
                menu_version,
                page_id: "page-main".to_owned(),
                document: document.clone(),
            };
            assert_eq!(
                published_document(&unchecked),
                Err(ApprovedHostError::BadPublished(
                    "invalid published workspace envelope".to_owned()
                ))
            );
        }
        let absent = PublishedWorkspace {
            menu_version: 1,
            page_id: "page-missing".to_owned(),
            document: document.clone(),
        };
        assert_eq!(
            published_document(&absent),
            Err(ApprovedHostError::BadPublished(
                "published workspace page not found".to_owned()
            ))
        );
        let empty_page = PublishedWorkspace {
            menu_version: 1,
            page_id: String::new(),
            document: document.clone(),
        };
        assert_eq!(
            published_document(&empty_page),
            Err(ApprovedHostError::EmptyId)
        );
        let padded_page = PublishedWorkspace {
            menu_version: 1,
            page_id: " page-main".to_owned(),
            document: document.clone(),
        };
        assert_eq!(
            published_document(&padded_page),
            Err(ApprovedHostError::BadId(" page-main".to_owned()))
        );
        let duplicate = PublishedWorkspace {
            menu_version: 1,
            page_id: "page-main".to_owned(),
            document: WorkspaceDocumentView {
                pages: vec![page(vec![]), page(vec![])],
                ..document
            },
        };
        assert_eq!(
            published_document(&duplicate),
            Err(ApprovedHostError::Duplicate("page-main".to_owned()))
        );
    }

    #[test]
    fn published_document_rejects_unchecked_document_content() {
        let valid = WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![page(vec![])],
        };
        let wrap = |document: WorkspaceDocumentView| PublishedWorkspace {
            menu_version: 1,
            page_id: "page-main".to_owned(),
            document,
        };
        assert_eq!(
            published_document(&wrap(valid.clone())),
            Ok((valid.clone(), 1, "page-main".to_owned()))
        );
        let bad_document = Err(ApprovedHostError::BadPublished(
            "invalid projected workspace document".to_owned(),
        ));
        for document in [
            WorkspaceDocumentView {
                version: 0,
                ..valid.clone()
            },
            WorkspaceDocumentView {
                title: "  ".to_owned(),
                ..valid.clone()
            },
            WorkspaceDocumentView {
                title: "x".repeat(MAX_TITLE_CHARS + 1),
                ..valid.clone()
            },
        ] {
            assert_eq!(published_document(&wrap(document)), bad_document);
        }
        let bad_page = Err(ApprovedHostError::BadPublished(
            "invalid projected workspace page".to_owned(),
        ));
        let mut blank_title = page(vec![]);
        blank_title.title = String::new();
        let mut long_route = page(vec![]);
        long_route.route = "a".repeat(MAX_ROUTE_CHARS + 1);
        for page in [blank_title, long_route] {
            let document = WorkspaceDocumentView {
                pages: vec![page],
                ..valid.clone()
            };
            assert_eq!(published_document(&wrap(document)), bad_page);
        }
        let bad_node = Err(ApprovedHostError::BadPublished(
            "invalid projected workspace node".to_owned(),
        ));
        let mut long_text = text("node-intro");
        if let WorkspaceNodeView::Text { text: body, .. } = &mut long_text {
            *body = "x".repeat(MAX_TEXT_CHARS + 1);
        }
        let mut long_label = text("node-label");
        if let WorkspaceNodeView::Text { label, .. } = &mut long_label {
            *label = Some("x".repeat(MAX_LABEL_CHARS + 1));
        }
        let long_value = field_value(
            "node-hours",
            Some(FieldValueView::Text("x".repeat(MAX_TEXT_CHARS + 1))),
        );
        let mut zero_items = field_list("node-zero");
        if let WorkspaceNodeView::FieldList { max_items, .. } = &mut zero_items {
            *max_items = Some(0);
        }
        let mut many_items = field_list("node-many");
        if let WorkspaceNodeView::FieldList { max_items, .. } = &mut many_items {
            *max_items = Some(MAX_FIELD_LIST_ITEMS + 1);
        }
        let mut unsafe_link = link("node-open");
        if let WorkspaceNodeView::Link { url, .. } = &mut unsafe_link {
            *url = "javascript:alert(1)".to_owned();
        }
        for node in [
            long_text,
            long_label,
            long_value,
            zero_items,
            many_items,
            unsafe_link,
        ] {
            let document = WorkspaceDocumentView {
                pages: vec![page(vec![node])],
                ..valid.clone()
            };
            assert_eq!(published_document(&wrap(document)), bad_node);
        }
    }

    fn live_ctx(perms: &[&str]) -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            perms.iter().map(|perm| (*perm).to_owned()).collect(),
            vec![],
            Some("admin".to_owned()),
            None,
            None,
            Some(10_000),
        )
        .with_user_id(Some("user-1".to_owned()))
        .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    #[test]
    fn stale_table_denied_on_actor_downgrade() {
        use crate::workspace_table::FormFieldKind;
        let admin = live_ctx(&["sales.read", "payroll.read"]);
        let viewer = live_ctx(&["sales.read"]);
        let grant = TableGrant::live(vec!["payroll.read".to_owned()]);
        let cols = vec![TableColumn::new("name", "Name", FormFieldKind::Text)];
        let rows =
            vec![TableRow::new("row-1").value("name", FieldValueView::Text("first".to_owned()))];
        assert!(table_open(&admin, &cols, &rows, &grant, 25, 1_000));
        assert!(!table_open(&viewer, &cols, &rows, &grant, 25, 1_000));
        assert!(!table_open(
            &admin,
            &cols,
            &rows,
            &TableGrant::dead(),
            25,
            1_000
        ));
        let expired = TableGrant::live_until(vec![], 1_000);
        assert!(!table_open(&admin, &cols, &rows, &expired, 25, 1_000));
        let open_grant = TableGrant::live(vec!["sales.read".to_owned()]);
        assert!(table_open(&admin, &cols, &rows, &open_grant, 25, 1_000));
        assert!(table_open(&viewer, &cols, &rows, &open_grant, 25, 1_000));
        let gated_cols =
            vec![TableColumn::new("pay", "Pay", FormFieldKind::Text).permission("payroll.read")];
        assert!(!table_open(
            &viewer,
            &gated_cols,
            &rows,
            &open_grant,
            25,
            1_000
        ));
        assert!(!table_open(
            &viewer,
            &gated_cols,
            &rows,
            &TableGrant::live(vec!["payroll.read".to_owned()]),
            25,
            1_000
        ));
        let gated_rows = vec![TableRow::new("row-1").permission("payroll.read")];
        assert!(!table_open(
            &viewer,
            &cols,
            &gated_rows,
            &open_grant,
            25,
            1_000
        ));
        let pay_rows =
            vec![TableRow::new("row-1").value("pay", FieldValueView::Text("first".to_owned()))];
        assert!(table_open(
            &admin,
            &gated_cols,
            &pay_rows,
            &TableGrant::live(vec!["payroll.read".to_owned()]),
            25,
            1_000
        ));
    }

    #[test]
    fn malformed_table_row_denied_before_first_render() {
        use crate::workspace_table::FormFieldKind;
        let admin = live_ctx(&["sales.read", "payroll.read"]);
        let grant = TableGrant::live(vec!["payroll.read".to_owned()]);
        let cols = vec![
            TableColumn::new("name", "Name", FormFieldKind::Text),
            TableColumn::new("pay", "Pay", FormFieldKind::Text).permission("payroll.read"),
            TableColumn::new("secret", "Secret", FormFieldKind::Text).visible(false),
        ];
        let valid = vec![TableRow::new("row-1")
            .value("name", FieldValueView::Text("first".to_owned()))
            .value("pay", FieldValueView::Text("100".to_owned()))];
        assert!(table_open(&admin, &cols, &valid, &grant, 25, 1_000));
        let hidden_data = vec![TableRow::new("row-1")
            .value("name", FieldValueView::Text("first".to_owned()))
            .value("secret", FieldValueView::Text("hidden".to_owned()))];
        assert!(!table_open(&admin, &cols, &hidden_data, &grant, 25, 1_000));
        let hidden_empty = vec![TableRow::new("row-1").empty("secret")];
        assert!(table_open(&admin, &cols, &hidden_empty, &grant, 25, 1_000));
        let unknown_data =
            vec![TableRow::new("row-1").value("nope", FieldValueView::Text("hidden".to_owned()))];
        assert!(!table_open(&admin, &cols, &unknown_data, &grant, 25, 1_000));
        let denied_data =
            vec![TableRow::new("row-1").value("pay", FieldValueView::Text("100".to_owned()))];
        assert!(!table_open(
            &admin,
            &cols,
            &denied_data,
            &TableGrant::live(vec!["sales.read".to_owned()]),
            25,
            1_000
        ));
        let duplicate_data = vec![TableRow::new("row-1")
            .value("name", FieldValueView::Text("first".to_owned()))
            .value("name", FieldValueView::Text("again".to_owned()))];
        assert!(!table_open(
            &admin,
            &cols,
            &duplicate_data,
            &grant,
            25,
            1_000
        ));
    }

    #[test]
    fn table_grant_rebinds_to_render_scope() {
        let first = WorkspaceRenderContext::new("company-1:admin");
        let renewed = WorkspaceRenderContext::new("company-1:admin");
        let switched = WorkspaceRenderContext::new("company-2:admin");
        let role_switched = WorkspaceRenderContext::new("company-1:viewer");
        let grant = || TableGrant::live(vec!["payroll.read".to_owned()]);
        let bound = table_grant(&first, grant()).unwrap();
        assert_eq!(bound, table_grant(&renewed, grant()).unwrap());
        assert_ne!(bound, table_grant(&switched, grant()).unwrap());
        assert_ne!(bound, table_grant(&role_switched, grant()).unwrap());
        assert!(bound.has("payroll.read"));
        assert_eq!(bound.permissions().len(), 1);
        assert!(bound.is_live(1_000));
        assert!(!table_grant(&first, TableGrant::dead())
            .unwrap()
            .is_live(1_000));
        assert!(!table_grant(&first, TableGrant::live_until(vec![], 1_000))
            .unwrap()
            .is_live(1_000));
    }

    #[test]
    fn table_grant_miskeyed_denied() {
        let ctx = WorkspaceRenderContext::new("company-1:admin");
        let miskeyed =
            TableGrant::live(vec!["payroll.read".to_owned()]).scope_key("company-2:admin");
        assert_eq!(table_grant(&ctx, miskeyed), None);
        let bound =
            TableGrant::live(vec!["payroll.read".to_owned()]).scope_key("company-1:admin");
        assert_eq!(table_grant(&ctx, bound.clone()), Some(bound));
    }

    #[test]
    fn revoked_delivery_drops_stale_and_expired() {
        let live = live_ctx(&["sales.read"]);
        let mut queue = vec![
            (
                live.clone(),
                table_revoked("tbl", vec!["row-1".to_owned()]),
            ),
            (
                WorkspaceRenderContext::new("company-2:admin"),
                table_revoked("tbl", vec!["row-2".to_owned()]),
            ),
        ];
        assert_eq!(
            take_revoked(&mut queue, &live, Some(1_000)),
            vec![table_revoked("tbl", vec!["row-1".to_owned()])]
        );
        assert!(queue.is_empty());
        let mut queue = vec![(
            live.clone(),
            table_revoked("tbl", vec!["row-1".to_owned()]),
        )];
        assert!(take_revoked(&mut queue, &live, Some(10_000)).is_empty());
        assert!(queue.is_empty());
    }

    #[test]
    fn stale_chart_filtered_on_actor_downgrade() {
        use crate::workspace_chart::{authorized_chart, Chart, Point, Series};
        let admin = live_ctx(&["sales.read"]);
        let viewer = live_ctx(&[]);
        let point = || vec![Point::new("Jan", 10).unwrap()];
        let chart = Chart::new(
            "sales",
            "Sales",
            None,
            vec![
                Series::new("public", "Public", point()).unwrap(),
                Series::new("income", "Income", point())
                    .unwrap()
                    .permission("sales.read"),
            ],
        )
        .unwrap();
        let allowed = authorized_chart(&chart, Some(&chart_grant(&admin)), Some(1_000)).unwrap();
        assert_eq!(allowed.series.len(), 2);
        let downgraded =
            authorized_chart(&chart, Some(&chart_grant(&viewer)), Some(1_000)).unwrap();
        assert_eq!(
            downgraded
                .series
                .iter()
                .map(|series| series.id.as_str())
                .collect::<Vec<_>>(),
            vec!["public"]
        );
        let gated = chart.clone().permission("sales.read");
        assert_eq!(
            authorized_chart(&gated, Some(&chart_grant(&viewer)), Some(1_000)),
            None
        );
    }

    #[test]
    fn form_scope_expiry_denies_render_and_submit_at_boundary() {
        let admin = live_ctx(&["record.edit"]);
        let viewer = live_ctx(&[]);
        let fields = vec![crate::workspace_form::FormField::new(
            "note",
            "Note",
            crate::workspace_form::FormFieldKind::Text,
        )
        .required(true)];
        let values = vec![(
            "note".to_owned(),
            Some(FieldValueView::Text("first".to_owned())),
        )];
        let grant = TableGrant::live_until(vec!["record.edit".to_owned()], 10_000);
        assert!(form_authorized(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 9_999
        ));
        assert!(!form_authorized(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 10_000
        ));
        assert!(!form_authorized(
            &viewer, &fields, &values, "seed-1", "form-frm", "Note", &grant, 1_000
        ));
        assert!(!form_authorized(
            &WorkspaceRenderContext::new("win-1:admin"),
            &fields,
            &values,
            "seed-1",
            "form-frm",
            "Note",
            &grant,
            1_000
        ));
        assert!(!form_authorized(
            &admin,
            &fields,
            &values,
            "seed-1",
            "form-frm",
            "Note",
            &TableGrant::live_until(vec!["record.edit".to_owned()], 1_000),
            1_000
        ));
        assert!(form_can_submit(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 1_000, true, true
        ));
        assert!(!form_can_submit(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 1_000, false, true
        ));
        assert!(!form_can_submit(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 1_000, true, false
        ));
        assert!(!form_can_submit(
            &admin, &fields, &values, "seed-1", "form-frm", "Note", &grant, 10_000, true, true
        ));
        assert!(form_submit_allowed(&admin, &grant, 9_999));
        assert!(!form_submit_allowed(&admin, &grant, 10_000));
        assert!(!form_submit_allowed(&viewer, &grant, 1_000));
        assert!(!form_submit_allowed(
            &WorkspaceRenderContext::new("win-1:admin"),
            &grant,
            1_000
        ));
    }

    #[test]
    fn guarded_form_port_forwards_submit_outcome_with_live_checks() {
        struct OutcomePort {
            outcome: SubmitOutcome,
            calls: Arc<std::sync::Mutex<usize>>,
        }

        impl FormPort for OutcomePort {
            fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
                Err("pending".to_owned())
            }

            fn submit_outcome(&self, _submission: &FormSubmission) -> SubmitOutcome {
                *self.calls.lock().expect("outcome lock") += 1;
                self.outcome.clone()
            }
        }

        #[derive(Clone, PartialEq)]
        struct OutcomeProps {
            held: std::rc::Rc<
                std::cell::RefCell<
                    Option<dioxus::signals::SyncSignal<WorkspaceRenderContext>>,
                >,
            >,
            ctx: WorkspaceRenderContext,
        }

        fn outcome_root(props: OutcomeProps) -> Element {
            let live = use_signal_sync(|| props.ctx.clone());
            *props.held.borrow_mut() = Some(live);
            rsx! {
                div {}
            }
        }

        let ctx = live_form_ctx();
        let held = std::rc::Rc::new(std::cell::RefCell::new(None));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            outcome_root,
            OutcomeProps {
                held: held.clone(),
                ctx: ctx.clone(),
            },
        );
        dom.rebuild_to_vec();
        let mut live = held.borrow().clone().expect("live signal held");
        let submission = FormSubmission {
            key: "menu-1:record-9:0".to_owned(),
            values: Vec::new(),
            cleared: Vec::new(),
        };
        let grant = TableGrant::live_until(
            vec!["record.edit".to_owned()],
            9_000_000_000_000,
        );
        let calls = Arc::new(std::sync::Mutex::new(0));
        let inner = FormPortHandle(Arc::new(OutcomePort {
            outcome: SubmitOutcome::Uncertain("maybe landed".to_owned()),
            calls: calls.clone(),
        }));
        let guarded = guarded_form_port(inner, &live, &ctx, grant.clone(), "frm");
        assert_eq!(
            guarded.0.submit_outcome(&submission),
            SubmitOutcome::Uncertain("maybe landed".to_owned())
        );
        assert_eq!(*calls.lock().expect("outcome lock"), 1);
        assert_eq!(
            guarded.0.submit(&submission),
            Err("pending".to_owned())
        );
        let denied_calls = Arc::new(std::sync::Mutex::new(0));
        let denied_inner = FormPortHandle(Arc::new(OutcomePort {
            outcome: SubmitOutcome::Delivered,
            calls: denied_calls.clone(),
        }));
        let denied = guarded_form_port(
            denied_inner,
            &live,
            &ctx,
            TableGrant::live_until(vec!["other.edit".to_owned()], 9_000_000_000_000),
            "frm",
        );
        assert_eq!(
            denied.0.submit_outcome(&submission),
            SubmitOutcome::Rejected("Form is not authorized for this context".to_owned())
        );
        assert_eq!(*denied_calls.lock().expect("outcome lock"), 0);
        *live.write() = WorkspaceRenderContext::new("win-1:admin");
        assert_eq!(
            guarded.0.submit_outcome(&submission),
            SubmitOutcome::Rejected("Render context expired".to_owned())
        );
        assert_eq!(*calls.lock().expect("outcome lock"), 1);
    }

    #[test]
    fn guarded_form_port_submit_widget_uses_trusted_id_and_denies_without_inner() {
        struct WidgetPort {
            seen: Arc<std::sync::Mutex<Vec<String>>>,
            outcome: SubmitOutcome,
        }

        impl FormPort for WidgetPort {
            fn submit(&self, _submission: &FormSubmission) -> Result<(), String> {
                Err("pending".to_owned())
            }

            fn submit_widget(
                &self,
                widget: &str,
                _submission: &FormSubmission,
                complete: Box<dyn FnOnce(SubmitOutcome)>,
            ) {
                self.seen
                    .lock()
                    .expect("widget lock")
                    .push(widget.to_owned());
                complete(self.outcome.clone());
            }
        }

        #[derive(Clone, PartialEq)]
        struct WidgetProps {
            held: std::rc::Rc<
                std::cell::RefCell<
                    Option<dioxus::signals::SyncSignal<WorkspaceRenderContext>>,
                >,
            >,
            ctx: WorkspaceRenderContext,
        }

        fn widget_root(props: WidgetProps) -> Element {
            let live = use_signal_sync(|| props.ctx.clone());
            *props.held.borrow_mut() = Some(live);
            rsx! {
                div {}
            }
        }

        fn run(
            port: &FormPortHandle,
            widget: &str,
            submission: &FormSubmission,
        ) -> SubmitOutcome {
            let slot = Arc::new(std::sync::Mutex::new(None));
            let done = slot.clone();
            port.0.submit_widget(
                widget,
                submission,
                Box::new(move |outcome| {
                    *done.lock().expect("outcome lock") = Some(outcome);
                }),
            );
            slot.lock()
                .expect("outcome lock")
                .clone()
                .expect("completion called")
        }

        let ctx = live_form_ctx();
        let held = std::rc::Rc::new(std::cell::RefCell::new(None));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            widget_root,
            WidgetProps {
                held: held.clone(),
                ctx: ctx.clone(),
            },
        );
        dom.rebuild_to_vec();
        let mut live = held.borrow().clone().expect("live signal held");
        let submission = FormSubmission {
            key: "menu-1:record-9:0".to_owned(),
            values: Vec::new(),
            cleared: Vec::new(),
        };
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let inner = FormPortHandle(Arc::new(WidgetPort {
            seen: seen.clone(),
            outcome: SubmitOutcome::Uncertain("maybe landed".to_owned()),
        }));
        let guarded = guarded_form_port(
            inner,
            &live,
            &ctx,
            TableGrant::live_until(vec!["record.edit".to_owned()], 9_000_000_000_000),
            "frm",
        );
        assert_eq!(
            run(&guarded, "forged-widget", &submission),
            SubmitOutcome::Uncertain("maybe landed".to_owned())
        );
        assert_eq!(
            *seen.lock().expect("widget lock"),
            vec!["frm".to_owned()]
        );
        let denied_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let denied_inner = FormPortHandle(Arc::new(WidgetPort {
            seen: denied_seen.clone(),
            outcome: SubmitOutcome::Delivered,
        }));
        let denied = guarded_form_port(
            denied_inner,
            &live,
            &ctx,
            TableGrant::live_until(vec!["other.edit".to_owned()], 9_000_000_000_000),
            "frm",
        );
        assert_eq!(
            run(&denied, "forged-widget", &submission),
            SubmitOutcome::Rejected("Form is not authorized for this context".to_owned())
        );
        assert!(denied_seen.lock().expect("widget lock").is_empty());
        *live.write() = WorkspaceRenderContext::new("win-1:admin");
        assert_eq!(
            run(&guarded, "forged-widget", &submission),
            SubmitOutcome::Rejected("Render context expired".to_owned())
        );
        assert_eq!(
            *seen.lock().expect("widget lock"),
            vec!["frm".to_owned()]
        );
    }

    #[test]
    fn form_registry_rejects_forged_fields_values_and_dom_ids() {
        assert_eq!(validate_widget(&form_widget("frm")), Ok(()));
        assert_eq!(host(vec![form_widget("frm")]).validate_standalone(), Ok(()));
        let projected = page(vec![text("a")]);
        assert_eq!(host(vec![form_widget("frm")]).validate(&projected), Ok(()));
        let span = approved_grid_widget(&form_widget("frm"), 0, 4);
        assert_eq!((span.col_span, span.row_span), (4, 3));
        assert!(span.interactive);
        let mut hidden = form_widget("frm");
        if let ApprovedWidget::Form { values, .. } = &mut hidden {
            values.push(("core_salary".to_owned(), Some(FieldValueView::Number(10))));
        }
        assert!(matches!(
            validate_widget(&hidden),
            Err(ApprovedHostError::BadForm(_))
        ));
        let mut mismatch = form_widget("frm");
        if let ApprovedWidget::Form { values, .. } = &mut mismatch {
            values[0].1 = Some(FieldValueView::Number(2));
        }
        assert!(matches!(
            validate_widget(&mismatch),
            Err(ApprovedHostError::BadForm(_))
        ));
        let mut bad_dom = form_widget("frm");
        if let ApprovedWidget::Form { dom_id, .. } = &mut bad_dom {
            *dom_id = "bad dom!".to_owned();
        }
        assert!(matches!(
            validate_widget(&bad_dom),
            Err(ApprovedHostError::BadForm(_))
        ));
        let mut dup_dom = form_widget("frm");
        if let ApprovedWidget::Form { dom_id, .. } = &mut dup_dom {
            *dom_id = "table-tbl".to_owned();
        }
        assert_eq!(
            host(vec![table_widget("tbl"), dup_dom]).validate(&projected),
            Err(ApprovedHostError::Duplicate("table-tbl".to_owned()))
        );
        let mut node_clash = form_widget("frm");
        if let ApprovedWidget::Form { dom_id, .. } = &mut node_clash {
            *dom_id = "a".to_owned();
        }
        assert_eq!(
            host(vec![node_clash]).validate(&projected),
            Err(ApprovedHostError::CollidesWithNode("a".to_owned()))
        );
        assert_eq!(
            form_submitted(
                "frm",
                FormSubmission {
                    key: "menu-1:record-9:0".to_owned(),
                    values: vec![("note".to_owned(), FieldValueView::Text("x".to_owned()))],
                    cleared: Vec::new(),
                },
            ),
            ApprovedWidgetEvent::FormSubmitted {
                widget: "frm".to_owned(),
                submission: FormSubmission {
                    key: "menu-1:record-9:0".to_owned(),
                    values: vec![("note".to_owned(), FieldValueView::Text("x".to_owned()))],
                    cleared: Vec::new(),
                },
            }
        );
        let bare = host(vec![form_widget("frm")]);
        assert!(bare.form_port.is_none());
        let with_port = bare
            .clone()
            .with_form_port(FormPortHandle(Arc::new(DummyFormPort)));
        assert!(with_port.form_port.is_some());
        assert_ne!(host_stamp(&bare), host_stamp(&with_port));
        let mut refreshed = with_port.clone();
        refreshed
            .refresh(800, vec![form_widget("frm")], None)
            .unwrap();
        assert!(refreshed.form_port.is_none());
        refreshed
            .refresh_with_form_port(
                800,
                vec![form_widget("frm")],
                None,
                Some(FormPortHandle(Arc::new(DummyFormPort))),
            )
            .unwrap();
        assert!(refreshed.form_port.is_some());
    }

    fn live_form_ctx() -> WorkspaceRenderContext {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["record.edit".to_owned()],
            vec![],
            Some("admin".to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        );
        let work = work
            .with_user_id(Some("user-1".to_owned()))
            .with_company(Some("company-1".to_owned()), None, None);
        WorkspaceRenderContext::from_work(&work, 1_000).unwrap()
    }

    fn live_form_widget() -> ApprovedWidget {
        let mut widget = form_widget("frm");
        if let ApprovedWidget::Form { grant, .. } = &mut widget {
            *grant = TableGrant::live_until(vec!["record.edit".to_owned()], 9_000_000_000_000);
        }
        widget
    }

    #[derive(Clone)]
    struct FormProps {
        widget: ApprovedWidget,
        ctx: WorkspaceRenderContext,
        handler: bool,
        port: bool,
    }

    fn form_root(props: FormProps) -> Element {
        let on_event: Option<EventHandler<ApprovedWidgetEvent>> =
            props.handler.then(|| EventHandler::new(|_| {}));
        let form_port = props
            .port
            .then(|| FormPortHandle(Arc::new(DummyFormPort)));
        rsx! {
            ApprovedWidgetView {
                widget: props.widget,
                width: 1_200,
                ctx: Some(props.ctx),
                kanban_port: None::<KanbanPortHandle>,
                form_port: form_port,
                on_event: on_event,
            }
        }
    }

    #[derive(Clone)]
    struct BoundProps {
        page: WorkspacePageView,
        widget: ApprovedWidget,
        ctx: WorkspaceRenderContext,
        handler: bool,
        port: bool,
    }

    fn bound_root(props: BoundProps) -> Element {
        let mut host = ApprovedWidgetHost::new("page-main", 1_200, vec![props.widget]);
        if props.port {
            host = host.with_form_port(FormPortHandle(Arc::new(DummyFormPort)));
        }
        let on_event: Option<EventHandler<ApprovedWidgetEvent>> =
            props.handler.then(|| EventHandler::new(|_| {}));
        let on_move: Option<EventHandler<String>> = None;
        let on_action: Option<EventHandler<String>> = None;
        rsx! {
            WorkspacePageRenderer {
                page: props.page,
                cols: 4,
                max_rows: 12,
                ctx: Some(props.ctx),
                widgets: Some(host),
                on_move: on_move,
                on_action: on_action,
                on_widget_event: on_event,
            }
        }
    }

    #[test]
    fn form_handlers_bind_in_both_modes_and_stay_disabled_in_preview() {
        let ctx = live_form_ctx();
        let render = |handler: bool, port: bool| {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                form_root,
                FormProps {
                    widget: live_form_widget(),
                    ctx: ctx.clone(),
                    handler,
                    port,
                },
            );
            format!("{:?}", dom.rebuild_to_vec())
        };
        let live = render(true, true);
        let no_handler = render(false, true);
        let no_port = render(true, false);
        for text in [&live, &no_handler, &no_port] {
            assert!(text.contains("Shift note"), "{text}");
            assert!(text.contains("form-frm"), "{text}");
        }
        assert_ne!(live, no_handler);
        assert_ne!(live, no_port);
        let bound_page = page(vec![
            form_node("frm", vec!["note".to_owned()]),
            field_value("note", Some(FieldValueView::Text("first".to_owned()))),
        ]);
        let render_bound = |handler: bool, port: bool| {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                bound_root,
                BoundProps {
                    page: bound_page.clone(),
                    widget: live_form_widget(),
                    ctx: ctx.clone(),
                    handler,
                    port,
                },
            );
            format!("{:?}", dom.rebuild_to_vec())
        };
        let bound_live = render_bound(true, true);
        let bound_preview = render_bound(false, true);
        for text in [&bound_live, &bound_preview] {
            assert!(text.contains("Shift note"), "{text}");
            assert!(text.contains("form-frm"), "{text}");
        }
        assert_ne!(bound_live, bound_preview);
    }

    struct CaptureFormPort(std::sync::Arc<std::sync::Mutex<Vec<FormSubmission>>>);

    impl FormPort for CaptureFormPort {
        fn submit(&self, submission: &FormSubmission) -> Result<(), String> {
            self.0
                .lock()
                .expect("capture lock")
                .push(submission.clone());
            Ok(())
        }
    }

    #[derive(Clone, PartialEq)]
    struct HostFormPayload {
        host: ApprovedWidgetHost,
        ctx: WorkspaceRenderContext,
    }

    #[derive(Clone, PartialEq)]
    struct HostFormProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<HostFormPayload>>>>,
        initial: HostFormPayload,
    }

    fn host_form_root(props: HostFormProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        let on_event: Option<EventHandler<ApprovedWidgetEvent>> =
            Some(EventHandler::new(|_| {}));
        rsx! {
            ApprovedWidgetHostView {
                host: payload.host,
                ctx: Some(payload.ctx),
                on_event: on_event,
            }
        }
    }

    #[test]
    fn mounted_host_form_keeps_draft_when_field_removed() {
        use crate::graph_editor::render_harness::{held, Live};
        use crate::workspace_form::{FormField, FormFieldKind};

        let note = FormField::new("note", "Note", FormFieldKind::Text).required(true);
        let qty = FormField::new("qty", "Quantity", FormFieldKind::Number);
        let reviewed = FormField::new("reviewed", "Reviewed", FormFieldKind::Boolean);
        let widget = |fields: Vec<FormField>,
                      values: Vec<(String, Option<FieldValueView>)>| ApprovedWidget::Form {
            id: "frm".to_owned(),
            dom_id: "form-frm".to_owned(),
            title: "Shift note".to_owned(),
            fields,
            values,
            seed: "menu-1:record-9".to_owned(),
            presentation: FormPresentation::Inline,
            grant: TableGrant::live_until(vec!["record.edit".to_owned()], 9_000_000_000_000),
            now_ms: 0,
        };
        let before = widget(
            vec![note.clone(), qty, reviewed.clone()],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("first".to_owned())),
                ),
                ("qty".to_owned(), Some(FieldValueView::Number(99))),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
        );
        let after = widget(
            vec![note, reviewed],
            vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("first".to_owned())),
                ),
                ("reviewed".to_owned(), Some(FieldValueView::Boolean(false))),
            ],
        );
        assert_ne!(widget_stamp(&before), widget_stamp(&after));
        assert_eq!(form_key(&before), form_key(&after));
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = FormPortHandle(std::sync::Arc::new(CaptureFormPort(sent.clone())));
        let ctx = live_form_ctx();
        let host_of = |widget: ApprovedWidget| {
            ApprovedWidgetHost::new("page-main", 1_200, vec![widget]).with_form_port(port.clone())
        };
        let held = held();
        let mut live = Live::start(
            host_form_root,
            HostFormProps {
                held: held.clone(),
                initial: HostFormPayload {
                    host: host_of(before),
                    ctx: ctx.clone(),
                },
            },
            held,
        );
        assert!(live.text().contains("Quantity"), "{}", live.text());
        live.pointer("click", "form-frm-reviewed");
        live.set(HostFormPayload {
            host: host_of(after),
            ctx,
        });
        assert!(!live.text().contains("Quantity"), "{}", live.text());
        live.click("Save");
        let sent = sent.lock().expect("capture lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0].values,
            vec![
                ("note".to_owned(), FieldValueView::Text("first".to_owned())),
                ("reviewed".to_owned(), FieldValueView::Boolean(true)),
            ]
        );
    }

    #[test]
    fn stale_bound_payload_denied_on_role_or_revision_change() {
        let admin =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("admin"), Some(10_000)), 1_000)
                .unwrap();
        let viewer =
            WorkspaceRenderContext::from_work(&work_ctx(true, Some("viewer"), Some(10_000)), 1_000)
                .unwrap();
        let rev1 = page(vec![
            form_node("frm", vec!["note".to_owned()]),
            field_value("note", Some(FieldValueView::Text("first".to_owned()))),
        ]);
        let rev2 = page(vec![
            form_node("frm", vec!["note".to_owned()]),
            field_value("note", Some(FieldValueView::Text("second".to_owned()))),
        ]);
        assert_eq!(rev1.id, rev2.id);
        let stamp1 = page_stamp(&rev1);
        let stamp2 = page_stamp(&rev2);
        assert_ne!(stamp1, stamp2);
        let widget = widget_stamp(&form_widget("frm"));
        let cap = bound_capture(&admin, &stamp1, &widget);
        assert!(bound_open(&cap, &admin, &stamp1, &widget, Some(1_000)));
        assert!(!bound_open(&cap, &viewer, &stamp1, &widget, Some(1_000)));
        assert!(!bound_open(&cap, &admin.bump(), &stamp1, &widget, Some(1_000)));
        assert!(!bound_open(&cap, &admin, &stamp2, &widget, Some(1_000)));
        assert!(!bound_open(&cap, &admin, &stamp1, &widget, Some(10_000)));
        assert!(!bound_open(&cap, &admin, &stamp1, &widget, None));
        let mut refreshed = form_widget("frm");
        if let ApprovedWidget::Form { values, .. } = &mut refreshed {
            values[0].1 = Some(FieldValueView::Text("second".to_owned()));
        }
        let refreshed_stamp = widget_stamp(&refreshed);
        assert_ne!(refreshed_stamp, widget);
        assert!(bound_open(
            &cap,
            &viewer,
            &stamp2,
            &refreshed_stamp,
            Some(1_000)
        ));
    }

    #[derive(Clone)]
    struct NodeProps {
        node: WorkspaceNodeView,
    }

    fn node_root(props: NodeProps) -> Element {
        let on_action: Option<EventHandler<String>> = None;
        rsx! {
            WorkspaceNode {
                node: props.node,
                on_action: on_action,
            }
        }
    }

    #[test]
    fn forged_node_fails_closed_without_raw_values_or_links() {
        let render = |node: WorkspaceNodeView| {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                node_root,
                NodeProps { node },
            );
            format!("{:?}", dom.rebuild_to_vec())
        };
        let forged_link = render(WorkspaceNodeView::Link {
            id: "node-open".to_owned(),
            label: "Open record".to_owned(),
            url: "javascript:alert(1)".to_owned(),
            new_tab: false,
        });
        assert!(
            forged_link.contains("Workspace unavailable"),
            "{forged_link}"
        );
        assert!(!forged_link.contains("javascript"), "{forged_link}");
        assert!(!forged_link.contains("Open record"), "{forged_link}");
        assert!(!forged_link.contains("href"), "{forged_link}");
        let forged_text = render(WorkspaceNodeView::Text {
            id: "node-intro".to_owned(),
            label: Some("Hidden label".to_owned()),
            text: "RAWSECRET\u{1}".to_owned(),
        });
        assert!(
            forged_text.contains("Workspace unavailable"),
            "{forged_text}"
        );
        assert!(!forged_text.contains("RAWSECRET"), "{forged_text}");
        assert!(!forged_text.contains("Hidden label"), "{forged_text}");
        let forged_value = render(field_value(
            "node-value",
            Some(FieldValueView::Text("RAWSECRET\u{7}".to_owned())),
        ));
        assert!(!forged_value.contains("RAWSECRET"), "{forged_value}");
        let forged_id = render(WorkspaceNodeView::Text {
            id: " padded".to_owned(),
            label: None,
            text: "RAWSECRET".to_owned(),
        });
        assert!(!forged_id.contains("RAWSECRET"), "{forged_id}");
        let valid = render(text("node-intro"));
        assert!(valid.contains("Shift note"), "{valid}");
        assert!(!valid.contains("Workspace unavailable"), "{valid}");
    }

    #[test]
    fn unsupported_widget_does_not_suppress_siblings_or_leak_config() {
        use crate::workspace_chart::{Chart, Point, Series};

        #[derive(Clone, PartialEq)]
        struct HostProps {
            host: ApprovedWidgetHost,
            ctx: WorkspaceRenderContext,
        }

        fn host_root(props: HostProps) -> Element {
            rsx! {
                ApprovedWidgetHostView {
                    host: props.host,
                    ctx: Some(props.ctx),
                    on_event: Option::<EventHandler<ApprovedWidgetEvent>>::None,
                }
            }
        }

        #[derive(Clone, PartialEq)]
        struct PageHostProps {
            page: WorkspacePageView,
            host: ApprovedWidgetHost,
            ctx: WorkspaceRenderContext,
        }

        fn page_host_root(props: PageHostProps) -> Element {
            let on_move: Option<EventHandler<String>> = None;
            let on_action: Option<EventHandler<String>> = None;
            let on_widget_event: Option<EventHandler<ApprovedWidgetEvent>> = None;
            rsx! {
                WorkspacePageRenderer {
                    page: props.page,
                    cols: 4,
                    max_rows: 12,
                    ctx: Some(props.ctx),
                    widgets: Some(props.host),
                    on_move: on_move,
                    on_action: on_action,
                    on_widget_event: on_widget_event,
                }
            }
        }

        let bad_chart = Chart {
            id: "hidden-sales".to_owned(),
            title: "HiddenSalesTitle".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                Series {
                    id: "secret-series".to_owned(),
                    label: "SecretLabelXYZ".to_owned(),
                    points: vec![Point {
                        label: "HiddenCatXYZ".to_owned(),
                        value: 987_654,
                    }],
                    permission: None,
                },
                Series {
                    id: "secret-series".to_owned(),
                    label: "SecretLabelXYZ".to_owned(),
                    points: vec![Point {
                        label: "HiddenCatXYZ".to_owned(),
                        value: 987_654,
                    }],
                    permission: None,
                },
            ],
        };
        let bad_widget = ApprovedWidget::Chart {
            id: "bad".to_owned(),
            state: ChartState::Ready(bad_chart),
        };
        assert!(matches!(
            validate_widget(&bad_widget),
            Err(ApprovedHostError::BadChart(_))
        ));
        let work = erpx_client::WorkContext::new(
            true,
            vec!["sales.read".to_owned()],
            vec![],
            Some("admin".to_owned()),
            None,
            None,
            Some(9_000_000_000_000),
        )
        .with_user_id(Some("user-1".to_owned()))
        .with_company(Some("company-1".to_owned()), None, None);
        let ctx = WorkspaceRenderContext::from_work(&work, 1_000).unwrap();
        let owned = host(vec![bad_widget, chart_widget("cht")]);
        assert!(owned.validate_standalone().is_err());
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            host_root,
            HostProps {
                host: owned.clone(),
                ctx: ctx.clone(),
            },
        );
        let rendered = format!("{:?}", dom.rebuild_to_vec());
        assert!(rendered.contains("Sales"), "{rendered}");
        assert!(rendered.contains("Income"), "{rendered}");
        assert!(rendered.contains("Workspace unavailable"), "{rendered}");
        assert!(!rendered.contains("HiddenSalesTitle"), "{rendered}");
        assert!(!rendered.contains("secret-series"), "{rendered}");
        assert!(!rendered.contains("SecretLabelXYZ"), "{rendered}");
        assert!(!rendered.contains("HiddenCatXYZ"), "{rendered}");
        assert!(!rendered.contains("987654"), "{rendered}");
        assert!(!rendered.contains("duplicate id"), "{rendered}");
        let projected = page(vec![text("node-intro")]);
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            page_host_root,
            PageHostProps {
                page: projected,
                host: owned,
                ctx,
            },
        );
        let rendered = format!("{:?}", dom.rebuild_to_vec());
        assert!(rendered.contains("Shift note"), "{rendered}");
        assert!(rendered.contains("Sales"), "{rendered}");
        assert!(rendered.contains("Income"), "{rendered}");
        assert!(!rendered.contains("HiddenSalesTitle"), "{rendered}");
        assert!(!rendered.contains("secret-series"), "{rendered}");
        assert!(!rendered.contains("SecretLabelXYZ"), "{rendered}");
        assert!(!rendered.contains("HiddenCatXYZ"), "{rendered}");
        assert!(!rendered.contains("987654"), "{rendered}");
    }

    #[test]
    fn rollback_without_form_node_drops_form_widget_data_and_actions() {
        #[derive(Clone)]
        struct RollbackProps {
            page: WorkspacePageView,
            widget: ApprovedWidget,
            ctx: WorkspaceRenderContext,
        }

        fn rollback_root(props: RollbackProps) -> Element {
            let host = ApprovedWidgetHost::new("page-main", 1_200, vec![props.widget])
                .with_form_port(FormPortHandle(Arc::new(DummyFormPort)));
            let on_event: Option<EventHandler<ApprovedWidgetEvent>> =
                Some(EventHandler::new(|_| {}));
            let on_move: Option<EventHandler<String>> = None;
            let on_action: Option<EventHandler<String>> = None;
            rsx! {
                WorkspacePageRenderer {
                    page: props.page,
                    cols: 4,
                    max_rows: 12,
                    ctx: Some(props.ctx),
                    widgets: Some(host),
                    on_move: on_move,
                    on_action: on_action,
                    on_widget_event: on_event,
                }
            }
        }

        let rolled = page(vec![field_value(
            "note",
            Some(FieldValueView::Text("rolled-back-value".to_owned())),
        )]);
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            rollback_root,
            RollbackProps {
                page: rolled,
                widget: live_form_widget(),
                ctx: live_form_ctx(),
            },
        );
        let rendered = format!("{:?}", dom.rebuild_to_vec());
        assert!(rendered.contains("rolled-back-value"), "{rendered}");
        assert!(!rendered.contains("form-frm"), "{rendered}");
        assert!(!rendered.contains("Shift note"), "{rendered}");
        assert!(!rendered.contains("first"), "{rendered}");
    }

    #[derive(Clone, PartialEq)]
    struct RevisionPayload {
        document: WorkspaceDocumentView,
        host: ApprovedWidgetHost,
        ctx: WorkspaceRenderContext,
    }

    #[derive(Clone, PartialEq)]
    struct RevisionProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<RevisionPayload>>>>,
        initial: RevisionPayload,
    }

    fn revision_root(props: RevisionProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            WorkspaceRenderer {
                document: payload.document,
                cols: 4,
                max_rows: 12,
                ctx: Some(payload.ctx),
                widgets: Some(payload.host),
                on_move: Option::<EventHandler<String>>::None,
                on_action: Option::<EventHandler<String>>::None,
                on_widget_event: Some(EventHandler::new(|_| {})),
            }
        }
    }

    #[test]
    fn revision_replacement_remounts_page_and_discards_form_draft() {
        use crate::graph_editor::render_harness::{held, Live};
        use crate::workspace_form::{FormField, FormFieldKind};

        let widget = || ApprovedWidget::Form {
            id: "frm".to_owned(),
            dom_id: "form-frm".to_owned(),
            title: "Shift note".to_owned(),
            fields: vec![
                FormField::new("note", "Note", FormFieldKind::Text).required(true),
                FormField::new("reviewed", "Reviewed", FormFieldKind::Boolean),
            ],
            values: vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("first".to_owned())),
                ),
                (
                    "reviewed".to_owned(),
                    Some(FieldValueView::Boolean(false)),
                ),
            ],
            seed: "menu-1:record-9".to_owned(),
            presentation: FormPresentation::Inline,
            grant: TableGrant::live_until(
                vec!["record.edit".to_owned()],
                9_000_000_000_000,
            ),
            now_ms: 0,
        };
        let document = |version: i64, note: &str| WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version,
            pages: vec![page(vec![
                form_node("frm", vec!["note".to_owned()]),
                field_value("note", Some(FieldValueView::Text(note.to_owned()))),
            ])],
        };
        let ctx = live_form_ctx();
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = FormPortHandle(std::sync::Arc::new(CaptureFormPort(sent.clone())));
        let host = ApprovedWidgetHost::new("page-main", 1_200, vec![widget()])
            .with_form_port(port);
        let first = document(1, "first");
        let second = document(2, "second");
        assert_eq!(first.pages[0].id, second.pages[0].id);
        assert_ne!(page_stamp(&first.pages[0]), page_stamp(&second.pages[0]));
        let held = held();
        let mut live = Live::start(
            revision_root,
            RevisionProps {
                held: held.clone(),
                initial: RevisionPayload {
                    document: first,
                    host: host.clone(),
                    ctx: ctx.clone(),
                },
            },
            held,
        );
        assert!(live.text().contains("Save"), "{}", live.text());
        live.pointer("click", "form-frm-reviewed");
        live.click("Save");
        {
            let sent = sent.lock().expect("capture lock");
            assert_eq!(sent.len(), 1);
            assert_eq!(
                sent[0]
                    .values
                    .iter()
                    .find(|(id, _)| id == "reviewed")
                    .map(|(_, value)| value.clone()),
                Some(FieldValueView::Boolean(true))
            );
        }
        live.set(RevisionPayload {
            document: second,
            host,
            ctx,
        });
        assert!(live.text().contains("second"), "{}", live.text());
        assert!(live.text().contains("Save"), "{}", live.text());
        live.click("Save");
        let sent = sent.lock().expect("capture lock");
        assert_eq!(sent.len(), 2);
        assert_eq!(
            sent[1]
                .values
                .iter()
                .find(|(id, _)| id == "reviewed")
                .map(|(_, value)| value.clone()),
            Some(FieldValueView::Boolean(false))
        );
    }

    #[derive(Clone, PartialEq)]
    struct DirectPayload {
        page: WorkspacePageView,
        host: ApprovedWidgetHost,
        ctx: WorkspaceRenderContext,
    }

    #[derive(Clone, PartialEq)]
    struct DirectProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<DirectPayload>>>>,
        initial: DirectPayload,
    }

    fn direct_root(props: DirectProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        rsx! {
            WorkspacePageRenderer {
                page: payload.page,
                cols: 4,
                max_rows: 12,
                ctx: Some(payload.ctx),
                widgets: Some(payload.host),
                on_move: Option::<EventHandler<String>>::None,
                on_action: Option::<EventHandler<String>>::None,
                on_widget_event: Some(EventHandler::new(|_| {})),
            }
        }
    }

    #[test]
    fn direct_page_rebinds_bound_form_on_page_revision_change() {
        use crate::graph_editor::render_harness::{held, Live};
        use crate::workspace_form::{FormField, FormFieldKind};

        let widget = ApprovedWidget::Form {
            id: "frm".to_owned(),
            dom_id: "form-frm".to_owned(),
            title: "Shift note".to_owned(),
            fields: vec![
                FormField::new("note", "Note", FormFieldKind::Text).required(true),
                FormField::new("reviewed", "Reviewed", FormFieldKind::Boolean),
            ],
            values: vec![
                (
                    "note".to_owned(),
                    Some(FieldValueView::Text("first".to_owned())),
                ),
                (
                    "reviewed".to_owned(),
                    Some(FieldValueView::Boolean(false)),
                ),
            ],
            seed: "menu-1:record-9".to_owned(),
            presentation: FormPresentation::Inline,
            grant: TableGrant::live_until(
                vec!["record.edit".to_owned()],
                9_000_000_000_000,
            ),
            now_ms: 0,
        };
        let page = |note: &str| {
            page(vec![
                form_node("frm", vec!["note".to_owned()]),
                field_value("note", Some(FieldValueView::Text(note.to_owned()))),
            ])
        };
        let ctx = live_form_ctx();
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = FormPortHandle(std::sync::Arc::new(CaptureFormPort(sent.clone())));
        let host = ApprovedWidgetHost::new("page-main", 1_200, vec![widget]).with_form_port(port);
        let held = held();
        let mut live = Live::start(
            direct_root,
            DirectProps {
                held: held.clone(),
                initial: DirectPayload {
                    page: page("first"),
                    host: host.clone(),
                    ctx: ctx.clone(),
                },
            },
            held,
        );
        assert!(live.text().contains("Save"), "{}", live.text());
        live.pointer("click", "form-frm-reviewed");
        live.set(DirectPayload {
            page: page("second"),
            host,
            ctx,
        });
        assert!(live.text().contains("second"), "{}", live.text());
        assert!(live.text().contains("Save"), "{}", live.text());
        live.click("Save");
        let sent = sent.lock().expect("capture lock");
        assert_eq!(sent.len(), 1);
        assert_eq!(
            sent[0]
                .values
                .iter()
                .find(|(id, _)| id == "reviewed")
                .map(|(_, value)| value.clone()),
            Some(FieldValueView::Boolean(false))
        );
        assert_eq!(
            sent[0]
                .values
                .iter()
                .find(|(id, _)| id == "note")
                .map(|(_, value)| value.clone()),
            Some(FieldValueView::Text("first".to_owned()))
        );
    }

    #[derive(Clone)]
    struct PreviewProps {
        document: WorkspaceDocumentView,
    }

    fn preview_root(props: PreviewProps) -> Element {
        rsx! {
            WorkspaceDraftPreview {
                document: props.document,
                width: 360,
                max_rows: 12,
            }
        }
    }

    #[test]
    fn draft_preview_renders_synthetic_nodes_without_link_targets() {
        let document = WorkspaceDocumentView {
            id: "draft-main".to_owned(),
            title: "Draft".to_owned(),
            version: 1,
            pages: vec![page(vec![
                section("s1"),
                text("t1"),
                link("l1"),
                form_node("frm", vec!["note".to_owned()]),
                field_value("note", Some(FieldValueView::Text("first".to_owned()))),
            ])],
        };
        let render = |document: WorkspaceDocumentView| {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                preview_root,
                PreviewProps { document },
            );
            format!("{:?}", dom.rebuild_to_vec())
        };
        let rendered = render(document.clone());
        assert!(rendered.contains("Draft"), "{rendered}");
        assert!(rendered.contains("Details"), "{rendered}");
        assert!(rendered.contains("Shift note"), "{rendered}");
        assert!(rendered.contains("first"), "{rendered}");
        assert!(rendered.contains("Open record"), "{rendered}");
        assert!(rendered.contains("repeat(4,minmax(0,1fr))"), "{rendered}");
        assert!(!rendered.contains("/menus/shift"), "{rendered}");
        let mut invalid = document;
        invalid.version = 0;
        let rejected = render(invalid);
        assert!(rejected.contains("Invalid workspace document"), "{rejected}");
        assert!(!rejected.contains("Shift note"), "{rejected}");
    }
}
