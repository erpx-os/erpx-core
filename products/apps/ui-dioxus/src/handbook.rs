use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, HandbookAction, HandbookArticle, HandbookCategory, HandbookDetail,
    HandbookPage,
};
use crate::screens::{
    Row, View, browse_cleared, fail_block, latch_after, list_cleared, menu_stamp, showing_line,
    view,
};

const CSS: &str = include_str!("apps.css");

pub const HANDBOOK_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this handbook change may already have been recorded. Try again resends exactly this content under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; changing workspace scope discards the held reference.";

pub fn category_label(category: HandbookCategory) -> &'static str {
    match category {
        HandbookCategory::Policy => "Policy",
        HandbookCategory::Procedure => "Procedure",
        HandbookCategory::Faq => "FAQ",
        HandbookCategory::ServiceGuide => "Service guide",
    }
}

pub fn handbook_row(article: &HandbookArticle) -> Row {
    Row {
        id: article.id.clone(),
        title: article.title.clone(),
        sub: if article.excerpt.is_empty() {
            category_label(article.category).to_owned()
        } else {
            article.excerpt.clone()
        },
        meta: if article.archived != 0 {
            "Archived".to_owned()
        } else if article.published_at.is_some() {
            "Published".to_owned()
        } else {
            "Draft".to_owned()
        },
    }
}

pub fn handbook_rows(page: &HandbookPage) -> Vec<Row> {
    page.items.iter().map(handbook_row).collect()
}

pub fn join_handbook_pages(pages: Vec<HandbookPage>) -> HandbookPage {
    let mut items: Vec<HandbookArticle> = Vec::new();
    let mut next_cursor: Option<String> = None;
    let mut previous_cursor: Option<String> = None;
    let mut editor = false;
    let mut owner = false;
    for page in pages {
        next_cursor = page.next_cursor;
        previous_cursor = page.previous_cursor;
        editor = page.editor;
        owner = page.owner;
        for item in page.items {
            if !items.iter().any(|seen| seen.id == item.id) {
                items.push(item);
            }
        }
    }
    HandbookPage {
        items,
        editor,
        owner,
        next_cursor,
        previous_cursor,
    }
}

pub fn handbook_cursor(current: Option<&str>, page: &HandbookPage) -> Option<String> {
    page.next_cursor
        .clone()
        .filter(|cursor| !cursor.is_empty() && Some(cursor.as_str()) != current)
}

pub fn handbook_draft(title: &str, body: &str) -> Result<(String, String), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Write a handbook title first.".to_owned());
    }
    if title.encode_utf16().count() > 200 {
        return Err("Keep handbook titles under 200 characters.".to_owned());
    }
    if body.trim().is_empty() {
        return Err("Write a handbook body first.".to_owned());
    }
    if body.encode_utf16().count() > 40_000 {
        return Err("Keep handbook bodies under 40,000 characters.".to_owned());
    }
    Ok((title.to_owned(), body.to_owned()))
}

