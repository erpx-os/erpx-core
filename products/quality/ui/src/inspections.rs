use std::collections::BTreeMap;

use dioxus::prelude::*;

use crate::port::{
    Config, Field, Hold, InspectionInput, InspectionReceipt, MeasurementInput, Metric,
    QualityError, derived_result,
};
use crate::shared::{AttemptPlan, failed_can_reload, is_uncertain, result_label, status_label};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub config: Config,
    pub hold_id: String,
    pub input: InspectionInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum View {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(InspectionReceipt, bool),
}

pub fn view_for(
    attempt: Option<&Attempt>,
    result: Option<&Result<Option<InspectionReceipt>, QualityError>>,
    edits: u64,
) -> View {
    let Some(attempt) = attempt else {
        return View::Ready;
    };
    match result {
        None | Some(Ok(None)) => View::Sending,
        Some(Ok(Some(receipt))) => View::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => View::Uncertain(error.clone()),
        Some(Err(error)) => View::Failed(error.clone()),
    }
}

pub fn attempt_plan(view: &View, same: bool) -> AttemptPlan {
    match view {
        View::Uncertain(_) if same => AttemptPlan::Replay,
        View::Uncertain(_) => AttemptPlan::Blocked,
        View::Recorded(_, _) if same => AttemptPlan::Replay,
        View::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn same_inspection(left: &Attempt, right: &Attempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

pub fn build_inspection(
    hold: &Hold,
    metrics: &[Metric],
    evidence: &str,
    choice: Option<&str>,
    values: &BTreeMap<String, String>,
) -> Result<InspectionInput, (Option<Field>, QualityError)> {
    let (result, measurements) = if metrics.is_empty() {
        match choice {
            Some(value @ ("pass" | "fail")) => (Some(value.to_owned()), Vec::new()),
            _ => {
                return Err((
                    Some(Field::Result),
                    QualityError::Invalid(
                        "Choose pass or fail for a hold without a structured specification."
                            .into(),
                    ),
                ));
            }
        }
    } else {
        let measurements = metrics
            .iter()
            .map(|metric| MeasurementInput {
                metric_id: metric.id.clone(),
                value: values.get(&metric.id).cloned().unwrap_or_default(),
            })
            .collect();
        (None, measurements)
    };
    let input = InspectionInput {
        expected_version: hold.version,
        evidence: evidence.to_owned(),
        result,
        measurements,
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

pub fn derived_preview(
    metrics: &[Metric],
    values: &BTreeMap<String, String>,
) -> Option<&'static str> {
    if metrics
        .iter()
        .any(|metric| values.get(&metric.id).is_none_or(|value| value.trim().is_empty()))
    {
        return None;
    }
    let measurements: Vec<MeasurementInput> = metrics
        .iter()
        .map(|metric| MeasurementInput {
            metric_id: metric.id.clone(),
            value: values.get(&metric.id).cloned().unwrap_or_default(),
        })
        .collect();
    derived_result(metrics, &measurements)
}

pub(crate) fn inspect_outcome(
    view: &View,
    pending_now: bool,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
) -> Element {
    match view {
                        View::Ready => rsx! {},
                        View::Sending => rsx! {
                            p { class: "q-muted", role: "status", "Recording inspection…" }
                        },
                        View::Uncertain(error) => rsx! {
                            div { class: "q-load-error", role: "alert",
                                p { "{error.message()}" }
                                button {
                                    class: "q-btn",
                                    type: "button",
                                    disabled: pending_now,
                                    onclick: move |_| on_retry.call(()),
                                    "Retry inspection"
                                }
                            }
                        },
                        View::Failed(error) => rsx! {
                            p { class: "q-error", role: "alert", "{error.message()}" }
                            if failed_can_reload(error) {
                                button {
                                    class: "q-btn-ghost",
                                    type: "button",
                                    onclick: move |_| on_reload.call(()),
                                    "Reload hold"
                                }
                            }
                        },
                        View::Recorded(receipt, settled) => rsx! {
                            div { role: "status",
                                p { "Inspection recorded: {result_label(&receipt.result)} — hold is now {status_label(&receipt.status)} (version {receipt.version})." }
                                if *settled {
                                    button {
                                        class: "q-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload hold"
                                    }
                                }
                            }
                        },
    }
}
