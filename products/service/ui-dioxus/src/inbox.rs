use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{InboxAct, InboxItem, InboxPage, InboxReceipt, ServiceError, ServicePort};
use crate::shared::{CSS, Row, SvcPort, View, collab_error, collab_view_only, fail_block, head, join_bits, retryable, scope_key, stamp, stamp_at, view};
use crate::issue::{intent_key};

pub fn inbox_actions(item: &InboxItem, can_write: bool) -> Vec<InboxAct> {
    if !can_write || item.id.trim().is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    if item.read_at.is_none() {
        out.push(InboxAct::MarkRead);
    } else {
        out.push(InboxAct::MarkUnread);
    }
    if item.archived_at.is_none() {
        out.push(InboxAct::Archive);
    } else {
        out.push(InboxAct::Restore);
    }
    out
}

pub fn inbox_draft_ok(act: InboxAct, item: &InboxItem, can_write: bool) -> bool {
    inbox_actions(item, can_write).contains(&act)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxDraft {
    pub id: String,
    pub act: InboxAct,
    pub key: String,
}

pub fn inbox_replay_held(
    held: Option<&InboxDraft>,
    item_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.id == item_id) && error.is_some_and(retryable)
}

pub fn inbox_receipt_matches(draft: &InboxDraft, receipt: &InboxReceipt) -> bool {
    if receipt.id != draft.id.trim() || draft.key.trim().is_empty() {
        return false;
    }
    let (read, archived) = draft.act.patch();
    let stamp_ok = |want: Option<bool>, got: Option<i64>| match want {
        None => true,
        Some(true) => got.is_some(),
        Some(false) => got.is_none(),
    };
    stamp_ok(read, receipt.read_at) && stamp_ok(archived, receipt.archived_at)
}

pub fn inbox_row(item: &InboxItem) -> Row {
    let title = if item.preview.trim().is_empty() {
        join_bits(&[&item.category, &item.source_type])
    } else {
        item.preview.trim().to_owned()
    };
    let tag = if item.archived_at.is_some() {
        "archived"
    } else if item.read_at.is_some() {
        "read"
    } else {
        "unread"
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[
            &item.source_type,
            &item.source_id,
            &stamp_at(&Some(item.delivered_at)),
        ]),
        tag: tag.to_owned(),
    }
}

pub fn inbox_rows(page: &InboxPage) -> Vec<Row> {
    page.items.iter().map(inbox_row).collect()
}

fn inbox_detail(item: &InboxItem) -> Element {
    rsx! {
        dl { class: "svc-fields",
            div { class: "svc-field", dt { "Category" } dd { "{item.category}" } }
            div { class: "svc-field", dt { "Message" } dd { "{item.preview}" } }
            div { class: "svc-field", dt { "Source" } dd { "{item.source_type} {item.source_id}" } }
            div { class: "svc-field", dt { "Delivered" } dd { "{stamp_at(&Some(item.delivered_at))}" } }
            div { class: "svc-field", dt { "Read" } dd { "{stamp(&item.read_at)}" } }
            div { class: "svc-field", dt { "Archived" } dd { "{stamp(&item.archived_at)}" } }
            div { class: "svc-field", dt { "Link" }
                dd {
                    a { href: "{item.href}", "{item.href}" }
                }
            }
        }
    }
}

fn inbox_saved(receipt: &InboxReceipt, refresh: Callback<()>, dismiss: Callback<()>) -> Element {
    rsx! {
        div { class: "svc-notice", role: "status",
            p { class: "svc-notice-title", "Saved" }
            p { class: "svc-muted", "{receipt.id} · read {stamp(&receipt.read_at)} · archived {stamp(&receipt.archived_at)}. Refresh to reload the inbox." }
            div { class: "svc-actions",
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| refresh.call(()), "Refresh inbox" }
                button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss.call(()), "Dismiss" }
            }
        }
    }
}

pub fn InboxList(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let scope = format!("{}\u{1f}inbox", scope_key(&holding_slug, &port));
    rsx! {
        InboxListBodyView { key: "{scope}", port: SvcPort(port), holding_slug: holding_slug }
    }
}

#[component]
fn InboxListBodyView(port: SvcPort, holding_slug: String) -> Element {
    inbox_list_body(port.0, holding_slug)
}

