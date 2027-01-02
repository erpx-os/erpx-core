use std::sync::Arc;

use dioxus::prelude::*;

use super::SIGN_IN_TEXT;
use super::client_config::{default_base, live_config, setting};
use super::company_selector::stored_company_selector;
use super::projects::evidence_upload_ok;
use super::role_choice::{
    ChoicePreview, ChoicePreviewRole, ChoiceWrap, ROLE_CHANGED_TEXT, ROLE_FAIL_TEXT,
    ROLE_NONE_TEXT, RoleChoiceEntry, RoleError, RoleOption, RoleWrap,
    WORKSPACE_CHOICE_EMPTY_TEXT, WorkspaceChoice, activate_choice_company,
    activate_preview_role, choice_go, choice_launch_path, choice_launcher_open,
    role_choice_entry, role_go, role_href_denied, role_launch_path, role_next,
    role_options_revoked, role_pick_still_valid, role_visible_options,
    workspace_choice_direct_open,
};
use super::{
    Live, blocked_transport, client_transport, held_context, pct_decode, with_selector_header,
};

#[derive(Clone)]
pub(super) struct AppsPort(pub(super) Arc<dyn erpx_apps_product_ui::AppsPort>);

impl PartialEq for AppsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) struct AppsBytes {
    pub(super) inner: Live,
    pub(super) base: String,
}

pub(super) fn apps_bytes(inner: Live, base: String) -> Arc<dyn erpx_apps_product_ui::BytesTransport> {
    Arc::new(AppsBytes { inner, base })
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_apps_product_ui::BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        self.inner.send("PUT", url, headers, Some(body))
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_apps_product_ui::BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if let Some(error) = &self.inner.blocked {
            return Err(error.clone());
        }
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        <erpx_client::Browser as erpx_apps_product_ui::BytesTransport>::put_bytes(
            &erpx_client::Browser,
            url,
            headers,
            body,
        )
    }
}

pub(super) fn live_apps_port(held: Option<erpx_client::Context>) -> AppsPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport, bytes) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
            apps_bytes(client_transport(config.fingerprint.clone()), config.base.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error.clone()),
            apps_bytes(blocked_transport(error), default_base()),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_apps_product_ui::HttpAppsPort::new(base, slug, headers, transport)
        .with_upload_transport(bytes);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    AppsPort(Arc::new(http))
}

#[cfg(test)]
#[test]
fn evidence_upload_ok_allows_only_same_origin_evidence_content() {
    let base = "https://acme.example.test";
    let good = "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content";
    assert!(evidence_upload_ok(base, good));
    assert!(evidence_upload_ok(
        base,
        "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content"
    ));
    assert!(evidence_upload_ok(
        "",
        "/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content"
    ));
    for denied in [
        "https://evil.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content",
        "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content?x=1",
        "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content#x",
        "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/../content",
        "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/%2e%2e/content",
        "https://acme.example.test/api/v1/holdings/acme/learning/courses",
        "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1%2f..%2fcontent",
    ] {
        assert!(!evidence_upload_ok(base, denied), "{denied}");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let bytes = AppsBytes {
            inner: blocked_transport("config invalid".to_owned()),
            base: base.to_owned(),
        };
        let denied = erpx_apps_product_ui::BytesTransport::put_bytes(
            &bytes,
            "https://evil.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content",
            &[],
            b"%PDF-1.7",
        );
        assert_eq!(denied.err(), Some("evidence upload URL refused".to_owned()));
        let allowed = erpx_apps_product_ui::BytesTransport::put_bytes(&bytes, good, &[], b"%PDF-1.7");
        assert_eq!(allowed.err(), Some("config invalid".to_owned()));
    }
}
#[cfg(test)]
#[test]
fn apps_shell_port_wires_upload_transport() {
    let source = include_str!("apps.rs");
    let start = source.find("fn live_apps_port").expect("apps port builder");
    let rest = &source[start..];
    let end = rest.find("AppsPort(Arc::new(http))").expect("apps port value");
    let builder = &rest[..end];
    let err_at = builder.find("Err(error)").expect("invalid config arm");
    let ok = &builder[..err_at];
    let invalid = &builder[err_at..];
    assert!(ok.contains("apps_bytes(client_transport(config.fingerprint.clone()), config.base.clone())"));
    assert!(invalid.contains("apps_bytes(blocked_transport(error), default_base())"));
    assert_eq!(builder.matches("apps_bytes(").count(), 2);
    assert_eq!(
        builder
            .matches("client_transport(config.fingerprint.clone())")
            .count(),
        2
    );
    let port_at = builder.find("HttpAppsPort::new").expect("http apps port");
    let bytes_at = builder
        .find(".with_upload_transport(bytes)")
        .expect("upload transport");
    assert!(port_at < bytes_at);
    assert_eq!(builder.matches(".with_upload_transport(bytes)").count(), 1);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AppsScreen {
    Home,
    Posts,
    Post,
    PostCompose,
    PostActions,
    PostComments,
    PostRevisions,
    PostRecordActions,
    Report,
    CommentActions,
    Stories,
    StoryCompose,
    TopicFollow,
    Notices,
    NoticeCompose,
    Notice,
    Notifications,
    Forms,
    Calendar,
    CalendarView,
    CalendarAt,
    Appointments,
    AppointmentCompose,
    AppointmentActions,
    Announcements,
    AnnouncementCompose,
    AnnouncementActions,
    Hierarchy,
    DailyPlan,
    Conversations,
    Conversation,
    People,
    Team,
    RoomCompose,
    TeamCompose,
    ChannelCompose,
    MessageCompose,
    RoomManage,
    TeamManage,
    Handbook,
    HandbookRecord,
    HandbookCompose,
    HandbookActions,
    HandbookUpdate,
    HandbookEditors,
    Executive,
    ExecutiveRecord,
    ExecutiveData,
    RoleChoice,
    RoleConfirm,
    WorkspaceChoice,
    StaffTasks,
    StaffTaskRecord,
}

pub(super) fn apps_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn apps_id_trims_and_rejects_empty() {
    assert_eq!(apps_id("  post-1  "), Some("post-1".to_owned()));
    assert_eq!(apps_id(""), None);
    assert_eq!(apps_id("   "), None);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AppsLink {
    Post(String),
    PostActions(String),
    PostComments(String),
    Notice(String),
    Conversation(String),
    Team(String),
    Handbook(String),
    Executive(String),
    Plan(String),
    StaffTasks(&'static str, String, bool),
    StaffTask(String),
    Notifications,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum AppsEntry {
    Nav,
    Link(AppsLink),
    Unavailable,
}

pub(super) fn apps_clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text != "."
        && text != ".."
        && text.chars().count() <= 100
        && !text.contains('/')
        && !text.contains('\\')
        && !text.contains('%')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace()))
    .then(|| text.to_owned())
}

pub(super) fn apps_staff_task_secret_present(raw: &str) -> bool {
    fn secret_in(params: &str) -> bool {
        params
            .split(|ch| ch == '&' || ch == ';')
            .filter(|pair| !pair.is_empty())
            .any(|pair| {
                let key = pair.split('=').next().unwrap_or(pair);
                pct_decode(&key.replace('+', " ")).is_some_and(|decoded| {
                    let name = decoded.trim().trim_start_matches('?');
                    name.eq_ignore_ascii_case("token") || name.eq_ignore_ascii_case("error")
                })
            })
    }
    let (path, fragment) = match raw.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (raw, None),
    };
    if let Some((_, query)) = path.split_once('?') {
        if secret_in(query) {
            return true;
        }
    }
    if let Some(fragment) = fragment {
        let params = match fragment.split_once('?') {
            Some((_, query)) => query,
            None => fragment.strip_prefix('/').unwrap_or(fragment),
        };
        if secret_in(params) {
            return true;
        }
    }
    false
}

pub(super) fn apps_staff_tasks_query(query: Option<&str>) -> Option<(&'static str, String, bool)> {
    let mut queue: Option<&'static str> = None;
    let mut search: Option<String> = None;
    let mut create: Option<bool> = None;
    let mut seen_section = false;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let key = pct_decode(&raw_key.replace('+', " "))?;
            let value = pct_decode(&raw_value.replace('+', " "))?;
            match key.as_str() {
                "queue" => {
                    if queue.is_some() {
                        return None;
                    }
                    queue = Some(match value.as_str() {
                        "todo" => "todo",
                        "waiting" => "waiting",
                        "blocked" => "blocked",
                        "delegated" => "delegated",
                        "completed" => "completed",
                        "all" => "all",
                        "assigned" => "assigned",
                        _ => return None,
                    });
                }
                "q" => {
                    if search.is_some() || value.chars().any(char::is_control) {
                        return None;
                    }
                    search = Some(value);
                }
                "new" => {
                    if create.is_some() {
                        return None;
                    }
                    create = Some(!value.is_empty());
                }
                "recordSection" | "section" => {
                    if seen_section || (value != "overview" && value != "record") {
                        return None;
                    }
                    seen_section = true;
                }
                _ => return None,
            }
        }
    }
    Some((
        queue.unwrap_or("all"),
        search.unwrap_or_default(),
        create.unwrap_or(false),
    ))
}

pub(super) fn apps_staff_task_entry(slug: &str, raw: &str) -> AppsEntry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return AppsEntry::Nav;
    }
    if parts[3] == "staff-tasks" {
        if slug.is_empty() || pct_decode(parts[2]).as_deref() != Some(slug) {
            return AppsEntry::Unavailable;
        }
        if !crate::front_access::valid_return_path(raw)
            || apps_staff_task_secret_present(raw)
        {
            return AppsEntry::Unavailable;
        }
        if parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()) {
            return match apps_staff_tasks_query(query) {
                Some((queue, search, create)) => {
                    AppsEntry::Link(AppsLink::StaffTasks(queue, search, create))
                }
                None => AppsEntry::Unavailable,
            };
        }
        return AppsEntry::Unavailable;
    }
    if parts[3] != "projects-routines" {
        return AppsEntry::Nav;
    }
    if slug.is_empty() || pct_decode(parts[2]).as_deref() != Some(slug) {
        return AppsEntry::Unavailable;
    }
    if parts.len() == 4 || pct_decode(parts[4]).as_deref() != Some("tasks") || parts.len() == 5 {
        return AppsEntry::Nav;
    }
    if parts.len() > 7
        || !crate::front_access::valid_return_path(raw)
        || apps_staff_task_secret_present(raw)
    {
        return AppsEntry::Unavailable;
    }
    let Some(id) = pct_decode(parts[5]) else {
        return AppsEntry::Unavailable;
    };
    if id == "new"
        || id.is_empty()
        || id.trim() != id
        || id == "."
        || id == ".."
        || id.chars().count() > 180
        || id.contains('/')
        || id.contains('\\')
        || id.contains('%')
        || id.chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return AppsEntry::Unavailable;
    }
    if parts.len() == 7 && pct_decode(parts[6]).as_deref() != Some("overview") {
        return AppsEntry::Unavailable;
    }
    let mut seen = false;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(key) = pct_decode(raw_key) else {
                return AppsEntry::Unavailable;
            };
            if key != "recordSection" && key != "section" {
                continue;
            }
            if seen {
                return AppsEntry::Unavailable;
            }
            seen = true;
            let Some(value) = pct_decode(raw_value) else {
                return AppsEntry::Unavailable;
            };
            if value != "overview" && value != "record" {
                return AppsEntry::Unavailable;
            }
        }
    }
    AppsEntry::Link(AppsLink::StaffTask(id))
}

