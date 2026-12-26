use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{AppsError, AppsPort, PostAudience};
use crate::screens::{browse_cleared, fail_block, latch_after, menu_stamp};

#[derive(Clone, Copy)]
pub struct DraftCount(pub Signal<usize>);

pub(crate) fn track_draft(mut dirty: impl FnMut() -> bool + 'static) {
    let counter = try_consume_context::<DraftCount>();
    let mut previous = use_signal(|| false);
    use_effect(move || {
        let Some(DraftCount(mut count)) = counter else { return };
        let next = dirty();
        if next != *previous.peek() {
            previous.set(next);
            if next {
                count += 1;
            } else {
                count -= 1;
            }
        }
    });
    use_drop(move || {
        if let Some(DraftCount(mut count)) = counter {
            if *previous.peek() {
                count -= 1;
            }
        }
    });
}

pub const POST_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this post may already have been shared. Try again resends exactly this text and audience under the same reference, so it cannot share a duplicate. Posting is locked until this resolves; changing workspace scope discards the held reference.";

pub type FeedKey = String;

static FEED_REVISIONS: GlobalSignal<BTreeMap<FeedKey, u64>> =
    GlobalSignal::new(|| BTreeMap::<FeedKey, u64>::new());

pub fn feed_revision_of(map: &BTreeMap<FeedKey, u64>, key: &FeedKey) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_feed_revision(map: &mut BTreeMap<FeedKey, u64>, key: &FeedKey) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.clone(), next);
}

pub fn shared_feed_revision(key: &FeedKey) -> u64 {
    let store = FEED_REVISIONS.read();
    feed_revision_of(&store, key)
}

