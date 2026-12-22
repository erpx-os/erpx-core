use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use dioxus::prelude::*;
use erpx_contracts::workspace::{MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_TEXT_CHARS};

use crate::workspace_editor::{breakpoint_for_width, WorkspaceBreakpoint};
use crate::workspace_form::dom_id_ok;
use crate::workspace_form::FormFieldKind as ColumnKind;
use crate::workspace_renderer::{FieldValueView, WorkspaceRenderContext};

pub use crate::workspace_form::FormFieldKind;

pub const MAX_COLUMNS: usize = 64;
pub const MAX_ROWS: usize = 1024;
pub const MAX_FILTERS: usize = 64;
pub const MIN_PAGE_SIZE: usize = 1;
pub const MAX_PAGE_SIZE: usize = 200;
pub const DEFAULT_PAGE_SIZE: usize = 25;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableColumn {
    pub id: String,
    pub label: String,
    pub kind: ColumnKind,
    pub visible: bool,
    pub sortable: bool,
    pub filterable: bool,
    pub exportable: bool,
    pub hide_compact: bool,
    pub permission: Option<String>,
}

impl TableColumn {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: ColumnKind) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            kind,
            visible: true,
            sortable: true,
            filterable: true,
            exportable: false,
            hide_compact: false,
            permission: None,
        }
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }

    pub fn filterable(mut self, filterable: bool) -> Self {
        self.filterable = filterable;
        self
    }

    pub fn exportable(mut self, exportable: bool) -> Self {
        self.exportable = exportable;
        self
    }

    pub fn hide_compact(mut self, hide_compact: bool) -> Self {
        self.hide_compact = hide_compact;
        self
    }

    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }

    pub fn shown_at(&self, breakpoint: WorkspaceBreakpoint) -> bool {
        self.visible && !(self.hide_compact && breakpoint == WorkspaceBreakpoint::Compact)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub id: String,
    pub values: Vec<(String, Option<FieldValueView>)>,
    pub permission: Option<String>,
}

impl TableRow {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            values: Vec::new(),
            permission: None,
        }
    }

    pub fn value(mut self, column: impl Into<String>, value: FieldValueView) -> Self {
        self.values.push((column.into(), Some(value)));
        self
    }

    pub fn empty(mut self, column: impl Into<String>) -> Self {
        self.values.push((column.into(), None));
        self
    }

    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }

    pub fn get(&self, column: &str) -> Option<&FieldValueView> {
        self.values
            .iter()
            .find(|(id, _)| id == column)
            .and_then(|(_, value)| value.as_ref())
    }

    pub fn is_empty(&self, column: &str) -> bool {
        self.get(column).is_none()
    }
}

