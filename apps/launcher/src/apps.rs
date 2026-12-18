use std::sync::Arc;

use dioxus::prelude::*;
use erpx_apps_product_ui::screens::error_line;
use erpx_apps_product_ui::{
    AppsHome, AppsPort, Calendar, CalendarView, CalendarViewAt, HttpAppsPort, MenuForm,
    NoticeCompose, NoticeList, NoticeRecord, NotificationList, PostActions, PostComments,
    PostCompose, PostList, PostRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn AppsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Posts,
    Post,
    PostActions,
    PostComments,
    PostCompose,
    Notices,
    NoticeCompose,
    Notice,
    Notifications,
    MenuForm,
    Calendar,
    CalendarView,
    CalendarViewAt,
}

impl Screen {
    fn all() -> [Screen; 14] {
        [
            Screen::Home,
            Screen::Posts,
            Screen::Post,
            Screen::PostActions,
            Screen::PostComments,
            Screen::PostCompose,
            Screen::Notices,
            Screen::NoticeCompose,
            Screen::Notice,
            Screen::Notifications,
            Screen::MenuForm,
            Screen::Calendar,
            Screen::CalendarView,
            Screen::CalendarViewAt,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "apps-home",
            Screen::Posts => "apps-posts",
            Screen::Post => "apps-post",
            Screen::PostActions => "apps-post-actions",
            Screen::PostComments => "apps-post-comments",
            Screen::PostCompose => "apps-post-compose",
            Screen::Notices => "apps-notices",
            Screen::NoticeCompose => "apps-notice-compose",
            Screen::Notice => "apps-notice",
            Screen::Notifications => "apps-notifications",
            Screen::MenuForm => "apps-menu-form",
            Screen::Calendar => "apps-calendar",
            Screen::CalendarView => "apps-calendar-view",
            Screen::CalendarViewAt => "apps-calendar-view-at",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Posts => "Posts",
            Screen::Post => "Post",
            Screen::PostActions => "Post actions",
            Screen::PostComments => "Post comments",
            Screen::PostCompose => "Share update",
            Screen::Notices => "Notices",
            Screen::NoticeCompose => "New notice",
            Screen::Notice => "Notice",
            Screen::Notifications => "Notifications",
            Screen::MenuForm => "Forms",
            Screen::Calendar => "Calendar",
            Screen::CalendarView => "Calendar view",
            Screen::CalendarViewAt => "Calendar at offset",
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
}

fn lookup(
    title: &'static str,
    placeholder: &'static str,
    mut text: Signal<String>,
    mut opened: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "app-root",
            section { class: "app-card", aria_label: "{title}",
                h2 { class: "app-h2", "{title}" }
                div { class: "app-scope-row",
                    input {
                        class: "app-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{placeholder}",
                        aria_label: "{placeholder}",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if ready(&query) {
                                    opened.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        type: "button",
                        disabled: !ready(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                opened.set(Some(query));
                            }
                        },
                        "Open"
                    }
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    AppsHome(port.0, slug)
}

#[component]
fn PostsView(port: Port, slug: String) -> Element {
    PostList(port.0, slug)
}

#[component]
fn PostView(port: Port, slug: String, id: String) -> Element {
    PostRecord(port.0, slug, id)
}

#[component]
fn PostCommentsView(port: Port, slug: String, id: String) -> Element {
    PostComments(port.0, slug, id, "standalone")
}

#[component]
fn PostComposeView(port: Port, slug: String) -> Element {
    PostCompose(port.0, slug, "standalone")
}

#[component]
fn NoticesView(port: Port, slug: String) -> Element {
    NoticeList(port.0, slug)
}

#[component]
fn NoticeComposeView(port: Port, slug: String) -> Element {
    NoticeCompose(port.0, slug, "standalone")
}

#[component]
fn NoticeView(port: Port, slug: String, id: String) -> Element {
    NoticeRecord(port.0, slug, id)
}

#[component]
fn NotificationsView(port: Port, slug: String) -> Element {
    NotificationList(port.0, slug)
}

#[component]
fn MenuFormView(port: Port, slug: String) -> Element {
    MenuForm(port.0, slug)
}

#[component]
fn CalendarScreenView(port: Port, slug: String) -> Element {
    Calendar(port.0, slug, 0)
}

#[component]
fn PostActionsView(port: Port, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    rsx! {
        div { class: "app-root",
            section { class: "app-card", aria_label: "Post actions",
                match (*got).as_ref() {
                    None => rsx! { p { class: "app-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "app-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(post))) => rsx! {
                        { PostActions(port.0.clone(), slug.clone(), post.clone()) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "app-muted", "Post not found" } },
                }
            }
        }
    }
}

#[component]
fn CalendarViewScreen(port: Port) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => CalendarView(loaded.milestones),
        Some(Err(error)) => rsx! {
            p { class: "app-error", role: "alert", "{error_line(&error)}" }
        },
        None => rsx! {
            p { class: "app-muted", "Loading…" }
        },
    }
}

#[component]
fn CalendarViewAtScreen(port: Port) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => CalendarViewAt(loaded.milestones, 0),
        Some(Err(error)) => rsx! {
            p { class: "app-error", role: "alert", "{error_line(&error)}" }
        },
        None => rsx! {
            p { class: "app-muted", "Loading…" }
        },
    }
}