pub fn bump_shared_feed_revision(key: &FeedKey) {
    let mut store = FEED_REVISIONS.write();
    bump_feed_revision(&mut store, key);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostIntent {
    pub body: String,
    pub audience: PostAudience,
}

pub fn same_post_intent(held: &PostIntent, body: &str, audience: PostAudience) -> bool {
    held.body == body && held.audience == audience
}

pub fn post_with_audience(held: &PostIntent, audience: PostAudience) -> PostIntent {
    PostIntent {
        body: held.body.clone(),
        audience,
    }
}

pub fn post_locked(
    held: Option<&PostIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| {
        matches!(
            c,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

pub fn post_draft(body: &str) -> Result<String, String> {
    let text = js_trim(body);
    if text.is_empty() {
        return Err("Write a post first.".to_owned());
    }
    if text.chars().count() > 3000 {
        return Err("Keep posts under 3,000 characters.".to_owned());
    }
    Ok(text.to_owned())
}

pub fn default_audience(branch_scoped: bool) -> PostAudience {
    if branch_scoped {
        PostAudience::Branch
    } else {
        PostAudience::Holding
    }
}

pub fn audience_label(audience: PostAudience) -> &'static str {
    match audience {
        PostAudience::Holding => "the whole company",
        PostAudience::Branch => "your branch",
    }
}

pub const DRAFT_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this draft may already have been saved or shared. Try again resends exactly the same request under the same reference, so it cannot duplicate. Draft actions are locked until this resolves; changing workspace scope discards the held reference.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftIntent {
    pub body: String,
    pub audience: PostAudience,
    pub saved: Option<(String, i64)>,
    pub publish: bool,
}

pub fn same_draft_intent(
    held: &DraftIntent,
    body: &str,
    audience: PostAudience,
    saved: Option<&(String, i64)>,
    publish: bool,
) -> bool {
    held.body == body
        && held.audience == audience
        && held.saved.as_ref() == saved
        && held.publish == publish
}

pub fn draft_with_audience(held: &DraftIntent, audience: PostAudience) -> DraftIntent {
    DraftIntent {
        body: held.body.clone(),
        audience,
        saved: held.saved.clone(),
        publish: held.publish && audience == held.audience,
    }
}

pub fn draft_publish_ready(saved_audience: Option<PostAudience>, audience: PostAudience) -> bool {
    saved_audience == Some(audience)
}

pub fn draft_op_locked(
    held: Option<&DraftIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn draft_saved_line(version: i64) -> String {
    format!("Draft saved (version {version}). Publish it when ready.")
}

pub fn draft_published_line(audience: PostAudience) -> String {
    format!("Draft shared with {}.", audience_label(audience))
}

#[allow(non_snake_case)]
pub fn PostCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut draft = use_signal(String::new);
    track_draft(move || !draft.read().is_empty());
    let mut intent = use_signal(|| None::<PostIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let branch_first = port.branch_scoped();
    let mut audience = use_signal(move || default_audience(branch_first));
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let port_changed = !Arc::ptr_eq(&live_port.read(), &port);
    if port_changed {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let publish = use_resource(move || async move {
        let p = live_port.peek().clone();
        let request = intent.peek().clone();
        match request {
            Some(want) => {
                let held = held_key.peek().clone();
                p.publish_post(&want.body, want.audience, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    let port_reset = port.clone();
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current.clone());
        draft.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
        audience.set(default_audience(port_reset.branch_scoped()));
        let mut again = publish;
        again.restart();
    });
    use_effect(move || {
        let got = publish.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                draft.set(String::new());
                notice.set(format!(
                    "Post shared with {}.",
                    audience_label(want.audience)
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_feed_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = publish.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if intent.peek().is_some() {
                intent.set(None);
            }
            if !draft.peek().is_empty() {
                draft.set(String::new());
            }
            if !held_key.peek().is_empty() {
                held_key.set(String::new());
            }
            if !validation.peek().is_empty() {
                validation.set(String::new());
            }
            if !notice.peek().is_empty() {
                notice.set(String::new());
            }
            if *latched.peek() {
                latched.set(false);
            }
        }
    });
    let got_publish = publish.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_publish).as_ref(), &intent_now) {
        (Some(Err(error)), _) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_publish).is_none();
    let locked = post_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let branch_now = port.branch_scoped();
    let audience_now = *audience.read();
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let do_publish = {
        let locked_now = locked;
        let busy_now = submitting;
        let branch_ok = branch_now;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            match post_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(body) => {
                    let audience_pick = *audience.read();
                    if audience_pick == PostAudience::Branch && !branch_ok {
                        validation
                            .set("Branch sharing needs a branch in your work context.".to_owned());
                        return;
                    }
                    let same = matches!(intent.read().as_ref(), Some(want) if same_post_intent(want, &body, audience_pick));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure posting key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    notice.set(String::new());
                    intent.set(Some(PostIntent {
                        body,
                        audience: audience_pick,
                    }));
                    let mut next = publish;
                    next.restart();
                }
            }
        })
    };
    let retry_publish = {
        let do_publish = do_publish.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            do_publish.call(());
        })
    };
    let draft_id = format!("app-post-{surface}-draft");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Share an update",
            h2 { class: "app-h2", "Share an update" }
            p { class: "app-muted", "Share with" }
            div { class: "app-scope-row", role: "group", aria_label: "Audience",
                for (label, value) in [("My branch", PostAudience::Branch), ("Whole company", PostAudience::Holding)] {
                    button {
                        key: "{label}",
                        class: if audience_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if audience_now == value { "true" } else { "false" },
                        disabled: submitting || locked || (value == PostAudience::Branch && !branch_now),
                        onclick: move |_| {
                            if submitting || locked || audience_now == value {
                                return;
                            }
                            audience.set(value);
                            held_key.set(String::new());
                            notice.set(String::new());
                        },
                        "{label}"
                    }
                }
            }
            if !branch_now {
                p { class: "app-muted app-compose-hint", "Branch sharing needs a branch in your work context." }
            }
            div { class: "app-form-field",
                label { r#for: "{draft_id}", "Write a post" }
                textarea {
                    id: "{draft_id}",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "Share an update with your team",
                    value: "{draft_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        draft.set(evt.value());
                        held_key.set(String::new());
                        notice.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{POST_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_publish.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this post, so it was not shared. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot share with that audience. Choose the other audience, or correct the text and try again." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not shared." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_publish.call(()),
                if submitting { "Posting\u{2026}" }
                if !submitting { "Post update" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostDraftCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut text = use_signal(String::new);
    track_draft(move || !text.read().is_empty());
    let mut intent = use_signal(|| None::<DraftIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let mut saved = use_signal(|| None::<(String, i64)>);
    let mut saved_audience = use_signal(|| None::<PostAudience>);
    let branch_first = port.branch_scoped();
    let mut audience = use_signal(move || default_audience(branch_first));
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let run = use_resource(move || async move {
        let p = live_port.peek().clone();
        let request = intent.peek().clone();
        match request {
            Some(want) => {
                let held = held_key.peek().clone();
                let done = if want.publish {
                    match &want.saved {
                        Some((id, version)) => {
                            p.publish_post_draft(id, *version, &held).await
                        }
                        None => {
                            return Err(AppsError::Invalid(
                                "save a draft first".to_owned(),
                            ));
                        }
                    }
                } else {
                    match &want.saved {
                        Some((id, version)) => {
                            p.update_post_draft(id, *version, &want.body, want.audience, &held)
                                .await
                        }
                        None => p.save_post_draft(&want.body, want.audience, &held).await,
                    }
                };
                done.map(Some)
            }
            None => Ok(None),
        }
    });
    let port_reset = port.clone();
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current.clone());
        text.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
        saved.set(None);
        saved_audience.set(None);
        audience.set(default_audience(port_reset.branch_scoped()));
        let mut again = run;
        again.restart();
    });
    use_effect(move || {
        let got = run.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                if want.publish {
                    let shown = (*saved_audience.read()).unwrap_or(want.audience);
                    saved.set(None);
                    saved_audience.set(None);
                    text.set(String::new());
                    notice.set(draft_published_line(shown));
                    bump_shared_feed_revision(&key_stamp.read().clone());
                } else {
                    saved.set(Some((receipt.id.clone(), receipt.version)));
                    saved_audience.set(Some(want.audience));
                    notice.set(draft_saved_line(receipt.version));
                }
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
                if want.saved.is_some()
                    && matches!(error, AppsError::Conflict(_) | AppsError::NotFound)
                {
                    saved.set(None);
                    saved_audience.set(None);
                    validation.set(
                        "This draft changed or is no longer available. Save it again as a new draft."
                            .to_owned(),
                    );
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = run.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if intent.peek().is_some() {
                intent.set(None);
            }
            if !text.peek().is_empty() {
                text.set(String::new());
            }
            if saved.peek().is_some() {
                saved.set(None);
            }
            if saved_audience.peek().is_some() {
                saved_audience.set(None);
            }
            if !held_key.peek().is_empty() {
                held_key.set(String::new());
            }
            if !validation.peek().is_empty() {
                validation.set(String::new());
            }
            if !notice.peek().is_empty() {
                notice.set(String::new());
            }
            if *latched.peek() {
                latched.set(false);
            }
        }
    });
    let got_run = run.read();
    let intent_now = intent.read().clone();
    let run_error = match ((*got_run).as_ref(), &intent_now) {
        (Some(Err(error)), _) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(run_error.as_ref());
    let submitting = intent_now.is_some() && (*got_run).is_none();
    let locked = draft_op_locked(
        intent_now.as_ref(),
        &held_key.read(),
        run_error.as_ref(),
        *latched.read(),
    );
    let branch_now = port.branch_scoped();
    let audience_now = *audience.read();
    let text_now = text.read().clone();
    let saved_now = saved.read().clone();
    let saved_audience_now = *saved_audience.read();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let branch_ok = branch_now;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = run;
                next.restart();
                return;
            }
            match post_draft(&text.read()) {
                Err(message) => validation.set(message),
                Ok(body) => {
                    let audience_pick = *audience.read();
                    if audience_pick == PostAudience::Branch && !branch_ok {
                        validation
                            .set("Branch sharing needs a branch in your work context.".to_owned());
                        return;
                    }
                    let saved_pick = saved.read().clone();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_draft_intent(want, &body, audience_pick, saved_pick.as_ref(), false));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure posting key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    notice.set(String::new());
                    intent.set(Some(DraftIntent {
                        body,
                        audience: audience_pick,
                        saved: saved_pick,
                        publish: false,
                    }));
                    let mut next = run;
                    next.restart();
                }
            }
        })
    };
    let retry_run = {
        let do_save = do_save.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = run;
                next.restart();
                return;
            }
            do_save.call(());
        })
    };
    let do_publish = {
        let locked_now = locked;
        let busy_now = submitting;
        let branch_ok = branch_now;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = run;
                next.restart();
                return;
            }
            let Some(saved_pick) = saved.read().clone() else {
                validation.set("Save a draft first.".to_owned());
                return;
            };
            let saved_aud = match *saved_audience.read() {
                Some(saved) => saved,
                None => {
                    validation.set("Save a draft first.".to_owned());
                    return;
                }
            };
            if !draft_publish_ready(Some(saved_aud), *audience.read()) {
                validation.set("Save changes with the selected audience first.".to_owned());
                return;
            }
            let audience_pick = saved_aud;
            if audience_pick == PostAudience::Branch && !branch_ok {
                validation
                    .set("Branch sharing needs a branch in your work context.".to_owned());
                return;
            }
            let body_pick = js_trim(text.read().as_str()).to_owned();
            let same = matches!(intent.read().as_ref(), Some(want) if same_draft_intent(want, &body_pick, audience_pick, Some(&saved_pick), true));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure posting key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            notice.set(String::new());
            intent.set(Some(DraftIntent {
                body: body_pick,
                audience: audience_pick,
                saved: Some(saved_pick),
                publish: true,
            }));
            let mut next = run;
            next.restart();
        })
    };
    let draft_id = format!("app-post-draft-{surface}-text");
    let is_invalid = matches!(&run_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&run_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let has_saved = saved_now.is_some();
    let publish_ready = has_saved && draft_publish_ready(saved_audience_now, audience_now);
    rsx! {
        section { class: "app-card app-compose", aria_label: "Draft an update",
            h2 { class: "app-h2", "Draft an update" }
            p { class: "app-muted", "Share with" }
            div { class: "app-scope-row", role: "group", aria_label: "Audience",
                for (label, value) in [("My branch", PostAudience::Branch), ("Whole company", PostAudience::Holding)] {
                    button {
                        key: "{label}",
                        class: if audience_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if audience_now == value { "true" } else { "false" },
                        disabled: submitting || locked || (value == PostAudience::Branch && !branch_now),
                        onclick: move |_| {
                            if submitting || locked || audience_now == value {
                                return;
                            }
                            audience.set(value);
                            held_key.set(String::new());
                            notice.set(String::new());
                        },
                        "{label}"
                    }
                }
            }
            if !branch_now {
                p { class: "app-muted app-compose-hint", "Branch sharing needs a branch in your work context." }
            }
            div { class: "app-form-field",
                label { r#for: "{draft_id}", "Write a draft post" }
                textarea {
                    id: "{draft_id}",
                    class: "app-input app-area",
                    rows: "3",
                    maxlength: "3000",
                    placeholder: "Write now, publish when ready",
                    value: "{text_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        text.set(evt.value());
                        held_key.set(String::new());
                        notice.set(String::new());
                    },
                }
            }
            if has_saved {
                p { class: "app-muted", "Publishing shares the last saved draft. Save changes first to include new edits." }
            }
            if has_saved && !publish_ready {
                p { class: "app-muted", "Save changes first to share with the selected audience." }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if let Some(error) = &run_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{DRAFT_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_run.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this draft, so it was not saved. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot share with that audience. Choose the other audience, or correct the text and try again." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not saved." }
            }
            div { class: "app-scope-row",
                button {
                    class: "app-btn app-btn-ghost",
                    disabled: submitting,
                    onclick: move |_| do_save.call(()),
                    if submitting { "Saving\u{2026}" }
                    if !submitting && has_saved { "Save changes" }
                    if !submitting && !has_saved { "Save draft" }
                }
                button {
                    class: "app-btn",
                    disabled: submitting || !publish_ready,
                    onclick: move |_| do_publish.call(()),
                    if submitting { "Publishing\u{2026}" }
                    if !submitting { "Publish draft" }
                }
            }
        }
    }
}

