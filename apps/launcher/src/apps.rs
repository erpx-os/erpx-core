use std::collections::BTreeSet;
use std::sync::Arc;

use crate::role_choice::{
    go, is_current, landing_path, pick_still_valid, roles_revoked, select_and_store_validated,
    visible_options, HttpRolePort, RoleError, RoleOption, RolePort, RoleWrap, CHANGED, FAIL,
    NO_ROLE,
};
use crate::select::{gate, Gate};
use crate::workspace_choice::{
    choice_context_key, choice_ui_key, direct_choice_for, fresh_choice, go_to, live_scope,
    native_target, recovery_choices, visible_choices, ChoiceError, ChoicePort, ChoiceWrap,
    HttpChoicePort, PreviewRole, EMPTY,
};
use dioxus::prelude::*;
use erpx_apps_product_ui::screens::error_line;
use erpx_apps_product_ui::{
    valid_plan_date, AnnouncementCompose, Announcements, AppointmentCompose, Appointments,
    AppsHome, AppsPort, BytesTransport, Calendar, CalendarView, CalendarViewAt, Conversation,
    ConversationList, DailyPlan, ExecutiveList, ExecutiveRecord, HandbookCompose,
    HandbookEditorList, HandbookList, HandbookRecord, HierarchyList, HttpAppsPort, MenuForm,
    NoticeCompose, NoticeList, NoticeRecord, NotificationList, PeopleList, PostActions,
    PostComments, PostCompose, PostList, PostRecord, RoomCompose, StaffTaskList, StaffTaskRecord,
    StoryCompose, StoryList, TeamCompose, TeamScreen, TopicFollowForm,
};

pub(crate) fn chooser_entry(path: &str) -> bool {
    matches!(path, "/applications" | "/dom/applications" | "/blitz/applications")
}

#[derive(Clone)]
struct Port(Arc<dyn AppsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortScope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: Option<erpx_client::Context>,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: Option<&erpx_client::Context>,
    user: Option<&str>,
) -> PortScope {
    PortScope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.cloned(),
    }
}

struct AppsBytes {
    base: String,
    #[cfg(not(target_arch = "wasm32"))]
    inner: erpx_ui::Live,
}

fn evidence_segment_ok(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let mut decoded = segment.to_owned();
    for _ in 0..8 {
        if decoded == "." || decoded == ".." {
            return false;
        }
        if decoded.chars().any(|ch| {
            ch.is_control() || ch == '/' || ch == '\\' || ch == '?' || ch == '#' || ch == '@'
        }) {
            return false;
        }
        let Some(next) = staff_pct_decode(&decoded) else {
            return false;
        };
        if next == decoded {
            return true;
        }
        decoded = next;
    }
    false
}

fn evidence_upload_ok(base: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if url.is_empty()
        || url.chars().any(|ch| {
            ch.is_control()
                || ch.is_whitespace()
                || ch == '\\'
                || ch == '@'
                || ch == '?'
                || ch == '#'
        })
    {
        return false;
    }
    let rest = if base.is_empty() {
        url
    } else {
        let Some(rest) = url.strip_prefix(base) else {
            return false;
        };
        rest
    };
    rest.starts_with("/api/v1/holdings/")
        && rest.contains("/uploads/")
        && rest.ends_with("/content")
        && rest.split('/').skip(1).all(evidence_segment_ok)
}

