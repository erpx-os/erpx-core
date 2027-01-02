use dioxus::prelude::*;

use crate::port::{CancelInput, CancelReceipt, Config, Field, Hold, QualityError};
use crate::shared::{AttemptPlan, failed_can_reload, is_uncertain, status_label};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CancelAttempt {
    pub config: Config,
    pub hold_id: String,
    pub input: CancelInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CancelView {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(CancelReceipt, bool),
}

pub fn cancel_view_for(
    attempt: Option<&CancelAttempt>,
    result: Option<&Result<Option<CancelReceipt>, QualityError>>,
    edits: u64,
) -> CancelView {
    let Some(attempt) = attempt else {
        return CancelView::Ready;
    };
    match result {
        None | Some(Ok(None)) => CancelView::Sending,
        Some(Ok(Some(receipt))) => CancelView::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => CancelView::Uncertain(error.clone()),
        Some(Err(error)) => CancelView::Failed(error.clone()),
    }
}

pub fn cancel_plan(view: &CancelView, same: bool) -> AttemptPlan {
    match view {
        CancelView::Uncertain(_) if same => AttemptPlan::Replay,
        CancelView::Uncertain(_) => AttemptPlan::Blocked,
        CancelView::Recorded(_, _) if same => AttemptPlan::Replay,
        CancelView::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn same_cancel(left: &CancelAttempt, right: &CancelAttempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

pub fn build_cancel(
    hold: &Hold,
    action: Option<&str>,
    reason: &str,
) -> Result<CancelInput, (Option<Field>, QualityError)> {
    let input = CancelInput {
        expected_version: hold.version,
        action: action.unwrap_or_default().to_owned(),
        reason: reason.to_owned(),
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

#[allow(non_snake_case)]
pub(crate) fn cancel_outcome(
    view: &CancelView,
    pending_now: bool,
    on_retry_cancel: Callback<()>,
    on_reload: Callback<()>,
) -> Element {
    match view {
        CancelView::Ready => rsx! {},
        CancelView::Sending => rsx! {
            p { class: "q-muted", role: "status", "Recording cancellation…" }
        },
        CancelView::Uncertain(error) => rsx! {
            div { class: "q-load-error", role: "alert",
                p { "{error.message()}" }
                button {
                    class: "q-btn",
                    type: "button",
                    disabled: pending_now,
                    onclick: move |_| on_retry_cancel.call(()),
                    "Retry cancellation"
                }
            }
        },
        CancelView::Failed(error) => rsx! {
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
        CancelView::Recorded(receipt, settled) => rsx! {
            div { role: "status",
                p { "Cancellation recorded: hold is now {status_label(&receipt.status)} (version {receipt.version})." }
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