#[cfg(test)]
mod compose_tests {
    use super::*;
    use crate::screens::{error_line, latch_after};

    #[test]
    fn draft_trims_and_rejects_blank_and_overlong() {
        assert_eq!(post_draft("  hello  "), Ok("hello".to_owned()));
        assert!(post_draft("   ").is_err());
        assert!(post_draft("").is_err());
        assert!(post_draft(&"x".repeat(3001)).is_err());
        assert!(post_draft(&"\u{1f600}".repeat(3001)).is_err());
        assert_eq!(
            post_draft(&"\u{1f600}".repeat(3000)).map(|text| text.chars().count()),
            Ok(3000)
        );
        assert_eq!(
            post_draft(&"\u{390}".repeat(3000)).map(|text| text.chars().count()),
            Ok(3000)
        );
    }

    #[test]
    fn draft_trims_js_edges_and_preserves_nel() {
        assert_eq!(
            post_draft("\u{feff}  Hello holding  \u{feff}"),
            Ok("Hello holding".to_owned())
        );
        assert_eq!(
            post_draft("\u{feff} \u{feff}"),
            Err("Write a post first.".to_owned())
        );
        assert_eq!(post_draft("\u{85}hi\u{85}"), Ok("\u{85}hi\u{85}".to_owned()));
        assert_eq!(post_draft("\u{85}"), Ok("\u{85}".to_owned()));
        assert_eq!(
            post_draft("\u{feff}a\u{feff}b\u{feff}"),
            Ok("a\u{feff}b".to_owned())
        );
        let padded = format!("\u{feff}{}{}\u{feff}", "x".repeat(2999), "y");
        assert_eq!(post_draft(&padded).map(|text| text.chars().count()), Ok(3000));
    }

