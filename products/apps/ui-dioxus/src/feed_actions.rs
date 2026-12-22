use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, FeedActionReceipt, Post, PostComment, PostRevision, Story, StoryAudience,
    StoryTheme,
};
use crate::screens::{
    Row, browse_cleared, bump_shared_revision, fail_block, latch_after, list_cleared, menu_stamp,
};

pub const STORY_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this story may already have been published. Try again resends exactly this title, text, audience and theme under the same reference, so it cannot publish a duplicate. Publishing is locked until this resolves; changing workspace scope discards the held reference.";
pub const STORY_ARCHIVE_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this story may already have been archived. Try again resends the same archive under the same reference and version, so it cannot archive twice. Archiving is locked until this resolves; changing workspace scope discards the held reference.";
pub const POST_RECORD_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this change may already have been saved. Try again resends exactly this change under the same reference, so it cannot apply twice. Editing is locked until this resolves; changing workspace scope discards the held reference.";
pub const COMMENT_RECORD_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this comment change may already have been saved. Try again resends exactly this change under the same reference, so it cannot apply twice. Editing is locked until this resolves; changing workspace scope discards the held reference.";
pub const REPORT_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this report may already have been sent. Try again resends the same report under the same reference, so it cannot send a duplicate. Reporting is locked until this resolves; changing workspace scope discards the held reference.";
pub const TOPIC_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this topic following may already have been saved. Try again resends the same choice under the same reference. Topic following is locked until this resolves; changing workspace scope discards the held reference.";

pub type FeedActionKey = String;

static FEED_ACTION_REVISIONS: GlobalSignal<BTreeMap<FeedActionKey, u64>> =
    GlobalSignal::new(|| BTreeMap::<FeedActionKey, u64>::new());

pub fn feed_action_revision_of(map: &BTreeMap<FeedActionKey, u64>, key: &FeedActionKey) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_feed_action_revision(map: &mut BTreeMap<FeedActionKey, u64>, key: &FeedActionKey) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.clone(), next);
}

pub fn shared_feed_action_revision(key: &FeedActionKey) -> u64 {
    let store = FEED_ACTION_REVISIONS.read();
    feed_action_revision_of(&store, key)
}

pub fn bump_shared_feed_action_revision(key: &FeedActionKey) {
    let mut store = FEED_ACTION_REVISIONS.write();
    bump_feed_action_revision(&mut store, key);
}

pub fn story_row(story: &Story) -> Row {
    Row {
        id: story.id.clone(),
        title: story.title.clone(),
        sub: format!("{} \u{00b7} {}", story.author_name, story.audience),
        meta: format!("{} \u{00b7} version {}", story.theme, story.version),
    }
}

pub fn revision_row(revision: &PostRevision) -> Row {
    Row {
        id: format!("v{}", revision.prior_version),
        title: format!("{} \u{00b7} version {}", revision.action, revision.prior_version),
        sub: revision.body.clone(),
        meta: revision.created_at.to_string(),
    }
}

pub fn story_draft(title: &str, body: &str) -> Result<(String, String), String> {
    let title = crate::compose::js_trim(title);
    if title.is_empty() {
        return Err("Give the story a title first.".to_owned());
    }
    if title.chars().count() > 80 {
        return Err("Keep story titles under 80 characters.".to_owned());
    }
    let body = crate::compose::js_trim(body);
    if body.is_empty() {
        return Err("Write the story first.".to_owned());
    }
    if body.chars().count() > 500 {
        return Err("Keep stories under 500 characters.".to_owned());
    }
    Ok((title.to_owned(), body.to_owned()))
}

pub fn report_draft(reason: &str) -> Result<String, String> {
    let reason = crate::compose::js_trim(reason);
    if reason.is_empty() {
        return Err("Say why you are reporting this post.".to_owned());
    }
    if reason.chars().count() > 2000 {
        return Err("Keep reports under 2,000 characters.".to_owned());
    }
    Ok(reason.to_owned())
}

pub fn post_record_draft(body: &str) -> Result<String, String> {
    let text = crate::compose::js_trim(body);
    if text.is_empty() {
        return Err("Write the edited post first.".to_owned());
    }
    if text.chars().count() > 3000 {
        return Err("Keep posts under 3,000 characters.".to_owned());
    }
    Ok(text.to_owned())
}

