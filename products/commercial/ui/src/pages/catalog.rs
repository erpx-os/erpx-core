use std::sync::Arc;

use dioxus::prelude::*;

use crate::plans::revise::revise_input_for;
use crate::plans::view::{ReviseIntent, ReviseView, revise_view};
use crate::port::{
    CatalogError, CatalogPlan, CatalogPort, PLAN_IDS, latest_plans, retryable, revise_key,
};

const CSS: &str = r#".com-catalog-plans{max-width:44rem;margin:0 auto;padding:1rem}.com-catalog-plans ul{padding-left:1.25rem}.com-revise{display:flex;flex-wrap:wrap;gap:.75rem;align-items:end;margin-top:1rem}.com-revise label{display:flex;flex-direction:column;gap:.25rem}.com-revise input,.com-revise select{max-width:100%}.com-muted{opacity:.75}.com-error{color:#b00020}.com-ok{color:#146c2e}@media (max-width:640px){.com-revise{flex-direction:column;align-items:stretch}}"#;

pub fn plan_row(plan: &CatalogPlan) -> String {
    format!(
        "{} · revision {} · {} satang · effective {}",
        plan.name, plan.revision, plan.support_satang, plan.effective_month
    )
}

#[allow(non_snake_case)]
pub fn CatalogPlans(port: Arc<dyn CatalogPort>) -> Element {
    let load_port = port.clone();
    let mut load = use_resource(move || {
        let owned = load_port.clone();
        async move { owned.workspace().await }
    });
    let mut intent = use_signal(|| None::<ReviseIntent>);
    let mut local = use_signal(|| None::<CatalogError>);
    let mut plan_id = use_signal(|| "standard".to_owned());
    let mut amount = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let submit_port = port.clone();
    let mut submit = use_resource(move || {
        let owned = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(wanted) => owned
                    .revise_plan(&wanted.input, &wanted.key)
                    .await
                    .map(|()| Some(wanted.key.clone())),
                None => Ok(None),
            }
        }
    });

    let got = load.read();
    match (*got).as_ref() {
        None => rsx! {
            section { class: "com-catalog-plans",
                style { "{CSS}" }
                p { class: "com-muted", "Loading catalog plans…" }
            }
        },
        Some(Err(error)) => {
            let retry = error.clone();
            let on_retry = Callback::new(move |_: ()| {
                let mut current = load;
                current.restart();
            });
            rsx! {
                section { class: "com-catalog-plans",
                    style { "{CSS}" }
                    p { class: "com-error", "{retry}" }
                    if retryable(&retry) {
                        button { r#type: "button", onclick: move |_| on_retry.call(()), "Retry" }
                    }
                }
            }
        }
        Some(Ok(workspace)) => {
            let workspace = workspace.clone();
            drop(got);
            let latest = latest_plans(&workspace.plans);
            let submitted = submit.read();
            let view = revise_view(
                workspace.can_manage,
                workspace.account_version,
                intent.read().as_ref(),
                local.read().as_ref(),
                (*submitted).as_ref(),
            );
            let form_view = workspace.clone();
            let on_submit = Callback::new(move |_: ()| {
                let wanted_plan = plan_id.read().clone();
                let wanted_amount = amount.read().clone();
                let wanted_reason = reason.read().clone();
                match revise_input_for(&form_view, &wanted_plan, &wanted_amount, &wanted_reason) {
                    Ok(input) => {
                        let key = revise_key(&input);
                        local.set(None);
                        intent.set(Some(ReviseIntent { input, key }));
                        let mut current = submit;
                        current.restart();
                    }
                    Err(error) => local.set(Some(error)),
                }
            });
            let on_reload = Callback::new(move |_: ()| {
                intent.set(None);
                local.set(None);
                let mut current_submit = submit;
                current_submit.restart();
                let mut current_load = load;
                current_load.restart();
            });
            let on_plan = Callback::new(move |event: FormEvent| {
                plan_id.set(event.value());
            });
            let on_amount = Callback::new(move |event: FormEvent| {
                amount.set(event.value());
            });
            let on_reason = Callback::new(move |event: FormEvent| {
                reason.set(event.value());
            });
            let amount_text = amount.read().clone();
            let reason_text = reason.read().clone();
            let plan_text = plan_id.read().clone();
            rsx! {
                section { class: "com-catalog-plans", "aria-label": "Catalog plans",
                    style { "{CSS}" }
                    h2 { "Catalog plans" }
                    p { class: "com-muted",
                        "A new revision applies from the next period. Earlier plan revisions stay unchanged."
                    }
                    if latest.is_empty() {
                        p { class: "com-muted", "No catalog plans in this workspace." }
                    }
                    ul {
                        for plan in &latest {
                            li { key: "{plan.id}-{plan.revision}", "{plan_row(plan)}" }
                        }
                    }
                    match &view {
                        ReviseView::Hidden => rsx! {},
                        ReviseView::NoAccount => rsx! {
                            p { class: "com-muted", role: "status",
                                "No billing account is available for this workspace, so plan revisions cannot be published. Catalog plans are shown read-only."
                            }
                        },
                        ReviseView::Ready => rsx! {
                            div { class: "com-revise",
                                label { "Plan"
                                    select { onchange: on_plan,
                                        for id in PLAN_IDS {
                                            option {
                                                key: "{id}",
                                                value: "{id}",
                                                selected: plan_text.as_str() == id,
                                                "{id}"
                                            }
                                        }
                                    }
                                }
                                label { "Support (satang / month)"
                                    input {
                                        r#type: "number",
                                        min: "0",
                                        step: "1",
                                        value: "{amount_text}",
                                        oninput: on_amount,
                                    }
                                }
                                label { "Reason"
                                    input {
                                        r#type: "text",
                                        value: "{reason_text}",
                                        oninput: on_reason,
                                    }
                                }
                                button {
                                    r#type: "button",
                                    onclick: move |_| on_submit.call(()),
                                    "Publish dated plan revision"
                                }
                            }
                        },
                        ReviseView::Sending => rsx! {
                            p { class: "com-muted", "Publishing the plan revision…" }
                        },
                        ReviseView::Recorded => rsx! {
                            p { class: "com-ok", "Plan revision recorded." }
                            button {
                                r#type: "button",
                                onclick: move |_| on_reload.call(()),
                                "Reload catalog plans"
                            }
                        },
                        ReviseView::Failed(error) => rsx! {
                            p { class: "com-error", "{error}" }
                            button {
                                r#type: "button",
                                onclick: move |_| on_reload.call(()),
                                "Refresh catalog plans"
                            }
                        },
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_defines_every_screen_class() {
        for class in [
            ".com-catalog-plans",
            ".com-revise",
            ".com-muted",
            ".com-error",
            ".com-ok",
        ] {
            assert!(CSS.contains(class));
        }
    }
}
