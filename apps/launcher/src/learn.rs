use std::sync::Arc;

use dioxus::prelude::*;
use erpx_learn_product_ui::{
    record_section, AssignmentList, AssignmentRecordPaneSection, AssignmentRecordSection,
    BytesTransport, CourseList, CourseRecordPaneSection, CourseRecordSection, HttpLearnPort,
    LearnGuard, LearnIndex,
    LearnPort, LearnerRecord,
    LearnerSettings, MineList,
};

use crate::role_choice::{
    CHANGED, FAIL, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleOption, RolePort, RoleWrap, go,
    launch_path, pick_still_valid, reentry_path, role_query, roles_revoked, visible_options,
};
use crate::select::{gate, Gate};

const CSS: &str = include_str!("../../../products/learn/ui-dioxus/src/learn.css");

#[derive(Clone)]
struct Port(Arc<dyn LearnPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct LearnBytes {
    base: String,
}

fn upload_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = char::from(*bytes.get(index + 1)?).to_digit(16)?;
            let lo = char::from(*bytes.get(index + 2)?).to_digit(16)?;
            out.push((hi * 16 + lo) as u8);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn upload_segment_ok(segment: &str) -> bool {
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
        let Some(next) = upload_decode(&decoded) else {
            return false;
        };
        if next == decoded {
            return true;
        }
        decoded = next;
    }
    false
}

fn learn_upload_ok(base: &str, url: &str) -> bool {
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
        && rest.split('/').skip(1).all(upload_segment_ok)
}

fn learn_bytes(base: String) -> Arc<dyn BytesTransport> {
    Arc::new(LearnBytes { base })
}

#[cfg(target_arch = "wasm32")]
impl BytesTransport for LearnBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !learn_upload_ok(&self.base, url) {
            return Err("document upload URL refused".to_owned());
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
impl BytesTransport for LearnBytes {
    fn put_bytes(
        &self,
        url: &str,
        _headers: &[(String, String)],
        _body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !learn_upload_ok(&self.base, url) {
            return Err("document upload URL refused".to_owned());
        }
        Err("document upload unavailable on this client".to_owned())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Courses,
    Course,
    Assignments,
    Assignment,
    Mine,
    Settings,
    Learner,
    RoleChoice,
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Courses,
            Screen::Course,
            Screen::Assignments,
            Screen::Assignment,
            Screen::Mine,
            Screen::Settings,
            Screen::Learner,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "learn-home",
            Screen::Courses => "learn-courses",
            Screen::Course => "learn-course",
            Screen::Assignments => "learn-assignments",
            Screen::Assignment => "learn-assignment",
            Screen::Mine => "learn-mine",
            Screen::Settings => "learn-settings",
            Screen::Learner => "learn-learner",
            Screen::RoleChoice => "learn-role-choice",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Courses => "Courses",
            Screen::Course => "Course",
            Screen::Assignments => "Assignments",
            Screen::Assignment => "Assignment",
            Screen::Mine => "Mine",
            Screen::Settings => "Learner settings",
            Screen::Learner => "Learner",
            Screen::RoleChoice => "Work role",
        }
    }
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()
        && text != "."
        && text != ".."
        && text.chars().count() <= 200
        && !text.contains('%')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '?' || ch == '#'))
    .then(|| text.to_owned())
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn scope_len(parts: &[&str]) -> Option<usize> {
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let rest = &parts[3..];
    let mut used = 0;
    if rest.first() == Some(&"branches") {
        if rest.len() < 2 || !slug_ok(rest[1]) {
            return None;
        }
        used = 2;
        if rest.get(2) == Some(&"departments") {
            if rest.len() < 4 || !slug_ok(rest[3]) {
                return None;
            }
            used = 4;
        }
    } else if rest.first() == Some(&"departments") {
        if rest.len() < 2 || !slug_ok(rest[1]) {
            return None;
        }
        used = 2;
    }
    Some(used)
}

