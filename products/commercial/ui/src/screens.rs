use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    CatalogError, CatalogPlan, CatalogPort, CatalogWorkspace, PLAN_IDS, ReviseInput, latest_plans,
    latest_revision, retryable, revise_error, revise_key,
};

const CSS: &str = r#".com-catalog-plans{max-width:44rem;margin:0 auto;padding:1rem}.com-catalog-plans ul{padding-left:1.25rem}.com-revise{display:flex;flex-wrap:wrap;gap:.75rem;align-items:end;margin-top:1rem}.com-revise label{display:flex;flex-direction:column;gap:.25rem}.com-revise input,.com-revise select{max-width:100%}.com-muted{opacity:.75}.com-error{color:#b00020}.com-ok{color:#146c2e}@media (max-width:640px){.com-revise{flex-direction:column;align-items:stretch}}"#;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseIntent {
    pub input: ReviseInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviseView {
    Hidden,
    NoAccount,
    Ready,
    Sending,
    Recorded,
    Failed(CatalogError),
}

pub fn revise_view(
    can_manage: bool,
    account_version: Option<i64>,
    intent: Option<&ReviseIntent>,
    local: Option<&CatalogError>,
    result: Option<&Result<Option<String>, CatalogError>>,
) -> ReviseView {
    if let Some(error) = local {
        return ReviseView::Failed(error.clone());
    }
    if let Some(intent) = intent {
        return match result {
            None => ReviseView::Sending,
            Some(Ok(Some(key))) if key == &intent.key => ReviseView::Recorded,
            Some(Ok(_)) => ReviseView::Failed(CatalogError::Unavailable(
                "The catalog plan revision was not recorded. Refresh and try again.".into(),
            )),
            Some(Err(error)) => ReviseView::Failed(error.clone()),
        };
    }
    if !can_manage {
        return ReviseView::Hidden;
    }
    if account_version.is_none() {
        return ReviseView::NoAccount;
    }
    ReviseView::Ready
}

pub fn plan_row(plan: &CatalogPlan) -> String {
    format!(
        "{} · revision {} · {} satang · effective {}",
        plan.name, plan.revision, plan.support_satang, plan.effective_month
    )
}

pub fn amount_satang(text: &str) -> Option<i64> {
    let parsed: i64 = text.trim().parse().ok()?;
    (0..=100_000_000).contains(&parsed).then_some(parsed)
}

fn revise_input_for(
    workspace: &CatalogWorkspace,
    plan_id: &str,
    amount: &str,
    reason: &str,
) -> Result<ReviseInput, CatalogError> {
    let support_satang = amount_satang(amount).ok_or_else(|| {
        CatalogError::Invalid("Enter the Support price in satang as a whole number.".into())
    })?;
    let plan_revision = latest_revision(&workspace.plans, plan_id).ok_or_else(|| {
        CatalogError::Invalid("Refresh the catalog plans, then try again.".into())
    })?;
    let expected_version = workspace.account_version.ok_or_else(|| {
        CatalogError::Invalid(
            "No billing account is available for this workspace, so a plan revision cannot be published."
                .into(),
        )
    })?;
    let input = ReviseInput {
        expected_version,
        reason: reason.to_owned(),
        plan_id: plan_id.to_owned(),
        support_satang,
        plan_revision,
    };
    match revise_error(&input) {
        Some(error) => Err(error),
        None => Ok(input),
    }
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
    fn revise_input_rejects_workspace_without_account_version() {
        let workspace = CatalogWorkspace {
            plans: vec![CatalogPlan {
                id: "priority".into(),
                revision: 2,
                name: "Priority".into(),
                support_satang: 180_000,
                effective_month: "2026-02".into(),
            }],
            account_version: None,
            can_manage: true,
        };
        let outcome = revise_input_for(
            &workspace,
            "priority",
            "180000",
            "Independent reviewed plan revision",
        );
        assert!(matches!(
            outcome,
            Err(CatalogError::Invalid(ref message))
                if message.as_str() == "No billing account is available for this workspace, so a plan revision cannot be published."
        ));
    }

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
