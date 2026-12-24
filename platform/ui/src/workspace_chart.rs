use std::collections::BTreeSet;
use std::fmt;

use dioxus::prelude::*;
use erpx_contracts::workspace::{MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_TITLE_CHARS};

use crate::workspace_renderer::FieldValueView;

pub const MAX_CHART_SERIES: usize = 8;
pub const MAX_CHART_POINTS: usize = 256;

const PLOT_X0: f64 = 48.0;
const PLOT_X1: f64 = 632.0;
const PLOT_Y0: f64 = 16.0;
const PLOT_Y1: f64 = 296.0;
const VIEW_W: f64 = 640.0;
const VIEW_H: f64 = 340.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartError {
    EmptyId,
    BadTitle,
    BadUnit,
    EmptyLabel(String),
    Duplicate(String),
    NoSeries,
    NoPoints(String),
    TooManySeries,
    TooManyPoints,
    Misaligned(String),
    NotAggregate(String),
    BadPermission(String),
}

impl fmt::Display for ChartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChartError::EmptyId => write!(f, "chart id is empty"),
            ChartError::BadTitle => write!(f, "chart title is invalid"),
            ChartError::BadUnit => write!(f, "chart unit is invalid"),
            ChartError::EmptyLabel(id) => write!(f, "label is invalid for {id}"),
            ChartError::Duplicate(id) => write!(f, "duplicate id: {id}"),
            ChartError::NoSeries => write!(f, "chart has no series"),
            ChartError::NoPoints(id) => write!(f, "series {id} has no points"),
            ChartError::TooManySeries => write!(f, "series count exceeds the maximum"),
            ChartError::TooManyPoints => write!(f, "point count exceeds the maximum"),
            ChartError::Misaligned(id) => {
                write!(f, "series {id} does not match the first series categories")
            }
            ChartError::NotAggregate(label) => {
                write!(f, "value for {label} is not an approved aggregate number")
            }
            ChartError::BadPermission(id) => write!(f, "permission is invalid for {id}"),
        }
    }
}

impl std::error::Error for ChartError {}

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

fn label_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && bounded(value, MAX_LABEL_CHARS)
}

fn unit_ok(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|unit| label_ok(unit))
}

fn permission_ok(value: &Option<String>) -> bool {
    value.as_ref().is_none_or(|permission| id_ok(permission))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub label: String,
    pub value: i64,
}

impl Point {
    pub fn new(label: impl Into<String>, value: i64) -> Result<Self, ChartError> {
        let label = label.into();
        if !label_ok(&label) {
            return Err(ChartError::EmptyLabel(label));
        }
        Ok(Self { label, value })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub id: String,
    pub label: String,
    pub points: Vec<Point>,
    pub permission: Option<String>,
}

impl Series {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        points: Vec<Point>,
    ) -> Result<Self, ChartError> {
        let series = Self {
            id: id.into(),
            label: label.into(),
            points,
            permission: None,
        };
        check_series(&series)?;
        Ok(series)
    }

    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chart {
    pub id: String,
    pub title: String,
    pub unit: Option<String>,
    pub series: Vec<Series>,
    pub permission: Option<String>,
}

impl Chart {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        unit: Option<String>,
        series: Vec<Series>,
    ) -> Result<Self, ChartError> {
        let chart = Self {
            id: id.into(),
            title: title.into(),
            unit,
            series,
            permission: None,
        };
        validate(&chart)?;
        Ok(chart)
    }

    pub fn permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }

    pub fn validate(&self) -> Result<(), ChartError> {
        validate(self)
    }
}

