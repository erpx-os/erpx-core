//! The Runtime-owned Executive report generation queue.

pub use crate::adapters::executive_generation_postgres::{
    CurrentExecutiveGenerationSource, ExecutiveGenerationDrainOutcome,
    ExecutiveGenerationDrainPort, ExecutiveGenerationHistoryJob, ExecutiveGenerationLease,
    ExecutiveGenerationPrepareFuture, ExecutiveGenerationReport, ExecutiveGenerationTerminal,
    PgExecutiveGeneration, QueuedExecutiveGeneration, cancel_executive_generation,
    drain_executive_generation, load_current_executive_generation_source,
    load_executive_generation_settlement,
};
pub use crate::domain::executive_generation::{
    CANCEL_OPERATION, CANCEL_SQL, ExecutiveGenerationCancel, ExecutiveGenerationCancelOutcome,
    cancel_result, parse_job_id,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ExecutiveGenerationInput {
    pub question: String,
    pub selected_widget: Option<String>,
}

impl ExecutiveGenerationInput {
    pub fn parse(body: &[u8]) -> Result<Self, BusinessError> {
        let invalid = || {
            BusinessError::invalid(
                "EXECUTIVE_GENERATION_INVALID",
                "Enter a question and choose an existing report widget if needed.",
            )
        };
        let mut input: Self = serde_json::from_slice(body).map_err(|_| invalid())?;
        input.question = input.question.trim().to_owned();
        if !(3..=8_000).contains(&input.question.encode_utf16().count())
            || input
                .selected_widget
                .as_ref()
                .is_some_and(|value| value.encode_utf16().count() > 80)
        {
            return Err(invalid());
        }
        Ok(input)
    }
}

/// An exact metric and grouping made available by a native report source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ExecutiveMetricBinding {
    pub metric: String,
    pub breakdown: ExecutiveMetricBreakdown,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum ExecutiveMetricBreakdown {
    #[default]
    Default,
    Month,
    Status,
    Severity,
    Branch,
    Department,
    Level,
    Technician,
    Product,
    Property,
    Plan,
    Warehouse,
    Asset,
    Project,
    Owner,
    ActivityType,
    MovementType,
    AgeBand,
    Unit,
}

#[derive(Clone)]
pub struct ExecutiveGenerationProposal(ReportProposal);

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReportProposal {
    message: String,
    definition: ReportDefinition,
    #[serde(default)]
    follow_ups: Vec<String>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReportDefinition {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    theme: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    color_mode: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    accent: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    density: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    navigation: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    appearance: Option<ReportAppearance>,
    widgets: Vec<ReportWidget>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ReportAppearance {
    font: String,
    corners: String,
    surface: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ReportWidget {
    id: String,
    title: String,
    metric: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    kind: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    html: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    css: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    breakdown: Option<ExecutiveMetricBreakdown>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    compare_period: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    columns: Option<u8>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    height: Option<u16>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    width: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    section: Option<String>,
    #[serde(default)]
    description: String,
}

fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    input: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(input).map(Some)
}

fn invalid_proposal() -> BusinessError {
    BusinessError::invalid(
        "AI_PROPOSAL_INVALID",
        "AI could not produce a valid English report.",
    )
}

fn english(text: &mut String, min: usize, max: usize) -> bool {
    *text = text.trim().to_owned();
    (min..=max).contains(&text.encode_utf16().count())
        && !text
            .chars()
            .any(|ch| ('\u{0e00}'..='\u{0e7f}').contains(&ch))
}

fn allowed(value: &Option<String>, choices: &[&str]) -> bool {
    value
        .as_deref()
        .is_none_or(|value| choices.contains(&value))
}

impl ReportDefinition {
    fn valid(&mut self) -> bool {
        let mut ids = BTreeSet::new();
        english(&mut self.title, 1, 120)
            && english(&mut self.description, 0, 500)
            && allowed(&self.theme, &["midnight", "ivory", "ocean"])
            && allowed(&self.color_mode, &["auto", "light", "dark"])
            && allowed(
                &self.accent,
                &["violet", "blue", "emerald", "amber", "rose"],
            )
            && allowed(&self.density, &["comfortable", "compact"])
            && allowed(&self.navigation, &["sections", "tabs"])
            && self.appearance.as_ref().is_none_or(|appearance| {
                ["modern", "editorial", "mono"].contains(&appearance.font.as_str())
                    && ["soft", "rounded", "square"].contains(&appearance.corners.as_str())
                    && ["flat", "elevated", "glass"].contains(&appearance.surface.as_str())
            })
            && self.widgets.len() <= 30
            && self
                .widgets
                .iter_mut()
                .all(|widget| ids.insert(widget.id.clone()) && widget.valid())
    }
}

impl ReportWidget {
    fn valid(&mut self) -> bool {
        (1..=80).contains(&self.id.encode_utf16().count())
            && (1..=100).contains(&self.metric.len())
            && english(&mut self.title, 1, 500)
            && english(&mut self.description, 0, 500)
            && allowed(
                &self.kind,
                &[
                    "kpi", "bar", "line", "area", "column", "table", "donut", "html",
                ],
            )
            && self
                .html
                .as_ref()
                .is_none_or(|value| value.encode_utf16().count() <= 12_000)
            && self
                .css
                .as_ref()
                .is_none_or(|value| value.encode_utf16().count() <= 12_000)
            && allowed(&self.compare_period, &["previous-period"])
            && self.columns.is_none_or(|value| (2..=12).contains(&value))
            && self.height.is_none_or(|value| (240..=900).contains(&value))
            && allowed(&self.width, &["third", "half", "full"])
            && self
                .section
                .as_mut()
                .is_none_or(|value| english(value, 0, 80))
    }
}

impl ExecutiveGenerationProposal {
    pub fn parse(body: &[u8]) -> Result<Self, BusinessError> {
        if body.len() > 2 * 1024 * 1024 {
            return Err(invalid_proposal());
        }
        let mut proposal: ReportProposal =
            serde_json::from_slice(body).map_err(|_| invalid_proposal())?;
        if !english(&mut proposal.message, 1, 500)
            || !proposal.definition.valid()
            || proposal.follow_ups.len() > 3
            || !proposal
                .follow_ups
                .iter_mut()
                .all(|value| english(value, 0, 250))
        {
            return Err(invalid_proposal());
        }
        Ok(Self(proposal))
    }

    /// Validate the model's metric selections against the original authorized
    /// result. A focused request copies only its selected widget into the report.
    pub fn checked_json(
        self,
        metrics: &BTreeSet<ExecutiveMetricBinding>,
        original: &Value,
        selected_widget: Option<&str>,
    ) -> Result<String, BusinessError> {
        let mut proposal = self.0;
        if proposal.definition.widgets.iter().any(|widget| {
            !metrics.contains(&ExecutiveMetricBinding {
                metric: widget.metric.clone(),
                breakdown: widget.breakdown.unwrap_or_default(),
            })
        }) {
            return Err(BusinessError::invalid(
                "AI_METRIC_INVALID",
                "AI proposed an unavailable metric. Try a narrower request.",
            ));
        }
        if let Some(id) = selected_widget {
            let widget_error = || {
                BusinessError::invalid(
                    "AI_WIDGET_INVALID",
                    "AI did not return the selected widget. Please retry.",
                )
            };
            let replacement = proposal
                .definition
                .widgets
                .into_iter()
                .find(|widget| widget.id == id)
                .ok_or_else(widget_error)?;
            proposal.definition =
                serde_json::from_value(original.clone()).map_err(|_| invalid_proposal())?;
            let current = proposal
                .definition
                .widgets
                .iter_mut()
                .find(|widget| widget.id == id)
                .ok_or_else(widget_error)?;
            *current = replacement;
        }
        serde_json::to_string(&proposal).map_err(|_| invalid_proposal())
    }
}