fn inbox_list_body(port: Arc<dyn ServicePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_inbox().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut picked_act = use_signal(|| None::<InboxAct>);
    let mut draft = use_signal(|| None::<InboxDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let second = port.clone();
    let saved = use_resource(move || {
        let p = second.clone();
        async move {
            let current = draft.read().clone();
            match current {
                Some(want) => {
                    let (read, archived) = want.act.patch();
                    p.set_inbox_state(&want.id, read, archived, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let page = match view((*got).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let can_write = page.as_ref().is_some_and(|page| page.can_write);
    let rows: Vec<Row> = page
        .as_ref()
        .map(|page| page.items.iter().map(inbox_row).collect())
        .unwrap_or_default();
    let shown = page.as_ref().and_then(|page| {
        picked
            .read()
            .as_ref()
            .and_then(|id| page.items.iter().find(|item| &item.id == id).cloned())
    });
    let got_saved = saved.read();
    let saved_receipt = match view((*got_saved).as_ref()) {
        View::Ready(Some(receipt))
            if draft
                .read()
                .as_ref()
                .is_some_and(|want| inbox_receipt_matches(want, receipt)) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_saved).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && *saved.state().read() == UseResourceState::Pending;
    let inbox_locked_now = {
        let held = draft.read().clone();
        let shown_id = shown
            .as_ref()
            .map(|item| item.id.clone())
            .unwrap_or_default();
        inbox_replay_held(held.as_ref(), &shown_id, save_error.as_ref())
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_saved = Callback::new(move |_: ()| {
        let mut r = saved;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
        draft.set(None);
        key_error.set(None);
        picked_act.set(None);
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        key_error.set(None);
        picked_act.set(None);
    });
    let submit = {
        let shown_for_submit = shown.clone();
        let replay_for_submit = inbox_locked_now;
        let saved_for_submit = saved;
        Callback::new(move |_: ()| {
            if replay_for_submit {
                key_error.set(None);
                let mut r = saved_for_submit;
                r.restart();
                return;
            }
            if draft.read().is_some() && saved_for_submit.pending() {
                return;
            }
            let Some(item) = shown_for_submit.clone() else {
                return;
            };
            let Some(act) = picked_act.read().clone() else {
                return;
            };
            if !inbox_draft_ok(act, &item, can_write) {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            draft.set(Some(InboxDraft {
                id: item.id.clone(),
                act,
                key,
            }));
        })
    };
    let key_error_now = key_error.read().clone();
    let want_id = picked.read().clone();
    rsx! {
        div { class: "svc-root",
            style { "{CSS}" }
            {head("Inbox", &holding_slug)}
            section { class: "svc-card", aria_label: "Inbox",
                h2 { class: "svc-h2", "Inbox" }
                p { class: "svc-muted", "Notifications for your Field Service work. Mark an item read or archive it when you are done." }
                if waiting {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if page.is_some() && rows.is_empty() {
                    div { class: "svc-empty",
                        p { class: "svc-empty-title", "No notifications" }
                        p { class: "svc-muted", "New Field Service notifications will appear here." }
                    }
                }
                if page.is_some() && !can_write {
                    {collab_view_only("You do not have permission to change inbox notifications in this workspace, so read and archive actions are unavailable here.")}
                }
                div { class: "svc-rows",
                    for row in rows.clone() {
                        button {
                            key: "inbox-{row.id}",
                            class: if want_id.as_ref() == Some(&row.id) { "svc-row svc-row-active" } else { "svc-row" },
                            aria_pressed: if want_id.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                picked_act.set(None);
                                draft.set(None);
                                key_error.set(None);
                            },
                            span {
                                span { class: "svc-row-title", "{row.title}" }
                                span { class: "svc-row-sub", "{row.sub}" }
                            }
                            span { class: "svc-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(item) = &shown {
                section { class: "svc-card", aria_label: "Notification",
                    h2 { class: "svc-h2", "Notification" }
                    {inbox_detail(item)}
                    if let Some(done) = saved_receipt.clone() {
                        {inbox_saved(&done, refresh.clone(), dismiss.clone())}
                    }
                    if let Some(key_error) = key_error_now.clone() {
                        p { class: "svc-error", role: "alert", "{key_error}" }
                    }
                    if saving {
                        p { class: "svc-muted", role: "status", "Saving…" }
                    } else if inbox_locked_now {
                        div { class: "svc-actions",
                            button {
                                class: "svc-btn",
                                onclick: move |_| submit.call(()),
                                "Try again"
                            }
                        }
                    } else if can_write && saved_receipt.is_none() {
                        div { class: "svc-actions",
                            for act in inbox_actions(item, can_write) {
                                button {
                                    key: "inbox-act-{act.label()}",
                                    class: "svc-btn",
                                    disabled: saving,
                                    onclick: move |_| {
                                        picked_act.set(Some(act));
                                        submit.call(());
                                    },
                                    "{act.label()}"
                                }
                            }
                        }
                    }
                    {collab_error(save_error.as_ref(), retry_saved, refresh)}
                }
            }
        }
    }
}