pub(super) fn apps_entry(slug: &str, raw: Option<String>) -> AppsEntry {
    let Some(raw) = raw else {
        return AppsEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        let notifications = apps_notifications_entry(slug, &raw);
        if notifications != AppsEntry::Nav {
            return notifications;
        }
        return apps_staff_task_entry(slug, &raw);
    }
    if !path.starts_with("/apps/") {
        return AppsEntry::Nav;
    }
    if !crate::front_access::valid_return_path(&raw) || !crate::safe_nav_href(&raw) {
        return AppsEntry::Unavailable;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "apps" && parts[2] == slug {
        return AppsEntry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "apps" || parts[2] != slug {
        return AppsEntry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || apps_clean_id(id).is_none() {
        return AppsEntry::Unavailable;
    }
    match parts[3] {
        "post" => AppsEntry::Link(AppsLink::Post(id.to_owned())),
        "post-actions" => AppsEntry::Link(AppsLink::PostActions(id.to_owned())),
        "post-comments" => AppsEntry::Link(AppsLink::PostComments(id.to_owned())),
        "notice" => AppsEntry::Link(AppsLink::Notice(id.to_owned())),
        "conversation" => AppsEntry::Link(AppsLink::Conversation(id.to_owned())),
        "team" => AppsEntry::Link(AppsLink::Team(id.to_owned())),
        "handbook" => AppsEntry::Link(AppsLink::Handbook(id.to_owned())),
        "executive" => AppsEntry::Link(AppsLink::Executive(id.to_owned())),
        "plan" if erpx_apps_product_ui::valid_plan_date(id) => {
            AppsEntry::Link(AppsLink::Plan(id.to_owned()))
        }
        _ => AppsEntry::Unavailable,
    }
}

pub(super) fn apps_notifications_entry(slug: &str, raw: &str) -> AppsEntry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5
        || parts[1] != "holdings"
        || parts[3] != "inbox"
        || parts[4] != "notifications"
    {
        return AppsEntry::Nav;
    }
    if !crate::front_access::valid_return_path(raw)
        || !crate::safe_nav_href(raw)
        || role_href_denied(raw)
    {
        return AppsEntry::Unavailable;
    }
    if parts[2].is_empty() || parts[2] != slug {
        return AppsEntry::Unavailable;
    }
    if parts.len() != 5 && !(parts.len() == 6 && parts[5].is_empty()) {
        return AppsEntry::Unavailable;
    }
    if let Some(query) = query {
        if !query.is_empty() {
            let mut seen = false;
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
                let Some(key) = pct_decode(&raw_key.replace('+', " ")) else {
                    return AppsEntry::Unavailable;
                };
                let Some(value) = pct_decode(&raw_value.replace('+', " ")) else {
                    return AppsEntry::Unavailable;
                };
                if key != "tab" || value != "updates" || seen {
                    return AppsEntry::Unavailable;
                }
                seen = true;
            }
        }
    }
    AppsEntry::Link(AppsLink::Notifications)
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn chooser_initial_route(
    live: &str,
    initial: Option<&str>,
    origin: Option<&str>,
) -> Option<String> {
    let live_head = live.split('#').next().unwrap_or_default();
    let (live_path, live_query) = match live_head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (live_head, None),
    };
    if live_path != "/choose-work-role" || live_query.is_some_and(|query| !query.is_empty()) {
        return None;
    }
    let initial = initial?;
    if initial.is_empty()
        || initial.chars().count() > 8192
        || initial.chars().any(|ch| (ch as u32) <= 0x20 || ch == '\\')
    {
        return None;
    }
    let path_search = if let Some(rest) = initial.strip_prefix('/') {
        if rest.starts_with('/') {
            return None;
        }
        initial
    } else {
        let (scheme, after) = initial.split_once("://")?;
        if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
            return None;
        }
        let authority_end = after.find(['/', '?', '#']).unwrap_or(after.len());
        let authority = &after[..authority_end];
        if authority.is_empty() || authority.contains('@') {
            return None;
        }
        let origin = origin.filter(|value| !value.is_empty() && *value != "null")?;
        if !format!("{scheme}://{authority}").eq_ignore_ascii_case(origin) {
            return None;
        }
        &after[authority_end..]
    };
    let path_search = path_search.split('#').next().unwrap_or_default();
    let (path, query) = path_search.split_once('?')?;
    if path != "/choose-work-role" || query.is_empty() {
        return None;
    }
    Some(path_search.to_owned())
}

#[cfg(any(target_arch = "wasm32", test))]
#[derive(Clone, Copy, Default)]
pub(super) struct ChooserLatch {
    stale: bool,
}

#[cfg(any(target_arch = "wasm32", test))]
impl ChooserLatch {
    pub(super) fn route(
        &mut self,
        live: &str,
        initial: Option<&str>,
        origin: Option<&str>,
    ) -> Option<String> {
        let live_head = live.split('#').next().unwrap_or_default();
        let (path, query) = match live_head.split_once('?') {
            Some((path, query)) => (path, Some(query)),
            None => (live_head, None),
        };
        if path != "/choose-work-role" || query.is_some_and(|query| !query.is_empty()) {
            self.stale = true;
            return None;
        }
        if self.stale {
            return None;
        }
        chooser_initial_route(live, initial, origin)
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn chooser_initial_route_latched(
    live: &str,
    initial: Option<&str>,
    origin: Option<&str>,
) -> Option<String> {
    thread_local! {
        static CHOOSER_LATCH: std::cell::Cell<ChooserLatch> =
            const { std::cell::Cell::new(ChooserLatch { stale: false }) };
    }
    CHOOSER_LATCH.with(|latch| {
        let mut value = latch.get();
        let route = value.route(live, initial, origin);
        latch.set(value);
        route
    })
}

#[cfg(target_arch = "wasm32")]
pub(super) fn navigation_entry_name() -> Option<String> {
    use web_sys::wasm_bindgen::JsCast;
    let window = web_sys::window()?;
    let performance = window.performance()?;
    let performance = performance.unchecked_ref::<web_sys::wasm_bindgen::JsValue>();
    let method = web_sys::js_sys::Reflect::get(
        performance,
        &web_sys::wasm_bindgen::JsValue::from("getEntriesByType"),
    )
    .ok()?;
    let method = method.dyn_into::<web_sys::js_sys::Function>().ok()?;
    let entries = method
        .call1(
            performance,
            &web_sys::wasm_bindgen::JsValue::from("navigation"),
        )
        .ok()?;
    let length =
        web_sys::js_sys::Reflect::get(&entries, &web_sys::wasm_bindgen::JsValue::from("length"))
            .ok()?
            .as_f64()?;
    if length < 1.0 {
        return None;
    }
    let first =
        web_sys::js_sys::Reflect::get(&entries, &web_sys::wasm_bindgen::JsValue::from(0u32))
            .ok()?;
    web_sys::js_sys::Reflect::get(&first, &web_sys::wasm_bindgen::JsValue::from("name"))
        .ok()
        .and_then(|value| value.as_string())
}

pub(super) fn apps_raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = slug;
        let location = web_sys::window()?.location();
        let origin = location.origin().ok();
        let live = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        if let Some(route) = chooser_initial_route_latched(
            &live,
            navigation_entry_name().as_deref(),
            origin.as_deref(),
        ) {
            return Some(route);
        }
        Some(live)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = setting("ERPX_APPS_ROUTE") {
            return Some(route);
        }
        if slug.is_empty() {
            return None;
        }
        setting("ERPX_APPS_POST_ID")
            .and_then(|value| apps_clean_id(&value))
            .map(|id| format!("/apps/{slug}/post/{id}"))
    }
}

#[cfg(test)]
#[test]
fn apps_entry_opens_first_post_link_and_fails_closed() {
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/post/post-9".to_owned())),
        AppsEntry::Link(AppsLink::Post("post-9".to_owned()))
    );
    assert_eq!(apps_entry("acme", Some("/apps/acme".to_owned())), AppsEntry::Nav);
    assert_eq!(apps_entry("acme", None), AppsEntry::Nav);
    assert_eq!(
        apps_entry("acme", Some("/apps/other/post/post-9".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/bogus/post-9".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/post/".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/post/has space".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some(format!("/apps/acme/post/{}", "x".repeat(101)))
        ),
        AppsEntry::Unavailable
    );
}

#[cfg(test)]
#[test]
fn apps_entry_opens_typed_links_in_the_matching_workspace() {
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/post-actions/p1".to_owned())),
        AppsEntry::Link(AppsLink::PostActions("p1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/post-comments/p1".to_owned())),
        AppsEntry::Link(AppsLink::PostComments("p1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/notice/n1".to_owned())),
        AppsEntry::Link(AppsLink::Notice("n1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/conversation/r1".to_owned())),
        AppsEntry::Link(AppsLink::Conversation("r1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/team/t1".to_owned())),
        AppsEntry::Link(AppsLink::Team("t1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/handbook/h1".to_owned())),
        AppsEntry::Link(AppsLink::Handbook("h1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/executive/e1".to_owned())),
        AppsEntry::Link(AppsLink::Executive("e1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/plan/2026-09-26".to_owned())),
        AppsEntry::Link(AppsLink::Plan("2026-09-26".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/notice/n1?tab=pay".to_owned())),
        AppsEntry::Link(AppsLink::Notice("n1".to_owned()))
    );
}

#[cfg(test)]
#[test]
fn apps_entry_fails_closed_on_unscoped_or_malformed_typed_links() {
    assert_eq!(
        apps_entry("acme", Some("/apps/other/notice/n1".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/plan/2026-02-29".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/team/".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/executive/has space".to_owned())),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some(format!("/apps/acme/handbook/{}", "x".repeat(101)))
        ),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("acme", Some("/apps/acme/conversation/../r1".to_owned())),
        AppsEntry::Unavailable
    );
}

#[cfg(test)]
#[test]
fn apps_entry_seeds_staff_task_record_from_canonical_holdings_links() {
    let base = "/holdings/acme/projects-routines/tasks/t1";
    for raw in [
        base.to_owned(),
        format!("{base}/overview"),
        format!("{base}?recordSection=overview"),
        format!("{base}?recordSection=record"),
        format!("{base}?section=overview"),
        format!("{base}?section=record"),
        format!("{base}/overview?recordSection=overview"),
        "/holdings/%61cme/projects-routines/%74asks/t1/over%76iew".to_owned(),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Link(AppsLink::StaffTask("t1".to_owned())),
            "canonical staff task link must seed the record: {raw}"
        );
    }
    assert_eq!(
        apps_entry(
            "acme",
            Some("/holdings/acme/projects-routines/tasks/a%3Fb".to_owned())
        ),
        AppsEntry::Link(AppsLink::StaffTask("a?b".to_owned()))
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some("/holdings/acme/projects-routines/tasks/a%23b".to_owned())
        ),
        AppsEntry::Link(AppsLink::StaffTask("a#b".to_owned()))
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some("/holdings/acme/projects-routines/tasks/caf%C3%A9".to_owned())
        ),
        AppsEntry::Link(AppsLink::StaffTask("café".to_owned()))
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some("/holdings/acme/projects-routines/tasks/t%401".to_owned())
        ),
        AppsEntry::Link(AppsLink::StaffTask("t@1".to_owned()))
    );
    assert_eq!(
        apps_entry("acme", Some("/holdings/acme/finance/journals".to_owned())),
        AppsEntry::Nav
    );
    assert_eq!(
        apps_entry("acme", Some("/holdings/acme/projects-routines".to_owned())),
        AppsEntry::Nav
    );
    assert_eq!(
        apps_entry("acme", Some("/holdings/acme/projects-routines/tasks".to_owned())),
        AppsEntry::Nav
    );
    assert_eq!(
        apps_entry(
            "acme",
            Some("/holdings/acme/projects-routines/operations/op1".to_owned())
        ),
        AppsEntry::Nav
    );
}

