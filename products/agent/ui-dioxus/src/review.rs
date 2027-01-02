use crate::port::{DECISIONS, MenuEditorPort, PublishGate, REVIEW_DECISIONS, ReviewInput};
use crate::shared::{
    CORE_BINDING_TEXT, UNKNOWN_TEXT, View, definition_line, error_line, fail_block, field_rows,
    gate_line, mutation_ready, outcome_unknown, parse_version, protected_core_definition, scoped,
    view,
};
use dioxus::prelude::*;
use std::sync::Arc;

pub fn decision_options(review: bool) -> &'static [&'static str] {
    if review {
        &REVIEW_DECISIONS
    } else {
        &DECISIONS
    }
}

pub(crate) fn review_bound(menu_text: &str, definition_id: &str) -> bool {
    menu_text.trim() == definition_id
}

#[allow(non_snake_case)]
pub fn PendingReviewPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut load_intent = use_signal(|| None::<String>);
    let mut version_text = use_signal(String::new);
    let mut synced = use_signal(|| false);
    let mut decision = use_signal(|| "publish-approved".to_owned());
    let mut decide_intent = use_signal(|| None::<(String, ReviewInput)>);
    let mut decided = use_signal(|| None::<PublishGate>);
    let mut problem = use_signal(String::new);
    let mut decide_uncertain = use_signal(|| false);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut load_stamp = use_signal(|| 0u64);
    let mut decide_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let load_result = use_resource(move || async move {
        let fetch = *load_stamp.read();
        let p = live_port.read().clone();
        match load_intent.read().clone() {
            Some(id) => (fetch, p.pending_review(&id).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(load_result.read().as_ref(), *load_stamp.read()) {
            Some(Ok(Some(pending))) => {
                if !*synced.read()
                    && load_intent
                        .read()
                        .as_ref()
                        .is_some_and(|id| id == &pending.definition.id)
                {
                    version_text.set(pending.gate.published_version.to_string());
                    synced.set(true);
                }
            }
            Some(Ok(None)) => {}
            Some(Err(_)) => {}
            None => {}
        },
    );
    let decide_result = use_resource(move || async move {
        let fetch = *decide_stamp.read();
        let p = live_port.read().clone();
        match decide_intent.read().clone() {
            Some((id, input)) => (fetch, p.review_decision(&id, &input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(decide_result.read().as_ref(), *decide_stamp.read()) {
            Some(Ok(Some(done))) if decide_intent.read().is_some() => {
                decided.set(Some(done.clone()));
                problem.set(String::new());
                decide_uncertain.set(false);
                decide_intent.set(None);
            }
            Some(Ok(Some(_))) => {}
            Some(Ok(None)) => {
                if decide_intent.read().is_some() {
                    decide_intent.set(None);
                }
            }
            Some(Err(error)) if decide_intent.read().is_some() => {
                problem.set(error_line(error));
                if outcome_unknown(error) {
                    decide_uncertain.set(true);
                }
                decided.set(None);
                decide_intent.set(None);
            }
            Some(Err(_)) => {}
            None => {}
        },
    );
    use_effect(move || {
        if Arc::ptr_eq(&applied_port.read().clone(), &live_port.read().clone()) {
            return;
        }
        applied_port.set(live_port.read().clone());
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let next = *decide_stamp.read() + 1;
        decide_stamp.set(next);
        load_intent.set(None);
        decide_intent.set(None);
        decided.set(None);
        version_text.set(String::new());
        synced.set(false);
        decision.set("publish-approved".to_owned());
        problem.set(String::new());
        decide_uncertain.set(false);
        let mut r = load_result;
        r.restart();
        let mut r = decide_result;
        r.restart();
    });
    let load_submit = Callback::new(move |_: MouseEvent| {
        if load_intent.read().is_some() && load_result.read().is_none() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            return;
        }
        synced.set(false);
        decided.set(None);
        problem.set(String::new());
        load_intent.set(Some(id));
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let mut r = load_result;
        r.restart();
    });
    let retry_load = Callback::new(move |_: ()| {
        if load_intent.read().is_some() && load_result.read().is_none() {
            return;
        }
        let next = *load_stamp.read() + 1;
        load_stamp.set(next);
        let mut r = load_result;
        r.restart();
    });
    let decide_submit = Callback::new(move |_: MouseEvent| {
        if !mutation_ready(*decide_uncertain.read(), decide_intent.read().is_some()) {
            return;
        }
        let id = match load_intent.read().clone() {
            Some(id) => id,
            None => return,
        };
        if !review_bound(&menu_id.read(), &id) {
            problem.set(
                "Load the pending review for this menu before recording a decision.".to_owned(),
            );
            decided.set(None);
            return;
        }
        let loaded_now = load_result.read();
        if let Some(Ok(Some(pending))) = scoped(loaded_now.as_ref(), *load_stamp.read()) {
            if protected_core_definition(&pending.definition) {
                problem.set(CORE_BINDING_TEXT.to_owned());
                decided.set(None);
                return;
            }
        }
        let version = match parse_version(&version_text.read()) {
            Ok(value) => value,
            Err(message) => {
                problem.set(message);
                decided.set(None);
                return;
            }
        };
        problem.set(String::new());
        decided.set(None);
        decide_intent.set(Some((
            id,
            ReviewInput {
                decision: decision.read().clone(),
                version_in_use: version,
            },
        )));
        let next = *decide_stamp.read() + 1;
        decide_stamp.set(next);
        let mut r = decide_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let version_now = version_text.read().clone();
    let decision_now = decision.read().clone();
    let decided_now = decided.read().clone();
    let problem_now = problem.read().clone();
    let load_busy = load_intent.read().is_some() && load_result.read().is_none();
    let decide_busy = decide_intent.read().is_some() && decide_result.read().is_none();
    let decide_blocked = *decide_uncertain.read();
    let loaded_now = load_result.read();
    let loaded = scoped(loaded_now.as_ref(), *load_stamp.read());
    rsx! {
        div { class: "me-card",
            h2 { "Pending menu review" }
            p { class: "me-muted", "Load the pending review for one menu, then record an approval or denial decision." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            if decide_blocked {
                div { class: "me-actions",
                    p { class: "me-error", role: "alert", "{UNKNOWN_TEXT}" }
                    button {
                        class: "me-btn me-btn-ghost",
                        onclick: move |_| decide_uncertain.set(false),
                        "I verified it was not recorded"
                    }
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-review-menu", "Menu ID" }
                input {
                    id: "me-review-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: load_busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: load_busy || menu_now.trim().is_empty(),
                    onclick: load_submit,
                    "Load pending review"
                }
            }
            match view(loaded) {
                View::Wait => rsx! {
                    p { class: "me-muted", "Enter a menu ID and load its pending review." }
                },
                View::Fail(error) => fail_block(error, retry_load),
                View::Ready(pending) => rsx! {
                    match pending {
                        Some(review) if protected_core_definition(&review.definition) => rsx! {
                            p { class: "me-error", role: "alert", "{CORE_BINDING_TEXT}" }
                        },
                        Some(review) if review_bound(&menu_now, &review.definition.id) => rsx! {
                            p { class: "me-muted", "{definition_line(&review.definition)}" }
                            {field_rows(&review.definition)}
                            p { role: "status", "{gate_line(&review.gate)}" }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-decision", "Review decision" }
                                select {
                                    id: "me-review-decision",
                                    class: "me-input",
                                    disabled: decide_busy,
                                    onchange: move |evt| decision.set(evt.value()),
                                    for opt in REVIEW_DECISIONS {
                                        option { value: "{opt}", selected: decision_now == opt, "{opt}" }
                                    }
                                }
                            }
                            div { class: "me-field",
                                label { class: "me-label", r#for: "me-review-version", "Version in use" }
                                input {
                                    id: "me-review-version",
                                    class: "me-input",
                                    r#type: "number",
                                    min: "0",
                                    value: "{version_now}",
                                    disabled: decide_busy,
                                    oninput: move |evt| version_text.set(evt.value()),
                                }
                            }
                            div { class: "me-actions",
                                button {
                                    class: "me-btn",
                                    disabled: decide_busy || decide_blocked,
                                    onclick: decide_submit,
                                    if decide_busy { "Saving decision…" } else { "Record decision" }
                                }
                            }
                        },
                        Some(_) => rsx! {
                            p { class: "me-muted", "Load the pending review for the menu shown above." }
                        },
                        None => rsx! {
                            p { class: "me-muted", "Enter a menu ID and load its pending review." }
                        },
                    }
                },
            }
            if let Some(done) = &decided_now {
                p { role: "status", "{gate_line(done)}" }
            }
        }
    }
}
