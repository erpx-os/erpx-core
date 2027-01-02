use crate::port::{
    AffectedField, MenuEditorPort, PermissionImpact, PermissionImpactChange, PermissionImpactInput,
};
use crate::shared::{CORE_BINDING_TEXT, core_bound_value, error_line, scoped};
use dioxus::prelude::*;
use std::sync::Arc;

pub fn impact_headline(impact: &PermissionImpact) -> String {
    format!(
        "{} · impact {} · published v{} → draft v{}",
        impact.menu_id, impact.impact_level, impact.published_version, impact.draft_version
    )
}

pub fn affected_field_line(field: &AffectedField) -> String {
    let mut line = field.name.clone();
    if field.sensitive {
        line.push_str(" (money)");
    }
    if field.added {
        line.push_str(" (added)");
    }
    if field.removed {
        line.push_str(" (removed)");
    }
    line
}

pub fn affected_fields_line(impact: &PermissionImpact) -> String {
    if impact.affected_fields.is_empty() {
        return "none".to_owned();
    }
    impact
        .affected_fields
        .iter()
        .map(affected_field_line)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn impact_reasons_line(impact: &PermissionImpact) -> String {
    if impact.reasons.is_empty() {
        "none".to_owned()
    } else {
        impact.reasons.join(", ")
    }
}

pub fn access_change_line(change: &PermissionImpactChange, gained: bool) -> String {
    let verb = if gained { "gains" } else { "loses" };
    let money = if change.sensitive {
        " (money field)"
    } else {
        ""
    };
    format!(
        "{} {}{} — {} {}",
        change.field,
        change.action,
        money,
        verb,
        change.tags.join(", ")
    )
}

pub fn impact_records_line(impact: &PermissionImpact) -> String {
    format!(
        "Stored records using an affected field: {} of {} examined",
        impact.affected_records, impact.records_examined
    )
}

#[allow(non_snake_case)]
pub fn PermissionImpactPanel(port: Arc<dyn MenuEditorPort>) -> Element {
    let mut menu_id = use_signal(String::new);
    let mut definition_json = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, PermissionImpactInput)>);
    let mut impact = use_signal(|| None::<PermissionImpact>);
    let mut problem = use_signal(String::new);
    let mut live_port = use_signal(|| port.clone());
    let mut applied_port = use_signal(|| port.clone());
    let mut impact_stamp = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let impact_result = use_resource(move || async move {
        let fetch = *impact_stamp.read();
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some((id, input)) => (fetch, p.permission_impact(&id, &input).await.map(Some)),
            None => (fetch, Ok(None)),
        }
    });
    use_effect(
        move || match scoped(impact_result.read().as_ref(), *impact_stamp.read()) {
            Some(Ok(Some(done))) if intent.read().is_some() => {
                impact.set(Some(done.clone()));
                problem.set(String::new());
                intent.set(None);
            }
            Some(Ok(Some(_))) => {}
            Some(Ok(None)) => {
                if intent.read().is_some() {
                    intent.set(None);
                }
            }
            Some(Err(error)) if intent.read().is_some() => {
                problem.set(error_line(error));
                impact.set(None);
                intent.set(None);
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
        let next = *impact_stamp.read() + 1;
        impact_stamp.set(next);
        intent.set(None);
        impact.set(None);
        problem.set(String::new());
        let mut r = impact_result;
        r.restart();
    });
    let submit = Callback::new(move |_: MouseEvent| {
        if intent.read().is_some() {
            return;
        }
        let id = menu_id.read().trim().to_owned();
        if id.is_empty() {
            problem.set("Provide the supplementary menu ID.".to_owned());
            impact.set(None);
            return;
        }
        let definition: serde_json::Value = match serde_json::from_str(&definition_json.read()) {
            Ok(value) => value,
            Err(_) => {
                problem.set("Paste a valid menu definition as JSON.".to_owned());
                impact.set(None);
                return;
            }
        };
        if core_bound_value(&definition) {
            problem.set(CORE_BINDING_TEXT.to_owned());
            impact.set(None);
            return;
        }
        problem.set(String::new());
        impact.set(None);
        intent.set(Some((id, PermissionImpactInput { definition })));
        let next = *impact_stamp.read() + 1;
        impact_stamp.set(next);
        let mut r = impact_result;
        r.restart();
    });
    let menu_now = menu_id.read().clone();
    let definition_now = definition_json.read().clone();
    let impact_now = impact.read().clone();
    let problem_now = problem.read().clone();
    let busy = intent.read().is_some() && impact_result.read().is_none();
    rsx! {
        div { class: "me-card",
            h2 { "Menu permission impact" }
            p { class: "me-muted", "Compare a draft menu definition with the published version before publishing. Shows which fields change read, write, or export access, who loses access, and how many stored records use an affected field." }
            if !problem_now.is_empty() {
                p { class: "me-error", role: "alert", "{problem_now}" }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-menu", "Menu ID" }
                input {
                    id: "me-impact-menu",
                    class: "me-input",
                    r#type: "text",
                    placeholder: "Supplementary menu ID",
                    value: "{menu_now}",
                    disabled: busy,
                    oninput: move |evt| menu_id.set(evt.value()),
                }
            }
            div { class: "me-field",
                label { class: "me-label", r#for: "me-impact-definition", "Draft definition (JSON)" }
                textarea {
                    id: "me-impact-definition",
                    class: "me-input me-area",
                    placeholder: "Draft menu definition JSON",
                    value: "{definition_now}",
                    disabled: busy,
                    oninput: move |evt| definition_json.set(evt.value()),
                }
            }
            div { class: "me-actions",
                button {
                    class: "me-btn",
                    disabled: busy,
                    onclick: submit,
                    if busy { "Checking…" } else { "Check permission impact" }
                }
            }
            if let Some(done) = &impact_now {
                div { role: "status",
                    p { "{impact_headline(done)}" }
                    p { "Reasons: {impact_reasons_line(done)}" }
                    p { "Affected fields: {affected_fields_line(done)}" }
                    p { "{impact_records_line(done)}" }
                    h3 { "Denied by this change" }
                    if done.denied_by_change.is_empty() {
                        p { class: "me-muted", "Nothing loses access." }
                    } else {
                        ul {
                            for change in done.denied_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, false)}" }
                            }
                        }
                    }
                    h3 { "Gained by this change" }
                    if done.gained_by_change.is_empty() {
                        p { class: "me-muted", "Nothing gains access." }
                    } else {
                        ul {
                            for change in done.gained_by_change.clone() {
                                li { key: "{change.field}-{change.action}", "{access_change_line(&change, true)}" }
                            }
                        }
                    }
                }
            }
        }
    }
}
