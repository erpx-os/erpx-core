use crate::port::{InvocationEvidence, MenuEditorPort};
use crate::shared::{error_line, retryable, scoped};
use dioxus::prelude::*;
use std::sync::Arc;

pub fn invocation_line(row: &InvocationEvidence) -> String {
    format!("{} · {}", row.outcome, row.turn_id)
}

pub fn InvocationEvidencePanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let result = use_resource(move || async move {
        let fetch = *stamp.read();
        let p = live_port.read().clone();
        (fetch, p.invocation_evidence().await)
    });
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *stamp.read() + 1;
        stamp.set(next);
        let mut r = result;
        r.restart();
    });
    let refresh = Callback::new(move |_: MouseEvent| {
        let next = *stamp.read() + 1;
        stamp.set(next);
        let mut r = result;
        r.restart();
    });
    let current = result.read();
    let body = match scoped(current.as_ref(), *stamp.read()) {
        Some(Ok(rows)) => {
            let rows = rows.clone();
            if rows.is_empty() {
                rsx! {
                    p { class: "me-muted", "No invocation evidence yet." }
                }
            } else {
                rsx! {
                    for row in rows.iter() {
                        div { class: "me-row", key: "{row.id}",
                            span { "{invocation_line(row)}" }
                            span { class: "me-muted", "{row.created_at}" }
                        }
                    }
                }
            }
        }
        Some(Err(error)) => {
            let message = error_line(error);
            let retry = retryable(error);
            rsx! {
                p { class: "me-error", role: "alert", "{message}" }
                if retry {
                    button { class: "me-btn me-btn-ghost", onclick: refresh, "Retry" }
                }
            }
        }
        None => rsx! {
            p { class: "me-muted", "Loading invocation evidence…" }
        },
    };
    rsx! {
        section { class: "me-card", aria_label: "Invocation evidence",
            div { class: "me-row",
                h2 { "Recent invocation evidence" }
                button { class: "me-btn me-btn-ghost", onclick: refresh, "Refresh" }
            }
            p { class: "me-muted", "Immutable attributable agent activity for this Company." }
            {body}
        }
    }
}