pub fn cell_text(value: Option<&FieldValueView>) -> String {
    value.map_or_else(|| "—".to_owned(), FieldValueView::display)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableGrant {
    permissions: Vec<String>,
    valid: bool,
    expires_at: Option<i64>,
    user_id: Option<String>,
    company_id: Option<String>,
    role: Option<String>,
    branch_slug: Option<String>,
    department_slug: Option<String>,
    scope_key: Option<String>,
}

fn work_company(work: &erpx_client::WorkContext) -> Option<&str> {
    work.company_id().or_else(|| work.company_slug())
}

impl TableGrant {
    pub fn new(permissions: Vec<String>, valid: bool, expires_at: Option<i64>) -> Self {
        Self {
            permissions,
            valid,
            expires_at,
            user_id: None,
            company_id: None,
            role: None,
            branch_slug: None,
            department_slug: None,
            scope_key: None,
        }
    }

    pub fn scope_key(mut self, scope_key: impl Into<String>) -> Self {
        self.scope_key = Some(scope_key.into());
        self
    }

    pub fn live(permissions: Vec<String>) -> Self {
        Self::new(permissions, true, None)
    }

    pub fn live_until(permissions: Vec<String>, expires_at: i64) -> Self {
        Self::new(permissions, true, Some(expires_at))
    }

    pub fn dead() -> Self {
        Self::new(Vec::new(), false, None)
    }

    pub fn from_work(work: &erpx_client::WorkContext, now_ms: i64) -> Option<Self> {
        let expires_at = work.expires_at()?;
        if !work.valid() || expires_at <= now_ms {
            return None;
        }
        let company = work_company(work);
        Some(Self {
            permissions: work.permissions().to_vec(),
            valid: true,
            expires_at: Some(expires_at),
            user_id: work.user_id().map(str::to_owned),
            company_id: company.map(str::to_owned),
            role: work.role().map(str::to_owned),
            branch_slug: work.branch_slug().map(str::to_owned),
            department_slug: work.department_slug().map(str::to_owned),
            scope_key: company.map(str::to_owned),
        })
    }

    pub fn matches_work(&self, work: &erpx_client::WorkContext, now_ms: i64) -> bool {
        if !self.is_live(now_ms)
            || !work.valid()
            || self.expires_at != work.expires_at()
            || !work.expires_at().is_some_and(|expires| expires > now_ms)
            || self.permissions.as_slice() != work.permissions()
        {
            return false;
        }
        let company = work_company(work);
        let exact = self.user_id.as_deref() == work.user_id()
            && self.company_id.as_deref() == company
            && self.role.as_deref() == work.role()
            && self.branch_slug.as_deref() == work.branch_slug()
            && self.department_slug.as_deref() == work.department_slug();
        if exact && self.scope_key.as_deref() == company {
            return true;
        }
        let consistent = (self.user_id.is_none() || self.user_id.as_deref() == work.user_id())
            && (self.company_id.is_none() || self.company_id.as_deref() == company)
            && (self.role.is_none() || self.role.as_deref() == work.role())
            && (self.branch_slug.is_none()
                || self.branch_slug.as_deref() == work.branch_slug())
            && (self.department_slug.is_none()
                || self.department_slug.as_deref() == work.department_slug());
        let populated = work.user_id().is_some_and(|value| !value.trim().is_empty())
            && company.is_some_and(|value| !value.trim().is_empty())
            && work.role().is_some_and(|value| !value.trim().is_empty())
            && work.branch_slug().is_some_and(|value| !value.trim().is_empty())
            && work
                .department_slug()
                .is_some_and(|value| !value.trim().is_empty());
        (exact || (consistent && populated))
            && WorkspaceRenderContext::from_work(work, now_ms)
                .is_some_and(|ctx| self.scope_key.as_deref() == Some(ctx.scope()))
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn valid(&self) -> bool {
        self.valid
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.expires_at
    }

    pub fn is_live(&self, now_ms: i64) -> bool {
        self.valid && self.expires_at.is_none_or(|expires| expires > now_ms)
    }

    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn allows(&self, permission: Option<&str>) -> bool {
        permission.is_none_or(|held| self.has(held))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    Schema(String),
    EmptyId,
    Duplicate(String),
    TooManyColumns,
    TooManyRows,
    Unknown(String),
    Hidden(String),
    Denied(String),
    NotSortable(String),
    NotFilterable(String),
    NotExportable(String),
    Mismatch(String),
    EmptyExport,
    StaleCursor,
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", table_error_copy(self))
    }
}

impl std::error::Error for TableError {}

pub fn table_error_copy(error: &TableError) -> String {
    match error {
        TableError::Schema(message) => message.clone(),
        TableError::EmptyId => "Column or row id is empty.".to_owned(),
        TableError::Duplicate(id) => format!("Duplicate id: {id}."),
        TableError::TooManyColumns => "Table has too many columns.".to_owned(),
        TableError::TooManyRows => "Table has too many rows.".to_owned(),
        TableError::Unknown(id) => format!("Unknown column: {id}."),
        TableError::Hidden(id) => format!("Column is not shown: {id}."),
        TableError::Denied(id) => format!("Column is not available for this role: {id}."),
        TableError::NotSortable(id) => format!("Column cannot be sorted: {id}."),
        TableError::NotFilterable(id) => format!("Column cannot be filtered: {id}."),
        TableError::NotExportable(id) => format!("Column cannot be exported: {id}."),
        TableError::Mismatch(id) => format!("Filter value type does not match column {id}."),
        TableError::EmptyExport => "Choose at least one column to export.".to_owned(),
        TableError::StaleCursor => "Pagination changed. Return to the first page.".to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableFilter {
    Text {
        column: String,
        needle: String,
    },
    NumberEq {
        column: String,
        value: i64,
    },
    NumberRange {
        column: String,
        min: Option<i64>,
        max: Option<i64>,
    },
    BoolEq {
        column: String,
        value: bool,
    },
    IsEmpty {
        column: String,
    },
    IsPresent {
        column: String,
    },
}

impl TableFilter {
    pub fn text(column: impl Into<String>, needle: impl Into<String>) -> Self {
        Self::Text {
            column: column.into(),
            needle: needle.into(),
        }
    }

    pub fn number(column: impl Into<String>, value: i64) -> Self {
        Self::NumberEq {
            column: column.into(),
            value,
        }
    }

    pub fn range(column: impl Into<String>, min: Option<i64>, max: Option<i64>) -> Self {
        Self::NumberRange {
            column: column.into(),
            min,
            max,
        }
    }

    pub fn boolean(column: impl Into<String>, value: bool) -> Self {
        Self::BoolEq {
            column: column.into(),
            value,
        }
    }

    pub fn empty(column: impl Into<String>) -> Self {
        Self::IsEmpty {
            column: column.into(),
        }
    }

    pub fn present(column: impl Into<String>) -> Self {
        Self::IsPresent {
            column: column.into(),
        }
    }

    pub fn column(&self) -> &str {
        match self {
            Self::Text { column, .. }
            | Self::NumberEq { column, .. }
            | Self::NumberRange { column, .. }
            | Self::BoolEq { column, .. }
            | Self::IsEmpty { column }
            | Self::IsPresent { column } => column,
        }
    }

    pub fn validate(&self, column: &TableColumn) -> Result<(), TableError> {
        let ok = match self {
            Self::Text { .. } => column.kind == ColumnKind::Text,
            Self::NumberEq { .. } | Self::NumberRange { .. } => column.kind == ColumnKind::Number,
            Self::BoolEq { .. } => column.kind == ColumnKind::Boolean,
            Self::IsEmpty { .. } | Self::IsPresent { .. } => true,
        };
        if ok {
            Ok(())
        } else {
            Err(TableError::Mismatch(column.id.clone()))
        }
    }

    pub fn matches(&self, row: &TableRow) -> bool {
        let value = row.get(self.column());
        match self {
            Self::Text { needle, .. } => match value {
                Some(FieldValueView::Text(text)) => {
                    text.to_lowercase().contains(&needle.to_lowercase())
                }
                Some(other) => other
                    .display()
                    .to_lowercase()
                    .contains(&needle.to_lowercase()),
                None => needle.trim().is_empty(),
            },
            Self::NumberEq { value: wanted, .. } => {
                matches!(value, Some(FieldValueView::Number(actual)) if actual == wanted)
            }
            Self::NumberRange { min, max, .. } => match value {
                Some(FieldValueView::Number(actual)) => {
                    min.is_none_or(|low| *actual >= low) && max.is_none_or(|high| *actual <= high)
                }
                _ => false,
            },
            Self::BoolEq { value: wanted, .. } => {
                matches!(value, Some(FieldValueView::Boolean(actual)) if actual == wanted)
            }
            Self::IsEmpty { .. } => value.is_none(),
            Self::IsPresent { .. } => value.is_some(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortDir {
    #[default]
    Asc,
    Desc,
}

impl SortDir {
    pub fn toggled(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Asc => "ascending",
            Self::Desc => "descending",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSort {
    pub column: String,
    pub dir: SortDir,
}

impl TableSort {
    pub fn new(column: impl Into<String>, dir: SortDir) -> Self {
        Self {
            column: column.into(),
            dir,
        }
    }

    pub fn asc(column: impl Into<String>) -> Self {
        Self::new(column, SortDir::Asc)
    }

    pub fn desc(column: impl Into<String>) -> Self {
        Self::new(column, SortDir::Desc)
    }
}

pub fn cmp_values(left: Option<&FieldValueView>, right: Option<&FieldValueView>) -> Ordering {
    match (left, right) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(a), Some(b)) => cmp_some(a, b),
    }
}

fn cmp_some(left: &FieldValueView, right: &FieldValueView) -> Ordering {
    match (left, right) {
        (FieldValueView::Number(a), FieldValueView::Number(b)) => a.cmp(b),
        (FieldValueView::Boolean(a), FieldValueView::Boolean(b)) => a.cmp(b),
        (FieldValueView::Text(a), FieldValueView::Text(b)) => a
            .to_lowercase()
            .cmp(&b.to_lowercase())
            .then_with(|| a.cmp(b)),
        _ => kind_rank(left)
            .cmp(&kind_rank(right))
            .then_with(|| left.display().cmp(&right.display())),
    }
}

fn kind_rank(value: &FieldValueView) -> u8 {
    match value {
        FieldValueView::Text(_) => 0,
        FieldValueView::Number(_) => 1,
        FieldValueView::Boolean(_) => 2,
    }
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
        && !value.chars().any(char::is_whitespace)
}

fn label_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && bounded(value, MAX_LABEL_CHARS)
}

fn kind_ok(kind: ColumnKind, value: &FieldValueView) -> bool {
    matches!(
        (kind, value),
        (ColumnKind::Text, FieldValueView::Text(_))
            | (ColumnKind::Number, FieldValueView::Number(_))
            | (ColumnKind::Boolean, FieldValueView::Boolean(_))
    )
}

fn live_now(prop_ms: i64, dynamic_ms: Option<i64>) -> i64 {
    dynamic_ms.map_or(prop_ms, |now| now.max(prop_ms))
}

fn dispatch_now(prop_ms: i64) -> i64 {
    live_now(prop_ms, erpx_client::now_ms())
}

fn scope_fields(grant: &TableGrant) -> [Option<&str>; 6] {
    [
        grant.user_id.as_deref(),
        grant.company_id.as_deref(),
        grant.role.as_deref(),
        grant.branch_slug.as_deref(),
        grant.department_slug.as_deref(),
        grant.scope_key.as_deref(),
    ]
}

fn push_scope_field(out: &mut String, value: Option<&str>) {
    match value {
        None => out.push_str("-1:"),
        Some(text) => {
            out.push_str(&text.len().to_string());
            out.push(':');
            out.push_str(text);
        }
    }
}

fn grant_stamp(grant: &TableGrant) -> String {
    let mut out = String::new();
    out.push_str(if grant.valid { "1;" } else { "0;" });
    match grant.expires_at {
        None => out.push_str("N;"),
        Some(value) => {
            out.push_str("S");
            out.push_str(&value.to_string());
            out.push(';');
        }
    }
    out.push_str(&grant.permissions.len().to_string());
    out.push(';');
    for permission in &grant.permissions {
        out.push_str(&permission.len().to_string());
        out.push(':');
        out.push_str(permission);
    }
    out.push(';');
    for field in scope_fields(grant) {
        push_scope_field(&mut out, field);
    }
    out
}

fn grant_scope(grant: &TableGrant) -> String {
    let mut out = String::new();
    for field in scope_fields(grant) {
        push_scope_field(&mut out, field);
    }
    out
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn scope_hash(grant: &TableGrant) -> u64 {
    let mut out = grant_scope(grant);
    out.push_str(if grant.valid { "1;" } else { "0;" });
    out.push_str(&grant.permissions.len().to_string());
    out.push(';');
    for permission in &grant.permissions {
        out.push_str(&permission.len().to_string());
        out.push(':');
        out.push_str(permission);
    }
    hash_bytes(out.as_bytes())
}

fn view_hash(filters: &[TableFilter], sort: Option<&TableSort>) -> u64 {
    let mut out = String::new();
    match sort {
        None => out.push_str("-1:"),
        Some(sort) => {
            push_scope_field(&mut out, Some(&sort.column));
            out.push_str(match sort.dir {
                SortDir::Asc => "asc;",
                SortDir::Desc => "desc;",
            });
        }
    }
    out.push_str(&filters.len().to_string());
    out.push(';');
    for filter in filters {
        let text = format!("{filter:?}");
        out.push_str(&text.len().to_string());
        out.push(':');
        out.push_str(&text);
    }
    hash_bytes(out.as_bytes())
}

fn source_epoch(columns: &[TableColumn], rows: &[TableRow]) -> u64 {
    let mut out = String::new();
    out.push_str(&columns.len().to_string());
    out.push(';');
    for column in columns {
        let text = format!("{column:?}");
        out.push_str(&text.len().to_string());
        out.push(':');
        out.push_str(&text);
    }
    out.push_str(&rows.len().to_string());
    out.push(';');
    for row in rows {
        let text = format!("{row:?}");
        out.push_str(&text.len().to_string());
        out.push(':');
        out.push_str(&text);
    }
    hash_bytes(out.as_bytes())
}

pub fn page_size_ok(size: usize) -> usize {
    if size == 0 {
        DEFAULT_PAGE_SIZE
    } else {
        size.clamp(MIN_PAGE_SIZE, MAX_PAGE_SIZE)
    }
}

fn schema_error(columns: &[TableColumn], rows: &[TableRow]) -> Option<TableError> {
    if columns.len() > MAX_COLUMNS {
        return Some(TableError::TooManyColumns);
    }
    if rows.len() > MAX_ROWS {
        return Some(TableError::TooManyRows);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for column in columns {
        if !id_ok(&column.id) {
            return Some(TableError::Schema("column id is invalid".to_owned()));
        }
        if !seen.insert(column.id.as_str()) {
            return Some(TableError::Duplicate(column.id.clone()));
        }
        if !label_ok(&column.label) {
            return Some(TableError::Schema(format!(
                "column {} label is invalid",
                column.id
            )));
        }
        if let Some(permission) = column.permission.as_deref() {
            if permission.trim().is_empty() || !bounded(permission, MAX_ID_CHARS) {
                return Some(TableError::Schema(format!(
                    "column {} permission is invalid",
                    column.id
                )));
            }
        }
    }
    let mut seen_rows: BTreeSet<&str> = BTreeSet::new();
    for row in rows {
        if !id_ok(&row.id) {
            return Some(TableError::Schema("row id is invalid".to_owned()));
        }
        if !seen_rows.insert(row.id.as_str()) {
            return Some(TableError::Duplicate(row.id.clone()));
        }
        let mut seen_values: BTreeSet<&str> = BTreeSet::new();
        for (column_id, value) in &row.values {
            let Some(column) = columns.iter().find(|column| &column.id == column_id) else {
                return Some(TableError::Unknown(column_id.clone()));
            };
            if !seen_values.insert(column_id.as_str()) {
                return Some(TableError::Duplicate(column_id.clone()));
            }
            if let Some(current) = value {
                if !kind_ok(column.kind, current) {
                    return Some(TableError::Mismatch(column_id.clone()));
                }
                if let FieldValueView::Text(text) = current {
                    if !bounded(text, MAX_TEXT_CHARS) {
                        return Some(TableError::Schema(format!(
                            "row {} value is invalid",
                            row.id
                        )));
                    }
                }
            }
        }
    }
    None
}

fn project(
    columns: &[TableColumn],
    rows: &[TableRow],
    grant: &TableGrant,
    now_ms: Option<i64>,
) -> (Vec<TableColumn>, Vec<TableRow>) {
    if !grant.valid() || now_ms.is_some_and(|now| !grant.is_live(now)) {
        return (Vec::new(), Vec::new());
    }
    let kept: Vec<TableColumn> = columns
        .iter()
        .filter(|column| column.visible && grant.allows(column.permission.as_deref()))
        .cloned()
        .collect();
    let ids: BTreeSet<&str> = kept.iter().map(|column| column.id.as_str()).collect();
    let kept_rows = rows
        .iter()
        .filter(|row| grant.allows(row.permission.as_deref()))
        .map(|row| TableRow {
            id: row.id.clone(),
            values: row
                .values
                .iter()
                .filter(|(column, _)| ids.contains(column.as_str()))
                .cloned()
                .collect(),
            permission: row.permission.clone(),
        })
        .collect();
    (kept, kept_rows)
}

#[derive(Clone, Debug, PartialEq)]
struct Source {
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    grant: TableGrant,
    page_size: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableCursor {
    pub epoch: u64,
    pub page: usize,
    pub page_size: usize,
    pub scope: u64,
    pub identity: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TablePageKey {
    First,
    Prev,
    Next,
    Last,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableRefreshReport {
    pub revoked_rows: Vec<String>,
    pub dropped_filters: Vec<String>,
    pub sort_cleared: bool,
    pub page_clamped: bool,
    pub visible_rows: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TableState {
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    grant: TableGrant,
    filters: Vec<TableFilter>,
    sort: Option<TableSort>,
    page: usize,
    page_size: usize,
    breakpoint: WorkspaceBreakpoint,
    revision: u64,
    query_epoch: u64,
    source: Source,
}

impl TableState {
    pub fn new(
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        grant: TableGrant,
        page_size: usize,
    ) -> Result<Self, TableError> {
        if let Some(error) = schema_error(&columns, &rows) {
            return Err(error);
        }
        let page_size = page_size_ok(page_size);
        let (columns, rows) = project(&columns, &rows, &grant, None);
        let source = Source {
            columns: columns.clone(),
            rows: rows.clone(),
            grant: grant.clone(),
            page_size,
        };
        let epoch = source_epoch(&columns, &rows);
        Ok(Self {
            columns,
            rows,
            grant,
            filters: Vec::new(),
            sort: None,
            page: 0,
            page_size,
            breakpoint: WorkspaceBreakpoint::Wide,
            revision: 0,
            query_epoch: epoch,
            source,
        })
    }

    pub fn columns(&self) -> &[TableColumn] {
        &self.columns
    }

    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }

    pub fn grant(&self) -> &TableGrant {
        &self.grant
    }

    pub fn filters(&self) -> &[TableFilter] {
        &self.filters
    }

    pub fn sort(&self) -> Option<&TableSort> {
        self.sort.as_ref()
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn page_size(&self) -> usize {
        self.page_size
    }

    pub fn breakpoint(&self) -> WorkspaceBreakpoint {
        self.breakpoint
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn is_stale(&self, base_revision: u64) -> bool {
        self.revision < base_revision
    }

    pub fn query_epoch(&self) -> u64 {
        self.query_epoch
    }

    fn bump_query(&mut self) {
        self.query_epoch = self.query_epoch.saturating_add(1);
        self.page = 0;
    }

    pub fn set_breakpoint(&mut self, breakpoint: WorkspaceBreakpoint) -> bool {
        if self.breakpoint == breakpoint {
            return false;
        }
        self.breakpoint = breakpoint;
        let before = self.filters.len();
        let visible = |id: &str| {
            self.columns
                .iter()
                .any(|column| column.id == id && column.shown_at(breakpoint))
        };
        self.filters.retain(|filter| visible(filter.column()));
        let dropped = self.filters.len() != before;
        let sort_dropped = self.sort.as_ref().is_some_and(|sort| !visible(&sort.column));
        if sort_dropped {
            self.sort = None;
        }
        if dropped || sort_dropped {
            self.bump_query();
            self.revision = self.revision.saturating_add(1);
        }
        true
    }

    fn stamp(&self) -> Vec<String> {
        let mut stamp = vec![
            self.revision.to_string(),
            self.query_epoch.to_string(),
            grant_stamp(&self.grant),
            format!("{:?}", self.breakpoint),
            self.page.to_string(),
            self.page_size.to_string(),
            self.sort.as_ref().map_or_else(
                || "-".to_owned(),
                |sort| format!("{}|{:?}", sort.column, sort.dir),
            ),
        ];
        stamp.extend(
            self.filters
                .iter()
                .map(|filter| format!("{filter:?}")),
        );
        stamp.extend(self.columns.iter().map(|column| {
            format!(
                "{}|{}|{:?}|{}|{}|{}|{}|{}|{}",
                column.id,
                column.label,
                column.kind,
                column.visible,
                column.sortable,
                column.filterable,
                column.exportable,
                column.hide_compact,
                column.permission.as_deref().unwrap_or("-"),
            )
        }));
        stamp.extend(
            self.rows
                .iter()
                .map(|row| format!("{}|{}", row.id, row.permission.as_deref().unwrap_or("-"))),
        );
        stamp
    }

    fn matches_stamp(&self, stamp: &[String]) -> bool {
        stamp == self.stamp().as_slice()
    }

    fn matches_source(
        &self,
        columns: &[TableColumn],
        rows: &[TableRow],
        grant: &TableGrant,
        page_size: usize,
        now_ms: i64,
    ) -> bool {
        let (columns, rows) = project(columns, rows, grant, Some(now_ms));
        Source {
            columns,
            rows,
            grant: grant.clone(),
            page_size: page_size_ok(page_size),
        } == self.source
    }

    fn column(&self, id: &str) -> Option<&TableColumn> {
        self.columns.iter().find(|column| column.id == id)
    }

    fn column_authorized(&self, column: &TableColumn, now_ms: i64) -> bool {
        self.grant.is_live(now_ms) && self.grant.allows(column.permission.as_deref())
    }

    fn guard_shown(&self, id: &str, now_ms: i64) -> Result<&TableColumn, TableError> {
        let column = self
            .column(id)
            .ok_or_else(|| TableError::Unknown(id.to_owned()))?;
        if !self.column_authorized(column, now_ms) {
            return Err(TableError::Denied(id.to_owned()));
        }
        if !column.shown_at(self.breakpoint) {
            return Err(TableError::Hidden(id.to_owned()));
        }
        Ok(column)
    }

    pub fn displayed_columns(&self, now_ms: i64) -> Vec<TableColumn> {
        self.columns
            .iter()
            .filter(|column| {
                self.column_authorized(column, now_ms) && column.shown_at(self.breakpoint)
            })
            .cloned()
            .collect()
    }

    pub fn displayed_ids(&self, now_ms: i64) -> Vec<String> {
        self.displayed_columns(now_ms)
            .iter()
            .map(|column| column.id.clone())
            .collect()
    }

    pub fn is_displayed(&self, id: &str, now_ms: i64) -> bool {
        self.displayed_ids(now_ms).iter().any(|shown| shown == id)
    }

    pub fn visible_rows(&self, now_ms: i64) -> Vec<TableRow> {
        self.rows
            .iter()
            .filter(|row| {
                self.grant.is_live(now_ms) && self.grant.allows(row.permission.as_deref())
            })
            .cloned()
            .collect()
    }

    pub fn visible_ids(&self, now_ms: i64) -> Vec<String> {
        self.visible_rows(now_ms)
            .iter()
            .map(|row| row.id.clone())
            .collect()
    }

    pub fn row_visible(&self, row_id: &str, now_ms: i64) -> bool {
        self.ordered_rows(now_ms).iter().any(|row| row.id == row_id)
    }

    pub fn filtered_rows(&self, now_ms: i64) -> Vec<TableRow> {
        self.visible_rows(now_ms)
            .into_iter()
            .filter(|row| {
                self.filters
                    .iter()
                    .filter(|filter| self.filter_ok(filter, now_ms))
                    .all(|filter| filter.matches(row))
            })
            .collect()
    }

    pub fn ordered_rows(&self, now_ms: i64) -> Vec<TableRow> {
        let mut ordered = self.filtered_rows(now_ms);
        if let Some(sort) = self.sort.as_ref().filter(|sort| self.sort_ok(sort, now_ms)) {
            let column = sort.column.clone();
            let dir = sort.dir;
            ordered.sort_by(|left, right| {
                let compared = cmp_values(left.get(&column), right.get(&column));
                let compared = if dir == SortDir::Desc {
                    compared.reverse()
                } else {
                    compared
                };
                compared.then_with(|| left.id.cmp(&right.id))
            });
        }
        ordered
    }

    pub fn total(&self, now_ms: i64) -> usize {
        self.filtered_rows(now_ms).len()
    }

    pub fn page_count(&self, now_ms: i64) -> usize {
        let total = self.total(now_ms);
        total.div_ceil(self.page_size.max(1))
    }

    fn last_page(&self, now_ms: i64) -> usize {
        self.page_count(now_ms).saturating_sub(1)
    }

    pub fn clamped_page(&self, now_ms: i64) -> usize {
        self.page.min(self.last_page(now_ms))
    }

    fn clamp_page(&mut self, now_ms: i64) -> bool {
        let clamped = self.clamped_page(now_ms);
        if clamped == self.page {
            return false;
        }
        self.page = clamped;
        true
    }

    pub fn page_rows(&self, now_ms: i64) -> Vec<TableRow> {
        let ordered = self.ordered_rows(now_ms);
        let page = self.clamped_page(now_ms);
        let start = page.saturating_mul(self.page_size);
        if start >= ordered.len() {
            return Vec::new();
        }
        let end = start.saturating_add(self.page_size).min(ordered.len());
        ordered[start..end].to_vec()
    }

    pub fn filter(&self, column: &str) -> Option<&TableFilter> {
        self.filters.iter().find(|filter| filter.column() == column)
    }

    pub fn set_filter(&mut self, filter: TableFilter, now_ms: i64) -> Result<bool, TableError> {
        let column_id = filter.column().to_owned();
        {
            let column = self.guard_shown(&column_id, now_ms)?;
            if !column.filterable {
                return Err(TableError::NotFilterable(column_id));
            }
            filter.validate(column)?;
        }
        if matches!(filter, TableFilter::Text { ref needle, .. } if needle.trim().is_empty()) {
            return Ok(self.clear_filter(&column_id));
        }
        if let Some(existing) = self
            .filters
            .iter_mut()
            .find(|current| current.column() == column_id)
        {
            if *existing == filter {
                return Ok(false);
            }
            *existing = filter;
        } else {
            if self.filters.len() >= MAX_FILTERS {
                return Err(TableError::Schema("too many filters".to_owned()));
            }
            self.filters.push(filter);
        }
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }

    pub fn clear_filter(&mut self, column: &str) -> bool {
        let before = self.filters.len();
        self.filters.retain(|filter| filter.column() != column);
        if self.filters.len() == before {
            return false;
        }
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn clear_filters(&mut self) -> bool {
        if self.filters.is_empty() {
            return false;
        }
        self.filters.clear();
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn filter_ok(&self, filter: &TableFilter, now_ms: i64) -> bool {
        match self.guard_shown(filter.column(), now_ms) {
            Ok(column) => column.filterable && filter.validate(column).is_ok(),
            Err(_) => false,
        }
    }

    pub fn set_sort(
        &mut self,
        column: &str,
        dir: SortDir,
        now_ms: i64,
    ) -> Result<bool, TableError> {
        {
            let shown = self.guard_shown(column, now_ms)?;
            if !shown.sortable {
                return Err(TableError::NotSortable(column.to_owned()));
            }
        }
        let next = TableSort::new(column.to_owned(), dir);
        if self.sort.as_ref() == Some(&next) {
            return Ok(false);
        }
        self.sort = Some(next);
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }

    pub fn toggle_sort(&mut self, column: &str, now_ms: i64) -> Result<bool, TableError> {
        let dir = match self.sort.as_ref() {
            Some(current) if current.column == column => current.dir.toggled(),
            _ => SortDir::Asc,
        };
        self.set_sort(column, dir, now_ms)
    }

    pub fn clear_sort(&mut self) -> bool {
        if self.sort.take().is_none() {
            return false;
        }
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn sort_ok(&self, sort: &TableSort, now_ms: i64) -> bool {
        match self.guard_shown(&sort.column, now_ms) {
            Ok(column) => column.sortable,
            Err(_) => false,
        }
    }

    pub fn set_page(&mut self, page: usize, now_ms: i64) -> usize {
        self.page = page.min(self.last_page(now_ms));
        self.page
    }

    pub fn cursor(&self, now_ms: i64) -> TableCursor {
        TableCursor {
            epoch: self.query_epoch,
            page: self.clamped_page(now_ms),
            page_size: self.page_size,
            scope: scope_hash(&self.grant),
            identity: view_hash(&self.filters, self.sort.as_ref()),
        }
    }

    pub fn goto_cursor(
        &mut self,
        cursor: &TableCursor,
        now_ms: i64,
    ) -> Result<usize, TableError> {
        if !self.grant.is_live(now_ms)
            || cursor.epoch != self.query_epoch
            || cursor.page_size != self.page_size
            || cursor.scope != scope_hash(&self.grant)
            || cursor.identity != view_hash(&self.filters, self.sort.as_ref())
        {
            self.page = 0;
            return Err(TableError::StaleCursor);
        }
        self.page = cursor.page.min(self.last_page(now_ms));
        Ok(self.page)
    }

    pub fn page_by_key(&mut self, intent: TablePageKey, now_ms: i64) -> bool {
        let current = self.clamped_page(now_ms);
        let target = match intent {
            TablePageKey::First => 0,
            TablePageKey::Prev => current.saturating_sub(1),
            TablePageKey::Next => current
                .saturating_add(1)
                .min(self.last_page(now_ms)),
            TablePageKey::Last => self.last_page(now_ms),
        };
        let changed = target != current || self.page != target;
        self.page = target;
        changed
    }

    pub fn next_page(&mut self, now_ms: i64) -> bool {
        let next = self.clamped_page(now_ms).saturating_add(1);
        if next > self.last_page(now_ms) || next == self.page {
            self.clamp_page(now_ms);
            return false;
        }
        self.page = next;
        true
    }

    pub fn prev_page(&mut self, now_ms: i64) -> bool {
        if self.page == 0 {
            return false;
        }
        self.page = self.clamped_page(now_ms).saturating_sub(1);
        true
    }

    pub fn set_page_size(&mut self, page_size: usize, _now_ms: i64) -> bool {
        let next = page_size_ok(page_size);
        if next == self.page_size {
            return false;
        }
        self.page_size = next;
        self.source.page_size = next;
        self.bump_query();
        self.revision = self.revision.saturating_add(1);
        true
    }

    pub fn approved_columns(&self, now_ms: i64) -> Vec<String> {
        self.displayed_columns(now_ms)
            .into_iter()
            .filter(|column| column.exportable)
            .map(|column| column.id)
            .collect()
    }

    fn export_guard(
        &self,
        columns: &[String],
        now_ms: i64,
    ) -> Result<Vec<TableColumn>, TableError> {
        if columns.is_empty() {
            return Err(TableError::EmptyExport);
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut approved: Vec<TableColumn> = Vec::with_capacity(columns.len());
        for id in columns {
            if !seen.insert(id.as_str()) {
                return Err(TableError::Duplicate(id.clone()));
            }
            let column = self.guard_shown(id, now_ms)?;
            if !column.exportable {
                return Err(TableError::NotExportable(id.clone()));
            }
            approved.push(column.clone());
        }
        Ok(approved)
    }

    pub fn export_rows(
        &self,
        columns: &[String],
        now_ms: i64,
    ) -> Result<Vec<Vec<String>>, TableError> {
        let approved = self.export_guard(columns, now_ms)?;
        Ok(self
            .ordered_rows(now_ms)
            .iter()
            .map(|row| {
                approved
                    .iter()
                    .map(|column| cell_export(row.get(&column.id)))
                    .collect()
            })
            .collect())
    }

    pub fn export_csv(&self, columns: &[String], now_ms: i64) -> Result<String, TableError> {
        let approved = self.export_guard(columns, now_ms)?;
        let mut out = String::new();
        let header: Vec<String> = approved
            .iter()
            .map(|column| csv_cell(&column.label))
            .collect();
        out.push_str(&header.join(","));
        out.push('\n');
        for row in self.ordered_rows(now_ms) {
            let cells: Vec<String> = approved
                .iter()
                .map(|column| csv_cell(&cell_export(row.get(&column.id))))
                .collect();
            out.push_str(&cells.join(","));
            out.push('\n');
        }
        Ok(out)
    }

    pub fn refresh_for_epoch(
        &mut self,
        epoch: u64,
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        grant: TableGrant,
        now_ms: i64,
    ) -> Result<TableRefreshReport, TableError> {
        let pending_live = match (grant.expires_at, self.grant.expires_at) {
            (None, None) => true,
            (Some(pending), Some(current)) => pending <= current,
            (Some(_), None) => true,
            (None, Some(_)) => false,
        };
        if epoch != self.query_epoch
            || grant.valid != self.grant.valid
            || !pending_live
            || grant_scope(&grant) != grant_scope(&self.grant)
            || !grant
                .permissions
                .iter()
                .all(|permission| self.grant.has(permission))
        {
            return Err(TableError::StaleCursor);
        }
        self.refresh(columns, rows, grant, now_ms)
    }

    pub fn refresh(
        &mut self,
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        grant: TableGrant,
        now_ms: i64,
    ) -> Result<TableRefreshReport, TableError> {
        if let Some(error) = schema_error(&columns, &rows) {
            return Err(error);
        }
        let before: Vec<String> = self
            .rows
            .iter()
            .filter(|row| self.grant.allows(row.permission.as_deref()))
            .map(|row| row.id.clone())
            .collect();
        let before_page = self.page;
        let (columns, rows) = project(&columns, &rows, &grant, Some(now_ms));
        let next_source = Source {
            columns: columns.clone(),
            rows: rows.clone(),
            grant: grant.clone(),
            page_size: self.page_size,
        };
        let identity_changed =
            next_source.columns != self.source.columns || next_source.rows != self.source.rows;
        let scope_changed = grant_scope(&self.grant) != grant_scope(&grant);
        self.source = next_source;
        self.columns = columns;
        self.rows = rows;
        self.grant = grant;
        self.revision = self.revision.saturating_add(1);
        let mut dropped_filters: Vec<String> = Vec::new();
        if scope_changed {
            dropped_filters = self
                .filters
                .iter()
                .map(|filter| filter.column().to_owned())
                .collect();
            self.filters.clear();
        } else {
            let kept: Vec<TableFilter> = self
                .filters
                .iter()
                .filter(|filter| {
                    let ok = self.filter_ok(filter, now_ms);
                    if !ok {
                        dropped_filters.push(filter.column().to_owned());
                    }
                    ok
                })
                .cloned()
                .collect();
            self.filters = kept;
        }
        let stale_sort = self
            .sort
            .as_ref()
            .is_some_and(|sort| !self.sort_ok(sort, now_ms));
        let sort_cleared = if scope_changed {
            self.sort.take().is_some()
        } else if stale_sort {
            self.sort = None;
            true
        } else {
            false
        };
        let page_clamped = if identity_changed || scope_changed || !dropped_filters.is_empty() || sort_cleared {
            self.bump_query();
            before_page != 0
        } else {
            self.clamp_page(now_ms)
        };
        let visible_rows = self.visible_ids(now_ms);
        let revoked_rows: Vec<String> = before
            .iter()
            .filter(|id| !visible_rows.iter().any(|kept| kept == *id))
            .cloned()
            .collect();
        Ok(TableRefreshReport {
            revoked_rows,
            dropped_filters,
            sort_cleared,
            page_clamped,
            visible_rows,
        })
    }
}

fn cell_export(value: Option<&FieldValueView>) -> String {
    value.map_or_default(FieldValueView::display)
}

fn csv_cell(value: &str) -> String {
    let guarded = guard_formula(value);
    if guarded.contains(',')
        || guarded.contains('"')
        || guarded.contains('\n')
        || guarded.contains('\r')
    {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

fn guard_formula(value: &str) -> String {
    let trimmed = value.trim_start_matches(|c| matches!(c, ' ' | '\t' | '\r' | '\n'));
    let head = trimmed.chars().next();
    let danger = matches!(value.chars().next(), Some('\t' | '\r'))
        || matches!(head, Some('=' | '@'))
        || (matches!(head, Some('+' | '-')) && trimmed.parse::<f64>().is_err());
    if danger {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

fn filter_text(filter: Option<&TableFilter>) -> String {
    match filter {
        Some(TableFilter::Text { needle, .. }) => needle.clone(),
        Some(TableFilter::NumberEq { value, .. }) => value.to_string(),
        _ => String::new(),
    }
}

fn number_input(raw: &str) -> Option<i64> {
    raw.trim().parse().ok()
}

fn number_display(
    stored: Option<&(Vec<String>, String)>,
    stamp: &[String],
    filter: Option<&TableFilter>,
) -> String {
    match stored {
        Some((at, raw)) if at.as_slice() == stamp => raw.clone(),
        _ => filter_text(filter),
    }
}

fn owner_key(dom_id: &str, grant: &TableGrant) -> String {
    format!("{dom_id}|{}", grant_scope(grant))
}

fn page_key(key: &Key) -> Option<TablePageKey> {
    match key {
        Key::Named(NamedKey::ArrowLeft | NamedKey::PageUp) => Some(TablePageKey::Prev),
        Key::Named(NamedKey::ArrowRight | NamedKey::PageDown) => Some(TablePageKey::Next),
        Key::Named(NamedKey::Home) => Some(TablePageKey::First),
        Key::Named(NamedKey::End) => Some(TablePageKey::Last),
        _ => None,
    }
}

fn sort_arrow(sort: Option<&TableSort>, column: &str) -> &'static str {
    match sort {
        Some(current) if current.column == column => match current.dir {
            SortDir::Asc => " ↑",
            SortDir::Desc => " ↓",
        },
        _ => "",
    }
}

fn sort_word(sort: Option<&TableSort>, column: &str) -> &'static str {
    match sort {
        Some(current) if current.column == column => current.dir.label(),
        _ => "none",
    }
}

fn displayed_sort(table: &TableState, now_ms: i64) -> Option<&TableSort> {
    table.sort().filter(|sort| table.sort_ok(sort, now_ms))
}

fn sync_owner(
    owner: &mut String,
    state: &mut Option<TableState>,
    key: &str,
    fresh: impl FnOnce() -> Option<TableState>,
) -> bool {
    if owner.as_str() == key {
        return false;
    }
    *owner = key.to_owned();
    *state = fresh();
    true
}

#[component]
pub fn WorkspaceTable(
    dom_id: String,
    title: String,
    columns: Vec<TableColumn>,
    rows: Vec<TableRow>,
    grant: TableGrant,
    width: u32,
    page_size: u32,
    now_ms: i64,
    on_export: Option<EventHandler<String>>,
    on_row: Option<EventHandler<String>>,
    on_revoked: Option<EventHandler<Vec<String>>>,
) -> Element {
    let now_ms = dispatch_now(now_ms);
    let size = page_size as usize;
    let key = owner_key(&dom_id, &grant);
    let probe_error = TableState::new(columns.clone(), rows.clone(), grant.clone(), size).err();
    let mut state =
        use_signal(|| TableState::new(columns.clone(), rows.clone(), grant.clone(), size).ok());
    let mut owner = use_signal(|| key.clone());
    let num_raw = use_signal(|| BTreeMap::<String, (Vec<String>, String)>::new());
    let mut revoked: Vec<String> = Vec::new();
    if owner.peek().as_str() != key.as_str() {
        let mut owner_ref = owner.write();
        let mut state_ref = state.write();
        let before = state_ref.as_ref().map_or_else(Vec::new, |current| {
            current
                .rows()
                .iter()
                .filter(|row| current.grant().allows(row.permission.as_deref()))
                .map(|row| row.id.clone())
                .collect()
        });
        let reset = sync_owner(
            &mut owner_ref,
            &mut state_ref,
            &key,
            || TableState::new(columns.clone(), rows.clone(), grant.clone(), size).ok(),
        );
        if reset {
            let after = state_ref
                .as_ref()
                .map_or_else(Vec::new, |current| current.visible_ids(now_ms));
            revoked = before
                .into_iter()
                .filter(|id| !after.iter().any(|kept| kept == id))
                .collect();
        }
    }
    if state.peek().is_none() {
        *state.write() = TableState::new(columns.clone(), rows.clone(), grant.clone(), size).ok();
    }
    let breakpoint = breakpoint_for_width(width);
    let needs_sync = state.peek().as_ref().is_some_and(|current| {
        !current.matches_source(&columns, &rows, &grant, size, now_ms)
            || current.breakpoint() != breakpoint
            || current.page() != current.clamped_page(now_ms)
    });
    if needs_sync {
        let mut guard = state.write();
        if let Some(current) = guard.as_mut() {
            if !current.matches_source(&columns, &rows, &grant, size, now_ms) {
                if let Ok(report) =
                    current.refresh(columns.clone(), rows.clone(), grant.clone(), now_ms)
                {
                    revoked.extend(report.revoked_rows);
                }
            }
            current.set_breakpoint(breakpoint);
            current.set_page_size(size, now_ms);
            current.clamp_page(now_ms);
        }
    }
    if !revoked.is_empty() {
        if let Some(handler) = &on_revoked {
            handler.call(revoked);
        }
    }
    let dom_ok = dom_id_ok(&dom_id);
    let snapshot = (*state.read()).clone();
    match (probe_error, snapshot) {
        (Some(error), _) => rsx! {
            div { class: "workspace-table", role: "region", aria_label: "{title}",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Table unavailable" }
                    p { class: "fx-error", "{error}" }
                }
            }
        },
        (None, None) => rsx! {
            div { class: "workspace-table", role: "region", aria_label: "{title}",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Table unavailable" }
                }
            }
        },
        (None, Some(table)) => {
            if !dom_ok {
                rsx! {
                    div { class: "workspace-table", role: "region", aria_label: "{title}",
                        div { class: "fx-empty", role: "alert",
                            p { class: "fx-empty-title", "Table unavailable" }
                            p { class: "fx-error", "Table identifier is invalid." }
                        }
                    }
                }
            } else {
                table_view(
                    &dom_id, &title, &table, state, num_raw, breakpoint, now_ms, on_export,
                    on_row,
                )
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn table_view(
    dom_id: &str,
    title: &str,
    table: &TableState,
    state: Signal<Option<TableState>>,
    num_raw: Signal<BTreeMap<String, (Vec<String>, String)>>,
    breakpoint: WorkspaceBreakpoint,
    now_ms: i64,
    on_export: Option<EventHandler<String>>,
    on_row: Option<EventHandler<String>>,
) -> Element {
    let shown = table.displayed_columns(now_ms);
    let active_sort = displayed_sort(table, now_ms);
    let rows_now = table.page_rows(now_ms);
    let stamp = table.stamp();
    drop(num_raw.read());
    let mut num_display: BTreeMap<String, String> = BTreeMap::new();
    for column in &shown {
        if column.kind == ColumnKind::Number {
            num_display.insert(
                column.id.clone(),
                number_display(
                    num_raw.peek().get(&column.id),
                    &stamp,
                    table.filter(&column.id),
                ),
            );
        }
    }
    let total = table.total(now_ms);
    let pages = table.page_count(now_ms).max(1);
    let page_now = table.clamped_page(now_ms).saturating_add(1);
    let page_prev = table.clamped_page(now_ms) == 0;
    let page_next = table.clamped_page(now_ms).saturating_add(1) >= pages;
    let approved = table.approved_columns(now_ms);
    let can_export = on_export.is_some() && !approved.is_empty();
    let export_state = state;
    let export_stamp = stamp.clone();
    let export_handler = on_export.clone();
    let mut prev_state = state;
    let prev_stamp = stamp.clone();
    let mut next_state = state;
    let next_stamp = stamp.clone();
    let mut frame_key_state = state;
    let frame_key_stamp = stamp.clone();
    let mut pager_key_state = state;
    let pager_key_stamp = stamp.clone();
    let title_id = format!("{dom_id}-title");
    let compact = breakpoint == WorkspaceBreakpoint::Compact;
    rsx! {
        section { class: "workspace-table", aria_labelledby: "{title_id}",
            h2 { id: "{title_id}", class: "workspace-table-title", "{title}" }
            if shown.is_empty() {
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "No columns available for this role" }
                }
            }
            if !shown.is_empty() {
                div { class: "workspace-table-tools",
                    for column in &shown {
                        if column.filterable {
                            {
                                let cid = column.id.clone();
                                let label = column.label.clone();
                                let input_id = format!("{dom_id}-filter-{cid}");
                                let kind = column.kind;
                                let current = if kind == ColumnKind::Number {
                                    num_display
                                        .get(&cid)
                                        .cloned()
                                        .unwrap_or_else(|| filter_text(table.filter(&cid)))
                                } else {
                                    filter_text(table.filter(&cid))
                                };
                                let text_stamp = stamp.clone();
                                let mut text_state = state;
                                let text_id = cid.clone();
                                let num_stamp = stamp.clone();
                                let mut num_state = state;
                                let mut num_text_state = num_raw;
                                let num_text_stamp = stamp.clone();
                                let num_id = cid.clone();
                                let any_stamp = stamp.clone();
                                let mut any_state = state;
                                let any_id = cid.clone();
                                let yes_stamp = stamp.clone();
                                let mut yes_state = state;
                                let yes_id = cid.clone();
                                let no_stamp = stamp.clone();
                                let mut no_state = state;
                                let no_id = cid.clone();
                                let active = table.filter(&cid);
                                let pressed_any = if active.is_none() { "true" } else { "false" };
                                let pressed_yes = match active {
                                    Some(TableFilter::BoolEq { value: true, .. }) => "true",
                                    _ => "false",
                                };
                                let pressed_no = match active {
                                    Some(TableFilter::BoolEq { value: false, .. }) => "true",
                                    _ => "false",
                                };
                                rsx! {
                                    div { key: "filter-{cid}", class: "fx-field",
                                        if kind != ColumnKind::Boolean {
                                            label { class: "fx-label", r#for: "{input_id}", "{label}" }
                                        }
                                        if kind == ColumnKind::Boolean {
                                            span { class: "fx-label", "{label}" }
                                        }
                                        if kind == ColumnKind::Text {
                                            input {
                                                id: "{input_id}",
                                                class: "fx-input",
                                                r#type: "text",
                                                autocomplete: "off",
                                                value: "{current}",
                                                oninput: move |evt| {
                                                    if !text_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&text_stamp)) {
                                                        return;
                                                    }
                                                    let raw = evt.value();
                                                    let mut guard = text_state.write();
                                                    if let Some(t) = guard.as_mut() {
                                                        if raw.trim().is_empty() {
                                                            t.clear_filter(&text_id);
                                                        } else {
                                                            let _ = t.set_filter(TableFilter::text(text_id.clone(), raw.clone()), dispatch_now(now_ms));
                                                        }
                                                    }
                                                },
                                            }
                                        }
                                        if kind == ColumnKind::Number {
                                            input {
                                                id: "{input_id}",
                                                class: "fx-input",
                                                r#type: "text",
                                                inputmode: "numeric",
                                                autocomplete: "off",
                                                value: "{current}",
                                                oninput: move |evt| {
                                                    if !num_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&num_stamp)) {
                                                        return;
                                                    }
                                                    let raw = evt.value();
                                                    let parsed = number_input(&raw);
                                                    if raw.trim().is_empty() {
                                                        num_text_state.write().remove(&num_id);
                                                    } else {
                                                        num_text_state
                                                            .write()
                                                            .insert(num_id.clone(), (num_text_stamp.clone(), raw.clone()));
                                                    }
                                                    let mut guard = num_state.write();
                                                    if let Some(t) = guard.as_mut() {
                                                        if raw.trim().is_empty() {
                                                            t.clear_filter(&num_id);
                                                        } else if let Some(parsed) = parsed {
                                                            let _ = t.set_filter(TableFilter::number(num_id.clone(), parsed), dispatch_now(now_ms));
                                                        }
                                                    }
                                                },
                                            }
                                        }
                                        if kind == ColumnKind::Boolean {
                                            div { class: "workspace-table-bool-filter",
                                                button {
                                                    class: "fx-btn fx-btn-ghost",
                                                    r#type: "button",
                                                    aria_label: "Any {label}",
                                                    aria_pressed: "{pressed_any}",
                                                    onclick: move |_| {
                                                        if !any_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&any_stamp)) {
                                                            return;
                                                        }
                                                        let mut guard = any_state.write();
                                                        if let Some(t) = guard.as_mut() {
                                                            t.clear_filter(&any_id);
                                                        }
                                                    },
                                                    "Any"
                                                }
                                                button {
                                                    class: "fx-btn fx-btn-ghost",
                                                    r#type: "button",
                                                    aria_label: "Yes {label}",
                                                    aria_pressed: "{pressed_yes}",
                                                    onclick: move |_| {
                                                        if !yes_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&yes_stamp)) {
                                                            return;
                                                        }
                                                        let mut guard = yes_state.write();
                                                        if let Some(t) = guard.as_mut() {
                                                            let _ = t.set_filter(TableFilter::boolean(yes_id.clone(), true), dispatch_now(now_ms));
                                                        }
                                                    },
                                                    "Yes"
                                                }
                                                button {
                                                    class: "fx-btn fx-btn-ghost",
                                                    r#type: "button",
                                                    aria_label: "No {label}",
                                                    aria_pressed: "{pressed_no}",
                                                    onclick: move |_| {
                                                        if !no_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&no_stamp)) {
                                                            return;
                                                        }
                                                        let mut guard = no_state.write();
                                                        if let Some(t) = guard.as_mut() {
                                                            let _ = t.set_filter(TableFilter::boolean(no_id.clone(), false), dispatch_now(now_ms));
                                                        }
                                                    },
                                                    "No"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for column in &shown {
                        if column.sortable {
                            {
                                let cid = column.id.clone();
                                let label = column.label.clone();
                                let arrow = sort_arrow(active_sort, &cid);
                                let sort_label = format!("Sort by {label}");
                                let active = active_sort.is_some_and(|s| s.column == cid);
                                let pressed = if active { "true" } else { "false" };
                                let sort_stamp = stamp.clone();
                                let mut sort_state = state;
                                rsx! {
                                    button {
                                        key: "sort-{cid}",
                                        class: "fx-btn fx-btn-ghost",
                                        r#type: "button",
                                        aria_label: "{sort_label}",
                                        aria_pressed: "{pressed}",
                                        onclick: move |_| {
                                            if !sort_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&sort_stamp)) {
                                                return;
                                            }
                                            let mut guard = sort_state.write();
                                            if let Some(t) = guard.as_mut() {
                                                let _ = t.toggle_sort(&cid, dispatch_now(now_ms));
                                            }
                                        },
                                        "{label}{arrow}"
                                    }
                                }
                            }
                        }
                    }
                    if can_export {
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            onclick: move |_| {
                                let snapshot = (*export_state.peek()).clone();
                                if let (Some(t), Some(handler)) = (snapshot, export_handler.as_ref()) {
                                    if !t.matches_stamp(&export_stamp) {
                                        return;
                                    }
                                    let now = dispatch_now(now_ms);
                                    let cols = t.approved_columns(now);
                                    if let Ok(csv) = t.export_csv(&cols, now) {
                                        handler.call(csv);
                                    }
                                }
                            },
                            "Export CSV"
                        }
                    }
                }
            }
            if !shown.is_empty() && rows_now.is_empty() {
                p { class: "fx-muted", "No rows match the current filters" }
            }
            if !shown.is_empty() && !rows_now.is_empty() && compact {
                div { class: "workspace-table-cards",
                    for row in &rows_now {
                        {
                            let rid = row.id.clone();
                            let view_id = rid.clone();
                            let view_handler = on_row.clone();
                            let view_label = format!("View row {rid}");
                            let view_state = state;
                            let view_stamp = stamp.clone();
                            rsx! {
                                article { key: "{rid}", class: "workspace-table-card",
                                    dl { class: "workspace-table-defs",
                                        for column in &shown {
                                            div { class: "workspace-table-def",
                                                dt { "{column.label}" }
                                                dd { "{cell_text(row.get(&column.id))}" }
                                            }
                                        }
                                    }
                                    if view_handler.is_some() {
                                        button {
                                            class: "fx-btn fx-btn-ghost",
                                            r#type: "button",
                                            aria_label: "{view_label}",
                                            onclick: move |_| {
                                                if !view_state.peek().as_ref().is_some_and(|t| {
                                                    t.matches_stamp(&view_stamp)
                                                        && t.row_visible(&view_id, dispatch_now(now_ms))
                                                }) {
                                                    return;
                                                }
                                                if let Some(handler) = view_handler.as_ref() {
                                                    handler.call(view_id.clone());
                                                }
                                            },
                                            "View"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !shown.is_empty() && !rows_now.is_empty() && !compact {
                div { class: "workspace-table-frame", role: "region", aria_label: "{title}", tabindex: "0",
                    onkeydown: move |evt| {
                        if !frame_key_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&frame_key_stamp)) {
                            return;
                        }
                        let Some(intent) = page_key(&evt.key()) else { return };
                        evt.prevent_default();
                        let mut guard = frame_key_state.write();
                        if let Some(t) = guard.as_mut() {
                            if !t.matches_stamp(&frame_key_stamp) {
                                return;
                            }
                            t.page_by_key(intent, dispatch_now(now_ms));
                        }
                    },
                    table { class: "workspace-table-grid",
                        thead {
                            tr {
                                for column in &shown {
                                    {
                                        let cid = column.id.clone();
                                        let label = column.label.clone();
                                        let arrow = sort_arrow(active_sort, &cid);
                                        let word = sort_word(active_sort, &cid);
                                        rsx! {
                                            th { key: "head-{cid}", scope: "col", aria_sort: "{word}",
                                                "{label}{arrow}"
                                            }
                                        }
                                    }
                                }
                                if on_row.is_some() {
                                    th { scope: "col",
                                        span { class: "fx-muted", "Details" }
                                    }
                                }
                            }
                        }
                        tbody {
                            for row in &rows_now {
                                {
                                    let rid = row.id.clone();
                                    let view_id = rid.clone();
                                    let view_handler = on_row.clone();
                                    let view_label = format!("View row {rid}");
                                    let view_state = state;
                                    let view_stamp = stamp.clone();
                                    rsx! {
                                        tr { key: "{rid}",
                                            for column in &shown {
                                                td { key: "cell-{row.id}-{column.id}", "{cell_text(row.get(&column.id))}" }
                                            }
                                            if view_handler.is_some() {
                                                td {
                                                    button {
                                                        class: "fx-btn fx-btn-ghost",
                                                        r#type: "button",
                                                        aria_label: "{view_label}",
                                                        onclick: move |_| {
                                                            if !view_state.peek().as_ref().is_some_and(|t| {
                                                                t.matches_stamp(&view_stamp)
                                                                    && t.row_visible(&view_id, dispatch_now(now_ms))
                                                            }) {
                                                                return;
                                                            }
                                                            if let Some(handler) = view_handler.as_ref() {
                                                                handler.call(view_id.clone());
                                                            }
                                                        },
                                                        "View"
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
            }
            if !shown.is_empty() {
                div { class: "workspace-table-pager", role: "group", aria_label: "Pagination", tabindex: "0",
                    onkeydown: move |evt| {
                        if !pager_key_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&pager_key_stamp)) {
                            return;
                        }
                        let Some(intent) = page_key(&evt.key()) else { return };
                        evt.prevent_default();
                        let mut guard = pager_key_state.write();
                        if let Some(t) = guard.as_mut() {
                            if !t.matches_stamp(&pager_key_stamp) {
                                return;
                            }
                            t.page_by_key(intent, dispatch_now(now_ms));
                        }
                    },
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        aria_label: "Previous page",
                        disabled: page_prev,
                        onclick: move |_| {
                            if !prev_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&prev_stamp)) {
                                return;
                            }
                            let mut guard = prev_state.write();
                            if let Some(t) = guard.as_mut() {
                                t.prev_page(dispatch_now(now_ms));
                            }
                        },
                        "Previous"
                    }
                    span { class: "fx-muted", "Page {page_now} of {pages} · {total} rows" }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        r#type: "button",
                        aria_label: "Next page",
                        disabled: page_next,
                        onclick: move |_| {
                            if !next_state.peek().as_ref().is_some_and(|t| t.matches_stamp(&next_stamp)) {
                                return;
                            }
                            let mut guard = next_state.write();
                            if let Some(t) = guard.as_mut() {
                                t.next_page(dispatch_now(now_ms));
                            }
                        },
                        "Next"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_700_000_000_000;

    fn grant(perms: &[&str]) -> TableGrant {
        TableGrant::live(perms.iter().map(|p| (*p).to_owned()).collect())
    }

    fn columns() -> Vec<TableColumn> {
        vec![
            TableColumn::new("name", "Name", ColumnKind::Text).exportable(true),
            TableColumn::new("amount", "Amount", ColumnKind::Number).exportable(true),
            TableColumn::new("active", "Active", ColumnKind::Boolean),
            TableColumn::new("note", "Note", ColumnKind::Text)
                .exportable(true)
                .hide_compact(true),
            TableColumn::new("secret", "Secret", ColumnKind::Text)
                .visible(false)
                .exportable(true),
            TableColumn::new("salary", "Salary", ColumnKind::Number)
                .exportable(true)
                .permission("payroll.read"),
            TableColumn::new("code", "Code", ColumnKind::Text)
                .sortable(false)
                .filterable(false),
        ]
    }

    fn rows() -> Vec<TableRow> {
        vec![
            TableRow::new("r2")
                .value("name", FieldValueView::Text("Beta, Inc".to_owned()))
                .value("amount", FieldValueView::Number(30))
                .value("active", FieldValueView::Boolean(true))
                .value("note", FieldValueView::Text("xray".to_owned()))
                .value("secret", FieldValueView::Text("s2".to_owned()))
                .value("salary", FieldValueView::Number(9))
                .value("code", FieldValueView::Text("B2".to_owned())),
            TableRow::new("r1")
                .value("name", FieldValueView::Text("alpha".to_owned()))
                .value("amount", FieldValueView::Number(10))
                .value("active", FieldValueView::Boolean(false))
                .value("secret", FieldValueView::Text("s1".to_owned()))
                .value("salary", FieldValueView::Number(5))
                .value("code", FieldValueView::Text("B1".to_owned())),
            TableRow::new("r3")
                .value("name", FieldValueView::Text("Gamma".to_owned()))
                .value("amount", FieldValueView::Number(20))
                .value("active", FieldValueView::Boolean(true))
                .value("note", FieldValueView::Text("hello".to_owned()))
                .value("secret", FieldValueView::Text("s3".to_owned()))
                .value("salary", FieldValueView::Number(9))
                .value("code", FieldValueView::Text("B3".to_owned())),
            TableRow::new("r4")
                .value("name", FieldValueView::Text("Delta".to_owned()))
                .value("amount", FieldValueView::Number(40))
                .value("active", FieldValueView::Boolean(true))
                .value("salary", FieldValueView::Number(7))
                .value("code", FieldValueView::Text("B4".to_owned()))
                .permission("admin.read"),
        ]
    }

    fn state() -> TableState {
        TableState::new(columns(), rows(), grant(&["payroll.read"]), 2).unwrap()
    }

    fn ids(rows: &[TableRow]) -> Vec<String> {
        rows.iter().map(|row| row.id.clone()).collect()
    }

    #[test]
    fn schema_rejects_duplicates_unknown_fields_and_typed_mismatches() {
        let mut dup_cols = columns();
        dup_cols.push(TableColumn::new("name", "Again", ColumnKind::Text));
        assert_eq!(
            TableState::new(dup_cols, rows(), grant(&[]), 10),
            Err(TableError::Duplicate("name".to_owned()))
        );
        let mut dup_rows = rows();
        dup_rows.push(TableRow::new("r1").value("name", FieldValueView::Text("x".to_owned())));
        assert_eq!(
            TableState::new(columns(), dup_rows, grant(&[]), 10),
            Err(TableError::Duplicate("r1".to_owned()))
        );
        let bad_field = vec![TableRow::new("z").value("nope", FieldValueView::Number(1))];
        assert_eq!(
            TableState::new(columns(), bad_field, grant(&[]), 10),
            Err(TableError::Unknown("nope".to_owned()))
        );
        let bad_kind =
            vec![TableRow::new("z").value("amount", FieldValueView::Text("x".to_owned()))];
        assert_eq!(
            TableState::new(columns(), bad_kind, grant(&[]), 10),
            Err(TableError::Mismatch("amount".to_owned()))
        );
    }

    #[test]
    fn typed_filters_match_each_kind_and_combine() {
        let mut table = state();
        assert_eq!(
            table.set_filter(TableFilter::text("name", "ALP"), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r1"]);
        assert_eq!(
            table.set_filter(TableFilter::text("name", "a"), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r1", "r3"]);
        assert_eq!(
            table.set_filter(TableFilter::number("amount", 20), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r3"]);
        assert_eq!(
            table.set_filter(TableFilter::range("amount", Some(15), Some(30)), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r3"]);
        assert_eq!(
            table.set_filter(TableFilter::boolean("active", true), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r3"]);
        assert_eq!(table.set_filter(TableFilter::empty("note"), NOW), Ok(true));
        assert!(table.filtered_rows(NOW).is_empty());
        assert_eq!(
            table.set_filter(TableFilter::present("note"), NOW),
            Ok(true)
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r3"]);
        assert!(table.clear_filter("note"));
        assert!(!table.clear_filter("note"));
        assert_eq!(
            table.filter("amount"),
            Some(&TableFilter::range("amount", Some(15), Some(30)))
        );
    }

    #[test]
    fn filters_reject_hidden_denied_and_wrong_kind_columns() {
        let mut table = state();
        assert_eq!(
            table.set_filter(TableFilter::text("secret", "s"), NOW),
            Err(TableError::Unknown("secret".to_owned()))
        );
        assert_eq!(
            table.set_filter(TableFilter::text("code", "B"), NOW),
            Err(TableError::NotFilterable("code".to_owned()))
        );
        assert_eq!(
            table.set_filter(TableFilter::number("name", 1), NOW),
            Err(TableError::Mismatch("name".to_owned()))
        );
        assert_eq!(
            table.set_filter(TableFilter::boolean("amount", true), NOW),
            Err(TableError::Mismatch("amount".to_owned()))
        );
        assert_eq!(
            table.set_filter(TableFilter::text("missing", "x"), NOW),
            Err(TableError::Unknown("missing".to_owned()))
        );
        let denied = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        let mut denied = denied;
        assert_eq!(
            denied.set_filter(TableFilter::number("salary", 9), NOW),
            Err(TableError::Unknown("salary".to_owned()))
        );
    }

    #[test]
    fn stable_sort_keeps_id_order_for_equal_keys_in_both_directions() {
        let mut table = state();
        table.set_sort("salary", SortDir::Asc, NOW).unwrap();
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r1", "r2", "r3"]);
        table.set_sort("salary", SortDir::Desc, NOW).unwrap();
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r2", "r3", "r1"]);
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r1", "r3", "r2"]);
        table.set_sort("note", SortDir::Asc, NOW).unwrap();
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r1", "r3", "r2"]);
        table.toggle_sort("note", NOW).unwrap();
        assert_eq!(table.sort(), Some(&TableSort::desc("note")));
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r2", "r3", "r1"]);
        table.toggle_sort("note", NOW).unwrap();
        assert_eq!(table.sort(), Some(&TableSort::asc("note")));
        assert!(table.clear_sort());
        assert!(!table.clear_sort());
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r2", "r1", "r3"]);
    }

    #[test]
    fn sort_rejects_hidden_denied_and_unsortable_columns() {
        let mut table = state();
        assert_eq!(
            table.set_sort("secret", SortDir::Asc, NOW),
            Err(TableError::Unknown("secret".to_owned()))
        );
        assert_eq!(
            table.set_sort("code", SortDir::Asc, NOW),
            Err(TableError::NotSortable("code".to_owned()))
        );
        assert_eq!(
            table.set_sort("missing", SortDir::Asc, NOW),
            Err(TableError::Unknown("missing".to_owned()))
        );
        let mut denied = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        assert_eq!(
            denied.set_sort("salary", SortDir::Asc, NOW),
            Err(TableError::Unknown("salary".to_owned()))
        );
        assert!(table.set_breakpoint(WorkspaceBreakpoint::Compact));
        assert_eq!(
            table.set_sort("note", SortDir::Asc, NOW),
            Err(TableError::Hidden("note".to_owned()))
        );
        assert!(table.set_breakpoint(WorkspaceBreakpoint::Wide));
        assert_eq!(table.set_sort("note", SortDir::Asc, NOW), Ok(true));
    }

    #[test]
    fn paging_walks_every_row_once_and_clamps() {
        let mut table = state();
        assert_eq!(table.total(NOW), 3);
        assert_eq!(table.page_count(NOW), 2);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2", "r1"]);
        assert!(table.next_page(NOW));
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r3"]);
        assert!(!table.next_page(NOW));
        assert_eq!(table.page(), 1);
        assert!(table.prev_page(NOW));
        assert_eq!(table.page(), 0);
        assert!(!table.prev_page(NOW));
        assert_eq!(table.set_page(99, NOW), 1);
        assert_eq!(table.set_page(0, NOW), 0);
        let mut walked: Vec<String> = Vec::new();
        for _ in 0..table.page_count(NOW) {
            walked.extend(ids(&table.page_rows(NOW)));
            table.next_page(NOW);
        }
        assert_eq!(walked, vec!["r2", "r1", "r3"]);
        table.next_page(NOW);
        table
            .set_filter(TableFilter::text("name", "alp"), NOW)
            .unwrap();
        assert_eq!(table.page(), 0);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r1"]);
    }

    #[test]
    fn page_size_is_clamped_to_bounds() {
        assert_eq!(
            TableState::new(columns(), rows(), grant(&[]), 0)
                .unwrap()
                .page_size(),
            DEFAULT_PAGE_SIZE
        );
        assert_eq!(
            TableState::new(columns(), rows(), grant(&[]), 9999)
                .unwrap()
                .page_size(),
            MAX_PAGE_SIZE
        );
        let mut table = state();
        assert!(table.set_page_size(0, NOW));
        assert_eq!(table.page_size(), DEFAULT_PAGE_SIZE);
        assert!(!table.set_page_size(DEFAULT_PAGE_SIZE, NOW));
    }

    #[test]
    fn export_uses_only_approved_columns_and_the_current_view() {
        let mut table = state();
        assert_eq!(
            table.approved_columns(NOW),
            vec![
                "name".to_owned(),
                "amount".to_owned(),
                "note".to_owned(),
                "salary".to_owned()
            ]
        );
        table.set_sort("amount", SortDir::Desc, NOW).unwrap();
        let cols = vec!["name".to_owned(), "amount".to_owned()];
        assert_eq!(
            table.export_rows(&cols, NOW).unwrap(),
            vec![
                vec!["Beta, Inc".to_owned(), "30".to_owned()],
                vec!["Gamma".to_owned(), "20".to_owned()],
                vec!["alpha".to_owned(), "10".to_owned()],
            ]
        );
        assert_eq!(
            table.export_csv(&cols, NOW).unwrap(),
            "Name,Amount\n\"Beta, Inc\",30\nGamma,20\nalpha,10\n"
        );
        table
            .set_filter(TableFilter::text("name", "alp"), NOW)
            .unwrap();
        assert_eq!(
            table.export_csv(&cols, NOW).unwrap(),
            "Name,Amount\nalpha,10\n"
        );
    }

    #[test]
    fn export_rejects_hidden_unapproved_denied_and_duplicate_columns() {
        let mut table = state();
        let pick = |id: &str| vec![id.to_owned()];
        assert_eq!(
            table.export_csv(&pick("secret"), NOW),
            Err(TableError::Unknown("secret".to_owned()))
        );
        assert_eq!(
            table.export_csv(&pick("active"), NOW),
            Err(TableError::NotExportable("active".to_owned()))
        );
        assert_eq!(
            table.export_csv(&pick("missing"), NOW),
            Err(TableError::Unknown("missing".to_owned()))
        );
        assert_eq!(table.export_csv(&[], NOW), Err(TableError::EmptyExport));
        assert_eq!(
            table.export_csv(&vec!["name".to_owned(), "name".to_owned()], NOW),
            Err(TableError::Duplicate("name".to_owned()))
        );
        let denied = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        assert_eq!(
            denied.export_csv(&pick("salary"), NOW),
            Err(TableError::Unknown("salary".to_owned()))
        );
        table.set_breakpoint(WorkspaceBreakpoint::Compact);
        assert_eq!(
            table.export_csv(&pick("note"), NOW),
            Err(TableError::Hidden("note".to_owned()))
        );
    }

    #[test]
    fn authorization_hides_denied_rows_columns_and_expired_grants() {
        let table = state();
        assert_eq!(table.visible_ids(NOW), vec!["r2", "r1", "r3"]);
        assert!(table.is_displayed("salary", NOW));
        assert!(!table.is_displayed("secret", NOW));
        let narrow = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        assert!(!narrow.is_displayed("salary", NOW));
        assert_eq!(
            narrow.displayed_ids(NOW),
            vec![
                "name".to_owned(),
                "amount".to_owned(),
                "active".to_owned(),
                "note".to_owned(),
                "code".to_owned()
            ]
        );
        let expired = TableGrant::new(vec!["payroll.read".to_owned()], true, Some(NOW - 1));
        let mut dead = TableState::new(columns(), rows(), expired, 2).unwrap();
        assert!(dead.visible_rows(NOW).is_empty());
        assert!(dead.displayed_columns(NOW).is_empty());
        assert_eq!(
            dead.set_sort("amount", SortDir::Asc, NOW),
            Err(TableError::Denied("amount".to_owned()))
        );
        assert_eq!(
            dead.export_csv(&vec!["amount".to_owned()], NOW),
            Err(TableError::Denied("amount".to_owned()))
        );
        let boundary = TableGrant::new(vec![], true, Some(NOW));
        assert!(!boundary.is_live(NOW));
        assert!(boundary.is_live(NOW - 1));
        assert!(!TableGrant::dead().is_live(NOW));
    }

    #[test]
    fn grant_derives_from_live_work_context_only() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            None,
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        let live = TableGrant::from_work(&work, NOW).unwrap();
        assert!(live.is_live(NOW));
        assert!(live.has("payroll.read"));
        assert!(live.allows(Some("payroll.read")));
        assert!(!live.allows(Some("admin.read")));
        assert!(TableGrant::from_work(&work, NOW + 60_000).is_none());
        let invalid = erpx_client::WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(TableGrant::from_work(&invalid, NOW).is_none());
    }

    #[test]
    fn displayed_columns_follow_the_responsive_breakpoint() {
        let mut table = state();
        assert_eq!(
            table.displayed_ids(NOW),
            vec![
                "name".to_owned(),
                "amount".to_owned(),
                "active".to_owned(),
                "note".to_owned(),
                "salary".to_owned(),
                "code".to_owned()
            ]
        );
        table.set_breakpoint(breakpoint_for_width(500));
        assert_eq!(table.breakpoint(), WorkspaceBreakpoint::Compact);
        assert!(!table.displayed_ids(NOW).iter().any(|id| id == "note"));
        table.set_breakpoint(breakpoint_for_width(1000));
        assert_eq!(table.breakpoint(), WorkspaceBreakpoint::Medium);
        assert!(table.displayed_ids(NOW).iter().any(|id| id == "note"));
        table.set_breakpoint(breakpoint_for_width(1400));
        assert_eq!(table.breakpoint(), WorkspaceBreakpoint::Wide);
        assert!(table.displayed_ids(NOW).iter().any(|id| id == "note"));
    }

    #[test]
    fn refresh_drops_stale_sort_filters_and_clamps_page() {
        let mut table = state();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        table
            .set_filter(TableFilter::range("amount", Some(5), Some(35)), NOW)
            .unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let before = table.revision();
        let mut next_columns = columns();
        for column in next_columns.iter_mut() {
            if column.id == "amount" {
                column.visible = false;
            }
        }
        let next_rows = vec![rows().remove(1)];
        let report = table
            .refresh(next_columns, next_rows, grant(&["payroll.read"]), NOW)
            .unwrap();
        assert_eq!(report.dropped_filters, vec!["amount".to_owned()]);
        assert!(report.sort_cleared);
        assert!(report.page_clamped);
        assert_eq!(report.revoked_rows, vec!["r2".to_owned(), "r3".to_owned()]);
        assert_eq!(report.visible_rows, vec!["r1".to_owned()]);
        assert_eq!(table.sort(), None);
        assert!(table.filters().is_empty());
        assert_eq!(table.page(), 0);
        assert_eq!(table.revision(), before.saturating_add(1));
        assert!(!table.is_stale(table.revision()));
        assert!(table.is_stale(table.revision().saturating_add(1)));
    }

    #[test]
    fn refresh_keeps_valid_view_and_rejects_bad_schema_untouched() {
        let mut table = state();
        table.set_sort("amount", SortDir::Desc, NOW).unwrap();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let report = table
            .refresh(columns(), rows(), grant(&["payroll.read"]), NOW)
            .unwrap();
        assert!(report.revoked_rows.is_empty());
        assert!(report.dropped_filters.is_empty());
        assert!(!report.sort_cleared);
        assert!(!report.page_clamped);
        assert_eq!(table.sort(), Some(&TableSort::desc("amount")));
        assert_eq!(table.page(), 1);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r1"]);
        let revision = table.revision();
        let mut bad = columns();
        bad.push(TableColumn::new("name", "Again", ColumnKind::Text));
        assert_eq!(
            table.refresh(bad, rows(), grant(&["payroll.read"]), NOW),
            Err(TableError::Duplicate("name".to_owned()))
        );
        assert_eq!(table.revision(), revision);
        assert_eq!(table.sort(), Some(&TableSort::desc("amount")));
        assert_eq!(table.page(), 1);
        assert_eq!(table.visible_ids(NOW), vec!["r2", "r1", "r3"]);
    }

    #[test]
    fn refresh_revokes_rows_when_the_grant_narrows() {
        let mut table = state();
        let report = table.refresh(columns(), rows(), grant(&[]), NOW).unwrap();
        assert_eq!(report.visible_rows, vec!["r2", "r1", "r3"]);
        assert!(report.revoked_rows.is_empty());
        let gone = table
            .refresh(columns(), rows(), TableGrant::dead(), NOW)
            .unwrap();
        assert_eq!(
            gone.revoked_rows,
            vec!["r2".to_owned(), "r1".to_owned(), "r3".to_owned()]
        );
        assert!(gone.visible_rows.is_empty());
        assert!(table.displayed_columns(NOW).is_empty());
    }

    #[test]
    fn empty_text_filter_clears_and_values_compare_by_kind() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "alp"), NOW)
            .unwrap();
        assert_eq!(
            table.set_filter(TableFilter::text("name", "  "), NOW),
            Ok(true)
        );
        assert!(table.filters().is_empty());
        assert_eq!(table.total(NOW), 3);
        let num = FieldValueView::Number(2);
        let band = FieldValueView::Number(10);
        assert_eq!(cmp_values(Some(&num), Some(&band)), Ordering::Less);
        assert_eq!(cmp_values(None, Some(&num)), Ordering::Less);
        assert_eq!(cmp_values(Some(&num), None), Ordering::Greater);
        assert_eq!(cmp_values(None, None), Ordering::Equal);
        assert_eq!(cell_text(Some(&FieldValueView::Boolean(true))), "Yes");
        assert_eq!(cell_text(None), "—");
    }

    #[test]
    fn state_stores_only_projected_rows_and_columns() {
        let table = state();
        let kept: Vec<String> = table
            .columns()
            .iter()
            .map(|column| column.id.clone())
            .collect();
        assert!(!kept.iter().any(|id| id == "secret"));
        assert!(kept.iter().any(|id| id == "salary"));
        assert_eq!(ids(table.rows()), vec!["r2", "r1", "r3"]);
        let first = &table.rows()[0];
        assert_eq!(first.get("secret"), None);
        assert!(first.get("salary").is_some());
        let narrow = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        assert!(!narrow.columns().iter().any(|column| column.id == "salary"));
        assert!(narrow.rows().iter().all(|row| row.get("salary").is_none()));
        let dead = TableState::new(columns(), rows(), TableGrant::dead(), 2).unwrap();
        assert!(dead.columns().is_empty());
        assert!(dead.rows().is_empty());
    }

    #[test]
    fn row_visible_rechecks_grant_filter_and_expiry() {
        let mut table = state();
        assert!(table.row_visible("r1", NOW));
        assert!(!table.row_visible("r4", NOW));
        assert!(!table.row_visible("missing", NOW));
        table
            .set_filter(TableFilter::text("name", "alp"), NOW)
            .unwrap();
        assert!(table.row_visible("r1", NOW));
        assert!(!table.row_visible("r2", NOW));
        let expiring = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 1_000);
        let mut timed = TableState::new(columns(), rows(), expiring, 2).unwrap();
        assert!(timed.row_visible("r1", NOW));
        assert!(!timed.row_visible("r1", NOW + 1_000));
        timed
            .refresh(columns(), rows(), TableGrant::dead(), NOW)
            .unwrap();
        assert!(!timed.row_visible("r1", NOW));
    }

    #[test]
    fn breakpoint_change_drops_hidden_filter_and_sort() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("note", "xray"), NOW)
            .unwrap();
        table.set_sort("note", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.total(NOW), 1);
        let revision = table.revision();
        assert!(table.set_breakpoint(WorkspaceBreakpoint::Compact));
        assert!(table.filters().is_empty());
        assert_eq!(table.sort(), None);
        assert_eq!(table.total(NOW), 3);
        assert_eq!(table.revision(), revision.saturating_add(1));
        assert!(table.set_breakpoint(WorkspaceBreakpoint::Wide));
        assert!(table.filters().is_empty());
        assert_eq!(table.sort(), None);
    }

    #[test]
    fn stale_hidden_sort_and_filter_entries_have_no_effect_on_results() {
        let mut table = state();
        table.set_breakpoint(WorkspaceBreakpoint::Compact);
        table.filters.push(TableFilter::text("note", "xray"));
        table.sort = Some(TableSort::asc("note"));
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r1", "r3"]);
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r2", "r1", "r3"]);
        assert_eq!(table.total(NOW), 3);
        table.filters.push(TableFilter::text("secret", "s1"));
        table.sort = Some(TableSort::desc("secret"));
        assert_eq!(ids(&table.ordered_rows(NOW)), vec!["r2", "r1", "r3"]);
        let mut narrow = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        narrow.sort = Some(TableSort::asc("salary"));
        narrow.filters.push(TableFilter::number("salary", 5));
        assert_eq!(ids(&narrow.ordered_rows(NOW)), vec!["r2", "r1", "r3"]);
        assert_eq!(narrow.total(NOW), 3);
        table.clear_filters();
        table.clear_sort();
        table.set_breakpoint(WorkspaceBreakpoint::Wide);
        table.set_filter(TableFilter::text("note", "xray"), NOW).unwrap();
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2"]);
    }

    #[test]
    fn refresh_with_expired_grant_projects_to_empty_then_restores() {
        let mut table = state();
        let expired = TableGrant::new(vec!["payroll.read".to_owned()], true, Some(NOW));
        table.refresh(columns(), rows(), expired, NOW).unwrap();
        assert!(table.columns().is_empty());
        assert!(table.rows().is_empty());
        assert!(table.visible_rows(NOW).is_empty());
        table
            .refresh(columns(), rows(), grant(&["payroll.read"]), NOW)
            .unwrap();
        assert_eq!(table.visible_ids(NOW), vec!["r2", "r1", "r3"]);
    }

    #[test]
    fn csv_export_neutralizes_spreadsheet_formula_prefixes() {
        let cols = vec![TableColumn::new("name", "Name", ColumnKind::Text).exportable(true)];
        let make = |id: &str, value: &str| {
            TableRow::new(id).value("name", FieldValueView::Text(value.to_owned()))
        };
        let data = vec![
            make("a", "=2+5"),
            make("b", "+cmd"),
            make("c", "-2+3"),
            make("d", "@SUM(A1)"),
            make("e", "  =x"),
            make("f", "\t=x"),
            make("g", "-5"),
            make("h", "plain"),
            make("i", "=a,b"),
        ];
        let table = TableState::new(cols, data, grant(&[]), 25).unwrap();
        assert_eq!(
            table.export_csv(&vec!["name".to_owned()], NOW).unwrap(),
            "Name\n'=2+5\n'+cmd\n'-2+3\n'@SUM(A1)\n'  =x\n'\t=x\n-5\nplain\n\"'=a,b\"\n"
        );
    }

    #[test]
    fn grant_from_work_binds_scope_and_expiry() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        let bound = TableGrant::from_work(&work, NOW).unwrap();
        assert!(bound.matches_work(&work, NOW));
        assert!(!bound.matches_work(&work, NOW + 60_000));
        let other_user = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-2".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(!bound.matches_work(&other_user, NOW));
        let other_role = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("viewer".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(!bound.matches_work(&other_role, NOW));
        let miskeyed = bound.clone().scope_key("co-other");
        assert!(!miskeyed.matches_work(&work, NOW));
        assert_ne!(scope_hash(&miskeyed), scope_hash(&bound));
        let no_perms = erpx_client::WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(!bound.matches_work(&no_perms, NOW));
        let longer = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 120_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(!bound.matches_work(&longer, NOW));
        let slug_work = |slug: &str| {
            erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some("payroll_approver".to_owned()),
                Some("bangkok".to_owned()),
                Some("finance".to_owned()),
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(None, Some(slug.to_owned()), None)
        };
        let slug_bound = TableGrant::from_work(&slug_work("acme"), NOW).unwrap();
        assert!(slug_bound.matches_work(&slug_work("acme"), NOW));
        assert!(!slug_bound.matches_work(&slug_work("other"), NOW));
        assert_ne!(
            grant_scope(&slug_bound),
            grant_scope(&TableGrant::from_work(&slug_work("other"), NOW).unwrap())
        );
        let unscoped = TableGrant::live_until(vec![], NOW + 1_000);
        assert!(!unscoped.is_live(NOW + 1_000));
        assert!(unscoped.is_live(NOW));
    }

    #[test]
    fn render_ctx_scoped_grant_binds_work_and_purges_on_slug_switch() {
        let slug_work = |slug: &str, role: &str| {
            erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some(role.to_owned()),
                Some("bangkok".to_owned()),
                Some("finance".to_owned()),
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(None, Some(slug.to_owned()), None)
        };
        let keyed = |work: &erpx_client::WorkContext| {
            let ctx = WorkspaceRenderContext::from_work(work, NOW).unwrap();
            TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
                .scope_key(ctx.scope())
        };
        let acme = keyed(&slug_work("acme", "payroll_approver"));
        assert!(acme.matches_work(&slug_work("acme", "payroll_approver"), NOW));
        assert!(!acme.matches_work(&slug_work("other", "payroll_approver"), NOW));
        assert!(!acme.matches_work(&slug_work("acme", "viewer"), NOW));
        assert!(
            !TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
                .matches_work(&slug_work("acme", "payroll_approver"), NOW)
        );
        let id_work = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("finance".to_owned()),
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        let id_ctx = WorkspaceRenderContext::from_work(&id_work, NOW).unwrap();
        let id_keyed =
            TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
                .scope_key(id_ctx.scope());
        assert!(id_keyed.matches_work(&id_work, NOW));
        let partial = |role: Option<&str>, branch: Option<&str>| {
            erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                role.map(str::to_owned),
                branch.map(str::to_owned),
                None,
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(None, Some("acme".to_owned()), None)
        };
        let work_a = partial(Some("payroll_approver"), None);
        let work_b = partial(None, Some("payroll_approver"));
        let ctx_a = WorkspaceRenderContext::from_work(&work_a, NOW).unwrap();
        let ctx_b = WorkspaceRenderContext::from_work(&work_b, NOW).unwrap();
        assert_eq!(ctx_a.scope(), ctx_b.scope());
        let keyed_a = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
            .scope_key(ctx_a.scope());
        let keyed_b = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
            .scope_key(ctx_b.scope());
        assert!(!keyed_a.matches_work(&work_b, NOW));
        assert!(!keyed_b.matches_work(&work_a, NOW));
        assert!(!keyed_a.matches_work(&work_a, NOW));
        let bound_a = TableGrant::from_work(&work_a, NOW)
            .unwrap()
            .scope_key(ctx_a.scope());
        assert!(bound_a.matches_work(&work_a, NOW));
        assert!(!bound_a.matches_work(&work_b, NOW));
        let other = keyed(&slug_work("other", "payroll_approver"));
        assert_ne!(grant_scope(&acme), grant_scope(&other));
        assert_ne!(scope_hash(&acme), scope_hash(&other));
        let live_acme = TableGrant::live(vec!["payroll.read".to_owned()])
            .scope_key(acme.scope_key.as_deref().unwrap());
        let live_other = TableGrant::live(vec!["payroll.read".to_owned()])
            .scope_key(other.scope_key.as_deref().unwrap());
        let mut table = TableState::new(columns(), rows(), acme.clone(), 2).unwrap();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        table.refresh(columns(), rows(), acme.clone(), NOW).unwrap();
        assert_eq!(table.page(), 1);
        assert_eq!(table.goto_cursor(&cursor, NOW), Ok(1));
        let report = table.refresh(columns(), rows(), other, NOW).unwrap();
        assert_eq!(report.dropped_filters, vec!["name".to_owned()]);
        assert!(report.sort_cleared);
        assert!(report.page_clamped);
        assert_eq!(table.page(), 0);
        assert!(table.filters().is_empty());
        assert_eq!(table.sort(), None);
        assert_eq!(
            table.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let mut live_table = TableState::new(columns(), rows(), live_acme, 2).unwrap();
        live_table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(live_table.set_page(1, NOW), 1);
        let live_cursor = live_table.cursor(NOW);
        let live_report = live_table
            .refresh(columns(), rows(), live_other, NOW)
            .unwrap();
        assert!(live_report.sort_cleared);
        assert!(live_report.page_clamped);
        assert_eq!(live_table.page(), 0);
        assert_eq!(live_table.sort(), None);
        assert_eq!(
            live_table.goto_cursor(&live_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn live_now_never_uses_a_clock_behind_the_dynamic_one() {
        assert_eq!(live_now(100, Some(50)), 100);
        assert_eq!(live_now(100, Some(200)), 200);
        assert_eq!(live_now(100, None), 100);
    }

    #[test]
    fn stamp_rejects_handlers_from_an_older_revision_or_grant() {
        let mut table = state();
        let stamp = table.stamp();
        assert!(table.matches_stamp(&stamp));
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert!(!table.matches_stamp(&stamp));
        let stamp = table.stamp();
        assert!(table.matches_stamp(&stamp));
        table
            .refresh(
                columns(),
                rows(),
                TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 9_999),
                NOW,
            )
            .unwrap();
        assert!(!table.matches_stamp(&stamp));
    }

    #[test]
    fn refresh_reports_rows_revoked_when_clock_passes_the_old_grant_expiry() {
        let timed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 1_000);
        let mut table = TableState::new(columns(), rows(), timed, 2).unwrap();
        assert_eq!(table.visible_ids(NOW), vec!["r2", "r1", "r3"]);
        let report = table
            .refresh(columns(), rows(), TableGrant::dead(), NOW + 2_000)
            .unwrap();
        assert_eq!(report.revoked_rows, vec!["r2", "r1", "r3"]);
        assert!(report.visible_rows.is_empty());
    }

    #[test]
    fn page_size_change_stays_in_sync_with_the_stored_source() {
        let mut table = state();
        assert!(table.set_page_size(10, NOW));
        assert!(table.matches_source(
            &columns(),
            &rows(),
            &grant(&["payroll.read"]),
            10,
            NOW,
        ));
    }

    #[test]
    fn grant_and_schema_change_immediately_purges_stale_view_state() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table
            .set_filter(TableFilter::number("salary", 9), NOW)
            .unwrap();
        table
            .set_filter(TableFilter::range("amount", Some(5), Some(35)), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        let stamp_before = table.stamp();
        let mut next_columns = columns();
        for column in next_columns.iter_mut() {
            if column.id == "amount" {
                column.visible = false;
            }
        }
        let report = table
            .refresh(next_columns, rows(), grant(&[]), NOW)
            .unwrap();
        assert_eq!(
            report.dropped_filters,
            vec!["salary".to_owned(), "amount".to_owned()]
        );
        assert!(report.sort_cleared);
        assert_eq!(
            table.filters().to_vec(),
            vec![TableFilter::text("name", "a")]
        );
        assert_eq!(table.filter("salary"), None);
        assert_eq!(table.filter("amount"), None);
        assert_eq!(table.sort(), None);
        assert_eq!(
            table.displayed_ids(NOW),
            vec![
                "name".to_owned(),
                "active".to_owned(),
                "note".to_owned(),
                "code".to_owned()
            ]
        );
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r2", "r1", "r3"]);
        assert!(!table.row_visible("r4", NOW));
        assert!(!table.matches_stamp(&stamp_before));
        assert!(table.matches_stamp(&table.stamp()));
    }

    #[test]
    fn schema_kind_and_capability_changes_drop_stale_filter_and_sort() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table
            .set_filter(TableFilter::boolean("active", true), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        let mut next_columns = columns();
        for column in next_columns.iter_mut() {
            match column.id.as_str() {
                "name" => column.filterable = false,
                "amount" => column.sortable = false,
                "active" => column.kind = ColumnKind::Text,
                _ => {}
            }
        }
        let next_rows = vec![
            TableRow::new("r1")
                .value("name", FieldValueView::Text("alpha".to_owned()))
                .value("amount", FieldValueView::Number(10))
                .value("active", FieldValueView::Text("yes".to_owned())),
            TableRow::new("r2")
                .value("name", FieldValueView::Text("Beta, Inc".to_owned()))
                .value("amount", FieldValueView::Number(30))
                .value("active", FieldValueView::Text("no".to_owned())),
        ];
        let report = table
            .refresh(next_columns, next_rows, grant(&["payroll.read"]), NOW)
            .unwrap();
        assert_eq!(
            report.dropped_filters,
            vec!["name".to_owned(), "active".to_owned()]
        );
        assert!(report.sort_cleared);
        assert!(table.filters().is_empty());
        assert_eq!(table.filter("name"), None);
        assert_eq!(table.filter("active"), None);
        assert_eq!(table.sort(), None);
        assert_eq!(ids(&table.filtered_rows(NOW)), vec!["r1", "r2"]);
    }

    #[test]
    fn refresh_then_page_size_sync_converges_with_stored_source() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table
            .refresh(columns(), rows(), grant(&["payroll.read"]), NOW)
            .unwrap();
        assert!(table.set_page_size(1, NOW));
        assert!(table.matches_source(
            &columns(),
            &rows(),
            &grant(&["payroll.read"]),
            1,
            NOW,
        ));
        assert_eq!(table.page_size(), 1);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2"]);
    }

    #[test]
    fn stale_cursor_denied_after_filter_sort_and_company_changes() {
        let mut table = state();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        assert_eq!(table.goto_cursor(&cursor, NOW), Ok(1));
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(table.page(), 0);
        assert_eq!(
            table.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(table.page(), 0);
        let mut sorted = state();
        sorted.set_page(1, NOW);
        let sort_cursor = sorted.cursor(NOW);
        sorted.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(
            sorted.goto_cursor(&sort_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let company = |id: &str| {
            let work = erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some("payroll_approver".to_owned()),
                Some("bangkok".to_owned()),
                None,
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(Some(id.to_owned()), None, None);
            TableGrant::from_work(&work, NOW).unwrap()
        };
        let mut scoped = TableState::new(columns(), rows(), company("co-acme"), 2).unwrap();
        assert_eq!(scoped.set_page(1, NOW), 1);
        let company_cursor = scoped.cursor(NOW);
        scoped
            .refresh(columns(), rows(), company("co-acme"), NOW)
            .unwrap();
        assert_eq!(scoped.page(), 1);
        assert_eq!(scoped.goto_cursor(&company_cursor, NOW), Ok(1));
        scoped
            .refresh(columns(), rows(), company("co-other"), NOW)
            .unwrap();
        assert_eq!(scoped.page(), 0);
        assert_eq!(
            scoped.goto_cursor(&company_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let mut resized = state();
        resized.set_page(1, NOW);
        let size_cursor = resized.cursor(NOW);
        assert!(resized.set_page_size(1, NOW));
        assert_eq!(resized.page(), 0);
        assert_eq!(
            resized.goto_cursor(&size_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn stale_cursor_and_response_do_not_cross_bindings_at_same_scope() {
        let acme = grant(&["payroll.read"]).scope_key("co-acme");
        let other_rows = vec![TableRow::new("r9")
            .value("name", FieldValueView::Text("Other".to_owned()))
            .value("amount", FieldValueView::Number(99))];
        let mut pending = TableState::new(columns(), rows(), acme.clone(), 2).unwrap();
        pending
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(pending.set_page(1, NOW), 1);
        let pending_epoch = pending.query_epoch();
        let pending_cursor = pending.cursor(NOW);
        let mut bound =
            TableState::new(columns(), other_rows, acme.clone(), 2).unwrap();
        bound
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_ne!(bound.query_epoch(), pending_epoch);
        assert_eq!(
            bound.goto_cursor(&pending_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(bound.page(), 0);
        assert_eq!(
            bound.refresh_for_epoch(pending_epoch, columns(), rows(), acme, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(ids(&bound.rows()), vec!["r9".to_owned()]);
    }

    #[test]
    fn stale_cursor_restore_clamps_page_after_last_rows_vanish() {
        let timed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 1_000);
        let mut table = TableState::new(columns(), rows(), timed, 2).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        assert_eq!(
            table.goto_cursor(&cursor, NOW + 2_000),
            Err(TableError::StaleCursor)
        );
        assert_eq!(table.page(), 0);
        assert_eq!(table.page(), table.clamped_page(NOW + 2_000));
        assert!(table.page_rows(NOW + 2_000).is_empty());
    }

    #[test]
    fn stale_epoch_result_is_rejected_before_replacing_rows() {
        let mut table = state();
        assert_eq!(table.set_page(1, NOW), 1);
        let epoch = table.query_epoch();
        let cursor = table.cursor(NOW);
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        let filter_epoch = table.query_epoch();
        table.set_sort("amount", SortDir::Desc, NOW).unwrap();
        assert_eq!(table.page(), 0);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2", "r3"]);
        let revision = table.revision();
        let stale_rows = vec![rows().remove(1)];
        assert_eq!(
            table.refresh_for_epoch(
                epoch,
                columns(),
                stale_rows.clone(),
                grant(&["payroll.read"]),
                NOW
            ),
            Err(TableError::StaleCursor)
        );
        assert_eq!(
            table.refresh_for_epoch(
                filter_epoch,
                columns(),
                stale_rows.clone(),
                grant(&["payroll.read"]),
                NOW
            ),
            Err(TableError::StaleCursor)
        );
        assert_eq!(table.revision(), revision);
        assert_eq!(table.page(), 0);
        assert_eq!(ids(&table.rows()), vec!["r2", "r1", "r3"]);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2", "r3"]);
        assert_eq!(table.goto_cursor(&cursor, NOW), Err(TableError::StaleCursor));
        let accepted_cursor = table.cursor(NOW);
        let report = table
            .refresh_for_epoch(
                table.query_epoch(),
                columns(),
                stale_rows,
                grant(&["payroll.read"]),
                NOW,
            )
            .unwrap();
        assert_eq!(report.visible_rows, vec!["r1".to_owned()]);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r1"]);
        assert_eq!(
            table.goto_cursor(&accepted_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn pending_page_result_bound_to_current_grant_after_tenant_or_role_switch() {
        let acme = grant(&["payroll.read"]).scope_key("co-acme");
        let mut pending_state = TableState::new(columns(), rows(), acme.clone(), 2).unwrap();
        assert_eq!(pending_state.set_page(1, NOW), 1);
        let pending_epoch = pending_state.query_epoch();
        let pending_cursor = pending_state.cursor(NOW);
        let other_rows = vec![TableRow::new("r9")
            .value("name", FieldValueView::Text("Other".to_owned()))
            .value("amount", FieldValueView::Number(99))];
        let mut fresh_other = TableState::new(
            columns(),
            other_rows.clone(),
            grant(&["payroll.read"]).scope_key("co-other"),
            2,
        )
        .unwrap();
        assert_ne!(fresh_other.query_epoch(), pending_epoch);
        assert_eq!(
            fresh_other.refresh_for_epoch(pending_epoch, columns(), rows(), acme.clone(), NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(fresh_other.revision(), 0);
        assert_eq!(ids(&fresh_other.page_rows(NOW)), vec!["r9"]);
        assert_eq!(
            fresh_other.goto_cursor(&pending_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let mut narrowed = TableState::new(columns(), rows(), grant(&[]), 2).unwrap();
        assert_ne!(narrowed.query_epoch(), pending_epoch);
        assert_eq!(
            narrowed.refresh_for_epoch(
                pending_epoch,
                columns(),
                rows(),
                grant(&["payroll.read"]),
                NOW
            ),
            Err(TableError::StaleCursor)
        );
        assert_eq!(ids(&narrowed.rows()), vec!["r2", "r1", "r3"]);
        assert!(
            narrowed
                .displayed_columns(NOW)
                .iter()
                .all(|column| column.id != "salary")
        );
        let accepted = fresh_other
            .refresh_for_epoch(
                fresh_other.query_epoch(),
                columns(),
                other_rows,
                grant(&["payroll.read"]).scope_key("co-other"),
                NOW,
            )
            .unwrap();
        assert_eq!(accepted.visible_rows, vec!["r9".to_owned()]);
        assert_eq!(ids(&fresh_other.page_rows(NOW)), vec!["r9"]);
    }

    #[test]
    fn grant_renewal_keeps_page_and_cursor() {
        let timed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000);
        let mut table = TableState::new(columns(), rows(), timed, 2).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        let renewed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 120_000);
        let report = table.refresh(columns(), rows(), renewed, NOW).unwrap();
        assert!(!report.page_clamped);
        assert_eq!(table.page(), 1);
        assert_eq!(table.goto_cursor(&cursor, NOW), Ok(1));
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r3"]);
    }

    #[test]
    fn page_keys_walk_and_clamp() {
        assert_eq!(
            page_key(&Key::Named(NamedKey::ArrowRight)),
            Some(TablePageKey::Next)
        );
        assert_eq!(
            page_key(&Key::Named(NamedKey::PageDown)),
            Some(TablePageKey::Next)
        );
        assert_eq!(
            page_key(&Key::Named(NamedKey::ArrowLeft)),
            Some(TablePageKey::Prev)
        );
        assert_eq!(
            page_key(&Key::Named(NamedKey::PageUp)),
            Some(TablePageKey::Prev)
        );
        assert_eq!(
            page_key(&Key::Named(NamedKey::Home)),
            Some(TablePageKey::First)
        );
        assert_eq!(
            page_key(&Key::Named(NamedKey::End)),
            Some(TablePageKey::Last)
        );
        assert_eq!(page_key(&Key::Named(NamedKey::Escape)), None);
        let mut table = state();
        assert!(!table.page_by_key(TablePageKey::Prev, NOW));
        assert!(!table.page_by_key(TablePageKey::First, NOW));
        assert!(table.page_by_key(TablePageKey::Next, NOW));
        assert_eq!(table.page(), 1);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r3"]);
        assert!(!table.page_by_key(TablePageKey::Next, NOW));
        assert!(!table.page_by_key(TablePageKey::Last, NOW));
        assert!(table.page_by_key(TablePageKey::First, NOW));
        assert_eq!(table.page(), 0);
        assert!(table.page_by_key(TablePageKey::Last, NOW));
        assert_eq!(table.page(), 1);
        assert!(table.page_by_key(TablePageKey::Prev, NOW));
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2", "r1"]);
    }

    #[test]
    fn tenant_switch_clears_view_and_denies_stale_cursor_stamp_and_rows() {
        let company = |id: &str, perms: Vec<String>| {
            let work = erpx_client::WorkContext::new(
                true,
                perms,
                Vec::new(),
                Some("payroll_approver".to_owned()),
                Some("bangkok".to_owned()),
                None,
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(Some(id.to_owned()), None, None);
            TableGrant::from_work(&work, NOW).unwrap()
        };
        let mut table = TableState::new(
            columns(),
            rows(),
            company("co-acme", vec!["payroll.read".to_owned()]),
            2,
        )
        .unwrap();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let stamp = table.stamp();
        let cursor = table.cursor(NOW);
        let other_rows = vec![TableRow::new("r9")
            .value("name", FieldValueView::Text("Other".to_owned()))
            .value("amount", FieldValueView::Number(99))];
        let report = table
            .refresh(
                columns(),
                other_rows,
                company("co-other", vec!["payroll.read".to_owned()]),
                NOW,
            )
            .unwrap();
        assert_eq!(report.dropped_filters, vec!["name".to_owned()]);
        assert!(report.sort_cleared);
        assert!(report.page_clamped);
        assert_eq!(table.page(), 0);
        assert!(table.filters().is_empty());
        assert_eq!(table.sort(), None);
        assert!(!table.matches_stamp(&stamp));
        assert_eq!(
            table.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(table.page(), 0);
        assert!(!table.row_visible("r1", NOW));
        assert!(table.row_visible("r9", NOW));
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r9".to_owned()]);
        let fresh_acme = TableState::new(
            columns(),
            rows(),
            company("co-acme", vec!["payroll.read".to_owned()]),
            2,
        )
        .unwrap();
        let mut fresh_other = TableState::new(
            columns(),
            rows(),
            company("co-other", vec!["payroll.read".to_owned()]),
            2,
        )
        .unwrap();
        assert_eq!(
            fresh_other.goto_cursor(&fresh_acme.cursor(NOW), NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(fresh_other.page(), 0);
        fresh_other
            .set_filter(TableFilter::number("salary", 9), NOW)
            .unwrap();
        fresh_other.set_sort("salary", SortDir::Asc, NOW).unwrap();
        let approved_cursor = fresh_other.cursor(NOW);
        let approved_stamp = fresh_other.stamp();
        let narrowed = fresh_other
            .refresh(columns(), rows(), company("co-other", Vec::new()), NOW)
            .unwrap();
        assert_eq!(narrowed.dropped_filters, vec!["salary".to_owned()]);
        assert!(narrowed.sort_cleared);
        assert!(fresh_other.filters().is_empty());
        assert_eq!(fresh_other.sort(), None);
        assert!(!fresh_other.matches_stamp(&approved_stamp));
        assert_eq!(
            fresh_other.goto_cursor(&approved_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn scope_encoding_separates_colliding_fields_and_expired_cursor_denied() {
        let scoped = |user: Option<&str>, company: Option<&str>| TableGrant {
            permissions: vec!["payroll.read".to_owned()],
            valid: true,
            expires_at: Some(NOW + 60_000),
            user_id: user.map(str::to_owned),
            company_id: company.map(str::to_owned),
            role: None,
            branch_slug: None,
            department_slug: None,
            scope_key: None,
        };
        let joined = scoped(Some("a|b"), Some("c"));
        let split = scoped(Some("a"), Some("b|c"));
        assert_ne!(grant_scope(&joined), grant_scope(&split));
        assert_ne!(scope_hash(&joined), scope_hash(&split));
        assert_ne!(grant_stamp(&joined), grant_stamp(&split));
        assert_ne!(
            grant_scope(&scoped(None, None)),
            grant_scope(&scoped(Some("-"), None))
        );
        assert_ne!(
            grant_stamp(&TableGrant::live(vec!["a,b".to_owned()])),
            grant_stamp(&TableGrant::live(vec![
                "a".to_owned(),
                "b".to_owned()
            ]))
        );
        let keyed_acme = TableGrant::live(vec!["payroll.read".to_owned()]).scope_key("co-acme");
        let keyed_other = TableGrant::live(vec!["payroll.read".to_owned()]).scope_key("co-other");
        let keyed_acme_again =
            TableGrant::live(vec!["payroll.read".to_owned()]).scope_key("co-acme");
        assert_ne!(scope_hash(&keyed_acme), scope_hash(&keyed_other));
        assert_eq!(scope_hash(&keyed_acme), scope_hash(&keyed_acme_again));
        assert_ne!(
            scope_hash(&keyed_acme),
            scope_hash(&TableGrant::live(vec!["payroll.read".to_owned()]))
        );
        let mut table = TableState::new(columns(), rows(), joined.clone(), 2).unwrap();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        let report = table.refresh(columns(), rows(), split, NOW).unwrap();
        assert_eq!(report.dropped_filters, vec!["name".to_owned()]);
        assert!(report.sort_cleared);
        assert!(report.page_clamped);
        assert_eq!(table.page(), 0);
        assert!(table.filters().is_empty());
        assert_eq!(table.sort(), None);
        assert_eq!(
            table.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let mut timed = TableState::new(
            columns(),
            rows(),
            TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 1_000),
            2,
        )
        .unwrap();
        assert_eq!(timed.set_page(1, NOW), 1);
        let timed_cursor = timed.cursor(NOW);
        assert_eq!(timed.goto_cursor(&timed_cursor, NOW), Ok(1));
        assert_eq!(
            timed.goto_cursor(&timed_cursor, NOW + 1_000),
            Err(TableError::StaleCursor)
        );
        assert_eq!(timed.page(), timed.clamped_page(NOW + 1_000));
        assert_eq!(timed.page(), 0);
        let slug_company = |slug: &str| {
            let work = erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some("payroll_approver".to_owned()),
                Some("bangkok".to_owned()),
                None,
                Some(NOW + 60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(None, Some(slug.to_owned()), None);
            TableGrant::from_work(&work, NOW).unwrap()
        };
        let mut slug_table =
            TableState::new(columns(), rows(), slug_company("acme"), 2).unwrap();
        slug_table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        slug_table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(slug_table.set_page(1, NOW), 1);
        let slug_cursor = slug_table.cursor(NOW);
        slug_table
            .refresh(columns(), rows(), slug_company("acme"), NOW)
            .unwrap();
        assert_eq!(slug_table.page(), 1);
        assert_eq!(slug_table.goto_cursor(&slug_cursor, NOW), Ok(1));
        let slug_report = slug_table
            .refresh(columns(), rows(), slug_company("other"), NOW)
            .unwrap();
        assert_eq!(slug_report.dropped_filters, vec!["name".to_owned()]);
        assert!(slug_report.sort_cleared);
        assert!(slug_report.page_clamped);
        assert_eq!(slug_table.page(), 0);
        assert!(slug_table.filters().is_empty());
        assert_eq!(slug_table.sort(), None);
        assert_eq!(
            slug_table.goto_cursor(&slug_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn clear_and_sort_changes_reset_page_and_deny_cursor() {
        let mut table = state();
        table.set_filter(TableFilter::text("name", "a"), NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        assert!(table.clear_filter("name"));
        assert_eq!(table.page(), 0);
        assert_eq!(table.goto_cursor(&cursor, NOW), Err(TableError::StaleCursor));
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let sort_cursor = table.cursor(NOW);
        assert!(table.clear_sort());
        assert_eq!(table.page(), 0);
        assert_eq!(
            table.goto_cursor(&sort_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        table.set_filter(TableFilter::text("name", "a"), NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let filter_cursor = table.cursor(NOW);
        assert!(table.clear_filters());
        assert_eq!(table.page(), 0);
        assert_eq!(
            table.goto_cursor(&filter_cursor, NOW),
            Err(TableError::StaleCursor)
        );
    }

    #[test]
    fn cursor_denied_when_filter_or_sort_identity_differs_at_same_epoch() {
        let mut source = state();
        source
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(source.set_page(1, NOW), 1);
        let cursor = source.cursor(NOW);
        let mut twin = state();
        twin.set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(twin.query_epoch(), cursor.epoch);
        assert_eq!(twin.goto_cursor(&cursor, NOW), Ok(1));
        let mut sorted = state();
        sorted.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(sorted.query_epoch(), cursor.epoch);
        assert_eq!(
            sorted.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(sorted.page(), 0);
        let mut other_filter = state();
        other_filter
            .set_filter(TableFilter::text("name", "alp"), NOW)
            .unwrap();
        assert_eq!(other_filter.query_epoch(), cursor.epoch);
        assert_eq!(
            other_filter.goto_cursor(&cursor, NOW),
            Err(TableError::StaleCursor)
        );
        let mut descending = state();
        descending.set_sort("amount", SortDir::Desc, NOW).unwrap();
        assert_eq!(descending.set_page(1, NOW), 1);
        let sort_cursor = descending.cursor(NOW);
        let mut ascending = state();
        ascending.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(ascending.query_epoch(), sort_cursor.epoch);
        assert_eq!(
            ascending.goto_cursor(&sort_cursor, NOW),
            Err(TableError::StaleCursor)
        );
        assert_eq!(ascending.page(), 0);
    }

    #[test]
    fn permission_change_denies_cursor_and_denied_goto_returns_to_first_page() {
        let mut table = state();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        let widened = grant(&["payroll.read", "unused.read"]);
        table.refresh(columns(), rows(), widened, NOW).unwrap();
        assert_eq!(table.page(), 1);
        assert_eq!(table.goto_cursor(&cursor, NOW), Err(TableError::StaleCursor));
        assert_eq!(table.page(), 0);
        assert_eq!(ids(&table.page_rows(NOW)), vec!["r2", "r1"]);
        assert_eq!(table.goto_cursor(&table.cursor(NOW), NOW), Ok(0));
        let mut source = state();
        source
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        assert_eq!(source.set_page(1, NOW), 1);
        let foreign = source.cursor(NOW);
        let mut sorted = state();
        sorted.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(sorted.set_page(1, NOW), 1);
        assert_eq!(sorted.goto_cursor(&foreign, NOW), Err(TableError::StaleCursor));
        assert_eq!(sorted.page(), 0);
        assert_eq!(ids(&sorted.page_rows(NOW)), vec!["r1", "r3"]);
    }

    #[test]
    fn denied_sort_is_hidden_from_indicators() {
        let mut table = state();
        table.set_sort("salary", SortDir::Asc, NOW).unwrap();
        assert_eq!(displayed_sort(&table, NOW), Some(&TableSort::asc("salary")));
        assert_eq!(sort_arrow(displayed_sort(&table, NOW), "salary"), " ↑");
        assert_eq!(sort_word(displayed_sort(&table, NOW), "salary"), "ascending");
        let timed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 1_000);
        let mut timed = TableState::new(columns(), rows(), timed, 2).unwrap();
        timed.set_sort("amount", SortDir::Desc, NOW).unwrap();
        assert_eq!(displayed_sort(&timed, NOW + 1_000), None);
        assert_eq!(sort_arrow(displayed_sort(&timed, NOW + 1_000), "amount"), "");
        assert_eq!(sort_word(displayed_sort(&timed, NOW + 1_000), "amount"), "none");
        let mut hidden = state();
        hidden.set_breakpoint(WorkspaceBreakpoint::Compact);
        hidden.sort = Some(TableSort::asc("note"));
        assert_eq!(displayed_sort(&hidden, NOW), None);
        assert_eq!(sort_arrow(displayed_sort(&hidden, NOW), "note"), "");
        hidden.sort = Some(TableSort::asc("code"));
        assert_eq!(displayed_sort(&hidden, NOW), None);
        hidden.sort = Some(TableSort::asc("salary"));
        assert_eq!(displayed_sort(&hidden, NOW), Some(&TableSort::asc("salary")));
    }

    #[test]
    fn identity_change_discards_previous_filter_sort_page_and_cursor() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let cursor = table.cursor(NOW);
        let mut owner = "tbl-old".to_owned();
        let mut slot = Some(table);
        assert!(!sync_owner(&mut owner, &mut slot, "tbl-old", || Some(state())));
        let kept = slot.as_ref().unwrap();
        assert_eq!(kept.filters().len(), 1);
        assert_eq!(kept.sort(), Some(&TableSort::asc("amount")));
        assert_eq!(kept.page(), 1);
        assert!(sync_owner(&mut owner, &mut slot, "tbl-new", || Some(state())));
        assert_eq!(owner, "tbl-new");
        let fresh = slot.as_ref().unwrap();
        assert!(fresh.filters().is_empty());
        assert_eq!(fresh.sort(), None);
        assert_eq!(fresh.page(), 0);
        assert_eq!(fresh.query_epoch(), state().query_epoch());
        let mut stale = fresh.clone();
        assert_eq!(stale.goto_cursor(&cursor, NOW), Err(TableError::StaleCursor));
        assert!(!sync_owner(&mut owner, &mut slot, "tbl-new", || Some(state())));
        assert_eq!(slot.as_ref().unwrap().page(), 0);
    }

    #[test]
    fn same_dom_id_with_new_grant_scope_resets_table_state() {
        let mut table = state();
        table
            .set_filter(TableFilter::text("name", "a"), NOW)
            .unwrap();
        table.set_sort("amount", SortDir::Asc, NOW).unwrap();
        assert_eq!(table.set_page(1, NOW), 1);
        let acme = grant(&["payroll.read"]).scope_key("co-acme");
        let mut owner = owner_key("tbl", &acme);
        let mut slot = Some(table);
        let renewed = TableGrant::live_until(vec!["payroll.read".to_owned()], NOW + 60_000)
            .scope_key("co-acme");
        assert!(!sync_owner(
            &mut owner,
            &mut slot,
            &owner_key("tbl", &renewed),
            || Some(state())
        ));
        let kept = slot.as_ref().unwrap();
        assert_eq!(kept.filters().len(), 1);
        assert_eq!(kept.sort(), Some(&TableSort::asc("amount")));
        assert_eq!(kept.page(), 1);
        let other = grant(&["payroll.read"]).scope_key("co-other");
        assert_ne!(owner_key("tbl", &acme), owner_key("tbl", &other));
        assert!(sync_owner(
            &mut owner,
            &mut slot,
            &owner_key("tbl", &other),
            || Some(state())
        ));
        let fresh = slot.as_ref().unwrap();
        assert!(fresh.filters().is_empty());
        assert_eq!(fresh.sort(), None);
        assert_eq!(fresh.page(), 0);
        assert_eq!(fresh.query_epoch(), state().query_epoch());
    }

    #[test]
    fn negative_number_input_is_held_raw_until_parseable() {
        assert_eq!(number_input("-"), None);
        assert_eq!(number_input(""), None);
        assert_eq!(number_input("-5"), Some(-5));
        assert_eq!(number_input(" -5 "), Some(-5));
        let stamp = vec!["s1".to_owned()];
        let held = Some((stamp.clone(), "-".to_owned()));
        let filter = Some(TableFilter::number("amount", 5));
        assert_eq!(
            number_display(held.as_ref(), &stamp, filter.as_ref()),
            "-"
        );
        let stale = vec!["s2".to_owned()];
        assert_eq!(
            number_display(held.as_ref(), &stale, filter.as_ref()),
            "5"
        );
        assert_eq!(number_display(None, &stamp, filter.as_ref()), "5");
    }

    #[derive(Clone, PartialEq)]
    struct TableSwitchPayload {
        columns: Vec<TableColumn>,
        rows: Vec<TableRow>,
        grant: TableGrant,
        width: u32,
        page_size: u32,
        now_ms: i64,
    }

    #[derive(Clone, PartialEq)]
    struct TableSwitchProps {
        held: std::rc::Rc<std::cell::RefCell<Option<Signal<TableSwitchPayload>>>>,
        initial: TableSwitchPayload,
        rows_log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        revoked_log: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    fn table_switch_root(props: TableSwitchProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let payload = current.read().clone();
        let rows_log = props.rows_log.clone();
        let on_row = Some(EventHandler::new(move |id: String| {
            rows_log.borrow_mut().push(id);
        }));
        let revoked_log = props.revoked_log.clone();
        let on_revoked = Some(EventHandler::new(move |ids: Vec<String>| {
            revoked_log.borrow_mut().extend(ids);
        }));
        rsx! {
            WorkspaceTable {
                dom_id: "tbl",
                title: "Roster",
                columns: payload.columns,
                rows: payload.rows,
                grant: payload.grant,
                width: payload.width,
                page_size: payload.page_size,
                now_ms: payload.now_ms,
                on_export: None,
                on_row: on_row,
                on_revoked: on_revoked,
            }
        }
    }

    #[test]
    fn mounted_smaller_permitted_set_resets_page_and_revokes_selection() {
        use crate::graph_editor::render_harness::{held, Live};
        let rows_log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let revoked_log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let held = held();
        let mut live = Live::start(
            table_switch_root,
            TableSwitchProps {
                held: held.clone(),
                initial: TableSwitchPayload {
                    columns: columns(),
                    rows: rows(),
                    grant: grant(&["payroll.read"]),
                    width: 1400,
                    page_size: 2,
                    now_ms: NOW,
                },
                rows_log: rows_log.clone(),
                revoked_log: revoked_log.clone(),
            },
            held,
        );
        assert!(live.text().contains("Salary"));
        assert!(live.text().contains("Note"));
        assert!(!live.text().contains("Secret"));
        live.click("View");
        assert_eq!(*rows_log.borrow(), vec!["r2".to_owned()]);
        live.click("Next");
        assert!(live.text().contains("Gamma"));
        live.click("View");
        assert_eq!(*rows_log.borrow(), vec!["r2".to_owned(), "r3".to_owned()]);
        live.set(TableSwitchPayload {
            columns: columns(),
            rows: vec![rows()[1].clone()],
            grant: grant(&["payroll.read"]),
            width: 1400,
            page_size: 2,
            now_ms: NOW,
        });
        let text = live.text();
        assert!(text.contains("Page 1 of 1"), "{text}");
        assert!(text.contains("alpha"), "{text}");
        assert!(!text.contains("Gamma"), "{text}");
        assert!(!text.contains("Beta"), "{text}");
        assert_eq!(
            *revoked_log.borrow(),
            vec!["r2".to_owned(), "r3".to_owned()]
        );
        assert!(live.button_disabled("Next"));
        live.click("View");
        assert_eq!(
            *rows_log.borrow(),
            vec!["r2".to_owned(), "r3".to_owned(), "r1".to_owned()]
        );
        live.set(TableSwitchPayload {
            columns: columns(),
            rows: rows(),
            grant: grant(&[]),
            width: 1400,
            page_size: 2,
            now_ms: NOW,
        });
        assert!(!live.text().contains("Salary"));
        live.set(TableSwitchPayload {
            columns: columns(),
            rows: rows(),
            grant: grant(&["payroll.read"]),
            width: 500,
            page_size: 2,
            now_ms: NOW,
        });
        let text = live.text();
        assert!(!text.contains("Note"), "{text}");
        assert!(text.contains("Salary"), "{text}");
        assert!(text.contains("alpha"), "{text}");
        live.click("Next");
        assert!(live.text().contains("Gamma"));
        live.set(TableSwitchPayload {
            columns: columns(),
            rows: vec![rows()[1].clone()],
            grant: grant(&["payroll.read"]).scope_key("co-other"),
            width: 500,
            page_size: 2,
            now_ms: NOW,
        });
        let text = live.text();
        assert!(text.contains("Page 1 of 1"), "{text}");
        assert!(!text.contains("Gamma"), "{text}");
        assert_eq!(
            *revoked_log.borrow(),
            vec![
                "r2".to_owned(),
                "r3".to_owned(),
                "r2".to_owned(),
                "r3".to_owned()
            ]
        );
    }
}