pub fn handbook_publishable(title: &str, body: &str) -> bool {
    title.trim().encode_utf16().count() >= 2 && body.trim().encode_utf16().count() >= 2
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookIntent {
    pub title: String,
    pub body: String,
    pub category: HandbookCategory,
}

pub fn same_handbook_intent(
    held: &HandbookIntent,
    title: &str,
    body: &str,
    category: HandbookCategory,
) -> bool {
    held.title == title && held.body == body && held.category == category
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookUpdateIntent {
    pub id: String,
    pub expected_version: i64,
    pub title: String,
    pub body: String,
    pub category: HandbookCategory,
}

pub fn same_handbook_update_intent(
    held: &HandbookUpdateIntent,
    id: &str,
    expected_version: i64,
    title: &str,
    body: &str,
    category: HandbookCategory,
) -> bool {
    held.id == id
        && held.expected_version == expected_version
        && held.title == title
        && held.body == body
        && held.category == category
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookActionIntent {
    pub id: String,
    pub action: HandbookAction,
    pub expected_version: i64,
}

pub fn same_handbook_action_intent(
    held: &HandbookActionIntent,
    id: &str,
    action: HandbookAction,
    expected_version: i64,
) -> bool {
    held.id == id && held.action == action && held.expected_version == expected_version
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandbookEditorIntent {
    pub user_id: String,
    pub active: bool,
    pub expected_version: i64,
}

pub fn same_handbook_editor_intent(
    held: &HandbookEditorIntent,
    user_id: &str,
    active: bool,
    expected_version: i64,
) -> bool {
    held.user_id == user_id && held.active == active && held.expected_version == expected_version
}

pub fn handbook_locked(
    held: Option<&HandbookIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn handbook_update_locked(
    held: Option<&HandbookUpdateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn handbook_action_locked(
    held: Option<&HandbookActionIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn handbook_editor_locked(
    held: Option<&HandbookEditorIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn handbook_action_line(action: HandbookAction) -> &'static str {
    match action {
        HandbookAction::Publish => "Article published.",
        HandbookAction::Archive => "Article archived.",
        HandbookAction::Restore => "Article restored.",
    }
}

static HANDBOOK_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn handbook_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_handbook_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_handbook_revision(key: &str) -> u64 {
    let store = HANDBOOK_REVISIONS.read();
    handbook_revision_of(&store, key)
}

fn bump_shared_handbook_revision(key: &str) {
    let mut store = HANDBOOK_REVISIONS.write();
    bump_handbook_revision(&mut store, key);
}

pub type HandbookRecordKey = (String, String);

pub fn handbook_record_key(stamp: &str, id: &str) -> HandbookRecordKey {
    (stamp.to_owned(), id.to_owned())
}

pub fn handbook_record_current(
    shown: Option<&HandbookRecordKey>,
    want: &HandbookRecordKey,
) -> bool {
    shown == Some(want)
}

pub fn handbook_detail_seed(detail: &HandbookDetail) -> (String, String, HandbookCategory) {
    (
        detail.revision.title.clone(),
        detail.revision.body.clone(),
        detail.revision.category,
    )
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps · {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "app-empty",
            p { class: "app-empty-title", "{title}" }
            p { class: "app-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn handbook_detail(detail: &HandbookDetail) -> Element {
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{detail.revision.title}" } }
            div { class: "app-field", dt { "Category" } dd { "{category_label(detail.revision.category)}" } }
            div { class: "app-field", dt { "Body" } dd { "{detail.revision.body}" } }
            div { class: "app-field", dt { "Version" } dd { "{detail.version}" } }
            div { class: "app-field", dt { "Revision" } dd { "{detail.revision.revision}" } }
        }
        if !detail.history.is_empty() {
            p { class: "app-muted", "History" }
            div { class: "app-rows",
                for row in detail.history.iter() {
                    div { class: "app-row", key: "{row.revision}",
                        span {
                            span { class: "app-row-title", "{row.title}" }
                            span { class: "app-row-sub", "{category_label(row.category)}" }
                        }
                        span { class: "app-row-amount", "Revision {row.revision}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HandbookCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut title = use_signal(String::new);
    let mut body = use_signal(String::new);
    let mut category = use_signal(|| HandbookCategory::Procedure);
    let mut intent = use_signal(|| None::<HandbookIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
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
    let publish = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.create_handbook_article(&want.title, want.category, &want.body, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        title.set(String::new());
        body.set(String::new());
        category.set(HandbookCategory::Procedure);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = publish;
        next.restart();
    });
    use_effect(move || {
        let got = publish.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let id = receipt.id.clone();
                title.set(String::new());
                body.set(String::new());
                saved_line.set(format!("Draft saved as {id}."));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_handbook_revision(&key_stamp.read().clone());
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
            if !title.read().is_empty() {
                title.set(String::new());
            }
            if !body.read().is_empty() {
                body.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_publish = publish.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_publish).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_publish).is_none();
    let locked = handbook_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let category_now = *category.read();
    let title_now = title.read().clone();
    let body_now = body.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_publish = {
        let locked_now = locked;
        let busy_now = submitting;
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
            match handbook_draft(&title.read(), &body.read()) {
                Err(message) => validation.set(message),
                Ok((title_text, body_text)) => {
                    let picked = *category.read();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_handbook_intent(want, &title_text, &body_text, picked));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(HandbookIntent {
                        title: title_text,
                        body: body_text,
                        category: picked,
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
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            if has_intent && title.read().trim().is_empty() && body.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure saving key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            do_publish.call(());
        })
    };
    let title_id = format!("app-handbook-{surface}-title");
    let body_id = format!("app-handbook-{surface}-body");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "New handbook article",
            h2 { class: "app-h2", "New handbook article" }
            p { class: "app-muted", "Category" }
            div { class: "app-scope-row", role: "group", aria_label: "Category",
                for value in [HandbookCategory::Policy, HandbookCategory::Procedure, HandbookCategory::Faq, HandbookCategory::ServiceGuide] {
                    button {
                        key: "{value.as_str()}",
                        class: if category_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if category_now == value { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked || category_now == value {
                                return;
                            }
                            category.set(value);
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                        "{category_label(value)}"
                    }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{title_id}", "Article title" }
                input {
                    id: "{title_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Leave policy",
                    value: "{title_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        title.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{body_id}", "Article body" }
                textarea {
                    id: "{body_id}",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "Write the guidance",
                    value: "{body_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        body.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{HANDBOOK_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_publish.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this article, so it was not saved. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot save handbook articles. Ask a handbook owner for editor access." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not saved." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_publish.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Save draft" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HandbookArticleActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: HandbookDetail,
) -> Element {
    let mut intent = use_signal(|| None::<HandbookActionIntent>);
    let mut held_key = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (detail.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != detail.id || seeded.read().1 != current_stamp {
        seeded.set((detail.id.clone(), current_stamp.clone()));
        intent.set(None);
        held_key.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.set_handbook_action(&want.id, want.action, want.expected_version, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                saved_line.set(handbook_action_line(want.action).to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                bump_shared_handbook_revision(&key_stamp.read().clone());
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
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = handbook_action_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let saved_now = saved_line.read().clone();
    let pickable = detail.editor && !submitting;
    let publishable = handbook_publishable(&detail.revision.title, &detail.revision.body);
    let do_action = {
        let locked_now = locked;
        let busy_now = submitting;
        let can_act = detail.editor;
        let article_id = detail.id.clone();
        let version_now = detail.version;
        Callback::new(move |action: HandbookAction| {
            if busy_now || !can_act {
                return;
            }
            if locked_now {
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_handbook_action_intent(want, &article_id, action, version_now));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        saved_line.set("A secure saving key could not be created. Try again.".to_owned());
                        return;
                    }
                }
            }
            saved_line.set(String::new());
            intent.set(Some(HandbookActionIntent {
                id: article_id.clone(),
                action,
                expected_version: version_now,
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_action = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                let mut next = apply;
                next.restart();
            }
        })
    };
    let archived = detail.archived != 0;
    rsx! {
        div { class: "app-compose-actions",
            if !detail.editor {
                p { class: "app-muted", "Only handbook editors can change articles." }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{HANDBOOK_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_action.clone())}
            }
            if detail.editor && !archived {
                button {
                    class: "app-btn",
                    disabled: !pickable || !publishable,
                    onclick: move |_| do_action.call(HandbookAction::Publish),
                    "Publish article"
                }
                button {
                    class: "app-btn app-btn-ghost",
                    disabled: !pickable,
                    onclick: move |_| do_action.call(HandbookAction::Archive),
                    "Archive article"
                }
            }
            if detail.editor && archived {
                button {
                    class: "app-btn",
                    disabled: !pickable,
                    onclick: move |_| do_action.call(HandbookAction::Restore),
                    "Restore article"
                }
            }
            if detail.editor && !archived && !publishable {
                p { class: "app-muted", "Publishing needs a title and body of at least two characters." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HandbookUpdateForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    detail: HandbookDetail,
) -> Element {
    let (first_title, first_body, first_category) = handbook_detail_seed(&detail);
    let mut title = use_signal(move || first_title.clone());
    let mut body = use_signal(move || first_body.clone());
    let mut category = use_signal(move || first_category);
    let mut intent = use_signal(|| None::<HandbookUpdateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (detail.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != detail.id || seeded.read().1 != current_stamp {
        seeded.set((detail.id.clone(), current_stamp.clone()));
        let (seed_title, seed_body, seed_category) = handbook_detail_seed(&detail);
        title.set(seed_title);
        body.set(seed_body);
        category.set(seed_category);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.update_handbook_article(
                    &want.id,
                    want.expected_version,
                    &want.title,
                    want.category,
                    &want.body,
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                title.set(want.title.clone());
                body.set(want.body.clone());
                category.set(want.category);
                saved_line.set("Draft updated.".to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_handbook_revision(&key_stamp.read().clone());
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
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = handbook_update_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let category_now = *category.read();
    let title_now = title.read().clone();
    let body_now = body.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_update = {
        let locked_now = locked;
        let busy_now = submitting;
        let can_act = detail.editor;
        let article_id = detail.id.clone();
        let version_now = detail.version;
        Callback::new(move |_: ()| {
            if busy_now || !can_act {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            match handbook_draft(&title.read(), &body.read()) {
                Err(message) => validation.set(message),
                Ok((title_text, body_text)) => {
                    let picked = *category.read();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_handbook_update_intent(want, &article_id, version_now, &title_text, &body_text, picked));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(HandbookUpdateIntent {
                        id: article_id.clone(),
                        expected_version: version_now,
                        title: title_text,
                        body: body_text,
                        category: picked,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let retry_update = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    if !detail.editor {
        return rsx! {
            p { class: "app-muted", "Only handbook editors can change articles." }
        };
    }
    rsx! {
        section { class: "app-card app-compose", aria_label: "Edit handbook article",
            h2 { class: "app-h2", "Edit draft" }
            div { class: "app-form-field",
                label { r#for: "app-handbook-edit-title", "Article title" }
                input {
                    id: "app-handbook-edit-title",
                    class: "app-input",
                    r#type: "text",
                    value: "{title_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        title.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "app-handbook-edit-body", "Article body" }
                textarea {
                    id: "app-handbook-edit-body",
                    class: "app-input app-area",
                    rows: "3",
                    value: "{body_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        body.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-scope-row", role: "group", aria_label: "Category",
                for value in [HandbookCategory::Policy, HandbookCategory::Procedure, HandbookCategory::Faq, HandbookCategory::ServiceGuide] {
                    button {
                        key: "{value.as_str()}",
                        class: if category_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if category_now == value { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked || category_now == value {
                                return;
                            }
                            category.set(value);
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                        "{category_label(value)}"
                    }
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{HANDBOOK_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_update.clone())}
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_update.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Save draft" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HandbookRecord(port: Arc<dyn AppsPort>, holding_slug: String, id: String) -> Element {
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| handbook_record_key(&stamp_now, &id));
    let mut applied_key = use_signal(|| handbook_record_key(&stamp_now, &id));
    let mut seen_key = use_signal(|| handbook_record_key(&stamp_now, &id));
    let mut seen_rev = use_signal(move || shared_handbook_revision(&stamp_now));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = handbook_record_key(&current_stamp, &id);
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if *seeded.read() != current_key {
        seeded.set(current_key.clone());
    }
    if *applied_key.read() != current_key {
        applied_key.set(current_key.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let key = seeded.read().clone();
        let want = key.1.clone();
        let got = match p.get_handbook_article(&want, true, None).await {
            Err(AppsError::Forbidden(_)) => {
                p.get_handbook_article(&want, false, None).await
            }
            other => other,
        };
        (key, got)
    });
    use_effect(move || {
        let current = applied_key.read().clone();
        if *seen_key.read() == current {
            return;
        }
        seen_key.set(current.clone());
        seen_rev.set(shared_handbook_revision(&current.0));
        let mut next = record;
        next.restart();
    });
    use_effect(move || {
        let current = shared_handbook_revision(&key_stamp.read().clone());
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = record;
        next.restart();
    });
    let got = record.read().clone();
    let shown_key = got.as_ref().map(|(key, _)| key.clone());
    let record_now = if handbook_record_current(shown_key.as_ref(), &current_key) {
        got.as_ref().map(|(_, result)| result.clone())
    } else {
        None
    };
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Handbook article", &holding_slug)}
            section { class: "app-card", aria_label: "Handbook article",
                h2 { class: "app-h2", "Article {id}" }
                match record_now.as_ref() {
                    None => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                    Some(Err(error)) => fail_block(error, retry),
                    Some(Ok(Some(detail))) => rsx! {
                        {handbook_detail(detail)}
                        {HandbookUpdateForm(port.clone(), holding_slug.clone(), detail.clone())}
                        {HandbookArticleActions(port.clone(), holding_slug.clone(), detail.clone())}
                    },
                    Some(Ok(None)) => not_found("Article not found"),
                }
            }
        }
    }
}

type HandbookKey = (String, String, bool);

#[allow(non_snake_case)]
pub fn HandbookList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<(HandbookKey, HandbookPage)>);
    let mut search_draft = use_signal(String::new);
    let mut search_applied = use_signal(String::new);
    let mut editing = use_signal(|| false);
    let mut picked = use_signal(|| None::<String>);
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
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: HandbookKey = (
            key_stamp.read().clone(),
            search_applied.read().clone(),
            *editing.read(),
        );
        let want = *want_pages.read();
        let mut got: Vec<HandbookPage> = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..want {
            match p.list_handbook(Some(&key.1), key.2, cursor.as_deref()).await {
                Ok(page) => {
                    let next = handbook_cursor(cursor.as_deref(), &page);
                    let done = next.is_none();
                    got.push(page);
                    cursor = next;
                    if done {
                        break;
                    }
                }
                Err(error) => return (key, Err(error)),
            }
        }
        let mut joined = join_handbook_pages(got);
        joined.next_cursor = cursor;
        (key, Ok(joined))
    });
    let record = use_resource(move || {
        let p = live_port.read().clone();
        async move {
            let want = picked.read().clone();
            let edit_now = *editing.read();
            match want {
                Some(id) => p.get_handbook_article(&id, edit_now, None).await,
                None => Ok(None),
            }
        }
    });
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_handbook_revision(&stamp_now));
    use_effect(move || {
        let current = shared_handbook_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = list;
        next.restart();
        let mut again = record;
        again.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        picked.set(None);
        search_draft.set(String::new());
        search_applied.set(String::new());
        editing.set(false);
        want_pages.set(1);
        let mut next = list;
        next.restart();
        let mut again = record;
        again.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        let current: HandbookKey = (
            key_stamp.read().clone(),
            search_applied.read().clone(),
            *editing.read(),
        );
        match got {
            Some((key, Ok(page))) if key == current => {
                shown.set(Some((key, page)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if picked.read().is_some() {
                    picked.set(None);
                }
                if *want_pages.read() != 1 {
                    want_pages.set(1);
                }
            }
            _ => {}
        }
    });
    let current_key: HandbookKey = (
        key_stamp.read().clone(),
        search_applied.read().clone(),
        *editing.read(),
    );
    let got_list = list.read().clone();
    let list_error = match &got_list {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let busy = match &got_list {
        Some((key, _)) => *key != current_key,
        None => true,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == current_key { Some(page) } else { None });
    let fresh_page = match &got_list {
        Some((key, Ok(page))) if *key == current_key => Some(page.clone()),
        _ => None,
    };
    let items_page = shown_page.or(fresh_page);
    let ready = items_page.is_some();
    let denied = list_cleared(list_error.as_ref());
    let loaded = items_page.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let items: Vec<crate::port::HandbookArticle> = if denied {
        Vec::new()
    } else {
        items_page
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default()
    };
    let waiting = !ready && busy && list_error.is_none();
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading\u{2026}".to_owned()
    } else if ready {
        showing_line(items.len(), Some(loaded), "article", "articles")
    } else {
        String::new()
    };
    let filters_active = !search_applied.read().trim().is_empty() || *editing.read();
    let no_matches = ready && items.is_empty() && filters_active && list_error.is_none();
    let no_records = ready && items.is_empty() && !filters_active && list_error.is_none();
    let more = items_page
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want_now = if denied { None } else { picked.read().clone() };
    let draft_now = search_draft.read().clone();
    let applied_now = search_applied.read().clone();
    let editing_now = *editing.read();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut next = list;
        next.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut next = record;
        next.restart();
    });
    let reset_list = Callback::new(move |_: ()| {
        want_pages.set(1);
        shown.set(None);
        picked.set(None);
        let mut next = list;
        next.restart();
        let mut again = record;
        again.restart();
    });
    let apply_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_applied.set(search_draft.read().clone());
            reset_list.call(());
        })
    };
    let clear_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            reset_list.call(());
        })
    };
    let toggle_editing = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            let next = !*editing.read();
            editing.set(next);
            reset_list.call(());
        })
    };
    let load_more = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut again = list;
        again.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if picked.read().is_some() {
                        picked.set(None);
                    }
                }
            },
            style { "{CSS}" }
            {head("Handbook", &holding_slug)}
            {HandbookCompose(port.clone(), holding_slug.clone(), "list")}
            section { class: "app-card", aria_label: "Handbook articles",
                h2 { class: "app-h2", "Handbook articles" }
                div { class: "app-search",
                    label { r#for: "app-handbook-query", "Search articles" }
                    div { class: "app-search-row",
                        input {
                            id: "app-handbook-query",
                            class: "app-input",
                            r#type: "search",
                            placeholder: "Title or guidance",
                            value: "{draft_now}",
                            oninput: move |evt| search_draft.set(evt.value()),
                            onkeydown: move |evt| {
                                if evt.key() == Key::Named(NamedKey::Enter) {
                                    apply_search.call(());
                                }
                            },
                        }
                        button {
                            class: "app-btn",
                            onclick: move |_| apply_search.call(()),
                            "Search"
                        }
                        if !applied_now.trim().is_empty() {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| clear_search.call(()),
                                "Clear search"
                            }
                        }
                    }
                }
                div { class: "app-scope-row", role: "group", aria_label: "Article view",
                    button {
                        class: if !editing_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if !editing_now { "true" } else { "false" },
                        onclick: move |_| {
                            if editing_now {
                                toggle_editing.call(());
                            }
                        },
                        "Published"
                    }
                    button {
                        class: if editing_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if editing_now { "true" } else { "false" },
                        onclick: move |_| {
                            if !editing_now {
                                toggle_editing.call(());
                            }
                        },
                        "Editing drafts"
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search." }
                    }
                }
                if no_records {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No articles yet" }
                        p { class: "app-muted", "New handbook articles will appear here as soon as they are saved." }
                    }
                }
                div { class: "app-rows",
                    for article in items.clone() {
                        button {
                            key: "{article.id}",
                            class: if want_now.as_ref() == Some(&article.id) { "app-row app-row-active" } else { "app-row" },
                            aria_pressed: if want_now.as_ref() == Some(&article.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(article.id.clone()));
                                let mut next = record;
                                next.restart();
                            },
                            span {
                                span { class: "app-row-title", "{article.title}" }
                                span { class: "app-row-sub", "{category_label(article.category)}" }
                            }
                            span { class: "app-row-amount", "{handbook_row(&article).meta}" }
                        }
                    }
                }
                if ready && more {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| load_more.call(()),
                        "Load more articles"
                    }
                }
            }
            if let Some(id) = &want_now {
                section { class: "app-card", aria_label: "Handbook article record",
                    h2 { class: "app-h2", "Article {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {handbook_detail(detail)}
                            {HandbookArticleActions(port.clone(), holding_slug.clone(), detail.clone())}
                        },
                        View::Ready(None) => not_found("Article not found"),
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HandbookEditorList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut user_id = use_signal(String::new);
    let mut intent = use_signal(|| None::<HandbookEditorIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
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
    let editors = use_resource(move || async move {
        let p = live_port.read().clone();
        p.list_handbook_editors().await
    });
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.set_handbook_editor(&want.user_id, want.active, want.expected_version, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        user_id.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = editors;
        next.restart();
        let mut again = apply;
        again.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                saved_line.set(if want.active {
                    "Editor added.".to_owned()
                } else {
                    "Editor removed.".to_owned()
                });
                user_id.set(String::new());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_handbook_revision(&key_stamp.read().clone());
                let mut next = editors;
                next.restart();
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
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !user_id.read().is_empty() {
                user_id.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_list = editors.read();
    let (rows, list_error, editors_version) = match view((*got_list).as_ref()) {
        View::Ready(page) => (page.editors.clone(), None, page.version),
        View::Fail(error) => (Vec::new(), Some(error.clone()), 0),
        View::Wait => (Vec::new(), None, 0),
    };
    let waiting = (*got_list).is_none();
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = handbook_editor_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let user_now = user_id.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_set_editor = {
        let locked_now = locked;
        let busy_now = submitting;
        let version_now = editors_version;
        Callback::new(move |active: bool| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let picked = user_id.read().trim().to_owned();
            if picked.is_empty() {
                validation.set("Write the editor user reference first.".to_owned());
                return;
            }
            if picked.encode_utf16().count() > 160 {
                validation.set("Keep editor references under 160 characters.".to_owned());
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_handbook_editor_intent(want, &picked, active, version_now));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure saving key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            saved_line.set(String::new());
            intent.set(Some(HandbookEditorIntent {
                user_id: picked,
                active,
                expected_version: version_now,
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_editors = Callback::new(move |_: ()| {
        let mut next = editors;
        next.restart();
    });
    let retry_apply = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Handbook editors", &holding_slug)}
            section { class: "app-card", aria_label: "Handbook editors",
                h2 { class: "app-h2", "Handbook editors" }
                if waiting {
                    p { class: "app-muted", "Loading\u{2026}" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_editors)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No editors yet" }
                        p { class: "app-muted", "The handbook owner can appoint editors below." }
                    }
                }
                div { class: "app-rows",
                    for editor in rows.iter() {
                        div { class: "app-row", key: "{editor.user_id}",
                            span {
                                span { class: "app-row-title", "{editor.user_id}" }
                            }
                            span { class: "app-row-amount", "Editor" }
                        }
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "app-handbook-editor-user", "Editor user reference" }
                    input {
                        id: "app-handbook-editor-user",
                        class: "app-input",
                        r#type: "text",
                        placeholder: "user reference",
                        value: "{user_now}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked {
                                return;
                            }
                            user_id.set(evt.value());
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                    }
                }
                if !validation_now.is_empty() {
                    p { class: "app-error", role: "alert", "{validation_now}" }
                }
                if !saved_now.is_empty() {
                    p { class: "app-muted", role: "status", "{saved_now}" }
                }
                if let Some(error) = &apply_error {
                    if locked {
                        p { class: "app-muted", role: "alert", "{HANDBOOK_UNCERTAIN_LINE}" }
                    }
                    {fail_block(error, retry_apply.clone())}
                }
                button {
                    class: "app-btn",
                    disabled: submitting,
                    onclick: move |_| do_set_editor.call(true),
                    "Make editor"
                }
                button {
                    class: "app-btn app-btn-ghost",
                    disabled: submitting,
                    onclick: move |_| do_set_editor.call(false),
                    "Remove editor"
                }
            }
        }
    }
}

#[cfg(test)]
mod handbook_screen_tests {
    use super::*;
    use crate::port::HandbookArticle;

    fn article(id: &str, title: &str) -> HandbookArticle {
        HandbookArticle {
            id: id.to_owned(),
            page_key: "leave-policy".to_owned(),
            version: 2,
            archived: 0,
            revision: 1,
            title: title.to_owned(),
            category: HandbookCategory::Policy,
            excerpt: "How leave works".to_owned(),
            published_at: Some(100),
        }
    }

    fn page(items: Vec<HandbookArticle>, next: Option<&str>) -> HandbookPage {
        HandbookPage {
            items,
            editor: true,
            owner: false,
            next_cursor: next.map(str::to_owned),
            previous_cursor: None,
        }
    }

    #[test]
    fn handbook_draft_trims_title_and_rejects_blank_parts() {
        assert_eq!(
            handbook_draft("  Leave policy  ", "Body text"),
            Ok(("Leave policy".to_owned(), "Body text".to_owned()))
        );
        assert_eq!(
            handbook_draft("   ", "Body text"),
            Err("Write a handbook title first.".to_owned())
        );
        assert_eq!(
            handbook_draft("Leave policy", "   "),
            Err("Write a handbook body first.".to_owned())
        );
        let long_title = "x".repeat(201);
        assert_eq!(
            handbook_draft(&long_title, "Body text"),
            Err("Keep handbook titles under 200 characters.".to_owned())
        );
        let long_body = "x".repeat(40_001);
        assert_eq!(
            handbook_draft("Leave policy", &long_body),
            Err("Keep handbook bodies under 40,000 characters.".to_owned())
        );
    }

    #[test]
    fn handbook_publishable_mirrors_the_server_ready_rule() {
        assert!(handbook_publishable("ab", "cd"));
        assert!(!handbook_publishable("a", "cd"));
        assert!(!handbook_publishable("ab", " c "));
        assert!(!handbook_publishable("  ", "cd"));
    }

    #[test]
    fn handbook_intents_match_only_on_every_field() {
        let intent = HandbookIntent {
            title: "Leave policy".to_owned(),
            body: "Body".to_owned(),
            category: HandbookCategory::Policy,
        };
        assert!(same_handbook_intent(
            &intent,
            "Leave policy",
            "Body",
            HandbookCategory::Policy
        ));
        assert!(!same_handbook_intent(
            &intent,
            "Leave policy",
            "Other",
            HandbookCategory::Policy
        ));
        assert!(!same_handbook_intent(
            &intent,
            "Leave policy",
            "Body",
            HandbookCategory::Faq
        ));
        let action = HandbookActionIntent {
            id: "hb1".to_owned(),
            action: HandbookAction::Publish,
            expected_version: 2,
        };
        assert!(same_handbook_action_intent(
            &action,
            "hb1",
            HandbookAction::Publish,
            2
        ));
        assert!(!same_handbook_action_intent(
            &action,
            "hb1",
            HandbookAction::Archive,
            2
        ));
        assert!(!same_handbook_action_intent(
            &action,
            "hb1",
            HandbookAction::Publish,
            3
        ));
        let editor = HandbookEditorIntent {
            user_id: "editor1".to_owned(),
            active: true,
            expected_version: 1,
        };
        assert!(same_handbook_editor_intent(&editor, "editor1", true, 1));
        assert!(!same_handbook_editor_intent(&editor, "editor1", false, 1));
        let update = HandbookUpdateIntent {
            id: "hb1".to_owned(),
            expected_version: 2,
            title: "Leave policy".to_owned(),
            body: "Body".to_owned(),
            category: HandbookCategory::Policy,
        };
        assert!(same_handbook_update_intent(
            &update,
            "hb1",
            2,
            "Leave policy",
            "Body",
            HandbookCategory::Policy
        ));
        assert!(!same_handbook_update_intent(
            &update,
            "hb1",
            3,
            "Leave policy",
            "Body",
            HandbookCategory::Policy
        ));
    }

    #[test]
    fn handbook_join_dedupes_and_cursor_never_repeats() {
        let first = page(vec![article("hb1", "One")], Some("c1"));
        let second = page(
            vec![article("hb1", "One again"), article("hb2", "Two")],
            Some("c2"),
        );
        let joined = join_handbook_pages(vec![first.clone(), second]);
        assert_eq!(joined.items.len(), 2);
        assert_eq!(joined.items[0].title, "One");
        assert_eq!(joined.next_cursor.as_deref(), Some("c2"));
        assert!(joined.editor);
        assert_eq!(handbook_cursor(Some("c0"), &first), Some("c1".to_owned()));
        assert_eq!(handbook_cursor(Some("c1"), &first), None);
        assert_eq!(handbook_cursor(Some("c2"), &handbook_rows_page()), None);
        let rows = handbook_rows(&joined);
        assert_eq!(rows[0].meta, "Published");
        assert_eq!(rows[0].sub, "How leave works");
    }

    fn handbook_rows_page() -> HandbookPage {
        page(vec![article("hb3", "Three")], Some("c2"))
    }

    #[test]
    fn handbook_draft_meta_and_action_lines() {
        let mut draft = article("hb1", "Draft");
        draft.published_at = None;
        assert_eq!(handbook_row(&draft).meta, "Draft");
        let mut archived = article("hb1", "Old");
        archived.archived = 1;
        assert_eq!(handbook_row(&archived).meta, "Archived");
        assert_eq!(handbook_action_line(HandbookAction::Publish), "Article published.");
        assert_eq!(handbook_action_line(HandbookAction::Archive), "Article archived.");
        assert_eq!(handbook_action_line(HandbookAction::Restore), "Article restored.");
        assert_eq!(category_label(HandbookCategory::ServiceGuide), "Service guide");
    }

    fn detail(
        id: &str,
        title: &str,
        body: &str,
        category: HandbookCategory,
    ) -> HandbookDetail {
        HandbookDetail {
            id: id.to_owned(),
            version: 2,
            draft_revision: Some(1),
            published_revision: Some(1),
            archived: 0,
            editor: true,
            owner: false,
            revision: crate::port::HandbookRevision {
                revision: 1,
                title: title.to_owned(),
                category,
                body: body.to_owned(),
                created_by: "editor1".to_owned(),
                created_at: 100,
                published_by: None,
                published_at: Some(100),
            },
            history: Vec::new(),
        }
    }

    #[test]
    fn handbook_seed_follows_the_current_detail() {
        let first = detail(
            "hb1",
            "Leave policy",
            "Leave body",
            HandbookCategory::Policy,
        );
        let second = detail(
            "hb2",
            "Travel guide",
            "Travel body",
            HandbookCategory::ServiceGuide,
        );
        assert_eq!(
            handbook_detail_seed(&first),
            (
                "Leave policy".to_owned(),
                "Leave body".to_owned(),
                HandbookCategory::Policy
            )
        );
        assert_eq!(
            handbook_detail_seed(&second),
            (
                "Travel guide".to_owned(),
                "Travel body".to_owned(),
                HandbookCategory::ServiceGuide
            )
        );
    }

    #[test]
    fn handbook_record_key_separates_article_and_scope() {
        let first = handbook_record_key("acme|co1", "hb1");
        assert!(handbook_record_current(Some(&first), &first));
        assert!(!handbook_record_current(
            Some(&first),
            &handbook_record_key("acme|co1", "hb2")
        ));
        assert!(!handbook_record_current(
            Some(&first),
            &handbook_record_key("acme|co2", "hb1")
        ));
        assert!(!handbook_record_current(None, &first));
    }

    #[test]
    fn handbook_revision_map_bumps_per_key() {
        let mut map = BTreeMap::new();
        assert_eq!(handbook_revision_of(&map, "acme"), 0);
        bump_handbook_revision(&mut map, "acme");
        bump_handbook_revision(&mut map, "acme");
        bump_handbook_revision(&mut map, "other");
        assert_eq!(handbook_revision_of(&map, "acme"), 2);
        assert_eq!(handbook_revision_of(&map, "other"), 1);
    }
}