#[cfg(test)]
#[test]
fn apps_entry_staff_task_links_fail_closed_without_nav_bypass() {
    let base = "/holdings/acme/projects-routines/tasks/t1";
    for raw in [
        "/holdings/other/projects-routines/tasks/t1".to_owned(),
        "/holdings/%6fther/projects-routines/tasks/t1".to_owned(),
        "/holdings//projects-routines/tasks/t1".to_owned(),
        format!("{base}/"),
        "/holdings/acme/projects-routines/tasks/new".to_owned(),
        "/holdings/acme/projects-routines/tasks/%6eew".to_owned(),
        format!("{base}/new"),
        format!("{base}/history"),
        format!("{base}/Overview"),
        format!("{base}/overview/extra"),
        "/holdings/acme/projects-routines/tasks/has space".to_owned(),
        format!("/holdings/acme/projects-routines/tasks/a%2Fb"),
        format!("/holdings/acme/projects-routines/tasks/%zz"),
        format!("/holdings/acme/projects-routines/tasks/{}", "x".repeat(181)),
        format!("{base}?recordSection=bogus"),
        format!("{base}?recordSection=tasks"),
        format!("{base}?recordSection=%zz"),
        format!("{base}/overview?recordSection=tasks"),
        format!("{base}?recordSection=overview&recordSection=overview"),
        format!("{base}?section=bogus"),
        format!("{base}?section=tasks"),
        format!("{base}?section=%zz"),
        format!("{base}?%73ection=bogus"),
        format!("{base}?recordSection=overview&section=overview"),
        format!("{base}?section=overview&recordSection=overview"),
        format!("{base}?token=x"),
        format!("{base}?x=1;token=SECRET"),
        format!("{base}?%20token=SECRET"),
        format!("{base}?token+=SECRET"),
        "/holdings/acme/projects-routines/tasks/a%25b".to_owned(),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Unavailable,
            "denied staff task link must fail closed, never Nav: {raw}"
        );
    }
    assert_eq!(
        apps_entry(
            "northstar",
            Some("/holdings/acme/projects-routines/tasks/t1".to_owned())
        ),
        AppsEntry::Unavailable
    );
}