fn check_series(series: &Series) -> Result<(), ChartError> {
    if !id_ok(&series.id) {
        return Err(ChartError::EmptyId);
    }
    if !label_ok(&series.label) {
        return Err(ChartError::EmptyLabel(series.id.clone()));
    }
    if !permission_ok(&series.permission) {
        return Err(ChartError::BadPermission(series.id.clone()));
    }
    if series.points.is_empty() {
        return Err(ChartError::NoPoints(series.id.clone()));
    }
    if series.points.len() > MAX_CHART_POINTS {
        return Err(ChartError::TooManyPoints);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for point in &series.points {
        if !label_ok(&point.label) {
            return Err(ChartError::EmptyLabel(series.id.clone()));
        }
        if !seen.insert(point.label.as_str()) {
            return Err(ChartError::Duplicate(point.label.clone()));
        }
    }
    Ok(())
}

pub fn validate(chart: &Chart) -> Result<(), ChartError> {
    if !id_ok(&chart.id) {
        return Err(ChartError::EmptyId);
    }
    if !title_ok(&chart.title) {
        return Err(ChartError::BadTitle);
    }
    if !unit_ok(&chart.unit) {
        return Err(ChartError::BadUnit);
    }
    if !permission_ok(&chart.permission) {
        return Err(ChartError::BadPermission(chart.id.clone()));
    }
    if chart.series.is_empty() {
        return Err(ChartError::NoSeries);
    }
    if chart.series.len() > MAX_CHART_SERIES {
        return Err(ChartError::TooManySeries);
    }
    let mut total = 0usize;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for series in &chart.series {
        check_series(series)?;
        if !seen.insert(series.id.as_str()) {
            return Err(ChartError::Duplicate(series.id.clone()));
        }
        total = total.saturating_add(series.points.len());
        if total > MAX_CHART_POINTS {
            return Err(ChartError::TooManyPoints);
        }
    }
    let Some(first) = chart.series.first() else {
        return Err(ChartError::NoSeries);
    };
    for series in &chart.series[1..] {
        let aligned = series.points.len() == first.points.len()
            && series
                .points
                .iter()
                .zip(first.points.iter())
                .all(|(point, category)| point.label == category.label);
        if !aligned {
            return Err(ChartError::Misaligned(series.id.clone()));
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartGrant {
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

fn scope_of(parts: [Option<&str>; 5]) -> Option<String> {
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
        None
    } else {
        Some(scope)
    }
}

fn work_scope(work: &erpx_client::WorkContext) -> Option<String> {
    scope_of([
        work.user_id(),
        work_company(work),
        work.role(),
        work.branch_slug(),
        work.department_slug(),
    ])
}

impl ChartGrant {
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
            && work_scope(work)
                .is_some_and(|scope| self.scope_key.as_deref() == Some(scope.as_str()))
    }

    pub fn is_bound(&self) -> bool {
        let Some(scope) = self.scope_key.as_deref() else {
            return false;
        };
        if scope.trim().is_empty()
            || scope.trim() != scope
            || scope.chars().count() > MAX_LABEL_CHARS
            || scope.chars().any(char::is_control)
        {
            return false;
        }
        if self.company_id.as_deref() == Some(scope) {
            return true;
        }
        let identity = [
            self.user_id.as_deref(),
            self.company_id.as_deref(),
            self.role.as_deref(),
            self.branch_slug.as_deref(),
            self.department_slug.as_deref(),
        ];
        if identity.iter().all(Option::is_none) {
            return true;
        }
        scope_of(identity).is_some_and(|own| own == scope)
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

fn retry_allowed(grant: Option<&ChartGrant>, now_ms: Option<i64>) -> bool {
    grant_usable(grant, now_ms).is_some()
}

fn failure_text(message: &str, grant: Option<&ChartGrant>, now_ms: Option<i64>) -> Option<String> {
    retry_allowed(grant, now_ms).then(|| err_copy(message))
}

fn grant_usable(grant: Option<&ChartGrant>, now_ms: Option<i64>) -> Option<ChartGrant> {
    let grant = match grant {
        Some(grant) if grant.is_bound() => grant.clone(),
        Some(_) => return None,
        None => ChartGrant::live(Vec::new()),
    };
    let live = match now_ms {
        Some(now) => grant.is_live(now),
        None => grant.valid && grant.expires_at.is_none(),
    };
    if live {
        Some(grant)
    } else {
        None
    }
}

pub fn authorized_chart(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Option<Chart> {
    let grant = grant_usable(grant, now_ms)?;
    if !grant.allows(chart.permission.as_deref()) {
        return None;
    }
    let series: Vec<Series> = chart
        .series
        .iter()
        .filter(|series| grant.allows(series.permission.as_deref()))
        .cloned()
        .collect();
    if series.is_empty() {
        return None;
    }
    let mut allowed = chart.clone();
    allowed.series = series;
    Some(allowed)
}

pub fn authorized_chart_for_work(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    work: &erpx_client::WorkContext,
    now_ms: i64,
) -> Option<Chart> {
    let grant = grant?;
    if !grant.matches_work(work, now_ms) {
        return None;
    }
    authorized_chart(chart, Some(grant), Some(now_ms))
}

fn visible_chart(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Result<Option<Chart>, ChartError> {
    let Some(allowed) = authorized_chart(chart, grant, now_ms) else {
        return Ok(None);
    };
    validate(&allowed)?;
    Ok(Some(allowed))
}

fn visible_chart_for_work(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    work: &erpx_client::WorkContext,
    now_ms: i64,
) -> Result<Option<Chart>, ChartError> {
    let Some(allowed) = authorized_chart_for_work(chart, grant, work, now_ms) else {
        return Ok(None);
    };
    validate(&allowed)?;
    Ok(Some(allowed))
}

pub fn series_from_values(
    id: impl Into<String>,
    label: impl Into<String>,
    values: &[(String, Option<FieldValueView>)],
) -> Result<Series, ChartError> {
    let id = id.into();
    if values.len() > MAX_CHART_POINTS {
        return Err(ChartError::TooManyPoints);
    }
    let mut points: Vec<Point> = Vec::with_capacity(values.len());
    for (point_label, value) in values {
        match value {
            Some(FieldValueView::Number(number)) => {
                points.push(Point {
                    label: point_label.clone(),
                    value: *number,
                });
            }
            None => {
                if !label_ok(point_label) {
                    return Err(ChartError::EmptyLabel(id.clone()));
                }
                return Err(ChartError::NotAggregate(point_label.clone()));
            }
            _ => return Err(ChartError::NotAggregate(point_label.clone())),
        }
    }
    Series::new(id, label, points)
}

pub fn bounds(chart: &Chart) -> Option<(i64, i64)> {
    let mut lo: Option<i64> = None;
    let mut hi: Option<i64> = None;
    for series in &chart.series {
        for point in &series.points {
            lo = Some(lo.map_or(point.value, |current| current.min(point.value)));
            hi = Some(hi.map_or(point.value, |current| current.max(point.value)));
        }
    }
    match (lo, hi) {
        (Some(lo), Some(hi)) => Some((lo, hi)),
        _ => None,
    }
}

pub fn summary(chart: &Chart) -> String {
    let shown: Vec<&Series> = chart
        .series
        .iter()
        .filter(|series| !series.points.is_empty())
        .collect();
    let points: usize = shown.iter().map(|series| series.points.len()).sum();
    let noun = if points == 1 { "point" } else { "points" };
    match chart.unit.as_deref() {
        Some(unit) => format!(
            "{}: {} series, {} {} ({unit})",
            chart.title,
            shown.len(),
            points,
            noun
        ),
        None => format!(
            "{}: {} series, {} {}",
            chart.title,
            shown.len(),
            points,
            noun
        ),
    }
}

pub fn summary_for(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Option<String> {
    visible_chart(chart, grant, now_ms)
        .ok()
        .flatten()
        .map(|shown| summary(&shown))
}

pub fn summary_for_work(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    work: &erpx_client::WorkContext,
    now_ms: i64,
) -> Option<String> {
    visible_chart_for_work(chart, grant, work, now_ms)
        .ok()
        .flatten()
        .map(|shown| summary(&shown))
}

pub fn accessible_text(chart: &Chart) -> String {
    let unit_suffix = match chart.unit.as_deref() {
        Some(unit) => format!(" {unit}"),
        None => String::new(),
    };
    let mut text = summary(chart);
    for series in chart
        .series
        .iter()
        .filter(|series| !series.points.is_empty())
    {
        let points: Vec<String> = series
            .points
            .iter()
            .map(|point| format!("{} {}{}", point.label, point.value, unit_suffix))
            .collect();
        text.push_str(&format!("; {}: {}", series.label, points.join(", ")));
    }
    text
}

pub fn accessible_text_for(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Option<String> {
    visible_chart(chart, grant, now_ms)
        .ok()
        .flatten()
        .map(|shown| accessible_text(&shown))
}

pub fn accessible_text_for_work(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    work: &erpx_client::WorkContext,
    now_ms: i64,
) -> Option<String> {
    visible_chart_for_work(chart, grant, work, now_ms)
        .ok()
        .flatten()
        .map(|shown| accessible_text(&shown))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartRow {
    pub series: String,
    pub point: String,
    pub value: i64,
}

pub fn table_rows(chart: &Chart) -> Vec<ChartRow> {
    let mut rows: Vec<ChartRow> = Vec::new();
    for series in &chart.series {
        for point in &series.points {
            rows.push(ChartRow {
                series: series.label.clone(),
                point: point.label.clone(),
                value: point.value,
            });
        }
    }
    rows
}

pub fn table_rows_for(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Option<Vec<ChartRow>> {
    visible_chart(chart, grant, now_ms)
        .ok()
        .flatten()
        .map(|shown| table_rows(&shown))
}

pub fn table_rows_for_work(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    work: &erpx_client::WorkContext,
    now_ms: i64,
) -> Option<Vec<ChartRow>> {
    visible_chart_for_work(chart, grant, work, now_ms)
        .ok()
        .flatten()
        .map(|shown| table_rows(&shown))
}

pub fn err_copy(message: &str) -> String {
    let trimmed = message.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_LABEL_CHARS
        || trimmed.chars().any(char::is_control)
    {
        "Chart data could not be loaded.".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn fill_of(index: usize) -> &'static str {
    const FILLS: [&str; 8] = [
        "var(--ui-brand, #2f69f5)",
        "var(--ui-teal, #176f69)",
        "var(--ui-violet, #6a4fa4)",
        "var(--ui-amber, #91601a)",
        "var(--ui-red, #a43f39)",
        "var(--ui-blue, #385e9d)",
        "var(--ui-green, #306746)",
        "var(--ui-ink, #3e4a59)",
    ];
    FILLS[index % FILLS.len()]
}

fn num(value: f64) -> String {
    format!("{value:.1}")
}

fn axis(chart: &Chart) -> (i64, i64) {
    let (lo, hi) = bounds(chart).unwrap_or((0, 0));
    let lo = lo.min(0);
    let hi = hi.max(0);
    if lo < hi {
        (lo, hi)
    } else if hi < i64::MAX {
        (lo, hi + 1)
    } else {
        (lo - 1, hi)
    }
}

fn y_of(value: i64, lo: i64, hi: i64) -> f64 {
    let span = (hi as i128 - lo as i128) as f64;
    if span <= 0.0 {
        return PLOT_Y1;
    }
    let ratio = (value as i128 - lo as i128) as f64 / span;
    PLOT_Y0 + (1.0 - ratio) * (PLOT_Y1 - PLOT_Y0)
}

struct Bar {
    key: String,
    x: String,
    y: String,
    w: String,
    h: String,
    fill: &'static str,
}

fn bars(chart: &Chart) -> Vec<Bar> {
    let (lo, hi) = axis(chart);
    let zero_y = y_of(0, lo, hi);
    let n_series = chart.series.len().max(1) as f64;
    let cats: Vec<&Point> = chart
        .series
        .first()
        .map(|series| series.points.iter().collect())
        .unwrap_or_default();
    let n_cats = cats.len().max(1) as f64;
    let cat_w = (PLOT_X1 - PLOT_X0) / n_cats;
    let group_w = cat_w * 0.8;
    let bar_w = group_w / n_series;
    let mut out: Vec<Bar> = Vec::new();
    for (si, series) in chart.series.iter().enumerate() {
        for (ci, point) in series.points.iter().enumerate() {
            let group_x = PLOT_X0 + (ci as f64) * cat_w + (cat_w - group_w) / 2.0;
            let x = group_x + (si as f64) * bar_w + bar_w * 0.05;
            let w = (bar_w * 0.9).max(0.0);
            let value_y = y_of(point.value, lo, hi);
            let y = value_y.min(zero_y);
            let h = (value_y - zero_y).abs();
            out.push(Bar {
                key: format!("b{si}-{ci}"),
                x: num(x),
                y: num(y),
                w: num(w),
                h: num(h),
                fill: fill_of(si),
            });
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChartState {
    Loading,
    Empty,
    Failed(String),
    Ready(Chart),
}

fn denied_view() -> Element {
    rsx! {
        div { class: "fx-empty", role: "alert",
            p { class: "fx-empty-title", "Chart unavailable" }
            p { class: "fx-muted", "This chart is not available for your role." }
        }
    }
}

fn failed_view(message: &str, on_retry: &Option<EventHandler<()>>) -> Element {
    let text = err_copy(message);
    let click = on_retry.clone();
    let has_retry = click.is_some();
    rsx! {
        div { class: "fx-empty",
            p { class: "fx-empty-title", "Chart unavailable" }
            p { class: "fx-error", role: "alert", "{text}" }
            if has_retry {
                button {
                    class: "fx-btn fx-btn-primary",
                    r#type: "button",
                    onclick: move |_| {
                        if let Some(handler) = click.as_ref() {
                            handler.call(());
                        }
                    },
                    "Retry"
                }
            }
        }
    }
}

struct Legend {
    key: String,
    label: String,
    style: String,
}

fn legends(chart: &Chart) -> Vec<Legend> {
    chart
        .series
        .iter()
        .enumerate()
        .map(|(index, series)| Legend {
            key: format!("leg-{index}"),
            label: series.label.clone(),
            style: format!(
                "display:inline-block;width:12px;height:12px;margin-right:6px;background:{};",
                fill_of(index)
            ),
        })
        .collect()
}

fn legends_for(
    chart: &Chart,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Vec<Legend> {
    visible_chart(chart, grant, now_ms)
        .ok()
        .flatten()
        .map(|shown| legends(&shown))
        .unwrap_or_default()
}

fn cats(chart: &Chart) -> Vec<String> {
    chart
        .series
        .first()
        .map(|series| {
            series
                .points
                .iter()
                .map(|point| point.label.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn chart_section(chart: &Chart, grant: Option<&ChartGrant>, now_ms: Option<i64>) -> Element {
    let shown = match visible_chart(chart, grant, now_ms) {
        Ok(Some(shown)) => shown,
        _ => return denied_view(),
    };
    let Some(ars) = summary_for(chart, grant, now_ms) else {
        return denied_view();
    };
    let Some(a11y) = accessible_text_for(chart, grant, now_ms) else {
        return denied_view();
    };
    let Some(rows) = table_rows_for(chart, grant, now_ms) else {
        return denied_view();
    };
    let title = shown.title.clone();
    let (lo, hi) = bounds(&shown).unwrap_or((0, 0));
    let (ax_lo, ax_hi) = axis(&shown);
    let unit_suffix = match shown.unit.as_deref() {
        Some(unit) => format!(" {unit}"),
        None => String::new(),
    };
    let range_text = format!("Shown range: {lo} to {hi}{unit_suffix}");
    let hi_text = format!("{ax_hi}{unit_suffix}");
    let lo_text = format!("{ax_lo}{unit_suffix}");
    let zero_text = num(y_of(0, ax_lo, ax_hi));
    let view_box_text = format!("0 0 {:.0} {:.0}", VIEW_W, VIEW_H);
    let bar_list = bars(&shown);
    let cats = cats(&shown);
    let legend = legends_for(chart, grant, now_ms);
    rsx! {
        section { class: "workspace-chart fx-card", aria_label: "{title}",
            h3 { class: "workspace-chart-title", "{title}" }
            svg {
                class: "workspace-chart-svg",
                view_box: "{view_box_text}",
                preserve_aspect_ratio: "xMidYMid meet",
                role: "img",
                "aria-label": "{a11y}",
                style: "width:100%;height:auto;display:block;",
                title { "{ars}" }
                for bar in &bar_list {
                    rect {
                        key: "{bar.key}",
                        x: "{bar.x}",
                        y: "{bar.y}",
                        width: "{bar.w}",
                        height: "{bar.h}",
                        fill: "{bar.fill}",
                        "aria-hidden": "true",
                    }
                }
                rect {
                    x: "48",
                    y: "{zero_text}",
                    width: "584",
                    height: "1",
                    fill: "var(--ui-line-strong, #b9c4d1)",
                    "aria-hidden": "true",
                }
                text {
                    x: "4",
                    y: "20",
                    style: "font-size:11px;fill:var(--ui-muted, #586577);",
                    "aria-hidden": "true",
                    "{hi_text}"
                }
                text {
                    x: "4",
                    y: "300",
                    style: "font-size:11px;fill:var(--ui-muted, #586577);",
                    "aria-hidden": "true",
                    "{lo_text}"
                }
            }
            div {
                class: "workspace-chart-cats",
                style: "display:flex;",
                for cat in &cats {
                    span {
                        key: "{cat}",
                        style: "flex:1 1 0;text-align:center;overflow-wrap:anywhere;",
                        "{cat}"
                    }
                }
            }
            p { class: "fx-muted workspace-chart-range", "{range_text}" }
            div {
                class: "workspace-chart-legend",
                style: "display:flex;flex-wrap:wrap;gap:12px;",
                for item in &legend {
                    span { key: "{item.key}", class: "workspace-chart-legend-item",
                        span {
                            class: "workspace-chart-swatch",
                            style: "{item.style}",
                        }
                        "{item.label}"
                    }
                }
            }
            div {
                class: "workspace-chart-data",
                style: "position:absolute;width:1px;height:1px;padding:0;margin:-1px;overflow:hidden;clip:rect(0,0,0,0);white-space:nowrap;border:0;",
                table { class: "workspace-chart-table",
                    caption { "{ars}" }
                    thead {
                        tr {
                            th { "Series" }
                            th { "Category" }
                            th { "Value" }
                        }
                    }
                    tbody {
                        for (index, row) in rows.iter().enumerate() {
                            {
                                let rkey = format!("row-{index}");
                                rsx! {
                                    tr { key: "{rkey}",
                                        td { "{row.series}" }
                                        td { "{row.point}" }
                                        td { "{row.value}" }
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
pub fn WorkspaceChartView(
    state: ChartState,
    on_retry: Option<EventHandler<()>>,
    grant: Option<ChartGrant>,
    now_ms: Option<i64>,
) -> Element {
    let usable = retry_allowed(grant.as_ref(), now_ms);
    let retry = if usable { on_retry.clone() } else { None };
    match state {
        ChartState::Loading => {
            if usable {
                rsx! {
                    div {
                        class: "fx-empty",
                        role: "status",
                        aria_live: "polite",
                        aria_busy: "true",
                        p { class: "fx-empty-title", "Loading chart" }
                        p { class: "fx-muted", "Loading chart data." }
                    }
                }
            } else {
                denied_view()
            }
        }
        ChartState::Empty => {
            if usable {
                rsx! {
                    div { class: "fx-empty",
                        p { class: "fx-empty-title", "No data to show" }
                    }
                }
            } else {
                denied_view()
            }
        }
        ChartState::Failed(message) => match failure_text(&message, grant.as_ref(), now_ms) {
            Some(text) => failed_view(&text, &retry),
            None => denied_view(),
        },
        ChartState::Ready(chart) => match visible_chart(&chart, grant.as_ref(), now_ms) {
            Ok(Some(_allowed)) => chart_section(&chart, grant.as_ref(), now_ms),
            Ok(None) => denied_view(),
            Err(error) => match failure_text(&error.to_string(), grant.as_ref(), now_ms) {
                Some(text) => failed_view(&text, &retry),
                None => denied_view(),
            },
        },
    }
}

#[component]
pub fn WorkspaceChart(data: Chart, grant: Option<ChartGrant>, now_ms: Option<i64>) -> Element {
    rsx! {
        WorkspaceChartView {
            state: ChartState::Ready(data),
            on_retry: Option::<EventHandler<()>>::None,
            grant: grant,
            now_ms: now_ms,
        }
    }
}

fn dash_title(title: &str) -> String {
    if title_ok(title) {
        title.to_owned()
    } else {
        "Dashboard".to_owned()
    }
}

struct DashCard {
    key: String,
    target: String,
    state: ChartState,
}

fn retry_target(index: usize, state: &ChartState) -> String {
    match state {
        ChartState::Ready(chart) if id_ok(&chart.id) => chart.id.clone(),
        _ => format!("chart-{index}"),
    }
}

fn retry_targets(states: &[ChartState]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    states
        .iter()
        .enumerate()
        .map(|(index, state)| {
            let mut target = retry_target(index, state);
            while !seen.insert(target.clone()) {
                target = format!("{target}-{index}");
            }
            target
        })
        .collect()
}

fn targeted_retry(
    on_retry: &Option<EventHandler<String>>,
    target: &str,
    grant: Option<&ChartGrant>,
    now_ms: Option<i64>,
) -> Option<EventHandler<()>> {
    if !retry_allowed(grant, now_ms) {
        return None;
    }
    on_retry.as_ref().map(|handler| {
        let handler = handler.clone();
        let target = target.to_owned();
        EventHandler::new(move |_| handler.call(target.clone()))
    })
}

#[component]
pub fn WorkspaceDashboard(
    title: String,
    charts: Vec<ChartState>,
    on_retry: Option<EventHandler<String>>,
    grant: Option<ChartGrant>,
    now_ms: Option<i64>,
) -> Element {
    let heading = dash_title(&title);
    let targets = retry_targets(&charts);
    let cards: Vec<DashCard> = charts
        .iter()
        .enumerate()
        .map(|(index, state)| DashCard {
            key: format!("chart-{index}"),
            target: targets[index].clone(),
            state: state.clone(),
        })
        .collect();
    rsx! {
        section { class: "workspace-dashboard", aria_label: "{heading}",
            h2 { class: "workspace-dashboard-title", "{heading}" }
            if cards.is_empty() {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Nothing to show" }
                }
            }
            if !cards.is_empty() {
                div {
                    class: "workspace-dashboard-grid",
                    style: "display:grid;grid-template-columns:repeat(auto-fit,minmax(min(340px,100%),1fr));gap:0.75rem;",
                    for card in &cards {
                        {
                            let retry = targeted_retry(&on_retry, &card.target, grant.as_ref(), now_ms);
                            rsx! {
                                div { key: "{card.key}",
                                    WorkspaceChartView {
                                        state: card.state.clone(),
                                        on_retry: retry,
                                        grant: grant.clone(),
                                        now_ms: now_ms,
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

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(label: &str, value: i64) -> Point {
        Point {
            label: label.to_owned(),
            value,
        }
    }

    fn sr(id: &str, label: &str, points: Vec<Point>) -> Series {
        Series {
            id: id.to_owned(),
            label: label.to_owned(),
            points,
            permission: None,
        }
    }

    fn sample() -> Chart {
        Chart::new(
            "sales",
            "Sales",
            Some("THB".to_owned()),
            vec![
                sr("a", "Income", vec![pt("Jan", 10), pt("Feb", -5)]),
                sr("b", "Refunds", vec![pt("Jan", 4), pt("Feb", 0)]),
            ],
        )
        .unwrap()
    }

    fn bound(permissions: Vec<String>) -> ChartGrant {
        ChartGrant::live(permissions).scope_key("co-acme")
    }

    fn f(text: &str) -> f64 {
        text.parse::<f64>().unwrap()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 0.15
    }

    #[test]
    fn valid_chart_summary_names_shown_counts() {
        let chart = sample();
        assert_eq!(validate(&chart), Ok(()));
        assert_eq!(summary(&chart), "Sales: 2 series, 4 points (THB)");
        let single = Chart::new(
            "one",
            "One",
            None,
            vec![sr("a", "Only", vec![pt("Jan", 1)])],
        )
        .unwrap();
        assert_eq!(summary(&single), "One: 1 series, 1 point");
    }

    #[test]
    fn misaligned_series_are_rejected() {
        let short = vec![
            sr("a", "Income", vec![pt("Jan", 1), pt("Feb", 2)]),
            sr("b", "Refunds", vec![pt("Jan", 1)]),
        ];
        assert_eq!(
            Chart::new("c", "T", None, short),
            Err(ChartError::Misaligned("b".to_owned()))
        );
        let renamed = vec![
            sr("a", "Income", vec![pt("Jan", 1), pt("Feb", 2)]),
            sr("b", "Refunds", vec![pt("Jan", 1), pt("Mar", 2)]),
        ];
        assert_eq!(
            Chart::new("c", "T", None, renamed),
            Err(ChartError::Misaligned("b".to_owned()))
        );
    }

    #[test]
    fn oversized_and_empty_inputs_are_rejected_not_truncated() {
        assert_eq!(
            Chart::new("c", "T", None, vec![]),
            Err(ChartError::NoSeries)
        );
        assert_eq!(
            Chart::new("c", "T", None, vec![sr("a", "Only", vec![])]),
            Err(ChartError::NoPoints("a".to_owned()))
        );
        let many_series: Vec<Series> = (0..=MAX_CHART_SERIES)
            .map(|index| sr(&format!("s{index}"), "L", vec![pt("Jan", 1)]))
            .collect();
        assert_eq!(
            Chart::new("c", "T", None, many_series),
            Err(ChartError::TooManySeries)
        );
        let many_points: Vec<Point> = (0..=MAX_CHART_POINTS)
            .map(|index| pt(&format!("P{index}"), 1))
            .collect();
        assert_eq!(
            Chart::new("c", "T", None, vec![sr("a", "Only", many_points)]),
            Err(ChartError::TooManyPoints)
        );
        let dup_series = vec![
            sr("a", "Income", vec![pt("Jan", 1)]),
            sr("a", "Refunds", vec![pt("Jan", 2)]),
        ];
        assert_eq!(
            Chart::new("c", "T", None, dup_series),
            Err(ChartError::Duplicate("a".to_owned()))
        );
    }

    #[test]
    fn invalid_titles_units_and_labels_are_rejected() {
        assert_eq!(
            Chart::new("c", " ", None, vec![sr("a", "Only", vec![pt("Jan", 1)])]),
            Err(ChartError::BadTitle)
        );
        assert_eq!(
            Chart::new(
                "c",
                "T",
                Some(" ".to_owned()),
                vec![sr("a", "Only", vec![pt("Jan", 1)])]
            ),
            Err(ChartError::BadUnit)
        );
        assert_eq!(
            Point::new(" ", 1),
            Err(ChartError::EmptyLabel(" ".to_owned()))
        );
        assert_eq!(
            Series::new("a", "Only", vec![pt("Jan", 1), pt("Jan", 2)]),
            Err(ChartError::Duplicate("Jan".to_owned()))
        );
    }

    #[test]
    fn projected_values_must_be_approved_numbers() {
        let values = vec![
            ("Jan".to_owned(), Some(FieldValueView::Number(3))),
            ("Feb".to_owned(), Some(FieldValueView::Number(-2))),
        ];
        let series = series_from_values("a", "Income", &values).unwrap();
        assert_eq!(series.points, vec![pt("Jan", 3), pt("Feb", -2)]);
        for bad in [
            ("Jan".to_owned(), Some(FieldValueView::Text("3".to_owned()))),
            ("Jan".to_owned(), Some(FieldValueView::Boolean(true))),
        ] {
            assert_eq!(
                series_from_values("a", "Income", &[bad]),
                Err(ChartError::NotAggregate("Jan".to_owned()))
            );
        }
    }

    #[test]
    fn missing_values_are_rejected_not_omitted() {
        let values = vec![
            ("Jan".to_owned(), Some(FieldValueView::Number(3))),
            ("Feb".to_owned(), None),
            ("Mar".to_owned(), Some(FieldValueView::Number(0))),
        ];
        assert_eq!(
            series_from_values("a", "Income", &values),
            Err(ChartError::NotAggregate("Feb".to_owned()))
        );
        assert_eq!(
            series_from_values("a", "Income", &[("Jan".to_owned(), None)]),
            Err(ChartError::NotAggregate("Jan".to_owned()))
        );
        let stale = vec![
            ("Jan".to_owned(), Some(FieldValueView::Number(1))),
            ("Feb".to_owned(), None),
            ("Mar".to_owned(), Some(FieldValueView::Number(3))),
        ];
        assert_eq!(
            series_from_values("b", "Refunds", &stale),
            Err(ChartError::NotAggregate("Feb".to_owned()))
        );
        let sparse = series_from_values(
            "a",
            "Income",
            &[
                ("Jan".to_owned(), Some(FieldValueView::Number(3))),
                ("Mar".to_owned(), Some(FieldValueView::Number(0))),
            ],
        )
        .unwrap();
        assert_eq!(sparse.points, vec![pt("Jan", 3), pt("Mar", 0)]);
    }

    #[test]
    fn table_rows_cover_every_shown_point_without_summing() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("b", "Refunds", vec![pt("Jan", 4)]),
            ],
        )
        .unwrap();
        let rows = table_rows(&chart);
        assert_eq!(
            rows,
            vec![
                ChartRow {
                    series: "Income".to_owned(),
                    point: "Jan".to_owned(),
                    value: 3,
                },
                ChartRow {
                    series: "Refunds".to_owned(),
                    point: "Jan".to_owned(),
                    value: 4,
                },
            ]
        );
        assert!(rows.iter().all(|row| row.value != 7));
        assert_eq!(table_rows(&sample()).len(), 4);
    }

    #[test]
    fn bounds_and_axis_reflect_shown_values_only() {
        let chart = sample();
        assert_eq!(bounds(&chart), Some((-5, 10)));
        assert_eq!(axis(&chart), (-5, 10));
        let positive = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("Jan", 2), pt("Feb", 9)])],
        )
        .unwrap();
        assert_eq!(bounds(&positive), Some((2, 9)));
        assert_eq!(axis(&positive), (0, 9));
        let zeros = Chart::new("c", "T", None, vec![sr("a", "Only", vec![pt("Jan", 0)])]).unwrap();
        assert_eq!(axis(&zeros), (0, 1));
        let bare = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            series: vec![],
            permission: None,
        };
        assert_eq!(bounds(&bare), None);
    }

    #[test]
    fn bars_extend_from_zero_for_signed_values() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("P", 10), pt("N", -10), pt("Z", 0)])],
        )
        .unwrap();
        let (lo, hi) = axis(&chart);
        let zero_y = y_of(0, lo, hi);
        let list = bars(&chart);
        assert_eq!(list.len(), 3);
        assert!(near(f(&list[0].y) + f(&list[0].h), zero_y));
        assert!(f(&list[0].h) > 0.0);
        assert!(near(f(&list[1].y), zero_y));
        assert!(f(&list[1].h) > 0.0);
        assert_eq!(f(&list[2].h), 0.0);
        assert!(f(&list[0].x) < f(&list[1].x));
        assert!(f(&list[1].x) < f(&list[2].x));
        for bar in &list {
            assert!(f(&bar.x) >= PLOT_X0 - 0.15);
            assert!(f(&bar.x) + f(&bar.w) <= PLOT_X1 + 0.15);
            assert!(f(&bar.y) >= PLOT_Y0 - 0.15);
            assert!(f(&bar.y) + f(&bar.h) <= PLOT_Y1 + 0.15);
        }
    }

    #[test]
    fn accessible_text_lists_shown_values_with_unit() {
        assert_eq!(
            accessible_text(&sample()),
            "Sales: 2 series, 4 points (THB); Income: Jan 10 THB, Feb -5 THB; \
             Refunds: Jan 4 THB, Feb 0 THB"
        );
        let single = Chart::new(
            "one",
            "One",
            None,
            vec![sr("a", "Only", vec![pt("Jan", 1)])],
        )
        .unwrap();
        assert_eq!(
            accessible_text(&single),
            "One: 1 series, 1 point; Only: Jan 1"
        );
    }

    #[test]
    fn empty_series_do_not_leak_into_accessible_labels() {
        let chart = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("g", "GhostLabel", vec![]),
            ],
        };
        assert_eq!(
            accessible_text(&chart),
            "T: 1 series, 1 point; Income: Jan 3"
        );
        assert_eq!(summary(&chart), "T: 1 series, 1 point");
        assert!(!accessible_text(&chart).contains("GhostLabel"));
        let masked = Chart {
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("b", "Secret", vec![]).permission("refunds.read"),
            ],
            ..chart.clone()
        };
        let grant = bound(vec![]);
        assert_eq!(
            accessible_text_for(&masked, Some(&grant), Some(0)).as_deref(),
            Some("T: 1 series, 1 point; Income: Jan 3")
        );
        assert_eq!(
            summary_for(&masked, Some(&grant), Some(0)).as_deref(),
            Some("T: 1 series, 1 point")
        );
        assert_eq!(
            table_rows_for(&masked, Some(&grant), Some(0)),
            Some(vec![ChartRow {
                series: "Income".to_owned(),
                point: "Jan".to_owned(),
                value: 3,
            }])
        );
    }

    #[test]
    fn accessible_text_omits_forbidden_series_values() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("b", "Secret", vec![pt("Jan", 987_654)]).permission("refunds.read"),
            ],
        )
        .unwrap();
        let allowed = authorized_chart(&chart, Some(&bound(vec![])), Some(0)).unwrap();
        let text = accessible_text(&allowed);
        assert!(text.contains("Income: Jan 3"), "{text}");
        assert!(!text.contains("987654"), "{text}");
        assert!(!text.contains("Secret"), "{text}");
        assert!(!table_rows(&allowed).iter().any(|row| row.value == 987_654));
        let sealed = chart.clone().permission("sales.read");
        assert_eq!(
            visible_chart(&sealed, Some(&bound(vec![])), Some(0)),
            Ok(None)
        );
    }

    #[test]
    fn negative_only_axis_and_bars_include_zero_baseline() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("Low", -10), pt("High", -3)])],
        )
        .unwrap();
        assert_eq!(bounds(&chart), Some((-10, -3)));
        assert_eq!(axis(&chart), (-10, 0));
        let (lo, hi) = axis(&chart);
        let zero_y = y_of(0, lo, hi);
        assert!(near(zero_y, PLOT_Y0));
        let list = bars(&chart);
        assert_eq!(list.len(), 2);
        assert!(near(f(&list[0].y), zero_y));
        assert!(near(f(&list[1].y), zero_y));
        assert!(f(&list[0].h) > f(&list[1].h));
        assert!(f(&list[1].h) > 0.0);
        for bar in &list {
            assert!(f(&bar.y) >= PLOT_Y0 - 0.15);
            assert!(f(&bar.y) + f(&bar.h) <= PLOT_Y1 + 0.15);
        }
        let text = accessible_text(&chart);
        assert!(text.contains("Low -10"), "{text}");
        assert!(text.contains("High -3"), "{text}");
        let flat = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("Jan", -5), pt("Feb", -5)])],
        )
        .unwrap();
        assert_eq!(axis(&flat), (-5, 0));
    }

    #[test]
    fn all_zero_axis_and_bars_keep_positive_span() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("Jan", 0), pt("Feb", 0)])],
        )
        .unwrap();
        assert_eq!(bounds(&chart), Some((0, 0)));
        assert_eq!(axis(&chart), (0, 1));
        assert!(near(y_of(0, 0, 1), PLOT_Y1));
        let list = bars(&chart);
        assert_eq!(list.len(), 2);
        for bar in &list {
            assert_eq!(f(&bar.h), 0.0);
            assert!(near(f(&bar.y), PLOT_Y1));
            assert!(f(&bar.x).is_finite());
            assert!(f(&bar.w).is_finite());
        }
        let text = accessible_text(&chart);
        assert!(text.contains("Jan 0"), "{text}");
        assert!(text.contains("Feb 0"), "{text}");
    }

    #[test]
    fn extreme_values_keep_finite_bounded_geometry() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![sr(
                "a",
                "Only",
                vec![pt("Lo", i64::MIN), pt("Hi", i64::MAX), pt("Mid", 0)],
            )],
        )
        .unwrap();
        assert_eq!(bounds(&chart), Some((i64::MIN, i64::MAX)));
        assert!(y_of(i64::MAX, i64::MIN, i64::MAX) <= y_of(0, i64::MIN, i64::MAX));
        assert!(y_of(0, i64::MIN, i64::MAX) <= y_of(i64::MIN, i64::MIN, i64::MAX));
        for bar in bars(&chart) {
            for text in [&bar.x, &bar.y, &bar.w, &bar.h] {
                let value = f(text);
                assert!(value.is_finite(), "{text}");
                assert!(value >= 0.0, "{text}");
            }
            assert!(f(&bar.x) + f(&bar.w) <= PLOT_X1 + 0.15);
            assert!(f(&bar.y) + f(&bar.h) <= PLOT_Y1 + 0.15);
        }
    }

    #[test]
    fn error_copy_and_dashboard_title_fall_back_safely() {
        assert_eq!(err_copy("  network down  "), "network down");
        assert_eq!(err_copy("   "), "Chart data could not be loaded.");
        assert_eq!(err_copy("bad\u{1}news"), "Chart data could not be loaded.");
        assert_eq!(
            err_copy(&"x".repeat(MAX_LABEL_CHARS + 1)),
            "Chart data could not be loaded."
        );
        assert_eq!(dash_title("Overview"), "Overview");
        assert_eq!(dash_title("  "), "Dashboard");
        assert_eq!(ChartState::Loading, ChartState::Loading);
        assert_eq!(ChartState::Empty, ChartState::Empty);
        assert_eq!(
            ChartState::Failed("x".to_owned()),
            ChartState::Failed("x".to_owned())
        );
    }

    #[test]
    fn permissions_default_to_none_and_validate_when_set() {
        let chart = sample();
        assert_eq!(chart.permission, None);
        assert_eq!(chart.series[0].permission, None);
        let guarded = Chart::new(
            "c",
            "T",
            None,
            vec![sr("a", "Only", vec![pt("Jan", 1)]).permission("sales.read")],
        )
        .unwrap()
        .permission("sales.view");
        assert_eq!(guarded.permission.as_deref(), Some("sales.view"));
        assert_eq!(guarded.series[0].permission.as_deref(), Some("sales.read"));
        assert_eq!(validate(&guarded), Ok(()));
        for bad in ["", " ", " padded", "a\u{1}b"] {
            let bad_chart = Chart {
                permission: Some(bad.to_owned()),
                ..sample()
            };
            assert_eq!(
                validate(&bad_chart),
                Err(ChartError::BadPermission("sales".to_owned())),
                "{bad:?}"
            );
            let bad_series = Chart::new(
                "c",
                "T",
                None,
                vec![sr("a", "Only", vec![pt("Jan", 1)]).permission(bad)],
            );
            assert_eq!(
                bad_series,
                Err(ChartError::BadPermission("a".to_owned())),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn grant_follows_live_dead_and_expiry_boundaries() {
        let grant = ChartGrant::live(vec!["sales.read".to_owned()]);
        assert!(grant.valid());
        assert!(grant.is_live(100));
        assert!(grant.has("sales.read"));
        assert!(grant.allows(Some("sales.read")));
        assert!(!grant.allows(Some("admin.read")));
        assert!(grant.allows(None));
        assert!(!ChartGrant::dead().is_live(0));
        let boundary = ChartGrant::new(vec![], true, Some(100));
        assert!(!boundary.is_live(100));
        assert!(boundary.is_live(99));
    }

    #[test]
    fn grant_derives_from_live_work_context_only() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["sales.read".to_owned()],
            Vec::new(),
            Some("sales_approver".to_owned()),
            Some("bangkok".to_owned()),
            None,
            Some(60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        let live = ChartGrant::from_work(&work, 0).unwrap();
        assert!(live.is_live(0));
        assert!(live.has("sales.read"));
        assert!(ChartGrant::from_work(&work, 60_000).is_none());
        let invalid = erpx_client::WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            Some("sales_approver".to_owned()),
            None,
            None,
            Some(60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(ChartGrant::from_work(&invalid, 0).is_none());
    }

    #[test]
    fn grant_binds_tenant_scope_after_scope_reduction() {
        fn work(company: &str, permissions: Vec<String>) -> erpx_client::WorkContext {
            erpx_client::WorkContext::new(
                true,
                permissions,
                Vec::new(),
                Some("sales_approver".to_owned()),
                Some("bangkok".to_owned()),
                Some("sales".to_owned()),
                Some(60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(Some(company.to_owned()), None, None)
        }
        let acme = work("co-acme", vec!["sales.read".to_owned()]);
        let other = work("co-other", vec!["sales.read".to_owned()]);
        let bound = ChartGrant::from_work(&acme, 0).unwrap();
        assert!(bound.matches_work(&acme, 0));
        assert!(!bound.matches_work(&other, 0));
        assert_ne!(bound, ChartGrant::from_work(&other, 0).unwrap());
        let reduced = work("co-acme", vec![]);
        assert!(!bound.matches_work(&reduced, 0));
        let scoped = ChartGrant::new(vec!["sales.read".to_owned()], true, Some(60_000))
            .scope_key(work_scope(&acme).unwrap());
        assert!(scoped.matches_work(&acme, 0));
        assert!(!scoped.matches_work(&other, 0));
        let miskeyed = scoped.clone().scope_key(work_scope(&other).unwrap());
        assert!(!miskeyed.matches_work(&acme, 0));
    }

    #[test]
    fn unauthorized_charts_fail_closed_without_values() {
        let guarded = sample().permission("sales.read");
        let empty = bound(vec![]);
        assert_eq!(authorized_chart(&guarded, Some(&empty), Some(0)), None);
        assert_eq!(authorized_chart(&guarded, None, None), None);
        let allowed = bound(vec!["sales.read".to_owned()]);
        assert_eq!(
            authorized_chart(&guarded, Some(&allowed), Some(0)).map(|chart| chart.id),
            Some("sales".to_owned())
        );
        assert_eq!(
            authorized_chart(&sample(), Some(&ChartGrant::dead()), Some(0)),
            None
        );
        let expired = ChartGrant::new(vec!["sales.read".to_owned()], true, Some(100));
        assert_eq!(authorized_chart(&guarded, Some(&expired), Some(100)), None);
        assert_eq!(authorized_chart(&guarded, Some(&expired), None), None);
        assert!(authorized_chart(&guarded, Some(&allowed), None).is_some());
        assert_eq!(
            authorized_chart(&sample(), None, None).map(|chart| chart.id),
            Some("sales".to_owned())
        );
    }

    #[test]
    fn denied_series_never_reach_authorized_output() {
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("b", "Refunds", vec![pt("Jan", 4)]).permission("refunds.read"),
            ],
        )
        .unwrap();
        let grant = bound(vec![]);
        let allowed = authorized_chart(&chart, Some(&grant), Some(0)).unwrap();
        assert_eq!(allowed.series.len(), 1);
        assert_eq!(allowed.series[0].id, "a");
        assert_eq!(
            table_rows(&allowed),
            vec![ChartRow {
                series: "Income".to_owned(),
                point: "Jan".to_owned(),
                value: 3,
            }]
        );
        assert!(!summary(&allowed).contains("Refunds"));
        let refunds = bound(vec!["refunds.read".to_owned()]);
        let both = authorized_chart(&chart, Some(&refunds), Some(0)).unwrap();
        assert_eq!(both.series.len(), 2);
        let sealed = chart.permission("sales.read");
        assert_eq!(authorized_chart(&sealed, Some(&refunds), Some(0)), None);
    }

    #[test]
    fn dashboard_retry_targets_name_one_card_each() {
        let ready = ChartState::Ready(sample());
        let failed = ChartState::Failed("down".to_owned());
        assert_eq!(retry_target(0, &ready), "sales");
        assert_eq!(retry_target(1, &failed), "chart-1");
        assert_eq!(retry_target(2, &failed), "chart-2");
        assert_ne!(retry_target(1, &failed), retry_target(2, &failed));
        assert_eq!(retry_target(3, &ChartState::Loading), "chart-3");
        assert_eq!(retry_target(4, &ChartState::Empty), "chart-4");
    }

    #[test]
    fn denied_invalid_chart_is_denied_not_failed() {
        let denied = Chart {
            permission: Some("sales.read".to_owned()),
            title: " ".to_owned(),
            ..sample()
        };
        let empty = bound(vec![]);
        assert_eq!(visible_chart(&denied, Some(&empty), Some(0)), Ok(None));
        let misaligned = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 1), pt("Feb", 2)]),
                sr("b", "Refunds", vec![pt("Jan", 1), pt("Mar", 2)]),
            ],
        };
        assert_eq!(
            visible_chart(&misaligned, Some(&empty), Some(0)),
            Err(ChartError::Misaligned("b".to_owned()))
        );
        let mixed = Chart {
            series: vec![
                sr("a", "Income", vec![pt("Jan", 1)]),
                sr("b", "Refunds", vec![pt("Mar", 2)]).permission("refunds.read"),
            ],
            ..misaligned.clone()
        };
        let shown = visible_chart(&mixed, Some(&empty), Some(0)).unwrap().unwrap();
        assert_eq!(shown.series.len(), 1);
        assert_eq!(shown.series[0].id, "a");
    }

    #[derive(Clone)]
    struct RetryProps {
        sink: std::rc::Rc<std::cell::RefCell<Vec<bool>>>,
    }

    fn retry_root(props: RetryProps) -> Element {
        let handler = Some(EventHandler::new(|_: String| {}));
        let dead = ChartGrant::dead();
        let expired = ChartGrant::new(vec![], true, Some(100));
        *props.sink.borrow_mut() = vec![
            targeted_retry(&handler, "sales", Some(&dead), Some(0)).is_none(),
            targeted_retry(&handler, "sales", Some(&expired), Some(100)).is_none(),
            targeted_retry(&handler, "sales", None, None).is_some(),
        ];
        rsx! {
            div {}
        }
    }

    #[test]
    fn retry_is_suppressed_for_dead_or_expired_grants() {
        assert!(retry_allowed(None, None));
        assert!(retry_allowed(Some(&bound(vec![])), Some(0)));
        assert!(!retry_allowed(Some(&ChartGrant::dead()), Some(0)));
        let expired = ChartGrant::new(vec![], true, Some(100)).scope_key("co-acme");
        assert!(!retry_allowed(Some(&expired), Some(100)));
        assert!(retry_allowed(Some(&expired), Some(99)));
        let sink = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            retry_root,
            RetryProps {
                sink: sink.clone(),
            },
        );
        let _ = dom.rebuild_to_vec();
        assert_eq!(*sink.borrow(), vec![true, true, true]);
    }

    #[test]
    fn failure_message_is_hidden_on_revoked_grant() {
        let message = "Refunds load failed: 987";
        assert_eq!(
            failure_text(message, Some(&ChartGrant::dead()), Some(0)),
            None
        );
        let expired = ChartGrant::new(vec!["sales.read".to_owned()], true, Some(100));
        assert_eq!(failure_text(message, Some(&expired), Some(100)), None);
        assert_eq!(failure_text(message, Some(&expired), None), None);
        let live = bound(vec![]);
        assert_eq!(
            failure_text(message, Some(&live), Some(0)),
            Some(message.to_owned())
        );
        assert_eq!(
            failure_text(message, None, None),
            Some(message.to_owned())
        );
        assert_eq!(
            failure_text("  down  ", Some(&live), Some(0)),
            Some("down".to_owned())
        );
    }

    #[test]
    fn retry_targets_bind_each_card_to_its_own_source() {
        let bad_id = ChartState::Ready(Chart {
            id: " bad".to_owned(),
            ..sample()
        });
        assert_eq!(retry_target(2, &bad_id), "chart-2");
        let colliding = vec![
            ChartState::Ready(
                Chart::new("chart-1", "T", None, vec![sr("a", "Only", vec![pt("Jan", 1)])])
                    .unwrap(),
            ),
            ChartState::Failed("down".to_owned()),
        ];
        let targets = retry_targets(&colliding);
        assert_eq!(targets[0], "chart-1");
        assert_ne!(targets[1], targets[0]);
        let dupes = retry_targets(&[ChartState::Ready(sample()), ChartState::Ready(sample())]);
        assert_eq!(dupes[0], "sales");
        assert_ne!(dupes[1], dupes[0]);
    }

    #[test]
    fn narrowed_scope_redacts_hidden_labels_from_legend_fallback_and_tooltip() {
        let raw = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3), pt("Feb", 5)]),
                sr(
                    "b",
                    "Secret",
                    vec![pt("Jan", 987_654), pt("HiddenCat", 777)],
                )
                .permission("refunds.read"),
            ],
        };
        let narrow = bound(vec![]);
        let legends = legends_for(&raw, Some(&narrow), Some(0));
        let labels: Vec<&str> = legends.iter().map(|legend| legend.label.as_str()).collect();
        assert_eq!(labels, vec!["Income"]);
        let text = accessible_text_for(&raw, Some(&narrow), Some(0)).unwrap();
        assert_eq!(text, "T: 1 series, 2 points; Income: Jan 3, Feb 5");
        assert!(!text.contains("Secret"), "{text}");
        assert!(!text.contains("HiddenCat"), "{text}");
        assert!(!text.contains("987654"), "{text}");
        assert!(!text.contains("777"), "{text}");
        assert_eq!(
            summary_for(&raw, Some(&narrow), Some(0)).as_deref(),
            Some("T: 1 series, 2 points")
        );
        assert_eq!(
            table_rows_for(&raw, Some(&narrow), Some(0)),
            Some(vec![
                ChartRow {
                    series: "Income".to_owned(),
                    point: "Jan".to_owned(),
                    value: 3,
                },
                ChartRow {
                    series: "Income".to_owned(),
                    point: "Feb".to_owned(),
                    value: 5,
                },
            ])
        );
        let shown = visible_chart(&raw, Some(&narrow), Some(0)).unwrap().unwrap();
        assert_eq!(cats(&shown), vec!["Jan".to_owned(), "Feb".to_owned()]);
        let aligned = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 3)]),
                sr("b", "Secret", vec![pt("Jan", 9)]).permission("refunds.read"),
            ],
        )
        .unwrap();
        let wide = bound(vec!["refunds.read".to_owned()]);
        assert!(
            accessible_text_for(&aligned, Some(&wide), Some(0))
                .unwrap()
                .contains("Secret: Jan 9")
        );
        assert_eq!(
            accessible_text_for(&aligned, Some(&narrow), Some(0)).unwrap(),
            "T: 1 series, 1 point; Income: Jan 3"
        );
        assert_eq!(
            accessible_text_for(&raw, Some(&ChartGrant::dead()), Some(0)),
            None
        );
        assert!(legends_for(&raw, Some(&ChartGrant::dead()), Some(0)).is_empty());
        assert_eq!(table_rows_for(&raw, Some(&ChartGrant::dead()), Some(0)), None);
        assert_eq!(summary_for(&raw, Some(&ChartGrant::dead()), Some(0)), None);
        let expired = ChartGrant::new(vec!["refunds.read".to_owned()], true, Some(100));
        assert_eq!(accessible_text_for(&aligned, Some(&expired), Some(100)), None);
        assert_eq!(summary_for(&aligned, Some(&expired), Some(100)), None);
    }

    #[test]
    fn rendered_chart_redacts_forbidden_series_from_every_surface() {
        #[derive(Clone, PartialEq)]
        struct ChartProps {
            chart: Chart,
            grant: ChartGrant,
        }

        fn chart_root(props: ChartProps) -> Element {
            let ChartProps { chart, grant } = props;
            rsx! {
                WorkspaceChartView {
                    state: ChartState::Ready(chart),
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(grant),
                    now_ms: Some(0),
                }
            }
        }

        let raw = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3), pt("Feb", 5)]),
                sr(
                    "b",
                    "Secret",
                    vec![pt("Jan", 987_654), pt("HiddenCat", 888_777)],
                )
                .permission("refunds.read"),
            ],
        };
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            chart_root,
            ChartProps {
                chart: raw,
                grant: bound(vec![]),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("Income"), "{text}");
        assert!(text.contains("1 series, 2 points"), "{text}");
        assert!(text.contains("Shown range: 3 to 5"), "{text}");
        assert!(!text.contains("Secret"), "{text}");
        assert!(!text.contains("HiddenCat"), "{text}");
        assert!(!text.contains("987654"), "{text}");
        assert!(!text.contains("888777"), "{text}");
        assert!(!text.contains("2 series, 4 points"), "{text}");
    }

    #[test]
    fn aggregate_input_over_limit_and_oversized_raw_output_fail_closed() {
        let many_values: Vec<(String, Option<FieldValueView>)> = (0..=MAX_CHART_POINTS)
            .map(|index| (format!("P{index}"), Some(FieldValueView::Number(1))))
            .collect();
        assert_eq!(
            series_from_values("a", "Only", &many_values),
            Err(ChartError::TooManyPoints)
        );
        let many_points: Vec<Point> = (0..=MAX_CHART_POINTS)
            .map(|index| pt(&format!("P{index}"), 1))
            .collect();
        let oversized = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![sr("a", "Only", many_points)],
        };
        let grant = bound(vec![]);
        assert_eq!(accessible_text_for(&oversized, Some(&grant), Some(0)), None);
        assert_eq!(summary_for(&oversized, Some(&grant), Some(0)), None);
        assert_eq!(table_rows_for(&oversized, Some(&grant), Some(0)), None);
        let raw = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3), pt("Feb", 5)]),
                sr("b", "Secret", vec![pt("Jan", 987_654), pt("Feb", 777)])
                    .permission("refunds.read"),
            ],
        };
        let shown = visible_chart(&raw, Some(&grant), Some(0)).unwrap().unwrap();
        assert_eq!(bounds(&shown), Some((3, 5)));
        assert_eq!(axis(&shown), (0, 5));
    }

    #[test]
    fn oversized_series_and_missing_bad_label_fail_closed() {
        let many_points: Vec<Point> = (0..=MAX_CHART_POINTS)
            .map(|index| pt(&format!("P{index}"), 1))
            .collect();
        assert_eq!(
            Series::new("a", "Only", many_points),
            Err(ChartError::TooManyPoints)
        );
        let values = vec![
            ("Jan".to_owned(), Some(FieldValueView::Number(3))),
            (" ".to_owned(), None),
        ];
        assert_eq!(
            series_from_values("a", "Income", &values),
            Err(ChartError::EmptyLabel("a".to_owned()))
        );
    }

    #[test]
    fn duplicate_series_labels_render_each_fallback_row() {
        #[derive(Clone, PartialEq)]
        struct Props {
            chart: Chart,
        }

        fn root(props: Props) -> Element {
            rsx! {
                WorkspaceChartView {
                    state: ChartState::Ready(props.chart),
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(bound(vec![])),
                    now_ms: Some(0),
                }
            }
        }

        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 111)]),
                sr("b", "Income", vec![pt("Jan", 222)]),
            ],
        )
        .unwrap();
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(root, Props { chart });
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("2 series, 2 points"), "{text}");
        assert!(text.contains("111"), "{text}");
        assert!(text.contains("222"), "{text}");
    }

    #[test]
    fn rendered_chart_suppresses_tooltip_when_unauthorized_or_empty() {
        #[derive(Clone, PartialEq)]
        struct Props {
            state: ChartState,
            grant: ChartGrant,
        }

        fn root(props: Props) -> Element {
            rsx! {
                WorkspaceChartView {
                    state: props.state,
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(props.grant),
                    now_ms: Some(0),
                }
            }
        }

        let guarded = sample().permission("sales.read");
        let sealed = Chart::new(
            "c",
            "T",
            None,
            vec![sr("b", "Secret", vec![pt("Jan", 987_654)]).permission("refunds.read")],
        )
        .unwrap();
        let cases: Vec<(ChartState, ChartGrant, bool, &str)> = vec![
            (
                ChartState::Ready(guarded.clone()),
                bound(vec!["sales.read".to_owned()]),
                true,
                "2 series, 4 points",
            ),
            (
                ChartState::Ready(guarded),
                bound(vec![]),
                false,
                "not available for your role",
            ),
            (
                ChartState::Ready(sealed),
                bound(vec![]),
                false,
                "not available for your role",
            ),
            (
                ChartState::Empty,
                bound(vec![]),
                false,
                "No data to show",
            ),
        ];
        for (state, grant, shown, marker) in cases {
            let mut dom =
                dioxus::dioxus_vdom::VirtualDom::new_with_props(root, Props { state, grant });
            let text = format!("{:?}", dom.rebuild_to_vec());
            assert!(text.contains(marker), "{text}");
            if shown {
                assert!(text.contains("Sales: 2 series, 4 points (THB)"), "{text}");
            } else {
                assert!(!text.contains("2 series, 4 points"), "{text}");
                assert!(!text.contains("1 series, 1 point"), "{text}");
                assert!(!text.contains("987654"), "{text}");
                assert!(!text.contains("Secret"), "{text}");
            }
        }
    }

    #[test]
    fn rendered_chart_drops_previous_tooltip_after_grant_narrows() {
        use crate::graph_editor::render_harness::{held, Live};

        #[derive(Clone, PartialEq)]
        struct Props {
            held: std::rc::Rc<std::cell::RefCell<Option<Signal<(ChartState, ChartGrant)>>>>,
            initial: (ChartState, ChartGrant),
        }

        fn root(props: Props) -> Element {
            let live = use_signal(|| props.initial.clone());
            *props.held.borrow_mut() = Some(live);
            let (state, grant) = live.read().clone();
            rsx! {
                WorkspaceChartView {
                    state,
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(grant),
                    now_ms: Some(0),
                }
            }
        }

        let chart = Chart {
            id: "c".to_owned(),
            title: "T".to_owned(),
            unit: None,
            permission: None,
            series: vec![
                sr("a", "Income", vec![pt("Jan", 3), pt("Feb", 5)]),
                sr(
                    "b",
                    "Secret",
                    vec![pt("Jan", 987_654), pt("Feb", 888_777)],
                )
                .permission("refunds.read"),
            ],
        };
        let cell = held();
        let mut live = Live::start(
            root,
            Props {
                held: cell.clone(),
                initial: (
                    ChartState::Ready(chart.clone()),
                    bound(vec!["refunds.read".to_owned()]),
                ),
            },
            cell,
        );
        let wide = live.text();
        assert!(wide.contains("Secret"), "{wide}");
        assert!(wide.contains("987654"), "{wide}");
        assert!(wide.contains("2 series, 4 points"), "{wide}");
        live.set((ChartState::Ready(chart.clone()), bound(vec![])));
        let narrowed = live.text();
        assert!(narrowed.contains("Income"), "{narrowed}");
        assert!(narrowed.contains("1 series, 2 points"), "{narrowed}");
        assert!(!narrowed.contains("2 series, 4 points"), "{narrowed}");
        assert!(!narrowed.contains("Secret"), "{narrowed}");
        assert!(!narrowed.contains("987654"), "{narrowed}");
        assert!(!narrowed.contains("888777"), "{narrowed}");
        live.set((ChartState::Empty, bound(vec![])));
        let empty = live.text();
        assert!(empty.contains("No data to show"), "{empty}");
        assert!(!empty.contains("1 series, 2 points"), "{empty}");
        assert!(!empty.contains("Secret"), "{empty}");
        assert!(!empty.contains("987654"), "{empty}");
        let mut wide_dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            root,
            Props {
                held: held(),
                initial: (
                    ChartState::Ready(chart.clone()),
                    bound(vec!["refunds.read".to_owned()]),
                ),
            },
        );
        let wide_render = format!("{:?}", wide_dom.rebuild_to_vec());
        assert!(wide_render.contains("Secret: Jan 987654"), "{wide_render}");
        let mut narrowed_dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            root,
            Props {
                held: held(),
                initial: (ChartState::Ready(chart), bound(vec![])),
            },
        );
        let narrowed_render = format!("{:?}", narrowed_dom.rebuild_to_vec());
        assert!(narrowed_render.contains("Income: Jan 3"), "{narrowed_render}");
        assert!(
            !narrowed_render.contains("Secret: Jan 987654"),
            "{narrowed_render}"
        );
    }

    #[test]
    fn denied_refresh_renders_denied_not_empty_or_loading() {
        #[derive(Clone, PartialEq)]
        struct Props {
            state: ChartState,
            grant: ChartGrant,
            now_ms: i64,
        }

        fn root(props: Props) -> Element {
            rsx! {
                WorkspaceChartView {
                    state: props.state,
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(props.grant),
                    now_ms: Some(props.now_ms),
                }
            }
        }

        let expired = ChartGrant::new(vec![], true, Some(100)).scope_key("co-acme");
        let cases: Vec<(ChartState, ChartGrant, i64, &str, &[&str])> = vec![
            (
                ChartState::Empty,
                ChartGrant::dead(),
                0,
                "not available for your role",
                &["No data to show"],
            ),
            (
                ChartState::Loading,
                expired,
                100,
                "not available for your role",
                &["Loading chart data."],
            ),
            (
                ChartState::Failed("tenant total 987".to_owned()),
                ChartGrant::dead(),
                0,
                "not available for your role",
                &["987"],
            ),
            (
                ChartState::Empty,
                bound(vec![]),
                0,
                "No data to show",
                &["not available for your role"],
            ),
            (
                ChartState::Loading,
                bound(vec![]),
                0,
                "Loading chart data.",
                &["not available for your role"],
            ),
        ];
        for (state, grant, now_ms, marker, hidden) in cases {
            let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
                root,
                Props {
                    state,
                    grant,
                    now_ms,
                },
            );
            let text = format!("{:?}", dom.rebuild_to_vec());
            assert!(text.contains(marker), "{text}");
            for stale in hidden {
                assert!(!text.contains(stale), "{text}");
            }
        }
    }

    #[test]
    fn unbound_grants_fail_closed_on_all_chart_paths() {
        let chart = sample().permission("sales.read");
        let unbound = ChartGrant::live(vec!["sales.read".to_owned()]);
        assert!(!unbound.is_bound());
        assert_eq!(authorized_chart(&chart, Some(&unbound), Some(0)), None);
        assert_eq!(accessible_text_for(&sample(), Some(&unbound), Some(0)), None);
        assert_eq!(summary_for(&sample(), Some(&unbound), Some(0)), None);
        assert_eq!(table_rows_for(&sample(), Some(&unbound), Some(0)), None);
        assert!(legends_for(&sample(), Some(&unbound), Some(0)).is_empty());
        let scoped = bound(vec!["sales.read".to_owned()]);
        assert!(scoped.is_bound());
        assert!(authorized_chart(&chart, Some(&scoped), Some(0)).is_some());
        let misbound = ChartGrant::live(vec!["sales.read".to_owned()]).scope_key(" padded");
        assert!(!misbound.is_bound());
        assert_eq!(authorized_chart(&chart, Some(&misbound), Some(0)), None);
    }

    #[test]
    fn tenant_change_same_permissions_cannot_reuse_chart_text() {
        fn work(company: &str) -> erpx_client::WorkContext {
            erpx_client::WorkContext::new(
                true,
                vec!["refunds.read".to_owned()],
                Vec::new(),
                Some("sales_approver".to_owned()),
                Some("bangkok".to_owned()),
                Some("sales".to_owned()),
                Some(60_000),
            )
            .with_user_id(Some("us-1".to_owned()))
            .with_company(Some(company.to_owned()), None, None)
        }
        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 3), pt("Feb", 5)]),
                sr("b", "Secret", vec![pt("Jan", 987_654), pt("Feb", 777)])
                    .permission("refunds.read"),
            ],
        )
        .unwrap();
        let acme = work("co-acme");
        let other = work("co-other");
        let grant = ChartGrant::from_work(&acme, 0).unwrap();
        assert!(grant.is_bound());
        let shown = accessible_text_for_work(&chart, Some(&grant), &acme, 0).unwrap();
        assert!(shown.contains("Secret"), "{shown}");
        assert_eq!(
            accessible_text_for_work(&chart, Some(&grant), &other, 0),
            None
        );
        assert_eq!(summary_for_work(&chart, Some(&grant), &other, 0), None);
        assert_eq!(table_rows_for_work(&chart, Some(&grant), &other, 0), None);
        assert_eq!(
            authorized_chart_for_work(&chart, Some(&grant), &other, 0),
            None
        );
        assert!(table_rows_for_work(&chart, Some(&grant), &acme, 0).is_some());
    }

    #[test]
    fn empty_aggregation_and_true_zero_never_show_previous_scope_data() {
        assert_eq!(
            series_from_values("a", "Income", &[]),
            Err(ChartError::NoPoints("a".to_owned()))
        );
        let zero = series_from_values(
            "a",
            "Income",
            &[("Jan".to_owned(), Some(FieldValueView::Number(0)))],
        )
        .unwrap();
        assert_eq!(zero.points, vec![pt("Jan", 0)]);
        #[derive(Clone, PartialEq)]
        struct Props {
            state: ChartState,
            grant: ChartGrant,
        }

        fn root(props: Props) -> Element {
            rsx! {
                WorkspaceChartView {
                    state: props.state,
                    on_retry: Option::<EventHandler<()>>::None,
                    grant: Some(props.grant),
                    now_ms: Some(0),
                }
            }
        }

        let chart = Chart::new(
            "c",
            "T",
            None,
            vec![
                sr("a", "Income", vec![pt("Jan", 0)]),
                sr("b", "Secret", vec![pt("Jan", 987_654)]).permission("refunds.read"),
            ],
        )
        .unwrap();
        assert_eq!(
            accessible_text_for(&chart, Some(&bound(vec![])), Some(0)).as_deref(),
            Some("T: 1 series, 1 point; Income: Jan 0")
        );
        assert_eq!(
            accessible_text_for(&chart, Some(&ChartGrant::dead()), Some(0)),
            None
        );
        let cases: Vec<(ChartState, ChartGrant, &str, &[&str])> = vec![
            (
                ChartState::Ready(chart.clone()),
                bound(vec![]),
                "Income: Jan 0",
                &["Secret", "987654"],
            ),
            (
                ChartState::Ready(chart),
                ChartGrant::dead(),
                "not available for your role",
                &["Jan 0", "Secret", "987654"],
            ),
            (
                ChartState::Empty,
                bound(vec![]),
                "No data to show",
                &["Jan 0", "Secret", "987654"],
            ),
        ];
        for (state, grant, marker, hidden) in cases {
            let mut dom =
                dioxus::dioxus_vdom::VirtualDom::new_with_props(root, Props { state, grant });
            let text = format!("{:?}", dom.rebuild_to_vec());
            assert!(text.contains(marker), "{text}");
            for stale in hidden {
                assert!(!text.contains(stale), "{text}");
            }
        }
    }
}
