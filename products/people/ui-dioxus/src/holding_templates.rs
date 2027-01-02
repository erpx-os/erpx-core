use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    HoldingTemplate, HoldingTemplateAdopt, HoldingTemplateAdopted, HoldingTemplateDefinition,
    HoldingTemplatePreview, HoldingTemplatePublish, HoldingTemplatesData, PeoplePort, key_ok,
    run_digest_ok,
};
use crate::screens::{
    CSS, Row, View, error_line, fail_block, head, mint_key_for, port_scope, scoped_view,
    submit_blocked,
};

pub fn holding_template_row(template: &HoldingTemplate) -> Row {
    let adopted = match template.adopted_version {
        Some(version) => format!("Company uses v{version}"),
        None => "Not adopted".to_owned(),
    };
    Row {
        id: template.id.clone(),
        title: format!("{} · v{}", template.name, template.version),
        sub: format!(
            "{adopted} · {} shared fields",
            template.definition.attributes.len()
        ),
        amount: format!("record v{}", template.version),
    }
}

pub fn holding_template_rows(data: &HoldingTemplatesData) -> Vec<Row> {
    data.templates.iter().map(holding_template_row).collect()
}

pub fn selected_holding_template<'a>(
    data: &'a HoldingTemplatesData,
    id: &str,
) -> Option<&'a HoldingTemplate> {
    data.templates.iter().find(|template| template.id == id)
}

pub fn can_publish_holding_template(data: &HoldingTemplatesData) -> bool {
    data.can_publish
}

pub fn can_preview_holding_template(
    data: &HoldingTemplatesData,
    template: &HoldingTemplate,
) -> bool {
    data.can_adopt
        && (template.definition.attributes.is_empty() || data.can_publish)
}

pub fn can_adopt_holding_template(
    data: &HoldingTemplatesData,
    template: &HoldingTemplate,
    preview: &HoldingTemplateAdopted,
) -> bool {
    can_preview_holding_template(data, template) && run_digest_ok(preview.preview_token.trim())
}

fn holding_template_task_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|line| line.trim().to_owned())
        .filter(|line| !line.is_empty())
        .collect()
}

