use std::sync::Arc;

use dioxus::prelude::*;

use crate::attempt::{
    Attempt, AttemptPlan, Draft, View, attempt_plan, blocked_text, can_send_another,
    effective_view, fail_campaign, fail_hint, fail_reload, held_attempt, held_draft_for,
    stash_draft, stash_held, uncertain_text, unstash_draft, unstash_held, version_altered,
};
#[cfg(target_arch = "wasm32")]
use crate::guard::poll_leave;
use crate::guard::{
    guard_focus_script, guard_go_script, guard_install_script, guard_js, guard_keep_focus_script,
    guard_keep_script, guard_remove_script, guard_script, leave_guard, leave_text, leave_trap,
    mint_key,
};
use crate::port::{
    Config, Field, FormError, FormPort, Presentation, Receipt, Submission, usable_campaign,
    usable_source,
};
use crate::presentation::{
    CSS, approved_lines, error_focus, intro_text, invalid_fields, media_url, show_approved,
};

pub fn loaded_for<'a>(
    config: &Config,
    loaded: Option<&'a (Config, Result<Presentation, FormError>)>,
) -> Option<&'a Result<Presentation, FormError>> {
    match loaded {
        Some((loaded_config, result)) if loaded_config == config => Some(result),
        _ => None,
    }
}

pub fn port_changed(current: &Arc<dyn FormPort>, next: &Arc<dyn FormPort>) -> bool {
    !Arc::ptr_eq(current, next)
}

pub type LoadedFlight = (
    u64,
    Arc<dyn FormPort>,
    Config,
    Result<Presentation, FormError>,
);

pub fn loaded_for_port<'a>(
    generation: u64,
    port: &Arc<dyn FormPort>,
    config: &Config,
    loaded: Option<&'a LoadedFlight>,
) -> Option<&'a Result<Presentation, FormError>> {
    match loaded {
        Some((flight_generation, flight_port, flight_config, result))
            if *flight_generation == generation
                && Arc::ptr_eq(flight_port, port)
                && flight_config == config =>
        {
            Some(result)
        }
        _ => None,
    }
}

pub type SubmitFlight = (
    u64,
    Arc<dyn FormPort>,
    Option<Attempt>,
    Result<Option<Receipt>, FormError>,
);

pub fn submit_for<'a>(
    generation: u64,
    port: &Arc<dyn FormPort>,
    attempt: Option<&Attempt>,
    tagged: Option<&'a SubmitFlight>,
) -> Option<&'a Result<Option<Receipt>, FormError>> {
    match tagged {
        Some((flight_generation, flight_port, Some(flight_attempt), result))
            if *flight_generation == generation
                && Arc::ptr_eq(flight_port, port)
                && attempt == Some(flight_attempt) =>
        {
            Some(result)
        }
        _ => None,
    }
}

pub fn route_live(
    live_config: &Config,
    route_config: &Config,
    live_port: &Arc<dyn FormPort>,
    route_port: &Arc<dyn FormPort>,
) -> bool {
    live_config == route_config && Arc::ptr_eq(live_port, route_port)
}