    #[test]
    fn locked_holds_only_uncertain_outcomes_with_the_same_key() {
        let held = PostIntent {
            body: "hello".to_owned(),
            audience: PostAudience::Branch,
        };
        let down = AppsError::Unavailable("down".to_owned());
        assert!(post_locked(Some(&held), "key-0001", Some(&down), false));
        assert!(post_locked(Some(&held), "key-0001", None, true));
        assert!(!post_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Invalid("bad".to_owned())),
            false
        ));
        assert!(!post_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Forbidden("no".to_owned())),
            false,
        ));
        assert!(!post_locked(Some(&held), "", Some(&down), true));
        assert!(!post_locked(None, "key-0001", Some(&down), true));
        assert!(same_post_intent(&held, "hello", PostAudience::Branch));
        assert!(!same_post_intent(&held, "hello", PostAudience::Holding));
        assert!(!same_post_intent(&held, "changed", PostAudience::Branch));
    }

    #[test]
    fn default_audience_follows_branch_scope() {
        assert_eq!(default_audience(true), PostAudience::Branch);
        assert_eq!(default_audience(false), PostAudience::Holding);
        assert_eq!(PostAudience::Holding.as_str(), "holding");
        assert_eq!(PostAudience::Branch.as_str(), "branch");
    }

    #[test]
    fn feed_revision_bumps_only_its_own_stamp() {
        let home: FeedKey = "acme\u{1f}one".to_owned();
        let list: FeedKey = "acme\u{1f}one".to_owned();
        let other: FeedKey = "acme\u{1f}two".to_owned();
        let mut map: BTreeMap<FeedKey, u64> = BTreeMap::new();
        assert_eq!(feed_revision_of(&map, &home), 0);
        bump_feed_revision(&mut map, &home);
        assert_eq!(feed_revision_of(&map, &list), 1);
        assert_eq!(feed_revision_of(&map, &other), 0);
        bump_feed_revision(&mut map, &list);
        assert_eq!(feed_revision_of(&map, &home), 2);
    }

    #[test]
    fn forbidden_surfaces_server_message_without_latching() {
        let error = AppsError::Forbidden("Your current role cannot share here.".to_owned());
        assert_eq!(error_line(&error), "Your current role cannot share here.");
        assert!(!latch_after(false, Some(&error), false));
        assert!(!latch_after(true, Some(&error), false));
        assert!(browse_cleared(Some(&error)));
    }

    #[test]
    fn draft_intent_distinguishes_save_update_and_publish() {
        let saved = ("draft-1".to_owned(), 2);
        let held = DraftIntent {
            body: "hello".to_owned(),
            audience: PostAudience::Holding,
            saved: Some(saved.clone()),
            publish: false,
        };
        assert!(same_draft_intent(
            &held,
            "hello",
            PostAudience::Holding,
            Some(&saved),
            false
        ));
        assert!(!same_draft_intent(
            &held,
            "hello",
            PostAudience::Holding,
            Some(&saved),
            true
        ));
        assert!(!same_draft_intent(
            &held,
            "hello",
            PostAudience::Holding,
            None,
            false
        ));
        assert!(!same_draft_intent(
            &held,
            "changed",
            PostAudience::Holding,
            Some(&saved),
            false
        ));
        assert!(!same_draft_intent(
            &held,
            "hello",
            PostAudience::Branch,
            Some(&saved),
            false
        ));
    }

    #[test]
    fn draft_op_locked_holds_only_uncertain_outcomes_with_the_same_key() {
        let held = DraftIntent {
            body: "hello".to_owned(),
            audience: PostAudience::Holding,
            saved: None,
            publish: false,
        };
        let down = AppsError::Unavailable("down".to_owned());
        assert!(draft_op_locked(Some(&held), "key-0001", Some(&down), false));
        assert!(draft_op_locked(Some(&held), "key-0001", None, true));
        assert!(!draft_op_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Forbidden("no".to_owned())),
            false
        ));
        assert!(!draft_op_locked(
            Some(&held),
            "key-0001",
            Some(&AppsError::Conflict("changed".to_owned())),
            false
        ));
        assert!(!draft_op_locked(Some(&held), "", Some(&down), true));
        assert!(!draft_op_locked(None, "key-0001", Some(&down), true));
    }

    #[test]
    fn draft_lines_name_the_saved_version_and_audience() {
        assert_eq!(
            draft_saved_line(3),
            "Draft saved (version 3). Publish it when ready."
        );
        assert_eq!(
            draft_published_line(PostAudience::Holding),
            "Draft shared with the whole company."
        );
        assert_eq!(
            draft_published_line(PostAudience::Branch),
            "Draft shared with your branch."
        );
        assert!(DRAFT_UNCERTAIN_LINE.contains("cannot duplicate"));
    }

    #[test]
    fn retry_audience_replaces_only_the_audience() {
        let held = PostIntent {
            body: "hello".to_owned(),
            audience: PostAudience::Holding,
        };
        assert_eq!(
            post_with_audience(&held, PostAudience::Branch),
            PostIntent {
                body: "hello".to_owned(),
                audience: PostAudience::Branch,
            }
        );
        assert_eq!(post_with_audience(&held, PostAudience::Holding), held);
        let saved = ("draft-1".to_owned(), 2);
        let held = DraftIntent {
            body: "hello".to_owned(),
            audience: PostAudience::Holding,
            saved: Some(saved.clone()),
            publish: false,
        };
        assert_eq!(
            draft_with_audience(&held, PostAudience::Branch),
            DraftIntent {
                body: "hello".to_owned(),
                audience: PostAudience::Branch,
                saved: Some(saved.clone()),
                publish: false,
            }
        );
        let held = DraftIntent {
            publish: true,
            ..held
        };
        assert_eq!(draft_with_audience(&held, PostAudience::Holding), held);
        assert_eq!(
            draft_with_audience(&held, PostAudience::Branch),
            DraftIntent {
                body: "hello".to_owned(),
                audience: PostAudience::Branch,
                saved: Some(saved),
                publish: false,
            }
        );
    }

    #[test]
    fn draft_publish_requires_saved_audience_match() {
        assert!(draft_publish_ready(
            Some(PostAudience::Holding),
            PostAudience::Holding
        ));
        assert!(draft_publish_ready(
            Some(PostAudience::Branch),
            PostAudience::Branch
        ));
        assert!(!draft_publish_ready(
            Some(PostAudience::Holding),
            PostAudience::Branch
        ));
        assert!(!draft_publish_ready(
            Some(PostAudience::Branch),
            PostAudience::Holding
        ));
        assert!(!draft_publish_ready(None, PostAudience::Holding));
        assert!(!draft_publish_ready(None, PostAudience::Branch));
    }
}