fn holding_template_tasks_error(tasks: &[String]) -> bool {
    tasks.len() > 50
        || tasks
            .iter()
            .any(|task| !(2..=300).contains(&task.chars().count()))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoldingTemplateForm {
    pub name: String,
    pub onboarding_text: String,
    pub offboarding_text: String,
    pub reason: String,
}

impl HoldingTemplateForm {
    pub fn from_template(template: &HoldingTemplate) -> Self {
        Self {
            name: template.name.clone(),
            onboarding_text: template.definition.onboarding_tasks.join("\n"),
            offboarding_text: template.definition.offboarding_tasks.join("\n"),
            reason: String::new(),
        }
    }

    pub fn error(&self) -> Option<String> {
        if !(2..=120).contains(&self.name.trim().chars().count()) {
            return Some("Enter a template name between 2 and 120 characters.".to_owned());
        }
        if holding_template_tasks_error(&holding_template_task_lines(&self.onboarding_text))
            || holding_template_tasks_error(&holding_template_task_lines(&self.offboarding_text))
        {
            return Some(
                "Use onboarding and offboarding tasks of 2 to 300 characters, at most 50 each."
                    .to_owned(),
            );
        }
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a publish reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self, template: Option<&HoldingTemplate>) -> Option<HoldingTemplatePublish> {
        if !self.ok() {
            return None;
        }
        Some(HoldingTemplatePublish {
            id: template.map(|found| found.id.clone()),
            expected_version: template.map(|found| found.version).unwrap_or(0),
            name: self.name.trim().to_owned(),
            definition: HoldingTemplateDefinition {
                onboarding_tasks: holding_template_task_lines(&self.onboarding_text),
                offboarding_tasks: holding_template_task_lines(&self.offboarding_text),
                attributes: template
                    .map(|found| found.definition.attributes.clone())
                    .unwrap_or_default(),
            },
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatePublishDraft {
    pub req: HoldingTemplatePublish,
    pub key: String,
}

pub fn plan_holding_template_publish(
    current: &Option<HoldingTemplatePublishDraft>,
    template: Option<&HoldingTemplate>,
    form: &HoldingTemplateForm,
) -> Option<HoldingTemplatePublishDraft> {
    let req = form.request(template)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-holding-template-publish")?;
    Some(HoldingTemplatePublishDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoldingTemplatePreviewForm {
    pub reason: String,
}

impl HoldingTemplatePreviewForm {
    pub fn error(&self) -> Option<String> {
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter a preview reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }

    pub fn request(&self, template: &HoldingTemplate) -> Option<HoldingTemplatePreview> {
        if !self.ok() || template.version < 1 {
            return None;
        }
        Some(HoldingTemplatePreview {
            template_id: template.id.clone(),
            revision: template.version,
            reason: self.reason.trim().to_owned(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplatePreviewDraft {
    pub req: HoldingTemplatePreview,
    pub key: String,
}

pub fn plan_holding_template_preview(
    current: &Option<HoldingTemplatePreviewDraft>,
    template: &HoldingTemplate,
    form: &HoldingTemplatePreviewForm,
) -> Option<HoldingTemplatePreviewDraft> {
    let req = form.request(template)?;
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-holding-template-preview")?;
    Some(HoldingTemplatePreviewDraft { req, key })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HoldingTemplateAdoptForm {
    pub reason: String,
}

impl HoldingTemplateAdoptForm {
    pub fn error(&self) -> Option<String> {
        if !(3..=1000).contains(&self.reason.trim().chars().count()) {
            return Some("Enter an adopt reason between 3 and 1000 characters.".to_owned());
        }
        None
    }

    pub fn ok(&self) -> bool {
        self.error().is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoldingTemplateAdoptDraft {
    pub req: HoldingTemplateAdopt,
    pub key: String,
}

pub fn plan_holding_template_adopt(
    current: &Option<HoldingTemplateAdoptDraft>,
    preview_draft: &HoldingTemplatePreviewDraft,
    preview: &HoldingTemplateAdopted,
    form: &HoldingTemplateAdoptForm,
) -> Option<HoldingTemplateAdoptDraft> {
    if !form.ok() || !run_digest_ok(preview.preview_token.trim()) {
        return None;
    }
    let req = HoldingTemplateAdopt {
        template_id: preview_draft.req.template_id.clone(),
        revision: preview_draft.req.revision,
        reason: form.reason.trim().to_owned(),
        preview_token: preview.preview_token.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.req == req && key_ok(&held.key) {
            return Some(held.clone());
        }
    }
    let key = mint_key_for("people-holding-template-adopt")?;
    Some(HoldingTemplateAdoptDraft { req, key })
}

fn holding_template_detail(template: &HoldingTemplate) -> Element {
    let adopted = match template.adopted_version {
        Some(version) => format!("Company uses v{version}"),
        None => "Not adopted".to_owned(),
    };
    let onboarding = template.definition.onboarding_tasks.join(", ");
    let offboarding = template.definition.offboarding_tasks.join(", ");
    let fields = template
        .definition
        .attributes
        .iter()
        .map(|field| field.label.clone())
        .collect::<Vec<_>>()
        .join(", ");
    rsx! {
        dl { class: "ppl-fields",
            div { class: "ppl-field", dt { "Name" } dd { "{template.name} · v{template.version}" } }
            div { class: "ppl-field", dt { "Adoption" } dd { "{adopted}" } }
            div { class: "ppl-field", dt { "Onboarding tasks" } dd { if onboarding.is_empty() { "None" } else { "{onboarding}" } } }
            div { class: "ppl-field", dt { "Offboarding tasks" } dd { if offboarding.is_empty() { "None" } else { "{offboarding}" } } }
            div { class: "ppl-field", dt { "Shared fields" } dd { if fields.is_empty() { "None" } else { "{fields}" } } }
        }
    }
}

#[allow(non_snake_case)]
pub fn HoldingTemplatesList(port: Arc<dyn PeoplePort>, holding_slug: String) -> Element {
    let mut scope_sig = use_signal(|| port_scope(&port));
    let scope_now = port_scope(&port);
    let first = port.clone();
    let loaded = use_resource(move || {
        let p = first.clone();
        async move { let fetched = *scope_sig.read(); (fetched, p.get_holding_templates().await) }
    });
    let mut selected = use_signal(String::new);
    let mut edit_id = use_signal(String::new);
    let mut p_name = use_signal(String::new);
    let mut p_onboard = use_signal(String::new);
    let mut p_offboard = use_signal(String::new);
    let mut p_reason = use_signal(String::new);
    let mut p_held = use_signal(|| None::<HoldingTemplatePublishDraft>);
    let mut p_note = use_signal(String::new);
    let mut pv_reason = use_signal(String::new);
    let mut pv_held = use_signal(|| None::<HoldingTemplatePreviewDraft>);
    let mut pv_note = use_signal(String::new);
    let mut ad_reason = use_signal(String::new);
    let mut ad_held = use_signal(|| None::<HoldingTemplateAdoptDraft>);
    let mut ad_note = use_signal(String::new);
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now);
        p_held.set(None);
        pv_held.set(None);
        ad_held.set(None);
    }
    let second = port.clone();
    let p_sent = use_resource(move || {
        let p = second.clone();
        async move {
            let _ = *scope_sig.read();
            match p_held.read().clone() {
                Some(draft) => {
                    let result = p.publish_holding_template(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let third = port.clone();
    let pv_sent = use_resource(move || {
        let p = third.clone();
        async move {
            let _ = *scope_sig.read();
            match pv_held.read().clone() {
                Some(draft) => {
                    let result = p.preview_holding_template(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let fourth = port.clone();
    let ad_sent = use_resource(move || {
        let p = fourth.clone();
        async move {
            let _ = *scope_sig.read();
            match ad_held.read().clone() {
                Some(draft) => {
                    let result = p.adopt_holding_template(&draft.req, &draft.key).await;
                    Some((draft, result))
                }
                None => None,
            }
        }
    });
    let got = loaded.read();
    let data_now = match scoped_view((*got).as_ref(), scope_now) {
        View::Ready(found) => Some(found.clone()),
        _ => None,
    };
    let can_publish_now = data_now
        .as_ref()
        .map(can_publish_holding_template)
        .unwrap_or(false);
    let can_adopt_now = data_now.as_ref().map(|found| found.can_adopt).unwrap_or(false);
    let selected_text = selected.read().clone();
    let selected_template = data_now
        .as_ref()
        .and_then(|found| selected_holding_template(found, &selected_text))
        .cloned();
    let edit_text = edit_id.read().clone();
    let edit_template = data_now
        .as_ref()
        .and_then(|found| selected_holding_template(found, &edit_text))
        .cloned();
    let p_held_now = p_held.read().clone();
    let p_paired = (*p_sent.read()).clone().flatten();
    let p_result = match (&p_paired, &p_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let p_busy = p_held_now.is_some() && p_result.is_none();
    let p_done = match &p_result {
        Some(Ok(done)) => Some(format!("Published · {} · v{}", done.id, done.version)),
        _ => None,
    };
    let p_call_error = match &p_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let pv_held_now = pv_held.read().clone();
    let pv_paired = (*pv_sent.read()).clone().flatten();
    let pv_result = match (&pv_paired, &pv_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let pv_busy = pv_held_now.is_some() && pv_result.is_none();
    let pv_preview_now = match &pv_result {
        Some(Ok(done)) => Some(done.clone()),
        _ => None,
    };
    let pv_call_error = match &pv_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let ad_held_now = ad_held.read().clone();
    let ad_paired = (*ad_sent.read()).clone().flatten();
    let ad_result = match (&ad_paired, &ad_held_now) {
        (Some((draft, result)), Some(held_draft)) if draft == held_draft => Some(result.clone()),
        _ => None,
    };
    let ad_busy = ad_held_now.is_some() && ad_result.is_none();
    let ad_done = match &ad_result {
        Some(Ok(done)) => Some(format!("Adopted for this Company · {}", done.message)),
        _ => None,
    };
    let ad_call_error = match &ad_result {
        Some(Err(error)) => Some(error_line(error)),
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = loaded;
        r.restart();
    });
    let submit_publish = {
        let sent_res = p_sent;
        let edit_snap = edit_template.clone();
        let allowed = can_publish_now;
        Callback::new(move |_: ()| {
            if !allowed {
                return;
            }
            if p_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            p_note.set(String::new());
            let form = HoldingTemplateForm {
                name: p_name.read().clone(),
                onboarding_text: p_onboard.read().clone(),
                offboarding_text: p_offboard.read().clone(),
                reason: p_reason.read().clone(),
            };
            let held_now = p_held.read().clone();
            match plan_holding_template_publish(&held_now, edit_snap.as_ref(), &form) {
                Some(draft) => {
                    let paired = (*sent_res.read()).clone().flatten();
                    let replacing = held_now.as_ref() != Some(&draft);
                    if !submit_blocked(&paired, &held_now, replacing) {
                        let same = !replacing;
                        p_held.set(Some(draft));
                        if same {
                            let mut r = sent_res;
                            r.restart();
                        }
                    }
                }
                None => {
                    p_note.set(
                        form.error()
                            .unwrap_or_else(|| "Review this template and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_preview = {
        let sent_res = pv_sent;
        let template_snap = selected_template.clone();
        let data_snap = data_now.clone();
        Callback::new(move |_: ()| {
            if pv_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            pv_note.set(String::new());
            let (Some(found), Some(template)) = (data_snap.clone(), template_snap.clone())
            else {
                return;
            };
            if !can_preview_holding_template(&found, &template) {
                pv_note.set("Your role cannot preview this template for adoption.".to_owned());
                return;
            }
            let form = HoldingTemplatePreviewForm {
                reason: pv_reason.read().clone(),
            };
            let held_now = pv_held.read().clone();
            match plan_holding_template_preview(&held_now, &template, &form) {
                Some(draft) => {
                    let paired = (*sent_res.read()).clone().flatten();
                    let replacing = held_now.as_ref() != Some(&draft);
                    if !submit_blocked(&paired, &held_now, replacing) {
                        let same = !replacing;
                        ad_held.set(None);
                        ad_note.set(String::new());
                        pv_held.set(Some(draft));
                        if same {
                            let mut r = sent_res;
                            r.restart();
                        }
                    }
                }
                None => {
                    pv_note.set(
                        form.error()
                            .unwrap_or_else(|| "Review this template and try again.".to_owned()),
                    );
                }
            }
        })
    };
    let submit_adopt = {
        let sent_res = ad_sent;
        let draft_snap = pv_held_now.clone();
        let preview_snap = pv_preview_now.clone();
        let data_snap = data_now.clone();
        let template_snap = selected_template.clone();
        Callback::new(move |_: ()| {
            if ad_held.read().is_some() && (*sent_res.read()).is_none() {
                return;
            }
            ad_note.set(String::new());
            let (Some(draft), Some(preview)) = (draft_snap.clone(), preview_snap.clone())
            else {
                ad_note.set("Preview this template again before adopting.".to_owned());
                return;
            };
            let (Some(found), Some(template)) = (data_snap.clone(), template_snap.clone())
            else {
                ad_note.set("Preview this template again before adopting.".to_owned());
                return;
            };
            if template.id != draft.req.template_id || template.version != draft.req.revision {
                ad_note.set("Preview this template again before adopting.".to_owned());
                return;
            }
            if !can_adopt_holding_template(&found, &template, &preview) {
                ad_note.set(
                    "Your role cannot adopt Holding templates for this Company.".to_owned(),
                );
                return;
            }
            let form = HoldingTemplateAdoptForm {
                reason: ad_reason.read().clone(),
            };
            let held_now = ad_held.read().clone();
            match plan_holding_template_adopt(&held_now, &draft, &preview, &form) {
                Some(adopt_draft) => {
                    let paired = (*sent_res.read()).clone().flatten();
                    let replacing = held_now.as_ref() != Some(&adopt_draft);
                    if !submit_blocked(&paired, &held_now, replacing) {
                        let same = !replacing;
                        ad_held.set(Some(adopt_draft));
                        if same {
                            let mut r = sent_res;
                            r.restart();
                        }
                    }
                }
                None => {
                    ad_note.set(
                        form.error()
                            .unwrap_or_else(|| "Preview this template again before adopting.".to_owned()),
                    );
                }
            }
        })
    };
    let open_template = Callback::new(move |id: String| {
        selected.set(id);
        pv_held.set(None);
        pv_note.set(String::new());
        ad_held.set(None);
        ad_note.set(String::new());
    });
    let edit_template_open = {
        let data_snap = data_now.clone();
        Callback::new(move |id: String| {
            let Some(found) = data_snap.clone() else {
                return;
            };
            let Some(template) = selected_holding_template(&found, &id) else {
                return;
            };
            let form = HoldingTemplateForm::from_template(template);
            edit_id.set(id);
            p_name.set(form.name);
            p_onboard.set(form.onboarding_text);
            p_offboard.set(form.offboarding_text);
            p_reason.set(form.reason);
            p_held.set(None);
            p_note.set(String::new());
        })
    };
    let new_template = Callback::new(move |_: ()| {
        edit_id.set(String::new());
        p_name.set(String::new());
        p_onboard.set(String::new());
        p_offboard.set(String::new());
        p_reason.set(String::new());
        p_held.set(None);
        p_note.set(String::new());
    });
    let p_name_text = p_name.read().clone();
    let p_onboard_text = p_onboard.read().clone();
    let p_offboard_text = p_offboard.read().clone();
    let p_reason_text = p_reason.read().clone();
    let p_note_text = p_note.read().clone();
    let pv_reason_text = pv_reason.read().clone();
    let pv_note_text = pv_note.read().clone();
    let ad_reason_text = ad_reason.read().clone();
    let ad_note_text = ad_note.read().clone();
    let rows_now = data_now
        .as_ref()
        .map(holding_template_rows)
        .unwrap_or_default();
    let preview_allowed_now = match (&data_now, &selected_template) {
        (Some(found), Some(template)) => can_preview_holding_template(found, template),
        _ => false,
    };
    let adopt_allowed_now = match (&data_now, &selected_template, &pv_preview_now) {
        (Some(found), Some(template), Some(preview)) => {
            can_adopt_holding_template(found, template, preview)
        }
        _ => false,
    };
    let preview_onboard_text = pv_preview_now
        .as_ref()
        .map(|preview| preview.onboarding_tasks.join(", "))
        .unwrap_or_default();
    let preview_offboard_text = pv_preview_now
        .as_ref()
        .map(|preview| preview.offboarding_tasks.join(", "))
        .unwrap_or_default();
    let preview_fields_text = pv_preview_now
        .as_ref()
        .map(|preview| preview.attributes.join(", "))
        .unwrap_or_default();
    rsx! {
        div { class: "ppl-root",
            style { "{CSS}" }
            {head("Holding HR templates", &holding_slug)}
            section { class: "ppl-card", aria_label: "Holding HR templates",
                h2 { class: "ppl-h2", "Holding HR templates" }
                p { class: "ppl-muted", "Holding templates carry onboarding and offboarding tasks and shared person fields. Publishing needs the roles-manage permission. Adopting a template for this Company needs organization-manage and a fresh preview first." }
                match scoped_view((*got).as_ref(), scope_now) {
                    View::Wait => rsx! { p { class: "ppl-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(_) => rsx! {
                        if let Some(found) = &data_now {
                            if found.templates.is_empty() {
                                div { class: "ppl-empty",
                                    p { class: "ppl-empty-title", "No Holding templates yet" }
                                    p { class: "ppl-muted", "Published Holding templates in your scope will appear here." }
                                }
                            }
                            div { class: "ppl-rows",
                                for row in rows_now.clone() {
                                    div { key: "{row.id}", class: "ppl-row",
                                        span {
                                            span { class: "ppl-row-title", "{row.title}" }
                                            span { class: "ppl-row-sub", "{row.sub}" }
                                        }
                                        span { class: "ppl-row-amount", "{row.amount}" }
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: {
                                                let row_id = row.id.clone();
                                                move |_| open_template.call(row_id.clone())
                                            },
                                            "Open"
                                        }
                                        if can_publish_now {
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                onclick: {
                                                    let row_id = row.id.clone();
                                                    move |_| edit_template_open.call(row_id.clone())
                                                },
                                                "Edit"
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(template) = &selected_template {
                                {holding_template_detail(template)}
                                h3 { class: "ppl-h2", "Preview adoption" }
                                if !can_adopt_now {
                                    p { class: "ppl-muted", "Your role cannot adopt Holding templates for this Company." }
                                } else if !preview_allowed_now {
                                    p { class: "ppl-muted", "This template has shared fields. Previewing and adopting it also needs the roles-manage permission." }
                                } else {
                                    div { class: "ppl-filters",
                                        div { class: "ppl-filter",
                                            label { class: "ppl-label", r#for: "ppl-htemplate-preview-reason", "Preview reason" }
                                            input {
                                                id: "ppl-htemplate-preview-reason",
                                                class: "ppl-input",
                                                r#type: "text",
                                                value: "{pv_reason_text}",
                                                oninput: move |event| pv_reason.set(event.value()),
                                            }
                                        }
                                    }
                                    if !pv_note_text.is_empty() {
                                        p { class: "ppl-error", role: "alert", "{pv_note_text}" }
                                    }
                                    if let Some(text) = pv_call_error {
                                        p { class: "ppl-error", role: "alert", "{text}" }
                                    }
                                    div { class: "ppl-form-actions",
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            disabled: pv_busy,
                                            onclick: move |_| submit_preview.call(()),
                                            if pv_busy { "Previewing…" } else { "Preview adoption" }
                                        }
                                    }
                                }
                                if let Some(preview) = &pv_preview_now {
                                    h3 { class: "ppl-h2", "Review Company adoption" }
                                    p { class: "ppl-muted", "{preview.message}" }
                                    dl { class: "ppl-fields",
                                        div { class: "ppl-field", dt { "Onboarding tasks" } dd { "{preview_onboard_text}" } }
                                        div { class: "ppl-field", dt { "Offboarding tasks" } dd { "{preview_offboard_text}" } }
                                        div { class: "ppl-field", dt { "Shared fields" } dd { "{preview_fields_text}" } }
                                    }
                                    if adopt_allowed_now {
                                        div { class: "ppl-filters",
                                            div { class: "ppl-filter",
                                                label { class: "ppl-label", r#for: "ppl-htemplate-adopt-reason", "Adopt reason" }
                                                input {
                                                    id: "ppl-htemplate-adopt-reason",
                                                    class: "ppl-input",
                                                    r#type: "text",
                                                    value: "{ad_reason_text}",
                                                    oninput: move |event| ad_reason.set(event.value()),
                                                }
                                            }
                                        }
                                        if !ad_note_text.is_empty() {
                                            p { class: "ppl-error", role: "alert", "{ad_note_text}" }
                                        }
                                        if let Some(text) = ad_done {
                                            p { class: "ppl-muted", role: "status", "{text}" }
                                            button {
                                                class: "ppl-btn ppl-btn-ghost",
                                                onclick: move |_| retry_list.call(()),
                                                "Reload templates"
                                            }
                                        }
                                        if let Some(text) = ad_call_error {
                                            p { class: "ppl-error", role: "alert", "{text}" }
                                        }
                                        div { class: "ppl-form-actions",
                                            button {
                                                class: "ppl-btn",
                                                disabled: ad_busy,
                                                onclick: move |_| submit_adopt.call(()),
                                                if ad_busy { "Adopting…" } else { "Adopt for Company" }
                                            }
                                        }
                                    } else {
                                        p { class: "ppl-muted", "Preview this template again before adopting." }
                                    }
                                }
                            }
                            h3 { class: "ppl-h2",
                                if edit_text.is_empty() { "Create a Holding template" } else { "Publish a new revision" }
                            }
                            if !can_publish_now {
                                p { class: "ppl-muted", "Your role cannot publish Holding templates." }
                            } else {
                                div { class: "ppl-filters",
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-htemplate-name", "Name" }
                                        input {
                                            id: "ppl-htemplate-name",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{p_name_text}",
                                            oninput: move |event| p_name.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-filter",
                                        label { class: "ppl-label", r#for: "ppl-htemplate-reason", "Publish reason" }
                                        input {
                                            id: "ppl-htemplate-reason",
                                            class: "ppl-input",
                                            r#type: "text",
                                            value: "{p_reason_text}",
                                            oninput: move |event| p_reason.set(event.value()),
                                        }
                                    }
                                }
                                div { class: "ppl-fields",
                                    div { class: "ppl-field",
                                        label { class: "ppl-label", r#for: "ppl-htemplate-onboarding", "Onboarding tasks" }
                                        textarea {
                                            id: "ppl-htemplate-onboarding",
                                            class: "ppl-input ppl-textarea",
                                            value: "{p_onboard_text}",
                                            placeholder: "One task per line",
                                            oninput: move |event| p_onboard.set(event.value()),
                                        }
                                    }
                                    div { class: "ppl-field",
                                        label { class: "ppl-label", r#for: "ppl-htemplate-offboarding", "Offboarding tasks" }
                                        textarea {
                                            id: "ppl-htemplate-offboarding",
                                            class: "ppl-input ppl-textarea",
                                            value: "{p_offboard_text}",
                                            placeholder: "One task per line",
                                            oninput: move |event| p_offboard.set(event.value()),
                                        }
                                    }
                                }
                                if !p_note_text.is_empty() {
                                    p { class: "ppl-error", role: "alert", "{p_note_text}" }
                                }
                                if let Some(text) = p_done {
                                    p { class: "ppl-muted", role: "status", "{text}" }
                                    button {
                                        class: "ppl-btn ppl-btn-ghost",
                                        onclick: move |_| retry_list.call(()),
                                        "Reload templates"
                                    }
                                }
                                if let Some(text) = p_call_error {
                                    p { class: "ppl-error", role: "alert", "{text}" }
                                }
                                div { class: "ppl-form-actions",
                                    button {
                                        class: "ppl-btn",
                                        disabled: p_busy,
                                        onclick: move |_| submit_publish.call(()),
                                        if p_busy { "Publishing…" } else { "Publish template" }
                                    }
                                    if !edit_text.is_empty() {
                                        button {
                                            class: "ppl-btn ppl-btn-ghost",
                                            onclick: move |_| new_template.call(()),
                                            "Create new instead"
                                        }
                                    }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod holding_template_tests {
    use super::*;
    use crate::port::{
        HoldingTemplate, HoldingTemplateAdopted, HoldingTemplateDefinition, HoldingTemplatesData,
        key_ok,
    };

    fn field() -> crate::port::HoldingTemplateField {
        crate::port::HoldingTemplateField {
            key: "work_email".to_owned(),
            label: "Work email".to_owned(),
            help: String::new(),
            target: "person".to_owned(),
            field_type: "text".to_owned(),
            required: false,
            options: Vec::new(),
            archived: false,
            owner_role: None,
            read_roles: None,
            write_roles: None,
            branch_override: None,
        }
    }

    fn template(with_field: bool) -> HoldingTemplate {
        HoldingTemplate {
            id: "tpl-1".to_owned(),
            name: "Standard HR".to_owned(),
            version: 2,
            definition: HoldingTemplateDefinition {
                onboarding_tasks: vec!["Welcome aboard".to_owned()],
                offboarding_tasks: vec!["Return badge".to_owned()],
                attributes: if with_field { vec![field()] } else { Vec::new() },
            },
            adopted_version: Some(1),
        }
    }

    fn data(can_publish: bool, can_adopt: bool, with_field: bool) -> HoldingTemplatesData {
        HoldingTemplatesData {
            templates: vec![template(with_field)],
            can_publish,
            can_adopt,
        }
    }

    fn previewed(token: &str) -> HoldingTemplateAdopted {
        HoldingTemplateAdopted {
            preview_token: token.to_owned(),
            onboarding_tasks: vec!["Welcome aboard".to_owned()],
            offboarding_tasks: Vec::new(),
            attributes: vec!["Work email".to_owned()],
            message: "Existing values are retained.".to_owned(),
        }
    }

    #[test]
    fn holding_template_gates_match_server_roles() {
        let plain = template(false);
        let shared = template(true);
        assert!(can_publish_holding_template(&data(true, false, false)));
        assert!(!can_publish_holding_template(&data(false, true, false)));
        assert!(!can_preview_holding_template(&data(true, false, false), &plain));
        assert!(can_preview_holding_template(&data(false, true, false), &plain));
        assert!(!can_preview_holding_template(&data(false, true, true), &shared));
        assert!(can_preview_holding_template(&data(true, true, true), &shared));
        let token = "a".repeat(64);
        assert!(can_adopt_holding_template(
            &data(false, true, false),
            &plain,
            &previewed(&token)
        ));
        assert!(!can_adopt_holding_template(
            &data(false, false, false),
            &plain,
            &previewed(&token)
        ));
        assert!(!can_adopt_holding_template(
            &data(false, true, false),
            &plain,
            &previewed("short-token")
        ));
        assert!(!can_adopt_holding_template(
            &data(false, true, true),
            &shared,
            &previewed(&token)
        ));
    }

    #[test]
    fn holding_template_form_new_and_edit_requests() {
        let form = HoldingTemplateForm {
            name: " Standard HR ".to_owned(),
            onboarding_text: " Welcome aboard \n\nSet up accounts\n".to_owned(),
            offboarding_text: String::new(),
            reason: "Seed the template".to_owned(),
        };
        assert!(form.error().is_none());
        let req = form.request(None).expect("new request");
        assert_eq!(req.id, None);
        assert_eq!(req.expected_version, 0);
        assert_eq!(req.name, "Standard HR");
        assert_eq!(
            req.definition.onboarding_tasks,
            vec!["Welcome aboard".to_owned(), "Set up accounts".to_owned()]
        );
        assert!(req.definition.attributes.is_empty());

        let existing = template(true);
        let edit_form = HoldingTemplateForm::from_template(&existing);
        assert_eq!(edit_form.name, "Standard HR");
        assert_eq!(edit_form.onboarding_text, "Welcome aboard");
        let mut edit_form = edit_form;
        edit_form.reason = "Publish the next revision".to_owned();
        let req = edit_form.request(Some(&existing)).expect("edit request");
        assert_eq!(req.id.as_deref(), Some("tpl-1"));
        assert_eq!(req.expected_version, 2);
        assert_eq!(req.definition.attributes.len(), 1);
        assert_eq!(req.definition.attributes[0].key, "work_email");
        assert_eq!(
            req.definition.offboarding_tasks,
            vec!["Return badge".to_owned()]
        );
    }

    #[test]
    fn holding_template_form_rejects_bounds() {
        let base = HoldingTemplateForm {
            name: "Standard HR".to_owned(),
            onboarding_text: "Welcome aboard".to_owned(),
            offboarding_text: String::new(),
            reason: "Seed the template".to_owned(),
        };
        let mut short_name = base.clone();
        short_name.name = "x".to_owned();
        assert!(short_name.error().is_some());
        assert!(short_name.request(None).is_none());
        let mut short_reason = base.clone();
        short_reason.reason = "no".to_owned();
        assert!(short_reason.error().is_some());
        let mut short_task = base.clone();
        short_task.onboarding_text = "x".to_owned();
        assert!(short_task.error().is_some());
        let mut many_tasks = base;
        many_tasks.onboarding_text = "Task one two\n".repeat(51);
        assert!(many_tasks.error().is_some());
    }

    #[test]
    fn holding_template_publish_plan_replay_and_remint() {
        let form = HoldingTemplateForm {
            name: "Standard HR".to_owned(),
            onboarding_text: "Welcome aboard".to_owned(),
            offboarding_text: String::new(),
            reason: "Seed the template".to_owned(),
        };
        let first = plan_holding_template_publish(&None, None, &form).expect("publish plan");
        assert!(key_ok(&first.key));
        let again = plan_holding_template_publish(&Some(first.clone()), None, &form)
            .expect("publish replay");
        assert_eq!(again.key, first.key);
        let mut changed = form.clone();
        changed.name = "Standard People".to_owned();
        let reminted = plan_holding_template_publish(&Some(first.clone()), None, &changed)
            .expect("publish reminted");
        assert_ne!(reminted.key, first.key);
        let mut invalid = form;
        invalid.name = "x".to_owned();
        assert!(plan_holding_template_publish(&None, None, &invalid).is_none());
    }

    #[test]
    fn holding_template_preview_and_adopt_plans() {
        let existing = template(true);
        let preview_form = HoldingTemplatePreviewForm {
            reason: "Review Holding template adoption".to_owned(),
        };
        let preview_req = preview_form.request(&existing).expect("preview request");
        assert_eq!(preview_req.template_id, "tpl-1");
        assert_eq!(preview_req.revision, 2);
        let draft = plan_holding_template_preview(&None, &existing, &preview_form)
            .expect("preview plan");
        assert!(key_ok(&draft.key));
        let again = plan_holding_template_preview(&Some(draft.clone()), &existing, &preview_form)
            .expect("preview replay");
        assert_eq!(again.key, draft.key);
        let mut changed_reason = preview_form.clone();
        changed_reason.reason = "Review the newer adoption".to_owned();
        let reminted = plan_holding_template_preview(&Some(draft.clone()), &existing, &changed_reason)
            .expect("preview reminted");
        assert_ne!(reminted.key, draft.key);
        assert!(plan_holding_template_preview(
            &None,
            &existing,
            &HoldingTemplatePreviewForm {
                reason: "no".to_owned()
            }
        )
        .is_none());

        let token = "a".repeat(64);
        let adopt_form = HoldingTemplateAdoptForm {
            reason: "Adopt reviewed Holding template".to_owned(),
        };
        let adopt = plan_holding_template_adopt(&None, &draft, &previewed(&token), &adopt_form)
            .expect("adopt plan");
        assert!(key_ok(&adopt.key));
        assert_eq!(adopt.req.template_id, "tpl-1");
        assert_eq!(adopt.req.revision, 2);
        assert_eq!(adopt.req.preview_token, token);
        let replay = plan_holding_template_adopt(
            &Some(adopt.clone()),
            &draft,
            &previewed(&token),
            &adopt_form,
        )
        .expect("adopt replay");
        assert_eq!(replay.key, adopt.key);
        let mut changed_adopt = adopt_form.clone();
        changed_adopt.reason = "Adopt after the second review".to_owned();
        let reminted = plan_holding_template_adopt(
            &Some(adopt.clone()),
            &draft,
            &previewed(&token),
            &changed_adopt,
        )
        .expect("adopt reminted");
        assert_ne!(reminted.key, adopt.key);
        assert!(plan_holding_template_adopt(
            &None,
            &draft,
            &previewed("short-token"),
            &adopt_form
        )
        .is_none());
        assert!(plan_holding_template_adopt(
            &None,
            &draft,
            &previewed(&token),
            &HoldingTemplateAdoptForm {
                reason: "no".to_owned()
            }
        )
        .is_none());
    }

    #[test]
    fn holding_template_rows_and_selection() {
        let found = data(true, true, true);
        let rows = holding_template_rows(&found);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "tpl-1");
        assert_eq!(rows[0].title, "Standard HR · v2");
        assert_eq!(rows[0].sub, "Company uses v1 · 1 shared fields");
        assert_eq!(rows[0].amount, "record v2");
        assert_eq!(
            selected_holding_template(&found, "tpl-1").map(|item| item.id.as_str()),
            Some("tpl-1")
        );
        assert!(selected_holding_template(&found, "tpl-9").is_none());
        let not_adopted = HoldingTemplatesData {
            templates: vec![HoldingTemplate {
                adopted_version: None,
                ..template(false)
            }],
            can_publish: false,
            can_adopt: false,
        };
        assert_eq!(
            holding_template_rows(&not_adopted)[0].sub,
            "Not adopted · 0 shared fields"
        );
    }
}