fn path_slug(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if launch_path_ok(path) {
        let query = raw
            .split('#')
            .next()
            .unwrap_or_default()
            .split_once('?')
            .map(|(_, query)| query);
        let (_, next) = launch_params(query)?;
        if !erpx_ui::valid_return_path(&next) {
            return None;
        }
        let next_path = next.split(['?', '#']).next().unwrap_or_default();
        let parts: Vec<&str> = next_path.split('/').collect();
        return if parts.len() >= 3 && parts[0].is_empty() && parts[1] == "holdings" {
            slug_ok(parts[2]).then(|| parts[2].to_owned())
        } else {
            None
        };
    }
    if holdings_launch_ok(path) {
        let parts: Vec<&str> = path.split('/').collect();
        return Some(parts[2].to_owned());
    }
    let raw_parts: Vec<&str> = path.split('/').collect();
    let parts: Vec<&str> = match scope_len(&raw_parts) {
        Some(used) if used > 0 => {
            let mut stripped: Vec<&str> = raw_parts[..3].to_vec();
            stripped.extend_from_slice(&raw_parts[3 + used..]);
            stripped
        }
        _ => raw_parts,
    };
    if parts.len() >= 3 && parts[0].is_empty() && parts[1] == "learn" {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 7
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "records"
        && parts[6] == "learning_course"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "assignments"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() == 5
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "courses"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "mine"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 8
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "@record"
        && parts[4] == "knowledge"
        && parts[5] == "learning"
        && parts[6] == "records"
        && parts[7] == "learning_course"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 7
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "@record"
        && parts[4] == "knowledge"
        && parts[5] == "learning"
        && parts[6] == "assignments"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "knowledge"
        && parts[4] == "learning"
        && parts[5] == "settings"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 7
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "@record"
        && parts[4] == "knowledge"
        && parts[5] == "learning"
        && parts[6] == "settings"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    None
}

fn holding_slug(mounted: &str, raw: Option<&str>) -> Option<String> {
    let from_path = raw.and_then(path_slug);
    if slug_ok(mounted) {
        return (from_path.is_none() || from_path.as_deref() == Some(mounted))
            .then(|| mounted.to_owned());
    }
    from_path
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Course(String, &'static str),
    CoursePane(String, &'static str),
    Assignment(String, &'static str),
    AssignmentPane(String, &'static str),
    Learner(String),
    RoleChoice(RoleEntry),
}

fn assignment_section(section: &str) -> Option<&'static str> {
    record_section(Some(section)).filter(|_| !section.is_empty())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Tab(Screen, Option<String>),
    Link(Link),
    Unavailable,
}

fn pct(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let digit = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = digit(*bytes.get(index + 1)?)?;
            let lo = digit(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn learner_sel(query: Option<&str>) -> Option<Option<String>> {
    let mut account = false;
    let mut person: Option<String> = None;
    for pair in query.unwrap_or_default().split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let key = pct(key).unwrap_or_default();
        match key.as_str() {
            "accountId" => {
                if account {
                    return None;
                }
                account = true;
                clean_id(&pct(value)?)?;
            }
            "personId" => {
                if person.is_some() {
                    return None;
                }
                person = Some(clean_id(&pct(value)?)?);
            }
            _ => {}
        }
    }
    Some(person)
}

fn learner_query_ok(query: Option<&str>, id: &str) -> bool {
    match learner_sel(query) {
        Some(Some(selected)) => selected == id,
        Some(None) => true,
        None => false,
    }
}

fn bare_tab(query: Option<&str>) -> Screen {
    let mut views = 0;
    let mut mine = false;
    for pair in query.unwrap_or_default().split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if pct(key).unwrap_or_default() == "view" {
            views += 1;
            mine = pct(value).unwrap_or_default() == "mine";
        }
    }
    if views == 1 && mine {
        Screen::Mine
    } else {
        Screen::Courses
    }
}

fn preserved_query(query: Option<&str>) -> Option<String> {
    let kept: Vec<&str> = query
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or_default();
            let key = pct(key).unwrap_or_default();
            key != "view" && key != "section"
        })
        .collect();
    (!kept.is_empty()).then(|| kept.join("&"))
}

fn tab_search(query: Option<&str>) -> Option<String> {
    let mut found: Option<String> = None;
    let mut seen = false;
    for pair in query.unwrap_or_default().split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        if pct(key).unwrap_or_default() == "q" {
            if seen {
                return None;
            }
            seen = true;
            found = Some(pct(value)?);
        }
    }
    found
}

fn settings_entry(query: Option<&str>) -> Entry {
    match learner_sel(query) {
        Some(Some(id)) => Entry::Link(Link::Learner(id)),
        Some(None) => Entry::Tab(Screen::Settings, preserved_query(query)),
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_course(slug: &str, raw: &str) -> Entry {
    if !erpx_ui::valid_return_path(raw) {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) {
        return Entry::Unavailable;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let at = usize::from(parts.get(3) == Some(&"@record"));
    let len_ok = parts.len() == 8 + at || parts.len() == 9 + at;
    if !len_ok
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3 + at] != "knowledge"
        || parts[4 + at] != "learning"
        || parts[5 + at] != "records"
        || parts[6 + at] != "learning_course"
    {
        return Entry::Unavailable;
    }
    let id = parts[7 + at];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 8 + at {
        "overview"
    } else {
        match record_section(Some(parts[8 + at])).filter(|_| !parts[8 + at].is_empty()) {
            Some(section) => section,
            None => return Entry::Unavailable,
        }
    };
    if at == 1 {
        Entry::Link(Link::CoursePane(id.to_owned(), section))
    } else {
        Entry::Link(Link::Course(id.to_owned(), section))
    }
}

fn entry_for_holding_assignment(slug: &str, raw: &str) -> Entry {
    if !erpx_ui::valid_return_path(raw) {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) {
        return Entry::Unavailable;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    let at = usize::from(parts.get(3) == Some(&"@record"));
    let len_ok = parts.len() == 7 + at || parts.len() == 8 + at;
    if !len_ok
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3 + at] != "knowledge"
        || parts[4 + at] != "learning"
        || parts[5 + at] != "assignments"
    {
        return Entry::Unavailable;
    }
    let id = parts[6 + at];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 7 + at {
        "overview"
    } else {
        match assignment_section(parts[7 + at]) {
            Some(section) => section,
            None => return Entry::Unavailable,
        }
    };
    if at == 1 {
        Entry::Link(Link::AssignmentPane(id.to_owned(), section))
    } else {
        Entry::Link(Link::Assignment(id.to_owned(), section))
    }
}

fn entry_for_holding_learner_settings(slug: &str, raw: &str) -> Entry {
    if !erpx_ui::valid_return_path(raw) {
        return Entry::Unavailable;
    }
    if !crate::select::record_section_query_ok(raw, &["overview"]) {
        return Entry::Unavailable;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    let parts: Vec<&str> = path.split('/').collect();
    let at = usize::from(parts.get(3) == Some(&"@record"));
    let len_ok = parts.len() == 6 + at || parts.len() == 7 + at || parts.len() == 8 + at;
    if !len_ok
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts[2] != slug
        || parts[3 + at] != "knowledge"
        || parts[4 + at] != "learning"
        || parts[5 + at] != "settings"
    {
        return Entry::Unavailable;
    }
    if parts.len() == 6 + at {
        return settings_entry(query);
    }
    if parts[6 + at] != "learners" {
        return Entry::Unavailable;
    }
    if parts.len() == 7 + at {
        return settings_entry(query);
    }
    let id = parts[7 + at];
    if id.trim() != id || clean_id(id).is_none() || !learner_query_ok(query, id) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Learner(id.to_owned()))
}

fn launch_path_ok(path: &str) -> bool {
    matches!(path, "/launch" | "/dom/launch" | "/blitz/launch")
}

fn holdings_launch_ok(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.len() >= 4
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && slug_ok(parts[2])
        && matches!(
            scope_len(&parts),
            Some(used) if parts.len() == 4 + used && parts[3 + used] == "launch"
        )
}

fn launch_params(query: Option<&str>) -> Option<(String, String)> {
    let query = query?;
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct(key).unwrap_or_default();
        match key.as_str() {
            "companyId" => {
                if company.is_some() {
                    return None;
                }
                company = Some(pct(value)?);
            }
            "next" => {
                if next.is_some() {
                    return None;
                }
                next = Some(pct(value)?);
            }
            _ => {}
        }
    }
    match (company, next) {
        (Some(company), Some(next)) => Some((company, next)),
        _ => None,
    }
}

fn launch_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn launch_company(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if !launch_path_ok(path) && !holdings_launch_ok(path) {
        return None;
    }
    let (company, _) = launch_params(query)?;
    launch_company_ok(&company).then_some(company)
}

fn launch_recovery(
    slug: &str,
    raw: Option<&str>,
    signed: &str,
    entry: &Entry,
) -> Option<RoleEntry> {
    if *entry == Entry::Unavailable {
        return None;
    }
    let company = launch_company(raw)?;
    if company == signed {
        return None;
    }
    let raw = raw?;
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query);
    let (params_company, next) = launch_params(query)?;
    if params_company != company || next.split('/').nth(2) != Some(slug) {
        return None;
    }
    reentry_path(&company, &next)?;
    Some(RoleEntry {
        company,
        next,
        changed: true,
    })
}

fn launch_entry(slug: &str, query: Option<&str>) -> Entry {
    let Some((company, next)) = launch_params(query) else {
        return Entry::Unavailable;
    };
    if !launch_company_ok(&company)
        || next.chars().count() > 2000
        || !erpx_ui::valid_return_path(&next)
    {
        return Entry::Unavailable;
    }
    let head = next.split('#').next().unwrap_or_default();
    let npath = head.split('?').next().unwrap_or_default();
    let suffix = &head[npath.len()..];
    let parts: Vec<&str> = npath.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let mut rest = &parts[3..];
    for scope in ["branches", "departments"] {
        if rest.first() == Some(&scope) {
            if rest.len() < 2 || !slug_ok(rest[1]) {
                return Entry::Unavailable;
            }
            rest = &rest[2..];
        }
    }
    if rest.is_empty() {
        return Entry::Unavailable;
    }
    let at = usize::from(rest.first() == Some(&"@record"));
    let dest = &rest[at..];
    let learn_dest = dest.len() >= 2 && dest[0] == "knowledge" && dest[1] == "learning";
    let product_entry = dest.len() == 1 && dest[0] == "product-entry";
    let entry_dest = product_entry || (dest.len() == 1 && dest[0] == "choose-work-role");
    if !learn_dest && !entry_dest {
        return Entry::Unavailable;
    }
    let id_at = if dest.get(2) == Some(&"assignments") {
        Some(3)
    } else if dest.get(2) == Some(&"records") && dest.get(3) == Some(&"learning_course") {
        Some(4)
    } else if dest.get(2) == Some(&"settings") && dest.get(3) == Some(&"learners") {
        Some(4)
    } else {
        None
    };
    if dest
        .iter()
        .enumerate()
        .any(|(index, segment)| *segment == "launch" && Some(index) != id_at)
    {
        return Entry::Unavailable;
    }
    let normalized = format!("/holdings/{slug}/{}{suffix}", rest.join("/"));
    match entry_for(slug, Some(normalized)) {
        Entry::Nav if learn_dest || product_entry => Entry::Nav,
        Entry::Nav => Entry::Unavailable,
        other => other,
    }
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if path == "/choose-work-role" {
        return role_entry_for(slug, query);
    }
    if path.starts_with("/choose-work-role/") {
        return Entry::Unavailable;
    }
    if matches!(
        path,
        "/product-entry" | "/dom/product-entry" | "/blitz/product-entry"
    ) {
        return Entry::Nav;
    }
    if path.starts_with("/product-entry/")
        || path.starts_with("/dom/product-entry/")
        || path.starts_with("/blitz/product-entry/")
    {
        return Entry::Unavailable;
    }
    if launch_path_ok(path) {
        return launch_entry(slug, query);
    }
    if path.starts_with("/launch/")
        || path.starts_with("/dom/launch/")
        || path.starts_with("/blitz/launch/")
    {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4
            && (matches!(parts[3], "branches" | "departments")
                || (parts[3] == "@record"
                    && matches!(parts.get(4), Some(&"branches" | &"departments"))))
        {
            let learn_tail = parts
                .windows(2)
                .any(|pair| pair[0] == "knowledge" && pair[1] == "learning");
            match scope_len(&parts) {
                Some(used) if used > 0 => {
                    if matches!(parts.get(3 + used), Some(&"branches" | &"departments"))
                        || (parts.get(3 + used) == Some(&"@record")
                            && matches!(
                                parts.get(4 + used),
                                Some(&"branches" | &"departments")
                            ))
                    {
                        return Entry::Unavailable;
                    }
                    let head = raw.split('#').next().unwrap_or_default();
                    let suffix = &head[path.len()..];
                    let normalized = format!(
                        "/holdings/{}/{}{suffix}",
                        parts[2],
                        parts[3 + used..].join("/")
                    );
                    return entry_for(slug, Some(normalized));
                }
                _ if learn_tail || parts.contains(&"launch") => return Entry::Unavailable,
                _ => {}
            }
        }
        if parts.len() >= 4 && parts[3] == "launch" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return launch_entry(slug, query);
        }
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        if parts.len() >= 4 && parts[3] == "product-entry" {
            if parts[2] != slug || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return Entry::Nav;
        }
        let at = usize::from(parts.get(3) == Some(&"@record"));
        if parts.len() >= 7 + at
            && parts[1] == "holdings"
            && parts[3 + at] == "knowledge"
            && parts[4 + at] == "learning"
            && parts[5 + at] == "records"
            && parts[6 + at] == "learning_course"
        {
            return entry_for_holding_course(slug, &raw);
        }
        if parts.len() >= 7 + at
            && parts[1] == "holdings"
            && parts[3 + at] == "knowledge"
            && parts[4 + at] == "learning"
            && parts[5 + at] == "assignments"
        {
            return entry_for_holding_assignment(slug, &raw);
        }
        if parts.len() >= 6 + at
            && parts[1] == "holdings"
            && parts[3 + at] == "knowledge"
            && parts[4 + at] == "learning"
            && parts[5 + at] == "settings"
        {
            return entry_for_holding_learner_settings(slug, &raw);
        }
        if parts.len() == 5 + at
            && parts[1] == "holdings"
            && parts[3 + at] == "knowledge"
            && parts[4 + at] == "learning"
        {
            if parts[2] != slug {
                return Entry::Unavailable;
            }
            if at == 1 {
                return Entry::Nav;
            }
            if !erpx_ui::valid_return_path(&raw) {
                return Entry::Unavailable;
            }
            return Entry::Tab(bare_tab(query), preserved_query(query));
        }
        if parts.len() == 6 + at
            && parts[1] == "holdings"
            && parts[3 + at] == "knowledge"
            && parts[4 + at] == "learning"
            && matches!(parts[5 + at], "courses" | "assignments" | "mine")
        {
            if parts[2] != slug {
                return Entry::Unavailable;
            }
            if at == 0 {
                let tab = match parts[5] {
                    "courses" => Screen::Courses,
                    "assignments" => Screen::Assignments,
                    _ => Screen::Mine,
                };
                if !erpx_ui::valid_return_path(&raw) {
                    return Entry::Unavailable;
                }
                return Entry::Tab(tab, preserved_query(query));
            }
        }
        return Entry::Nav;
    }
    if !path.starts_with("/learn/") {
        return Entry::Nav;
    }
    if !erpx_ui::valid_return_path(&raw) {
        return Entry::Unavailable;
    }
    let section_query_ok = crate::select::record_section_query_ok(&raw, &["overview"]);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "learn" && parts[2] == slug {
        return Entry::Tab(bare_tab(query), preserved_query(query));
    }
    if parts.len() == 4 && parts[1] == "learn" && parts[2] == slug {
        return match parts[3] {
            "product-entry" => Entry::Nav,
            "courses" => Entry::Tab(Screen::Courses, preserved_query(query)),
            "assignments" => Entry::Tab(Screen::Assignments, preserved_query(query)),
            "mine" => Entry::Tab(Screen::Mine, preserved_query(query)),
            "settings" if section_query_ok => settings_entry(query),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() == 5
        && parts[1] == "learn"
        && parts[2] == slug
        && parts[3] == "settings"
        && parts[4] == "learners"
    {
        return if section_query_ok {
            settings_entry(query)
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 6
        && parts[0] == ""
        && parts[1] == "learn"
        && parts[2] == slug
        && parts[3] == "settings"
        && parts[4] == "learners"
    {
        let id = parts[5];
        if id.trim() != id
            || clean_id(id).is_none()
            || !section_query_ok
            || !learner_query_ok(query, id)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Learner(id.to_owned()));
    }
    if parts.len() == 6 && parts[0] == "" && parts[1] == "learn" && parts[2] == slug {
        let id = parts[4];
        let section = parts[5];
        if id.trim() != id
            || clean_id(id).is_none()
            || section.is_empty()
            || record_section(Some(section)).is_none()
            || !section_query_ok
        {
            return Entry::Unavailable;
        }
        return match parts[3] {
            "course" => match record_section(Some(section)) {
                Some(section) => Entry::Link(Link::Course(id.to_owned(), section)),
                None => Entry::Unavailable,
            },
            "assignment" => match assignment_section(section) {
                Some(section) => Entry::Link(Link::Assignment(id.to_owned(), section)),
                None => Entry::Unavailable,
            },
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "learn" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || clean_id(id).is_none() {
        return Entry::Unavailable;
    }
    match parts[3] {
        "course" if section_query_ok => Entry::Link(Link::Course(id.to_owned(), "overview")),
        "assignment" if section_query_ok => {
            Entry::Link(Link::Assignment(id.to_owned(), "overview"))
        }
        "learner" if section_query_ok && learner_query_ok(query, id) => {
            Entry::Link(Link::Learner(id.to_owned()))
        }
        _ => Entry::Unavailable,
    }
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Tab(tab, _) => Some((*tab, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Course(..) | Link::CoursePane(..) => Screen::Course,
                Link::Assignment(..) | Link::AssignmentPane(..) => Screen::Assignment,
                Link::Learner(_) => Screen::Learner,
                Link::RoleChoice(_) => Screen::RoleChoice,
            },
            Some(link.clone()),
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RouteAction {
    Stay,
    Apply(Screen, Option<Link>),
    Defer(Screen, Option<Link>),
}

fn route_action(
    current: Screen,
    current_link: Option<&Link>,
    dirty: bool,
    prev: &Entry,
    next: &Entry,
) -> RouteAction {
    let Some((target, link)) = follow(prev, next) else {
        return RouteAction::Stay;
    };
    if dirty && (target != current || link.as_ref() != current_link) {
        return RouteAction::Defer(target, link);
    }
    RouteAction::Apply(target, link)
}

fn slug_switched(prev: &str, next: &str) -> bool {
    prev != next
}

fn apply_link(
    link: Option<Link>,
    mut course_text: Signal<String>,
    mut course_id: Signal<Option<String>>,
    mut course_section: Signal<&'static str>,
    mut course_pane: Signal<bool>,
    mut assignment_text: Signal<String>,
    mut assignment_id: Signal<Option<String>>,
    mut assignment_section: Signal<&'static str>,
    mut assignment_pane: Signal<bool>,
    mut learner_text: Signal<String>,
    mut learner_id: Signal<Option<String>>,
) {
    match link {
        Some(Link::Course(id, section)) => {
            course_text.set(id.clone());
            course_id.set(Some(id));
            course_section.set(section);
            course_pane.set(false);
        }
        Some(Link::CoursePane(id, section)) => {
            course_text.set(id.clone());
            course_id.set(Some(id));
            course_section.set(section);
            course_pane.set(true);
        }
        Some(Link::Assignment(id, section)) => {
            assignment_text.set(id.clone());
            assignment_id.set(Some(id));
            assignment_section.set(section);
            assignment_pane.set(false);
        }
        Some(Link::AssignmentPane(id, section)) => {
            assignment_text.set(id.clone());
            assignment_id.set(Some(id));
            assignment_section.set(section);
            assignment_pane.set(true);
        }
        Some(Link::Learner(id)) => {
            learner_text.set(id.clone());
            learner_id.set(Some(id));
        }
        Some(Link::RoleChoice(_)) => {}
        None => {}
    }
}

#[cfg(target_arch = "wasm32")]
fn location_path() -> Option<String> {
    let location = web_sys::window()?.location();
    Some(format!(
        "{}{}{}",
        location.pathname().ok()?,
        location.search().unwrap_or_default(),
        location.hash().unwrap_or_default()
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn location_path() -> Option<String> {
    None
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        location_path()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_LEARN_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn return_to() -> Option<String> {
    location_path()
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn view_key(
    screen: Screen,
    slug: &str,
    context: &erpx_client::Context,
    id: Option<&str>,
) -> String {
    let mut key = String::new();
    stamp(&mut key, screen.key());
    stamp(&mut key, slug);
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    stamp(&mut key, id.unwrap_or_default());
    key
}

fn stamp_opt(key: &mut String, value: Option<&str>) {
    match value {
        Some(value) => {
            key.push('1');
            stamp(key, value);
        }
        None => key.push_str("0;"),
    }
}

fn private_header(name: &str) -> bool {
    name.eq_ignore_ascii_case("cookie")
        || name.eq_ignore_ascii_case("authorization")
        || name.eq_ignore_ascii_case("x-erpx-context-proof")
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    actor: Option<&str>,
) -> String {
    let mut key = String::new();
    stamp(&mut key, base);
    stamp(&mut key, slug);
    stamp_opt(&mut key, actor);
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp_opt(&mut key, context.branch());
    stamp_opt(&mut key, context.department());
    stamp_opt(&mut key, context.module());
    stamp_opt(&mut key, context.destination());
    match context.proof() {
        Some(proof) => {
            key.push('1');
            stamp(&mut key, &proof.len().to_string());
        }
        None => key.push_str("0;"),
    }
    stamp(&mut key, &headers.len().to_string());
    for (name, value) in headers {
        stamp(&mut key, name);
        if private_header(name) {
            stamp(&mut key, &value.len().to_string());
        } else {
            stamp(&mut key, value);
        }
    }
    key
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEARN_COURSE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/learn/{slug}/course/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_LEARN_ASSIGNMENT_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/learn/{slug}/assignment/{id}"));
    }
    crate::select::setting("ERPX_LEARN_LEARNER_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/learn/{slug}/learner/{id}"))
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    LearnIndex(port.0, slug)
}

#[component]
fn CoursesView(port: Port, slug: String, initial_search: Option<String>) -> Element {
    CourseList(port.0, slug, initial_search)
}

#[component]
fn CourseView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    CourseRecordSection(port.0, slug, id, Some(section.to_owned()))
}

#[component]
fn CoursePaneView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    CourseRecordPaneSection(port.0, slug, id, Some(section.to_owned()))
}

#[component]
fn AssignmentsView(port: Port, slug: String) -> Element {
    AssignmentList(port.0, slug)
}

#[component]
fn AssignmentView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    AssignmentRecordSection(port.0, slug, id, Some(section.to_owned()))
}

#[component]
fn AssignmentPaneView(port: Port, slug: String, id: String, section: &'static str) -> Element {
    AssignmentRecordPaneSection(port.0, slug, id, Some(section.to_owned()))
}

#[component]
fn MineView(
    port: Port,
    slug: String,
    initial_search: Option<String>,
    initial_status: Option<String>,
) -> Element {
    MineList(port.0, slug, initial_search, initial_status)
}

#[component]
fn SettingsView(port: Port, slug: String) -> Element {
    LearnerSettings(port.0, slug, None)
}

#[component]
fn LearnerView(port: Port, slug: String, id: String) -> Element {
    LearnerRecord(port.0, slug, id)
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

fn role_choice_key(slug: &str, context: &erpx_client::Context, role: &RoleEntry) -> String {
    let id = format!("{}\u{1f}{}\u{1f}{}", role.company, role.next, role.changed);
    view_key(Screen::RoleChoice, slug, context, Some(&id))
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut revision = use_signal(|| 0i64);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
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
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "lrn-root",
            section { class: "lrn-card", aria_label: "Choose a work role",
                h2 { class: "lrn-h2", "Choose a work role" }
                p { class: "lrn-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "lrn-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "lrn-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "lrn-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "lrn-muted", role: "alert", "{error}" }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next = *epoch.read();
                                epoch.set(next.wrapping_add(1));
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "lrn-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "lrn-form",
                                strong { "{option.label}" }
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        revision.set(stamp);
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "lrn-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "lrn-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next = *epoch.read();
                                    epoch.set(next.wrapping_add(1));
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match confirm_port.select(&picked.id, picked.version, *revision.read()) {
                                    Ok(_) => {
                                        let path = launch_path(&confirm_company, &confirm_next);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next = *epoch.read();
                                        epoch.set(next.wrapping_add(1));
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

fn sign_in_required() -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    match front {
        Some(port) => rsx! {
            div { class: "lrn-root",
                erpx_ui::Login {
                    port: port,
                    next: return_to(),
                    forgot_href: None,
                    verify_href: None,
                    session_expired: None,
                }
            }
        },
        None => rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn sign in required",
                    h2 { class: "lrn-h2", "Sign in required" }
                    p { class: "lrn-muted", "Sign in and choose a company workspace to open Learn." }
                }
            }
        },
    }
}

#[component]
pub fn LearnStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let mut stand = crate::select::stand("LEARN");
    let fallback = match crate::select::context_checked("LEARN") {
        Ok(context) => context,
        Err(problem) => {
            let problem = problem.to_string();
            return rsx! {
                div { class: "lrn-root",
                    style { "{CSS}" }
                    section { class: "lrn-card", aria_label: "Learn configuration unavailable",
                        h2 { class: "lrn-h2", "Configuration unavailable" }
                        p { class: "lrn-muted", "Learn configuration is incomplete or invalid ({problem}). Fix the configuration and reopen Learn." }
                    }
                }
            };
        }
    };
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required();
    }
    let Some(slug) = holding_slug(&stand.slug, raw.as_deref()) else {
        return rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn workspace unavailable",
                    h2 { class: "lrn-h2", "Workspace unavailable" }
                    p { class: "lrn-muted", "No holding workspace could be identified for Learn. Open Learn from a holding workspace link and sign in there." }
                }
            }
        };
    };
    stand.slug.clone_from(&slug);
    let (live, actor, denied) = crate::select::use_bound_context(&stand);
    let context = match crate::select::resolve_context(live, fallback, denied) {
        Ok(context) => context,
        Err(()) => {
            return rsx! {
                div { class: "lrn-root",
                    style { "{CSS}" }
                    section { class: "lrn-card", aria_label: "Learn sign in required",
                        h2 { class: "lrn-h2", "Sign in required" }
                        p { class: "lrn-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Learn." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return sign_in_required();
    };
    let key_context = context.clone();
    let key = port_key(
        &stand.base,
        &slug,
        &stand.headers,
        &context,
        actor.as_deref(),
    );
    let proof = context.proof().map(str::to_owned);
    let role_company = context.company().to_owned();
    let mut port_memo = use_signal({
        let key = key.clone();
        let headers = stand.headers.clone();
        let proof = proof.clone();
        move || {
            (
                key,
                headers,
                proof,
                None::<Arc<dyn LearnPort>>,
                None::<Arc<dyn RolePort>>,
            )
        }
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1 != stand.headers || current.2 != proof || current.3.is_none() || current.4.is_none() {
        let http = HttpLearnPort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context)
        .with_document_transport(learn_bytes(stand.base.clone()));
        let role_http = HttpRolePort::new(
            stand.base.clone(),
            slug.clone(),
            stand.headers.clone(),
            role_company.clone(),
            erpx_ui::live_transport(),
        );
        port_memo.set((
            key.clone(),
            stand.headers.clone(),
            proof.clone(),
            Some(Arc::new(http) as Arc<dyn LearnPort>),
            Some(Arc::new(role_http) as Arc<dyn RolePort>),
        ));
    }
    let port: Arc<dyn LearnPort> = port_memo.read().clone().3.expect("memoized learn port");
    let role_port: Arc<dyn RolePort> = port_memo
        .read()
        .clone()
        .4
        .expect("memoized role port");
    let launch_company = launch_company(raw.as_deref());
    let entry = entry_for(&slug, raw.clone());
    let entry = match launch_recovery(&slug, raw.as_deref(), key_context.company(), &entry) {
        Some(role) => Entry::Link(Link::RoleChoice(role)),
        None => match &launch_company {
            Some(company) if company.as_str() != key_context.company() => Entry::Unavailable,
            _ => entry,
        },
    };
    let linked_screen = match &entry {
        Entry::Link(Link::Course(..)) | Entry::Link(Link::CoursePane(..)) => Screen::Course,
        Entry::Link(Link::Assignment(..)) | Entry::Link(Link::AssignmentPane(..)) => {
            Screen::Assignment
        }
        Entry::Link(Link::Learner(_)) => Screen::Learner,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Tab(tab, _) => *tab,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_course = match &entry {
        Entry::Link(Link::Course(id, _)) | Entry::Link(Link::CoursePane(id, _)) => {
            Some(id.clone())
        }
        _ => None,
    };
    let linked_course_section = match &entry {
        Entry::Link(Link::Course(_, section)) | Entry::Link(Link::CoursePane(_, section)) => {
            *section
        }
        _ => "overview",
    };
    let linked_course_pane = matches!(&entry, Entry::Link(Link::CoursePane(_, _)));
    let linked_assignment = match &entry {
        Entry::Link(Link::Assignment(id, _)) | Entry::Link(Link::AssignmentPane(id, _)) => {
            Some(id.clone())
        }
        _ => None,
    };
    let linked_assignment_section = match &entry {
        Entry::Link(Link::Assignment(_, section))
        | Entry::Link(Link::AssignmentPane(_, section)) => *section,
        _ => "overview",
    };
    let linked_assignment_pane =
        matches!(&entry, Entry::Link(Link::AssignmentPane(_, _)));
    let linked_learner = match &entry {
        Entry::Link(Link::Learner(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_tab_query = match &entry {
        Entry::Tab(_, query) => query.clone(),
        _ => None,
    };
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut course_text = use_signal(|| linked_course.clone().unwrap_or_default());
    let mut course_id = use_signal(|| linked_course.clone());
    let mut course_section = use_signal(|| linked_course_section);
    let mut course_pane = use_signal(|| linked_course_pane);
    let mut assignment_text = use_signal(|| linked_assignment.clone().unwrap_or_default());
    let mut assignment_id = use_signal(|| linked_assignment.clone());
    let mut assignment_section = use_signal(|| linked_assignment_section);
    let mut assignment_pane = use_signal(|| linked_assignment_pane);
    let mut learner_text = use_signal(|| linked_learner.clone().unwrap_or_default());
    let mut learner_id = use_signal(|| linked_learner.clone());
    let mut tab_query = use_signal(|| linked_tab_query.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let learn_dirty = use_signal(|| false);
    let mut learn_pending = use_signal(|| false);
    let learn_release = use_signal(|| 0u64);
    let mut learn_guard = use_context_provider(|| LearnGuard {
        dirty: learn_dirty,
        pending: learn_pending,
        release: learn_release,
    });
    let mut pending_route = use_signal(|| None::<(Screen, Option<Link>)>);
    let mut seen_slug = use_signal(|| slug.clone());
    if slug_switched(seen_slug.read().as_str(), &slug) {
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        pending_route.set(None);
        learn_pending.set(false);
        let mut reset_dirty = learn_dirty;
        reset_dirty.set(false);
        screen.set(linked_screen);
        course_text.set(linked_course.clone().unwrap_or_default());
        course_id.set(linked_course.clone());
        course_section.set(linked_course_section);
        course_pane.set(linked_course_pane);
        assignment_text.set(linked_assignment.clone().unwrap_or_default());
        assignment_id.set(linked_assignment.clone());
        assignment_section.set(linked_assignment_section);
        assignment_pane.set(linked_assignment_pane);
        learner_text.set(linked_learner.clone().unwrap_or_default());
        learner_id.set(linked_learner.clone());
        tab_query.set(linked_tab_query.clone());
    }
    let prev_entry = seen_entry.peek().clone();
    if prev_entry != entry {
        seen_entry.set(entry.clone());
        tab_query.set(match &entry {
            Entry::Tab(_, query) => query.clone(),
            _ => None,
        });
        let current = *screen.peek();
        let current_link = match current {
            Screen::Course => course_id.peek().clone().map(|id| {
                if *course_pane.peek() {
                    Link::CoursePane(id, *course_section.peek())
                } else {
                    Link::Course(id, *course_section.peek())
                }
            }),
            Screen::Assignment => assignment_id.peek().clone().map(|id| {
                if *assignment_pane.peek() {
                    Link::AssignmentPane(id, *assignment_section.peek())
                } else {
                    Link::Assignment(id, *assignment_section.peek())
                }
            }),
            Screen::Learner => learner_id.peek().clone().map(Link::Learner),
            Screen::RoleChoice => match &prev_entry {
                Entry::Link(link) => Some(link.clone()),
                _ => None,
            },
            _ => None,
        };
        match route_action(
            current,
            current_link.as_ref(),
            *learn_dirty.peek(),
            &prev_entry,
            &entry,
        ) {
            RouteAction::Stay => {}
            RouteAction::Apply(target, link) => {
                screen.set(target);
                apply_link(
                    link,
                    course_text,
                    course_id,
                    course_section,
                    course_pane,
                    assignment_text,
                    assignment_id,
                    assignment_section,
                    assignment_pane,
                    learner_text,
                    learner_id,
                );
            }
            RouteAction::Defer(target, link) => {
                pending_route.set(Some((target, link)));
                learn_pending.set(true);
            }
        }
    }
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            tab_query.set(match &effect_entry {
                Entry::Tab(_, query) => query.clone(),
                _ => None,
            });
            let current = *screen.peek();
            let current_link = match current {
                Screen::Course => course_id.peek().clone().map(|id| {
                    if *course_pane.peek() {
                        Link::CoursePane(id, *course_section.peek())
                    } else {
                        Link::Course(id, *course_section.peek())
                    }
                }),
                Screen::Assignment => assignment_id.peek().clone().map(|id| {
                    if *assignment_pane.peek() {
                        Link::AssignmentPane(id, *assignment_section.peek())
                    } else {
                        Link::Assignment(id, *assignment_section.peek())
                    }
                }),
                Screen::Learner => learner_id.peek().clone().map(Link::Learner),
                Screen::RoleChoice => match &prev {
                    Entry::Link(link) => Some(link.clone()),
                    _ => None,
                },
                _ => None,
            };
            match route_action(
                current,
                current_link.as_ref(),
                *learn_dirty.peek(),
                &prev,
                &effect_entry,
            ) {
                RouteAction::Stay => {}
                RouteAction::Apply(target, link) => {
                    screen.set(target);
                    apply_link(
                        link,
                        course_text,
                        course_id,
                        course_section,
                        course_pane,
                        assignment_text,
                        assignment_id,
                        assignment_section,
                        assignment_pane,
                        learner_text,
                        learner_id,
                    );
                }
                RouteAction::Defer(target, link) => {
                    pending_route.set(Some((target, link)));
                    learn_pending.set(true);
                }
            }
        }
    });
    let go = Callback::new(move |target: Screen| {
        if target != *screen.peek() && *learn_guard.dirty.peek() {
            pending_route.set(Some((target, None)));
            learn_guard.pending.set(true);
        } else {
            screen.set(target);
        }
    });
    use_effect(move || {
        if *learn_guard.release.read() > 0 {
            if let Some((target, link)) = pending_route.write().take() {
                screen.set(target);
                apply_link(
                    link,
                    course_text,
                    course_id,
                    course_section,
                    course_pane,
                    assignment_text,
                    assignment_id,
                    assignment_section,
                    assignment_pane,
                    learner_text,
                    learner_id,
                );
            }
        }
    });
    let active = *screen.read();
    let course_value = course_text.read().clone();
    let open_course = course_id.read().clone();
    let open_course_section = *course_section.read();
    let open_course_pane = *course_pane.read();
    let assignment_value = assignment_text.read().clone();
    let open_assignment = assignment_id.read().clone();
    let open_assignment_section = *assignment_section.read();
    let open_assignment_pane = *assignment_pane.read();
    let learner_value = learner_text.read().clone();
    let open_learner = learner_id.read().clone();
    let view = Port(port.clone());
    let tab_query_now = tab_query.read().clone();
    let tab_search_now = tab_search(tab_query_now.as_deref());
    let home_key = view_key(Screen::Home, &slug, &key_context, None);
    let courses_key = view_key(
        Screen::Courses,
        &slug,
        &key_context,
        tab_query_now.as_deref(),
    );
    let course_key = view_key(Screen::Course, &slug, &key_context, None);
    let course_record_key = view_key(Screen::Course, &slug, &key_context, open_course.as_deref());
    let assignments_key = view_key(
        Screen::Assignments,
        &slug,
        &key_context,
        tab_query_now.as_deref(),
    );
    let assignment_key = view_key(Screen::Assignment, &slug, &key_context, None);
    let assignment_record_key = view_key(
        Screen::Assignment,
        &slug,
        &key_context,
        open_assignment.as_deref(),
    );
    let mine_key = view_key(Screen::Mine, &slug, &key_context, tab_query_now.as_deref());
    let settings_key = view_key(
        Screen::Settings,
        &slug,
        &key_context,
        tab_query_now.as_deref(),
    );
    let learner_key = view_key(Screen::Learner, &slug, &key_context, None);
    let learner_record_key = view_key(
        Screen::Learner,
        &slug,
        &key_context,
        open_learner.as_deref(),
    );
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learn record link unavailable",
                    h2 { class: "lrn-h2", "Record link unavailable" }
                    p { class: "lrn-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{home_key}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Courses => rsx! {
            div { key: "{courses_key}",
                CoursesView { port: view.clone(), slug: slug.clone(), initial_search: tab_search_now.clone() }
            }
        },
        Screen::Course => rsx! {
            div { class: "lrn-root",
                key: "{course_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{course_value}",
                            placeholder: "Course number",
                            aria_label: "Course number",
                            oninput: move |evt| course_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&course_text.read()) {
                                        course_id.set(Some(query));
                                        course_section.set("overview");
                                        course_pane.set(false);
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&course_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&course_text.read()) {
                                    course_id.set(Some(query));
                                    course_section.set("overview");
                                    course_pane.set(false);
                                }
                            },
                            "Open course"
                        }
                    }
                }
            }
            if let Some(id) = &open_course {
                div { key: "{course_record_key}-{open_course_section}-{open_course_pane}",
                    if open_course_pane {
                        CoursePaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_course_section }
                    } else {
                        CourseView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_course_section }
                    }
                }
            }
        },
        Screen::Assignments => rsx! {
            div { key: "{assignments_key}",
                AssignmentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Assignment => rsx! {
            div { class: "lrn-root",
                key: "{assignment_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{assignment_value}",
                            placeholder: "Assignment number",
                            aria_label: "Assignment number",
                            oninput: move |evt| assignment_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&assignment_text.read()) {
                                        assignment_id.set(Some(query));
                                        assignment_section.set("overview");
                                        assignment_pane.set(false);
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&assignment_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&assignment_text.read()) {
                                    assignment_id.set(Some(query));
                                    assignment_section.set("overview");
                                    assignment_pane.set(false);
                                }
                            },
                            "Open assignment"
                        }
                    }
                }
            }
            if let Some(id) = &open_assignment {
                div { key: "{assignment_record_key}-{open_assignment_section}-{open_assignment_pane}",
                    if open_assignment_pane {
                        AssignmentPaneView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_assignment_section }
                    } else {
                        AssignmentView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_assignment_section }
                    }
                }
            }
        },
        Screen::Mine => rsx! {
            div { key: "{mine_key}",
                MineView { port: view.clone(), slug: slug.clone(), initial_search: tab_search_now.clone(), initial_status: None::<String> }
            }
        },
        Screen::Settings => rsx! {
            div { key: "{settings_key}",
                SettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Learner => rsx! {
            div { class: "lrn-root",
                key: "{learner_key}",
                style { "{CSS}" }
                section { class: "lrn-card", aria_label: "Learner record",
                    h2 { class: "lrn-h2", "Learner record" }
                    div { class: "lrn-form",
                        input {
                            class: "lrn-input",
                            type: "text",
                            value: "{learner_value}",
                            placeholder: "Learner number",
                            aria_label: "Learner number",
                            oninput: move |evt| learner_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    if let Some(query) = clean_id(&learner_text.read()) {
                                        learner_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "lrn-btn lrn-btn-ghost",
                            type: "button",
                            disabled: clean_id(&learner_value).is_none(),
                            onclick: move |_| {
                                if let Some(query) = clean_id(&learner_text.read()) {
                                    learner_id.set(Some(query));
                                }
                            },
                            "Open learner"
                        }
                    }
                }
            }
            if let Some(id) = &open_learner {
                div { key: "{learner_record_key}",
                    LearnerView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == role_company => rsx! {
                    div { key: "{role_choice_key(&slug, &key_context, role)}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                Some(role) => match reentry_path(&role.company, &role.next) {
                    Some(path) => rsx! {
                        div { key: "{role_choice_key(&slug, &key_context, role)}",
                            section { class: "lrn-card", aria_label: "Learn work role recovery",
                                h2 { class: "lrn-h2", "Choose a work role" }
                                p { class: "lrn-muted", role: "alert", "{CHANGED}" }
                                p { class: "lrn-muted", "This link belongs to another company workspace. Choose a work role for that workspace to continue." }
                                a { class: "lrn-btn", href: "{path}", "Choose a work role" }
                            }
                        }
                    },
                    None => rsx! {
                        div { key: "{Screen::RoleChoice.key()}",
                            section { class: "lrn-card", aria_label: "Learn work role link unavailable",
                                h2 { class: "lrn-h2", "Work role link unavailable" }
                                p { class: "lrn-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                            }
                        }
                    },
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "lrn-card", aria_label: "Learn work role link unavailable",
                            h2 { class: "lrn-h2", "Work role link unavailable" }
                            p { class: "lrn-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    let mut keep_pending = learn_pending;
    let mut keep_route = pending_route;
    let mut drop_pending = learn_pending;
    let mut drop_dirty = learn_dirty;
    let mut drop_release = learn_release;
    let learn_pending_now = *learn_pending.read();
    rsx! {
        nav { class: "lrn-controls", aria_label: "Learn screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "lrn-btn" } else { "lrn-btn lrn-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| go.call(tab),
                    "{tab.label()}"
                }
            }
        }
        if learn_pending_now {
            div { class: "lrn-root",
                section { class: "lrn-card", role: "alert", aria_label: "Discard changes",
                    h2 { class: "lrn-h2", "Discard changes?" }
                    p { class: "lrn-muted", "Your draft has unsaved changes. Leaving this screen will lose the draft." }
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            keep_route.set(None);
                            keep_pending.set(false);
                        },
                        "Keep editing"
                    }
                    button {
                        class: "lrn-btn",
                        type: "button",
                        onclick: move |_| {
                            drop_pending.set(false);
                            drop_dirty.set(false);
                            let next = drop_release.peek().saturating_add(1);
                            drop_release.set(next);
                        },
                        "Discard draft"
                    }
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        assignment_section, clean_id, entry_for, follow, gate, holding_slug, launch_company,
        launch_params, launch_recovery, learn_bytes, learn_upload_ok, login_path, path_slug,
        port_key, role_choice_key,
        role_row_key, route_action, slug_ok, slug_switched, tab_search, view_key, Entry, Gate,
        Link,
        RoleEntry, RouteAction, Screen,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 8);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn manual_lookup_uses_clean_id_bounds_for_all_records() {
        assert_eq!(clean_id(" c1 ").as_deref(), Some("c1"));
        assert_eq!(clean_id("a1").as_deref(), Some("a1"));
        assert_eq!(clean_id(" p1 ").as_deref(), Some("p1"));
        assert_eq!(clean_id("c.v1").as_deref(), Some("c.v1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("a 1"), None);
        assert_eq!(clean_id("a\n1"), None);
        assert_eq!(clean_id("a/1"), None);
        assert_eq!(clean_id("a\\1"), None);
        assert_eq!(clean_id("a%2fb"), None);
        assert_eq!(clean_id("%2e%2e"), None);
        assert_eq!(clean_id("."), None);
        assert_eq!(clean_id(".."), None);
        assert_eq!(clean_id("a?b"), None);
        assert_eq!(clean_id("a#b"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
        assert_eq!(clean_id(&"x".repeat(200)).is_some(), true);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1".to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1?tab=pay".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1#details".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c.v1".to_owned())),
            Entry::Link(Link::Course("c.v1".to_owned(), "overview"))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/learn/acme".to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/bogus/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn//acme/course/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/learn/acme/assignment/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/%2e%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/.%2e".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%2f1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%5c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c\\1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/%zz".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c%".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/co%2frse/c1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/extra".to_owned())),
            Entry::Unavailable
        );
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
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some("/login?next=%2Flearn%2Fother%2Fcourse%2Fc1#top")));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/LOGIN",
            "/login/extra",
            "/learn/acme/login",
            "/learn/other/login",
            "",
            "/",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        assert_eq!(holding_slug("", Some("/login")), None);
        assert_eq!(holding_slug("ACME", Some("/login")), None);
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let derived = mount.find("holding_slug").expect("derived slug");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLearnPort::new").expect("port");
        assert!(mount.contains(".with_document_transport(learn_bytes(stand.base.clone()))"));
        assert!(login_at < derived && login_at < gate_at && gate_at < port);
        assert_eq!(mount.matches("return sign_in_required();").count(), 2);
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: return_to()"));
    }

    #[test]
    fn holding_slug_derives_from_the_link_when_the_host_carries_none() {
        assert!(slug_ok("acme"));
        assert!(slug_ok("a1-b_c"));
        assert!(slug_ok(&"x".repeat(128)));
        assert!(!slug_ok(""));
        assert!(!slug_ok("ACME"));
        assert!(!slug_ok("ac.me"));
        assert!(!slug_ok("ac me"));
        assert!(!slug_ok(&"x".repeat(129)));
        assert_eq!(path_slug("/learn/acme/course/c1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/learn/acme?x=1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/learn/"), None);
        assert_eq!(path_slug("/learn//course/c1"), None);
        assert_eq!(path_slug("/nowhere/acme"), None);
        assert_eq!(
            path_slug("x/holdings/acme/knowledge/learning/records/learning_course/c1"),
            None
        );
        assert_eq!(path_slug("x/learn/acme/course/c1"), None);
        assert_eq!(
            holding_slug(
                "",
                Some("x/holdings/acme/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(holding_slug("acme", None), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/learn/acme")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("ACME", Some("/learn/acme/course/c1")),
            Some("acme".to_owned())
        );
    }

    #[test]
    fn holding_slug_fails_closed_on_conflicting_or_absent_slugs() {
        assert_eq!(holding_slug("acme", Some("/learn/other/course/c1")), None);
        assert_eq!(holding_slug("", None), None);
        assert_eq!(holding_slug("", Some("/")), None);
        assert_eq!(holding_slug("", Some("/?product=learn")), None);
        assert_eq!(holding_slug("", Some("/learn//course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ACME/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac.me/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/%2e%2e/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac%5cme/course/c1")), None);
        assert_eq!(holding_slug("", Some("/learn/ac%2fme/course/c1")), None);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_learn_fetch() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        assert!(!source.contains(concat!("fn live_", "context(")));
        assert!(!source.contains(concat!("fn company_", "selector()")));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpLearnPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_document_transport(learn_bytes(stand.base.clone()))"));
        assert_eq!(
            mount.matches(".with_document_transport(learn_bytes(stand.base.clone()))").count(),
            1
        );
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("products/learn/ui-dioxus/src/learn.css"));
        assert_eq!(mount.matches("style { \"{CSS}\" }").count(), 7);
        let checked = mount.find("context_checked").expect("checked context");
        let derived = mount.find("holding_slug").expect("derived slug");
        let bound_slug = mount
            .find("stand.slug.clone_from(&slug)")
            .expect("bound slug");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(derived < boot && boot < resolved);
        assert!(checked < derived && derived < bound_slug && bound_slug < boot);
        assert!(mount.contains("resolve_context(live, fallback, denied)"));
        assert!(mount.contains("disagree"));
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
    }

    #[test]
    fn learn_upload_guard_allows_only_same_base_upload_content_paths() {
        let base = "https://acme.example.test";
        let good = "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content";
        assert!(learn_upload_ok(base, good));
        assert!(learn_upload_ok("https://acme.example.test/", good));
        assert!(learn_upload_ok(
            "",
            "/api/v1/holdings/acme/uploads/intent-1/content"
        ));
        for denied in [
            "https://evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
            "https://acme.example.test.evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
            "https://acme.example.test@evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
            "//evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/learning/courses",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content?x=1",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content#x",
            "https://acme.example.test\\api\\v1\\holdings\\acme\\uploads\\intent-1\\content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent 1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent@evil/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/../../evil/content",
            "https://acme.example.test/api/v1/holdings/../uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/./content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/%2e%2e/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/.%2E/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/%2e./content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1%2f..%2f..%2fevil/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1%5c..%5c..%5cevil/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/%252e%252e/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1%252f..%252fevil/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads//intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme%2f..%2fvictim/uploads/intent-1/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/%2e%2e%5cevil/content",
            "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1%09/content",
            "",
        ] {
            assert!(!learn_upload_ok(base, denied), "{denied}");
        }
        assert!(!learn_upload_ok(
            "",
            "https://evil.example.test/api/v1/holdings/acme/uploads/intent-1/content"
        ));
        assert!(!learn_upload_ok(
            "",
            "/api/v1/holdings/acme/uploads/../evil/content"
        ));
        assert!(!learn_upload_ok(
            "",
            "/api/v1/holdings/acme/uploads/%2e%2e%2fevil/content"
        ));
        use erpx_learn_product_ui::BytesTransport as _;
        let bytes = learn_bytes(base.to_owned());
        assert_eq!(
            bytes
                .put_bytes(
                    "https://evil.example.test/api/v1/holdings/acme/uploads/intent-1/content",
                    &[],
                    b"%PDF-1.7",
                )
                .err(),
            Some("document upload URL refused".to_owned())
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn learn_bytes_scoped_put_is_typed_unavailable_on_native() {
        use erpx_learn_product_ui::BytesTransport as _;
        let base = "https://acme.example.test";
        let good = "https://acme.example.test/api/v1/holdings/acme/uploads/intent-1/content";
        let bytes = learn_bytes(base.to_owned());
        assert_eq!(
            bytes.put_bytes(good, &[], b"%PDF-1.7").err(),
            Some("document upload unavailable on this client".to_owned())
        );
        assert_eq!(
            bytes
                .put_bytes(
                    "https://acme.example.test/api/v1/holdings/acme/uploads/%2e%2e/content",
                    &[],
                    b"%PDF-1.7",
                )
                .err(),
            Some("document upload URL refused".to_owned())
        );
    }

    #[test]
    fn view_key_changes_on_role_course_or_workspace_switch() {
        let held = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let base = view_key(Screen::Course, "acme", &held, Some("c1"));
        assert_eq!(base, view_key(Screen::Course, "acme", &held, Some("c1")));
        let role = erpx_client::Context::new("co-acme", "as-9", 4, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &role, Some("c1")));
        let company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &company, Some("c1")));
        let revised =
            erpx_client::Context::new("co-acme", "as-7", 5, 2, None, None).expect("context");
        assert_ne!(base, view_key(Screen::Course, "acme", &revised, Some("c1")));
        assert_ne!(base, view_key(Screen::Course, "acme", &held, Some("c2")));
        assert_ne!(base, view_key(Screen::Course, "other", &held, Some("c1")));
        assert_ne!(
            base,
            view_key(Screen::Assignment, "acme", &held, Some("c1"))
        );
        assert_ne!(base, view_key(Screen::Course, "acme", &held, None));
        let left = erpx_client::Context::new("a-b", "c", 1, 1, None, None).expect("context");
        let right = erpx_client::Context::new("a", "b-c", 1, 1, None, None).expect("context");
        assert_ne!(
            view_key(Screen::Course, "acme", &left, Some("c1")),
            view_key(Screen::Course, "acme", &right, Some("c1"))
        );
    }

    #[test]
    fn same_window_navigation_follows_the_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let second = entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()));
        assert_eq!(
            follow(&first, &second),
            Some((
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            ))
        );
        let next_course = entry_for("acme", Some("/learn/acme/course/c2".to_owned()));
        assert_eq!(
            follow(&first, &next_course),
            Some((Screen::Course, Some(Link::Course("c2".to_owned(), "overview"))))
        );
        let learner = entry_for("acme", Some("/learn/acme/learner/p1".to_owned()));
        assert_eq!(
            follow(&first, &learner),
            Some((Screen::Learner, Some(Link::Learner("p1".to_owned()))))
        );
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&second, &root), Some((Screen::Courses, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/learn/other/course/c1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Course, Some(Link::Course("c1".to_owned(), "overview"))))
        );
    }

    #[test]
    fn second_window_uses_its_own_route_context_and_view_keys() {
        assert_eq!(
            entry_for("other", Some("/learn/other/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1".to_owned())),
            Entry::Unavailable
        );
        let live = erpx_client::Context::new("co-other", "as-9", 7, 3, None, None).expect("live");
        let fallback = erpx_client::Context::new(
            "co-other",
            "as-9",
            7,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("fallback");
        let resolved = crate::select::resolve_context(Some(live.clone()), Some(fallback), false)
            .expect("resolved")
            .expect("context");
        assert_eq!(resolved.company(), "co-other");
        assert_eq!(resolved.assignment(), "as-9");
        assert_eq!(resolved.branch(), Some("main"));
        assert_eq!(resolved.department(), Some("ops"));
        let first = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("first");
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(first.clone()), false),
            Err(())
        );
        assert_eq!(
            crate::select::resolve_context(Some(live.clone()), Some(live.clone()), true),
            Err(())
        );
        assert_ne!(
            view_key(Screen::Course, "acme", &first, Some("c1")),
            view_key(Screen::Course, "other", &resolved, Some("c1"))
        );
        assert_eq!(
            view_key(Screen::Course, "other", &resolved, Some("c1")),
            view_key(Screen::Course, "other", &resolved, Some("c1"))
        );
    }

    #[test]
    fn slug_switch_resets_scope_even_when_the_entry_is_equal() {
        assert!(!slug_switched("acme", "acme"));
        assert!(slug_switched("acme", "other"));
        assert!(slug_switched("", "acme"));
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("other", Some("/learn/other/course/c1".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses".to_owned())),
            entry_for("other", Some("/learn/other/courses".to_owned()))
        );
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let seen_at = mount.find("let mut seen_slug").expect("seen slug");
        let reset_at = mount
            .find("slug_switched(seen_slug.read().as_str(), &slug)")
            .expect("slug switch");
        let effect_at = mount.find("let effect_entry = entry.clone();").expect("effect entry");
        assert!(seen_at < reset_at && reset_at < effect_at);
        assert!(mount.contains("seen_slug.set(slug.clone())"));
        assert!(mount.contains("seen_entry.set(entry.clone())"));
        assert!(mount.contains("pending_route.set(None)"));
        assert!(mount.contains("learn_pending.set(false)"));
        assert!(mount.contains("reset_dirty.set(false)"));
        assert!(mount.contains("screen.set(linked_screen)"));
        assert!(mount.contains("course_id.set(linked_course.clone())"));
        assert!(mount.contains("assignment_id.set(linked_assignment.clone())"));
        assert!(mount.contains("learner_id.set(linked_learner.clone())"));
    }

    #[test]
    fn changed_bound_context_fails_closed_and_fallback_only_opens_learn_gate() {
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("fallback");
        assert_eq!(
            crate::select::resolve_context(None, Some(fallback.clone()), true),
            Err(())
        );
        assert_eq!(crate::select::resolve_context(None, None, true), Err(()));
        assert_eq!(
            gate(crate::select::resolve_context(None, None, false).expect("resolved")),
            Gate::SignInRequired
        );
        let opened =
            crate::select::resolve_context(None, Some(fallback.clone()), false).expect("resolved");
        let Gate::Open(open) = gate(opened) else {
            panic!("fallback-only context must open the learn gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
        assert_eq!(open.branch(), Some("main"));
        assert_eq!(open.department(), Some("ops"));
        let sparse_live =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let merged =
            crate::select::resolve_context(Some(sparse_live.clone()), Some(fallback), false)
                .expect("resolved")
                .expect("context");
        assert_eq!(merged.branch(), Some("main"));
        assert_eq!(merged.department(), Some("ops"));
        assert_ne!(
            view_key(Screen::Course, "acme", &sparse_live, Some("c1")),
            view_key(Screen::Course, "acme", &merged, Some("c1"))
        );
    }

    #[test]
    fn back_navigation_defers_to_the_guard_when_dirty_and_applies_when_clean() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        let assignment = entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()));
        let next_course = entry_for("acme", Some("/learn/acme/course/c2".to_owned()));
        let current = Some(Link::Course("c1".to_owned(), "overview"));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &root),
            RouteAction::Defer(Screen::Courses, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &root),
            RouteAction::Apply(Screen::Courses, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &assignment),
            RouteAction::Defer(
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            )
        );
        assert_eq!(
            route_action(
                Screen::Course,
                current.as_ref(),
                true,
                &course,
                &next_course
            ),
            RouteAction::Defer(Screen::Course, Some(Link::Course("c2".to_owned(), "overview")))
        );
        assert_eq!(
            route_action(
                Screen::Course,
                current.as_ref(),
                false,
                &course,
                &next_course
            ),
            RouteAction::Apply(Screen::Course, Some(Link::Course("c2".to_owned(), "overview")))
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &course),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Home, None, true, &root, &root),
            RouteAction::Stay
        );
        let foreign = entry_for("acme", Some("/learn/other/course/c1".to_owned()));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &foreign),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &foreign),
            RouteAction::Stay
        );
    }

    #[test]
    fn same_route_record_change_applies_before_detail_reads() {
        let first = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let second = entry_for("acme", Some("/learn/acme/course/c2".to_owned()));
        let current = Some(Link::Course("c1".to_owned(), "overview"));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &first, &second),
            RouteAction::Apply(Screen::Course, Some(Link::Course("c2".to_owned(), "overview")))
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &first, &second),
            RouteAction::Defer(Screen::Course, Some(Link::Course("c2".to_owned(), "overview")))
        );
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let sync_at = mount.find("let prev_entry = seen_entry.peek()").expect("sync entry");
        let read_at = mount.find("let active = *screen.read()").expect("screen read");
        let key_at = mount.find("let course_record_key").expect("course key");
        let effect_at = mount.find("let effect_entry = entry.clone();").expect("effect entry");
        assert!(gate_at < sync_at && sync_at < read_at && sync_at < key_at);
        assert!(sync_at < effect_at);
        let sync = &mount[sync_at..effect_at];
        assert!(sync.contains("route_action("));
        assert!(sync.contains("apply_link("));
        assert!(sync.contains("seen_entry.set(entry.clone())"));
        assert!(sync.contains("pending_route.set(Some((target, link)))"));
        assert_ne!(
            view_key(Screen::Course, "acme", &erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context"), Some("c1")),
            view_key(Screen::Course, "acme", &erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context"), Some("c2"))
        );
    }

    #[test]
    fn route_tick_is_read_first_and_back_navigation_passes_the_guard() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let tick = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick");
        let stand = mount.find("crate::select::stand").expect("stand");
        assert!(tick < stand);
        assert_eq!(mount.matches("use_route_tick()").count(), 1);
        assert!(mount.contains("route_action("));
        assert!(mount.contains("pending_route"));
    }

    #[test]
    fn legacy_list_and_section_deep_links_open_tabs_and_records() {
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses".to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignments".to_owned())),
            Entry::Tab(Screen::Assignments, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/mine".to_owned())),
            Entry::Tab(Screen::Mine, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings".to_owned())),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings/learners".to_owned())),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses?x=1".to_owned())),
            Entry::Tab(Screen::Courses, Some("x=1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/assignment/a1/overview".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/courses".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/course/c1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/extra".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/course/c1/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings/bogus".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn legacy_holding_list_links_open_typed_tabs_in_scope() {
        for (legacy, alias, tab) in [
            (
                "/holdings/acme/knowledge/learning/courses",
                "/learn/acme/courses",
                Screen::Courses,
            ),
            (
                "/holdings/acme/knowledge/learning/assignments",
                "/learn/acme/assignments",
                Screen::Assignments,
            ),
            (
                "/holdings/acme/knowledge/learning/mine",
                "/learn/acme/mine",
                Screen::Mine,
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(legacy.to_owned())),
                Entry::Tab(tab, None),
                "{legacy}"
            );
            assert_eq!(
                entry_for("acme", Some(legacy.to_owned())),
                entry_for("acme", Some(alias.to_owned())),
                "{legacy}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{legacy}?x=1"))),
                Entry::Tab(tab, Some("x=1".to_owned())),
                "{legacy}"
            );
            assert_eq!(
                entry_for("acme", Some(format!("{legacy}#details"))),
                Entry::Tab(tab, None),
                "{legacy}"
            );
            assert_eq!(path_slug(legacy).as_deref(), Some("acme"), "{legacy}");
            assert_eq!(
                holding_slug("", Some(legacy)),
                Some("acme".to_owned()),
                "{legacy}"
            );
            assert_eq!(
                holding_slug("acme", Some(legacy)),
                Some("acme".to_owned()),
                "{legacy}"
            );
            assert_eq!(
                holding_slug("acme", Some(&legacy.replacen("acme", "other", 1))),
                None,
                "{legacy}"
            );
            let root = entry_for("acme", Some("/learn/acme".to_owned()));
            assert_eq!(root, Entry::Tab(Screen::Courses, None), "{legacy}");
            if tab == Screen::Courses {
                assert_eq!(
                    follow(&root, &entry_for("acme", Some(legacy.to_owned()))),
                    None,
                    "{legacy}"
                );
            } else {
                assert_eq!(
                    follow(&root, &entry_for("acme", Some(legacy.to_owned()))),
                    Some((tab, None)),
                    "{legacy}"
                );
            }
        }
        assert_eq!(
            follow(
                &entry_for("acme", Some("/learn/acme".to_owned())),
                &entry_for(
                    "acme",
                    Some("/holdings/acme/knowledge/learning/assignments".to_owned())
                )
            ),
            Some((Screen::Assignments, None))
        );
        assert_eq!(
            follow(
                &entry_for("acme", Some("/learn/acme".to_owned())),
                &entry_for(
                    "acme",
                    Some("/holdings/acme/knowledge/learning/mine".to_owned())
                )
            ),
            Some((Screen::Mine, None))
        );
        assert_eq!(
            follow(
                &Entry::Tab(Screen::Courses, None),
                &Entry::Tab(Screen::Courses, None)
            ),
            None
        );
        assert_eq!(
            holding_slug("", Some("/holdings/ACME/knowledge/learning/mine")),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/mine?x=a b".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments?x=a b".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/other/knowledge/learning/courses",
            "/holdings/other/knowledge/learning/assignments",
            "/holdings/other/knowledge/learning/mine",
            "/holdings/other/branches/main/knowledge/learning/assignments",
            "/holdings/other/@record/knowledge/learning/assignments",
            "/holdings/other/@record/knowledge/learning/mine",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/knowledge/learning/assignments".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn bare_learning_opens_courses_or_mine_in_scope_and_fails_closed_outside_it() {
        let bare = "/holdings/acme/knowledge/learning";
        for (raw, tab, preserved) in [
            (bare.to_owned(), Screen::Courses, None),
            (format!("{bare}?view=courses"), Screen::Courses, None),
            (format!("{bare}?view=Mine"), Screen::Courses, None),
            (format!("{bare}?view="), Screen::Courses, None),
            (format!("{bare}?view=mine&view=mine"), Screen::Courses, None),
            (format!("{bare}?view=mine"), Screen::Mine, None),
            (format!("{bare}?%76iew=mine"), Screen::Mine, None),
            (format!("{bare}?view=%6dine"), Screen::Mine, None),
            (
                format!("{bare}?filter=a&filter=b&view=mine"),
                Screen::Mine,
                Some("filter=a&filter=b"),
            ),
            (
                format!("{bare}?filter=a&filter=b"),
                Screen::Courses,
                Some("filter=a&filter=b"),
            ),
            (format!("{bare}?x=1#details"), Screen::Courses, Some("x=1")),
            (format!("{bare}?section=assignments"), Screen::Courses, None),
            (
                format!("{bare}?view=mine&section=courses"),
                Screen::Mine,
                None,
            ),
            (
                "/holdings/acme/branches/main/knowledge/learning".to_owned(),
                Screen::Courses,
                None,
            ),
            (
                "/holdings/acme/departments/ops/knowledge/learning?view=mine".to_owned(),
                Screen::Mine,
                None,
            ),
            (
                "/holdings/acme/branches/main/departments/ops/knowledge/learning?view=mine&filter=a&filter=b"
                    .to_owned(),
                Screen::Mine,
                Some("filter=a&filter=b"),
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Tab(tab, preserved.map(str::to_owned)),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/knowledge/learning/mine?filter=a&filter=b&q=safety&cursor=c1&detailKind=course"
                        .to_owned()
                )
            ),
            Entry::Tab(
                Screen::Mine,
                Some(
                    "filter=a&filter=b&q=safety&cursor=c1&detailKind=course".to_owned()
                )
            )
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/courses?filter=a&filter=b".to_owned())
            ),
            Entry::Tab(Screen::Courses, Some("filter=a&filter=b".to_owned()))
        );
        assert_eq!(
            follow(
                &Entry::Tab(Screen::Courses, Some("filter=a".to_owned())),
                &Entry::Tab(Screen::Mine, Some("filter=a".to_owned()))
            ),
            Some((Screen::Mine, None))
        );
        assert_eq!(
            follow(
                &Entry::Tab(Screen::Courses, None),
                &Entry::Tab(Screen::Courses, Some("filter=a".to_owned()))
            ),
            Some((Screen::Courses, None))
        );
        assert_eq!(
            entry_for("acme", Some(bare.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/courses".to_owned())
            )
        );
        assert_eq!(
            entry_for("acme", Some(format!("{bare}?view=mine"))),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/mine".to_owned())
            )
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme?view=mine".to_owned())),
            Entry::Tab(Screen::Mine, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme".to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme?filter=a".to_owned())),
            Entry::Tab(Screen::Courses, Some("filter=a".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/knowledge/learning".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some(format!("{bare}/"))),
            Entry::Nav
        );
        for raw in [
            "/holdings/other/knowledge/learning",
            "/holdings/other/knowledge/learning?view=mine",
            "/holdings/other/@record/knowledge/learning",
            "/holdings/other/branches/main/knowledge/learning?view=mine",
            "/holdings/ACME/knowledge/learning?view=mine",
            "/learn/other?view=mine",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for raw in [
            format!("{bare}?x=a b"),
            format!("{bare}?view=mine&x=%zz"),
            format!("{bare}?view=mine x"),
            format!("{bare}?view=mine&x=a\\b"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(path_slug(bare), Some("acme".to_owned()));
        assert_eq!(holding_slug("", Some(bare)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(bare)), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/holdings/other/knowledge/learning")),
            None
        );
        assert_eq!(
            holding_slug("", Some("/holdings/ACME/knowledge/learning")),
            None
        );
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        assert_eq!(
            follow(&course, &entry_for("acme", Some(format!("{bare}?view=mine")))),
            Some((Screen::Mine, None))
        );
        assert_eq!(
            follow(&course, &entry_for("acme", Some(bare.to_owned()))),
            Some((Screen::Courses, None))
        );
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.find("Gate::Open").expect("gate") < mount.find("Screen::Mine =>").expect("mine tab"));
        assert!(mount.find("Gate::Open").expect("gate") < mount.find("Screen::Courses =>").expect("courses tab"));
    }

    #[test]
    fn legacy_holding_course_record_link_opens_typed_course_in_scope() {
        let legacy = "/holdings/acme/knowledge/learning/records/learning_course/c1";
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            entry_for("acme", Some("/learn/acme/course/c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}?recordSection=overview"))),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}#details"))),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}/overview"))),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}/overview"))),
            entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("{legacy}/overview?recordSection=overview"))
            ),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(path_slug(legacy).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(legacy)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(legacy)), Some("acme".to_owned()));
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(legacy.to_owned()))),
            Some((Screen::Course, Some(Link::Course("c1".to_owned(), "overview"))))
        );
        for raw in [
            "/holdings/other/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/knowledge/learning/records/learning_course",
            "/holdings/acme/knowledge/learning/records/learning_course/",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/overview/",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/overview?recordSection=history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/extra",
            "/holdings/acme/knowledge/learning/records/learning_course/has space",
            "/holdings/acme/knowledge/learning/records/learning_course/ c1",
            "/holdings/acme/knowledge/learning/records/learning_course/c1 ",
            "/holdings/acme/knowledge/learning/records/learning_course/c%2f1",
            "/holdings/acme/knowledge/learning/records/learning_course/c\\1",
            "/holdings/acme/knowledge/learning/records/learning_course/..",
            "/holdings/acme/knowledge/learning/records/learning_course/c1?recordSection=history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/knowledge/learning/records/learning_course/c1")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/courses".to_owned())
            ),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/knowledge/learning/records/learning_course/c1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CoursePane("c1".to_owned(), "overview"))
        );
    }

    #[test]
    fn legacy_holding_assignment_record_link_opens_typed_assignment_in_scope() {
        let legacy = "/holdings/acme/knowledge/learning/assignments/a1/overview";
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(legacy.to_owned())),
            entry_for("acme", Some("/learn/acme/assignment/a1/overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            ),
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}?recordSection=overview"))),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{legacy}#details"))),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(path_slug(legacy).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(legacy)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(legacy)), Some("acme".to_owned()));
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(legacy.to_owned()))),
            Some((
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            ))
        );
        for raw in [
            "/holdings/other/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/knowledge/learning/assignments/",
            "/holdings/acme/knowledge/learning/assignments/a1/",
            "/holdings/acme/knowledge/learning/assignments/a1/history",
            "/holdings/acme/knowledge/learning/assignments/a1/Overview",
            "/holdings/acme/knowledge/learning/assignments/a1/extra",
            "/holdings/acme/knowledge/learning/assignments/a1/overview/extra",
            "/holdings/acme/knowledge/learning/assignments/has space/overview",
            "/holdings/acme/knowledge/learning/assignments/ a1/overview",
            "/holdings/acme/knowledge/learning/assignments/a1 /overview",
            "/holdings/acme/knowledge/learning/assignments/a%2f1/overview",
            "/holdings/acme/knowledge/learning/assignments/a\\1/overview",
            "/holdings/acme/knowledge/learning/assignments/../overview",
            "/holdings/acme/knowledge/learning/assignments/a1/overview?recordSection=history",
            "/holdings/acme/knowledge/learning/assignments/a1/history?recordSection=overview",
            "/holdings/acme/knowledge/learning/assignments/a1?recordSection=history",
            "/holdings/acme/knowledge/learning/assignments/a1/overview?recordSection=overview&recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments".to_owned())
            ),
            Entry::Tab(Screen::Assignments, None)
        );
    }

    #[test]
    fn record_drawer_course_and_assignment_links_open_directly_in_scope() {
        let course = "/holdings/acme/@record/knowledge/learning/records/learning_course/c1";
        for raw in [
            course.to_owned(),
            format!("{course}/overview"),
            format!("{course}?recordSection=overview"),
            format!("{course}#details"),
            format!("{course}/overview?recordSection=overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::CoursePane("c1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_ne!(
            entry_for("acme", Some(course.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/records/learning_course/c1".to_owned())
            )
        );
        assert_eq!(path_slug(course).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(course)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(course)), Some("acme".to_owned()));
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(course.to_owned()))),
            Some((
                Screen::Course,
                Some(Link::CoursePane("c1".to_owned(), "overview"))
            ))
        );
        let assignment = "/holdings/acme/@record/knowledge/learning/assignments/a1";
        for raw in [
            assignment.to_owned(),
            format!("{assignment}/overview"),
            format!("{assignment}?recordSection=overview"),
            format!("{assignment}#details"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::AssignmentPane("a1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_ne!(
            entry_for("acme", Some(assignment.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            )
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(path_slug(assignment).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(assignment)), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some(assignment)),
            Some("acme".to_owned())
        );
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(assignment.to_owned()))),
            Some((
                Screen::Assignment,
                Some(Link::AssignmentPane("a1".to_owned(), "overview"))
            ))
        );
        for raw in [
            "/holdings/other/@record/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/@record/knowledge/learning/records/learning_course",
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c1/",
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c1/history",
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c1?recordSection=history",
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c%2f1/overview",
            "/holdings/other/@record/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/history",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/",
            "/holdings/acme/@record/knowledge/learning/assignments/a1?recordSection=history",
            "/holdings/acme/@record/knowledge/learning/assignments/a%2f1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/knowledge/learning/assignments".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn holding_record_assignment_pane_binds_typed_entry_and_fails_closed() {
        let pane = "/holdings/acme/@record/knowledge/learning/assignments/a1";
        for raw in [
            pane.to_owned(),
            format!("{pane}/overview"),
            format!("{pane}?recordSection=overview"),
            format!("{pane}#details"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::AssignmentPane("a1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/assignments/a1/overview".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        for raw in [
            "/holdings/other/@record/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/history",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/Overview",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/overview?recordSection=history",
            "/holdings/acme/@record/knowledge/learning/assignments/a1?recordSection=history",
            "/holdings/acme/@record/knowledge/learning/assignments/a%2f1/overview",
            "/holdings/acme/@record/knowledge/learning/assignments/a1/overview/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug("acme", Some(pane)),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/knowledge/learning/assignments/a1/overview")
            ),
            None
        );
    }

    #[test]
    fn assignment_pane_return_to_standalone_preserves_id_on_open_and_return() {
        let pane_raw = "/holdings/acme/@record/knowledge/learning/assignments/a1/overview";
        let pane = entry_for("acme", Some(pane_raw.to_owned()));
        let standalone =
            entry_for("acme", Some("/learn/acme/assignment/a1/overview".to_owned()));
        let pane_link = Link::AssignmentPane("a1".to_owned(), "overview");
        let standalone_link = Link::Assignment("a1".to_owned(), "overview");
        assert_eq!(pane, Entry::Link(pane_link.clone()));
        assert_eq!(standalone, Entry::Link(standalone_link.clone()));
        assert_ne!(pane, standalone);
        assert_eq!(
            follow(&standalone, &pane),
            Some((Screen::Assignment, Some(pane_link.clone())))
        );
        assert_eq!(
            follow(&pane, &standalone),
            Some((Screen::Assignment, Some(standalone_link.clone())))
        );
        assert_eq!(
            route_action(
                Screen::Assignment,
                Some(&pane_link),
                true,
                &pane,
                &standalone
            ),
            RouteAction::Defer(Screen::Assignment, Some(standalone_link.clone()))
        );
        assert_eq!(
            route_action(
                Screen::Assignment,
                Some(&pane_link),
                false,
                &pane,
                &standalone
            ),
            RouteAction::Apply(Screen::Assignment, Some(standalone_link.clone()))
        );
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&pane, &root), Some((Screen::Courses, None)));
        assert_eq!(
            route_action(Screen::Assignment, Some(&pane_link), true, &pane, &root),
            RouteAction::Defer(Screen::Courses, None)
        );
        assert_eq!(
            follow(&root, &pane),
            Some((Screen::Assignment, Some(pane_link.clone())))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/knowledge/learning/assignments/a1/history"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(entry_for("other", Some(pane_raw.to_owned())), Entry::Unavailable);
    }

    #[test]
    fn section_query_on_course_and_assignment_links_fails_closed_on_conflict() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/assignment/a1?section=overview".to_owned())
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1?%72ecordSection=%6fverview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/course/c1/overview?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/learn/acme/learner/p1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        for raw in [
            "/learn/acme/course/c1?recordSection=history",
            "/learn/acme/course/c1?recordSection=overview&recordSection=overview",
            "/learn/acme/course/c1?section=overview&record%53ection=history",
            "/learn/acme/course/c1/overview?recordSection=history",
            "/learn/acme/assignment/a1?recordSection=",
            "/learn/acme/assignment/a1?recordSection=%zz",
            "/learn/acme/assignment/a1?recordSection=%68istory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn assignment_record_section_preserves_validated_section() {
        assert_eq!(assignment_section("overview"), Some("overview"));
        assert_eq!(assignment_section("history"), None);
        assert_eq!(assignment_section(""), None);
        assert_eq!(assignment_section("Overview"), None);
        assert_eq!(assignment_section(" overview"), None);
        for raw in [
            "/learn/acme/assignment/a1",
            "/learn/acme/assignment/a1/overview",
            "/learn/acme/assignment/a1?section=overview",
            "/learn/acme/assignment/a1?recordSection=overview",
            "/learn/acme/assignment/a1/overview?recordSection=overview",
            "/learn/acme/assignment/a1/overview?section=%6fverview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Assignment("a1".to_owned(), "overview")),
                "{raw}"
            );
        }
        for raw in [
            "/learn/acme/assignment/a1/history",
            "/learn/acme/assignment/a1/Overview",
            "/learn/acme/assignment/a1/overview?recordSection=history",
            "/learn/acme/assignment/a1/overview?section=overview&section=overview",
            "/learn/acme/assignment/a1?section=history",
            "/learn/other/assignment/a1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn assignment_section_link_follows_and_defers_when_dirty() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let sectioned = entry_for(
            "acme",
            Some("/learn/acme/assignment/a1/overview".to_owned()),
        );
        let link = Some(Link::Assignment("a1".to_owned(), "overview"));
        assert_eq!(
            follow(&course, &sectioned),
            Some((Screen::Assignment, link.clone()))
        );
        let current = Some(Link::Course("c1".to_owned(), "overview"));
        assert_eq!(
            route_action(
                Screen::Assignment,
                link.as_ref(),
                true,
                &sectioned,
                &sectioned
            ),
            RouteAction::Stay
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &sectioned),
            RouteAction::Defer(Screen::Assignment, link)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &sectioned),
            RouteAction::Apply(
                Screen::Assignment,
                Some(Link::Assignment("a1".to_owned(), "overview"))
            )
        );
    }

    #[test]
    fn assignment_record_section_renders_through_section_surface() {
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(
            prod.contains("AssignmentRecordSection(port.0, slug, id, Some(section.to_owned()))")
        );
        assert!(
            prod.contains("AssignmentRecordPaneSection(port.0, slug, id, Some(section.to_owned()))")
        );
        assert!(!prod.contains("AssignmentRecord(port.0, slug, id)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(source.contains("assignment_section.set(section)"));
        assert!(mount.contains("assignment_section.set(\"overview\")"));
        assert!(mount.contains("section: open_assignment_section"));
        assert!(mount.contains("Link::Assignment(id, _)"));
        assert!(mount.contains("Link::AssignmentPane(id, _)"));
        assert!(mount.contains("AssignmentPaneView"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let view_at = mount.find("AssignmentView").expect("assignment view");
        assert!(gate_at < view_at);
    }

    #[test]
    fn course_record_section_renders_through_section_surface() {
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(
            prod.contains("CourseRecordSection(port.0, slug, id, Some(section.to_owned()))")
        );
        assert!(!prod.contains("CourseRecord(port.0, slug, id)"));
        assert!(!prod.contains("CourseRecord,"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(source.contains("course_section.set(section)"));
        assert!(mount.contains("course_section.set(\"overview\")"));
        assert!(mount.contains("section: open_course_section"));
        assert!(mount.contains("Link::Course(id, _)"));
        assert!(mount.contains("Link::CoursePane(id, _)"));
        assert!(mount.contains("CourseView"));
        assert!(mount.contains("CoursePaneView"));
        assert!(prod.contains("CourseRecordPaneSection(port.0, slug, id, Some(section.to_owned()))"));
        for raw in [
            "/learn/acme/course/c1",
            "/learn/acme/course/c1/overview",
            "/holdings/acme/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Course("c1".to_owned(), "overview")),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/knowledge/learning/records/learning_course/c1/overview".to_owned())
            ),
            Entry::Link(Link::CoursePane("c1".to_owned(), "overview"))
        );
        for raw in [
            "/learn/acme/course/c1/history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/history",
            "/holdings/acme/knowledge/learning/records/learning_course/c1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn holding_record_course_pane_binds_typed_entry_and_defers_when_dirty() {
        let pane = "/holdings/acme/@record/knowledge/learning/records/learning_course/c1";
        let full = "/holdings/acme/knowledge/learning/records/learning_course/c1";
        let pane_entry = entry_for("acme", Some(pane.to_owned()));
        let full_entry = entry_for("acme", Some(full.to_owned()));
        assert_eq!(
            pane_entry,
            Entry::Link(Link::CoursePane("c1".to_owned(), "overview"))
        );
        assert_eq!(
            full_entry,
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_ne!(pane_entry, full_entry);
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/@record/knowledge/learning/records/learning_course/c1/overview"
                        .to_owned()
                )
            ),
            pane_entry
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1".to_owned())
            ),
            full_entry
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1".to_owned())
            ),
            pane_entry
        );
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &pane_entry),
            Some((
                Screen::Course,
                Some(Link::CoursePane("c1".to_owned(), "overview"))
            ))
        );
        let pane_link = Link::CoursePane("c1".to_owned(), "overview");
        let full_link = Link::Course("c1".to_owned(), "overview");
        assert_eq!(
            route_action(Screen::Course, Some(&pane_link), true, &pane_entry, &full_entry),
            RouteAction::Defer(Screen::Course, Some(full_link.clone()))
        );
        assert_eq!(
            route_action(
                Screen::Course,
                Some(&pane_link),
                false,
                &pane_entry,
                &full_entry
            ),
            RouteAction::Apply(Screen::Course, Some(full_link.clone()))
        );
        assert_eq!(
            route_action(Screen::Course, Some(&full_link), true, &full_entry, &pane_entry),
            RouteAction::Defer(Screen::Course, Some(pane_link.clone()))
        );
        assert_eq!(
            route_action(Screen::Course, Some(&full_link), true, &full_entry, &full_entry),
            RouteAction::Stay
        );
        for raw in [
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c1/overview/extra",
            "/holdings/acme/@record/knowledge/learning/records/learning_course/c1?recordSection=overview&recordSection=overview",
            "/holdings/other/@record/knowledge/learning/records/learning_course/c1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn legacy_list_links_follow_back_transition_and_defer_when_dirty() {
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let overview = entry_for("acme", Some("/learn/acme/course/c1/overview".to_owned()));
        assert_eq!(overview, course);
        let courses = entry_for("acme", Some("/learn/acme/courses".to_owned()));
        assert_eq!(follow(&course, &courses), Some((Screen::Courses, None)));
        let current = Some(Link::Course("c1".to_owned(), "overview"));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &courses),
            RouteAction::Defer(Screen::Courses, None)
        );
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), false, &course, &courses),
            RouteAction::Apply(Screen::Courses, None)
        );
        let mine = entry_for("acme", Some("/learn/acme/mine".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(follow(&mine, &root), Some((Screen::Courses, None)));
        assert_eq!(follow(&courses, &courses), None);
        let foreign = entry_for("acme", Some("/learn/other/courses".to_owned()));
        assert_eq!(follow(&course, &foreign), None);
    }

    #[test]
    fn port_key_stable_until_actor_scope_or_slug_changes() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let headers = vec![
            ("host".to_owned(), "acme.example".to_owned()),
            ("cookie".to_owned(), "session=a".to_owned()),
        ];
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        let other_host = vec![
            ("host".to_owned(), "north.example".to_owned()),
            ("cookie".to_owned(), "session=a".to_owned()),
        ];
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &other_host,
                &context,
                Some("u-1")
            )
        );
        let no_cookie = vec![("host".to_owned(), "acme.example".to_owned())];
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &no_cookie,
                &context,
                Some("u-1")
            )
        );
        let other_cookie = vec![
            ("host".to_owned(), "acme.example".to_owned()),
            ("cookie".to_owned(), "session=b".to_owned()),
        ];
        let rotated = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &other_cookie,
            &context,
            Some("u-1"),
        );
        assert_eq!(first, rotated);
        assert!(!rotated.contains("session=a"));
        assert!(!rotated.contains("session=b"));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("side".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            context.clone().with_module("learn".to_owned()),
            context.clone().with_destination("main".to_owned()),
            context.clone().with_proof("proof-a".to_owned()),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let proof_a = context.clone().with_proof("proof-a".to_owned());
        let proof_b = context.clone().with_proof("proof-b".to_owned());
        let key_a = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &proof_a,
            Some("u-1"),
        );
        assert_eq!(
            key_a,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &proof_b,
                Some("u-1")
            )
        );
        assert!(!key_a.contains("proof-a"));
        let left = erpx_client::Context::new("a-b", "c", 1, 1, None, None).expect("context");
        let right = erpx_client::Context::new("a", "b-c", 1, 1, None, None).expect("context");
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &left,
                Some("u-1")
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &right,
                Some("u-1")
            )
        );
    }

    #[test]
    fn standalone_port_is_memoized_on_actor_scope_headers_and_slug() {
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let (live, actor, denied)"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let key_at = mount.find("let key = port_key(").expect("port key");
        let memo_at = mount
            .find("let mut port_memo = use_signal")
            .expect("port memo");
        let port_at = mount.find("HttpLearnPort::new").expect("port");
        let screen_at = mount.find("let mut screen = use_signal").expect("screen");
        assert!(gate_at < key_at && key_at < memo_at && memo_at < port_at);
        assert!(memo_at < screen_at);
        assert!(mount.contains("actor.as_deref()"));
        assert!(mount.contains("current.1 != stand.headers"));
        assert!(mount.contains("current.2 != proof"));
        assert!(mount.contains("memoized learn port"));
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains(".with_document_transport(learn_bytes(stand.base.clone()))"));
        assert!(!mount.contains("let port: Arc<dyn LearnPort> = Arc::new(http)"));
    }

    #[test]
    fn bare_nav_mounts_learn_index_and_non_bare_routes_stay() {
        let raws: [Option<String>; 3] = [
            None,
            Some("/".to_owned()),
            Some("/nowhere".to_owned()),
        ];
        for raw in raws {
            assert_eq!(entry_for("acme", raw), Entry::Nav);
        }
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let root = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(root, Entry::Tab(Screen::Courses, None));
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        assert_eq!(follow(&course, &root), Some((Screen::Courses, None)));
        assert_eq!(
            follow(&root, &course),
            Some((Screen::Course, Some(Link::Course("c1".to_owned(), "overview"))))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/courses".to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignments".to_owned())),
            Entry::Tab(Screen::Assignments, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/mine".to_owned())),
            Entry::Tab(Screen::Mine, None)
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/settings".to_owned())),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(course, Entry::Link(Link::Course("c1".to_owned(), "overview")));
        assert_eq!(
            entry_for("acme", Some("/learn/acme/assignment/a1".to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/acme/learner/p1".to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/learn/other/courses".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(prod.contains("LearnIndex"));
        assert!(prod.contains("LearnPort"));
        assert!(prod.contains("BytesTransport"));
        assert!(prod.contains("LearnIndex(port.0, slug)"));
        assert!(!prod.contains("LearnHome(port.0, slug)"));
        assert!(prod.contains("CourseList(port.0, slug, initial_search)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("Screen::Home =>"));
        assert!(mount.find("Gate::Open").expect("gate") < mount.find("HomeView").expect("view"));
    }

    #[test]
    fn tab_search_reads_single_q_only() {
        assert_eq!(tab_search(None), None);
        assert_eq!(tab_search(Some("")), None);
        assert_eq!(tab_search(Some("filter=a&filter=b")), None);
        assert_eq!(tab_search(Some("q=safety")), Some("safety".to_owned()));
        assert_eq!(
            tab_search(Some("filter=a&filter=b&q=safety%20basics")),
            Some("safety basics".to_owned())
        );
        assert_eq!(
            tab_search(Some(
                "q=%E0%B8%AA%E0%B8%A7%E0%B8%B1%E0%B8%AA%E0%B8%94%E0%B8%B5"
            )),
            Some("สวัสดี".to_owned())
        );
        assert_eq!(tab_search(Some("q=one&q=two")), None);
        assert_eq!(tab_search(Some("q")), Some(String::new()));
        assert_eq!(tab_search(Some("q=%zz")), None);
        assert_eq!(tab_search(Some("q=a&q=%zz")), None);
    }

    #[test]
    fn product_entry_alias_opens_home_in_scope_and_fails_closed_outside_it() {
        for raw in [
            "/product-entry",
            "/product-entry?product=learn",
            "/product-entry#top",
            "/dom/product-entry",
            "/blitz/product-entry",
            "/learn/acme/product-entry",
            "/holdings/acme/product-entry",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/product-entry".to_owned())),
            entry_for("acme", Some("/".to_owned()))
        );
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let product_entry = entry_for("acme", Some("/product-entry".to_owned()));
        assert_eq!(
            follow(&course, &product_entry),
            Some((Screen::Home, None))
        );
        assert_eq!(follow(&product_entry, &product_entry), None);
        for raw in [
            "/product-entry/",
            "/product-entry/extra",
            "/dom/product-entry/",
            "/dom/product-entry/extra",
            "/blitz/product-entry/",
            "/blitz/product-entry/extra",
            "/learn/other/product-entry",
            "/learn/acme/product-entry/",
            "/learn/acme/product-entry/extra",
            "/holdings/other/product-entry",
            "/holdings/acme/product-entry/",
            "/holdings/acme/product-entry/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&course, &entry_for("acme", Some("/holdings/other/product-entry".to_owned()))),
            None
        );
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fcourses";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/knowledge/learning/courses".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/knowledge/learning/courses".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/learn/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"
                ))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/knowledge/learning/courses".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let course = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let current = Some(Link::Course("c1".to_owned(), "overview"));
        assert_eq!(
            route_action(Screen::Course, current.as_ref(), true, &course, &role),
            RouteAction::Defer(
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/knowledge/learning/courses".to_owned(),
                    changed: false,
                }))
            )
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "learn-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_ne!(
            role_row_key("co-acme", &option),
            role_row_key("co-other", &option)
        );
        let source = include_str!("learn.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == role_company"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount.find("role.company == role_company").expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn role_choice_key_changes_on_context_or_entry_switch() {
        let held = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let entry = crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/knowledge/learning/courses".to_owned(),
            changed: false,
        };
        let base = role_choice_key("acme", &held, &entry);
        assert_eq!(base, role_choice_key("acme", &held, &entry));
        let company = erpx_client::Context::new(
            "co-other",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &company, &entry));
        let branched = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("east".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &branched, &entry));
        let reassigned = erpx_client::Context::new(
            "co-acme",
            "as-9",
            5,
            3,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(base, role_choice_key("acme", &reassigned, &entry));
        let other_company = crate::role_choice::RoleEntry {
            company: "co-other".to_owned(),
            next: entry.next.clone(),
            changed: false,
        };
        assert_ne!(base, role_choice_key("acme", &held, &other_company));
        let other_next = crate::role_choice::RoleEntry {
            company: entry.company.clone(),
            next: "/holdings/acme/knowledge/learning/assignments".to_owned(),
            changed: false,
        };
        assert_ne!(base, role_choice_key("acme", &held, &other_next));
        let changed_entry = crate::role_choice::RoleEntry {
            company: entry.company.clone(),
            next: entry.next.clone(),
            changed: true,
        };
        assert_ne!(base, role_choice_key("acme", &held, &changed_entry));
        assert_ne!(base, role_choice_key("other", &held, &entry));
        let source = include_str!("learn.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("key: \"{role_choice_key(&slug, &key_context, role)}\""));
    }

    #[test]
    fn legacy_holding_learner_settings_link_opens_typed_learner_in_scope() {
        let detail = "/holdings/acme/knowledge/learning/settings/learners/p1";
        assert_eq!(
            entry_for("acme", Some(detail.to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(detail.to_owned())),
            entry_for("acme", Some("/learn/acme/learner/p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(detail.to_owned())),
            entry_for("acme", Some("/learn/acme/settings/learners/p1".to_owned()))
        );
        for raw in [
            format!("{detail}?recordSection=overview"),
            format!("{detail}#details"),
            format!("{detail}?accountId=a1&personId=p1"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::Learner("p1".to_owned())),
                "{raw}"
            );
        }
        for (raw, preserved) in [
            ("/holdings/acme/knowledge/learning/settings", None),
            (
                "/holdings/acme/knowledge/learning/settings/learners",
                None,
            ),
            (
                "/holdings/acme/knowledge/learning/settings/learners?accountId=a1",
                Some("accountId=a1"),
            ),
            (
                "/learn/acme/settings/learners?accountId=a1",
                Some("accountId=a1"),
            ),
            (
                "/learn/acme/settings/learners?recordSection=overview",
                Some("recordSection=overview"),
            ),
            (
                "/learn/acme/settings?recordSection=overview",
                Some("recordSection=overview"),
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Tab(Screen::Settings, preserved.map(str::to_owned)),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1",
            "/holdings/acme/knowledge/learning/settings?personId=p1",
            "/holdings/acme/knowledge/learning/settings/learners?accountId=a1&personId=p1",
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1#details",
            "/holdings/acme/@record/knowledge/learning/settings/learners?personId=p1",
            "/learn/acme/settings/learners?personId=p1",
            "/learn/acme/settings?personId=p1",
            "/learn/acme/settings/learners?personId=p1&recordSection=overview",
            "/learn/acme/settings?personId=p1&recordSection=overview",
            "/learn/acme/settings/learners/p1?personId=p1",
            "/learn/acme/learner/p1?personId=p1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Learner("p1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/settings/learners?personId=p1".to_owned())
            ),
            entry_for(
                "acme",
                Some("/learn/acme/settings?personId=p1".to_owned())
            )
        );
        assert_eq!(
            follow(
                &entry_for("acme", Some("/learn/acme".to_owned())),
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/knowledge/learning/settings/learners?personId=p1"
                            .to_owned()
                    )
                )
            ),
            Some((Screen::Learner, Some(Link::Learner("p1".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/settings/learners".to_owned())
            ),
            entry_for("acme", Some("/learn/acme/settings".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/settings".to_owned())
            ),
            entry_for("acme", Some("/learn/acme/settings/learners".to_owned()))
        );
        assert_eq!(path_slug(detail).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(detail)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(detail)), Some("acme".to_owned()));
        let settings_root = "/holdings/acme/knowledge/learning/settings";
        assert_eq!(path_slug(settings_root).as_deref(), Some("acme"));
        assert_eq!(
            holding_slug("", Some(settings_root)),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some(settings_root)),
            Some("acme".to_owned())
        );
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(detail.to_owned()))),
            Some((Screen::Learner, Some(Link::Learner("p1".to_owned()))))
        );
        let record_detail = "/holdings/acme/@record/knowledge/learning/settings/learners/p1";
        assert_eq!(
            entry_for("acme", Some(record_detail.to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/knowledge/learning/settings/learners".to_owned())
            ),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(path_slug(record_detail).as_deref(), Some("acme"));
        assert_eq!(
            holding_slug("", Some(record_detail)),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some(record_detail)),
            Some("acme".to_owned())
        );
        let record_settings_root = "/holdings/acme/@record/knowledge/learning/settings";
        assert_eq!(
            entry_for("acme", Some(record_settings_root.to_owned())),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(path_slug(record_settings_root).as_deref(), Some("acme"));
        assert_eq!(
            holding_slug("", Some(record_settings_root)),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some(record_settings_root)),
            Some("acme".to_owned())
        );
        assert_eq!(
            follow(&shallow, &entry_for("acme", Some(record_detail.to_owned()))),
            Some((Screen::Learner, Some(Link::Learner("p1".to_owned()))))
        );
        for raw in [
            "/holdings/other/knowledge/learning/settings/learners/p1",
            "/holdings/acme/knowledge/learning/settings/learners/",
            "/holdings/acme/knowledge/learning/settings/learners/p1/",
            "/holdings/acme/knowledge/learning/settings/learners/p1/extra",
            "/holdings/acme/knowledge/learning/settings/learners/has space",
            "/holdings/acme/knowledge/learning/settings/learners/ p1",
            "/holdings/acme/knowledge/learning/settings/learners/p1 ",
            "/holdings/acme/knowledge/learning/settings/learners/p%2f1",
            "/holdings/acme/knowledge/learning/settings/learners/p\\1",
            "/holdings/acme/knowledge/learning/settings/learners/..",
            "/holdings/acme/knowledge/learning/settings/learners/%2e%2e",
            "/holdings/acme/knowledge/learning/settings/learners/p1?recordSection=history",
            "/holdings/acme/knowledge/learning/settings/learners/p1?recordSection=overview&recordSection=overview",
            "/holdings/acme/knowledge/learning/settings/bogus",
            "/holdings/acme/knowledge/learning/settings/learners/p1/overview",
            "/holdings/other/@record/knowledge/learning/settings/learners/p1",
            "/holdings/acme/@record/knowledge/learning/settings/learners/p1/extra",
            "/learn/other/settings/learners/p1",
            "/learn/acme/settings/learners/p1?recordSection=history",
            "/learn/acme/settings/learners/%2e%2e",
            "/holdings/acme/knowledge/learning/settings/learners?personId=",
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1&personId=p2",
            "/holdings/acme/knowledge/learning/settings/learners?accountId=a1&accountId=a2",
            "/holdings/acme/knowledge/learning/settings/learners?accountId=",
            "/holdings/acme/knowledge/learning/settings/learners?accountId",
            "/holdings/acme/knowledge/learning/settings/learners?personId=has%20space",
            "/holdings/acme/knowledge/learning/settings/learners?personId=a+b",
            "/holdings/acme/knowledge/learning/settings/learners?personId=%zz",
            "/holdings/acme/knowledge/learning/settings/learners?personId=%2e%2e",
            "/holdings/acme/knowledge/learning/settings/learners?accountId=%zz&personId=p1",
            "/holdings/acme/knowledge/learning/settings?personId=p1&personId=p1",
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1&%70ersonId=p2",
            "/holdings/acme/knowledge/learning/settings/learners?%70ersonId=p1&personId=p2",
            "/holdings/acme/knowledge/learning/settings/learners?accountId=a1&%61ccountId=a2",
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1&personId=%70%32",
            "/learn/acme/settings?personId=p1&%70ersonId=p2",
            "/learn/acme/settings/learners?personId=p1&recordSection=history",
            "/learn/acme/settings?personId=p1&recordSection=history",
            "/learn/acme/settings/learners?recordSection=history",
            "/learn/acme/settings?recordSection=history",
            "/learn/acme/settings/learners?personId=p1&recordSection=overview&recordSection=overview",
            "/learn/acme/settings?personId=p1&recordSection=overview&recordSection=overview",
            "/holdings/acme/knowledge/learning/settings/learners?personId=p1&recordSection=history",
            "/holdings/acme/knowledge/learning/settings?personId=p1&recordSection=history",
            "/holdings/acme/knowledge/learning/settings/learners?recordSection=history",
            "/holdings/acme/knowledge/learning/settings?recordSection=history",
            "/learn/acme/settings/learners?personId=",
            "/learn/acme/settings?personId=p1&personId=p2",
            "/learn/other/settings/learners?personId=p1",
            "/holdings/acme/knowledge/learning/settings/learners/p1?personId=p2",
            "/holdings/acme/knowledge/learning/settings/learners/p1?personId=",
            "/holdings/acme/knowledge/learning/settings/learners/p1?accountId=%zz&personId=p1",
            "/holdings/acme/@record/knowledge/learning/settings/learners/p1?personId=p2",
            "/holdings/acme/branches/main/knowledge/learning/settings/learners/p1?personId=p2",
            "/learn/acme/settings/learners/p1?personId=p2",
            "/learn/acme/learner/p1?personId=p2",
            "/learn/acme/learner/p1?personId=",
            "/learn/acme/learner/p1?recordSection=history",
            "/learn/other/learner/p1?personId=p1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/settings/learners/p1")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/knowledge/learning/settings/learners/p1")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/knowledge/learning/settings/learners/p1")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/knowledge/learning/settings")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/@record/knowledge/learning/settings")
            ),
            None
        );
    }

    #[test]
    fn shell_launch_opens_the_typed_learn_destination_in_scope() {
        let course = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1";
        assert_eq!(
            entry_for("acme", Some(course.to_owned())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some(course.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning/records/learning_course/c1".to_owned())
            )
        );
        assert_eq!(
            entry_for("acme", Some("/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fassignments%2Fa1".to_owned())),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/blitz/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fknowledge%2Flearning%2Fassignments%2Fa1".to_owned())),
            Entry::Link(Link::AssignmentPane("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fknowledge%2Flearning%2Fsettings%2Flearners%2Fp1".to_owned())),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fsettings".to_owned())),
            Entry::Tab(Screen::Settings, None)
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning".to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%3Fview%3Dmine".to_owned())),
            Entry::Tab(Screen::Mine, None)
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fproduct-entry".to_owned())),
            Entry::Nav
        );
        let role_launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fknowledge%252Flearning";
        match entry_for("acme", Some(role_launch.to_owned())) {
            Entry::Link(Link::RoleChoice(role)) => {
                assert_eq!(role.company, "co-acme");
                assert_eq!(role.next, "/holdings/acme/knowledge/learning");
            }
            other => panic!("launch role recovery must open role choice, got {other:?}"),
        }
        let first = entry_for("acme", Some("/learn/acme/course/c1".to_owned()));
        let second = entry_for("acme", Some(course.to_owned()));
        assert_eq!(follow(&first, &second), None);
        let next_course = entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc2".to_owned()));
        assert_eq!(
            follow(&first, &next_course),
            Some((Screen::Course, Some(Link::Course("c2".to_owned(), "overview"))))
        );
    }

    #[test]
    fn shell_launch_fails_closed_on_unsafe_or_unscoped_redirection() {
        for raw in [
            "/launch",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co+acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2F",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%252Fholdings%252Facme%252Fknowledge%252Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%5Clearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fac2fe%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2F%2e%2e",
            "/launch/",
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/dom/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/blitz/launch/?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let long_company = "x".repeat(129);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId={long_company}&next=%2Fholdings%2Facme%2Fknowledge%2Flearning"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(launch_params(Some("companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning")), Some(("co-acme".to_owned(), "/holdings/acme/knowledge/learning".to_owned())));
        assert_eq!(launch_params(Some("companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning&next=%2Fholdings%2Facme%2Fhome")), None);
        assert_eq!(launch_company(Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning")), Some("co-acme".to_owned()));
        assert_eq!(launch_company(Some("/dom/launch?companyId=co-acme&next=%2Fx")), Some("co-acme".to_owned()));
        assert_eq!(launch_company(Some("/learn/acme/course/c1")), None);
        assert_eq!(launch_company(Some("/launch?next=%2Fx")), None);
        assert_eq!(launch_company(None), None);
    }

    #[test]
    fn shell_launch_derives_the_slug_from_next_and_keeps_company_scope_at_mount() {
        let launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1";
        assert_eq!(path_slug(launch).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(launch)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(launch)), Some("acme".to_owned()));
        assert_eq!(
            holding_slug(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fknowledge%2Flearning")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2FACME%2Fknowledge%2Flearning")
            ),
            None
        );
        assert_eq!(
            path_slug("/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fknowledge%2Flearning"),
            None
        );
        assert_eq!(path_slug("/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning").as_deref(), Some("acme"));
        let source = include_str!("learn.rs");
        let start = source.find("pub fn LearnStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let company_at = mount.find("launch_company(raw.as_deref())").expect("launch company");
        assert!(gate_at < company_at);
        assert!(mount.contains("company.as_str() != key_context.company()"));
        assert!(mount.contains("Entry::Unavailable"));
        assert!(mount.contains(
            "launch_recovery(&slug, raw.as_deref(), key_context.company(), &entry)"
        ));
        assert!(mount.contains("reentry_path(&role.company, &role.next)"));
        assert!(source.contains("next: return_to()"));
    }

    #[test]
    fn shell_launch_holdings_form_opens_the_typed_destination() {
        let next = "%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1";
        let held = format!("/holdings/acme/launch?companyId=co-acme&next={next}");
        assert_eq!(
            entry_for("acme", Some(held.clone())),
            Entry::Link(Link::Course("c1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fassignments%2Fa1"
                ))
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning"
                ))
            ),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning"
                ))
            ),
            entry_for(
                "acme",
                Some("/holdings/acme/knowledge/learning".to_owned())
            )
        );
        assert_eq!(path_slug(&held).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(&held)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(&held)), Some("acme".to_owned()));
        assert_eq!(
            launch_company(Some(&held)),
            Some("co-acme".to_owned())
        );
        assert_eq!(
            launch_company(Some("/holdings/acme/launch/extra?companyId=co-acme&next=%2Fx")),
            None
        );
        assert_eq!(
            launch_company(Some("/holdings/ACME/launch?companyId=co-acme&next=%2Fx")),
            None
        );
        for raw in [
            "/holdings/other/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fknowledge%2Flearning",
            "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/holdings/acme/launch?next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fknowledge%2Flearning",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(path_slug("/holdings/acme/launch/extra?companyId=co-acme&next=%2Fx"), None);
        assert_eq!(path_slug("/holdings/ACME/launch?companyId=co-acme&next=%2Fx"), None);
    }

    #[test]
    fn shell_launch_fails_closed_on_malformed_branch_or_department_slug() {
        let long_branch = "a".repeat(129);
        for raw in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2FMAIN%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2F%2e%2e%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2FOPS%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fdepartments%2FOPS%2Fknowledge%2Flearning",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2F%2e%2e%2Fknowledge%2Flearning",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2F{long_branch}%2Fknowledge%2Flearning"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2F{long_branch}%2Fknowledge%2Flearning"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fknowledge%2Flearning".to_owned())
            ),
            Entry::Tab(Screen::Courses, None)
        );
    }

    #[test]
    fn shell_launch_company_mismatch_recovers_role_choice_without_opening_destination() {
        let raw = "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1";
        let entry = entry_for("acme", Some(raw.to_owned()));
        assert_eq!(entry, Entry::Link(Link::Course("c1".to_owned(), "overview")));
        assert_eq!(
            launch_recovery("acme", Some(raw), "co-acme", &entry),
            Some(RoleEntry {
                company: "co-other".to_owned(),
                next: "/holdings/acme/knowledge/learning/records/learning_course/c1".to_owned(),
                changed: true,
            })
        );
        assert_eq!(launch_recovery("acme", Some(raw), "co-other", &entry), None);
        let scoped = "/holdings/acme/branches/main/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1";
        let scoped_entry = entry_for("acme", Some(scoped.to_owned()));
        assert_eq!(scoped_entry, Entry::Link(Link::Course("c1".to_owned(), "overview")));
        assert_eq!(
            launch_company(Some(scoped)),
            Some("co-other".to_owned())
        );
        assert_eq!(path_slug(scoped).as_deref(), Some("acme"));
        assert_eq!(
            launch_recovery("acme", Some(scoped), "co-acme", &scoped_entry),
            Some(RoleEntry {
                company: "co-other".to_owned(),
                next: "/holdings/acme/knowledge/learning/records/learning_course/c1".to_owned(),
                changed: true,
            })
        );
        assert_eq!(
            launch_recovery("acme", Some(scoped), "co-other", &scoped_entry),
            None
        );
        let scoped_dept = "/holdings/acme/branches/main/departments/ops/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning";
        assert_eq!(
            launch_company(Some(scoped_dept)),
            Some("co-other".to_owned())
        );
        assert_eq!(path_slug(scoped_dept).as_deref(), Some("acme"));
        for bad_scoped in [
            "/holdings/acme/branches/MAIN/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/branches/main/launch/extra?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/branches/main/departments/OPS/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
        ] {
            assert_eq!(launch_company(Some(bad_scoped)), None, "{bad_scoped}");
            assert_eq!(path_slug(bad_scoped), None, "{bad_scoped}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/launch/extra?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        let held = "/holdings/acme/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning";
        let held_entry = entry_for("acme", Some(held.to_owned()));
        assert_eq!(held_entry, Entry::Tab(Screen::Courses, None));
        assert_eq!(
            launch_recovery("acme", Some(held), "co-acme", &held_entry),
            Some(RoleEntry {
                company: "co-other".to_owned(),
                next: "/holdings/acme/knowledge/learning".to_owned(),
                changed: true,
            })
        );
        for bad in [
            "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            "/launch?companyId=co-other&next=%2Fholdings%2Fother%2Fknowledge%2Flearning",
            "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fbranches%2FMAIN%2Fknowledge%2Flearning",
            "/launch?companyId=co-other&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fknowledge%2Flearning",
        ] {
            let bad_entry = entry_for("acme", Some(bad.to_owned()));
            assert_eq!(bad_entry, Entry::Unavailable, "{bad}");
            assert_eq!(
                launch_recovery("acme", Some(bad), "co-acme", &bad_entry),
                None,
                "{bad}"
            );
        }
        assert_eq!(launch_recovery("acme", None, "co-acme", &Entry::Nav), None);
        assert_eq!(
            launch_recovery("acme", Some("/learn/acme/course/c1"), "co-acme", &Entry::Nav),
            None
        );
    }

    #[test]
    fn launch_allows_launch_named_scope_and_ids_and_rejects_malformed_scoped_launch() {
        for raw in [
            "/holdings/acme/branches/MAIN/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/branches/MAIN/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/branches/main/departments/OPS/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
            "/holdings/acme/departments/OPS/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let branch_launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Flaunch%2Fknowledge%2Flearning";
        assert_eq!(
            entry_for("acme", Some(branch_launch.to_owned())),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for("acme", Some(branch_launch.to_owned())),
            entry_for(
                "acme",
                Some("/holdings/acme/branches/launch/knowledge/learning".to_owned())
            )
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Flaunch%2Fknowledge%2Flearning".to_owned())
            ),
            Entry::Tab(Screen::Courses, None)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Course("launch".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Flaunch%2Foverview".to_owned())
            ),
            Entry::Link(Link::Course("launch".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fassignments%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Assignment("launch".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fsettings%2Flearners%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Learner("launch".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Flaunch%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Course("launch".to_owned(), "overview"))
        );
        for raw in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Flaunch%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fcourses%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Fassignments%2Fa1%2Flaunch",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn scoped_holding_detail_links_preserve_record_ids() {
        for (scoped, plain) in [
            (
                "/holdings/acme/branches/main/knowledge/learning/records/learning_course/c1",
                "/holdings/acme/knowledge/learning/records/learning_course/c1",
            ),
            (
                "/holdings/acme/departments/ops/knowledge/learning/records/learning_course/c1/overview",
                "/holdings/acme/knowledge/learning/records/learning_course/c1/overview",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/knowledge/learning/assignments/a1/overview",
                "/holdings/acme/knowledge/learning/assignments/a1/overview",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/@record/knowledge/learning/assignments/a1",
                "/holdings/acme/@record/knowledge/learning/assignments/a1",
            ),
            (
                "/holdings/acme/branches/main/@record/knowledge/learning/records/learning_course/c1",
                "/holdings/acme/@record/knowledge/learning/records/learning_course/c1",
            ),
            (
                "/holdings/acme/departments/ops/knowledge/learning/settings/learners/p1",
                "/holdings/acme/knowledge/learning/settings/learners/p1",
            ),
            (
                "/holdings/acme/branches/main/departments/ops/knowledge/learning/courses",
                "/holdings/acme/knowledge/learning/courses",
            ),
            (
                "/holdings/acme/branches/main/knowledge/learning/mine",
                "/holdings/acme/knowledge/learning/mine",
            ),
        ] {
            assert_eq!(
                entry_for("acme", Some(scoped.to_owned())),
                entry_for("acme", Some(plain.to_owned())),
                "{scoped}"
            );
            assert_eq!(path_slug(scoped).as_deref(), Some("acme"), "{scoped}");
            assert_eq!(
                holding_slug("acme", Some(scoped)),
                Some("acme".to_owned()),
                "{scoped}"
            );
            assert_eq!(
                holding_slug("", Some(scoped)),
                Some("acme".to_owned()),
                "{scoped}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/knowledge/learning/assignments/a1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Assignment("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/@record/knowledge/learning/assignments/a1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::AssignmentPane("a1".to_owned(), "overview"))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/knowledge/learning/settings/learners?personId=p1"
                        .to_owned()
                )
            ),
            Entry::Link(Link::Learner("p1".to_owned()))
        );
        let shallow = entry_for("acme", Some("/learn/acme".to_owned()));
        assert_eq!(
            follow(
                &shallow,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/branches/main/knowledge/learning/records/learning_course/c1"
                            .to_owned()
                    )
                )
            ),
            Some((Screen::Course, Some(Link::Course("c1".to_owned(), "overview"))))
        );
        for raw in [
            "/holdings/other/branches/main/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main/knowledge/learning/records/learning_course/c1/history",
            "/holdings/acme/branches/main/knowledge/learning/assignments/a1/history",
            "/holdings/acme/branches/main/knowledge/learning/assignments/a1/overview?recordSection=history",
            "/holdings/acme/branches//knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/Main/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main%2Fevil/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main/branches/east/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/departments/ops/branches/main/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main/@record/branches/east/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main/@record/departments/ops/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/departments/ops/@record/branches/main/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/branches/east/knowledge/learning/assignments/a1",
            "/holdings/acme/@record/branches/east/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/@record/departments/ops/knowledge/learning/records/learning_course/c1",
            "/holdings/acme/branches/main/departments/OPS/knowledge/learning/assignments/a1/overview",
            "/holdings/acme/branches/main/knowledge/learning/records/learning_course/c%2f1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(path_slug("/holdings/acme/branches/Main/knowledge/learning/records/learning_course/c1"), None);
        assert_eq!(
            holding_slug("acme", Some("/holdings/other/branches/main/knowledge/learning/records/learning_course/c1")),
            None
        );
        let source = include_str!("learn.rs");
        let prod = &source[..source.find("#[cfg(test)]").expect("tests")];
        assert!(prod.contains("AssignmentRecordSection(port.0, slug, id, Some(section.to_owned()))"));
        assert!(prod.contains("AssignmentRecordPaneSection(port.0, slug, id, Some(section.to_owned()))"));
        assert!(prod.contains("CourseRecordSection(port.0, slug, id, Some(section.to_owned()))"));
        assert!(!prod.contains("CourseRecord(port.0, slug, id)"));
    }
}