fn apps_bytes(base: String) -> Arc<dyn BytesTransport> {
    #[cfg(not(target_arch = "wasm32"))]
    let bytes: Arc<dyn BytesTransport> = Arc::new(AppsBytes {
        base,
        inner: erpx_ui::live_transport(),
    });
    #[cfg(target_arch = "wasm32")]
    let bytes: Arc<dyn BytesTransport> = Arc::new(AppsBytes { base });
    bytes
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        <erpx_client::Browser as BytesTransport>::put_bytes(
            &erpx_client::Browser,
            url,
            headers,
            body,
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl BytesTransport for AppsBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !evidence_upload_ok(&self.base, url) {
            return Err("evidence upload URL refused".to_owned());
        }
        self.inner.put_bytes(url, headers, body)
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
    Stories,
    StoryCompose,
    TopicFollow,
    Appointments,
    AppointmentCompose,
    Announcements,
    AnnouncementCompose,
    Hierarchy,
    DailyPlan,
    Conversations,
    Conversation,
    People,
    Team,
    RoomCompose,
    TeamCompose,
    Handbook,
    HandbookRecord,
    HandbookCompose,
    HandbookEditors,
    Executive,
    ExecutiveRecord,
    RoleChoice,
    RoleConfirm,
    WorkspaceChoice,
    StaffTasks,
    StaffTaskRecord,
}

impl Screen {
    fn all() -> [Screen; 40] {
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
            Screen::Stories,
            Screen::StoryCompose,
            Screen::TopicFollow,
            Screen::Appointments,
            Screen::AppointmentCompose,
            Screen::Announcements,
            Screen::AnnouncementCompose,
            Screen::Hierarchy,
            Screen::DailyPlan,
            Screen::Conversations,
            Screen::Conversation,
            Screen::People,
            Screen::Team,
            Screen::RoomCompose,
            Screen::TeamCompose,
            Screen::Handbook,
            Screen::HandbookRecord,
            Screen::HandbookCompose,
            Screen::HandbookEditors,
            Screen::Executive,
            Screen::ExecutiveRecord,
            Screen::RoleChoice,
            Screen::RoleConfirm,
            Screen::WorkspaceChoice,
            Screen::StaffTasks,
            Screen::StaffTaskRecord,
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
            Screen::Stories => "apps-stories",
            Screen::StoryCompose => "apps-story-compose",
            Screen::TopicFollow => "apps-topic-follow",
            Screen::Appointments => "apps-appointments",
            Screen::AppointmentCompose => "apps-appointment-compose",
            Screen::Announcements => "apps-announcements",
            Screen::AnnouncementCompose => "apps-announcement-compose",
            Screen::Hierarchy => "apps-hierarchy",
            Screen::DailyPlan => "apps-daily-plan",
            Screen::Conversations => "apps-conversations",
            Screen::Conversation => "apps-conversation",
            Screen::People => "apps-people",
            Screen::Team => "apps-team",
            Screen::RoomCompose => "apps-room-compose",
            Screen::TeamCompose => "apps-team-compose",
            Screen::Handbook => "apps-handbook",
            Screen::HandbookRecord => "apps-handbook-record",
            Screen::HandbookCompose => "apps-handbook-compose",
            Screen::HandbookEditors => "apps-handbook-editors",
            Screen::Executive => "apps-executive",
            Screen::ExecutiveRecord => "apps-executive-record",
            Screen::RoleChoice => "apps-role-choice",
            Screen::RoleConfirm => "apps-role-confirm",
            Screen::WorkspaceChoice => "apps-workspace-choice",
            Screen::StaffTasks => "apps-staff-tasks",
            Screen::StaffTaskRecord => "apps-staff-task-record",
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
            Screen::Stories => "Stories",
            Screen::StoryCompose => "New story",
            Screen::TopicFollow => "Topic follow",
            Screen::Appointments => "Appointments",
            Screen::AppointmentCompose => "New appointment",
            Screen::Announcements => "Announcements",
            Screen::AnnouncementCompose => "New announcement",
            Screen::Hierarchy => "Hierarchy",
            Screen::DailyPlan => "Daily plan",
            Screen::Conversations => "Conversations",
            Screen::Conversation => "Conversation",
            Screen::People => "People",
            Screen::Team => "Team",
            Screen::RoomCompose => "New room",
            Screen::TeamCompose => "New team",
            Screen::Handbook => "Handbook",
            Screen::HandbookRecord => "Handbook article",
            Screen::HandbookCompose => "New article",
            Screen::HandbookEditors => "Handbook editors",
            Screen::Executive => "Executive",
            Screen::ExecutiveRecord => "Executive report",
            Screen::RoleChoice => "Work role",
            Screen::RoleConfirm => "Confirm role",
            Screen::WorkspaceChoice => "Workspace",
            Screen::StaffTasks => "Staff tasks",
            Screen::StaffTaskRecord => "Staff task",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text != "."
        && text != ".."
        && text.chars().count() <= 100
        && !text.contains('/')
        && !text.contains('\\')
        && !text.contains('%')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Posts,
    Post(String),
    PostActions(String),
    PostComments(String),
    Notice(String),
    Conversation(String),
    Conversations,
    People,
    Team(String),
    Handbook(String),
    Executive(String, &'static str),
    Plan(String),
    StaffTasks(&'static str, String, bool),
    StaffTask(String),
    Notifications,
}

const EXECUTIVE_SECTION: &str = "overview";

fn executive_section(text: &str) -> Option<&'static str> {
    (text == EXECUTIVE_SECTION).then_some(EXECUTIVE_SECTION)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn authority_key(key: &str) -> String {
    let bytes = key.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let pair = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or_default();
            if let Ok(byte) = u8::from_str_radix(pair, 16) {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn authority_param_present(raw: &str) -> bool {
    let query = raw
        .split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default();
    let fragment = raw
        .split_once('#')
        .map(|(_, fragment)| fragment)
        .unwrap_or_default();
    [query, fragment].iter().any(|params| {
        params.split(['&', ';']).any(|pair| {
            let name = authority_key(pair.split('=').next().unwrap_or(pair));
            let name = name.trim().trim_start_matches('?');
            matches!(
                name.to_ascii_lowercase().as_str(),
                "company"
                    | "companyid"
                    | "company_id"
                    | "user"
                    | "userid"
                    | "user_id"
                    | "actor"
                    | "actorid"
                    | "actor_id"
                    | "role"
                    | "assignment"
                    | "assignmentid"
                    | "assignment_id"
                    | "principal"
                    | "principalid"
                    | "subject"
                    | "tenant"
                    | "tenantid"
            )
        })
    })
}

fn staff_pct_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = hex_value(*bytes.get(index + 1)?)?;
            let lo = hex_value(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn staff_task_secret_present(raw: &str) -> bool {
    fn secret_in(params: &str) -> bool {
        params
            .split(|ch| ch == '&' || ch == ';')
            .filter(|pair| !pair.is_empty())
            .any(|pair| {
                let key = pair.split('=').next().unwrap_or(pair);
                staff_pct_decode(&key.replace('+', " ")).is_some_and(|decoded| {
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

fn staff_task_entry(slug: &str, raw: &str) -> Entry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "projects-routines" {
        return Entry::Nav;
    }
    if slug.is_empty() || staff_pct_decode(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if authority_param_present(raw) {
        return Entry::Unavailable;
    }
    if parts.len() == 4
        || staff_pct_decode(parts[4]).as_deref() != Some("tasks")
        || parts.len() == 5
    {
        return Entry::Nav;
    }
    if parts.len() > 7 || !erpx_ui::valid_return_path(raw) || staff_task_secret_present(raw) {
        return Entry::Unavailable;
    }
    let Some(id) = staff_pct_decode(parts[5]) else {
        return Entry::Unavailable;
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
        || id
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Entry::Unavailable;
    }
    if parts.len() == 7 && staff_pct_decode(parts[6]).as_deref() != Some("overview") {
        return Entry::Unavailable;
    }
    let mut seen = false;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(key) = staff_pct_decode(raw_key) else {
                return Entry::Unavailable;
            };
            if key != "recordSection" && key != "section" {
                continue;
            }
            if seen {
                return Entry::Unavailable;
            }
            seen = true;
            let Some(value) = staff_pct_decode(raw_value) else {
                return Entry::Unavailable;
            };
            if value != "overview" && value != "record" {
                return Entry::Unavailable;
            }
        }
    }
    Entry::Link(Link::StaffTask(id))
}

fn staff_tasks_query(query: Option<&str>) -> Option<(&'static str, String, bool)> {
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
            let key = staff_pct_decode(&raw_key.replace('+', " "))?;
            let value = staff_pct_decode(&raw_value.replace('+', " "))?;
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

fn staff_tasks_entry(slug: &str, raw: &str) -> Entry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "staff-tasks" {
        return Entry::Nav;
    }
    if slug.is_empty() || staff_pct_decode(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if authority_param_present(raw)
        || staff_task_secret_present(raw)
        || !erpx_ui::valid_return_path(raw)
    {
        return Entry::Unavailable;
    }
    if parts.len() == 4 || (parts.len() == 5 && parts[4].is_empty()) {
        return match staff_tasks_query(query) {
            Some((queue, search, create)) => Entry::Link(Link::StaffTasks(queue, search, create)),
            None => Entry::Unavailable,
        };
    }
    Entry::Unavailable
}

fn executive_report_entry(slug: &str, raw: &str) -> Entry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6
        || parts[1] != "holdings"
        || parts[3] != "insights"
        || parts[4] != "executive"
        || parts[5] != "reports"
    {
        return Entry::Nav;
    }
    if slug.is_empty() || staff_pct_decode(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if authority_param_present(raw) {
        return Entry::Unavailable;
    }
    if parts.len() == 6 || (parts.len() == 7 && parts[6].is_empty()) {
        return Entry::Nav;
    }
    if parts.len() > 7 || !erpx_ui::valid_return_path(raw) || staff_task_secret_present(raw) {
        return Entry::Unavailable;
    }
    let Some(id) = staff_pct_decode(parts[6]) else {
        return Entry::Unavailable;
    };
    if id.is_empty()
        || id.trim() != id
        || id == "."
        || id == ".."
        || id.chars().count() > 180
        || id.contains('/')
        || id.contains('\\')
        || id.contains('%')
        || id
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Entry::Unavailable;
    }
    let mut seen = false;
    if let Some(query) = query {
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(key) = staff_pct_decode(raw_key) else {
                return Entry::Unavailable;
            };
            if key != "recordSection" && key != "section" {
                continue;
            }
            if seen {
                return Entry::Unavailable;
            }
            seen = true;
            let Some(value) = staff_pct_decode(raw_value) else {
                return Entry::Unavailable;
            };
            if value != EXECUTIVE_SECTION {
                return Entry::Unavailable;
            }
        }
    }
    Entry::Link(Link::Executive(id, EXECUTIVE_SECTION))
}

fn notifications_entry(slug: &str, raw: &str) -> Entry {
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
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(raw) || !erpx_ui::safe_nav_href(raw) {
        return Entry::Unavailable;
    }
    if authority_param_present(raw) {
        return Entry::Unavailable;
    }
    if parts[2].is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 5 && !(parts.len() == 6 && parts[5].is_empty()) {
        return Entry::Unavailable;
    }
    if let Some(query) = query {
        if !query.is_empty() {
            let mut seen = false;
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
                let Some(key) = staff_pct_decode(&raw_key.replace('+', " ")) else {
                    return Entry::Unavailable;
                };
                let Some(value) = staff_pct_decode(&raw_value.replace('+', " ")) else {
                    return Entry::Unavailable;
                };
                if key != "tab" || value != "updates" || seen {
                    return Entry::Unavailable;
                }
                seen = true;
            }
        }
    }
    Entry::Link(Link::Notifications)
}

fn threads_entry(slug: &str, raw: &str) -> Entry {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 5
        || parts[1] != "holdings"
        || parts[3] != "inbox"
        || !(parts[4] == "messages" || parts[4] == "teams")
    {
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(raw) || staff_task_secret_present(raw) {
        return Entry::Unavailable;
    }
    if authority_param_present(raw) {
        return Entry::Unavailable;
    }
    if parts[2].is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() != 5 && !(parts.len() == 6 && parts[5].is_empty()) {
        return Entry::Unavailable;
    }
    let mut room: Option<String> = None;
    let mut person = false;
    if let Some(query) = query {
        if !query.is_empty() {
            for pair in query.split('&') {
                if pair.is_empty() {
                    continue;
                }
                let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
                if raw_key.contains('%') {
                    return Entry::Unavailable;
                }
                let Some(key) = staff_pct_decode(&raw_key.replace('+', " ")) else {
                    return Entry::Unavailable;
                };
                let Some(value) = staff_pct_decode(&raw_value.replace('+', " ")) else {
                    return Entry::Unavailable;
                };
                match key.as_str() {
                    "room" => {
                        if room.is_some() {
                            return Entry::Unavailable;
                        }
                        let Some(id) = clean_id(&value) else {
                            return Entry::Unavailable;
                        };
                        room = Some(id);
                    }
                    "person" => {
                        if person || clean_id(&value).is_none() {
                            return Entry::Unavailable;
                        }
                        person = true;
                    }
                    _ => return Entry::Unavailable,
                }
            }
        }
    }
    match room {
        Some(id) => Entry::Link(Link::Conversation(id)),
        None if person => Entry::Link(Link::People),
        None => Entry::Link(Link::Conversations),
    }
}

fn project_scope_ok(raw: &str) -> bool {
    staff_pct_decode(raw).is_some_and(|value| {
        !value.is_empty()
            && value.len() <= 128
            && value
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
    })
}

fn project_scope_at(parts: &[&str]) -> Option<Result<usize, ()>> {
    let seg = |index: usize| parts.get(index).copied().unwrap_or("");
    if seg(3) == "branches" && seg(5) == "projects-routines" && project_scope_ok(seg(4)) {
        Some(Ok(5))
    } else if seg(3) == "departments" && seg(5) == "projects-routines" && project_scope_ok(seg(4)) {
        Some(Ok(5))
    } else if seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "projects-routines"
        && project_scope_ok(seg(4))
        && project_scope_ok(seg(6))
    {
        Some(Ok(7))
    } else if seg(3) == "branches"
        && seg(5) == "@record"
        && seg(6) == "projects-routines"
        && project_scope_ok(seg(4))
    {
        Some(Ok(6))
    } else if seg(3) == "departments"
        && seg(5) == "@record"
        && seg(6) == "projects-routines"
        && project_scope_ok(seg(4))
    {
        Some(Ok(6))
    } else if seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "@record"
        && seg(8) == "projects-routines"
        && project_scope_ok(seg(4))
        && project_scope_ok(seg(6))
    {
        Some(Ok(8))
    } else if (seg(3) == "branches" || seg(3) == "departments")
        && (seg(5) == "projects-routines" || seg(5) == "@record" || seg(5) == "departments")
    {
        Some(Err(()))
    } else {
        None
    }
}

fn project_wbs_denied(slug: &str, raw: &str, at: usize) -> bool {
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    let parts: Vec<&str> = path.split('/').collect();
    if slug.is_empty() || staff_pct_decode(parts[2]).as_deref() != Some(slug) {
        return true;
    }
    if authority_param_present(raw) {
        return true;
    }
    if staff_pct_decode(parts.get(at + 1).copied().unwrap_or_default()).as_deref()
        != Some("projects")
    {
        return false;
    }
    if let Some(id_raw) = parts.get(at + 2) {
        let Some(id) = staff_pct_decode(id_raw) else {
            return true;
        };
        if id.is_empty()
            || id.trim() != id
            || id == "."
            || id == ".."
            || id.chars().count() > 180
            || id.contains('/')
            || id.contains('\\')
            || id.contains('%')
            || id
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
        {
            return true;
        }
    }
    if let Some(segment_raw) = parts.get(at + 3) {
        if staff_pct_decode(segment_raw).as_deref() != Some("wbs") {
            return false;
        }
        if parts.len() > at + 4 {
            return true;
        }
        let Some(query) = query else {
            return false;
        };
        let mut seen_section = false;
        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(key) = staff_pct_decode(raw_key) else {
                return true;
            };
            if key == "view" {
                return true;
            }
            if key != "recordSection" {
                continue;
            }
            if seen_section {
                return true;
            }
            seen_section = true;
            let Some(value) = staff_pct_decode(raw_value) else {
                return true;
            };
            if value != "wbs" && value != "structure" {
                return true;
            }
        }
    }
    false
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let holding_parts: Vec<&str> = path.split('/').collect();
    if holding_parts.get(1) == Some(&"holdings") && holding_parts.get(3) == Some(&"posts") {
        if !erpx_ui::valid_return_path(&raw) || !erpx_ui::safe_nav_href(&raw) {
            return Entry::Unavailable;
        }
        if authority_param_present(&raw) {
            return Entry::Unavailable;
        }
        if holding_parts[2].is_empty() || holding_parts[2] != slug {
            return Entry::Unavailable;
        }
        if holding_parts.len() == 4 || (holding_parts.len() == 5 && holding_parts[4].is_empty()) {
            return Entry::Link(Link::Posts);
        }
        if holding_parts.len() != 5 {
            return Entry::Unavailable;
        }
        let id = holding_parts[4];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Post(id.to_owned()));
    }
    if holding_parts.get(1) == Some(&"holdings") && holding_parts.get(3) == Some(&"inbox") {
        let notifications = notifications_entry(slug, &raw);
        if notifications != Entry::Nav {
            return notifications;
        }
        let threads = threads_entry(slug, &raw);
        if threads != Entry::Nav {
            return threads;
        }
    }
    if holding_parts.get(1) == Some(&"holdings") && holding_parts.get(3) == Some(&"staff-tasks") {
        return staff_tasks_entry(slug, &raw);
    }
    if holding_parts.get(1) == Some(&"holdings")
        && holding_parts.get(3) == Some(&"projects-routines")
    {
        return staff_task_entry(slug, &raw);
    }
    if holding_parts.get(1) == Some(&"holdings") {
        match project_scope_at(&holding_parts) {
            Some(Ok(at)) => {
                if project_wbs_denied(slug, &raw, at) {
                    return Entry::Unavailable;
                }
                return Entry::Nav;
            }
            Some(Err(())) => return Entry::Unavailable,
            None => {}
        }
    }
    if holding_parts.get(1) == Some(&"holdings")
        && holding_parts.get(3) == Some(&"insights")
        && holding_parts.get(4) == Some(&"executive")
        && holding_parts.get(5) == Some(&"reports")
    {
        return executive_report_entry(slug, &raw);
    }
    if !path.starts_with("/apps/") {
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(&raw) || !erpx_ui::safe_nav_href(&raw) {
        return Entry::Unavailable;
    }
    if authority_param_present(&raw) {
        return Entry::Unavailable;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "apps" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "apps"
        && parts[2] == slug
        && parts[3] == "executive"
    {
        let id = parts[4];
        if id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return match executive_section(parts[5]) {
            Some(section) => Entry::Link(Link::Executive(id.to_owned(), section)),
            None => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "apps" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "post" => Entry::Link(Link::Post(id.to_owned())),
        "post-actions" => Entry::Link(Link::PostActions(id.to_owned())),
        "post-comments" => Entry::Link(Link::PostComments(id.to_owned())),
        "notice" => Entry::Link(Link::Notice(id.to_owned())),
        "conversation" => Entry::Link(Link::Conversation(id.to_owned())),
        "team" => Entry::Link(Link::Team(id.to_owned())),
        "handbook" => Entry::Link(Link::Handbook(id.to_owned())),
        "executive" => Entry::Link(Link::Executive(id.to_owned(), EXECUTIVE_SECTION)),
        "plan" if valid_plan_date(id) => Entry::Link(Link::Plan(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn link_screen(link: &Link) -> Screen {
    match link {
        Link::Posts => Screen::Posts,
        Link::Post(_) => Screen::Post,
        Link::PostActions(_) => Screen::PostActions,
        Link::PostComments(_) => Screen::PostComments,
        Link::Notice(_) => Screen::Notice,
        Link::Conversation(_) => Screen::Conversation,
        Link::Conversations => Screen::Conversations,
        Link::People => Screen::People,
        Link::Team(_) => Screen::Team,
        Link::Handbook(_) => Screen::HandbookRecord,
        Link::Executive(..) => Screen::ExecutiveRecord,
        Link::Plan(_) => Screen::DailyPlan,
        Link::StaffTasks(..) => Screen::StaffTasks,
        Link::Notifications => Screen::Notifications,
        Link::StaffTask(_) => Screen::StaffTaskRecord,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((link_screen(link), Some(link.clone()))),
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = slug;
        return_to()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_APPS_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_APPS_POST_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/post/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_POST_ACTIONS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/post-actions/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_POST_COMMENTS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/post-comments/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_NOTICE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/notice/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_CONVERSATION_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/conversation/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_APPS_THREAD_ROOM_ID")
        .and_then(|value| clean_id(&value))
        .filter(|id| !id.contains(['&', '=', '#', '?']))
    {
        return Some(format!("/holdings/{slug}/inbox/messages?room={id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_APPS_TEAM_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/team/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_HANDBOOK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/apps/{slug}/handbook/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_EXECUTIVE_ID").and_then(|value| clean_id(&value))
    {
        return match crate::select::setting("ERPX_APPS_EXECUTIVE_SECTION") {
            Some(raw) => executive_section(raw.trim())
                .map(|section| format!("/apps/{slug}/executive/{id}/{section}")),
            None => Some(format!("/apps/{slug}/executive/{id}")),
        };
    }
    if let Some(id) =
        crate::select::setting("ERPX_APPS_STAFF_TASK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/holdings/{slug}/projects-routines/tasks/{id}"));
    }
    crate::select::setting("ERPX_APPS_PLAN_DATE").and_then(|value| {
        let value = value.trim();
        valid_plan_date(value).then(|| format!("/apps/{slug}/plan/{value}"))
    })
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
                                if let Some(query) = clean_id(&text.read()) {
                                    opened.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        type: "button",
                        disabled: clean_id(&value).is_none(),
                        onclick: move |_| {
                            if let Some(query) = clean_id(&text.read()) {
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
fn StoriesView(port: Port, slug: String) -> Element {
    StoryList(port.0, slug)
}

#[component]
fn StoryComposeView(port: Port, slug: String) -> Element {
    StoryCompose(port.0, slug, "standalone")
}

#[component]
fn TopicFollowView(port: Port, slug: String) -> Element {
    TopicFollowForm(port.0, slug, "standalone")
}

#[component]
fn AppointmentsView(port: Port, slug: String) -> Element {
    Appointments(port.0, slug)
}

#[component]
fn AppointmentComposeView(port: Port, slug: String) -> Element {
    AppointmentCompose(port.0, slug, None, "standalone")
}

#[component]
fn AnnouncementsView(port: Port, slug: String) -> Element {
    Announcements(port.0, slug)
}

#[component]
fn AnnouncementComposeView(port: Port, slug: String) -> Element {
    AnnouncementCompose(port.0, slug, None, "standalone")
}

#[component]
fn HierarchyView(port: Port, slug: String) -> Element {
    HierarchyList(port.0, slug)
}

#[component]
fn DailyPlanView(port: Port, slug: String, date: String) -> Element {
    DailyPlan(port.0, slug, date)
}

#[component]
fn ConversationsView(port: Port, slug: String) -> Element {
    ConversationList(port.0, slug)
}

#[component]
fn ConversationView(port: Port, slug: String, id: String) -> Element {
    Conversation(port.0, slug, id)
}

#[component]
fn PeopleView(port: Port, slug: String) -> Element {
    PeopleList(port.0, slug)
}

#[component]
fn TeamView(port: Port, slug: String, id: String) -> Element {
    TeamScreen(port.0, slug, id)
}

#[component]
fn RoomComposeView(port: Port, slug: String) -> Element {
    RoomCompose(port.0, slug, "standalone")
}

#[component]
fn TeamComposeView(port: Port, slug: String) -> Element {
    TeamCompose(port.0, slug, "standalone")
}

#[component]
fn HandbookView(port: Port, slug: String) -> Element {
    HandbookList(port.0, slug)
}

#[component]
fn HandbookRecordView(port: Port, slug: String, id: String) -> Element {
    HandbookRecord(port.0, slug, id)
}

#[component]
fn HandbookComposeView(port: Port, slug: String) -> Element {
    HandbookCompose(port.0, slug, "standalone")
}

#[component]
fn HandbookEditorsView(port: Port, slug: String) -> Element {
    HandbookEditorList(port.0, slug)
}

#[component]
fn ExecutiveView(port: Port, slug: String) -> Element {
    ExecutiveList(port.0, slug)
}

#[component]
fn ExecutiveRecordView(port: Port, slug: String, id: String) -> Element {
    ExecutiveRecord(port.0, slug, id)
}

#[component]
fn StaffTasksView(
    port: Port,
    slug: String,
    queue: &'static str,
    initial_query: String,
    create_requested: bool,
) -> Element {
    StaffTaskList(port.0, slug, queue, initial_query, create_requested)
}

#[component]
fn StaffTaskRecordView(port: Port, slug: String, id: String) -> Element {
    StaffTaskRecord(port.0, slug, id)
}

fn role_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

fn preview_role_key(role: &PreviewRole) -> String {
    format!("{}\u{1f}{}", role.id, role.version)
}

fn role_scope_key(context: &erpx_client::Context) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        context.company(),
        context.assignment(),
        context.revision(),
        context.assignment_version(),
        context.branch().unwrap_or_default(),
        context.department().unwrap_or_default(),
        context.module().unwrap_or_default(),
        context.destination().unwrap_or_default(),
    )
}

fn pick_current(
    pick: &Option<RoleOption>,
    picked: &RoleOption,
    revision: i64,
    stamped: i64,
) -> bool {
    revision == stamped && pick.as_ref() == Some(picked)
}

fn live_done(
    done: &Option<(String, RoleOption, RoleWrap, String, String, String)>,
    company: &str,
    pick: Option<&RoleOption>,
    port: &RoleWrap,
    next: &str,
) -> Option<(String, String)> {
    let (done_company, done_pick, done_port, done_next, path, href) = done.as_ref()?;
    (done_company == company && pick == Some(done_pick) && done_port == port && done_next == next)
        .then(|| (path.clone(), href.clone()))
}

#[component]
fn RoleChoiceView(
    port: RoleWrap,
    company: String,
    mut epoch: Signal<u64>,
    mut notice: Signal<bool>,
    mut pick: Signal<Option<RoleOption>>,
    mut revision: Signal<i64>,
    mut screen: Signal<Screen>,
) -> Element {
    let first = port.0.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let changed = *notice.read();
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let stamp = match &got {
        Some(Ok(list)) => list.revision,
        _ => 0,
    };
    rsx! {
        div { class: "app-root",
            section { class: "app-card", aria_label: "Choose a work role",
                h2 { class: "app-h2", "Choose a work role" }
                p { class: "app-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "app-error", role: "alert", "{CHANGED}" }
                }
                match got {
                    None => rsx! { p { class: "app-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "app-error", role: "alert", "{error}" }
                        button {
                            class: "app-btn app-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "app-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(list)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_key(&company, &option)}", class: "app-scope-row",
                                strong { "{option.label}" }
                                if is_current(&list, &company, &option) {
                                    span { class: "app-muted", "Current role" }
                                }
                                button {
                                    class: "app-btn app-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        notice.set(false);
                                        screen.set(Screen::RoleConfirm);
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
fn RoleConfirmView(
    port: RoleWrap,
    company: String,
    next: String,
    mut pick: Signal<Option<RoleOption>>,
    revision: Signal<i64>,
    mut notice: Signal<bool>,
    mut epoch: Signal<u64>,
    mut screen: Signal<Screen>,
) -> Element {
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<(String, RoleOption, RoleWrap, String, String, String)>);
    let chosen = pick.read().clone();
    let done_now = live_done(
        &done.read().clone(),
        &company,
        chosen.as_ref(),
        &port,
        &next,
    );
    rsx! {
        div { class: "app-root",
            section { class: "app-card", aria_label: "Confirm role",
                h2 { class: "app-h2", "Confirm role" }
                match chosen.clone() {
                    None => rsx! {
                        p { class: "app-muted", "No role selected" }
                        button {
                            class: "app-btn app-btn-ghost",
                            type: "button",
                            onclick: move |_| screen.set(Screen::RoleChoice),
                            "Back"
                        }
                    },
                    Some(option) => rsx! {
                        strong { "{option.label}" }
                        p { class: "app-muted",
                            "Assignment {option.id} · version {option.version} · revision {revision.read()}"
                        }
                        if let Some((path, href)) = done_now.clone() {
                            p { class: "app-muted", "Role selected." }
                            div { class: "app-scope-row",
                                a { class: "app-btn", href: "{path}", "Open dashboard" }
                                if erpx_ui::safe_nav_href(&href) {
                                    a { class: "app-btn app-btn-ghost", href: "{href}", "Open role home" }
                                }
                            }
                        } else {
                            if !failure.read().is_empty() {
                                p { class: "app-error", role: "alert", "{failure.read().clone()}" }
                            }
                            div { class: "app-scope-row",
                                button {
                                    class: "app-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        let picked = match pick.read().clone() {
                                            Some(picked) => picked,
                                            None => return,
                                        };
                                        failure.set(String::new());
                                        let stamped = *revision.read();
                                        match select_and_store_validated(&*port.0, &company, &picked) {
                                            Ok(selected) => {
                                                if !pick_current(
                                                    &pick.read().clone(),
                                                    &picked,
                                                    *revision.read(),
                                                    stamped,
                                                ) {
                                                    return;
                                                }
                                                let path = landing_path(&company, &next, &selected.href);
                                                #[cfg(not(target_arch = "wasm32"))]
                                                {
                                                    let _ = &path;
                                                    if pick.read().as_ref() == Some(&picked)
                                                        && *revision.read() == stamped
                                                    {
                                                        match port.0.list() {
                                                            Ok(fresh)
                                                                if is_current(
                                                                    &fresh,
                                                                    &company,
                                                                    &picked,
                                                                ) =>
                                                            {
                                                                let next_epoch = epoch
                                                                    .read()
                                                                    .wrapping_add(1);
                                                                epoch.set(next_epoch);
                                                                pick.set(None);
                                                                screen.set(Screen::Home);
                                                            }
                                                            _ => failure.set(FAIL.to_owned()),
                                                        }
                                                    }
                                                }
                                                #[cfg(target_arch = "wasm32")]
                                                {
                                                    go(&path);
                                                    done.set(Some((
                                                        company.clone(),
                                                        picked.clone(),
                                                        port.clone(),
                                                        next.clone(),
                                                        path,
                                                        selected.href,
                                                    )));
                                                }
                                            },
                                            Err(RoleError::Conflict(_)) => {
                                                if !pick_current(
                                                    &pick.read().clone(),
                                                    &picked,
                                                    *revision.read(),
                                                    stamped,
                                                ) {
                                                    return;
                                                }
                                                notice.set(true);
                                                let next = epoch.read().wrapping_add(1);
                                                epoch.set(next);
                                                pick.set(None);
                                                screen.set(Screen::RoleChoice);
                                            },
                                            Err(_) => {
                                                if pick_current(
                                                    &pick.read().clone(),
                                                    &picked,
                                                    *revision.read(),
                                                    stamped,
                                                ) {
                                                    failure.set(FAIL.to_owned());
                                                }
                                            },
                                        }
                                    },
                                    "Use this role"
                                }
                                button {
                                    class: "app-btn app-btn-ghost",
                                    type: "button",
                                    onclick: move |_| screen.set(Screen::RoleChoice),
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
fn WorkspaceChoiceRow(
    choice: crate::workspace_choice::WorkspaceChoice,
    port: ChoiceWrap,
    slug: String,
    mut shown: Signal<Option<(String, Result<crate::workspace_choice::Preview, String>)>>,
) -> Element {
    let mut failure = use_signal(String::new);
    let preview_key = choice.key.clone();
    let ui_key = choice_ui_key(&choice);
    let click_key = ui_key.clone();
    let preview_port = port.0.clone();
    let open_port = port.0.clone();
    let opener = choice.clone();
    let row_slug = slug.clone();
    let branch = choice.branch.clone();
    let mine = shown.read().as_ref().is_some_and(|(key, _)| key == &ui_key);
    let preview_now = shown.read().clone();
    rsx! {
        div { key: "{ui_key}", class: "app-scope-row",
            strong { "{choice.label}" }
            span { class: "app-muted", "{choice.holding} · {choice.company} · {choice.workspace}" }
            if let Some(branch) = &branch {
                span { class: "app-muted", "{branch}" }
            }
            span { class: "app-muted", "{choice.product}" }
            button {
                class: "app-btn app-btn-ghost",
                type: "button",
                aria_label: "Preview {choice.label}",
                onclick: move |_| {
                    let key = preview_key.clone();
                    let shown_key = click_key.clone();
                    match preview_port.preview(&key) {
                        Ok(preview) => shown.set(Some((shown_key, Ok(preview)))),
                        Err(error) => shown.set(Some((shown_key, Err(error.to_string())))),
                    }
                },
                "Preview"
            }
            button {
                class: "app-btn",
                type: "button",
                aria_label: "Open {choice.label}",
                onclick: move |_| {
                    failure.set(String::new());
                    let fresh = match open_port.list() {
                        Ok(fresh) => fresh,
                        Err(error) => {
                            failure.set(error.to_string());
                            return;
                        }
                    };
                    let Some((product, company_id)) =
                        native_target(&fresh, &opener, &row_slug)
                    else {
                        failure.set(
                            "This workspace is no longer available. Check again.".to_owned(),
                        );
                        return;
                    };
                    #[cfg(target_arch = "wasm32")]
                    {
                        let _ = (product, company_id);
                        let picked = fresh_choice(&fresh, &opener);
                        if picked.is_none_or(|picked| !go_to(picked)) {
                            failure.set(
                                "This workspace could not be opened. Try again.".to_owned(),
                            );
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        match crate::switch_product(product, Some(company_id)) {
                            Ok(true) => {}
                            Ok(false) => failure.set(
                                "This workspace could not be opened here. Try again.".to_owned(),
                            ),
                            Err(error) => failure.set(error),
                        }
                    }
                },
                "Open"
            }
            if !failure.read().is_empty() {
                p { class: "app-error", role: "alert", "{failure.read().clone()}" }
            }
        }
        if mine {
            div { key: "preview-{ui_key}", class: "app-card",
                match preview_now {
                    Some((_, Ok(preview))) => rsx! {
                        p { class: "app-muted", "Preview only — nothing is selected." }
                        for role in preview.roles.clone() {
                            div { key: "{preview_role_key(&role)}", class: "app-scope-row",
                                strong { "{role.label}" }
                                if role.selected {
                                    span { class: "app-muted", "Current role" }
                                }
                                span { class: "app-muted", "version {role.version}" }
                            }
                        }
                    },
                    Some((_, Err(message))) => rsx! {
                        p { class: "app-error", role: "alert", "{message}" }
                    },
                    _ => rsx! {},
                }
            }
        }
    }
}

#[component]
fn WorkspaceChoiceView(
    port: ChoiceWrap,
    slug: String,
    mut epoch: Signal<u64>,
    open: bool,
    scope: Option<erpx_ui::NavScope>,
    grant: erpx_ui::NavGrant,
    now_ms: i64,
) -> Element {
    let first = port.0.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let shown = use_signal(|| None::<(String, Result<crate::workspace_choice::Preview, String>)>);
    let mut direct_done = use_signal(|| None::<String>);
    let effect_scope = scope.clone();
    let effect_grant = grant.clone();
    let effect_slug = slug.clone();
    let direct_port = port.0.clone();
    use_effect(move || {
        let Some(inner_scope) = &effect_scope else {
            return;
        };
        let ctx_key = choice_context_key(&effect_slug, inner_scope);
        if direct_done.read().as_ref() == Some(&ctx_key) {
            return;
        }
        let choices = match &*list.read() {
            Some(Ok(choices)) => choices.clone(),
            _ => return,
        };
        let Some(opener) =
            direct_choice_for(choices.as_slice(), open, inner_scope, &effect_grant, now_ms)
        else {
            return;
        };
        let Ok(fresh) = direct_port.list() else {
            return;
        };
        let Some((product, company_id)) = native_target(&fresh, &opener, &effect_slug) else {
            return;
        };
        let mut launched = false;
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (product, company_id);
            if let Some(picked) = fresh_choice(&fresh, &opener) {
                launched = go_to(picked);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            launched = matches!(crate::switch_product(product, Some(company_id)), Ok(true));
        }
        if launched {
            direct_done.set(Some(ctx_key));
        }
    });
    let got = list.read().clone();
    let shown_choices = match (&got, &scope) {
        (Some(Ok(choices)), Some(inner_scope)) => {
            visible_choices(choices, inner_scope, &grant, now_ms)
        }
        (Some(Ok(choices)), None) => recovery_choices(choices),
        _ => Vec::new(),
    };
    let shown_rows: Vec<(String, crate::workspace_choice::WorkspaceChoice)> = shown_choices
        .iter()
        .map(|choice| (choice_ui_key(choice), choice.clone()))
        .collect();
    rsx! {
        div { class: "app-root",
            section { class: "app-card", aria_label: "Choose a workspace",
                h2 { class: "app-h2", "Choose a workspace" }
                p { class: "app-muted", "Choose a workspace to open. Previewing a workspace selects nothing." }
                match got {
                    None => rsx! { p { class: "app-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "app-error", role: "alert", "{error}" }
                        button {
                            class: "app-btn app-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(choices)) if choices.is_empty() => rsx! {
                        p { class: "app-muted", role: "alert", "{EMPTY}" }
                    },
                    Some(Ok(_)) if shown_choices.is_empty() => rsx! {
                        p { class: "app-muted", role: "alert", "No workspace is currently available for this account." }
                    },
                    Some(Ok(_)) => rsx! {
                        for (ui_key, choice) in shown_rows {
                            WorkspaceChoiceRow { key: "{ui_key}", choice: choice, port: port.clone(), slug: slug.clone(), shown: shown }
                        }
                    },
                }
            }
        }
    }
}

fn live_nav(
    work: Option<&erpx_client::WorkContext>,
    context: &erpx_client::Context,
    now_ms: i64,
) -> (Option<erpx_ui::NavScope>, erpx_ui::NavGrant) {
    live_nav_proven(work, context, false, now_ms)
}

fn live_nav_proven(
    work: Option<&erpx_client::WorkContext>,
    context: &erpx_client::Context,
    branch_proven: bool,
    now_ms: i64,
) -> (Option<erpx_ui::NavScope>, erpx_ui::NavGrant) {
    let Some(work) = work.filter(|work| {
        work.valid()
            && work.company_id() == Some(context.company())
            && (work.branch_slug() == context.branch()
                || (branch_proven && work.branch_slug().is_none() && context.branch().is_some()))
    }) else {
        return (None, erpx_ui::NavGrant::dead());
    };
    let grant = erpx_ui::NavGrant::from_work(work, now_ms).unwrap_or_else(erpx_ui::NavGrant::dead);
    let role = work
        .role()
        .map(str::to_owned)
        .unwrap_or_else(|| context.assignment().to_owned());
    let scope = live_scope(
        work.user_id(),
        context.company(),
        context.branch(),
        Some(&role),
    );
    (scope, grant)
}

fn printable_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.bytes().all(|byte| (b' '..=b'~').contains(&byte))
}

fn clean_text(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= 128
        && !value.chars().any(char::is_control)
}

fn core_screens(
    scope: &erpx_ui::NavScope,
    grant: &erpx_ui::NavGrant,
    core: &[erpx_ui::NavItem],
    now_ms: i64,
) -> Vec<Screen> {
    match erpx_ui::NavState::new(scope.clone(), core.to_vec(), grant.clone(), None, now_ms) {
        Ok(state) => Screen::all()
            .iter()
            .copied()
            .filter(|tab| state.is_visible(tab.key(), now_ms))
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn shown_screens(
    scope: &Option<erpx_ui::NavScope>,
    grant: &erpx_ui::NavGrant,
    slug: &str,
    now_ms: i64,
    supplementary: Vec<erpx_ui::SupplementaryEntry>,
) -> (Vec<Screen>, Vec<erpx_ui::NavItem>) {
    let remedy = vec![Screen::Home, Screen::RoleChoice, Screen::WorkspaceChoice];
    if !grant.is_live(now_ms) {
        return (remedy, Vec::new());
    }
    let Some(scope) = scope else {
        return (remedy, Vec::new());
    };
    let core: Vec<erpx_ui::NavItem> = Screen::all()
        .iter()
        .map(|tab| {
            erpx_ui::NavItem::new(
                tab.key(),
                tab.label(),
                format!("/apps/{slug}/{}", tab.key()),
            )
        })
        .collect();
    let mut seen_ids: BTreeSet<String> = core.iter().map(|item| item.id().to_owned()).collect();
    let mut seen_hrefs: BTreeSet<String> = core.iter().map(|item| item.href().to_owned()).collect();
    let mut kept: Vec<erpx_ui::SupplementaryEntry> = Vec::new();
    for entry in supplementary {
        if !entry.approved()
            || entry.expires_at().is_some_and(|expires| expires <= now_ms)
            || !clean_text(entry.id())
            || !clean_text(entry.label())
            || entry
                .permission()
                .is_some_and(|permission| !printable_ok(permission, 256))
            || entry.roles().iter().any(|role| !printable_ok(role, 256))
            || !erpx_ui::safe_nav_href(entry.href())
            || authority_param_present(entry.href())
            || seen_ids.len() >= erpx_ui::MAX_NAV_ITEMS
            || seen_ids.contains(entry.id())
            || seen_hrefs.contains(entry.href())
        {
            continue;
        }
        seen_ids.insert(entry.id().to_owned());
        seen_hrefs.insert(entry.href().to_owned());
        kept.push(entry);
    }
    let merged = erpx_ui::supplementary_items(&core, kept, scope, grant, now_ms)
        .unwrap_or_else(|_| core.clone());
    match erpx_ui::NavState::new(scope.clone(), merged.clone(), grant.clone(), None, now_ms) {
        Ok(state) => {
            let screens = Screen::all()
                .iter()
                .copied()
                .filter(|tab| state.is_visible(tab.key(), now_ms))
                .collect();
            let extra = merged
                .iter()
                .filter(|item| {
                    !core
                        .iter()
                        .any(|tab| tab.id() == item.id() || tab.href() == item.href())
                        && state.is_visible(item.id(), now_ms)
                })
                .cloned()
                .collect();
            (screens, extra)
        }
        Err(_) => (core_screens(scope, grant, &core, now_ms), Vec::new()),
    }
}

fn supplementary_entries(
    slug: &str,
    pages: &[erpx_apps_product_ui::port::PublishedWorkspacePage],
) -> Vec<erpx_ui::SupplementaryEntry> {
    let core_ids: BTreeSet<&str> = Screen::all().iter().map(|tab| tab.key()).collect();
    let core_hrefs: BTreeSet<String> = Screen::all()
        .iter()
        .map(|tab| format!("/apps/{slug}/{}", tab.key()))
        .collect();
    let mut entries = Vec::new();
    let mut ids: BTreeSet<String> = BTreeSet::new();
    let mut hrefs: BTreeSet<String> = BTreeSet::new();
    for page in pages {
        if !page.approved {
            continue;
        }
        let id = format!("{}:{}", page.menu_id, page.id);
        let route = page.route.trim_start_matches('/');
        if route.is_empty() {
            continue;
        }
        let href = format!("/holdings/{slug}/{route}");
        let entry = entry_for(slug, Some(href.clone()));
        if id.trim() != id
            || id.chars().count() > 128
            || id.chars().any(char::is_control)
            || page.title.trim() != page.title.as_str()
            || page.title.trim().is_empty()
            || page.title.chars().count() > 128
            || page.title.chars().any(char::is_control)
            || !erpx_ui::safe_nav_href(&href)
            || authority_param_present(&href)
            || core_ids.contains(id.as_str())
            || core_hrefs.contains(&href)
            || !matches!(
                entry,
                Entry::Nav | Entry::Link(Link::StaffTask(_)) | Entry::Link(Link::StaffTasks(..))
            )
            || ids.contains(id.as_str())
            || hrefs.contains(&href)
        {
            continue;
        }
        ids.insert(id.clone());
        hrefs.insert(href.clone());
        entries.push(erpx_ui::SupplementaryEntry::new(
            id,
            page.title.clone(),
            href,
            page.approved,
            None,
        ));
    }
    entries
}

fn extra_still_shown(
    item: &erpx_ui::NavItem,
    scope: &Option<erpx_ui::NavScope>,
    grant: &erpx_ui::NavGrant,
    slug: &str,
    pages: &[erpx_apps_product_ui::port::PublishedWorkspacePage],
    now_ms: i64,
) -> bool {
    let entries = supplementary_entries(slug, pages);
    let (_, extra) = shown_screens(scope, grant, slug, now_ms, entries);
    extra
        .iter()
        .any(|shown| shown.id() == item.id() && shown.href() == item.href())
}

fn return_to() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        Some(format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        ))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    index += 3;
                }
                _ => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value));
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    query_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (query_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value.split('#').next().unwrap_or_default().split_once('?') {
        Some((_, query)) => query,
        None => return false,
    };
    query.split('&').any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let decoded = pct_decode(value);
        let decoded_path = decoded.split(['?', '#']).next().unwrap_or_default();
        decoded_path != "/login"
            && !matches!(
                decoded_path.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
    }
}

fn sign_in_required() -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let raw = return_to();
    let next = login_next(raw.as_deref()).filter(|value| !has_credential_param(value));
    let expired = login_expired(raw.as_deref());
    match front {
        Some(port) => rsx! {
            div { class: "app-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(next);
            rsx! {
                div { class: "app-root",
                    section { class: "app-card", aria_label: "Apps sign in required",
                        h2 { class: "app-h2", "Sign in required" }
                        p { class: "app-muted", "Sign in and choose a company workspace to open Apps." }
                        a { class: "app-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
        }
    }
}

#[component]
fn NoCompanyRecovery(port: ChoiceWrap, slug: String) -> Element {
    let mut epoch = use_signal(|| 0u64);
    let shown = use_signal(|| None::<(String, Result<crate::workspace_choice::Preview, String>)>);
    let first = port.0.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    match &got {
        Some(Err(ChoiceError::Unauthenticated(_))) => sign_in_required(),
        Some(Err(error)) => {
            let message = error.to_string();
            rsx! {
                div { class: "app-root",
                    section { class: "app-card", aria_label: "Choose a workspace",
                        p { class: "app-error", role: "alert", "{message}" }
                        button {
                            class: "app-btn app-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = epoch.read().wrapping_add(1);
                                epoch.set(next);
                            },
                            "Check again"
                        }
                    }
                }
            }
        }
        Some(Ok(choices)) => {
            let rows: Vec<(String, crate::workspace_choice::WorkspaceChoice)> =
                recovery_choices(choices)
                    .iter()
                    .map(|choice| (choice_ui_key(choice), choice.clone()))
                    .collect();
            if rows.is_empty() {
                rsx! {
                    div { class: "app-root",
                        section { class: "app-card", aria_label: "Choose a workspace",
                            p { class: "app-muted", role: "alert", "{EMPTY}" }
                        }
                    }
                }
            } else {
                rsx! {
                    div { class: "app-root",
                        section { class: "app-card", aria_label: "Choose a workspace",
                            h2 { class: "app-h2", "Choose a workspace" }
                            p { class: "app-muted", "Choose a workspace to open. Previewing a workspace selects nothing." }
                            for (ui_key, choice) in rows {
                                WorkspaceChoiceRow { key: "{ui_key}", choice: choice, port: port.clone(), slug: slug.clone(), shown: shown }
                            }
                        }
                    }
                }
            }
        }
        None => rsx! {
            div { class: "app-root",
                section { class: "app-card", aria_label: "Choose a workspace",
                    p { class: "app-muted", "Loading…" }
                }
            }
        },
    }
}

type PortsMemo = (
    Option<PortScope>,
    Option<Arc<dyn AppsPort>>,
    Option<Arc<dyn RolePort>>,
    Option<Arc<dyn ChoicePort>>,
    Option<PortScope>,
);

fn ports_memo_initial(_scope: PortScope) -> PortsMemo {
    (None, None, None, None, None)
}

fn ports_memo_needs_rebuild(memo: &PortsMemo, scope: &PortScope) -> bool {
    memo.0.as_ref() != Some(scope) || memo.4.as_ref() != Some(scope)
}

#[component]
pub fn AppsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("APPS");
    let fallback = crate::select::context("APPS");
    let (held_context, _bound_user, denied) = crate::select::use_bound_context(&stand);
    let work_memo = use_signal({
        let base = stand.base.clone();
        let slug = stand.slug.clone();
        let headers = stand.headers.clone();
        move || crate::select::live_window_context(&base, &slug, &headers).1
    });
    let work = if denied || held_context.is_none() {
        None
    } else {
        work_memo.read().clone()
    };
    let held_user = work
        .as_ref()
        .and_then(|work| work.user_id().map(str::to_owned));
    let canonical = held_context.clone();
    let fallback = if work.is_some() { fallback } else { None };
    let held_context = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let scope = port_scope(
        &stand.base,
        &stand.slug,
        &stand.headers,
        held_context.as_ref(),
        held_user.as_deref(),
    );
    let mut ports_memo = use_signal({
        let scope = scope.clone();
        move || ports_memo_initial(scope)
    });
    let memo_now = ports_memo.read().clone();
    if ports_memo_needs_rebuild(&memo_now, &scope) {
        let choice: Arc<dyn ChoicePort> = Arc::new(HttpChoicePort::new(
            scope.base.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        ));
        let built = match &scope.context {
            Some(context) => {
                let role: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
                    scope.base.clone(),
                    scope.slug.clone(),
                    scope.headers.clone(),
                    context.company().to_owned(),
                    erpx_ui::live_transport(),
                ));
                let mut http = HttpAppsPort::new(
                    scope.base.clone(),
                    scope.slug.clone(),
                    scope.headers.clone(),
                    erpx_ui::live_transport(),
                )
                .with_context(context.clone())
                .with_upload_transport(apps_bytes(scope.base.clone()));
                if let Some(user_id) = scope.user.clone() {
                    http = http.with_context_user(user_id);
                }
                let apps: Arc<dyn AppsPort> = Arc::new(http);
                (Some(apps), Some(role), Some(choice))
            }
            None => (None, None, Some(choice)),
        };
        ports_memo.set((
            Some(scope.clone()),
            built.0,
            built.1,
            built.2,
            Some(scope.clone()),
        ));
    }
    let (_, memo_apps, memo_role, memo_choice, _) = ports_memo.read().clone();
    let raw = return_to();
    let opened = gate(held_context);
    if login_path(raw.as_deref()) {
        return sign_in_required();
    }
    let Gate::Open(context) = opened else {
        return match memo_choice.clone() {
            Some(choice) => rsx! {
                NoCompanyRecovery { port: ChoiceWrap(choice), slug: stand.slug.clone() }
            },
            None => sign_in_required(),
        };
    };
    let role_company = context.company().to_owned();
    let role_scope = role_scope_key(&context);
    let chrome_branch = context.branch().map(str::to_owned);
    let chrome_department = context.department().map(str::to_owned);
    let role_next = return_to()
        .filter(|next| !authority_param_present(next) && !has_credential_param(next))
        .unwrap_or_else(|| "/".to_owned());
    let (Some(port), Some(role_port), Some(choice_port)) =
        (memo_apps.clone(), memo_role.clone(), memo_choice.clone())
    else {
        return sign_in_required();
    };
    let choice_open = crate::select::launcher_open();
    let now_ms = erpx_client::now_ms().unwrap_or(i64::MAX);
    let (nav_context, branch_proven) = match &canonical {
        Some(canonical) if canonical.branch().is_some() => (canonical, true),
        _ => (&context, false),
    };
    let (nav_scope, nav_grant) = live_nav_proven(work.as_ref(), nav_context, branch_proven, now_ms);
    let nav_live = nav_grant.is_live(now_ms);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let entry = if matches!(entry, Entry::Link(_)) && !nav_live {
        Entry::Unavailable
    } else {
        entry
    };
    let slug = stand.slug;
    let choice_context = match &nav_scope {
        Some(inner) => choice_context_key(&slug, inner),
        None => "none".to_owned(),
    };
    let linked_screen = match &entry {
        Entry::Link(Link::Posts) => Screen::Posts,
        Entry::Link(Link::Post(_)) => Screen::Post,
        Entry::Link(Link::PostActions(_)) => Screen::PostActions,
        Entry::Link(Link::PostComments(_)) => Screen::PostComments,
        Entry::Link(Link::Notice(_)) => Screen::Notice,
        Entry::Link(Link::Conversation(_)) => Screen::Conversation,
        Entry::Link(Link::Conversations) => Screen::Conversations,
        Entry::Link(Link::People) => Screen::People,
        Entry::Link(Link::Team(_)) => Screen::Team,
        Entry::Link(Link::Handbook(_)) => Screen::HandbookRecord,
        Entry::Link(Link::Executive(..)) => Screen::ExecutiveRecord,
        Entry::Link(Link::Plan(_)) => Screen::DailyPlan,
        Entry::Link(Link::StaffTasks(..)) => Screen::StaffTasks,
        Entry::Link(Link::Notifications) => Screen::Notifications,
        Entry::Link(Link::StaffTask(_)) => Screen::StaffTaskRecord,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_post = match &entry {
        Entry::Link(Link::Post(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_actions = match &entry {
        Entry::Link(Link::PostActions(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_comments = match &entry {
        Entry::Link(Link::PostComments(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_notice = match &entry {
        Entry::Link(Link::Notice(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_room = match &entry {
        Entry::Link(Link::Conversation(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_team = match &entry {
        Entry::Link(Link::Team(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_plan = match &entry {
        Entry::Link(Link::Plan(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_handbook = match &entry {
        Entry::Link(Link::Handbook(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_executive = match &entry {
        Entry::Link(Link::Executive(id, section)) => Some((id.clone(), *section)),
        _ => None,
    };
    let linked_staff_task = match &entry {
        Entry::Link(Link::StaffTask(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_staff_tasks = match &entry {
        Entry::Link(Link::StaffTasks(queue, search, create)) => {
            Some((*queue, search.clone(), *create))
        }
        _ => None,
    };
    let start_screen = match &entry {
        Entry::Link(_) => linked_screen,
        _ if choice_open => Screen::WorkspaceChoice,
        _ => linked_screen,
    };
    let mut screen = use_signal(|| start_screen);
    let mut post_text = use_signal(|| linked_post.clone().unwrap_or_default());
    let mut post_id = use_signal(|| linked_post.clone());
    let mut actions_text = use_signal(|| linked_actions.clone().unwrap_or_default());
    let mut actions_id = use_signal(|| linked_actions.clone());
    let mut comments_text = use_signal(|| linked_comments.clone().unwrap_or_default());
    let mut comments_id = use_signal(|| linked_comments.clone());
    let mut notice_text = use_signal(|| linked_notice.clone().unwrap_or_default());
    let mut notice_id = use_signal(|| linked_notice.clone());
    let mut room_text = use_signal(|| linked_room.clone().unwrap_or_default());
    let mut room_id = use_signal(|| linked_room.clone());
    let mut team_text = use_signal(|| linked_team.clone().unwrap_or_default());
    let mut team_id = use_signal(|| linked_team.clone());
    let mut plan_text = use_signal(|| linked_plan.clone().unwrap_or_default());
    let mut plan_date = use_signal(|| linked_plan.clone());
    let mut handbook_text = use_signal(|| linked_handbook.clone().unwrap_or_default());
    let mut handbook_id = use_signal(|| linked_handbook.clone());
    let mut executive_text = use_signal(|| {
        linked_executive
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut executive_id = use_signal(|| linked_executive.clone().map(|(id, _)| id));
    let mut executive_open_section =
        use_signal(|| linked_executive.clone().map(|(_, section)| section));
    let mut staff_task_text = use_signal(|| linked_staff_task.clone().unwrap_or_default());
    let mut staff_task_id = use_signal(|| linked_staff_task.clone());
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
    let role_pick = use_signal(|| None::<RoleOption>);
    let role_revision = use_signal(|| 0i64);
    let role_epoch = use_signal(|| 0u64);
    let role_notice = use_signal(|| false);
    let mut seen_role_scope = use_signal(|| role_scope.clone());
    let mut clear_pick = role_pick;
    let mut clear_revision = role_revision;
    let mut clear_notice = role_notice;
    let mut bump_epoch = role_epoch;
    let effect_scope = role_scope.clone();
    let mut role_scope_effect = use_effect(move || {
        if *seen_role_scope.read() != effect_scope {
            seen_role_scope.set(effect_scope.clone());
            clear_pick.set(None);
            clear_revision.set(0);
            clear_notice.set(false);
            let next = bump_epoch.read().wrapping_add(1);
            bump_epoch.set(next);
        }
    });
    if seen_role_scope.read().clone() != role_scope {
        role_scope_effect.mark_dirty();
    }
    let choice_epoch = use_signal(|| 0u64);
    let mut seen_work_epoch = use_signal(|| *role_epoch.read());
    let mut refresh_work = work_memo;
    let mut bump_choice = choice_epoch;
    let mut seen_work = seen_work_epoch;
    let work_base = stand.base.clone();
    let work_slug = slug.clone();
    let work_headers = stand.headers.clone();
    let work_stamp = *role_epoch.read();
    let mut work_effect = use_effect(move || {
        if *seen_work.read() != work_stamp {
            seen_work.set(work_stamp);
            refresh_work
                .set(crate::select::live_window_context(&work_base, &work_slug, &work_headers).1);
            let next = bump_choice.read().wrapping_add(1);
            bump_choice.set(next);
        }
    });
    if *seen_work_epoch.read() != *role_epoch.read() {
        work_effect.mark_dirty();
    }
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    let mut nav_effect = use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Post(id)) => {
                        post_text.set(id.clone());
                        post_id.set(Some(id));
                    }
                    Some(Link::PostActions(id)) => {
                        actions_text.set(id.clone());
                        actions_id.set(Some(id));
                    }
                    Some(Link::PostComments(id)) => {
                        comments_text.set(id.clone());
                        comments_id.set(Some(id));
                    }
                    Some(Link::Notice(id)) => {
                        notice_text.set(id.clone());
                        notice_id.set(Some(id));
                    }
                    Some(Link::Conversation(id)) => {
                        room_text.set(id.clone());
                        room_id.set(Some(id));
                    }
                    Some(Link::Team(id)) => {
                        team_text.set(id.clone());
                        team_id.set(Some(id));
                    }
                    Some(Link::Handbook(id)) => {
                        handbook_text.set(id.clone());
                        handbook_id.set(Some(id));
                    }
                    Some(Link::Executive(id, section)) => {
                        executive_text.set(id.clone());
                        executive_id.set(Some(id));
                        executive_open_section.set(Some(section));
                    }
                    Some(Link::Plan(id)) => {
                        plan_text.set(id.clone());
                        plan_date.set(Some(id));
                    }
                    Some(Link::StaffTask(id)) => {
                        staff_task_text.set(id.clone());
                        staff_task_id.set(Some(id));
                    }
                    Some(Link::Posts) => {}
                    Some(Link::Conversations) => {}
                    Some(Link::People) => {}
                    Some(Link::Notifications) => {}
                    Some(Link::StaffTasks(queue, search, create)) => {
                        staff_queue.set(queue);
                        staff_search.set(search);
                        staff_create.set(create);
                    }
                    None => {}
                }
            }
        }
    });
    if seen_entry.read().clone() != entry {
        nav_effect.mark_dirty();
    }
    let pages_key = (Some(scope.clone()), nav_scope.clone(), nav_grant.clone());
    let mut pages_seen = use_signal({
        let key = pages_key.clone();
        move || key
    });
    let mut pages_epoch = use_signal(|| 0u64);
    let mut pages_now = use_signal({
        let key = pages_key.clone();
        move || {
            (
                key,
                Vec::<erpx_apps_product_ui::port::PublishedWorkspacePage>::new(),
            )
        }
    });
    if pages_seen.read().clone() != pages_key {
        pages_seen.set(pages_key.clone());
        let next = pages_epoch.read().wrapping_add(1);
        pages_epoch.set(next);
    }
    let pages_port = port.clone();
    let pages_live = nav_live && nav_scope.is_some();
    let pages_stamp = pages_key.clone();
    let published_pages = use_resource(move || {
        let p = pages_port.clone();
        let live = pages_live;
        let stamp = pages_stamp.clone();
        let _seen_ports = ports_memo.read().clone();
        let _seen_epoch = pages_epoch.read();
        async move {
            let mut pages = Vec::new();
            if !live {
                return (stamp, pages);
            }
            let mut cursor: Option<String> = None;
            for _ in 0..10 {
                let page = match p.list_published_menus(cursor.as_deref()).await {
                    Ok(page) => page,
                    Err(_) => break,
                };
                for menu in &page.items {
                    if let Ok(menu_pages) = p.published_workspace_pages(&menu.id).await {
                        pages.extend(menu_pages);
                    }
                }
                match page.next_cursor {
                    Some(next) => cursor = Some(next),
                    None => break,
                }
            }
            (stamp, pages)
        }
    });
    let fetched_pages: Vec<erpx_apps_product_ui::port::PublishedWorkspacePage> =
        match published_pages.read().clone() {
            Some((stamp, pages)) if stamp == pages_key => pages,
            _ => Vec::new(),
        };
    let current_pages_now = (pages_key.clone(), fetched_pages.clone());
    if pages_now.read().clone() != current_pages_now {
        pages_now.set(current_pages_now);
    }
    let supplementary = supplementary_entries(&slug, &fetched_pages);
    let (shown_tabs, shown_extra) =
        shown_screens(&nav_scope, &nav_grant, &slug, now_ms, supplementary);
    let staff_key = format!(
        "apps-staff-tasks-{}-{}-{}",
        *staff_queue.read(),
        staff_search.read(),
        *staff_create.read()
    );
    let active_raw = *screen.read();
    let active = if shown_tabs.contains(&active_raw) {
        active_raw
    } else {
        shown_tabs.first().copied().unwrap_or(Screen::Home)
    };
    let open_post = post_id.read().clone();
    let open_actions = actions_id.read().clone();
    let open_comments = comments_id.read().clone();
    let open_notice = notice_id.read().clone();
    let open_room = room_id.read().clone();
    let open_team = team_id.read().clone();
    let open_plan = plan_date.read().clone();
    let open_handbook = handbook_id.read().clone();
    let open_executive = executive_id.read().clone();
    let open_executive_section = executive_open_section.read().clone();
    let open_staff_task = staff_task_id.read().clone();
    let plan_value = plan_text.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "app-root",
                section { class: "app-card", aria_label: "Apps record link unavailable",
                    h2 { class: "app-h2", "Record link unavailable" }
                    p { class: "app-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                    a { class: "app-btn", href: "/apps/{slug}", "Choose a workspace or work role" }
                }
            }
        };
    }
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
        Screen::Stories => rsx! {
            div { key: "{Screen::Stories.key()}",
                StoriesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::StoryCompose => rsx! {
            div { key: "{Screen::StoryCompose.key()}",
                StoryComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TopicFollow => rsx! {
            div { key: "{Screen::TopicFollow.key()}",
                TopicFollowView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Appointments => rsx! {
            div { key: "{Screen::Appointments.key()}",
                AppointmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AppointmentCompose => rsx! {
            div { key: "{Screen::AppointmentCompose.key()}",
                AppointmentComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Announcements => rsx! {
            div { key: "{Screen::Announcements.key()}",
                AnnouncementsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::AnnouncementCompose => rsx! {
            div { key: "{Screen::AnnouncementCompose.key()}",
                AnnouncementComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Hierarchy => rsx! {
            div { key: "{Screen::Hierarchy.key()}",
                HierarchyView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DailyPlan => rsx! {
            div { class: "app-root",
                section { class: "app-card", aria_label: "Daily plan",
                    h2 { class: "app-h2", "Daily plan" }
                    div { class: "app-scope-row",
                        input {
                            class: "app-input",
                            type: "text",
                            value: "{plan_value}",
                            placeholder: "Plan date",
                            aria_label: "Plan date",
                            oninput: move |evt| plan_text.set(evt.value()),
                        }
                        button {
                            class: "app-btn app-btn-ghost",
                            type: "button",
                            disabled: !valid_plan_date(plan_value.trim()),
                            onclick: move |_| {
                                plan_date.set(valid_plan_date(plan_text.read().trim()).then(|| plan_text.read().trim().to_owned()))
                            },
                            "Open"
                        }
                    }
                }
            }
            if let Some(date) = &open_plan {
                div { key: "apps-daily-plan-{date}",
                    DailyPlanView { port: view.clone(), slug: slug.clone(), date: date.clone() }
                }
            }
        },
        Screen::Conversations => rsx! {
            div { key: "{Screen::Conversations.key()}",
                ConversationsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Conversation => rsx! {
            { lookup("Conversation", "Room ID", room_text, room_id) }
            if let Some(id) = &open_room {
                div { key: "apps-conversation-{id}",
                    ConversationView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::People => rsx! {
            div { key: "{Screen::People.key()}",
                PeopleView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Team => rsx! {
            { lookup("Team", "Team ID", team_text, team_id) }
            if let Some(id) = &open_team {
                div { key: "apps-team-{id}",
                    TeamView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RoomCompose => rsx! {
            div { key: "{Screen::RoomCompose.key()}",
                RoomComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TeamCompose => rsx! {
            div { key: "{Screen::TeamCompose.key()}",
                TeamComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Handbook => rsx! {
            div { key: "{Screen::Handbook.key()}",
                HandbookView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::HandbookRecord => rsx! {
            { lookup("Handbook article", "Article ID", handbook_text, handbook_id) }
            if let Some(id) = &open_handbook {
                div { key: "apps-handbook-record-{id}",
                    HandbookRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::HandbookCompose => rsx! {
            div { key: "{Screen::HandbookCompose.key()}",
                HandbookComposeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::HandbookEditors => rsx! {
            div { key: "{Screen::HandbookEditors.key()}",
                HandbookEditorsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Executive => rsx! {
            div { key: "{Screen::Executive.key()}",
                ExecutiveView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ExecutiveRecord => rsx! {
            { lookup("Executive report", "Report ID", executive_text, executive_id) }
            if let Some(id) = &open_executive {
                div { key: "apps-executive-record-{id}-{open_executive_section.unwrap_or_default()}",
                    ExecutiveRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RoleChoice => rsx! {
            div { key: "{Screen::RoleChoice.key()}-{role_scope}",
                RoleChoiceView { port: RoleWrap(role_port.clone()), company: role_company.clone(), epoch: role_epoch, notice: role_notice, pick: role_pick, revision: role_revision, screen: screen }
            }
        },
        Screen::RoleConfirm => rsx! {
            div { key: "{Screen::RoleConfirm.key()}-{role_scope}",
                RoleConfirmView { port: RoleWrap(role_port.clone()), company: role_company.clone(), next: role_next.clone(), pick: role_pick, revision: role_revision, notice: role_notice, epoch: role_epoch, screen: screen }
            }
        },
        Screen::WorkspaceChoice => rsx! {
            div { key: "{Screen::WorkspaceChoice.key()}-{choice_context}",
                WorkspaceChoiceView { port: ChoiceWrap(choice_port.clone()), slug: slug.clone(), epoch: choice_epoch, open: choice_open, scope: nav_scope.clone(), grant: nav_grant.clone(), now_ms: now_ms }
            }
        },
        Screen::StaffTasks => rsx! {
            div { key: "{staff_key}",
                StaffTasksView { port: view.clone(), slug: slug.clone(), queue: *staff_queue.read(), initial_query: staff_search.read().clone(), create_requested: *staff_create.read() }
            }
        },
        Screen::StaffTaskRecord => rsx! {
            { lookup("Staff task", "Task ID", staff_task_text, staff_task_id) }
            if let Some(id) = &open_staff_task {
                div { key: "apps-staff-task-record-{id}",
                    StaffTaskRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        div { class: "app-scope-row", aria_label: "Current workspace",
            strong { "{role_company}" }
            if let Some(branch) = &chrome_branch {
                span { class: "app-muted", "{branch}" }
            }
            if let Some(department) = &chrome_department {
                span { class: "app-muted", "{department}" }
            }
            if !nav_live {
                span { class: "app-muted", "Choose a work role or workspace to continue." }
            }
        }
        nav { class: "app-scope-row", aria_label: "Apps screens",
            for tab in shown_tabs.clone() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "app-btn" } else { "app-btn app-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
            for item in &shown_extra {
                {
                    let target = item.clone();
                    let click_slug = slug.clone();
                    let click_context = (*nav_context).clone();
                    let click_proven = branch_proven;
                    rsx! {
                        a {
                            key: "{item.id()}",
                            class: "app-btn app-btn-ghost",
                            href: "{item.href()}",
                            onclick: move |evt| {
                                let now = erpx_client::now_ms().unwrap_or(i64::MAX);
                                let fresh_work = work_memo.read().clone();
                                let (fresh_scope, fresh_grant) = live_nav_proven(
                                    fresh_work.as_ref(),
                                    &click_context,
                                    click_proven,
                                    now,
                                );
                                let fresh_stamp = (
                                    ports_memo.read().clone().0,
                                    fresh_scope.clone(),
                                    fresh_grant.clone(),
                                );
                                let (stamp, pages) = pages_now.read().clone();
                                if stamp != fresh_stamp
                                    || !extra_still_shown(
                                        &target,
                                        &fresh_scope,
                                        &fresh_grant,
                                        &click_slug,
                                        &pages,
                                        now,
                                    )
                                {
                                    evt.prevent_default();
                                }
                            },
                            "{item.label()}"
                        }
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::{
        account_login_href, authority_param_present, clean_id, entry_for, evidence_upload_ok,
        extra_still_shown, follow, gate, id_ok, link_screen, live_done, live_nav, live_nav_proven,
        login_expired, login_next, login_path, pick_current, port_scope, ports_memo_initial,
        ports_memo_needs_rebuild, preview_role_key, role_key, role_scope_key, shown_screens,
        supplementary_entries, Entry, Gate, Link, PortsMemo, Screen,
    };
    use crate::workspace_choice::{ChoicePort, HttpChoicePort};
    use std::sync::Arc;

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 40);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn evidence_upload_guard_allows_only_same_base_evidence_content_paths() {
        let base = "https://acme.example.test";
        let set_scoped = "https://acme.example.test/api/v1/holdings/acme/attachment-sets/set-1/uploads/intent-1/content";
        assert!(evidence_upload_ok(base, set_scoped));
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
        ] {
            assert!(!evidence_upload_ok(base, denied), "{denied}");
        }
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(".with_upload_transport(apps_bytes(scope.base.clone()))"));
    }

    #[test]
    fn manual_lookup_uses_the_deep_link_id_gate() {
        assert_eq!(clean_id("post-1").as_deref(), Some("post-1"));
        assert_eq!(clean_id("  post-1  ").as_deref(), Some("post-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("post 1"), None);
        assert_eq!(clean_id("post/1"), None);
        assert_eq!(clean_id("post\\1"), None);
        assert_eq!(clean_id("post%2f1"), None);
        assert_eq!(clean_id("."), None);
        assert_eq!(clean_id(".."), None);
        assert_eq!(clean_id(&"x".repeat(101)), None);
    }

    #[test]
    fn second_window_route_opens_in_its_window_and_fails_closed_in_the_first() {
        assert_eq!(
            entry_for("northstar", Some("/apps/northstar/post/post-9".to_owned())),
            Entry::Link(Link::Post("post-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/apps/northstar/handbook/handbook-9".to_owned())
            ),
            Entry::Link(Link::Handbook("handbook-9".to_owned()))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some("/apps/northstar/plan/2026-09-26".to_owned())
            ),
            Entry::Link(Link::Plan("2026-09-26".to_owned()))
        );
        assert_eq!(
            entry_for("northstar", Some("/apps/northstar".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/apps/northstar/post/post-9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("northstar", Some("/apps/acme/post/post-9".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/apps/northstar/post/post-9".to_owned())),
            Entry::Unavailable
        );
        let live = erpx_client::Context::new(
            "co-northstar",
            "as-northstar-3",
            9,
            5,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let fallback = erpx_client::Context::new(
            "co-northstar",
            "as-northstar-3",
            9,
            5,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let resolved = crate::select::resolve_context(Some(live), Some(fallback), false)
            .ok()
            .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("second window agreeing stamps must open the gate");
        };
        assert_eq!(open.company(), "co-northstar");
        assert_eq!(open.assignment(), "as-northstar-3");
        assert_eq!(open.revision(), 9);
        assert_eq!(open.assignment_version(), 5);
        let denied = crate::select::resolve_context(Some(open.clone()), Some(open.clone()), true)
            .ok()
            .flatten();
        assert_eq!(gate(denied), Gate::SignInRequired);
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn no_company_gate_mounts_switcher_recovery_before_sign_in() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("HttpChoicePort::new").count(), 1);
        let login_at = mount
            .find("login_path(raw.as_deref())")
            .expect("login alias");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let recovery_at = mount.find("NoCompanyRecovery {").expect("recovery");
        assert!(login_at < gate_at && gate_at < recovery_at);
        assert!(mount.contains("ports_memo_needs_rebuild(&memo_now, &scope)"));
        assert!(!mount.contains("memo_choice.expect"));
        let rec_at = source.find("fn NoCompanyRecovery").expect("recovery fn");
        let rec_end = source[rec_at..].find("#[component]").expect("mount after");
        let recovery = &source[rec_at..rec_at + rec_end];
        assert!(recovery.contains("ChoiceError::Unauthenticated(_)"));
        assert!(recovery.contains("sign_in_required()"));
        assert!(recovery.contains("recovery_choices(choices)"));
        assert!(recovery.contains("WorkspaceChoiceRow"));
        assert!(!recovery.contains(".with_context("));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_apps_fetch() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::live_window_context")
            .expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpAppsPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        let memo_at = mount
            .find("let mut ports_memo = use_signal")
            .expect("port memo");
        assert!(boot < memo_at && memo_at < port && port < gate_at && gate_at < view);
        assert!(mount.contains("ports_memo_needs_rebuild(&memo_now, &scope)"));
        assert!(mount.contains(".with_context(context.clone())"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("if denied || held_context.is_none()"));
        assert!(mount.contains(
            "let held_user = work\n        .as_ref()\n        .and_then(|work| work.user_id().map(str::to_owned));"
        ));
        assert!(mount.contains("held_user.as_deref()"));
        assert!(mount.contains("let canonical = held_context.clone();"));
        assert!(mount.contains("if work.is_some() { fallback } else { None }"));
        assert!(
            mount.contains("live_nav_proven(work.as_ref(), nav_context, branch_proven, now_ms)")
        );
        assert!(!mount.contains("live_nav(None"));
        assert!(source.contains("Sign in required"));
        let login_at = mount
            .find("login_path(raw.as_deref())")
            .expect("login alias");
        assert!(login_at < gate_at);
        assert!(mount.contains("sign_in_required()"));
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: next,"));
        assert!(source.contains("session_expired: expired,"));
        assert!(source.contains("login_next(raw.as_deref())"));
        assert!(source
            .contains("login_next(raw.as_deref()).filter(|value| !has_credential_param(value))"));
        assert!(source.contains("account_login_href(next)"));
    }

    #[test]
    fn login_alias_unwraps_holdings_next_and_marks_session_expired() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some(
            "/login?next=%2Fholdings%2Facme%2Fhome#top"
        )));
        for route in ["/login/", "/loginx", "/LOGIN", "/apps/acme/login", "", "/"] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        let signed_in = "/login?reason=sign_in&next=%2Fholdings%2Facme%2Fhome";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/holdings/acme/home")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fapps%2Facme%2Fpost%2Fp1")).as_deref(),
            Some("/apps/acme/post/p1")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fholdings%2Facme%2Fhome%3Ftab%3Dpay")).as_deref(),
            Some("/holdings/acme/home?tab=pay")
        );
        assert_eq!(
            login_next(Some("/holdings/acme/home")).as_deref(),
            Some("/holdings/acme/home")
        );
        assert_eq!(
            login_expired(Some("/holdings/acme/home?reason=sign_in")),
            None
        );
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fholdings%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fholdings%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(None), None);
        let evil = login_next(Some("/login?next=https%3A%2F%2Fevil.example%2Flogin"))
            .expect("decoded next");
        assert_eq!(evil, "https://evil.example/login");
        assert!(!erpx_ui::valid_return_path(&evil));
        let blocked = login_next(Some("/login?next=%2Flogin%3Fnext%3D%252Fholdings%252Facme"))
            .expect("decoded next");
        assert_eq!(blocked, "/login?next=%2Fholdings%2Facme");
        assert_eq!(
            account_login_href(Some(blocked)),
            format!("{}/login", crate::select::ACCOUNT_ORIGIN)
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_apps_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(Some("/holdings/acme/home".to_owned())),
            format!("{origin}/login?next=/holdings/acme/home")
        );
        assert_eq!(
            account_login_href(Some("/apps/acme/post/p1?tab=pay".to_owned())),
            format!("{origin}/login?next=/apps/acme/post/p1%3Ftab%3Dpay")
        );
        assert_eq!(
            account_login_href(login_next(Some("/login?next=%2Fholdings%2Facme%2Fhome"))),
            format!("{origin}/login?next=/holdings/acme/home")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fholdings%2Facme".to_owned()),
            Some("/login%3Fnext%3D%2Fholdings%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/holdings/acme/home?token=secret".to_owned()),
            Some("/holdings/acme/home?code=secret".to_owned()),
            Some("/holdings/acme/home?state=secret".to_owned()),
            Some("/holdings/acme/home?session_token=secret".to_owned()),
            Some("/holdings/acme/home?error=secret".to_owned()),
            Some("/holdings/acme/home?%74oken=secret".to_owned()),
            Some("/holdings/acme/home?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
        ] {
            assert_eq!(
                account_login_href(rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(
            account_login_href(Some("/".to_owned())),
            format!("{origin}/login?next=/")
        );
    }

    #[test]
    fn scope_switch_closes_bound_context_and_revokes_held_work() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let bound = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bound context");
        let work_boot = mount
            .find("crate::select::live_window_context(&base, &slug, &headers).1")
            .expect("work bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert_eq!(
            mount
                .matches("crate::select::use_bound_context(&stand)")
                .count(),
            1
        );
        assert!(bound < work_boot && work_boot < gate_at);
        assert!(!mount.contains("let held = use_signal"));
        assert!(mount.contains("if denied || held_context.is_none()"));
        assert!(mount.contains("work_memo.read().clone()"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context");
        let denied_resolved =
            crate::select::resolve_context(Some(context.clone()), Some(context), true)
                .ok()
                .flatten();
        assert_eq!(gate(denied_resolved), Gate::SignInRequired);
    }

    struct UnusedRolePort;

    impl crate::role_choice::RolePort for UnusedRolePort {
        fn list(&self) -> Result<crate::role_choice::RoleList, crate::role_choice::RoleError> {
            Err(crate::role_choice::RoleError::Malformed(
                "unused".to_owned(),
            ))
        }

        fn select(
            &self,
            _id: &str,
            _version: i64,
            _revision: i64,
        ) -> Result<crate::role_choice::Selected, crate::role_choice::RoleError> {
            Err(crate::role_choice::RoleError::Malformed(
                "unused".to_owned(),
            ))
        }
    }

    #[test]
    fn scope_switch_invalidates_earlier_assignment_completion() {
        let port = crate::role_choice::RoleWrap(std::sync::Arc::new(UnusedRolePort));
        let rebuilt = crate::role_choice::RoleWrap(std::sync::Arc::new(UnusedRolePort));
        let pick = crate::role_choice::RoleOption {
            id: "as-7".to_owned(),
            version: 2,
            label: "Manager".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        let done = Some((
            "co-acme".to_owned(),
            pick.clone(),
            port.clone(),
            "/".to_owned(),
            "/launch?companyId=co-acme&next=%2F".to_owned(),
            pick.href.clone(),
        ));
        assert_eq!(
            live_done(&done, "co-acme", Some(&pick), &port, "/"),
            Some((
                "/launch?companyId=co-acme&next=%2F".to_owned(),
                "/holdings/acme/home".to_owned()
            ))
        );
        assert_eq!(live_done(&done, "co-other", Some(&pick), &port, "/"), None);
        assert_eq!(
            live_done(&done, "co-acme", Some(&pick), &port, "/apps/acme"),
            None
        );
        assert_eq!(
            live_done(&done, "co-acme", Some(&pick), &rebuilt, "/"),
            None
        );
        assert_eq!(live_done(&done, "co-acme", None, &port, "/"), None);
        let newer = crate::role_choice::RoleOption {
            version: 3,
            ..pick.clone()
        };
        assert_eq!(live_done(&done, "co-acme", Some(&newer), &port, "/"), None);
        let source = include_str!("apps.rs");
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let row_at = source.find("fn WorkspaceChoiceRow").expect("row");
        let confirm = &source[confirm_at..row_at];
        assert!(confirm.contains(
            "let done_now = live_done(\n        &done.read().clone(),\n        &company,\n        chosen.as_ref(),\n        &port,\n        &next,\n    );"
        ));
        assert!(confirm.contains("if let Some((path, href)) = done_now.clone()"));
        assert!(!confirm.contains("if let Some((path, href)) = done.read().clone()"));
    }

    #[test]
    fn role_scope_switch_remounts_views_and_stale_cas_completion_is_dropped() {
        let base =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context");
        assert_eq!(role_scope_key(&base), role_scope_key(&base));
        for changed in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 3, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("north".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
        ] {
            assert_ne!(role_scope_key(&base), role_scope_key(&changed));
        }
        let picked = crate::role_choice::RoleOption {
            id: "as-7".to_owned(),
            version: 2,
            label: "Manager".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert!(pick_current(&Some(picked.clone()), &picked, 7, 7));
        assert!(!pick_current(&None, &picked, 7, 7));
        assert!(!pick_current(&Some(picked.clone()), &picked, 8, 7));
        let newer = crate::role_choice::RoleOption {
            version: 3,
            ..picked.clone()
        };
        assert!(!pick_current(&Some(newer), &picked, 7, 7));
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let role_scope = role_scope_key(&context);"));
        assert!(mount.contains("{Screen::RoleChoice.key()}-{role_scope}"));
        assert!(mount.contains("{Screen::RoleConfirm.key()}-{role_scope}"));
        let reset_at = mount.find("seen_role_scope").expect("scope reset");
        let reset_end = mount.find("let choice_epoch").expect("choice epoch");
        let reset = &mount[reset_at..reset_end];
        assert!(reset.contains("clear_pick.set(None)"));
        assert!(reset.contains("clear_revision.set(0)"));
        assert!(reset.contains("bump_epoch.set(next)"));
        assert!(reset.contains("role_scope_effect.mark_dirty()"));
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let row_at = source.find("fn WorkspaceChoiceRow").expect("row");
        let confirm = &source[confirm_at..row_at];
        assert_eq!(confirm.matches("pick_current(").count(), 3);
        let guard_at = confirm.find("pick_current(").expect("guard");
        let landing_at = confirm
            .find("landing_path(&company, &next, &selected.href)")
            .expect("landing");
        assert!(guard_at < landing_at);
    }

    #[test]
    fn port_scope_stable_until_actor_scope_session_or_slug_changes() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context");
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
        let scope = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            Some(&context),
            Some("u-1"),
        );
        assert_eq!(
            scope,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            scope,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                Some("u-2"),
            )
        );
        assert_ne!(
            scope,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                Some(&context),
                None,
            )
        );
        for changed in [
            erpx_client::Context::new("co-other", "as-7", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-9", 4, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 5, 2, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 3, Some("main".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("north".to_owned()), None)
                .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context"),
        ] {
            assert_ne!(
                scope,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    Some(&changed),
                    Some("u-1"),
                )
            );
        }
        assert_ne!(
            scope,
            port_scope(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            scope,
            port_scope(
                "http://127.0.0.1:3200",
                "acme",
                &headers,
                Some(&context),
                Some("u-1"),
            )
        );
        let other_headers = vec![("host".to_owned(), "north.example".to_owned())];
        assert_ne!(
            scope,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                Some(&context),
                Some("u-1"),
            )
        );
        assert_ne!(
            scope,
            port_scope("http://127.0.0.1:3100", "acme", &headers, None, Some("u-1"))
        );
    }

    #[test]
    fn standalone_ports_rebuild_only_inside_the_scope_memo() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let memo_at = mount
            .find("let mut ports_memo = use_signal")
            .expect("port memo");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(
            memo_at < gate_at,
            "port memo hook must precede the gate return"
        );
        for built in [
            "HttpAppsPort::new",
            "HttpRolePort::new",
            "HttpChoicePort::new",
        ] {
            assert_eq!(mount.matches(built).count(), 1, "{built}");
            let at = mount.find(built).expect("built port");
            assert!(
                memo_at < at && at < gate_at,
                "{built} must build inside the memo"
            );
        }
        assert!(mount.contains("ports_memo_needs_rebuild(&memo_now, &scope)"));
        assert!(mount.contains("ports_memo_initial(scope)"));
        assert!(!mount.contains("memo_choice.expect"));
        assert!(!mount.contains("memo_apps.expect"));
        assert!(!mount.contains("memo_role.expect"));
    }

    #[test]
    fn ports_memo_rebuilds_cold_none_and_some_once_per_scope() {
        let choice: Arc<dyn ChoicePort> = Arc::new(HttpChoicePort::new(
            "http://127.0.0.1:3100",
            Vec::new(),
            erpx_ui::live_transport(),
        ));
        let none_scope = port_scope("http://127.0.0.1:3100", "acme", &[], None, None);
        let cold_none = ports_memo_initial(none_scope.clone());
        assert!(cold_none.0.is_none());
        assert!(cold_none.3.is_none());
        assert!(cold_none.4.is_none());
        assert!(ports_memo_needs_rebuild(&cold_none, &none_scope));
        let installed_none: PortsMemo = (
            Some(none_scope.clone()),
            None,
            None,
            Some(choice.clone()),
            Some(none_scope.clone()),
        );
        assert!(!ports_memo_needs_rebuild(&installed_none, &none_scope));
        let failed_none: PortsMemo = (
            Some(none_scope.clone()),
            None,
            None,
            None,
            Some(none_scope.clone()),
        );
        assert!(!ports_memo_needs_rebuild(&failed_none, &none_scope));
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let some_scope = port_scope("http://127.0.0.1:3100", "acme", &[], Some(&context), None);
        assert!(ports_memo_needs_rebuild(
            &ports_memo_initial(some_scope.clone()),
            &some_scope
        ));
        assert!(ports_memo_needs_rebuild(&installed_none, &some_scope));
        assert!(ports_memo_needs_rebuild(&failed_none, &some_scope));
        let installed_some: PortsMemo = (
            Some(some_scope.clone()),
            None,
            None,
            Some(choice),
            Some(some_scope.clone()),
        );
        assert!(!ports_memo_needs_rebuild(&installed_some, &some_scope));
    }

    #[test]
    fn return_path_accepts_local_paths_and_rejects_open_redirects() {
        assert!(erpx_ui::valid_return_path("/"));
        assert!(erpx_ui::valid_return_path("/applications"));
        assert!(erpx_ui::valid_return_path(
            "/front-access/login?next=%2Fhome"
        ));
        assert!(!erpx_ui::valid_return_path("https://evil.example/login"));
        assert!(!erpx_ui::valid_return_path("//evil.example/login"));
        assert!(!erpx_ui::valid_return_path("/\\evil.example"));
        assert!(!erpx_ui::valid_return_path("/%2f%2fevil.example"));
        assert!(!erpx_ui::valid_return_path("/%5cevil.example"));
        assert!(!erpx_ui::valid_return_path("relative/path"));
        assert!(!erpx_ui::valid_return_path("/has space"));
    }

    #[test]
    fn standalone_mounts_first_seven_journey_screens_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "StoriesView",
            "StoryComposeView",
            "TopicFollowView",
            "AppointmentsView",
            "AppointmentComposeView",
            "AnnouncementsView",
            "AnnouncementComposeView",
        ] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::Stories.key(), "apps-stories");
        assert_eq!(Screen::Stories.label(), "Stories");
        assert_eq!(Screen::StoryCompose.key(), "apps-story-compose");
        assert_eq!(Screen::StoryCompose.label(), "New story");
        assert_eq!(Screen::TopicFollow.key(), "apps-topic-follow");
        assert_eq!(Screen::TopicFollow.label(), "Topic follow");
        assert_eq!(Screen::Appointments.key(), "apps-appointments");
        assert_eq!(Screen::Appointments.label(), "Appointments");
        assert_eq!(Screen::AppointmentCompose.key(), "apps-appointment-compose");
        assert_eq!(Screen::AppointmentCompose.label(), "New appointment");
        assert_eq!(Screen::Announcements.key(), "apps-announcements");
        assert_eq!(Screen::Announcements.label(), "Announcements");
        assert_eq!(
            Screen::AnnouncementCompose.key(),
            "apps-announcement-compose"
        );
        assert_eq!(Screen::AnnouncementCompose.label(), "New announcement");
    }

    #[test]
    fn standalone_mounts_next_seven_journey_screens_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "HierarchyView",
            "DailyPlanView",
            "ConversationsView",
            "ConversationView",
            "PeopleView",
            "TeamView",
            "RoomComposeView",
        ] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::Hierarchy.key(), "apps-hierarchy");
        assert_eq!(Screen::Hierarchy.label(), "Hierarchy");
        assert_eq!(Screen::DailyPlan.key(), "apps-daily-plan");
        assert_eq!(Screen::DailyPlan.label(), "Daily plan");
        assert_eq!(Screen::Conversations.key(), "apps-conversations");
        assert_eq!(Screen::Conversations.label(), "Conversations");
        assert_eq!(Screen::Conversation.key(), "apps-conversation");
        assert_eq!(Screen::Conversation.label(), "Conversation");
        assert_eq!(Screen::People.key(), "apps-people");
        assert_eq!(Screen::People.label(), "People");
        assert_eq!(Screen::Team.key(), "apps-team");
        assert_eq!(Screen::Team.label(), "Team");
        assert_eq!(Screen::RoomCompose.key(), "apps-room-compose");
        assert_eq!(Screen::RoomCompose.label(), "New room");
    }

    #[test]
    fn standalone_mounts_final_seven_journey_screens_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "TeamComposeView",
            "HandbookView",
            "HandbookRecordView",
            "HandbookComposeView",
            "HandbookEditorsView",
            "ExecutiveView",
            "ExecutiveRecordView",
        ] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::TeamCompose.key(), "apps-team-compose");
        assert_eq!(Screen::TeamCompose.label(), "New team");
        assert_eq!(Screen::Handbook.key(), "apps-handbook");
        assert_eq!(Screen::Handbook.label(), "Handbook");
        assert_eq!(Screen::HandbookRecord.key(), "apps-handbook-record");
        assert_eq!(Screen::HandbookRecord.label(), "Handbook article");
        assert_eq!(Screen::HandbookCompose.key(), "apps-handbook-compose");
        assert_eq!(Screen::HandbookCompose.label(), "New article");
        assert_eq!(Screen::HandbookEditors.key(), "apps-handbook-editors");
        assert_eq!(Screen::HandbookEditors.label(), "Handbook editors");
        assert_eq!(Screen::Executive.key(), "apps-executive");
        assert_eq!(Screen::Executive.label(), "Executive");
        assert_eq!(Screen::ExecutiveRecord.key(), "apps-executive-record");
        assert_eq!(Screen::ExecutiveRecord.label(), "Executive report");
    }

    #[test]
    fn standalone_mounts_role_choice_screens_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in ["RoleChoiceView", "RoleConfirmView"] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::RoleChoice.key(), "apps-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        assert_eq!(Screen::RoleConfirm.key(), "apps-role-confirm");
        assert_eq!(Screen::RoleConfirm.label(), "Confirm role");
        let choice_at = source.find("fn RoleChoiceView").expect("chooser");
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let chooser = &source[choice_at..confirm_at];
        assert!(chooser.contains("p.list()"));
        assert!(!chooser.contains(".select("));
        let confirm_end = source[confirm_at..]
            .find("#[component]\nfn WorkspaceChoiceRow")
            .expect("workspace row");
        let confirm = &source[confirm_at..confirm_at + confirm_end];
        assert!(confirm.contains("select_and_store_validated(&*port.0, &company, &picked)"));
        assert!(!confirm.contains("port.0.select(&picked.id, picked.version"));
        assert!(confirm.contains("RoleError::Conflict"));
        assert!(confirm.contains("landing_path(&company, &next, &selected.href)"));
    }

    #[test]
    fn role_choice_keys_separate_same_role_across_company_branch_and_version() {
        let base = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Manager".to_owned(),
            href: "/holdings/acme/branches/bangkok/home".to_owned(),
        };
        let branch = crate::role_choice::RoleOption {
            href: "/holdings/acme/branches/new-york/home".to_owned(),
            ..base.clone()
        };
        let version = crate::role_choice::RoleOption {
            version: 3,
            ..base.clone()
        };
        let key = role_key("co-acme", &base);
        assert_eq!(key, role_key("co-acme", &base));
        assert_ne!(key, role_key("co-acme", &branch));
        assert_ne!(key, role_key("co-acme", &version));
        assert_ne!(key, role_key("co-other", &base));
        let source = include_str!("apps.rs");
        let choice_at = source.find("fn RoleChoiceView").expect("chooser");
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let chooser = &source[choice_at..confirm_at];
        assert!(chooser.contains("role_key(&company, &option)"));
        assert!(!chooser.contains("key: \"{option.id}\""));
        let current = crate::role_choice::RoleOption {
            href: "/holdings/acme/home".to_owned(),
            ..base.clone()
        };
        let newer = crate::role_choice::RoleOption {
            href: "/holdings/acme/branches/bangkok/home".to_owned(),
            version: 3,
            ..base.clone()
        };
        let versions = crate::role_choice::RoleList {
            options: vec![current.clone(), newer.clone()],
            revision: 1,
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            valid: true,
            company: "co-acme".to_owned(),
        };
        let shown = crate::role_choice::visible_options(&versions, "co-acme");
        assert_eq!(shown.len(), 2);
        assert_eq!(
            shown
                .iter()
                .filter(|row| crate::role_choice::is_current(&versions, "co-acme", row))
                .count(),
            1
        );
        assert!(crate::role_choice::is_current(
            &versions, "co-acme", &current
        ));
        assert!(!crate::role_choice::is_current(
            &versions, "co-acme", &newer
        ));
        let fresh = crate::role_choice::RoleList {
            selected: None,
            selected_version: 0,
            valid: false,
            ..versions.clone()
        };
        let fresh_shown = crate::role_choice::visible_options(&fresh, "co-acme");
        assert_eq!(fresh_shown, shown);
        assert!(fresh_shown
            .iter()
            .all(|row| !crate::role_choice::is_current(&fresh, "co-acme", row)));
        assert!(crate::role_choice::pick_still_valid(
            &fresh,
            "co-acme",
            Some(&current)
        ));
        assert!(chooser.contains("is_current(&list, &company, &option)"));
        assert!(!chooser.contains("list.selected.as_deref() == Some(option.id.as_str())"));
        let preview = crate::workspace_choice::PreviewRole {
            id: "as-1".to_owned(),
            label: "Manager".to_owned(),
            version: "2".to_owned(),
            selected: true,
        };
        let preview_newer = crate::workspace_choice::PreviewRole {
            version: "3".to_owned(),
            ..preview.clone()
        };
        assert_eq!(preview_role_key(&preview), preview_role_key(&preview));
        assert_ne!(preview_role_key(&preview), preview_role_key(&preview_newer));
        let row_at = source.find("fn WorkspaceChoiceRow").expect("preview row");
        let view_at = source
            .find("fn WorkspaceChoiceView")
            .expect("workspace view");
        let row = &source[row_at..view_at];
        assert!(row.contains("preview_role_key(&role)"));
        assert!(!row.contains("key: \"{role.id}\""));
    }

    #[test]
    fn workspace_row_opens_through_typed_refresh_not_anchor() {
        let source = include_str!("apps.rs");
        let row_at = source.find("fn WorkspaceChoiceRow").expect("choice row");
        let view_at = source.find("fn WorkspaceChoiceView").expect("choice view");
        let row = &source[row_at..view_at];
        assert!(row.contains("open_port.list()"));
        assert!(row.contains("native_target(&fresh, &opener, &row_slug)"));
        assert!(row.contains("crate::switch_product(product, Some(company_id))"));
        assert!(row.contains("go_to(picked)"));
        assert!(!row.contains("href: \"{open_path(&choice)}\""));
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let confirm = &source[confirm_at..row_at];
        assert!(confirm.contains("port.0.list()"));
        assert!(confirm.contains("screen.set(Screen::Home)"));
        assert_eq!(confirm.matches("pick_current(").count(), 3);
    }

    #[test]
    fn direct_launch_latches_only_after_successful_open() {
        let source = include_str!("apps.rs");
        let view_at = source.find("fn WorkspaceChoiceView").expect("choice view");
        let nav_at = source[view_at..].find("fn live_nav(").expect("next fn") + view_at;
        let view = &source[view_at..nav_at];
        let list_at = view.find("direct_port.list()").expect("fresh list");
        let latch_at = view.find("direct_done.set(Some(ctx_key))").expect("latch");
        let go_at = view.find("go_to(picked)").expect("web open");
        let switch_at = view
            .find("crate::switch_product(product, Some(company_id))")
            .expect("native open");
        assert!(list_at < latch_at && go_at < latch_at && switch_at < latch_at);
        assert!(view.contains("if launched {"));
    }

    #[test]
    fn workspace_rows_key_by_ui_key_not_raw_choice_key() {
        let base = crate::workspace_choice::WorkspaceChoice {
            key: "wk-shared".to_owned(),
            label: "Finance".to_owned(),
            kind: "app".to_owned(),
            holding: "acme".to_owned(),
            company: "Acme".to_owned(),
            workspace: "Finance".to_owned(),
            branch: None,
            product: "finance".to_owned(),
            company_id: "co-acme".to_owned(),
            target: "/holdings/acme/home".to_owned(),
            scope: "holding:acme::finance".to_owned(),
        };
        let branch = crate::workspace_choice::WorkspaceChoice {
            branch: Some("bangkok".to_owned()),
            scope: "holding:acme:bangkok:finance".to_owned(),
            ..base.clone()
        };
        assert_ne!(
            crate::workspace_choice::choice_ui_key(&base),
            crate::workspace_choice::choice_ui_key(&branch)
        );
        let shown = Some((crate::workspace_choice::choice_ui_key(&base), ()));
        assert!(shown
            .as_ref()
            .is_some_and(|(key, _)| key == &crate::workspace_choice::choice_ui_key(&base)));
        assert!(!shown
            .as_ref()
            .is_some_and(|(key, _)| key == &crate::workspace_choice::choice_ui_key(&branch)));
        let source = include_str!("apps.rs");
        let row_at = source.find("fn WorkspaceChoiceRow").expect("choice row");
        let view_at = source.find("fn WorkspaceChoiceView").expect("choice view");
        let row = &source[row_at..view_at];
        assert!(row.contains("choice_ui_key(&choice)"));
        assert!(row.contains(".preview(&key)"));
        assert!(!row.contains("key == &choice.key"));
        assert!(!row.contains("{choice.key}"));
        let live_at = source.find("fn live_nav(").expect("live nav");
        let view = &source[view_at..live_at];
        assert!(view.contains("choice_ui_key(choice)"));
        assert!(!view.contains("{choice.key}"));
    }

    #[test]
    fn standalone_mounts_workspace_choice_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("WorkspaceChoiceView").expect("mounted view");
        assert!(
            gate_at < at,
            "WorkspaceChoiceView must mount behind the gate"
        );
        assert!(mount.contains("crate::select::launcher_open()"));
        assert!(mount.contains("Screen::WorkspaceChoice"));
        assert!(mount.contains("choice_context_key(&slug, inner)"));
        assert!(mount.contains("-{choice_context}"));
        assert!(mount.contains("live_window_context(&work_base, &work_slug, &work_headers)"));
        assert!(!mount.contains("context.assignment().to_owned()"));
        assert_eq!(Screen::WorkspaceChoice.key(), "apps-workspace-choice");
        assert_eq!(Screen::WorkspaceChoice.label(), "Workspace");
        let choice_at = source.find("fn WorkspaceChoiceRow").expect("chooser");
        let gate_at = source.find("fn live_nav").expect("live nav");
        let chooser = &source[choice_at..gate_at];
        assert!(chooser.contains("p.list()"));
        assert!(chooser.contains(".preview(&key)"));
        assert!(chooser.contains("direct_choice_for(choices.as_slice(), open,"));
        assert!(chooser.contains("direct_port.list()"));
        assert!(chooser.contains("native_target(&fresh, &opener, &effect_slug)"));
        assert!(chooser.contains("crate::switch_product(product, Some(company_id))"));
        assert!(chooser.contains("choice_context_key(&effect_slug, inner_scope)"));
        assert!(chooser.contains("go_to(picked)"));
        assert!(!chooser.contains(".post("));
    }

    #[test]
    fn standalone_mounts_staff_tasks_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("StaffTasksView").expect("mounted view");
        assert!(gate_at < at, "StaffTasksView must mount behind the gate");
        assert!(mount.contains("Screen::StaffTasks"));
        assert_eq!(Screen::StaffTasks.key(), "apps-staff-tasks");
        assert_eq!(Screen::StaffTasks.label(), "Staff tasks");
        let view_at = source.find("fn StaffTasksView").expect("view");
        let next_at = source.find("fn RoleChoiceView").expect("next");
        let view = &source[view_at..next_at];
        assert!(
            view.contains("StaffTaskList(port.0, slug, queue, initial_query, create_requested)")
        );
    }

    #[test]
    fn standalone_mounts_staff_task_record_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("StaffTaskRecordView").expect("mounted view");
        assert!(
            gate_at < at,
            "StaffTaskRecordView must mount behind the gate"
        );
        assert!(mount.contains("Screen::StaffTaskRecord"));
        assert!(mount.contains("Link::StaffTask(id)"));
        assert_eq!(Screen::StaffTaskRecord.key(), "apps-staff-task-record");
        assert_eq!(Screen::StaffTaskRecord.label(), "Staff task");
        let view_at = source.find("fn StaffTaskRecordView").expect("view");
        let next_at = source.find("fn role_key").expect("next");
        let view = &source[view_at..next_at];
        assert!(view.contains("StaffTaskRecord(port.0, slug, id)"));
        assert!(source.contains("ERPX_APPS_STAFF_TASK_ID"));
        assert!(source.contains("/holdings/{slug}/projects-routines/tasks/{id}"));
    }

    #[test]
    fn entry_opens_staff_task_record_from_canonical_holdings_links() {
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
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::StaffTask("t1".to_owned())),
                "canonical staff task link must open the record: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/tasks/a%3Fb".to_owned())
            ),
            Entry::Link(Link::StaffTask("a?b".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/tasks/a%23b".to_owned())
            ),
            Entry::Link(Link::StaffTask("a#b".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/tasks/caf%C3%A9".to_owned())
            ),
            Entry::Link(Link::StaffTask("café".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/tasks/t%401".to_owned())
            ),
            Entry::Link(Link::StaffTask("t@1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/projects-routines/tasks/a%3FcompanyId%3Dx".to_owned())
            ),
            Entry::Link(Link::StaffTask("a?companyId=x".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/projects-routines/tasks/a%3Fb?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::StaffTask("a?b".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/projects-routines/tasks/{}",
                    "x".repeat(180)
                ))
            ),
            Entry::Link(Link::StaffTask("x".repeat(180)))
        );
        for raw in [
            "/holdings/acme/finance/journals",
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/tasks",
            "/holdings/acme/projects-routines/operations/op1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            link_screen(&Link::StaffTask("t1".to_owned())),
            Screen::StaffTaskRecord
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::StaffTask("t1".to_owned()))),
            Some((
                Screen::StaffTaskRecord,
                Some(Link::StaffTask("t1".to_owned()))
            ))
        );
    }

    #[test]
    fn entry_staff_task_links_fail_closed_without_nav_bypass() {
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
            "/holdings/acme/projects-routines/tasks/a%2Fb".to_owned(),
            "/holdings/acme/projects-routines/tasks/%zz".to_owned(),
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
            format!("{base}?error=x"),
            format!("{base}?x=1;token=SECRET"),
            format!("{base}?%20token=SECRET"),
            format!("{base}?token+=SECRET"),
            format!("{base}?companyId=co-other"),
            format!("{base}?company=co-other"),
            format!("{base}?company_id=co-other"),
            format!("{base}?userId=u2"),
            format!("{base}?user_id=u2"),
            format!("{base}?actorId=a1"),
            format!("{base}?role=manager"),
            format!("{base}?assignmentId=as1"),
            format!("{base}?principalId=p1"),
            format!("{base}?subject=s1"),
            format!("{base}?tenantId=t1"),
            format!("{base}?tenant=t1"),
            format!("{base}?COMPANYID=co-other"),
            format!("{base}?%63ompanyId=co-other"),
            format!("{base}?company%49d=co-other"),
            format!("{base}?recordSection=overview&companyId=co-other"),
            format!("{base}?section=record&role=manager"),
            format!("{base}?x=1;companyId=co-other"),
            format!("{base}/overview?companyId=co-other"),
            format!("{base}#companyId=co-other"),
            format!("{base}#?companyId=co-other"),
            "/holdings/acme/projects-routines/tasks/a%3Fb?companyId=co-other".to_owned(),
            "/holdings/acme/projects-routines/tasks?companyId=co-other".to_owned(),
            "/holdings/acme/projects-routines?companyId=co-other".to_owned(),
            "/holdings/acme/projects-routines/tasks/a%25b".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied staff task link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/projects-routines/tasks/t1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings/acme/projects-routines/tasks/t1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_project_wbs_links_stay_nav_and_scoped_denied_links_fail_closed() {
        for raw in [
            "/holdings/acme/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=wbs",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs",
            "/holdings/acme/departments/ops/projects-routines/projects/p1/wbs?recordSection=structure",
            "/holdings/acme/branches/bkk/departments/ops/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/bkk/@record/projects-routines/projects/p1/wbs",
            "/holdings/acme/departments/ops/@record/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/bkk/departments/ops/@record/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1",
            "/holdings/acme/branches/bkk/projects-routines/projects",
            "/holdings/acme/branches/bkk/projects-routines/projects/settings",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/tasks/new",
            "/holdings/acme/departments/ops/@record/projects-routines/projects/p1/tasks/new",
            "/holdings/acme/branches/bkk/projects-routines/projects/settings/workers/person-9",
            "/holdings/acme/departments/ops/@record/projects-routines/projects/settings/workers/person-9",
            "/holdings/acme/branches/bkk/projects-routines/tasks/t1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/projects-routines/projects/p1/wbs",
            "/holdings/other/branches/bkk/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/BKK/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/../projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/%2e%2e/projects-routines/projects/p1/wbs",
            "/holdings/acme/branches//projects-routines/projects/p1/wbs",
            "/holdings/acme/departments//projects-routines/projects/p1/wbs",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?companyId=co-other",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?recordSection=tasks",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?recordSection=bogus",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?recordSection=wbs&recordSection=wbs",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?recordSection=",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs?view=tasks",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/branches/bkk/projects-routines/projects/p1/wbs".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_opens_staff_tasks_from_legacy_holdings_link_and_fails_closed() {
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/staff-tasks".to_owned())),
            Entry::Link(Link::StaffTasks("all", String::new(), false))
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
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::StaffTasks("all", String::new(), false)),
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
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::StaffTasks(want.0, want.1, want.2)),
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
            "/holdings/acme/staff-tasks#?companyId=co-other".to_owned(),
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
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied staff tasks link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings/acme/staff-tasks".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            link_screen(&Link::StaffTasks("all", String::new(), false)),
            Screen::StaffTasks
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::StaffTasks("waiting", "Dock".to_owned(), true))
            ),
            Some((
                Screen::StaffTasks,
                Some(Link::StaffTasks("waiting", "Dock".to_owned(), true))
            ))
        );
    }

    #[test]
    fn entry_opens_executive_report_from_canonical_holdings_links() {
        let base = "/holdings/acme/insights/executive/reports/r1";
        for raw in [
            base.to_owned(),
            format!("{base}?recordSection=overview"),
            format!("{base}?section=overview"),
            format!("{base}?tab=overview"),
            format!("{base}#overview"),
            "/holdings/%61cme/insights/executive/reports/r1".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::Executive("r1".to_owned(), "overview")),
                "canonical executive report link must open the record: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/insights/executive/reports/a%3Fb".to_owned())
            ),
            Entry::Link(Link::Executive("a?b".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/insights/executive/reports/caf%C3%A9".to_owned())
            ),
            Entry::Link(Link::Executive("café".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/insights/executive/reports/t%401".to_owned())
            ),
            Entry::Link(Link::Executive("t@1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/insights/executive/reports/{}",
                    "x".repeat(180)
                ))
            ),
            Entry::Link(Link::Executive("x".repeat(180), "overview"))
        );
        for raw in [
            "/holdings/acme/insights/executive",
            "/holdings/acme/insights/executive/reports",
            "/holdings/acme/insights/executive/reports/",
            "/holdings/acme/insights",
            "/holdings/acme/insights/executive/records/executive_source/s1",
            "/holdings/acme/finance/journals",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            link_screen(&Link::Executive("r1".to_owned(), "overview")),
            Screen::ExecutiveRecord
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::Executive("r1".to_owned(), "overview"))
            ),
            Some((
                Screen::ExecutiveRecord,
                Some(Link::Executive("r1".to_owned(), "overview"))
            ))
        );
    }

    #[test]
    fn entry_executive_report_links_fail_closed_without_nav_bypass() {
        let base = "/holdings/acme/insights/executive/reports/r1";
        for raw in [
            "/holdings/other/insights/executive/reports/r1".to_owned(),
            "/holdings/%6fther/insights/executive/reports/r1".to_owned(),
            "/holdings//insights/executive/reports/r1".to_owned(),
            format!("{base}/"),
            format!("{base}/overview"),
            format!("{base}/overview/extra"),
            "/holdings/acme/insights/executive/reports/has space".to_owned(),
            "/holdings/acme/insights/executive/reports/a%2Fb".to_owned(),
            "/holdings/acme/insights/executive/reports/%zz".to_owned(),
            "/holdings/acme/insights/executive/reports/%2e%2e".to_owned(),
            format!(
                "/holdings/acme/insights/executive/reports/{}",
                "x".repeat(181)
            ),
            format!("{base}?recordSection=bogus"),
            format!("{base}?recordSection=record"),
            format!("{base}?recordSection=%zz"),
            format!("{base}?recordSection=overview&recordSection=overview"),
            format!("{base}?section=bogus"),
            format!("{base}?section=record"),
            format!("{base}?section=%zz"),
            format!("{base}?%73ection=bogus"),
            format!("{base}?recordSection=overview&section=overview"),
            format!("{base}?section=overview&recordSection=overview"),
            format!("{base}?token=x"),
            format!("{base}?error=x"),
            format!("{base}?x=1;token=SECRET"),
            format!("{base}?companyId=co-other"),
            format!("{base}?company=co-other"),
            format!("{base}?userId=u2"),
            format!("{base}?actorId=a1"),
            format!("{base}?role=manager"),
            format!("{base}?assignmentId=as1"),
            format!("{base}?principalId=p1"),
            format!("{base}?subject=s1"),
            format!("{base}?tenantId=t1"),
            format!("{base}?tenant=t1"),
            format!("{base}?%63ompanyId=co-other"),
            format!("{base}?company%49d=co-other"),
            format!("{base}?recordSection=overview&companyId=co-other"),
            format!("{base}#companyId=co-other"),
            "/holdings/acme/insights/executive/reports/a%3Fb?companyId=co-other".to_owned(),
            "/holdings/acme/insights/executive/reports/a%25b".to_owned(),
            "/holdings/acme/insights/executive/reports?companyId=co-other".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "denied executive report link must fail closed, never Nav: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "northstar",
                Some("/holdings/acme/insights/executive/reports/r1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings/acme/insights/executive/reports/r1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn standalone_chrome_shows_gated_scope_before_the_tabs() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let chrome_at = mount.find("Current workspace").expect("chrome");
        let nav_at = mount.find("Apps screens").expect("tabs");
        assert!(gate_at < chrome_at && chrome_at < nav_at);
        assert!(mount.contains("context.branch()"));
        assert!(mount.contains("context.department()"));
        assert!(mount.contains("chrome_branch = context.branch()"));
        assert!(mount.contains("chrome_department = context.department()"));
    }

    #[test]
    fn deep_link_id_gate_rejects_path_unsafe_text() {
        assert!(id_ok("post-1"));
        assert!(id_ok("  post-1  "));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("post 1"));
        assert!(!id_ok("post/1"));
        assert!(!id_ok("post\\1"));
        assert!(!id_ok("post%2f1"));
        assert!(!id_ok("."));
        assert!(!id_ok(".."));
        assert!(!id_ok("  ..  "));
        assert!(!id_ok("%2e%2e"));
        assert!(id_ok("post.v1"));
        assert!(id_ok("a..b"));
        assert!(!id_ok(&"x".repeat(101)));
        assert_eq!(clean_id("  post-1  ").as_deref(), Some("post-1"));
        assert_eq!(clean_id("post 1"), None);
        assert_eq!(clean_id(".."), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1".to_owned())),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post-actions/p1".to_owned())),
            Entry::Link(Link::PostActions("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post-comments/p1".to_owned())),
            Entry::Link(Link::PostComments("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/notice/n1".to_owned())),
            Entry::Link(Link::Notice("n1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/conversation/r1".to_owned())),
            Entry::Link(Link::Conversation("r1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/team/t1".to_owned())),
            Entry::Link(Link::Team("t1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/handbook/h1".to_owned())),
            Entry::Link(Link::Handbook("h1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/executive/e1".to_owned())),
            Entry::Link(Link::Executive("e1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/plan/2026-09-26".to_owned())),
            Entry::Link(Link::Plan("2026-09-26".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1?tab=comments".to_owned())),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1#comments".to_owned())),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/post.v1".to_owned())),
            Entry::Link(Link::Post("post.v1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/p1".to_owned())),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/posts/p1?tab=comments".to_owned())
            ),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/home".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/apps/acme".to_owned())), Entry::Nav);
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/applications".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn executive_record_section_deep_link_validates_the_requested_section() {
        assert_eq!(
            entry_for("acme", Some("/apps/acme/executive/e1/overview".to_owned())),
            Entry::Link(Link::Executive("e1".to_owned(), "overview"))
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Executive("e1".to_owned(), "overview")),
                &Entry::Link(Link::Executive("e1".to_owned(), "overview"))
            ),
            None
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Executive("e1".to_owned(), "overview")),
                &Entry::Nav
            ),
            Some((Screen::Home, None))
        );
        for raw in [
            "/apps/acme/executive/e1/history",
            "/apps/acme/executive/e1/bogus",
            "/apps/acme/executive/e1/",
            "/apps/acme/executive/e1/overview/extra",
            "/apps/other/executive/e1/overview",
            "/apps/acme/executive/e1/overview?companyId=co-other",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/apps/other/post/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps//acme/post/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("//apps/acme/post/p1".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p%2f1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/%2e%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p\\1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/plan/2026-02-29".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("/apps/acme/post/{}", "x".repeat(101)))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/.%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/%2e.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p%5c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p%zz".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p%".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/po%2fst/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/ac%2fme/post/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post\\p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/other/posts/p1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts".to_owned())),
            Entry::Link(Link::Posts)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/".to_owned())),
            Entry::Link(Link::Posts)
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/p1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/p%2f1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/posts/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/posts/p1?token=secret".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/posts/p1?companyId=co-other".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn bare_holdings_posts_index_opens_post_list() {
        for raw in [
            "/holdings/acme/posts",
            "/holdings/acme/posts/",
            "/holdings/acme/posts?tab=newest",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Posts),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/posts",
            "/holdings/other/posts/",
            "/holdings/acme/posts?companyId=co-other",
            "/holdings/acme/posts?token=secret",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(link_screen(&Link::Posts), Screen::Posts);
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::Posts)),
            Some((Screen::Posts, Some(Link::Posts)))
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Posts),
                &Entry::Link(Link::Post("p1".to_owned()))
            ),
            Some((Screen::Post, Some(Link::Post("p1".to_owned()))))
        );
    }

    #[test]
    fn holdings_notifications_index_opens_notification_list() {
        for raw in [
            "/holdings/acme/inbox/notifications",
            "/holdings/acme/inbox/notifications/",
            "/holdings/acme/inbox/notifications?tab=updates",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Notifications),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/inbox/notifications",
            "/holdings/%61cme/inbox/notifications",
            "/holdings//inbox/notifications",
            "/holdings/acme/inbox/notifications/extra",
            "/holdings/acme/inbox/notifications?companyId=co-other",
            "/holdings/acme/inbox/notifications?token=secret",
            "/holdings/acme/inbox/notifications?person=p1",
            "/holdings/acme/inbox/notifications?room=r1",
            "/holdings/acme/inbox/notifications?tab=chats",
            "/holdings/acme/inbox/notifications?tab=updates&tab=updates",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in ["/holdings/acme/inbox"] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(link_screen(&Link::Notifications), Screen::Notifications);
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::Notifications)),
            Some((Screen::Notifications, Some(Link::Notifications)))
        );
    }

    #[test]
    fn holdings_inbox_threads_open_conversations() {
        for raw in [
            "/holdings/acme/inbox/messages",
            "/holdings/acme/inbox/messages/",
            "/holdings/acme/inbox/teams",
            "/holdings/acme/inbox/teams/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Conversations),
                "{raw}"
            );
        }
        for (raw, id) in [
            ("/holdings/acme/inbox/messages?room=r1", "r1"),
            ("/holdings/acme/inbox/teams?room=room-9", "room-9"),
            ("/holdings/acme/inbox/messages?person=p1&room=r1", "r1"),
            ("/holdings/acme/inbox/messages?room=r%31", "r1"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Conversation(id.to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inbox/messages?person=p1".to_owned())
            ),
            Entry::Link(Link::People)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inbox/teams?person=p1".to_owned())
            ),
            Entry::Link(Link::People)
        );
        for raw in [
            "/holdings/other/inbox/messages",
            "/holdings/%61cme/inbox/messages",
            "/holdings//inbox/messages",
            "/holdings/acme/inbox/messages/extra",
            "/holdings/acme/inbox/messages?room=",
            "/holdings/acme/inbox/messages?room=r1&room=r2",
            "/holdings/acme/inbox/messages?person=p1&person=p2",
            "/holdings/acme/inbox/messages?room=a/b",
            "/holdings/acme/inbox/messages?room=a%2Fb",
            "/holdings/acme/inbox/messages?room=%2e%2e",
            "/holdings/acme/inbox/messages?room=r1&view=updates",
            "/holdings/acme/inbox/messages?tab=updates",
            "/holdings/acme/inbox/messages?companyId=co-other",
            "/holdings/acme/inbox/messages?token=secret",
            "/holdings/acme/inbox/messages?room=r1&companyId=co-other",
            "/holdings/acme/inbox/messages?Room=r1",
            "/holdings/acme/inbox/messages?ro%6fm=r1",
            "/holdings/acme/inbox/teams?team=t1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in ["/holdings/acme/inbox", "/holdings/acme/inbox/other"] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(link_screen(&Link::Conversations), Screen::Conversations);
        assert_eq!(link_screen(&Link::People), Screen::People);
        assert_eq!(
            follow(&Entry::Nav, &Entry::Link(Link::Conversations)),
            Some((Screen::Conversations, Some(Link::Conversations)))
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Conversations),
                &Entry::Link(Link::Conversation("r1".to_owned()))
            ),
            Some((
                Screen::Conversation,
                Some(Link::Conversation("r1".to_owned()))
            ))
        );
        let source = include_str!("apps.rs");
        let start = source.find("fn synthesized_route").expect("synthesis");
        let rest = &source[start..];
        let synthesis = &rest[..rest.find("\nfn lookup").expect("lookup")];
        assert!(synthesis.contains("ERPX_APPS_THREAD_ROOM_ID"));
        assert!(synthesis.contains("/holdings/{slug}/inbox/messages?room={id}"));
    }

    #[test]
    fn standalone_mount_opens_entry_link_behind_the_gate() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let unavailable_at = mount.find("Entry::Unavailable").expect("unavailable");
        let view_at = mount.find("HomeView").expect("view");
        assert!(gate_at < entry_at && entry_at < unavailable_at && unavailable_at < view_at);
        assert!(mount.contains("Record link unavailable"));
        assert!(mount.contains("Screen::WorkspaceChoice"));
        assert!(mount.contains("choice_context_key(&slug, inner)"));
        assert!(mount.contains("-{choice_context}"));
        assert!(mount.contains("live_window_context(&work_base, &work_slug, &work_headers)"));
        assert!(!mount.contains("context.assignment().to_owned()"));
    }

    #[test]
    fn entry_link_rejects_secret_and_encoded_queries() {
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1?token=secret".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1?next=%2Fhome".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1#token=secret".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn open_app_deep_links_cannot_override_resolved_company_or_actor() {
        for raw in [
            "/apps/acme/post/p1?companyId=co-other",
            "/apps/acme/post/p1?company=co-other",
            "/apps/acme/post/p1?userId=root",
            "/apps/acme/post/p1?user=root",
            "/apps/acme/post/p1?actor=root",
            "/apps/acme/post/p1?role=admin",
            "/apps/acme/post/p1?assignmentId=as-9",
            "/apps/acme/post/p1?COMPANYID=co-other",
            "/apps/acme/post/p1?tab=comments&companyId=co-other",
            "/apps/acme/post/p1?tab=comments;userId=root",
            "/apps/acme/post/p1#companyId=co-other",
            "/apps/acme/post/p1#?actorId=root",
            "/apps/acme/post/p1?company%49d=co-other",
            "/apps/acme?companyId=co-other",
            "/apps/acme?launcher=open&actor=root",
        ] {
            assert!(authority_param_present(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!authority_param_present("/apps/acme/post/p1?tab=comments"));
        assert!(!authority_param_present("/apps/acme/post/p1#comments"));
        assert_eq!(
            entry_for("acme", Some("/apps/acme/post/p1?tab=comments".to_owned())),
            Entry::Link(Link::Post("p1".to_owned()))
        );
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            ".filter(|next| !authority_param_present(next) && !has_credential_param(next))"
        ));
    }

    #[test]
    fn shown_screens_need_a_live_grant_beyond_remedy_tabs() {
        let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope");
        let remedy = vec![Screen::Home, Screen::RoleChoice, Screen::WorkspaceChoice];
        assert_eq!(
            shown_screens(&None, &erpx_ui::NavGrant::dead(), "acme", 1000, Vec::new()),
            (remedy.clone(), Vec::<erpx_ui::NavItem>::new())
        );
        let expired = erpx_ui::NavGrant::new(Vec::new(), true, Some(999));
        assert_eq!(
            shown_screens(&Some(scope.clone()), &expired, "acme", 1000, Vec::new()),
            (remedy.clone(), Vec::<erpx_ui::NavItem>::new())
        );
        let live = erpx_ui::NavGrant::live(Vec::new());
        let (shown, extra) = shown_screens(&Some(scope), &live, "acme", 1000, Vec::new());
        assert_eq!(shown.len(), 40);
        assert!(shown.contains(&Screen::WorkspaceChoice));
        assert!(shown.contains(&Screen::RoleChoice));
        assert!(extra.is_empty());
    }

    #[test]
    fn shown_screens_merge_only_authorized_supplementary_pages() {
        let entry = || {
            erpx_ui::SupplementaryEntry::new(
                "shift-record",
                "Shift record",
                "/holdings/acme/ext/shift-record",
                true,
                None,
            )
            .with_roles(vec!["manager".to_owned()])
        };
        let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope");
        let live = erpx_ui::NavGrant::live(Vec::new());
        let (shown, extra) =
            shown_screens(&Some(scope.clone()), &live, "acme", 1000, vec![entry()]);
        assert_eq!(shown.len(), 40);
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].id(), "shift-record");
        assert_eq!(extra[0].href(), "/holdings/acme/ext/shift-record");
        let other = erpx_ui::NavScope::new("u-2", "co-acme", Some("bangkok".to_owned()), "viewer")
            .expect("other scope");
        let (shown, extra) = shown_screens(&Some(other), &live, "acme", 1000, vec![entry()]);
        assert_eq!(shown.len(), 40);
        assert!(extra.is_empty());
    }

    #[test]
    fn supplementary_entries_carry_published_approval_without_invented_roles() {
        let page = |menu_id: &str, id: &str, title: &str, route: &str| {
            erpx_apps_product_ui::port::PublishedWorkspacePage {
                menu_id: menu_id.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
                route: route.to_owned(),
                approved: true,
            }
        };
        let pages = vec![
            page("shift-record", "page-main", "Main", "ext/shift-record"),
            page("shift-record", "page-extra", "Extra", "/ext/shift-extra"),
            page("leave-record", "page-main", "Leave", "ext/leave-record"),
        ];
        let entries = supplementary_entries("acme", &pages);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].id(), "shift-record:page-main");
        assert_eq!(entries[0].label(), "Main");
        assert_eq!(entries[0].href(), "/holdings/acme/ext/shift-record");
        assert!(entries[0].roles().is_empty());
        assert!(entries[0].permission().is_none());
        assert!(entries[0].approved());
        assert_eq!(entries[1].href(), "/holdings/acme/ext/shift-extra");
        assert_eq!(entries[2].id(), "leave-record:page-main");
        let live = erpx_ui::NavGrant::live(Vec::new());
        for role in ["manager", "viewer"] {
            let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), role)
                .expect("scope");
            let (shown, extra) = shown_screens(
                &Some(scope),
                &live,
                "acme",
                1000,
                supplementary_entries("acme", &pages),
            );
            assert_eq!(shown.len(), 40);
            assert_eq!(extra.len(), 3);
            assert_eq!(extra[0].href(), "/holdings/acme/ext/shift-record");
        }
    }

    #[test]
    fn supplementary_entries_skip_unapproved_colliding_and_authority_pages() {
        let page = |menu_id: &str, id: &str, title: &str, route: &str, approved: bool| {
            erpx_apps_product_ui::port::PublishedWorkspacePage {
                menu_id: menu_id.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
                route: route.to_owned(),
                approved,
            }
        };
        let pages = vec![
            page(
                "shift-record",
                "page-main",
                "Main",
                "ext/shift-record",
                true,
            ),
            page(
                "other-record",
                "page-main",
                "Copy",
                "ext/shift-record",
                true,
            ),
            page(
                "shift-record",
                "page-main",
                "Again",
                "ext/other-route",
                true,
            ),
            page("secret-record", "page-main", "Secret", "../secret", true),
            page("posts-record", "page-main", "Posts", "posts", true),
            page("post-record", "page-main", "Post", "posts/post-9", true),
            page(
                "evil-record",
                "page-main",
                "Evil",
                "ext/evil?company=other",
                true,
            ),
            page("draft-record", "page-main", "Draft", "ext/draft", false),
            page("blank-record", "page-main", "  ", "ext/blank", true),
            page("padded-record", "page-main", " Padded", "ext/padded", true),
            page(
                "long-record",
                "page-main",
                &"x".repeat(129),
                "ext/long",
                true,
            ),
        ];
        let entries = supplementary_entries("acme", &pages);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id(), "shift-record:page-main");
        assert_eq!(entries[0].href(), "/holdings/acme/ext/shift-record");
        assert!(supplementary_entries("acme", &[]).is_empty());
        assert!(supplementary_entries("", &pages).is_empty());
    }

    #[test]
    fn supplementary_entries_keep_valid_staff_task_record_links() {
        let page = |menu_id: &str, id: &str, title: &str, route: &str, approved: bool| {
            erpx_apps_product_ui::port::PublishedWorkspacePage {
                menu_id: menu_id.to_owned(),
                id: id.to_owned(),
                title: title.to_owned(),
                route: route.to_owned(),
                approved,
            }
        };
        let pages = vec![
            page(
                "staff-task",
                "page-main",
                "Task",
                "projects-routines/tasks/t1",
                true,
            ),
            page(
                "staff-task",
                "page-overview",
                "Task overview",
                "projects-routines/tasks/t1/overview",
                true,
            ),
            page(
                "staff-task",
                "page-section",
                "Task section",
                "projects-routines/tasks/t2?recordSection=overview",
                true,
            ),
            page("ext-record", "page-main", "Ext", "ext/shift-record", true),
        ];
        let entries = supplementary_entries("acme", &pages);
        assert_eq!(entries.len(), 4);
        assert_eq!(entries[0].id(), "staff-task:page-main");
        assert_eq!(
            entries[0].href(),
            "/holdings/acme/projects-routines/tasks/t1"
        );
        assert_eq!(
            entries[1].href(),
            "/holdings/acme/projects-routines/tasks/t1/overview"
        );
        assert_eq!(
            entries[2].href(),
            "/holdings/acme/projects-routines/tasks/t2?recordSection=overview"
        );
        let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope");
        let live = erpx_ui::NavGrant::live(Vec::new());
        let (shown, extra) = shown_screens(
            &Some(scope.clone()),
            &live,
            "acme",
            1000,
            supplementary_entries("acme", &pages),
        );
        assert_eq!(shown.len(), 40);
        assert_eq!(extra.len(), 4);
        assert!(extra
            .iter()
            .any(|item| item.href() == "/holdings/acme/projects-routines/tasks/t1"));
        assert!(extra
            .iter()
            .any(|item| item.href() == "/holdings/acme/projects-routines/tasks/t1/overview"));
        let (_, extra) = shown_screens(
            &Some(scope.clone()),
            &erpx_ui::NavGrant::dead(),
            "acme",
            1000,
            supplementary_entries("acme", &pages),
        );
        assert!(extra.is_empty());
        let denied = erpx_ui::SupplementaryEntry::new(
            "staff-task:page-main",
            "Task",
            "/holdings/acme/projects-routines/tasks/t1?companyId=co-other",
            true,
            None,
        );
        let (_, extra) = shown_screens(&Some(scope), &live, "acme", 1000, vec![denied]);
        assert!(extra.is_empty());
        let invalid = vec![
            page(
                "staff-task",
                "page-new",
                "New",
                "projects-routines/tasks/new",
                true,
            ),
            page(
                "staff-task",
                "page-history",
                "History",
                "projects-routines/tasks/t1/history",
                true,
            ),
            page(
                "staff-task",
                "page-subpath",
                "Subpath",
                "projects-routines/tasks/t1/new",
                true,
            ),
            page(
                "staff-task",
                "page-extra",
                "Extra",
                "projects-routines/tasks/t1/overview/extra",
                true,
            ),
            page(
                "staff-task",
                "page-authority",
                "Authority",
                "projects-routines/tasks/t1?companyId=co-other",
                true,
            ),
            page(
                "staff-task",
                "page-token",
                "Token",
                "projects-routines/tasks/t1?token=x",
                true,
            ),
            page(
                "staff-task",
                "page-slash",
                "Slash",
                "projects-routines/tasks/a%2Fb",
                true,
            ),
            page(
                "staff-task",
                "page-pct",
                "Pct",
                "projects-routines/tasks/a%25b",
                true,
            ),
            page(
                "staff-task",
                "page-draft",
                "Draft",
                "projects-routines/tasks/t1",
                false,
            ),
        ];
        assert!(supplementary_entries("acme", &invalid).is_empty());
    }

    #[test]
    fn shown_screens_reject_colliding_extras_individually() {
        let entry = |id: &str, label: &str, href: &str, approved: bool, expires: Option<i64>| {
            erpx_ui::SupplementaryEntry::new(id, label, href, approved, expires)
        };
        let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope");
        let live = erpx_ui::NavGrant::live(Vec::new());
        let (shown, extra) = shown_screens(
            &Some(scope),
            &live,
            "acme",
            1000,
            vec![
                entry(
                    "apps-home",
                    "Copy home",
                    "/holdings/acme/ext/copy",
                    true,
                    None,
                ),
                entry("core-href", "Core href", "/apps/acme/apps-home", true, None),
                entry("draft", "Draft", "/holdings/acme/ext/draft", false, None),
                entry(
                    "stale",
                    "Stale",
                    "/holdings/acme/ext/stale",
                    true,
                    Some(999),
                ),
                entry("unsafe", "Unsafe", "/holdings/acme/ext/a b", true, None),
                entry(
                    "shift-record:page-main",
                    "Main",
                    "/holdings/acme/ext/shift-record",
                    true,
                    None,
                ),
                entry(
                    "shift-record:page-copy",
                    "Copy",
                    "/holdings/acme/ext/shift-record",
                    true,
                    None,
                ),
            ],
        );
        assert_eq!(shown.len(), 40);
        assert!(shown.contains(&Screen::Home));
        assert!(shown.contains(&Screen::Posts));
        assert_eq!(extra.len(), 1);
        assert_eq!(extra[0].id(), "shift-record:page-main");
        assert_eq!(extra[0].href(), "/holdings/acme/ext/shift-record");
    }

    #[test]
    fn extra_still_shown_revalidates_scope_grant_and_pages() {
        let page = erpx_apps_product_ui::port::PublishedWorkspacePage {
            menu_id: "shift-record".to_owned(),
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            approved: true,
        };
        let item = erpx_ui::NavItem::new(
            "shift-record:page-main",
            "Main",
            "/holdings/acme/ext/shift-record",
        );
        let scope = erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope");
        let live = erpx_ui::NavGrant::live(Vec::new());
        assert!(extra_still_shown(
            &item,
            &Some(scope.clone()),
            &live,
            "acme",
            &[page.clone()],
            1000
        ));
        assert!(!extra_still_shown(
            &item,
            &Some(scope.clone()),
            &erpx_ui::NavGrant::dead(),
            "acme",
            &[page.clone()],
            1000
        ));
        let expired = erpx_ui::NavGrant::new(Vec::new(), true, Some(999));
        assert!(!extra_still_shown(
            &item,
            &Some(scope.clone()),
            &expired,
            "acme",
            &[page.clone()],
            1000
        ));
        assert!(!extra_still_shown(
            &item,
            &None,
            &live,
            "acme",
            &[page.clone()],
            1000
        ));
        assert!(!extra_still_shown(
            &item,
            &Some(scope.clone()),
            &live,
            "acme",
            &[],
            1000
        ));
        let moved = erpx_ui::NavItem::new(
            "shift-record:page-main",
            "Main",
            "/holdings/acme/ext/changed",
        );
        assert!(!extra_still_shown(
            &moved,
            &Some(scope),
            &live,
            "acme",
            &[page],
            1000
        ));
    }

    #[test]
    fn extras_refresh_stamp_and_click_guard_are_wired() {
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains(
            "let pages_key = (Some(scope.clone()), nav_scope.clone(), nav_grant.clone());"
        ));
        assert!(mount.contains("let _seen_epoch = pages_epoch.read();"));
        assert!(mount.contains("Some((stamp, pages)) if stamp == pages_key => pages"));
        assert!(mount.contains("supplementary_entries(&slug, &fetched_pages)"));
        assert!(mount.contains("evt.prevent_default();"));
        assert!(mount.contains("stamp != fresh_stamp"));
        assert!(mount.contains("extra_still_shown("));
        let entries_at = source.find("fn supplementary_entries(").expect("entries");
        let entries_end = entries_at
            + source[entries_at..]
                .find("fn extra_still_shown(")
                .expect("click helper");
        let entries_src = &source[entries_at..entries_end];
        assert!(entries_src.contains("page.approved"));
        assert!(!entries_src.contains("with_roles"));
        assert!(!entries_src.contains("scope.role()"));
    }

    #[test]
    fn live_nav_revokes_on_company_branch_and_expiry_changes() {
        let now = 1_700_000_000_000;
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("bangkok".to_owned()), None)
                .expect("context");
        let work = |company: &str, branch: &str, role: Option<String>, expires: i64| {
            erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                role,
                Some(branch.to_owned()),
                None,
                Some(expires),
            )
            .with_user_id(Some("u-1".to_owned()))
            .with_company(
                Some(company.to_owned()),
                Some("acme".to_owned()),
                Some("Acme Co".to_owned()),
            )
        };
        let (scope, grant) = live_nav(
            Some(&work(
                "co-acme",
                "bangkok",
                Some("manager".to_owned()),
                now + 60_000,
            )),
            &context,
            now,
        );
        let scope = scope.expect("live scope");
        assert_eq!(scope.user(), "u-1");
        assert_eq!(scope.company(), "co-acme");
        assert_eq!(scope.branch(), Some("bangkok"));
        assert_eq!(scope.role(), "manager");
        assert!(grant.is_live(now));
        assert!(!grant.is_live(now + 60_000));
        let (scope, grant) = live_nav(
            Some(&work(
                "co-other",
                "bangkok",
                Some("manager".to_owned()),
                now + 60_000,
            )),
            &context,
            now,
        );
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
        let (scope, grant) = live_nav(
            Some(&work(
                "co-acme",
                "north",
                Some("manager".to_owned()),
                now + 60_000,
            )),
            &context,
            now,
        );
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
        let (_, grant) = live_nav(
            Some(&work(
                "co-acme",
                "bangkok",
                Some("manager".to_owned()),
                now - 1,
            )),
            &context,
            now,
        );
        assert!(!grant.is_live(now));
        let (scope, grant) = live_nav(
            Some(&work("co-acme", "bangkok", None, now + 60_000)),
            &context,
            now,
        );
        let scope = scope.expect("scope");
        assert_eq!(scope.user(), "u-1");
        assert_eq!(scope.company(), "co-acme");
        assert_eq!(scope.branch(), Some("bangkok"));
        assert_eq!(scope.role(), "as-7");
        assert!(grant.is_live(now));
    }

    #[test]
    fn sparse_work_branch_denies_fallback_filled_context() {
        let now = 1_700_000_000_000;
        let sparse =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("bangkok".to_owned()), None)
                .expect("context");
        let resolved = crate::select::resolve_context(Some(sparse), Some(fallback), false)
            .expect("resolved")
            .expect("resolved");
        assert_eq!(resolved.branch(), Some("bangkok"));
        let work = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("manager".to_owned()),
            None,
            None,
            Some(now + 60_000),
        )
        .with_user_id(Some("u-1".to_owned()))
        .with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Co".to_owned()),
        );
        let (scope, grant) = live_nav_proven(Some(&work), &resolved, false, now);
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
        let (scope, grant) = live_nav(Some(&work), &resolved, now);
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
    }

    #[test]
    fn canonical_live_branch_proves_sparse_work_navigation() {
        let now = 1_700_000_000_000;
        let canonical =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("bangkok".to_owned()), None)
                .expect("context");
        let sparse_work = |company: &str| {
            erpx_client::WorkContext::new(
                true,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some("manager".to_owned()),
                None,
                None,
                Some(now + 60_000),
            )
            .with_user_id(Some("u-1".to_owned()))
            .with_company(
                Some(company.to_owned()),
                Some("acme".to_owned()),
                Some("Acme Co".to_owned()),
            )
        };
        let work = sparse_work("co-acme");
        let (scope, grant) = live_nav_proven(Some(&work), &canonical, true, now);
        let scope = scope.expect("canonical scope");
        assert_eq!(scope.user(), "u-1");
        assert_eq!(scope.company(), "co-acme");
        assert_eq!(scope.branch(), Some("bangkok"));
        assert_eq!(scope.role(), "manager");
        assert!(grant.is_live(now));
        let (scope, grant) = live_nav_proven(Some(&work), &canonical, false, now);
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
        let other = sparse_work("co-other");
        let (scope, grant) = live_nav_proven(Some(&other), &canonical, true, now);
        assert!(scope.is_none());
        assert!(!grant.is_live(now));
    }

    #[test]
    fn real_link_available_only_with_live_work_and_revoked_on_expiry_or_mismatch() {
        let now = 1_700_000_000_000;
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("bangkok".to_owned()), None)
                .expect("context");
        let work = |company: &str, valid: bool, expires: i64| {
            erpx_client::WorkContext::new(
                valid,
                vec!["payroll.read".to_owned()],
                Vec::new(),
                Some("manager".to_owned()),
                Some("bangkok".to_owned()),
                None,
                Some(expires),
            )
            .with_user_id(Some("u-1".to_owned()))
            .with_company(
                Some(company.to_owned()),
                Some("acme".to_owned()),
                Some("Acme Co".to_owned()),
            )
        };
        let effective = |work: Option<&erpx_client::WorkContext>| {
            let (scope, grant) = live_nav(work, &context, now);
            let entry = entry_for("acme", Some("/apps/acme/post/p1".to_owned()));
            let entry = if matches!(entry, Entry::Link(_)) && !grant.is_live(now) {
                Entry::Unavailable
            } else {
                entry
            };
            (entry, scope, grant)
        };
        let live_work = work("co-acme", true, now + 60_000);
        let (entry, scope, grant) = effective(Some(&live_work));
        assert_eq!(entry, Entry::Link(Link::Post("p1".to_owned())));
        assert!(scope.is_some());
        assert!(grant.is_live(now));
        assert_eq!(
            effective(None).0,
            Entry::Unavailable,
            "fallback without live work must deny the link"
        );
        assert_eq!(
            effective(Some(&work("co-acme", true, now - 1))).0,
            Entry::Unavailable,
            "expired work must revoke the link"
        );
        let (_, grant) = live_nav(Some(&work("co-acme", true, now - 1)), &context, now);
        assert!(!grant.is_live(now));
        assert_eq!(
            effective(Some(&work("co-other", true, now + 60_000))).0,
            Entry::Unavailable,
            "company mismatch must revoke the link"
        );
        assert_eq!(
            effective(Some(&work("co-acme", false, now + 60_000))).0,
            Entry::Unavailable,
            "invalid work must revoke the link"
        );
    }

    #[test]
    fn revoked_shell_keeps_recovery_without_auto_open() {
        let source = include_str!("apps.rs");
        let choice_at = source.find("fn RoleChoiceView").expect("chooser");
        let confirm_at = source.find("fn RoleConfirmView").expect("confirm");
        let chooser = &source[choice_at..confirm_at];
        assert!(chooser.contains("roles_revoked(list, &company)"));
        assert!(!chooser.contains("list.company.is_empty()"));
        let ws_at = source.find("fn WorkspaceChoiceView").expect("workspace");
        let gate_at = source.find("fn live_nav").expect("live nav");
        let ws = &source[ws_at..gate_at];
        assert!(ws.contains("recovery_choices(choices)"));
        assert!(ws.contains("visible_choices(choices, inner_scope, &grant, now_ms)"));
        let down_at = source.find("Record link unavailable").expect("unavailable");
        let down = &source[down_at..down_at + 600];
        assert!(down.contains("Choose a workspace or work role"));
    }

    #[test]
    fn back_forward_route_tick_follows_entry_changes_without_repetitive_reset() {
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        assert_eq!(
            follow(
                &Entry::Link(Link::Post("p1".to_owned())),
                &Entry::Link(Link::Post("p1".to_owned()))
            ),
            None
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Post("p1".to_owned())),
                &Entry::Link(Link::Post("p2".to_owned()))
            ),
            Some((Screen::Post, Some(Link::Post("p2".to_owned()))))
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Executive("e1".to_owned(), "overview")),
                &Entry::Link(Link::Executive("e2".to_owned(), "overview"))
            ),
            Some((
                Screen::ExecutiveRecord,
                Some(Link::Executive("e2".to_owned(), "overview"))
            ))
        );
        assert_eq!(
            follow(
                &Entry::Link(Link::Post("p1".to_owned())),
                &Entry::Link(Link::Notice("n1".to_owned()))
            ),
            Some((Screen::Notice, Some(Link::Notice("n1".to_owned()))))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::Plan("2026-09-26".to_owned()))
            ),
            Some((Screen::DailyPlan, Some(Link::Plan("2026-09-26".to_owned()))))
        );
        assert_eq!(
            follow(&Entry::Link(Link::Handbook("h1".to_owned())), &Entry::Nav),
            Some((Screen::Home, None))
        );
        assert_eq!(follow(&Entry::Nav, &Entry::Unavailable), None);
        assert_eq!(
            follow(
                &Entry::Link(Link::Team("t1".to_owned())),
                &Entry::Unavailable
            ),
            None
        );
        let source = include_str!("apps.rs");
        let start = source.find("pub fn AppsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let hook = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(hook < gate_at);
        assert!(!mount.contains("watch_popstate"));
        assert!(mount.contains("let mut nav_effect = use_effect"));
        assert!(mount.contains("seen_entry.read().clone() != entry"));
        assert!(mount.contains("nav_effect.mark_dirty()"));
    }

    #[test]
    fn product_search_selects_supported_sections_and_denies_the_rest() {
        use crate::select::{product_from_search, Product};
        let supported = [
            ("finance", Product::Finance),
            ("sales", Product::Sales),
            ("crm", Product::Crm),
            ("support", Product::Support),
            ("procurement", Product::Supply),
            ("quality", Product::Quality),
            ("legal", Product::Legal),
            ("identity_access", Product::It),
            ("customer_360", Product::Customer),
            ("assets", Product::Assets),
            ("manufacturing", Product::Manufacturing),
            ("projects", Product::Projects),
            ("learning", Product::Learn),
            ("talent", Product::Recruit),
            ("field_service", Product::Service),
            ("agent", Product::Agent),
            ("collaboration", Product::Apps),
            ("pms", Product::Pms),
            ("pos", Product::Pos),
            ("benefits", Product::People),
            ("customer_authority", Product::Sales),
            ("marketing", Product::Sales),
            ("manage_erpx", Product::Admin),
            ("ecommerce", Product::Sales),
            ("inventory", Product::Supply),
            ("maintenance", Product::Assets),
            ("planning", Product::Manufacturing),
            ("brand", Product::Admin),
            ("commercial", Product::Admin),
            ("platform_administration", Product::Admin),
            ("organization", Product::Admin),
            ("operations", Product::Admin),
        ];
        let uncovered: [&str; 0] = [];
        assert_eq!(supported.len() + uncovered.len(), 32);
        for (section, product) in supported {
            assert_eq!(
                product_from_search(&format!("?product={section}")),
                Some(product),
                "{section}"
            );
            assert_eq!(
                product_from_search(&format!("?product={}", product.slug())),
                Some(product),
                "{section}"
            );
        }
        for section in uncovered {
            assert_eq!(
                product_from_search(&format!("?product={section}")),
                None,
                "{section}"
            );
        }
        for search in [
            "?product=Identity_Access",
            "?product=PROCUREMENT",
            "?product=customer360",
            "?product=identity-access",
            "?product=field-service",
            "?product=Brand",
            "?product=Commercial",
            "?product=commercials",
            "?product=Ecommerce",
            "?product=ecommerces",
            "?product=Inventory",
            "?product=inventories",
            "?product=Maintenance",
            "?product=maintenances",
            "?product=Planning",
            "?product=planning&product=planning",
            "?product=Platform_Administration",
            "?product=platform-administration",
            "?product=Customer_Authority",
            "?product=customer_authority&product=customer_authority",
            "?product=Marketing",
            "?product=marketing&product=marketing",
            "?product=Manage_Erpx",
            "?product=manage-erpx",
            "?product=manage_erpx&product=manage_erpx",
            "?product=Organization",
            "?product=organizations",
            "?product=organization&product=organization",
            "?product=Operations",
            "?product=operations%20",
            "?product=operations&product=operations",
            "?product=finance&prod%75ct=sales",
            "?prod%75ct=finance",
            "?product=identity_access&product=finance",
            "?product",
            "?product=",
            "?company=evil&role=admin",
        ] {
            assert_eq!(product_from_search(search), None, "{search:?}");
        }
    }
}