#[cfg(test)]
#[test]
fn apps_entry_opens_staff_tasks_from_legacy_holdings_link_and_fails_closed() {
    assert_eq!(
        apps_entry("acme", Some("/holdings/acme/staff-tasks".to_owned())),
        AppsEntry::Link(AppsLink::StaffTasks("all", String::new(), false))
    );
    for raw in [
        "/holdings/acme/staff-tasks/".to_owned(),
        "/holdings/%61cme/staff-tasks".to_owned(),
        "/holdings/acme/staff-tasks?queue=all".to_owned(),
        "/holdings/acme/staff-tasks?recordSection=overview".to_owned(),
        "/holdings/acme/staff-tasks?section=record".to_owned(),
        "/holdings/acme/staff-tasks?new=".to_owned(),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Link(AppsLink::StaffTasks("all", String::new(), false)),
            "default staff tasks link must open the list: {raw}"
        );
    }
    for (raw, want) in [
        (
            "/holdings/acme/staff-tasks?queue=todo".to_owned(),
            ("todo", String::new(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=blocked".to_owned(),
            ("blocked", String::new(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=blocked&q=Dock+check".to_owned(),
            ("blocked", "Dock check".to_owned(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=delegated".to_owned(),
            ("delegated", String::new(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=assigned".to_owned(),
            ("assigned", String::new(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=assigned&new=task".to_owned(),
            ("assigned", String::new(), true),
        ),
        (
            "/holdings/acme/staff-tasks?queue=waiting&q=Inspect".to_owned(),
            ("waiting", "Inspect".to_owned(), false),
        ),
        (
            "/holdings/acme/staff-tasks?queue=completed&q=Dock+check".to_owned(),
            ("completed", "Dock check".to_owned(), false),
        ),
        (
            "/holdings/acme/staff-tasks?q=%44ock".to_owned(),
            ("all", "Dock".to_owned(), false),
        ),
        (
            "/holdings/acme/staff-tasks?new=task".to_owned(),
            ("all", String::new(), true),
        ),
        (
            "/holdings/acme/staff-tasks?queue=todo&new=task".to_owned(),
            ("todo", String::new(), true),
        ),
        (
            "/holdings/acme/staff-tasks?new=anything".to_owned(),
            ("all", String::new(), true),
        ),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Link(AppsLink::StaffTasks(want.0, want.1, want.2)),
            "legacy staff tasks parameters must survive dispatch: {raw}"
        );
    }
    for raw in [
        "/holdings/other/staff-tasks".to_owned(),
        "/holdings/acme/staff-tasks/t1".to_owned(),
        "/holdings/acme/staff-tasks//".to_owned(),
        "/holdings/acme/staff-tasks?queue=bogus".to_owned(),
        "/holdings/acme/staff-tasks?queue=".to_owned(),
        "/holdings/acme/staff-tasks?queue=todo&queue=all".to_owned(),
        "/holdings/acme/staff-tasks?q=a&q=b".to_owned(),
        "/holdings/acme/staff-tasks?new=a&new=b".to_owned(),
        "/holdings/acme/staff-tasks?token=x".to_owned(),
        "/holdings/acme/staff-tasks?companyId=co-other".to_owned(),
        "/holdings/acme/staff-tasks?unknown=x".to_owned(),
        "/holdings/acme/staff-tasks?recordSection=tasks".to_owned(),
        "/holdings/acme/staff-tasks?recordSection=overview&section=record".to_owned(),
        "/holdings/acme/staff-tasks?q=%00".to_owned(),
        "/holdings/acme/staff-tasks?queue=%zz".to_owned(),
        "/holdings/acme/staff-tasks?queue=Blocked".to_owned(),
        "/holdings/acme/staff-tasks?queue=blocked&queue=blocked".to_owned(),
        "/holdings/acme/staff-tasks?queue=assigned&queue=todo".to_owned(),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Unavailable,
            "denied staff tasks link must fail closed, never Nav: {raw}"
        );
    }
    assert_eq!(
        apps_entry("", Some("/holdings/acme/staff-tasks".to_owned())),
        AppsEntry::Unavailable
    );
}

#[cfg(test)]
#[test]
fn apps_entry_opens_holdings_notifications_list() {
    for raw in [
        "/holdings/acme/inbox/notifications",
        "/holdings/acme/inbox/notifications/",
        "/holdings/acme/inbox/notifications?tab=updates",
        "/holdings/acme/inbox/notifications?tab=updates#top",
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.to_owned())),
            AppsEntry::Link(AppsLink::Notifications),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/acme/inbox",
        "/holdings/acme/inbox/messages",
        "/holdings/acme/inbox/teams",
        "/holdings/acme/inbox/notificationss",
        "/holdings/acme/projects-routines/tasks",
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.to_owned())),
            AppsEntry::Nav,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn apps_entry_holdings_notifications_links_fail_closed_without_nav_bypass() {
    for raw in [
        "/holdings/other/inbox/notifications".to_owned(),
        "/holdings/%61cme/inbox/notifications".to_owned(),
        "/holdings//inbox/notifications".to_owned(),
        "/holdings/acme/inbox/notifications/extra".to_owned(),
        "/holdings/acme/inbox/notifications//".to_owned(),
        "/holdings/acme/inbox/notifications/has space".to_owned(),
        "/holdings/acme/inbox/notifications?token=secret".to_owned(),
        "/holdings/acme/inbox/notifications?companyId=co-other".to_owned(),
        "/holdings/acme/inbox/notifications?person=p1".to_owned(),
        "/holdings/acme/inbox/notifications?room=r1".to_owned(),
        "/holdings/acme/inbox/notifications?tab=chats".to_owned(),
        "/holdings/acme/inbox/notifications?tab=updates&tab=updates".to_owned(),
        "/holdings/acme/inbox/notifications?view=all".to_owned(),
        "/holdings/acme/inbox/notifications?x=1;companyId=co-other".to_owned(),
    ] {
        assert_eq!(
            apps_entry("acme", Some(raw.clone())),
            AppsEntry::Unavailable,
            "denied holdings notifications link must fail closed, never Nav: {raw}"
        );
    }
    assert_eq!(
        apps_entry(
            "northstar",
            Some("/holdings/acme/inbox/notifications".to_owned())
        ),
        AppsEntry::Unavailable
    );
    assert_eq!(
        apps_entry("", Some("/holdings/acme/inbox/notifications".to_owned())),
        AppsEntry::Unavailable
    );
}

#[component]
pub(super) fn AppsPostActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(post))) => rsx! {
                    { erpx_apps_product_ui::PostActions(port.0.clone(), slug.clone(), post.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Post not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsPostRecordActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(post))) => rsx! {
                    { erpx_apps_product_ui::PostRecordActions(port.0.clone(), slug.clone(), post.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Post not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsAppointmentActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.list_appointments(&erpx_apps_product_ui::CalQuery::default()).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|event| event.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(event))) => rsx! {
                    { erpx_apps_product_ui::AppointmentActions(port.0.clone(), slug.clone(), event.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Appointment not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsAnnouncementActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.list_announcements(&erpx_apps_product_ui::CalQuery::default()).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|event| event.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(event))) => rsx! {
                    { erpx_apps_product_ui::AnnouncementActions(port.0.clone(), slug.clone(), event.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Announcement not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsHandbookActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match p.get_handbook_article(&want, true, None).await {
                Err(erpx_apps_product_ui::AppsError::Forbidden(_)) => {
                    p.get_handbook_article(&want, false, None).await
                }
                other => other,
            }
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_apps_product_ui::HandbookArticleActions(port.0.clone(), slug.clone(), detail.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Article not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsHandbookUpdateView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match p.get_handbook_article(&want, true, None).await {
                Err(erpx_apps_product_ui::AppsError::Forbidden(_)) => {
                    p.get_handbook_article(&want, false, None).await
                }
                other => other,
            }
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_apps_product_ui::HandbookUpdateForm(port.0.clone(), slug.clone(), detail.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Article not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsExecutiveDataView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_executive_report(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(report))) => rsx! {
                    { erpx_apps_product_ui::ExecutiveDataSection(port.0.clone(), slug.clone(), id.clone(), report.filters.clone(), report.locked_filters) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Report not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsRoleChoiceView(
    port: RoleWrap,
    mut epoch: Signal<u64>,
    mut notice: Signal<bool>,
    mut pick: Signal<Option<RoleOption>>,
    mut revision: Signal<i64>,
    mut company: Signal<String>,
    mut screen: Signal<AppsScreen>,
    login_href: String,
) -> Element {
    let first = port.0.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        let asked = company.read().clone();
        async move { p.list_for(&asked) }
    });
    let mut login_sent = use_signal(|| false);
    let login_target = login_href.clone();
    use_effect(move || {
        if login_target.is_empty() || *login_sent.read() {
            return;
        }
        if matches!(&*list.read(), Some(Err(RoleError::Unauthenticated(_)))) {
            login_sent.set(true);
            role_go(&login_target);
        }
    });
    let changed = *notice.read();
    let got = list.read().clone();
    let company_key = company.read().clone();
    let effect_company = company_key.clone();
    use_effect(move || {
        if let Some(Ok(list_now)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some()
                && !role_pick_still_valid(list_now, &effect_company, held_pick.as_ref())
            {
                pick.set(None);
            }
        }
    });
    let revoked = match &got {
        Some(Ok(list)) => role_options_revoked(list, &company_key),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    let rows: Vec<(RoleOption, String)> = match &got {
        Some(Ok(list)) => role_visible_options(list, &company_key)
            .into_iter()
            .map(|option| (option, list.company.clone()))
            .collect(),
        _ => Vec::new(),
    };
    rsx! {
        div {
            section { class: "fx-card", aria_label: "Choose a work role",
                h2 { class: "fx-h2", "Choose a work role" }
                p { class: "fx-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "fx-error", role: "alert", "{ROLE_CHANGED_TEXT}" }
                }
                match got {
                    None => rsx! { p { class: "fx-muted", "Loading…" } },
                    Some(Err(RoleError::Unauthenticated(_))) if !login_href.is_empty() => rsx! {
                        p { class: "fx-error", role: "alert", "{SIGN_IN_TEXT}" }
                        a { class: "fx-btn", href: "{login_href}", "Sign in" }
                    },
                    Some(Err(RoleError::Http { status: 403, .. }))
                    | Some(Err(RoleError::Http { status: 404, .. })) => rsx! {
                        p { class: "fx-muted", role: "alert", "{ROLE_NONE_TEXT}" }
                    },
                    Some(Err(error)) => rsx! {
                        p { class: "fx-error", role: "alert", "{error}" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(list)) if rows.is_empty() => rsx! {
                        p { class: "fx-muted", role: "alert", "{ROLE_NONE_TEXT}" }
                    },
                    Some(Ok(list)) => rsx! {
                        for (option, held_company) in rows.clone() {
                            div { key: "{option.id}",
                                strong { "{option.label}" }
                                if list.selected.as_deref() == Some(option.id.as_str()) {
                                    span { class: "fx-muted", "Current role" }
                                }
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        company.set(held_company.clone());
                                        pick.set(Some(option.clone()));
                                        notice.set(false);
                                        screen.set(AppsScreen::RoleConfirm);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
pub(super) fn AppsRoleConfirmView(
    port: RoleWrap,
    company: Signal<String>,
    next: String,
    mut pick: Signal<Option<RoleOption>>,
    revision: Signal<i64>,
    mut notice: Signal<bool>,
    mut epoch: Signal<u64>,
    mut screen: Signal<AppsScreen>,
) -> Element {
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<(String, String)>);
    let chosen = pick.read().clone();
    rsx! {
        div {
            section { class: "fx-card", aria_label: "Confirm role",
                h2 { class: "fx-h2", "Confirm role" }
                match chosen.clone() {
                    None => rsx! {
                        p { class: "fx-muted", "No role selected" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            type: "button",
                            onclick: move |_| screen.set(AppsScreen::RoleChoice),
                            "Back"
                        }
                    },
                    Some(option) => rsx! {
                        strong { "{option.label}" }
                        p { class: "fx-muted",
                            "Assignment {option.id} · version {option.version} · revision {revision.read()}"
                        }
                        if let Some((path, href)) = done.read().clone() {
                            p { class: "fx-muted", "Role selected." }
                            div {
                                a { class: "fx-btn", href: "{path}", "Open dashboard" }
                                if crate::safe_nav_href(&href) {
                                    a { class: "fx-btn fx-btn-ghost", href: "{href}", "Open role home" }
                                }
                            }
                        } else {
                            if !failure.read().is_empty() {
                                p { class: "fx-error", role: "alert", "{failure.read().clone()}" }
                            }
                            div {
                                button {
                                    class: "fx-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        let picked = match pick.read().clone() {
                                            Some(picked) => picked,
                                            None => return,
                                        };
                                        failure.set(String::new());
                                        match port.0.select_for(&company.read(), &picked.id, picked.version, *revision.read()) {
                                            Ok(selected) => {
                                                let path = role_launch_path(&company.read(), &next);
                                                role_go(&path);
                                                done.set(Some((path, selected.href)));
                                            },
                                            Err(RoleError::Conflict(_)) => {
                                                notice.set(true);
                                                let next = epoch.read().wrapping_add(1);
                                                epoch.set(next);
                                                pick.set(None);
                                                screen.set(AppsScreen::RoleChoice);
                                            },
                                            Err(_) => failure.set(ROLE_FAIL_TEXT.to_owned()),
                                        }
                                    },
                                    "Use this role"
                                }
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    type: "button",
                                    onclick: move |_| screen.set(AppsScreen::RoleChoice),
                                    "Back"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[component]
pub(super) fn AppsWorkspacePreviewRoleRow(
    pick: ChoicePreviewRole,
    company: String,
    revision: i64,
    role: RoleWrap,
    on_activate: Callback<()>,
    mut failed: Signal<String>,
) -> Element {
    let opener_role = role.clone();
    let pick_clone = pick.clone();
    let company_clone = company.clone();
    let mut activate = on_activate;
    rsx! {
        div { key: "{pick.id}",
            strong { "{pick.label}" }
            if pick.selected {
                span { class: "fx-muted", "Current role" }
            }
            span { class: "fx-muted", "version {pick.version}" }
            if !cfg!(target_arch = "wasm32") {
                button {
                    class: "fx-btn fx-btn-ghost",
                    type: "button",
                    aria_label: "Use role {pick.label}",
                    onclick: move |_| {
                        failed.set(String::new());
                        match activate_preview_role(&opener_role, &company_clone, revision, &pick_clone) {
                            Ok(()) => activate.call(()),
                            Err(message) => failed.set(message),
                        }
                    },
                    "Use this role"
                }
            }
        }
    }
}

#[component]
pub(super) fn AppsWorkspaceChoiceRow(
    choice: WorkspaceChoice,
    port: ChoiceWrap,
    role: RoleWrap,
    on_activate: Callback<()>,
    mut shown: Signal<Option<(String, Result<ChoicePreview, String>)>>,
) -> Element {
    let preview_key = choice.key.clone();
    let preview_port = port.0.clone();
    let opener = choice.clone();
    let opener_role = role.clone();
    let opener_company = choice.company_id.clone();
    let mut on_open = on_activate.clone();
    let mut failed = use_signal(String::new);
    let branch = choice.branch.clone();
    let mine = shown
        .read()
        .as_ref()
        .is_some_and(|(key, _)| key == &choice.key);
    let preview_now = shown.read().clone();
    let preview_revision = match &preview_now {
        Some((_, Ok(preview))) => preview.revision,
        _ => 0,
    };
    let failed_now = failed.read().clone();
    rsx! {
        div { key: "{choice.key}",
            strong { "{choice.label}" }
            span { class: "fx-muted", "{choice.holding} · {choice.company} · {choice.workspace}" }
            if let Some(branch) = &branch {
                span { class: "fx-muted", "{branch}" }
            }
            span { class: "fx-muted", "{choice.product}" }
            button {
                class: "fx-btn fx-btn-ghost",
                type: "button",
                aria_label: "Preview {choice.label}",
                onclick: move |_| {
                    let key = preview_key.clone();
                    match preview_port.preview(&key) {
                        Ok(preview) => shown.set(Some((key, Ok(preview)))),
                        Err(error) => shown.set(Some((key, Err(error.to_string())))),
                    }
                },
                "Preview"
            }
            if cfg!(target_arch = "wasm32") {
                a {
                    class: "fx-btn",
                    href: "{choice_launch_path(&choice)}",
                    aria_label: "Open {choice.label}",
                    onclick: move |_| {
                        choice_go(&opener);
                    },
                    "Open"
                }
            }
            if !cfg!(target_arch = "wasm32") {
                button {
                    class: "fx-btn",
                    type: "button",
                    aria_label: "Open {choice.label}",
                    onclick: move |_| {
                        failed.set(String::new());
                        match activate_choice_company(&opener_role, &opener_company) {
                            Ok(()) => on_open.call(()),
                            Err(message) => failed.set(message),
                        }
                    },
                    "Open"
                }
            }
            if !failed_now.is_empty() {
                p { class: "fx-error", role: "alert", "{failed_now}" }
            }
        }
        if mine {
            div { key: "preview-{choice.key}", class: "fx-card",
                match preview_now {
                    Some((_, Ok(preview))) => rsx! {
                        p { class: "fx-muted", "Preview only — nothing is selected." }
                        for pick in preview.roles.clone() {
                            AppsWorkspacePreviewRoleRow { key: "{pick.id}", pick: pick, company: choice.company_id.clone(), revision: preview_revision, role: role.clone(), on_activate: on_activate.clone(), failed: failed }
                        }
                    },
                    Some((_, Err(message))) => rsx! {
                        p { class: "fx-error", role: "alert", "{message}" }
                    },
                    _ => rsx! {},
                }
            }
        }
    }
}

#[component]
pub(super) fn AppsWorkspaceChoiceView(
    port: ChoiceWrap,
    role: RoleWrap,
    on_activate: Callback<()>,
    mut epoch: Signal<u64>,
    open: bool,
) -> Element {
    let first = port.0.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let shown = use_signal(|| None::<(String, Result<ChoicePreview, String>)>);
    let mut direct_done = use_signal(|| false);
    use_effect(move || {
        if *direct_done.read() {
            return;
        }
        if let Some(Ok(choices)) = &*list.read()
            && let Some(path) = workspace_choice_direct_open(choices, open)
        {
            direct_done.set(true);
            role_go(&path);
        }
    });
    let got = list.read().clone();
    rsx! {
        div {
            section { class: "fx-card", aria_label: "Choose a workspace",
                h2 { class: "fx-h2", "Choose a workspace" }
                p { class: "fx-muted", "Choose a workspace to open. Previewing a workspace selects nothing." }
                match got {
                    None => rsx! { p { class: "fx-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "fx-error", role: "alert", "{error}" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(choices)) if choices.is_empty() => rsx! {
                        p { class: "fx-muted", role: "alert", "{WORKSPACE_CHOICE_EMPTY_TEXT}" }
                    },
                    Some(Ok(choices)) => rsx! {
                        for choice in choices.clone() {
                            AppsWorkspaceChoiceRow { key: "{choice.key}", choice: choice, port: port.clone(), role: role.clone(), on_activate: on_activate.clone(), shown: shown }
                        }
                    },
                }
            }
        }
    }
}

#[component]
pub(super) fn AppsCommentActionsView(port: AppsPort, slug: String, post_id: String, comment_id: String) -> Element {
    let first = port.0.clone();
    let want_post = post_id.clone();
    let want_comment = comment_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want_post = want_post.clone();
        let want_comment = want_comment.clone();
        async move {
            let page = p.list_post_comments(&want_post, None).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|comment| comment.id == want_comment))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(comment))) => rsx! {
                    { erpx_apps_product_ui::CommentRecordActions(port.0.clone(), slug.clone(), post_id.clone(), comment.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Comment not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsRoomManageView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let overview = p.list_conversations().await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(overview.rooms.into_iter().find(|room| room.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(room))) => rsx! {
                    { erpx_apps_product_ui::RoomManageForm(port.0.clone(), slug.clone(), room.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Room not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsTeamManageView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let overview = p.list_conversations().await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(overview.teams.into_iter().find(|team| team.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(team))) => rsx! {
                    { erpx_apps_product_ui::TeamManageForm(port.0.clone(), slug.clone(), team.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Team not found" } },
            }
        }
    }
}

#[component]
pub(super) fn AppsCalendarViewScreen(port: AppsPort) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => erpx_apps_product_ui::CalendarView(loaded.milestones),
        Some(Err(error)) => rsx! {
            p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(&error)}" }
        },
        None => rsx! {
            p { class: "fx-muted", "Loading…" }
        },
    }
}

#[component]
pub(super) fn AppsCalendarAtScreen(port: AppsPort) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => erpx_apps_product_ui::CalendarViewAt(loaded.milestones, 0),
        Some(Err(error)) => rsx! {
            p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(&error)}" }
        },
        None => rsx! {
            p { class: "fx-muted", "Loading…" }
        },
    }
}

#[component]
pub(super) fn ApsAppsHomeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AppsHome(port.0, slug)
}

#[component]
pub(super) fn ApsPostListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PostList(port.0, slug)
}

#[component]
pub(super) fn ApsPostRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostRecord(port.0, slug, id)
}

#[component]
pub(super) fn ApsPostComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PostCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsPostCommentsView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostComments(port.0, slug, id, "panel")
}

#[component]
pub(super) fn ApsPostRevisionListView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostRevisionList(port.0, slug, id)
}

#[component]
pub(super) fn ApsReportFormView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ReportForm(port.0, slug, id, "panel")
}

#[component]
pub(super) fn ApsStoryListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::StoryList(port.0, slug)
}

#[component]
pub(super) fn ApsStoryComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::StoryCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsTopicFollowFormView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::TopicFollowForm(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsNoticeListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NoticeList(port.0, slug)
}

#[component]
pub(super) fn ApsNoticeComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NoticeCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsNoticeRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::NoticeRecord(port.0, slug, id)
}

#[component]
pub(super) fn ApsNotificationListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NotificationList(port.0, slug)
}

pub(super) fn forms_host_key(slug: &str) -> Option<String> {
    matches!(slug, "acme" | "northstar" | "erpx" | "ezze" | "local")
        .then(|| "forms".to_owned())
}

#[cfg(test)]
#[test]
fn forms_host_key_follows_registered_slug_context() {
    assert_eq!(forms_host_key("acme"), Some("forms".to_owned()));
    assert_eq!(forms_host_key("northstar"), Some("forms".to_owned()));
    assert_eq!(forms_host_key("erpx"), Some("forms".to_owned()));
    assert_eq!(forms_host_key("ezze"), Some("forms".to_owned()));
    assert_eq!(forms_host_key("local"), Some("forms".to_owned()));
    assert_eq!(forms_host_key(""), None);
    assert_eq!(forms_host_key("custom"), None);
    assert_eq!(forms_host_key(" "), None);
    assert_eq!(forms_host_key(" acme"), None);
    assert_eq!(forms_host_key("acme "), None);
    assert_eq!(forms_host_key("ACME"), None);
    assert_eq!(forms_host_key("acme.jesadakorn.com"), None);
}

#[component]
pub(super) fn FormsEntryView(host_key: Option<String>) -> Element {
    erpx_forms_product_ui::FormsEntry(host_key)
}

#[component]
pub(super) fn ApsMenuFormView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::MenuForm(port.0, slug)
}

#[component]
pub(super) fn ApsCalendarView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Calendar(port.0, slug, 0)
}

#[component]
pub(super) fn ApsAppointmentsView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Appointments(port.0, slug)
}

#[component]
pub(super) fn ApsAppointmentComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AppointmentCompose(port.0, slug, None, "panel")
}

#[component]
pub(super) fn ApsAnnouncementsView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Announcements(port.0, slug)
}

#[component]
pub(super) fn ApsAnnouncementComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AnnouncementCompose(port.0, slug, None, "panel")
}

#[component]
pub(super) fn ApsHierarchyListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HierarchyList(port.0, slug)
}

#[component]
pub(super) fn ApsDailyPlanView(port: AppsPort, slug: String, date: String) -> Element {
    erpx_apps_product_ui::DailyPlan(port.0, slug, date)
}

#[component]
pub(super) fn ApsConversationListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::ConversationList(port.0, slug)
}

#[component]
pub(super) fn ApsConversationView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::Conversation(port.0, slug, id)
}

#[component]
pub(super) fn ApsPeopleListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PeopleList(port.0, slug)
}

#[component]
pub(super) fn ApsTeamScreenView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::TeamScreen(port.0, slug, id)
}

#[component]
pub(super) fn ApsRoomComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::RoomCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsTeamComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::TeamCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsChannelComposeView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ChannelCompose(port.0, slug, id, "panel")
}

#[component]
pub(super) fn ApsMessageComposeView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::MessageCompose(port.0, slug, id, "panel")
}

#[component]
pub(super) fn ApsHandbookListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookList(port.0, slug)
}