pub fn comment_record_draft(body: &str) -> Result<String, String> {
    let text = crate::compose::js_trim(body);
    if text.is_empty() {
        return Err("Write the edited comment first.".to_owned());
    }
    if text.chars().count() > 10_000 {
        return Err("Keep comments under 10,000 characters.".to_owned());
    }
    Ok(text.to_owned())
}

pub fn tag_draft(tag: &str) -> Result<String, String> {
    let value = crate::compose::js_trim(tag).to_ascii_lowercase();
    let bytes = value.as_bytes();
    let valid = !bytes.is_empty()
        && bytes.len() <= 40
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes[1..]
            .iter()
            .all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            });
    if !valid {
        return Err("Use a topic tag of up to 40 characters starting with a letter or digit."
            .to_owned());
    }
    Ok(value)
}

pub fn story_audience_label(audience: StoryAudience) -> &'static str {
    match audience {
        StoryAudience::Holding => "the whole company",
        StoryAudience::Branch => "your branch",
    }
}

pub fn story_theme_label(theme: StoryTheme) -> &'static str {
    match theme {
        StoryTheme::Sage => "Sage",
        StoryTheme::Sunset => "Sunset",
        StoryTheme::Sky => "Sky",
        StoryTheme::Plum => "Plum",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryIntent {
    pub title: String,
    pub body: String,
    pub audience: StoryAudience,
    pub theme: StoryTheme,
}

pub fn same_story_intent(
    held: &StoryIntent,
    title: &str,
    body: &str,
    audience: StoryAudience,
    theme: StoryTheme,
) -> bool {
    held.title == title && held.body == body && held.audience == audience && held.theme == theme
}

pub fn story_locked(
    held: Option<&StoryIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoryArchiveIntent {
    pub id: String,
    pub expected_version: i64,
}

pub fn same_story_archive_intent(
    held: &StoryArchiveIntent,
    id: &str,
    expected_version: i64,
) -> bool {
    held.id == id && held.expected_version == expected_version
}

pub fn story_archive_locked(
    held: Option<&StoryArchiveIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostRecordKind {
    Edit,
    Retract,
    Hide,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostRecordIntent {
    pub id: String,
    pub kind: PostRecordKind,
    pub expected_version: Option<i64>,
    pub body: String,
}

pub fn same_post_record_intent(
    held: &PostRecordIntent,
    id: &str,
    kind: PostRecordKind,
    expected_version: Option<i64>,
    body: &str,
) -> bool {
    held.id == id
        && held.kind == kind
        && held.expected_version == expected_version
        && (kind != PostRecordKind::Edit || held.body == body)
}

pub fn post_record_locked(
    held: Option<&PostRecordIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn post_record_line(kind: PostRecordKind) -> &'static str {
    match kind {
        PostRecordKind::Edit => "Post updated.",
        PostRecordKind::Retract => "Post retracted.",
        PostRecordKind::Hide => "Post hidden from the team.",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentRecordKind {
    Edit,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentRecordIntent {
    pub post_id: String,
    pub comment_id: String,
    pub kind: CommentRecordKind,
    pub body: String,
}

pub fn same_comment_record_intent(
    held: &CommentRecordIntent,
    post_id: &str,
    comment_id: &str,
    kind: CommentRecordKind,
    body: &str,
) -> bool {
    held.post_id == post_id
        && held.comment_id == comment_id
        && held.kind == kind
        && (kind != CommentRecordKind::Edit || held.body == body)
}

pub fn comment_record_locked(
    held: Option<&CommentRecordIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn comment_record_line(kind: CommentRecordKind) -> &'static str {
    match kind {
        CommentRecordKind::Edit => "Comment updated.",
        CommentRecordKind::Remove => "Comment removed.",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportIntent {
    pub post_id: String,
    pub reason: String,
}

pub fn same_report_intent(held: &ReportIntent, post_id: &str, reason: &str) -> bool {
    held.post_id == post_id && held.reason == reason
}

pub fn report_locked(
    held: Option<&ReportIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicFollowIntent {
    pub tag: String,
    pub active: bool,
}

pub fn same_topic_follow_intent(held: &TopicFollowIntent, tag: &str, active: bool) -> bool {
    held.tag == tag && held.active == active
}

pub fn topic_follow_locked(
    held: Option<&TopicFollowIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn topic_follow_line(tag: &str, active: bool) -> String {
    if active {
        format!("Following #{tag}.")
    } else {
        format!("Unfollowed #{tag}.")
    }
}

#[allow(non_snake_case)]
pub fn StoryCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut title = use_signal(String::new);
    let mut body = use_signal(String::new);
    let mut intent = use_signal(|| None::<StoryIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let branch_first = port.branch_scoped();
    let mut audience = use_signal(move || {
        if branch_first {
            StoryAudience::Branch
        } else {
            StoryAudience::Holding
        }
    });
    let mut theme = use_signal(|| StoryTheme::Sage);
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
                p.publish_story(&want.title, &want.body, want.audience, want.theme, &held)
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
        title.set(String::new());
        body.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
        audience.set(if port_reset.branch_scoped() {
            StoryAudience::Branch
        } else {
            StoryAudience::Holding
        });
        theme.set(StoryTheme::Sage);
        let mut next = publish;
        next.restart();
    });
    use_effect(move || {
        let got = publish.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                title.set(String::new());
                body.set(String::new());
                notice.set(format!(
                    "Story shared with {}.",
                    story_audience_label(want.audience)
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_feed_action_revision(&key_stamp.read().clone());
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
            if !notice.read().is_empty() {
                notice.set(String::new());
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
    let locked = story_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let branch_now = port.branch_scoped();
    let audience_now = *audience.read();
    let theme_now = *theme.read();
    let title_now = title.read().clone();
    let body_now = body.read().clone();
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
            match story_draft(&title.read(), &body.read()) {
                Err(message) => validation.set(message),
                Ok((clean_title, clean_body)) => {
                    let audience_pick = *audience.read();
                    if audience_pick == StoryAudience::Branch && !branch_ok {
                        validation.set(
                            "Branch sharing needs a branch in your work context.".to_owned(),
                        );
                        return;
                    }
                    let theme_pick = *theme.read();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_story_intent(want, &clean_title, &clean_body, audience_pick, theme_pick));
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
                    intent.set(Some(StoryIntent {
                        title: clean_title,
                        body: clean_body,
                        audience: audience_pick,
                        theme: theme_pick,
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
                                "A secure posting key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                notice.set(String::new());
                let mut next = publish;
                next.restart();
                return;
            }
            do_publish.call(());
        })
    };
    let title_id = format!("app-story-{surface}-title");
    let body_id = format!("app-story-{surface}-body");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Share a story",
            h2 { class: "app-h2", "Share a story" }
            p { class: "app-muted", "Share with" }
            div { class: "app-scope-row", role: "group", aria_label: "Audience",
                for (label, value) in [("My branch", StoryAudience::Branch), ("Whole company", StoryAudience::Holding)] {
                    button {
                        key: "{label}",
                        class: if audience_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if audience_now == value { "true" } else { "false" },
                        disabled: submitting || locked || (value == StoryAudience::Branch && !branch_now),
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
            p { class: "app-muted", "Theme" }
            div { class: "app-scope-row", role: "group", aria_label: "Theme",
                for value in [StoryTheme::Sage, StoryTheme::Sunset, StoryTheme::Sky, StoryTheme::Plum] {
                    button {
                        key: "{value:?}",
                        class: if theme_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if theme_now == value { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked || theme_now == value {
                                return;
                            }
                            theme.set(value);
                            held_key.set(String::new());
                            notice.set(String::new());
                        },
                        "{story_theme_label(value)}"
                    }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{title_id}", "Story title" }
                input {
                    id: "{title_id}",
                    class: "app-input",
                    maxlength: "80",
                    placeholder: "A short story title",
                    value: "{title_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        title.set(evt.value());
                        held_key.set(String::new());
                        notice.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{body_id}", "Write a story" }
                textarea {
                    id: "{body_id}",
                    class: "app-input app-area",
                    rows: "3",
                    maxlength: "500",
                    placeholder: "Share a short story with your team",
                    value: "{body_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        body.set(evt.value());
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
                    p { class: "app-muted", role: "alert", "{STORY_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_publish.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this story, so it was not shared. Correct the text above and try again." }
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
                if !submitting { "Post story" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StoryList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut shown = use_signal(|| None::<Vec<Story>>);
    let mut archive_intent = use_signal(|| None::<StoryArchiveIntent>);
    let mut held_key = use_signal(String::new);
    let mut notice = use_signal(String::new);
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
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        p.list_stories().await
    });
    let archive = use_resource(move || async move {
        let p = live_port.read().clone();
        match archive_intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.archive_story(&want.id, want.expected_version, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_feed_action_revision(&stamp_now));
    use_effect(move || {
        let current = shared_feed_action_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        archive_intent.set(None);
        held_key.set(String::new());
        notice.set(String::new());
        latched.set(false);
        let mut next = list;
        next.restart();
        let mut again = archive;
        again.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        match got {
            Some(Ok(stories)) => shown.set(Some(stories)),
            Some(Err(error)) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = archive.read();
        let Some(want) = archive_intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                notice.set(format!("Archived \u{201c}{}\u{201d}.", want.id));
                archive_intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                bump_shared_feed_action_revision(&key_stamp.read().clone());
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
        let got = archive.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !notice.read().is_empty() {
                notice.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_list = list.read().clone();
    let got_archive = archive.read();
    let archive_now = archive_intent.read().clone();
    let archive_error = match ((*got_archive).as_ref(), &archive_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let archiving = archive_now.is_some() && (*got_archive).is_none();
    let archive_locked_now = story_archive_locked(
        archive_now.as_ref(),
        &held_key.read(),
        archive_error.as_ref(),
        *latched.read(),
    );
    let retry_list = {
        Callback::new(move |_: ()| {
            let mut next = list;
            next.restart();
        })
    };
    let retry_archive = {
        let locked_now = archive_locked_now;
        Callback::new(move |_: ()| {
            if locked_now {
                let mut next = archive;
                next.restart();
            }
        })
    };
    let do_archive = {
        let locked_now = archive_locked_now;
        let busy_now = archiving;
        Callback::new(move |(id, version): (String, i64)| {
            if busy_now {
                return;
            }
            if locked_now {
                let mut next = archive;
                next.restart();
                return;
            }
            let same = matches!(archive_intent.read().as_ref(), Some(want) if same_story_archive_intent(want, &id, version));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        notice.set("A secure archiving key could not be created. Try again.".to_owned());
                        return;
                    }
                }
            }
            notice.set(String::new());
            archive_intent.set(Some(StoryArchiveIntent {
                id,
                expected_version: version,
            }));
            let mut next = archive;
            next.restart();
        })
    };
    let stories_now = shown.read().clone();
    let notice_now = notice.read().clone();
    let is_forbidden = matches!(&archive_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card", aria_label: "Stories",
            { StoryCompose(port.clone(), holding_slug.clone(), "stories") }
            h2 { class: "app-h2", "Stories" }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if let Some(error) = &archive_error {
                if archive_locked_now {
                    p { class: "app-muted", role: "alert", "{STORY_ARCHIVE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_archive.clone())}
                if is_forbidden {
                    p { class: "app-muted", "Only the story author can archive a story." }
                }
            }
            match &got_list {
                None => rsx! { p { class: "app-muted", "Loading stories\u{2026}" } },
                Some(Err(error)) => rsx! {
                    {fail_block(error, retry_list.clone())}
                    if list_cleared(Some(error)) {
                        p { class: "app-muted", "Sign in with a holding role to see stories." }
                    }
                },
                Some(Ok(_)) => rsx! {
                    match &stories_now {
                        None => rsx! { p { class: "app-muted", "Loading stories\u{2026}" } },
                        Some(stories) if stories.is_empty() => rsx! {
                            p { class: "app-muted", "No stories yet." }
                        },
                        Some(stories) => rsx! {
                            for story in stories.clone() {
                                article { key: "{story.id}", class: "app-row-card",
                                    h3 { class: "app-h3", "{story.title}" }
                                    p { class: "app-muted", "{story_row(&story).sub}" }
                                    p { "{story.body}" }
                                    p { class: "app-muted", "{story_row(&story).meta}" }
                                    button {
                                        class: "app-btn app-btn-ghost",
                                        disabled: archiving || archive_locked_now,
                                        onclick: {
                                            let id = story.id.clone();
                                            let version = story.version;
                                            move |_| do_archive.call((id.clone(), version))
                                        },
                                        "Archive story"
                                    }
                                }
                            }
                        },
                    }
                },
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostRevisionList(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    post_id: String,
) -> Element {
    let mut shown = use_signal(|| None::<Vec<PostRevision>>);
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
    let list_id = post_id.clone();
    let list = use_resource(move || {
        let list_id = list_id.clone();
        async move {
            let p = live_port.read().clone();
            p.list_post_revisions(&list_id).await
        }
    });
    let stamp_key = stamp_now.clone();
    let watched_id = post_id.clone();
    let seen_id = watched_id.clone();
    let mut seen_rev = use_signal(move || {
        shared_feed_action_revision(&format!("{}\u{1f}{}", stamp_now, seen_id))
    });
    use_effect(move || {
        let current =
            shared_feed_action_revision(&format!("{}\u{1f}{}", stamp_key, watched_id));
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        match got {
            Some(Ok(revisions)) => shown.set(Some(revisions)),
            Some(Err(error)) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
            }
            _ => {}
        }
    });
    let got_list = list.read().clone();
    let retry_list = {
        Callback::new(move |_: ()| {
            let mut next = list;
            next.restart();
        })
    };
    rsx! {
        section { class: "app-card", aria_label: "Post history",
            h2 { class: "app-h2", "Post history" }
            match &got_list {
                None => rsx! { p { class: "app-muted", "Loading history\u{2026}" } },
                Some(Err(error)) => rsx! {
                    {fail_block(error, retry_list.clone())}
                    if matches!(error, AppsError::NotFound) {
                        p { class: "app-muted", "History is visible to the post author." }
                    }
                    if list_cleared(Some(error)) {
                        p { class: "app-muted", "Sign in with a holding role to see this history." }
                    }
                },
                Some(Ok(_)) => rsx! {
                    match &shown.read().clone() {
                        None => rsx! { p { class: "app-muted", "Loading history\u{2026}" } },
                        Some(revisions) if revisions.is_empty() => rsx! {
                            p { class: "app-muted", "No earlier versions." }
                        },
                        Some(revisions) => rsx! {
                            for revision in revisions.clone() {
                                article { key: "{revision.prior_version}", class: "app-row-card",
                                    h3 { class: "app-h3", "{revision_row(&revision).title}" }
                                    p { "{revision.body}" }
                                    p { class: "app-muted", "{revision_row(&revision).meta}" }
                                }
                            }
                        },
                    }
                },
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostRecordActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    post: Post,
) -> Element {
    let post_id = post.id.clone();
    let post_version = post.version;
    let mut draft = use_signal(|| post.body.clone());
    let mut intent = use_signal(|| None::<PostRecordIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (post.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != post.id || seeded.read().1 != current_stamp {
        seeded.set((post.id.clone(), current_stamp.clone()));
        draft.set(post.body.clone());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let result: Result<FeedActionReceipt, AppsError> = match want.kind {
                    PostRecordKind::Edit => {
                        p.edit_post(
                            &want.id,
                            want.expected_version.unwrap_or(0),
                            &want.body,
                            &held,
                        )
                        .await
                    }
                    PostRecordKind::Retract => p.retract_post(&want.id, &held).await,
                    PostRecordKind::Hide => p.hide_post(&want.id, &held).await,
                };
                result.map(Some)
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
        notice.set(String::new());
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
                notice.set(post_record_line(want.kind).to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let stamp = key_stamp.read().clone();
                bump_shared_feed_action_revision(&format!("{}\u{1f}{}", stamp, want.id));
                crate::compose::bump_shared_feed_revision(&stamp);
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
            if !notice.read().is_empty() {
                notice.set(String::new());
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
    let locked = post_record_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let retry_apply = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                let mut next = apply;
                next.restart();
            }
        })
    };
    let do_edit = {
        let locked_now = locked;
        let busy_now = submitting;
        let edit_id = post_id.clone();
        let edit_version = post_version;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let Some(version) = edit_version else {
                validation.set("Refresh this post to edit it.".to_owned());
                return;
            };
            match post_record_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(clean) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_post_record_intent(want, &edit_id, PostRecordKind::Edit, Some(version), &clean));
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
                    notice.set(String::new());
                    intent.set(Some(PostRecordIntent {
                        id: edit_id.clone(),
                        kind: PostRecordKind::Edit,
                        expected_version: Some(version),
                        body: clean,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let do_simple = {
        let locked_now = locked;
        let busy_now = submitting;
        let simple_id = post_id.clone();
        Callback::new(move |kind: PostRecordKind| {
            if busy_now {
                return;
            }
            if locked_now {
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_post_record_intent(want, &simple_id, kind, None, ""));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation
                            .set("A secure saving key could not be created. Try again.".to_owned());
                        return;
                    }
                }
            }
            validation.set(String::new());
            notice.set(String::new());
            intent.set(Some(PostRecordIntent {
                id: simple_id.clone(),
                kind,
                expected_version: None,
                body: String::new(),
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let edit_id_attr = format!("app-post-{post_id}-edit");
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&apply_error, Some(AppsError::Conflict(_)));
    rsx! {
        div { class: "app-compose-actions",
            p { class: "app-muted", "Post actions" }
            if post_version.is_none() {
                p { class: "app-muted", "Refresh this post to edit it." }
            }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{POST_RECORD_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_apply.clone())}
                if is_forbidden {
                    p { class: "app-muted", "Only the post author can edit or retract a post, and hiding needs a reviewer role." }
                }
                if is_conflict {
                    p { class: "app-muted", "This post changed since it was loaded. Refresh it, then try again." }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{edit_id_attr}", "Edit this post" }
                textarea {
                    id: "{edit_id_attr}",
                    class: "app-input app-area",
                    rows: "2",
                    maxlength: "3000",
                    value: "{draft_now}",
                    disabled: submitting || locked || post_version.is_none(),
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
            button {
                class: "app-btn",
                disabled: submitting || post_version.is_none(),
                onclick: move |_| do_edit.call(()),
                "Save edit"
            }
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_simple.call(PostRecordKind::Retract),
                "Retract post"
            }
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_simple.call(PostRecordKind::Hide),
                "Hide post"
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CommentRecordActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    post_id: String,
    comment: PostComment,
) -> Element {
    let comment_id = comment.id.clone();
    let mut draft = use_signal(|| comment.body.clone());
    let mut intent = use_signal(|| None::<CommentRecordIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (comment.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != comment.id || seeded.read().1 != current_stamp {
        seeded.set((comment.id.clone(), current_stamp.clone()));
        draft.set(comment.body.clone());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let result: Result<FeedActionReceipt, AppsError> = match want.kind {
                    CommentRecordKind::Edit => {
                        p.edit_comment(&want.post_id, &want.comment_id, &want.body, &held)
                            .await
                    }
                    CommentRecordKind::Remove => {
                        p.remove_comment(&want.post_id, &want.comment_id, &held).await
                    }
                };
                result.map(Some)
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
        notice.set(String::new());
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
                notice.set(comment_record_line(want.kind).to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_revision(&(want.post_id.clone(), key_stamp.read().clone()));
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
            if !notice.read().is_empty() {
                notice.set(String::new());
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
    let locked = comment_record_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let retry_apply = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                let mut next = apply;
                next.restart();
            }
        })
    };
    let do_edit = {
        let locked_now = locked;
        let busy_now = submitting;
        let edit_post = post_id.clone();
        let edit_comment = comment_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            match comment_record_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(clean) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_comment_record_intent(want, &edit_post, &edit_comment, CommentRecordKind::Edit, &clean));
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
                    notice.set(String::new());
                    intent.set(Some(CommentRecordIntent {
                        post_id: edit_post.clone(),
                        comment_id: edit_comment.clone(),
                        kind: CommentRecordKind::Edit,
                        body: clean,
                    }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let do_remove = {
        let locked_now = locked;
        let busy_now = submitting;
        let remove_post = post_id.clone();
        let remove_comment = comment_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_comment_record_intent(want, &remove_post, &remove_comment, CommentRecordKind::Remove, ""));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation
                            .set("A secure saving key could not be created. Try again.".to_owned());
                        return;
                    }
                }
            }
            validation.set(String::new());
            notice.set(String::new());
            intent.set(Some(CommentRecordIntent {
                post_id: remove_post.clone(),
                comment_id: remove_comment.clone(),
                kind: CommentRecordKind::Remove,
                body: String::new(),
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let edit_id_attr = format!("app-comment-{comment_id}-edit");
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        div { class: "app-compose-actions",
            p { class: "app-muted", "Comment actions" }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{COMMENT_RECORD_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_apply.clone())}
                if is_forbidden {
                    p { class: "app-muted", "Only the comment author can edit it, and removing needs the author or a reviewer role." }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{edit_id_attr}", "Edit this comment" }
                textarea {
                    id: "{edit_id_attr}",
                    class: "app-input app-area",
                    rows: "2",
                    maxlength: "10000",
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
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_edit.call(()),
                "Save edit"
            }
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_remove.call(()),
                "Remove comment"
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReportForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    post_id: String,
    surface: &'static str,
) -> Element {
    let mut draft = use_signal(String::new);
    let mut intent = use_signal(|| None::<ReportIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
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
    let send = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.report_post(&want.post_id, &want.reason, &held)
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
        draft.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
        latched.set(false);
        let mut next = send;
        next.restart();
    });
    use_effect(move || {
        let got = send.read();
        let Some(_want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                draft.set(String::new());
                notice.set("Report sent. Thank you.".to_owned());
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
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = send.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !draft.read().is_empty() {
                draft.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !notice.read().is_empty() {
                notice.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_send = send.read();
    let intent_now = intent.read().clone();
    let send_error = match ((*got_send).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(send_error.as_ref());
    let submitting = intent_now.is_some() && (*got_send).is_none();
    let locked = report_locked(
        intent_now.as_ref(),
        &held_key.read(),
        send_error.as_ref(),
        *latched.read(),
    );
    let do_send = {
        let locked_now = locked;
        let busy_now = submitting;
        let target_id = post_id.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            match report_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(reason) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_report_intent(want, &target_id, &reason));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure reporting key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    notice.set(String::new());
                    intent.set(Some(ReportIntent {
                        post_id: target_id.clone(),
                        reason,
                    }));
                    let mut next = send;
                    next.restart();
                }
            }
        })
    };
    let retry_send = {
        let do_send = do_send.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            if has_intent && draft.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure reporting key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                notice.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            do_send.call(());
        })
    };
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let draft_id = format!("app-report-{surface}-draft");
    let is_invalid = matches!(&send_error, Some(AppsError::Invalid(_)));
    rsx! {
        div { class: "app-compose-actions",
            p { class: "app-muted", "Report this post" }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if let Some(error) = &send_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{REPORT_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_send.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this report. Correct the reason above and try again." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not sent." }
            }
            div { class: "app-form-field",
                label { r#for: "{draft_id}", "Why are you reporting this post?" }
                textarea {
                    id: "{draft_id}",
                    class: "app-input app-area",
                    rows: "2",
                    maxlength: "2000",
                    placeholder: "Tell the reviewers what is wrong",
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
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_send.call(()),
                if submitting { "Sending\u{2026}" }
                if !submitting { "Send report" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TopicFollowForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut draft = use_signal(String::new);
    let mut intent = use_signal(|| None::<TopicFollowIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut notice = use_signal(String::new);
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
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.set_topic_follow(&want.tag, want.active, &held)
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
        draft.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        notice.set(String::new());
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
                notice.set(topic_follow_line(&want.tag, want.active));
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
            if !draft.read().is_empty() {
                draft.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !notice.read().is_empty() {
                notice.set(String::new());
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
    let denied = browse_cleared(apply_error.as_ref());
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = topic_follow_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let do_follow = {
        let locked_now = locked;
        let busy_now = submitting;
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
            match tag_draft(&draft.read()) {
                Err(message) => validation.set(message),
                Ok(tag) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_topic_follow_intent(want, &tag, active));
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
                    notice.set(String::new());
                    intent.set(Some(TopicFollowIntent { tag, active }));
                    let mut next = apply;
                    next.restart();
                }
            }
        })
    };
    let retry_follow = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                let mut next = apply;
                next.restart();
            }
        })
    };
    let draft_now = draft.read().clone();
    let validation_now = validation.read().clone();
    let notice_now = notice.read().clone();
    let draft_id = format!("app-topic-{surface}-draft");
    rsx! {
        div { class: "app-compose-actions",
            p { class: "app-muted", "Follow a topic" }
            if !notice_now.is_empty() {
                p { class: "app-muted", role: "status", "{notice_now}" }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{TOPIC_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_follow.clone())}
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
            div { class: "app-form-field",
                label { r#for: "{draft_id}", "Topic tag" }
                input {
                    id: "{draft_id}",
                    class: "app-input",
                    maxlength: "40",
                    placeholder: "e.g. safety",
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
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_follow.call(true),
                "Follow topic"
            }
            button {
                class: "app-btn app-btn-ghost",
                disabled: submitting,
                onclick: move |_| do_follow.call(false),
                "Unfollow topic"
            }
        }
    }
}
