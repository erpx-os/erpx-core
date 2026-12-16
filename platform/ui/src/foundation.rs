use dioxus::prelude::*;

use crate::aurora::Aurora;

const CSS: &str = include_str!("foundation.css");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Open,
    Done,
}

#[derive(Clone)]
struct Row {
    id: u64,
    title: String,
    context: String,
    done: bool,
}

fn snapshot(inbox: &erpx_client::Inbox) -> Vec<Row> {
    inbox
        .items()
        .iter()
        .map(|item| Row {
            id: item.id,
            title: item.title.clone(),
            context: item.context.clone(),
            done: item.done,
        })
        .collect()
}

fn visible(rows: &[Row], filter: Filter, query: &str) -> Vec<Row> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| match filter {
            Filter::All => true,
            Filter::Open => !row.done,
            Filter::Done => row.done,
        })
        .filter(|row| {
            needle.is_empty()
                || row.title.to_lowercase().contains(&needle)
                || row.context.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

fn step(rows: &[Row], selected: Option<u64>, forward: bool) -> Option<u64> {
    if rows.is_empty() {
        return None;
    }
    let current = selected.and_then(|id| rows.iter().position(|row| row.id == id));
    let index = match current {
        Some(index) => {
            if forward {
                (index + 1) % rows.len()
            } else if index == 0 {
                rows.len() - 1
            } else {
                index - 1
            }
        }
        None => 0,
    };
    Some(rows[index].id)
}

fn complete_task(
    mut inbox: Signal<erpx_client::Inbox>,
    id: u64,
    mut selected: Signal<Option<u64>>,
    mut drawer: Signal<bool>,
    mut error: Signal<Option<String>>,
    mut notice: Signal<Option<String>>,
) {
    let title = snapshot(&inbox.read())
        .into_iter()
        .find(|row| row.id == id)
        .map(|row| row.title)
        .unwrap_or_default();
    let result = { inbox.write().complete(id) };
    match result {
        Ok(()) => {
            let rows = snapshot(&inbox.read());
            let next = rows
                .iter()
                .find(|row| !row.done && row.id != id)
                .map(|row| row.id)
                .or_else(|| rows.iter().find(|row| row.id == id).map(|row| row.id))
                .or_else(|| rows.first().map(|row| row.id));
            selected.set(next);
            drawer.set(false);
            error.set(None);
            notice.set(Some(format!("Task completed · {title}")));
        }
        Err(message) => {
            error.set(Some(message));
            notice.set(None);
        }
    }
}

#[component]
pub fn FoundationScreen() -> Element {
    let inbox = use_signal(|| erpx_client::Inbox::sample());
    let mut selected = use_signal(|| None::<u64>);
    let mut filter = use_signal(|| Filter::Open);
    let mut query = use_signal(String::new);
    let mut drawer_open = use_signal(|| false);
    let mut error = use_signal(|| None::<String>);
    let notice = use_signal(|| None::<String>);

    let rows = snapshot(&inbox.read());
    let total = rows.len();
    let done_count = rows.iter().filter(|row| row.done).count();
    let open_count = total - done_count;
    let pct = if total == 0 {
        0
    } else {
        done_count * 100 / total
    };
    let shown = visible(&rows, *filter.read(), &query.read());
    let current = *selected.read();
    let active = shown
        .iter()
        .find(|row| Some(row.id) == current)
        .or_else(|| shown.first());
    let active_id = active.map(|row| row.id);
    let active_title = active.map(|row| row.title.clone()).unwrap_or_default();
    let active_context = active.map(|row| row.context.clone()).unwrap_or_default();
    let active_done = active.is_none_or(|row| row.done);
    let shown_ids: Vec<u64> = shown.iter().map(|row| row.id).collect();
    let query_text = query.read().clone();

    rsx! {
        div {
            class: "fx-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    drawer_open.set(false);
                }
            },
            style { "{CSS}" }
            header { class: "fx-hero",
                Aurora {}
                div { class: "fx-hero-inner",
                    div { class: "fx-top",
                        strong { class: "fx-brand", i { aria_hidden: "true" } "ERPX" }
                        span { class: "fx-user", "Acme / Operations" }
                    }
                    p { class: "fx-eyebrow", "Sample workspace" }
                    h1 { class: "fx-title", "My inbox" }
                }
            }
            section { class: "fx-tiles", aria_label: "Task summary",
                button {
                    class: if *filter.read() == Filter::Open { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Open { "true" } else { "false" },
                    onclick: move |_| filter.set(Filter::Open),
                    span { class: "fx-tile-label", "Open tasks" }
                    span { class: "fx-tile-value", "{open_count}" }
                    span { class: "fx-tile-caption", "Waiting for you" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: format!("width: {}%;", 100 - pct) } }
                }
                button {
                    class: if *filter.read() == Filter::Done { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Done { "true" } else { "false" },
                    onclick: move |_| filter.set(Filter::Done),
                    span { class: "fx-tile-label", "Completed" }
                    span { class: "fx-tile-value", "{done_count}" }
                    span { class: "fx-tile-caption", "Finished so far" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-done", style: format!("width: {}%;", pct) } }
                }
                button {
                    class: if *filter.read() == Filter::All { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::All { "true" } else { "false" },
                    onclick: move |_| filter.set(Filter::All),
                    span { class: "fx-tile-label", "All tasks" }
                    span { class: "fx-tile-value", "{total}" }
                    span { class: "fx-tile-caption", "{pct}% complete" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-all", style: "width: 100%;" } }
                }
            }
            if let Some(message) = notice.read().clone() {
                p { class: "fx-notice", role: "status", aria_live: "polite", "{message}" }
            }
            main { class: "fx-main",
                section { class: "fx-card fx-inbox", aria_label: "Inbox",
                    div { class: "fx-inbox-head",
                        h2 { class: "fx-h2", "Tasks" }
                    }
                    div { class: "fx-search",
                        label { r#for: "fx-query", "Search tasks" }
                        input {
                            id: "fx-query",
                            class: "fx-input",
                            r#type: "search",
                            placeholder: "Title, team or reference",
                            value: "{query_text}",
                            oninput: move |evt| query.set(evt.value()),
                        }
                    }
                    if shown.is_empty() {
                        div { class: "fx-empty",
                            p { class: "fx-empty-title",
                                if total == 0 { "Your inbox is clear" } else { "No tasks match this view" }
                            }
                            p { class: "fx-muted",
                                if total == 0 {
                                    "New work will appear here as soon as it arrives."
                                } else {
                                    "Try another filter or a different search."
                                }
                            }
                            if total > 0 {
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    onclick: move |_| {
                                        filter.set(Filter::All);
                                        query.set(String::new());
                                    },
                                    "View all tasks"
                                }
                            }
                        }
                    }
                    ul {
                        class: "fx-list",
                        onkeydown: move |evt| {
                            match evt.key() {
                                Key::Named(NamedKey::ArrowDown) => {
                                    evt.prevent_default();
                                    let rows_now = snapshot(&inbox.read());
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let next = step(&vis_now, active_id, true); selected.set(next);
                                }
                                Key::Named(NamedKey::ArrowUp) => {
                                    evt.prevent_default();
                                    let rows_now = snapshot(&inbox.read());
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let next = step(&vis_now, active_id, false); selected.set(next);
                                }
                                Key::Named(NamedKey::Home) => {
                                    if let Some(row) = shown_ids.first() {
                                        selected.set(Some(*row));
                                    }
                                }
                                Key::Named(NamedKey::End) => {
                                    if let Some(row) = shown_ids.last() {
                                        selected.set(Some(*row));
                                    }
                                }
                                _ => {}
                            }
                        },
                        for row in shown.clone() {
                            li { key: "{row.id}",
                                button {
                                    class: if Some(row.id) == active_id { "fx-row fx-row-selected" } else { "fx-row" },
                                    aria_current: if Some(row.id) == active_id { "true" } else { "false" },
                                    aria_label: "{row.title}",
                                    onclick: move |_| selected.set(Some(row.id)),
                                    span {
                                        class: if row.done { "fx-check fx-check-done" } else { "fx-check" },
                                        aria_hidden: "true",
                                        if row.done { "✓" } else { "" }
                                    }
                                    span { class: "fx-row-text",
                                        span { class: if row.done { "fx-row-title fx-done-text" } else { "fx-row-title" }, "{row.title}" }
                                        span { class: "fx-row-context", "{row.context}" }
                                    }
                                    span {
                                        class: if row.done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                                        if row.done { "Done" } else { "Open" }
                                    }
                                }
                            }
                        }
                    }
                }
                aside { class: "fx-card fx-detail", aria_label: "Selected task",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "Selected task" }
                    if active.is_none() {
                        p { class: "fx-muted", "Select a task from the inbox to see its details here." }
                    }
                    if active.is_some() {
                        h3 { class: "fx-detail-title", "{active_title}" }
                        p { class: "fx-detail-context", "{active_context}" }
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Completed" } else { "Open" }
                        }
                        div { class: "fx-progress", aria_hidden: "true",
                            span { class: "fx-progress-fill", style: format!("width: {}%;", pct) }
                        }
                        p { class: "fx-muted", "{done_count} of {total} tasks complete ({pct}%)." }
                        if let Some(message) = error.read().clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                        div { class: "fx-actions",
                            button {
                                class: "fx-btn fx-btn-primary",
                                disabled: active_done,
                                onclick: move |_| {
                                    if let Some(id) = active_id {
                                        complete_task(inbox, id, selected, drawer_open, error, notice);
                                    }
                                },
                                if active_done { "Completed" } else { "Complete task" }
                            }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                disabled: active_id.is_none(),
                                onclick: move |_| {
                                    error.set(None);
                                    drawer_open.set(true);
                                },
                                "Review task"
                            }
                        }
                    }
                }
            }
            if *drawer_open.read() {
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| drawer_open.set(false),
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Review task",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            drawer_open.set(false);
                        }
                    },
                    div { class: "fx-drawer-head",
                        div {
                            p { class: "fx-eyebrow fx-eyebrow-dark", "Review task" }
                            h2 { class: "fx-h2", "{active_title}" }
                        }
                        button {
                            class: "fx-close",
                            aria_label: "Close review",
                            autofocus: true,
                            onclick: move |_| drawer_open.set(false),
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Completed" } else { "Open" }
                        }
                        div { class: "fx-field",
                            span { class: "fx-label", "Context" }
                            p { class: "fx-detail-context", "{active_context}" }
                        }
                        if let Some(message) = error.read().clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            onclick: move |_| drawer_open.set(false),
                            "Cancel"
                        }
                        button {
                            class: "fx-btn fx-btn-primary",
                            disabled: active_done,
                            onclick: move |_| {
                                if let Some(id) = active_id {
                                    complete_task(inbox, id, selected, drawer_open, error, notice);
                                }
                            },
                            if active_done { "Completed" } else { "Complete task" }
                        }
                    }
                }
            }
        }
    }
}