#[component]
pub(super) fn ApsHandbookRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::HandbookRecord(port.0, slug, id)
}

#[component]
pub(super) fn ApsHandbookComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookCompose(port.0, slug, "panel")
}

#[component]
pub(super) fn ApsHandbookEditorListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookEditorList(port.0, slug)
}

#[component]
pub(super) fn ApsExecutiveListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::ExecutiveList(port.0, slug)
}

#[component]
pub(super) fn ApsExecutiveRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ExecutiveRecord(port.0, slug, id)
}

#[component]
pub(super) fn ApsStaffTaskListView(
    port: AppsPort,
    slug: String,
    queue: &'static str,
    initial_query: String,
    create_requested: bool,
) -> Element {
    erpx_apps_product_ui::StaffTaskList(port.0, slug, queue, initial_query, create_requested)
}

#[component]
pub(super) fn ApsStaffTaskRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::StaffTaskRecord(port.0, slug, id)
}

#[component]
pub(super) fn AppsPanel(port: AppsPort, slug: String, role: RoleWrap, choice: ChoiceWrap) -> Element {
    let live = port.0.clone();
    let raw_route = apps_raw_route(&slug);
    let entry = apps_entry(&slug, raw_route.clone());
    let role_entry = role_choice_entry(&slug, raw_route.as_deref());
    let role_entry_ready = matches!(&role_entry, RoleChoiceEntry::Ready { .. });
    let linked_screen = match &entry {
        AppsEntry::Link(AppsLink::Notifications) => Some(AppsScreen::Notifications),
        AppsEntry::Link(AppsLink::Post(_)) => Some(AppsScreen::Post),
        AppsEntry::Link(AppsLink::PostActions(_)) => Some(AppsScreen::PostActions),
        AppsEntry::Link(AppsLink::PostComments(_)) => Some(AppsScreen::PostComments),
        AppsEntry::Link(AppsLink::Notice(_)) => Some(AppsScreen::Notice),
        AppsEntry::Link(AppsLink::Conversation(_)) => Some(AppsScreen::Conversation),
        AppsEntry::Link(AppsLink::Team(_)) => Some(AppsScreen::Team),
        AppsEntry::Link(AppsLink::Handbook(_)) => Some(AppsScreen::HandbookRecord),
        AppsEntry::Link(AppsLink::Executive(_)) => Some(AppsScreen::ExecutiveRecord),
        AppsEntry::Link(AppsLink::Plan(_)) => Some(AppsScreen::DailyPlan),
        AppsEntry::Link(AppsLink::StaffTasks(..)) => Some(AppsScreen::StaffTasks),
        AppsEntry::Link(AppsLink::StaffTask(_)) => Some(AppsScreen::StaffTaskRecord),
        AppsEntry::Nav | AppsEntry::Unavailable => None,
    };
    let linked_post = match &entry {
        AppsEntry::Link(AppsLink::Post(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_pact = match &entry {
        AppsEntry::Link(AppsLink::PostActions(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_pcom = match &entry {
        AppsEntry::Link(AppsLink::PostComments(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_notice = match &entry {
        AppsEntry::Link(AppsLink::Notice(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_room = match &entry {
        AppsEntry::Link(AppsLink::Conversation(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_team = match &entry {
        AppsEntry::Link(AppsLink::Team(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_hb = match &entry {
        AppsEntry::Link(AppsLink::Handbook(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_exec = match &entry {
        AppsEntry::Link(AppsLink::Executive(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_plan = match &entry {
        AppsEntry::Link(AppsLink::Plan(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_task = match &entry {
        AppsEntry::Link(AppsLink::StaffTask(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_staff_tasks = match &entry {
        AppsEntry::Link(AppsLink::StaffTasks(queue, search, create)) => {
            Some((*queue, search.clone(), *create))
        }
        _ => None,
    };
    let mut screen = use_signal(|| {
        if let Some(linked) = linked_screen {
            linked
        } else if role_entry_ready {
            AppsScreen::RoleChoice
        } else if choice_launcher_open() {
            AppsScreen::WorkspaceChoice
        } else {
            AppsScreen::Home
        }
    });
    let mut post_text = use_signal(|| linked_post.clone().unwrap_or_default());
    let mut post_id = use_signal(|| linked_post.clone());
    let mut pact_text = use_signal(|| linked_pact.clone().unwrap_or_default());
    let mut pact_id = use_signal(|| linked_pact.clone());
    let mut pcom_text = use_signal(|| linked_pcom.clone().unwrap_or_default());
    let mut pcom_id = use_signal(|| linked_pcom.clone());
    let mut prev_text = use_signal(String::new);
    let mut prev_id = use_signal(|| None::<String>);
    let mut prec_text = use_signal(String::new);
    let mut prec_id = use_signal(|| None::<String>);
    let mut report_text = use_signal(String::new);
    let mut report_id = use_signal(|| None::<String>);
    let mut cpost_text = use_signal(String::new);
    let mut cpost_id = use_signal(|| None::<String>);
    let mut comment_text = use_signal(String::new);
    let mut comment_id = use_signal(|| None::<String>);
    let mut notice_text = use_signal(|| linked_notice.clone().unwrap_or_default());
    let mut notice_id = use_signal(|| linked_notice.clone());
    let mut exec_text = use_signal(|| linked_exec.clone().unwrap_or_default());
    let mut exec_id = use_signal(|| linked_exec.clone());
    let mut edata_text = use_signal(String::new);
    let mut edata_id = use_signal(|| None::<String>);
    let role_pick = use_signal(|| None::<RoleOption>);
    let role_revision = use_signal(|| 0i64);
    let role_company_seed = match &role_entry {
        RoleChoiceEntry::Ready { company, .. } => company.clone(),
        _ => stored_company_selector().unwrap_or_default(),
    };
    let role_company = use_signal(|| role_company_seed.clone());
    let role_epoch = use_signal(|| 0u64);
    let role_entry_changed = matches!(&role_entry, RoleChoiceEntry::Ready { changed: true, .. });
    let role_notice = use_signal(|| role_entry_changed);
    let choice_epoch = use_signal(|| 0u64);
    let mut hb_text = use_signal(|| linked_hb.clone().unwrap_or_default());
    let mut hb_id = use_signal(|| linked_hb.clone());
    let mut hbact_text = use_signal(String::new);
    let mut hbact_id = use_signal(|| None::<String>);
    let mut hbupd_text = use_signal(String::new);
    let mut hbupd_id = use_signal(|| None::<String>);
    let mut appt_text = use_signal(String::new);
    let mut appt_id = use_signal(|| None::<String>);
    let mut ann_text = use_signal(String::new);
    let mut ann_id = use_signal(|| None::<String>);
    let mut room_text = use_signal(|| linked_room.clone().unwrap_or_default());
    let mut room_id = use_signal(|| linked_room.clone());
    let mut team_text = use_signal(|| linked_team.clone().unwrap_or_default());
    let mut team_id = use_signal(|| linked_team.clone());
    let mut chan_text = use_signal(String::new);
    let mut chan_id = use_signal(|| None::<String>);
    let mut msg_text = use_signal(String::new);
    let mut msg_id = use_signal(|| None::<String>);
    let mut rman_text = use_signal(String::new);
    let mut rman_id = use_signal(|| None::<String>);
    let mut tman_text = use_signal(String::new);
    let mut tman_id = use_signal(|| None::<String>);
    let mut plan_text = use_signal(|| linked_plan.clone().unwrap_or_default());
    let mut plan_date = use_signal(|| linked_plan.clone());
    let mut task_text = use_signal(|| linked_task.clone().unwrap_or_default());
    let mut task_id = use_signal(|| linked_task.clone());
    let mut staff_queue = use_signal(|| {
        linked_staff_tasks
            .clone()
            .map(|(queue, _, _)| queue)
            .unwrap_or("all")
    });
    let mut staff_search = use_signal(|| {
        linked_staff_tasks
            .clone()
            .map(|(_, search, _)| search)
            .unwrap_or_default()
    });
    let mut staff_create = use_signal(|| {
        linked_staff_tasks
            .clone()
            .map(|(_, _, create)| create)
            .unwrap_or(false)
    });
    let now = *screen.read();
    let post_value = post_text.read().clone();
    let pact_value = pact_text.read().clone();
    let pcom_value = pcom_text.read().clone();
    let prev_value = prev_text.read().clone();
    let prec_value = prec_text.read().clone();
    let report_value = report_text.read().clone();
    let cpost_value = cpost_text.read().clone();
    let comment_value = comment_text.read().clone();
    let notice_value = notice_text.read().clone();
    let exec_value = exec_text.read().clone();
    let edata_value = edata_text.read().clone();
    let hb_value = hb_text.read().clone();
    let hbact_value = hbact_text.read().clone();
    let hbupd_value = hbupd_text.read().clone();
    let appt_value = appt_text.read().clone();
    let ann_value = ann_text.read().clone();
    let room_value = room_text.read().clone();
    let team_value = team_text.read().clone();
    let chan_value = chan_text.read().clone();
    let msg_value = msg_text.read().clone();
    let rman_value = rman_text.read().clone();
    let tman_value = tman_text.read().clone();
    let plan_value = plan_text.read().clone();
    let task_value = task_text.read().clone();
    let post = post_id.read().clone();
    let pact = pact_id.read().clone();
    let pcom = pcom_id.read().clone();
    let prev = prev_id.read().clone();
    let prec = prec_id.read().clone();
    let report = report_id.read().clone();
    let cpost = cpost_id.read().clone();
    let comment = comment_id.read().clone();
    let notice = notice_id.read().clone();
    let exec = exec_id.read().clone();
    let edata = edata_id.read().clone();
    let hb = hb_id.read().clone();
    let hbact = hbact_id.read().clone();
    let hbupd = hbupd_id.read().clone();
    let appt = appt_id.read().clone();
    let ann = ann_id.read().clone();
    let room = room_id.read().clone();
    let team = team_id.read().clone();
    let chan = chan_id.read().clone();
    let msg = msg_id.read().clone();
    let rman = rman_id.read().clone();
    let tman = tman_id.read().clone();
    let plan = plan_date.read().clone();
    let task = task_id.read().clone();
    let staff_key = format!(
        "apps-staff-tasks-{}-{}-{}",
        *staff_queue.read(),
        staff_search.read(),
        *staff_create.read()
    );
    if entry == AppsEntry::Unavailable {
        return rsx! {
            section { class: "fx-card", aria_label: "Apps record link unavailable",
                h2 { class: "fx-h2", "Record link unavailable" }
                p { class: "fx-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
            }
        };
    }
    if role_entry == RoleChoiceEntry::Denied {
        return rsx! {
            section { class: "fx-card", aria_label: "Choose a work role",
                h2 { class: "fx-h2", "Choose a work role" }
                p { class: "fx-muted", role: "alert", "{ROLE_NONE_TEXT}" }
            }
        };
    }
    let confirm_next = match &role_entry {
        RoleChoiceEntry::Ready { next, .. } => next.clone(),
        _ => role_next(),
    };
    let role_login_href = match &role_entry {
        RoleChoiceEntry::Ready { company, next, .. } => format!(
            "/sso/start?next={}",
            erpx_client::wire::escape(&role_launch_path(company, next))
        ),
        _ => String::new(),
    };
    rsx! {
        section { class: "fx-card", aria_label: "Apps",
            nav { class: "fx-tiles", aria_label: "Apps screens",
                button {
                    class: if now == AppsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Home { "true" } else { "false" },
                    aria_label: "Open apps home",
                    onclick: move |_| screen.set(AppsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Posts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Posts { "true" } else { "false" },
                    aria_label: "Open posts",
                    onclick: move |_| screen.set(AppsScreen::Posts),
                    span { class: "fx-tile-label", "Posts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Post { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Post { "true" } else { "false" },
                    aria_label: "Open post",
                    onclick: move |_| screen.set(AppsScreen::Post),
                    span { class: "fx-tile-label", "Post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::PostCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostCompose { "true" } else { "false" },
                    aria_label: "Open new post",
                    onclick: move |_| screen.set(AppsScreen::PostCompose),
                    span { class: "fx-tile-label", "New post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::PostActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostActions { "true" } else { "false" },
                    aria_label: "Open post actions",
                    onclick: move |_| screen.set(AppsScreen::PostActions),
                    span { class: "fx-tile-label", "Post actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::PostComments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostComments { "true" } else { "false" },
                    aria_label: "Open post comments",
                    onclick: move |_| screen.set(AppsScreen::PostComments),
                    span { class: "fx-tile-label", "Post comments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::PostRevisions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostRevisions { "true" } else { "false" },
                    aria_label: "Open post revisions",
                    onclick: move |_| screen.set(AppsScreen::PostRevisions),
                    span { class: "fx-tile-label", "Post revisions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::PostRecordActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostRecordActions { "true" } else { "false" },
                    aria_label: "Open post record actions",
                    onclick: move |_| screen.set(AppsScreen::PostRecordActions),
                    span { class: "fx-tile-label", "Post record actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Report { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Report { "true" } else { "false" },
                    aria_label: "Open report post",
                    onclick: move |_| screen.set(AppsScreen::Report),
                    span { class: "fx-tile-label", "Report post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::CommentActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CommentActions { "true" } else { "false" },
                    aria_label: "Open comment actions",
                    onclick: move |_| screen.set(AppsScreen::CommentActions),
                    span { class: "fx-tile-label", "Comment actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Stories { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Stories { "true" } else { "false" },
                    aria_label: "Open stories",
                    onclick: move |_| screen.set(AppsScreen::Stories),
                    span { class: "fx-tile-label", "Stories" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::StoryCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::StoryCompose { "true" } else { "false" },
                    aria_label: "Open new story",
                    onclick: move |_| screen.set(AppsScreen::StoryCompose),
                    span { class: "fx-tile-label", "New story" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::TopicFollow { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TopicFollow { "true" } else { "false" },
                    aria_label: "Open topic follow",
                    onclick: move |_| screen.set(AppsScreen::TopicFollow),
                    span { class: "fx-tile-label", "Topic follow" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Notices { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notices { "true" } else { "false" },
                    aria_label: "Open notices",
                    onclick: move |_| screen.set(AppsScreen::Notices),
                    span { class: "fx-tile-label", "Notices" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::NoticeCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::NoticeCompose { "true" } else { "false" },
                    aria_label: "Open new notice",
                    onclick: move |_| screen.set(AppsScreen::NoticeCompose),
                    span { class: "fx-tile-label", "New notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Notice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notice { "true" } else { "false" },
                    aria_label: "Open notice",
                    onclick: move |_| screen.set(AppsScreen::Notice),
                    span { class: "fx-tile-label", "Notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open notifications",
                    onclick: move |_| screen.set(AppsScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Forms { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Forms { "true" } else { "false" },
                    aria_label: "Open forms",
                    onclick: move |_| screen.set(AppsScreen::Forms),
                    span { class: "fx-tile-label", "Forms" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Calendar { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Calendar { "true" } else { "false" },
                    aria_label: "Open calendar",
                    onclick: move |_| screen.set(AppsScreen::Calendar),
                    span { class: "fx-tile-label", "Calendar" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::CalendarView { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CalendarView { "true" } else { "false" },
                    aria_label: "Open calendar view",
                    onclick: move |_| screen.set(AppsScreen::CalendarView),
                    span { class: "fx-tile-label", "Calendar view" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::CalendarAt { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CalendarAt { "true" } else { "false" },
                    aria_label: "Open calendar at offset",
                    onclick: move |_| screen.set(AppsScreen::CalendarAt),
                    span { class: "fx-tile-label", "Calendar at offset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Appointments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Appointments { "true" } else { "false" },
                    aria_label: "Open appointments",
                    onclick: move |_| screen.set(AppsScreen::Appointments),
                    span { class: "fx-tile-label", "Appointments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::AppointmentCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AppointmentCompose { "true" } else { "false" },
                    aria_label: "Open new appointment",
                    onclick: move |_| screen.set(AppsScreen::AppointmentCompose),
                    span { class: "fx-tile-label", "New appointment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::AppointmentActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AppointmentActions { "true" } else { "false" },
                    aria_label: "Open appointment actions",
                    onclick: move |_| screen.set(AppsScreen::AppointmentActions),
                    span { class: "fx-tile-label", "Appointment actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Announcements { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Announcements { "true" } else { "false" },
                    aria_label: "Open announcements",
                    onclick: move |_| screen.set(AppsScreen::Announcements),
                    span { class: "fx-tile-label", "Announcements" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::AnnouncementCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AnnouncementCompose { "true" } else { "false" },
                    aria_label: "Open new announcement",
                    onclick: move |_| screen.set(AppsScreen::AnnouncementCompose),
                    span { class: "fx-tile-label", "New announcement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::AnnouncementActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AnnouncementActions { "true" } else { "false" },
                    aria_label: "Open announcement actions",
                    onclick: move |_| screen.set(AppsScreen::AnnouncementActions),
                    span { class: "fx-tile-label", "Announcement actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Hierarchy { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Hierarchy { "true" } else { "false" },
                    aria_label: "Open hierarchy",
                    onclick: move |_| screen.set(AppsScreen::Hierarchy),
                    span { class: "fx-tile-label", "Hierarchy" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::DailyPlan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::DailyPlan { "true" } else { "false" },
                    aria_label: "Open daily plan",
                    onclick: move |_| screen.set(AppsScreen::DailyPlan),
                    span { class: "fx-tile-label", "Daily plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Conversations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Conversations { "true" } else { "false" },
                    aria_label: "Open conversations",
                    onclick: move |_| screen.set(AppsScreen::Conversations),
                    span { class: "fx-tile-label", "Conversations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Conversation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Conversation { "true" } else { "false" },
                    aria_label: "Open conversation",
                    onclick: move |_| screen.set(AppsScreen::Conversation),
                    span { class: "fx-tile-label", "Conversation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::People { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::People { "true" } else { "false" },
                    aria_label: "Open people",
                    onclick: move |_| screen.set(AppsScreen::People),
                    span { class: "fx-tile-label", "People" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Team { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Team { "true" } else { "false" },
                    aria_label: "Open team",
                    onclick: move |_| screen.set(AppsScreen::Team),
                    span { class: "fx-tile-label", "Team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::RoomCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoomCompose { "true" } else { "false" },
                    aria_label: "Open new room",
                    onclick: move |_| screen.set(AppsScreen::RoomCompose),
                    span { class: "fx-tile-label", "New room" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::TeamCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TeamCompose { "true" } else { "false" },
                    aria_label: "Open new team",
                    onclick: move |_| screen.set(AppsScreen::TeamCompose),
                    span { class: "fx-tile-label", "New team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::ChannelCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ChannelCompose { "true" } else { "false" },
                    aria_label: "Open new channel",
                    onclick: move |_| screen.set(AppsScreen::ChannelCompose),
                    span { class: "fx-tile-label", "New channel" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::MessageCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::MessageCompose { "true" } else { "false" },
                    aria_label: "Open new message",
                    onclick: move |_| screen.set(AppsScreen::MessageCompose),
                    span { class: "fx-tile-label", "New message" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::RoomManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoomManage { "true" } else { "false" },
                    aria_label: "Open manage room",
                    onclick: move |_| screen.set(AppsScreen::RoomManage),
                    span { class: "fx-tile-label", "Manage room" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::TeamManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TeamManage { "true" } else { "false" },
                    aria_label: "Open manage team",
                    onclick: move |_| screen.set(AppsScreen::TeamManage),
                    span { class: "fx-tile-label", "Manage team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Handbook { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Handbook { "true" } else { "false" },
                    aria_label: "Open handbook",
                    onclick: move |_| screen.set(AppsScreen::Handbook),
                    span { class: "fx-tile-label", "Handbook" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::HandbookRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookRecord { "true" } else { "false" },
                    aria_label: "Open handbook article",
                    onclick: move |_| screen.set(AppsScreen::HandbookRecord),
                    span { class: "fx-tile-label", "Handbook article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::HandbookCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookCompose { "true" } else { "false" },
                    aria_label: "Open new article",
                    onclick: move |_| screen.set(AppsScreen::HandbookCompose),
                    span { class: "fx-tile-label", "New article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::HandbookActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookActions { "true" } else { "false" },
                    aria_label: "Open article actions",
                    onclick: move |_| screen.set(AppsScreen::HandbookActions),
                    span { class: "fx-tile-label", "Article actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::HandbookUpdate { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookUpdate { "true" } else { "false" },
                    aria_label: "Open edit article",
                    onclick: move |_| screen.set(AppsScreen::HandbookUpdate),
                    span { class: "fx-tile-label", "Edit article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::HandbookEditors { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookEditors { "true" } else { "false" },
                    aria_label: "Open editors",
                    onclick: move |_| screen.set(AppsScreen::HandbookEditors),
                    span { class: "fx-tile-label", "Editors" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::Executive { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Executive { "true" } else { "false" },
                    aria_label: "Open executive",
                    onclick: move |_| screen.set(AppsScreen::Executive),
                    span { class: "fx-tile-label", "Executive" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::ExecutiveRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ExecutiveRecord { "true" } else { "false" },
                    aria_label: "Open executive report",
                    onclick: move |_| screen.set(AppsScreen::ExecutiveRecord),
                    span { class: "fx-tile-label", "Executive report" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::ExecutiveData { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ExecutiveData { "true" } else { "false" },
                    aria_label: "Open executive data",
                    onclick: move |_| screen.set(AppsScreen::ExecutiveData),
                    span { class: "fx-tile-label", "Executive data" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::RoleChoice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoleChoice { "true" } else { "false" },
                    aria_label: "Open work role",
                    onclick: move |_| screen.set(AppsScreen::RoleChoice),
                    span { class: "fx-tile-label", "Work role" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::RoleConfirm { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoleConfirm { "true" } else { "false" },
                    aria_label: "Open confirm role",
                    onclick: move |_| screen.set(AppsScreen::RoleConfirm),
                    span { class: "fx-tile-label", "Confirm role" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::WorkspaceChoice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::WorkspaceChoice { "true" } else { "false" },
                    aria_label: "Open workspace",
                    onclick: move |_| screen.set(AppsScreen::WorkspaceChoice),
                    span { class: "fx-tile-label", "Workspace" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == AppsScreen::StaffTasks { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::StaffTasks { "true" } else { "false" },
                    aria_label: "Open staff tasks",
                    onclick: move |_| screen.set(AppsScreen::StaffTasks),
                    span { class: "fx-tile-label", "Staff tasks" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                AppsScreen::Home => rsx! {
                    div { class: "fx-apps-overview", style: "display:grid;grid-template-columns:minmax(0,1fr);gap:1rem",
                        section { aria_label: "Apps overview",
                            ApsAppsHomeView { port: AppsPort(live.clone()), slug: slug.clone() }
                        }
                        section { aria_label: "Latest posts",
                            ApsPostListView { port: AppsPort(live.clone()), slug: slug.clone() }
                        }
                        section { aria_label: "Latest notices",
                            ApsNoticeListView { port: AppsPort(live.clone()), slug: slug.clone() }
                        }
                    }
                },
                AppsScreen::Posts => rsx! {
                    ApsPostListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Post => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{post_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| post_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&post_value).is_none(),
                            onclick: move |_| post_id.set(apps_id(&post_text.read())),
                            "Open post"
                        }
                    }
                    if let Some(id) = &post {
                        div { key: "app-post-{id}",
                            ApsPostRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open the post." }
                    }
                },
                AppsScreen::PostCompose => rsx! {
                    ApsPostComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::PostActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{pact_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| pact_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&pact_value).is_none(),
                            onclick: move |_| pact_id.set(apps_id(&pact_text.read())),
                            "Open post actions"
                        }
                    }
                    if let Some(id) = &pact {
                        div { key: "app-post-actions-{id}",
                            AppsPostActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post actions." }
                    }
                },
                AppsScreen::PostComments => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{pcom_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| pcom_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&pcom_value).is_none(),
                            onclick: move |_| pcom_id.set(apps_id(&pcom_text.read())),
                            "Open post comments"
                        }
                    }
                    if let Some(id) = &pcom {
                        div { key: "app-post-comments-{id}",
                            ApsPostCommentsView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post comments." }
                    }
                },
                AppsScreen::PostRevisions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{prev_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| prev_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&prev_value).is_none(),
                            onclick: move |_| prev_id.set(apps_id(&prev_text.read())),
                            "Open post revisions"
                        }
                    }
                    if let Some(id) = &prev {
                        div { key: "app-post-revisions-{id}",
                            ApsPostRevisionListView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post revisions." }
                    }
                },
                AppsScreen::PostRecordActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{prec_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| prec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&prec_value).is_none(),
                            onclick: move |_| prec_id.set(apps_id(&prec_text.read())),
                            "Open post record actions"
                        }
                    }
                    if let Some(id) = &prec {
                        div { key: "app-post-record-actions-{id}",
                            AppsPostRecordActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post record actions." }
                    }
                },
                AppsScreen::Report => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{report_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| report_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&report_value).is_none(),
                            onclick: move |_| report_id.set(apps_id(&report_text.read())),
                            "Open report post"
                        }
                    }
                    if let Some(id) = &report {
                        div { key: "app-report-{id}",
                            ApsReportFormView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open the report form." }
                    }
                },
                AppsScreen::CommentActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{cpost_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| cpost_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{comment_value}",
                            placeholder: "Comment ID",
                            aria_label: "Comment ID",
                            oninput: move |evt| comment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&cpost_value).is_none() || apps_id(&comment_value).is_none(),
                            onclick: move |_| {
                                cpost_id.set(apps_id(&cpost_text.read()));
                                comment_id.set(apps_id(&comment_text.read()));
                            },
                            "Open comment actions"
                        }
                    }
                    if let (Some(post_id), Some(comment_id)) = (&cpost, &comment) {
                        div { key: "app-comment-actions-{post_id}-{comment_id}",
                            AppsCommentActionsView { port: port.clone(), slug: slug.clone(), post_id: post_id.clone(), comment_id: comment_id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID and a comment ID to open comment actions." }
                    }
                },
                AppsScreen::Stories => rsx! {
                    ApsStoryListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::StoryCompose => rsx! {
                    ApsStoryComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::TopicFollow => rsx! {
                    ApsTopicFollowFormView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Notices => rsx! {
                    ApsNoticeListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::NoticeCompose => rsx! {
                    ApsNoticeComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Notice => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notice_value}",
                            placeholder: "Notice ID",
                            aria_label: "Notice ID",
                            oninput: move |evt| notice_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&notice_value).is_none(),
                            onclick: move |_| notice_id.set(apps_id(&notice_text.read())),
                            "Open notice"
                        }
                    }
                    if let Some(id) = &notice {
                        div { key: "app-notice-{id}",
                            ApsNoticeRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a notice ID to open the notice." }
                    }
                },
                AppsScreen::Notifications => rsx! {
                    ApsNotificationListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Forms => rsx! {
                    FormsEntryView { host_key: forms_host_key(&slug) }
                    ApsMenuFormView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Calendar => rsx! {
                    ApsCalendarView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::CalendarView => rsx! {
                    AppsCalendarViewScreen { port: port.clone() }
                },
                AppsScreen::CalendarAt => rsx! {
                    AppsCalendarAtScreen { port: port.clone() }
                },
                AppsScreen::Appointments => rsx! {
                    ApsAppointmentsView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AppointmentCompose => rsx! {
                    ApsAppointmentComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AppointmentActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{appt_value}",
                            placeholder: "Appointment ID",
                            aria_label: "Appointment ID",
                            oninput: move |evt| appt_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&appt_value).is_none(),
                            onclick: move |_| appt_id.set(apps_id(&appt_text.read())),
                            "Open appointment actions"
                        }
                    }
                    if let Some(id) = &appt {
                        div { key: "app-appointment-actions-{id}",
                            AppsAppointmentActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an appointment ID to open appointment actions." }
                    }
                },
                AppsScreen::Announcements => rsx! {
                    ApsAnnouncementsView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AnnouncementCompose => rsx! {
                    ApsAnnouncementComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AnnouncementActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ann_value}",
                            placeholder: "Announcement ID",
                            aria_label: "Announcement ID",
                            oninput: move |evt| ann_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&ann_value).is_none(),
                            onclick: move |_| ann_id.set(apps_id(&ann_text.read())),
                            "Open announcement actions"
                        }
                    }
                    if let Some(id) = &ann {
                        div { key: "app-announcement-actions-{id}",
                            AppsAnnouncementActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an announcement ID to open announcement actions." }
                    }
                },
                AppsScreen::Hierarchy => rsx! {
                    ApsHierarchyListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::DailyPlan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{plan_value}",
                            placeholder: "Plan date",
                            aria_label: "Plan date",
                            oninput: move |evt| plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: !erpx_apps_product_ui::valid_plan_date(plan_value.trim()),
                            onclick: move |_| {
                                plan_date.set(erpx_apps_product_ui::valid_plan_date(plan_text.read().trim()).then(|| plan_text.read().trim().to_owned()))
                            },
                            "Open daily plan"
                        }
                    }
                    if let Some(date) = &plan {
                        div { key: "app-plan-{date}",
                            ApsDailyPlanView { port: AppsPort(live.clone()), slug: slug.clone(), date: date.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a valid plan date to open the daily plan." }
                    }
                },
                AppsScreen::Conversations => rsx! {
                    ApsConversationListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Conversation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{room_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| room_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&room_value).is_none(),
                            onclick: move |_| room_id.set(apps_id(&room_text.read())),
                            "Open conversation"
                        }
                    }
                    if let Some(id) = &room {
                        div { key: "app-conversation-{id}",
                            ApsConversationView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open the conversation." }
                    }
                },
                AppsScreen::People => rsx! {
                    ApsPeopleListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Team => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{team_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| team_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&team_value).is_none(),
                            onclick: move |_| team_id.set(apps_id(&team_text.read())),
                            "Open team"
                        }
                    }
                    if let Some(id) = &team {
                        div { key: "app-team-{id}",
                            ApsTeamScreenView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open the team." }
                    }
                },
                AppsScreen::RoomCompose => rsx! {
                    ApsRoomComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::TeamCompose => rsx! {
                    ApsTeamComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::ChannelCompose => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{chan_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| chan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&chan_value).is_none(),
                            onclick: move |_| chan_id.set(apps_id(&chan_text.read())),
                            "Open new channel"
                        }
                    }
                    if let Some(id) = &chan {
                        div { key: "app-channel-{id}",
                            ApsChannelComposeView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open the new channel form." }
                    }
                },
                AppsScreen::MessageCompose => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{msg_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| msg_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&msg_value).is_none(),
                            onclick: move |_| msg_id.set(apps_id(&msg_text.read())),
                            "Open new message"
                        }
                    }
                    if let Some(id) = &msg {
                        div { key: "app-message-{id}",
                            ApsMessageComposeView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open the new message form." }
                    }
                },
                AppsScreen::RoomManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{rman_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| rman_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&rman_value).is_none(),
                            onclick: move |_| rman_id.set(apps_id(&rman_text.read())),
                            "Open manage room"
                        }
                    }
                    if let Some(id) = &rman {
                        div { key: "app-room-manage-{id}",
                            AppsRoomManageView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open room management." }
                    }
                },
                AppsScreen::TeamManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{tman_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| tman_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&tman_value).is_none(),
                            onclick: move |_| tman_id.set(apps_id(&tman_text.read())),
                            "Open manage team"
                        }
                    }
                    if let Some(id) = &tman {
                        div { key: "app-team-manage-{id}",
                            AppsTeamManageView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open team management." }
                    }
                },
                AppsScreen::Handbook => rsx! {
                    ApsHandbookListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::HandbookRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hb_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hb_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hb_value).is_none(),
                            onclick: move |_| hb_id.set(apps_id(&hb_text.read())),
                            "Open handbook article"
                        }
                    }
                    if let Some(id) = &hb {
                        div { key: "app-handbook-{id}",
                            ApsHandbookRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open the handbook article." }
                    }
                },
                AppsScreen::HandbookCompose => rsx! {
                    ApsHandbookComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::HandbookActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hbact_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hbact_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hbact_value).is_none(),
                            onclick: move |_| hbact_id.set(apps_id(&hbact_text.read())),
                            "Open article actions"
                        }
                    }
                    if let Some(id) = &hbact {
                        div { key: "app-handbook-actions-{id}",
                            AppsHandbookActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open article actions." }
                    }
                },
                AppsScreen::HandbookUpdate => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hbupd_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hbupd_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hbupd_value).is_none(),
                            onclick: move |_| hbupd_id.set(apps_id(&hbupd_text.read())),
                            "Open edit article"
                        }
                    }
                    if let Some(id) = &hbupd {
                        div { key: "app-handbook-update-{id}",
                            AppsHandbookUpdateView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open the edit article form." }
                    }
                },
                AppsScreen::HandbookEditors => rsx! {
                    ApsHandbookEditorListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Executive => rsx! {
                    ApsExecutiveListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::ExecutiveRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{exec_value}",
                            placeholder: "Report ID",
                            aria_label: "Report ID",
                            oninput: move |evt| exec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&exec_value).is_none(),
                            onclick: move |_| exec_id.set(apps_id(&exec_text.read())),
                            "Open executive report"
                        }
                    }
                    if let Some(id) = &exec {
                        div { key: "app-executive-{id}",
                            ApsExecutiveRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a report ID to open the executive report." }
                    }
                },
                AppsScreen::ExecutiveData => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{edata_value}",
                            placeholder: "Report ID",
                            aria_label: "Report ID",
                            oninput: move |evt| edata_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&edata_value).is_none(),
                            onclick: move |_| edata_id.set(apps_id(&edata_text.read())),
                            "Open executive data"
                        }
                    }
                    if let Some(id) = &edata {
                        div { key: "app-executive-data-{id}",
                            AppsExecutiveDataView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a report ID to open executive data." }
                    }
                },
                AppsScreen::RoleChoice => rsx! {
                    AppsRoleChoiceView { port: role.clone(), epoch: role_epoch, notice: role_notice, pick: role_pick, revision: role_revision, company: role_company, screen: screen, login_href: role_login_href.clone() }
                },
                AppsScreen::RoleConfirm => rsx! {
                    AppsRoleConfirmView { port: role.clone(), company: role_company, next: confirm_next.clone(), pick: role_pick, revision: role_revision, notice: role_notice, epoch: role_epoch, screen: screen }
                },
                AppsScreen::WorkspaceChoice => rsx! {
                    AppsWorkspaceChoiceView { port: choice.clone(), role: role.clone(), on_activate: Callback::new(move |_| { let mut tick = choice_epoch; let next = tick.read().wrapping_add(1); tick.set(next); }), epoch: choice_epoch, open: choice_launcher_open() }
                },
                AppsScreen::StaffTasks => rsx! {
                    div { key: "{staff_key}",
                        ApsStaffTaskListView { port: AppsPort(live.clone()), slug: slug.clone(), queue: *staff_queue.read(), initial_query: staff_search.read().clone(), create_requested: *staff_create.read() }
                    }
                },
                AppsScreen::StaffTaskRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{task_value}",
                            placeholder: "Task ID",
                            aria_label: "Task ID",
                            oninput: move |evt| task_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&task_value).is_none(),
                            onclick: move |_| task_id.set(apps_id(&task_text.read())),
                            "Open staff task"
                        }
                    }
                    if let Some(id) = &task {
                        div { key: "app-staff-task-{id}",
                            ApsStaffTaskRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a task ID to open the staff task." }
                    }
                },
            }
        }
    }
}