#[allow(non_snake_case)]
pub fn PublicForm(port: Arc<dyn FormPort>, config: Config) -> Element {
    let mut live_config = use_signal(|| config.clone());
    let mut live_port = use_signal(|| port.clone());
    let mut load_gen = use_signal(|| 0u64);
    let mut submit_gen = use_signal(|| 0u64);
    let loaded = use_resource(move || async move {
        let p = live_port.read().clone();
        let c = live_config.read().clone();
        let generation = *load_gen.read();
        let got = p.load(&c);
        (generation, p, c, got)
    });
    let mut attempt = use_signal(|| None::<Attempt>);
    let mut local_error = use_signal(|| None::<(Option<Field>, FormError)>);
    let mut contact_name = use_signal(String::new);
    let mut contact_detail = use_signal(String::new);
    let mut brief = use_signal(String::new);
    let mut consent = use_signal(|| false);
    let mut edits = use_signal(|| 0u64);
    let mut pending = use_signal(|| false);
    let mut guard_sent = use_signal(|| None::<bool>);
    let mut held = use_signal(Vec::<Attempt>::new);
    let mut drafts = use_signal(Vec::<Draft>::new);
    let mut held_error = use_signal(|| None::<FormError>);
    let mut drop_campaign = use_signal(|| false);
    let mut leave_dest = use_signal(|| None::<String>);
    let leave_focus = use_signal(|| 0usize);
    let last_focus = use_signal(|| "frm-name");
    use_resource(move || {
        let destination = leave_dest;
        async move {
            #[cfg(target_arch = "wasm32")]
            poll_leave(destination).await;
            #[cfg(not(target_arch = "wasm32"))]
            {
                let _ = destination;
                std::future::pending::<()>().await;
            }
        }
    });
    let submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            let generation = *submit_gen.read();
            let want = attempt.read().clone();
            let hold = held_error.read().is_some() && !*pending.peek();
            if hold {
                return (generation, p, want, Ok(None));
            }
            match want {
                Some(sent) => {
                    let outcome = p
                        .submit(&sent.config, sent.form_version, &sent.submission, &sent.key)
                        .map(Some);
                    (generation, p, Some(sent), outcome)
                }
                None => (generation, p, None, Ok(None)),
            }
        }
    });
    use_effect(move || {
        let settled = matches!(
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            Some(Ok(Some(_))) | Some(Err(_))
        );
        if settled && *pending.read() {
            pending.set(false);
        }
        if settled
            && matches!(
                effective_view(
                    attempt.read().as_ref(),
                    submit_for(
                        *submit_gen.read(),
                        &live_port.read(),
                        attempt.read().as_ref(),
                        (*submit.read()).as_ref(),
                    ),
                    *edits.read(),
                    held_error.read().as_ref(),
                ),
                View::Recorded(_, true)
            )
            && leave_dest.read().is_some()
        {
            leave_dest.set(None);
            guard_js(guard_keep_script());
        }
    });
    let mut focus_seen = use_signal(|| None::<String>);
    use_effect(move || {
        let view_now = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let target = error_focus(local_error.read().as_ref(), &view_now);
        let seen = focus_seen.read().clone();
        match target {
            Some((id, signature)) if seen.as_deref() != Some(signature.as_str()) => {
                focus_seen.set(Some(signature));
                guard_js(&guard_focus_script(id));
            }
            None if seen.is_some() => focus_seen.set(None),
            _ => {}
        }
    });
    use_effect(move || {
        let active = leave_guard(
            *edits.read(),
            &effective_view(
                attempt.read().as_ref(),
                submit_for(
                    *submit_gen.read(),
                    &live_port.read(),
                    attempt.read().as_ref(),
                    (*submit.read()).as_ref(),
                ),
                *edits.read(),
                held_error.read().as_ref(),
            ),
        );
        if *guard_sent.read() != Some(active) {
            if guard_sent.read().is_none() {
                guard_js(guard_install_script());
            }
            guard_js(guard_script(active));
            guard_sent.set(Some(active));
        }
    });
    use_drop(|| guard_js(guard_remove_script()));
    let config_changed = *live_config.read() != config;
    if config_changed {
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        if let Some(hold) = &hold {
            let mut list = held.read().clone();
            stash_held(&mut list, hold.clone());
            held.set(list);
        }
        if let Some(draft) = held_draft_for(
            &now_view,
            &Draft {
                config: live_config.read().clone(),
                contact_name: contact_name.read().clone(),
                contact_detail: contact_detail.read().clone(),
                brief: brief.read().clone(),
                consent: *consent.read(),
                edits: *edits.read(),
            },
            hold.as_ref(),
        ) {
            let mut list = drafts.read().clone();
            stash_draft(&mut list, draft);
            drafts.set(list);
        }
        live_config.set(config.clone());
        attempt.set(None);
        local_error.set(None);
        contact_name.set(String::new());
        contact_detail.set(String::new());
        brief.set(String::new());
        consent.set(false);
        edits.set(0);
        pending.set(false);
        held_error.set(None);
        drop_campaign.set(false);
        leave_dest.set(None);
        let back = {
            let mut list = held.read().clone();
            let found = unstash_held(&mut list, &config);
            held.set(list);
            found
        };
        if let Some(back) = back {
            contact_name.set(back.submission.contact_name.clone());
            contact_detail.set(back.submission.contact_detail.clone());
            brief.set(back.submission.brief.clone());
            consent.set(back.submission.consent);
            edits.set(back.edits);
            attempt.set(Some(back));
            held_error.set(Some(FormError::Unavailable(
                "You returned to this form before its result was confirmed.".into(),
            )));
        }
        let draft = {
            let mut list = drafts.read().clone();
            let found = unstash_draft(&mut list, &config);
            drafts.set(list);
            found
        };
        if let Some(draft) = draft {
            contact_name.set(draft.contact_name);
            contact_detail.set(draft.contact_detail);
            brief.set(draft.brief);
            consent.set(draft.consent);
            edits.set(draft.edits);
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let n = *submit_gen.read() + 1;
        submit_gen.set(n);
        let mut r = loaded;
        r.restart();
        let mut s = submit;
        s.restart();
        s.clear();
    }
    let current_port = live_port.peek().clone();
    if port_changed(&current_port, &port) {
        live_port.set(port.clone());
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &current_port,
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        if let Some(saved) = &hold {
            let mut list = held.read().clone();
            stash_held(&mut list, saved.clone());
            held.set(list);
        }
        attempt.set(None);
        local_error.set(None);
        pending.set(false);
        held_error.set(None);
        drop_campaign.set(false);
        leave_dest.set(None);
        if hold.is_some() {
            let back = {
                let mut list = held.read().clone();
                let found = unstash_held(&mut list, &config);
                held.set(list);
                found
            };
            if let Some(back) = back {
                attempt.set(Some(back));
                held_error.set(Some(FormError::Unavailable(
                    "The connection changed before this request's result was confirmed.".into(),
                )));
            }
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let n = *submit_gen.read() + 1;
        submit_gen.set(n);
        let mut r = loaded;
        r.restart();
        let mut s = submit;
        s.restart();
        s.clear();
    }
    let reload = Callback::new(move |_: ()| {
        let now_view = effective_view(
            attempt.read().as_ref(),
            submit_for(
                *submit_gen.read(),
                &live_port.read(),
                attempt.read().as_ref(),
                (*submit.read()).as_ref(),
            ),
            *edits.read(),
            held_error.read().as_ref(),
        );
        let hold = held_attempt(&now_view, attempt.read().as_ref());
        attempt.set(None);
        held_error.set(None);
        local_error.set(None);
        pending.set(false);
        leave_dest.set(None);
        if let Some(back) = hold {
            attempt.set(Some(back));
            held_error.set(Some(FormError::Unavailable(
                "You returned to this form before its result was confirmed.".into(),
            )));
        }
        let n = *load_gen.read() + 1;
        load_gen.set(n);
        let mut r = loaded;
        r.restart();
    });
    let on_keep = Callback::new(move |_: ()| {
        leave_dest.set(None);
        guard_js(guard_keep_script());
        guard_js(&guard_keep_focus_script(*last_focus.read()));
    });
    let on_leave = Callback::new(move |_: ()| {
        let destination = leave_dest.read().clone().unwrap_or_default();
        leave_dest.set(None);
        guard_js(&guard_go_script(&destination));
    });
    let got = loaded.read();
    let got = loaded_for_port(*load_gen.read(), &port, &config, (*got).as_ref());
    match got {
        None => {
            let dest = leave_dest.read().clone();
            rsx! {
                div { class: "frm-root",
                    style { "{CSS}" }
                    main { class: "frm-card", aria_label: "Public form",
                        p { class: "frm-muted", id: "frm-loading", tabindex: "-1", role: "status", "Loading form…" }
                        {leave_dialog(dest, on_keep, on_leave, leave_focus)}
                    }
                }
            }
        }
        Some(Err(error)) => {
            let text = error.message().to_owned();
            let can_retry = error.load_retryable();
            let dest = leave_dest.read().clone();
            rsx! {
                div { class: "frm-root",
                    style { "{CSS}" }
                    main { class: "frm-card", aria_label: "Public form",
                        div { class: "frm-load-error", id: "frm-load-error", tabindex: "-1", role: "alert",
                            p { class: "frm-error", "{text}" }
                            if can_retry {
                                button {
                                    class: "frm-btn frm-btn-ghost",
                                    type: "button",
                                    onclick: move |_| reload.call(()),
                                    "Try again"
                                }
                            }
                        }
                        {leave_dialog(dest, on_keep, on_leave, leave_focus)}
                    }
                }
            }
        }
        Some(Ok(presentation)) => {
            let presentation = presentation.clone();
            let got_submit = submit.read();
            let attempt_now = attempt.read().clone();
            let edits_now = *edits.read();
            let view_now = effective_view(
                attempt_now.as_ref(),
                submit_for(
                    *submit_gen.read(),
                    &live_port.read(),
                    attempt_now.as_ref(),
                    (*got_submit).as_ref(),
                ),
                edits_now,
                held_error.read().as_ref(),
            );
            let retry_config = config.clone();
            let retry_port = port.clone();
            let retry_attempt = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &retry_config,
                        &live_port.read(),
                        &retry_port,
                    )
                {
                    return;
                }
                if attempt.read().is_some() {
                    let current = {
                        let got = submit.read();
                        effective_view(
                            attempt.read().as_ref(),
                            submit_for(
                                *submit_gen.read(),
                                &live_port.read(),
                                attempt.read().as_ref(),
                                (*got).as_ref(),
                            ),
                            *edits.read(),
                            held_error.read().as_ref(),
                        )
                    };
                    if let View::Uncertain(error) = current {
                        held_error.set(Some(error));
                    }
                    pending.set(true);
                    let n = *submit_gen.read() + 1;
                    submit_gen.set(n);
                    let mut s = submit;
                    s.restart();
                    s.clear();
                }
            });
            let form_config = config.clone();
            let version_now = presentation.version;
            let submit_port = port.clone();
            let on_submit = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &form_config,
                        &live_port.read(),
                        &submit_port,
                    )
                {
                    return;
                }
                let live_view = {
                    let got = submit.read();
                    effective_view(
                        attempt.read().as_ref(),
                        submit_for(
                            *submit_gen.read(),
                            &live_port.read(),
                            attempt.read().as_ref(),
                            (*got).as_ref(),
                        ),
                        *edits.read(),
                        held_error.read().as_ref(),
                    )
                };
                if matches!(live_view, View::Sending) {
                    return;
                }
                pending.set(true);
                let draft = Submission {
                    contact_name: contact_name.read().clone(),
                    contact_detail: contact_detail.read().clone(),
                    brief: brief.read().clone(),
                    consent: *consent.read(),
                    source: form_config
                        .source
                        .as_deref()
                        .and_then(usable_source)
                        .unwrap_or_else(|| "Direct web form".to_owned()),
                    campaign_id: if *drop_campaign.read() {
                        None
                    } else {
                        form_config.campaign_id.as_deref().and_then(usable_campaign)
                    },
                };
                let normalized = match draft.normalized() {
                    Ok(value) => value,
                    Err(error) => {
                        pending.set(false);
                        local_error.set(Some((draft.invalid_field(), error)));
                        return;
                    }
                };
                let same = attempt.read().clone().is_some_and(|current| {
                    current.submission == normalized
                        && current.config.holding_slug == form_config.holding_slug
                        && current.config.form_id == form_config.form_id
                        && current.form_version == version_now
                });
                match attempt_plan(&live_view, same) {
                    AttemptPlan::Replay => {
                        local_error.set(None);
                        match &live_view {
                            View::Uncertain(error) => held_error.set(Some(error.clone())),
                            _ => held_error.set(None),
                        }
                        let n = *submit_gen.read() + 1;
                        submit_gen.set(n);
                        let mut s = submit;
                        s.restart();
                        s.clear();
                        return;
                    }
                    AttemptPlan::Blocked => {
                        pending.set(false);
                        local_error.set(Some((
                            None,
                            FormError::Invalid(
                                blocked_text(
                                    &live_view,
                                    version_altered(attempt.read().as_ref(), version_now),
                                )
                                .to_owned(),
                            ),
                        )));
                        return;
                    }
                    AttemptPlan::Mint => {}
                }
                match mint_key() {
                    Some(key) => {
                        local_error.set(None);
                        held_error.set(None);
                        attempt.set(Some(Attempt {
                            config: form_config.clone(),
                            form_version: version_now,
                            submission: normalized,
                            key,
                            edits: *edits.read(),
                        }));
                        let n = *submit_gen.read() + 1;
                        submit_gen.set(n);
                        let mut s = submit;
                        s.restart();
                        s.clear();
                    }
                    None => {
                        pending.set(false);
                        local_error.set(Some((None, unavailable_key())));
                    }
                }
            });
            let campaign_config = config.clone();
            let campaign_port = port.clone();
            let on_campaign_retry = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &campaign_config,
                        &live_port.read(),
                        &campaign_port,
                    )
                {
                    return;
                }
                drop_campaign.set(true);
                on_submit.call(());
            });
            let again_config = config.clone();
            let again_port = port.clone();
            let on_again = Callback::new(move |_: ()| {
                if *pending.read()
                    || !route_live(
                        &live_config.read(),
                        &again_config,
                        &live_port.read(),
                        &again_port,
                    )
                {
                    return;
                }
                let live_view = {
                    let got = submit.read();
                    effective_view(
                        attempt.read().as_ref(),
                        submit_for(
                            *submit_gen.read(),
                            &live_port.read(),
                            attempt.read().as_ref(),
                            (*got).as_ref(),
                        ),
                        *edits.read(),
                        held_error.read().as_ref(),
                    )
                };
                if !can_send_another(&live_view) {
                    return;
                }
                attempt.set(None);
                local_error.set(None);
                contact_name.set(String::new());
                contact_detail.set(String::new());
                brief.set(String::new());
                consent.set(false);
                edits.set(0);
                held_error.set(None);
                drop_campaign.set(false);
                leave_dest.set(None);
                let n = *load_gen.read() + 1;
                load_gen.set(n);
                let n = *submit_gen.read() + 1;
                submit_gen.set(n);
                let mut r = loaded;
                r.restart();
                let mut s = submit;
                s.restart();
                s.clear();
            });
            form_element(
                &presentation,
                &config,
                &view_now,
                local_error.read().as_ref(),
                version_altered(attempt_now.as_ref(), version_now),
                contact_name.read().clone(),
                contact_detail.read().clone(),
                brief.read().clone(),
                *consent.read(),
                on_submit,
                retry_attempt,
                reload,
                on_campaign_retry,
                on_again,
                contact_name,
                contact_detail,
                brief,
                consent,
                edits,
                local_error,
                leave_dest.read().clone(),
                on_keep,
                on_leave,
                leave_focus,
                last_focus,
            )
        }
    }
}

