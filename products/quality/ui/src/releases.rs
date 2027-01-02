use dioxus::prelude::*;

use crate::port::{Config, Field, Hold, QualityError, ReleaseInput, ReleaseReceipt};
use crate::shared::{AttemptPlan, failed_can_reload, is_uncertain};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseAttempt {
    pub config: Config,
    pub hold_id: String,
    pub input: ReleaseInput,
    pub key: String,
    pub edits: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseView {
    Ready,
    Sending,
    Uncertain(QualityError),
    Failed(QualityError),
    Recorded(ReleaseReceipt, bool),
}

pub fn release_view_for(
    attempt: Option<&ReleaseAttempt>,
    result: Option<&Result<Option<ReleaseReceipt>, QualityError>>,
    edits: u64,
) -> ReleaseView {
    let Some(attempt) = attempt else {
        return ReleaseView::Ready;
    };
    match result {
        None | Some(Ok(None)) => ReleaseView::Sending,
        Some(Ok(Some(receipt))) => ReleaseView::Recorded(receipt.clone(), edits == attempt.edits),
        Some(Err(error)) if is_uncertain(error) => ReleaseView::Uncertain(error.clone()),
        Some(Err(error)) => ReleaseView::Failed(error.clone()),
    }
}

pub fn release_plan(view: &ReleaseView, same: bool) -> AttemptPlan {
    match view {
        ReleaseView::Uncertain(_) if same => AttemptPlan::Replay,
        ReleaseView::Uncertain(_) => AttemptPlan::Blocked,
        ReleaseView::Recorded(_, _) if same => AttemptPlan::Replay,
        ReleaseView::Sending => AttemptPlan::Blocked,
        _ => AttemptPlan::Mint,
    }
}

pub fn same_release(left: &ReleaseAttempt, right: &ReleaseAttempt) -> bool {
    left.config == right.config && left.hold_id == right.hold_id && left.input == right.input
}

pub fn build_release(
    hold: &Hold,
    reason: &str,
) -> Result<ReleaseInput, (Option<Field>, QualityError)> {
    let input = ReleaseInput {
        expected_version: hold.version,
        reason: reason.to_owned(),
    };
    let field = input.invalid_field();
    input.normalized().map_err(|error| (field, error))
}

pub(crate) fn release_outcome(
    view: &ReleaseView,
    pending_now: bool,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
) -> Element {
    match view {
                        ReleaseView::Ready => rsx! {},
                        ReleaseView::Sending => rsx! {
                            p { class: "q-muted", role: "status", "Releasing hold…" }
                        },
                        ReleaseView::Uncertain(error) => rsx! {
                            div { class: "q-load-error", role: "alert",
                                p { "{error.message()}" }
                                button {
                                    class: "q-btn",
                                    type: "button",
                                    disabled: pending_now,
                                    onclick: move |_| on_retry.call(()),
                                    "Retry release"
                                }
                            }
                        },
                        ReleaseView::Failed(error) => rsx! {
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
                        ReleaseView::Recorded(receipt, settled) => rsx! {
                            div { role: "status",
                                p { "Hold released (version {receipt.version})." }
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