#[component]
pub fn AppsStandalone() -> Element {
    let stand = crate::select::stand("APPS");
    let mut http = HttpAppsPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("APPS") {
        http = http.with_context(context);
    }
    let port: Arc<dyn AppsPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let post_text = use_signal(String::new);
    let post_id = use_signal(|| None::<String>);
    let actions_text = use_signal(String::new);
    let actions_id = use_signal(|| None::<String>);
    let comments_text = use_signal(String::new);
    let comments_id = use_signal(|| None::<String>);
    let notice_text = use_signal(String::new);
    let notice_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_post = post_id.read().clone();
    let open_actions = actions_id.read().clone();
    let open_comments = comments_id.read().clone();
    let open_notice = notice_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Posts => rsx! {
            div { key: "{Screen::Posts.key()}",
                PostsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Post => rsx! {
            { lookup("Post", "Post ID", post_text, post_id) }
            if let Some(id) = &open_post {
                div { key: "apps-post-{id}",
                    PostView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PostActions => rsx! {
            { lookup("Post actions", "Post ID", actions_text, actions_id) }
            if let Some(id) = &open_actions {
                div { key: "apps-post-actions-{id}",
                    PostActionsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PostComments => rsx! {
            { lookup("Post comments", "Post ID", comments_text, comments_id) }
            if let Some(id) = &open_comments {
                div { key: "apps-post-comments-{id}",
                    PostCommentsView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PostCompose => rsx! {
            div { key: "{Screen::PostCompose.key()}",
                PostComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Notices => rsx! {
            div { key: "{Screen::Notices.key()}",
                NoticesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NoticeCompose => rsx! {
            div { key: "{Screen::NoticeCompose.key()}",
                NoticeComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Notice => rsx! {
            { lookup("Notice", "Notice ID", notice_text, notice_id) }
            if let Some(id) = &open_notice {
                div { key: "apps-notice-{id}",
                    NoticeView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Notifications => rsx! {
            div { key: "{Screen::Notifications.key()}",
                NotificationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::MenuForm => rsx! {
            div { key: "{Screen::MenuForm.key()}",
                MenuFormView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Calendar => rsx! {
            div { key: "{Screen::Calendar.key()}",
                CalendarScreenView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CalendarView => rsx! {
            div { key: "{Screen::CalendarView.key()}",
                CalendarViewScreen { port: view.clone() }
            }
        },
        Screen::CalendarViewAt => rsx! {
            div { key: "{Screen::CalendarViewAt.key()}",
                CalendarViewAtScreen { port: view.clone() }
            }
        },
    };
    rsx! {
        nav { class: "app-scope-row", aria_label: "Apps screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "app-btn" } else { "app-btn app-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 14);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("post-1"));
        assert!(ready("  post-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