fn clear_stale(mut local: Signal<Option<(Option<Field>, FormError)>>) {
    let stale = local
        .read()
        .as_ref()
        .is_some_and(|(field, _)| field.is_some());
    if stale {
        local.set(None);
    }
}

fn unavailable_key() -> FormError {
    FormError::Unavailable(
        "Secure request key is unavailable. Reload the page, then try again.".into(),
    )
}

pub(crate) fn leave_dialog(
    dest: Option<String>,
    on_keep: Callback<()>,
    on_leave: Callback<()>,
    mut leave_focus_sig: Signal<usize>,
) -> Element {
    if dest.is_none() {
        return rsx! {
            span {}
        };
    }
    let keep_escape = on_keep;
    rsx! {
        div { class: "frm-leave", id: "frm-leave", role: "dialog", aria_modal: "true", aria_label: "Leave this request?",
            onkeydown: move |event| {
                if event.key() == Key::Named(NamedKey::Escape) {
                    keep_escape.call(());
                } else if event.key() == Key::Named(NamedKey::Tab) {
                    event.prevent_default();
                    let targets = ["frm-leave-keep", "frm-leave-leave"];
                    let next = leave_trap(
                        *leave_focus_sig.read(),
                        targets.len(),
                        event.modifiers().contains(Modifiers::SHIFT),
                    );
                    leave_focus_sig.set(next);
                    if let Some(id) = targets.get(next) {
                        guard_js(&guard_focus_script(id));
                    }
                }
            },
            h2 { "Leave this request?" }
            p { class: "frm-muted", "{leave_text()}" }
            div {
                button {
                    class: "frm-btn",
                    id: "frm-leave-keep",
                    type: "button",
                    autofocus: true,
                    onfocus: move |_| leave_focus_sig.set(0),
                    onclick: move |_| on_keep.call(()),
                    "Keep editing"
                }
                button {
                    class: "frm-btn frm-btn-danger",
                    id: "frm-leave-leave",
                    type: "button",
                    onfocus: move |_| leave_focus_sig.set(1),
                    onclick: move |_| on_leave.call(()),
                    "Leave this form"
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn form_element(
    presentation: &Presentation,
    config: &Config,
    view: &View,
    local: Option<&(Option<Field>, FormError)>,
    altered: bool,
    name_now: String,
    detail_now: String,
    brief_now: String,
    consent_now: bool,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_reload: Callback<()>,
    on_campaign_retry: Callback<()>,
    on_again: Callback<()>,
    mut name_sig: Signal<String>,
    mut detail_sig: Signal<String>,
    mut brief_sig: Signal<String>,
    mut consent_sig: Signal<bool>,
    mut edits_sig: Signal<u64>,
    local_sig: Signal<Option<(Option<Field>, FormError)>>,
    leave_dest: Option<String>,
    on_keep: Callback<()>,
    on_leave: Callback<()>,
    leave_focus_sig: Signal<usize>,
    mut last_focus_sig: Signal<&'static str>,
) -> Element {
    if let View::Recorded(receipt, true) = view {
        return rsx! {
            div { class: "frm-root",
                style { "{CSS}" }
                main { class: "frm-card", aria_label: "Public form", role: "status",
                    h2 { id: "frm-thanks", tabindex: "-1", "Thank you" }
                    p { class: "frm-muted", "Your message is awaiting review." }
                    p { class: "frm-note", "Reference {receipt.id} ({receipt.status})." }
                    button {
                        class: "frm-btn",
                        r#type: "button",
                        onclick: move |_| on_again.call(()),
                        "Send another request"
                    }
                }
            }
        };
    }
    let submitting = matches!(view, View::Sending);
    let note = uncertain_text(view, altered);
    let intro = intro_text(presentation);
    let (approved_headline, approved_summary) = approved_lines(presentation);
    let summary = if presentation.approved_text {
        None
    } else {
        presentation
            .headline
            .as_ref()
            .and_then(|_| presentation.summary.clone())
    };
    let media_src = presentation
        .media
        .as_ref()
        .map(|media| media_url(&config.base_url, &config.holding_slug, &media.id));
    let media_alt = presentation
        .media
        .as_ref()
        .map(|media| media.alt_text.clone());
    let button_label = if submitting {
        "Submitting…"
    } else {
        "Send request"
    };
    let bad = local
        .map(|(field, _)| invalid_fields(*field))
        .unwrap_or_default();
    let name_by = if bad.name { "frm-form-error" } else { "" };
    let detail_by = if bad.detail { "frm-form-error" } else { "" };
    let brief_by = if bad.brief { "frm-form-error" } else { "" };
    let consent_by = if bad.consent { "frm-form-error" } else { "" };
    rsx! {
        div { class: "frm-root",
            style { "{CSS}" }
            main { class: "frm-card", aria_label: "Public form",
                h1 { class: "frm-title", "{presentation.name}" }
                if !presentation.approved_text {
                    p { class: "frm-muted", "{intro}" }
                }
                if let Some(text) = summary {
                    p { class: "frm-muted", "{text}" }
                }
                if show_approved(presentation) {
                    section { aria_label: "Approved form content",
                        if let Some(text) = approved_headline {
                            h2 { "{text}" }
                        }
                        if let Some(text) = approved_summary {
                            p { "{text}" }
                        }
                        if let (Some(src), Some(alt)) = (media_src, media_alt) {
                            img {
                                class: "frm-media",
                                src: "{src}",
                                alt: "{alt}",
                                width: "640",
                                height: "400",
                            }
                        }
                    }
                }
                form {
                    onsubmit: move |event| {
                        event.prevent_default();
                        on_submit.call(());
                    },
                    label { class: "frm-label", r#for: "frm-name", "Name" }
                    input {
                        id: "frm-name",
                        name: "name",
                        class: "frm-input",
                        r#type: "text",
                        autocomplete: "name",
                        minlength: "2",
                        maxlength: "160",
                        aria_invalid: bad.name,
                        aria_describedby: "{name_by}",
                        value: "{name_now}",
                        onfocus: move |_| last_focus_sig.set("frm-name"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            name_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-label", r#for: "frm-detail", "How can we contact you?" }
                    textarea {
                        id: "frm-detail",
                        name: "detail",
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "2000",
                        aria_invalid: bad.detail,
                        aria_describedby: "{detail_by}",
                        value: "{detail_now}",
                        onfocus: move |_| last_focus_sig.set("frm-detail"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            detail_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-label", r#for: "frm-brief", "How can we help?" }
                    textarea {
                        id: "frm-brief",
                        name: "brief",
                        class: "frm-input",
                        rows: "3",
                        minlength: "3",
                        maxlength: "3000",
                        aria_invalid: bad.brief,
                        aria_describedby: "{brief_by}",
                        value: "{brief_now}",
                        onfocus: move |_| last_focus_sig.set("frm-brief"),
                        oninput: move |event| {
                            clear_stale(local_sig);
                            brief_sig.set(event.value());
                            let n = *edits_sig.read();
                            edits_sig.set(n + 1);
                        },
                    }
                    label { class: "frm-note", r#for: "frm-consent",
                        input {
                            id: "frm-consent",
                            name: "consent",
                            r#type: "checkbox",
                            checked: consent_now,
                            aria_invalid: bad.consent,
                            aria_describedby: "{consent_by}",
                            onfocus: move |_| last_focus_sig.set("frm-consent"),
                            onclick: move |_| {
                                clear_stale(local_sig);
                                let now = *consent_sig.read();
                                consent_sig.set(!now);
                                let n = *edits_sig.read();
                                edits_sig.set(n + 1);
                            },
                        }
                        span { "I agree to be contacted about this request." }
                    }
                    div {
                        button {
                            class: "frm-btn",
                            type: "submit",
                            aria_disabled: submitting,
                            "{button_label}"
                        }
                        if matches!(view, View::Uncertain(_)) {
                            button {
                                class: "frm-btn frm-btn-ghost",
                                type: "button",
                                disabled: submitting,
                                onclick: move |_| on_retry.call(()),
                                "Retry submitted request"
                            }
                        }
                    }
                    match view {
                        View::Uncertain(error) => rsx! {
                            div { class: "frm-load-error", id: "frm-submit-error", tabindex: "-1", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                if let Some(text) = note {
                                    p { class: "frm-note", "{text}" }
                                }
                            }
                        },
                        View::Failed(error) => rsx! {
                            div { class: "frm-load-error", id: "frm-submit-error", tabindex: "-1", role: "alert",
                                p { class: "frm-error", "{error.message()}" }
                                if let Some(hint) = fail_hint(error) {
                                    p { class: "frm-note", "{hint}" }
                                }
                                if fail_campaign(error) {
                                    button {
                                        class: "frm-btn frm-btn-ghost",
                                        type: "button",
                                        disabled: submitting,
                                        onclick: move |_| on_campaign_retry.call(()),
                                        "Send without campaign"
                                    }
                                }
                                if fail_reload(error) {
                                    button {
                                        class: "frm-btn frm-btn-ghost",
                                        type: "button",
                                        onclick: move |_| on_reload.call(()),
                                        "Reload form"
                                    }
                                }
                            }
                        },
                        View::Recorded(_, false) => rsx! {
                            p { class: "frm-note", role: "status", "Your submitted request is awaiting review. Your newer details are still here." }
                        },
                        _ => rsx! { span {} },
                    }
                    if let Some((_, error)) = local {
                        p { id: "frm-form-error", class: "frm-error", tabindex: "-1", role: "alert", "{error.message()}" }
                    }
                }
                {leave_dialog(leave_dest, on_keep, on_leave, leave_focus_sig)}
            }
        }
    }
}
