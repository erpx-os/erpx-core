use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, origin_of, setting};
use super::company_selector::stored_company_selector;
use super::{
    Live, blocked_transport, client_transport, held_context, learn_upload_ok, pct_decode,
    record_id_ok, upload_segment_ok, with_selector_header,
};

#[cfg(not(target_arch = "wasm32"))]
use super::visit_download_dir;

#[cfg(target_arch = "wasm32")]
use super::recruit_xhr_text;

#[derive(Clone)]
pub(super) struct ProjectsPort(pub(super) Arc<dyn erpx_projects_product_ui::ProjectsPort>);

impl PartialEq for ProjectsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_projects_port(
    held: Option<erpx_client::Context>,
    user_id: Option<String>,
) -> ProjectsPort {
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
            Some(projects_bytes(
                client_transport(config.fingerprint.clone()),
                config.base.clone(),
            )),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
            None,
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
    let mut http = erpx_projects_product_ui::HttpProjectsPort::new(base, slug, headers, transport);
    if let Some(bytes) = bytes {
        http = http.with_upload_transport(bytes);
    }
    if let Some(context) = context {
        http = http.with_context(context);
    }
    if let Some(user_id) = user_id {
        http = http.with_context_user(user_id);
    }
    ProjectsPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ProjectsScreen {
    Home,
    Projects,
    Record,
    Milestones,
    Members,
    Wbs,
    Actuals,
    Graph,
    Handoffs,
    Tasks,
    TaskNew,
    Structure,
    Attachments,
    Workers,
}

pub(super) fn projects_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 100).then(|| id.to_owned())
}

pub(super) fn project_section(text: &str) -> Option<&'static str> {
    erpx_projects_product_ui::record_section_of(text.trim())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProjectsLink {
    Record(String, &'static str),
    Wbs(String),
    Milestones(String),
    Members(String),
    Graph(String),
    TaskNew(String, Option<String>),
    Worker {
        account: Option<String>,
        person: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ProjectsEntry {
    Nav,
    Index,
    List,
    Link(ProjectsLink),
    Unavailable,
}

pub(super) fn projects_link_id_ok(id: &str) -> bool {
    record_id_ok(id) && !id.contains('/')
}

pub(super) fn projects_worker_id_ok(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && id.len() <= 180
        && id.bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

pub(super) fn projects_worker_id(text: &str) -> Option<String> {
    let id = text.trim();
    projects_worker_id_ok(id).then(|| id.to_owned())
}

pub(super) fn projects_section_query(raw: &str) -> Result<Option<&'static str>, ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok(None);
    };
    let mut section = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if pct_decode(key).ok_or(())? != "recordSection" {
            continue;
        }
        if section.is_some() {
            return Err(());
        }
        let value = pct_decode(value).ok_or(())?;
        if value.is_empty() {
            return Err(());
        }
        section = Some(erpx_projects_product_ui::record_section_of(&value).ok_or(())?);
    }
    Ok(section)
}

pub(super) fn projects_worker_query(raw: &str) -> Result<(Option<String>, Option<String>), ()> {
    let bare = raw.split('#').next().unwrap_or_default();
    let Some(query) = bare.split_once('?').map(|(_, query)| query) else {
        return Ok((None, None));
    };
    let mut account = None;
    let mut person = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(key).ok_or(())?;
        let slot = match key.as_str() {
            "accountId" => &mut account,
            "personId" => &mut person,
            _ => continue,
        };
        if slot.is_some() {
            return Err(());
        }
        let value = pct_decode(value).ok_or(())?;
        if !projects_worker_id_ok(&value) {
            return Err(());
        }
        *slot = Some(value);
    }
    Ok((account, person))
}

pub(super) fn projects_due_query(raw: &str) -> Option<String> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut seen: Option<Option<String>> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if pct_decode(key).as_deref() != Some("dueDate") {
            continue;
        }
        if seen.is_some() {
            return None;
        }
        seen = Some(pct_decode(value).and_then(|value| {
            let value = value.trim();
            (!value.is_empty()
                && value.chars().count() <= 180
                && !value.contains('/')
                && !value.contains('\\')
                && !value.chars().any(|ch| ch.is_control() || ch.is_whitespace()))
            .then(|| value.to_owned())
        }));
    }
    seen.flatten()
}

pub(super) fn projects_scope_seg_ok(raw: &str) -> bool {
    pct_decode(raw).is_some_and(|value| {
        !value.is_empty()
            && value != "."
            && value != ".."
            && !value.contains('/')
            && !value.chars().any(char::is_control)
    })
}

pub(super) fn projects_scoped_parts(parts: &[&str]) -> Option<Result<Vec<String>, ()>> {
    let seg = |index: usize| parts.get(index).copied().unwrap_or("");
    let branch_at = seg(3) == "branches" && seg(5) == "projects-routines";
    let dept_at = seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "projects-routines";
    let head_at = seg(3) == "departments" && seg(5) == "projects-routines";
    let branch_rec_at =
        seg(3) == "branches" && seg(5) == "@record" && seg(6) == "projects-routines";
    let dept_rec_at = seg(3) == "branches"
        && seg(5) == "departments"
        && seg(7) == "@record"
        && seg(8) == "projects-routines";
    let head_rec_at =
        seg(3) == "departments" && seg(5) == "@record" && seg(6) == "projects-routines";
    let at = if branch_at && projects_scope_seg_ok(seg(4)) {
        6
    } else if dept_at && projects_scope_seg_ok(seg(4)) && projects_scope_seg_ok(seg(6)) {
        8
    } else if head_at && projects_scope_seg_ok(seg(4)) {
        6
    } else if branch_rec_at && projects_scope_seg_ok(seg(4)) && seg(4) != "@record" {
        7
    } else if dept_rec_at
        && projects_scope_seg_ok(seg(4))
        && seg(4) != "@record"
        && projects_scope_seg_ok(seg(6))
        && seg(6) != "@record"
    {
        9
    } else if head_rec_at && projects_scope_seg_ok(seg(4)) && seg(4) != "@record" {
        7
    } else if branch_at || dept_at || head_at || branch_rec_at || dept_rec_at || head_rec_at {
        return Some(Err(()));
    } else {
        return None;
    };
    let mut norm = vec![
        String::new(),
        parts[1].to_owned(),
        parts[2].to_owned(),
        "projects-routines".to_owned(),
    ];
    norm.extend(parts[at..].iter().map(|seg| seg.to_string()));
    Some(Ok(norm))
}

pub(super) fn projects_entry(slug: &str, raw: Option<String>) -> ProjectsEntry {
    let Some(raw) = raw else {
        return ProjectsEntry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with("/holdings/") {
        return ProjectsEntry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 {
        return ProjectsEntry::Nav;
    }
    let record_scoped_at = [3usize, 5, 7].into_iter().find(|&index| {
        parts.get(index) == Some(&"@record")
            && (index == 3
                || (index == 5
                    && matches!(parts.get(3), Some(&"branches" | &"departments")))
                || (index == 7
                    && parts.get(3) == Some(&"branches")
                    && parts.get(5) == Some(&"departments")))
    });
    if let Some(at) = record_scoped_at {
        if parts.get(at + 1) != Some(&"projects-routines")
            && parts.contains(&"projects-routines")
        {
            return ProjectsEntry::Unavailable;
        }
    }
    let mut owned: Vec<String>;
    let parts: Vec<&str> = if parts[3] == "projects-routines" {
        parts
    } else if parts[3] == "@record" && parts.get(4) == Some(&"projects-routines") {
        owned = vec![
            String::new(),
            parts[1].to_owned(),
            parts[2].to_owned(),
            "projects-routines".to_owned(),
        ];
        owned.extend(parts[5..].iter().map(|seg| seg.to_string()));
        owned.iter().map(String::as_str).collect()
    } else {
        match projects_scoped_parts(&parts) {
            Some(Ok(norm)) => {
                owned = norm;
                owned.iter().map(String::as_str).collect()
            }
            Some(Err(())) => return ProjectsEntry::Unavailable,
            None => return ProjectsEntry::Nav,
        }
    };
    let Some(decoded_slug) = pct_decode(parts[2]) else {
        return ProjectsEntry::Unavailable;
    };
    if slug.is_empty() || decoded_slug != slug {
        return ProjectsEntry::Unavailable;
    }
    if parts.len() == 4 {
        return ProjectsEntry::Index;
    }
    if parts[4] != "projects" {
        return ProjectsEntry::Nav;
    }
    if parts.len() == 5 {
        return ProjectsEntry::List;
    }
    if parts[5] == "settings" {
        if parts.len() > 8 || (parts.len() >= 7 && parts[6] != "workers") {
            return ProjectsEntry::Unavailable;
        }
        let path_person = if parts.len() == 8 {
            let Some(person) = pct_decode(parts[7]) else {
                return ProjectsEntry::Unavailable;
            };
            if !projects_worker_id_ok(&person) || person == "." || person == ".." {
                return ProjectsEntry::Unavailable;
            }
            Some(person)
        } else {
            None
        };
        return match projects_worker_query(&raw) {
            Ok((account, person))
                if path_person
                    .as_ref()
                    .is_none_or(|path| person.as_ref().is_none_or(|query| path == query)) =>
            {
                ProjectsEntry::Link(ProjectsLink::Worker {
                    account,
                    person: person.or(path_person),
                })
            }
            _ => ProjectsEntry::Unavailable,
        };
    }
    let Some(id) = pct_decode(parts[5]) else {
        return ProjectsEntry::Unavailable;
    };
    if !projects_link_id_ok(&id) {
        return ProjectsEntry::Unavailable;
    }
    if parts.len() == 7 && pct_decode(parts[6]).as_deref() == Some("wbs") {
        return match projects_section_query(&raw) {
            Ok(None) => ProjectsEntry::Link(ProjectsLink::Wbs(id)),
            _ => ProjectsEntry::Unavailable,
        };
    }
    if parts.len() == 7 {
        let seg = pct_decode(parts[6]);
        let link = match seg.as_deref() {
            Some("milestones") => Some(ProjectsLink::Milestones(id.clone())),
            Some("members") => Some(ProjectsLink::Members(id.clone())),
            Some("graph") => Some(ProjectsLink::Graph(id.clone())),
            _ => None,
        };
        if let Some(link) = link {
            return match projects_section_query(&raw) {
                Ok(None) => ProjectsEntry::Link(link),
                _ => ProjectsEntry::Unavailable,
            };
        }
    }
    if parts.len() == 8
        && pct_decode(parts[6]).as_deref() == Some("tasks")
        && pct_decode(parts[7]).as_deref() == Some("new")
    {
        return match projects_section_query(&raw) {
            Ok(None) => {
                ProjectsEntry::Link(ProjectsLink::TaskNew(id, projects_due_query(&raw)))
            }
            _ => ProjectsEntry::Unavailable,
        };
    }
    let path_section = match parts.len() {
        6 => None,
        7 => match pct_decode(parts[6]).as_deref() {
            Some(section) if !section.is_empty() => {
                match erpx_projects_product_ui::record_section_of(section) {
                    Some(section) => Some(section),
                    None => return ProjectsEntry::Unavailable,
                }
            }
            _ => return ProjectsEntry::Unavailable,
        },
        _ => return ProjectsEntry::Unavailable,
    };
    let query_section = match projects_section_query(&raw) {
        Ok(section) => section,
        Err(()) => return ProjectsEntry::Unavailable,
    };
    if let (Some(path), Some(query)) = (path_section, query_section) {
        if path != query {
            return ProjectsEntry::Unavailable;
        }
    }
    let section = path_section
        .or(query_section)
        .unwrap_or_else(erpx_projects_product_ui::default_record_section);
    ProjectsEntry::Link(ProjectsLink::Record(id, section))
}

pub(super) fn projects_seed(entry: ProjectsEntry, initial: Option<String>) -> Option<String> {
    match entry {
        ProjectsEntry::Index
        | ProjectsEntry::List
        | ProjectsEntry::Link(ProjectsLink::Record(..))
        | ProjectsEntry::Link(ProjectsLink::Wbs(..))
        | ProjectsEntry::Link(ProjectsLink::Milestones(..))
        | ProjectsEntry::Link(ProjectsLink::Members(..))
        | ProjectsEntry::Link(ProjectsLink::Graph(..))
        | ProjectsEntry::Link(ProjectsLink::TaskNew(..))
        | ProjectsEntry::Link(ProjectsLink::Worker { .. }) => {
            initial.or_else(|| Some("projects".to_owned()))
        }
        _ => initial,
    }
}

pub(super) fn projects_follow(prev: &ProjectsEntry, next: &ProjectsEntry) -> Option<ProjectsEntry> {
    if prev == next || *next == ProjectsEntry::Unavailable {
        return None;
    }
    Some(next.clone())
}

pub(super) fn projects_back_href(slug: &str) -> Option<String> {
    let href = erpx_projects_product_ui::projects_root_href(slug)?;
    if crate::safe_nav_href(&href) {
        return Some(href);
    }
    let expected = format!(
        "/holdings/{}/projects-routines/projects",
        erpx_client::wire::escape(slug)
    );
    (href == expected
        && href.chars().count() <= crate::MAX_NAV_HREF
        && !href.contains('\\')
        && !href.contains("//")
        && !href.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && crate::front_access::valid_return_path(&href))
        .then_some(href)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn projects_synthesized_route(slug: &str) -> Option<String> {
    if erpx_projects_product_ui::projects_root_href(slug).is_none() {
        return None;
    }
    if let Some(id) = setting("ERPX_PROJECT_ID").and_then(|value| projects_id(&value)) {
        return Some(format!(
            "/holdings/{slug}/projects-routines/projects/{id}"
        ));
    }
    setting("ERPX_PROJECT_PERSON_ID")
        .and_then(|value| projects_worker_id(&value))
        .map(|id| format!("/holdings/{slug}/projects-routines/projects/settings/workers/{id}"))
}

pub(super) fn projects_raw_route(slug: &str) -> Option<String> {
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
        if let Some(route) = setting("ERPX_PROJECTS_ROUTE") {
            return Some(route);
        }
        projects_synthesized_route(slug)
    }
}

#[cfg(test)]
#[test]
fn projects_id_trims_and_rejects_empty_and_long() {
    assert_eq!(projects_id("  p1  "), Some("p1".to_owned()));
    assert_eq!(projects_id(""), None);
    assert_eq!(projects_id("   "), None);
    assert_eq!(projects_id(&"x".repeat(100)), Some("x".repeat(100)));
    assert_eq!(projects_id(&"x".repeat(101)), None);
}

#[cfg(test)]
#[test]
fn projects_worker_id_trims_and_matches_link_bounds() {
    assert_eq!(projects_worker_id("  p1  "), Some("p1".to_owned()));
    assert_eq!(projects_worker_id(""), None);
    assert_eq!(projects_worker_id("   "), None);
    assert_eq!(projects_worker_id(&"x".repeat(101)), Some("x".repeat(101)));
    assert_eq!(projects_worker_id(&"x".repeat(180)), Some("x".repeat(180)));
    assert_eq!(projects_worker_id(&"x".repeat(181)), None);
    assert_eq!(projects_worker_id("."), None);
    assert_eq!(projects_worker_id(".."), None);
    assert_eq!(projects_worker_id("has space"), None);
    assert_eq!(projects_worker_id("café"), None);
    assert_eq!(projects_worker_id("a+b"), None);
    assert_eq!(projects_worker_id("person@1"), None);
}

#[cfg(test)]
#[test]
fn project_section_keeps_supported_sections_and_rejects_unknown() {
    assert_eq!(project_section(""), Some("overview"));
    assert_eq!(project_section(" overview "), Some("overview"));
    assert_eq!(project_section("tasks"), Some("tasks"));
    assert_eq!(project_section("structure"), Some("structure"));
    assert_eq!(project_section("actuals"), Some("actuals"));
    assert_eq!(project_section("handoff"), Some("handoff"));
    assert_eq!(project_section("documents"), Some("documents"));
    assert_eq!(project_section("bogus"), None);
    assert_eq!(project_section("Tasks"), None);
}

#[cfg(test)]
#[test]
fn projects_entry_seeds_typed_detail_in_the_matching_workspace() {
    assert_eq!(projects_entry("acme", None), ProjectsEntry::Nav);
    assert_eq!(projects_entry("acme", Some("/".to_owned())), ProjectsEntry::Nav);
    assert_eq!(
        projects_entry("acme", Some("/holdings/acme/finance/journals".to_owned())),
        ProjectsEntry::Nav
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/tasks/t1".to_owned())
        ),
        ProjectsEntry::Nav
    );
    assert_eq!(
        projects_entry("acme", Some("/holdings/acme/projects-routines".to_owned())),
        ProjectsEntry::Index
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects".to_owned())
        ),
        ProjectsEntry::List
    );
    for (raw, section) in [
        ("/holdings/acme/projects-routines/projects/p1", "overview"),
        ("/holdings/acme/projects-routines/projects/p1/overview", "overview"),
        ("/holdings/acme/projects-routines/projects/p1/tasks", "tasks"),
        ("/holdings/acme/projects-routines/projects/p1/structure", "structure"),
        ("/holdings/acme/projects-routines/projects/p1/actuals", "actuals"),
        ("/holdings/acme/projects-routines/projects/p1/handoff", "handoff"),
        ("/holdings/acme/projects-routines/projects/p1/documents", "documents"),
        ("/holdings/acme/projects-routines/projects/p1?recordSection=tasks", "tasks"),
        ("/holdings/acme/projects-routines/projects/p1/tasks?recordSection=tasks", "tasks"),
        ("/holdings/%61cme/projects-routines/projects/p1/%74asks", "tasks"),
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Link(ProjectsLink::Record("p1".to_owned(), section)),
            "{raw}"
        );
    }
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: None,
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers?accountId=a1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("a1".to_owned()),
            person: None,
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers/person-9".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-9".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers?personId=person-9".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-9".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers?accountId=a1&personId=p1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("a1".to_owned()),
            person: Some("p1".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers?personId=p1&accountId=a1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("a1".to_owned()),
            person: Some("p1".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9&accountId=a1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("a1".to_owned()),
            person: Some("person-9".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: None,
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings?personId=person-1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-1".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings?accountId=a1&personId=p1".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("a1".to_owned()),
            person: Some("p1".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers?personId=person-1_2.3:4".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-1_2.3:4".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some(format!(
                "/holdings/acme/projects-routines/projects/settings/workers?accountId={}",
                "x".repeat(101)
            ))
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: Some("x".repeat(101)),
            person: None,
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some(format!(
                "/holdings/acme/projects-routines/projects/settings/workers?personId={}",
                "x".repeat(180)
            ))
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("x".repeat(180)),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some(format!(
                "/holdings/acme/projects-routines/projects/settings/workers/{}",
                "x".repeat(180)
            ))
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("x".repeat(180)),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/projects-routines/projects/settings/workers/person-1_2.3:4".to_owned())
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-1_2.3:4".to_owned()),
        })
    );
    let record = projects_entry(
        "acme",
        Some("/holdings/acme/projects-routines/projects/p1/tasks".to_owned()),
    );
    assert_eq!(projects_follow(&ProjectsEntry::Nav, &record), Some(record.clone()));
    assert_eq!(projects_follow(&record, &record), None);
    assert_eq!(
        projects_follow(&record, &ProjectsEntry::Unavailable),
        None
    );
    assert_eq!(
        projects_back_href("acme").as_deref(),
        Some("/holdings/acme/projects-routines/projects")
    );
    assert_eq!(projects_back_href(""), None);
    assert_eq!(projects_back_href("a/b"), None);
    assert_eq!(projects_back_href(".."), None);
    assert_eq!(
        projects_back_href("a b").as_deref(),
        Some("/holdings/a%20b/projects-routines/projects")
    );
    assert_eq!(
        projects_back_href("a?b").as_deref(),
        Some("/holdings/a%3Fb/projects-routines/projects")
    );
}

#[cfg(test)]
#[test]
fn projects_seed_opens_typed_areas_only_for_valid_links() {
    assert_eq!(projects_seed(ProjectsEntry::List, None), Some("projects".to_owned()));
    assert_eq!(
        projects_seed(ProjectsEntry::List, Some("finance".to_owned())),
        Some("finance".to_owned())
    );
    assert_eq!(
        projects_seed(
            ProjectsEntry::Link(ProjectsLink::Record("p1".to_owned(), "overview")),
            None
        ),
        Some("projects".to_owned())
    );
    assert_eq!(
        projects_seed(
            ProjectsEntry::Link(ProjectsLink::Record("p1".to_owned(), "tasks")),
            Some("assets".to_owned())
        ),
        Some("assets".to_owned())
    );
    assert_eq!(projects_seed(ProjectsEntry::Nav, None), None);
    assert_eq!(
        projects_seed(ProjectsEntry::Unavailable, Some("projects".to_owned())),
        Some("projects".to_owned())
    );
    for raw in [
        "/holdings/acme/projects-routines/projects",
        "/holdings/acme/projects-routines/projects/p1",
        "/holdings/acme/projects-routines/projects/p1/wbs",
        "/holdings/acme/@record/projects-routines/projects/p1/wbs",
        "/holdings/acme/branches/main/projects-routines/projects/p1/wbs",
        "/holdings/acme/projects-routines/projects/p1/milestones",
        "/holdings/acme/projects-routines/projects/p1/members",
        "/holdings/acme/projects-routines/projects/p1/graph",
        "/holdings/acme/projects-routines/projects/p1/tasks/new",
        "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=2026-01-15",
    ] {
        assert_eq!(
            projects_seed(projects_entry("acme", Some(raw.to_owned())), None),
            Some("projects".to_owned()),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/other/projects-routines/projects/p1/wbs",
        "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/tasks/new?recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/milestones?recordSection=tasks",
        "/holdings/acme/finance/journals",
        "/holdings/acme/projects-routines/tasks/t1",
    ] {
        assert_eq!(
            projects_seed(projects_entry("acme", Some(raw.to_owned())), None),
            None,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_seed_opens_worker_and_index_areas_only_for_valid_links() {
    assert_eq!(
        projects_seed(
            ProjectsEntry::Link(ProjectsLink::Worker {
                account: Some("a1".to_owned()),
                person: Some("person-1".to_owned()),
            }),
            None
        ),
        Some("projects".to_owned())
    );
    assert_eq!(
        projects_seed(
            ProjectsEntry::Link(ProjectsLink::Worker {
                account: None,
                person: None,
            }),
            Some("finance".to_owned())
        ),
        Some("finance".to_owned())
    );
    assert_eq!(projects_seed(ProjectsEntry::Index, None), Some("projects".to_owned()));
    assert_eq!(
        projects_seed(ProjectsEntry::Index, Some("assets".to_owned())),
        Some("assets".to_owned())
    );
    for raw in [
        "/holdings/acme/projects-routines",
        "/holdings/acme/@record/projects-routines",
        "/holdings/acme/branches/main/projects-routines",
        "/holdings/acme/departments/ops/projects-routines",
        "/holdings/acme/branches/main/departments/ops/@record/projects-routines",
        "/holdings/acme/projects-routines/projects/settings/workers",
        "/holdings/acme/projects-routines/projects/settings/workers/person-1",
        "/holdings/acme/projects-routines/projects/settings/workers?personId=person-1",
        "/holdings/acme/projects-routines/projects/settings/workers/person-1?accountId=a1",
        "/holdings/acme/@record/projects-routines/projects/settings/workers/person-1",
        "/holdings/acme/branches/main/@record/projects-routines/projects/settings/workers/person-1",
    ] {
        assert_eq!(
            projects_seed(projects_entry("acme", Some(raw.to_owned())), None),
            Some("projects".to_owned()),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/other/projects-routines",
        "/holdings/other/projects-routines/projects/settings/workers/person-1",
        "/holdings/acme/projects-routines/projects/settings/workers/has space",
        "/holdings/acme/projects-routines/projects/settings/workers/person-1?personId=person-2",
        "/holdings/acme/projects-routines/projects/settings/workers/person-1?accountId=has space",
        "/holdings/acme/projects-routines/projects/settings/bogus",
        "/holdings/acme/projects-routines/",
    ] {
        assert_eq!(
            projects_seed(projects_entry("acme", Some(raw.to_owned())), None),
            None,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_entry_fails_closed_on_unscoped_or_malformed_typed_links() {
    let base = "/holdings/acme/projects-routines/projects/p1";
    for raw in [
        "/holdings/other/projects-routines/projects/p1".to_owned(),
        "/holdings/%6fther/projects-routines/projects/p1".to_owned(),
        "/holdings//projects-routines/projects/p1".to_owned(),
        format!("{base}/bogus"),
        format!("{base}/Tasks"),
        format!("{base}/"),
        format!("{base}/tasks/extra"),
        "/holdings/acme/projects-routines/projects/".to_owned(),
        "/holdings/acme/projects-routines/projects/has space".to_owned(),
        format!("/holdings/acme/projects-routines/projects/{}", "x".repeat(101)),
        "/holdings/acme/projects-routines/projects/a%2Fb".to_owned(),
        "/holdings/acme/projects-routines/projects/%zz".to_owned(),
        "/holdings/acme/projects-routines/projects/%2e%2e".to_owned(),
        format!("{base}?recordSection=bogus"),
        format!("{base}?recordSection="),
        format!("{base}/tasks?recordSection=documents"),
        format!("{base}?recordSection=tasks&recordSection=tasks"),
        format!("{base}?recordSection=%zz"),
        "/holdings/acme/projects-routines/projects/settings/bogus".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/person-9/extra".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/has space".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/a%2Fb".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-8".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=%zz".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=%zz".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=a%2Fb".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=a1&accountId=a2".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=a1&personId=p1&personId=p2".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9&accountId=".to_owned(),
        format!("/holdings/acme/projects-routines/projects/settings/workers?accountId={}", "x".repeat(181)),
        format!("/holdings/acme/projects-routines/projects/settings/workers?personId={}", "x".repeat(181)),
        format!("/holdings/acme/projects-routines/projects/settings/workers/{}", "x".repeat(181)),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=caf%C3%A9".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=caf%C3%A9".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=a+b".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=a+b".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=person@1".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=has%20space".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/caf%C3%A9".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/%2e%2e".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers/%2e".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=%2e%2e".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=.".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?personId=..".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=%2e".to_owned(),
        "/holdings/acme/projects-routines/projects/settings/workers?accountId=..".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?personId=%2e%2e".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?accountId=.".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?accountId".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?personId=".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?personId=a+b".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?accountId=%zz".to_owned(),
        "/holdings/acme/projects-routines/projects/settings?personId=person-1&personId=person-2".to_owned(),
        format!("/holdings/acme/projects-routines/projects/settings?personId={}", "x".repeat(181)),
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.clone())),
            ProjectsEntry::Unavailable,
            "{raw}"
        );
    }
    assert_eq!(
        projects_entry(
            "northstar",
            Some("/holdings/acme/projects-routines/projects/p1".to_owned())
        ),
        ProjectsEntry::Unavailable
    );
}

#[cfg(test)]
#[test]
fn projects_entry_wbs_opens_typed_wbs_in_the_matching_workspace() {
    for raw in [
        "/holdings/acme/projects-routines/projects/p1/wbs",
        "/holdings/acme/@record/projects-routines/projects/p1/wbs",
        "/holdings/acme/branches/main/projects-routines/projects/p1/wbs",
        "/holdings/acme/projects-routines/projects/p1/%77bs",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Link(ProjectsLink::Wbs("p1".to_owned())),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/other/projects-routines/projects/p1/wbs",
        "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/wbs?recordSection=bogus",
        "/holdings/acme/projects-routines/projects/p1/wbs/extra",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Unavailable,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_entry_task_new_opens_typed_task_new_in_the_matching_workspace() {
    for (raw, due) in [
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new",
            None,
        ),
        (
            "/holdings/acme/@record/projects-routines/projects/p1/tasks/new",
            None,
        ),
        (
            "/holdings/acme/branches/main/projects-routines/projects/p1/tasks/new",
            None,
        ),
        (
            "/holdings/acme/branches/main/departments/desk/projects-routines/projects/p1/tasks/new",
            None,
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/%74asks/%6eew",
            None,
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=2026-01-15",
            Some("2026-01-15".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=a&dueDate=b",
            None,
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=has%20space",
            None,
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=%zz",
            None,
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/tasks/new?other=x#?dueDate=2026-01-15",
            None,
        ),
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Link(ProjectsLink::TaskNew("p1".to_owned(), due)),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/other/projects-routines/projects/p1/tasks/new",
        "/holdings/%6fther/projects-routines/projects/p1/tasks/new",
        "/holdings/acme/projects-routines/projects/p1/tasks/new/extra",
        "/holdings/acme/projects-routines/projects/p1/tasks/new?recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/tasks/new?recordSection=bogus",
        "/holdings/acme/projects-routines/projects/p1/tasks/new?dueDate=2026-01-15&recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/%zz/new",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Unavailable,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_entry_milestones_members_graph_open_typed_screens_in_the_matching_workspace() {
    for (raw, link) in [
        (
            "/holdings/acme/projects-routines/projects/p1/milestones",
            ProjectsLink::Milestones("p1".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/members",
            ProjectsLink::Members("p1".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/graph",
            ProjectsLink::Graph("p1".to_owned()),
        ),
        (
            "/holdings/acme/@record/projects-routines/projects/p1/milestones",
            ProjectsLink::Milestones("p1".to_owned()),
        ),
        (
            "/holdings/acme/branches/main/projects-routines/projects/p1/members",
            ProjectsLink::Members("p1".to_owned()),
        ),
        (
            "/holdings/acme/branches/main/departments/desk/projects-routines/projects/p1/graph",
            ProjectsLink::Graph("p1".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/%6dilestones",
            ProjectsLink::Milestones("p1".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/%6dembers",
            ProjectsLink::Members("p1".to_owned()),
        ),
        (
            "/holdings/acme/projects-routines/projects/p1/%67raph?other=x",
            ProjectsLink::Graph("p1".to_owned()),
        ),
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Link(link),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/other/projects-routines/projects/p1/graph",
        "/holdings/%6fther/projects-routines/projects/p1/members",
        "/holdings/acme/projects-routines/projects/p1/milestones?recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/members?recordSection=bogus",
        "/holdings/acme/projects-routines/projects/p1/graph?recordSection=tasks&recordSection=tasks",
        "/holdings/acme/projects-routines/projects/p1/milestones/extra",
        "/holdings/acme/projects-routines/projects/p1/members/extra",
        "/holdings/acme/projects-routines/projects/p1/%zz",
        "/holdings/acme/projects-routines/projects/p1/%6demebers",
        "/holdings/acme/projects-routines/projects/p1/Milestones",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Unavailable,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_entry_record_slot_and_scoped_links_open_typed_records() {
    for (raw, section) in [
        (
            "/holdings/acme/@record/projects-routines/projects/p1",
            "overview",
        ),
        (
            "/holdings/acme/@record/projects-routines/projects/p1/tasks",
            "tasks",
        ),
        (
            "/holdings/acme/@record/projects-routines/projects/p1?recordSection=tasks",
            "tasks",
        ),
        (
            "/holdings/acme/branches/main/@record/projects-routines/projects/p1",
            "overview",
        ),
        (
            "/holdings/acme/departments/ops/@record/projects-routines/projects/p1",
            "overview",
        ),
        (
            "/holdings/acme/branches/main/departments/ops/@record/projects-routines/projects/p1/tasks",
            "tasks",
        ),
        (
            "/holdings/acme/branches/main/projects-routines/projects/p1",
            "overview",
        ),
        (
            "/holdings/acme/departments/ops/projects-routines/projects/p1/structure",
            "structure",
        ),
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Link(ProjectsLink::Record("p1".to_owned(), section)),
            "{raw}"
        );
    }
    for raw in [
        "/holdings/acme/branches/main/projects-routines/projects",
        "/holdings/acme/departments/ops/projects-routines/projects",
        "/holdings/acme/branches/main/departments/ops/@record/projects-routines/projects",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::List,
            "{raw}"
        );
    }
    assert_eq!(
        projects_entry(
            "acme",
            Some(
                "/holdings/acme/branches/main/@record/projects-routines/projects/settings/workers/person-1"
                    .to_owned()
            )
        ),
        ProjectsEntry::Link(ProjectsLink::Worker {
            account: None,
            person: Some("person-1".to_owned()),
        })
    );
    assert_eq!(
        projects_entry(
            "acme",
            Some("/holdings/acme/@record/finance/journals/jrn-1".to_owned())
        ),
        ProjectsEntry::Nav
    );
    for raw in [
        "/holdings/other/@record/projects-routines/projects/p1",
        "/holdings/acme/@record/@record/projects-routines/projects/p1",
        "/holdings/acme/branches/main/@record/@record/projects-routines/projects/p1",
        "/holdings/acme/@record/projects-routines/projects/p1/bogus",
        "/holdings/acme/@record/finance/projects-routines/projects/p1",
        "/holdings/acme/branches//projects-routines/projects/p1",
        "/holdings/acme/branches/ma%2Fy/projects-routines/projects/p1",
    ] {
        assert_eq!(
            projects_entry("acme", Some(raw.to_owned())),
            ProjectsEntry::Unavailable,
            "{raw}"
        );
    }
}

#[cfg(test)]
#[test]
fn projects_entry_panel_wires_typed_entry_and_back_to_list() {
    let file = include_str!("projects.rs");
    let source = &file[file
        .find("#[component]\npub(super) fn ProjectsHomeView")
        .expect("projects views")..];
    assert!(source.contains("projects_entry(&slug, projects_raw_route(&slug))"));
    assert!(source.contains("projects_back_href(&slug)"));
    assert!(source.contains("\"Back to list\""));
    assert!(source.contains("worker_text.set(person.clone().unwrap_or_default())"));
    assert!(source.contains("worker_pick.set(person);"));
    assert!(source.contains("disabled: projects_worker_id(&worker_value).is_none()"));
    assert!(source.contains("worker_pick.set(projects_worker_id(&worker_text.read()))"));
    assert!(!source.contains("if let Some(person) = &person {"));
    assert!(source.contains("section_text.set(String::new());"));
    assert!(source.contains("let mut section_pick: Signal<Option<String>>"));
    assert!(source.contains("linked_record.as_ref().map(|(_, section)| (*section).to_owned())"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Wbs(_)) => ProjectsScreen::Wbs"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Wbs(id)) => {"));
    assert!(source.contains("now == ProjectsScreen::Wbs && picked_id.is_some()"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::TaskNew(..)) => ProjectsScreen::TaskNew"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::TaskNew(id, due)) => {"));
    assert!(source.contains("now == ProjectsScreen::TaskNew && picked_id.is_some()"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Milestones(_)) => ProjectsScreen::Milestones"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Members(_)) => ProjectsScreen::Members"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Graph(_)) => ProjectsScreen::Graph"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Milestones(id)) => {"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Members(id)) => {"));
    assert!(source.contains("ProjectsEntry::Link(ProjectsLink::Graph(id)) => {"));
    assert!(source.contains("now == ProjectsScreen::Milestones && picked_id.is_some()"));
    assert!(source.contains("now == ProjectsScreen::Members && picked_id.is_some()"));
    assert!(source.contains("now == ProjectsScreen::Graph && picked_id.is_some()"));
    assert!(source.contains(
        "ProjectsEntry::Index | ProjectsEntry::Nav | ProjectsEntry::Unavailable => {"
    ));
    assert!(source.contains("ProjectsEntry::Index | ProjectsEntry::Nav => screen.set(ProjectsScreen::Home)"));
    let unavailable_at = source
        .find("entry == ProjectsEntry::Unavailable")
        .expect("unavailable gate");
    let back_at = source.find("\"Back to list\"").expect("back link");
    assert!(unavailable_at < back_at);
}

#[component]
pub(super) fn ProjectsHomeView(port: ProjectsPort, slug: String) -> Element {
    erpx_projects_product_ui::ProjectsRoot(port.0, slug)
}

#[component]
pub(super) fn ProjectListView(port: ProjectsPort, slug: String) -> Element {
    erpx_projects_product_ui::ProjectList(port.0, slug)
}

#[component]
pub(super) fn ProjectRecordSectionView(
    port: ProjectsPort,
    slug: String,
    id: String,
    section: String,
) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, section)
}

#[component]
pub(super) fn MilestoneListView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::MilestoneList(port.0, slug, id)
}

#[component]
pub(super) fn ProjectMembersView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectMembers(port.0, slug, id)
}

#[component]
pub(super) fn WbsRecordView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::WbsRecord(port.0, slug, id)
}

#[component]
pub(super) fn ProjectActualsView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, "actuals".to_owned())
}

#[component]
pub(super) fn ProjectGraphView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectGraphRecord(port.0, slug, id)
}

#[component]
pub(super) fn ProjectHandoffsView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, "handoff".to_owned())
}

#[component]
pub(super) fn ProjectTasksView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, "tasks".to_owned())
}

#[component]
pub(super) fn ProjectTaskNewView(port: ProjectsPort, slug: String, id: String, due: Option<String>) -> Element {
    erpx_projects_product_ui::screens::ProjectTaskNew(port.0, slug, id, due)
}

#[component]
pub(super) fn ProjectStructureView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, "structure".to_owned())
}

#[component]
pub(super) fn ProjectAttachmentsView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecordSection(port.0, slug, id, "documents".to_owned())
}

pub(super) struct WorkerSeedPort {
    pub(super) inner: Arc<dyn erpx_projects_product_ui::ProjectsPort>,
    pub(super) account: Option<String>,
    pub(super) person: Option<String>,
}

impl WorkerSeedPort {
    pub(super) fn seeded(
        &self,
        selection: &erpx_projects_product_ui::WorkerSelection,
    ) -> erpx_projects_product_ui::WorkerSelection {
        if selection.account_id.is_none() && selection.person_id == self.person {
            erpx_projects_product_ui::WorkerSelection {
                account_id: self.account.clone(),
                person_id: selection.person_id.clone(),
            }
        } else {
            selection.clone()
        }
    }
}

impl erpx_projects_product_ui::ProjectsPort for WorkerSeedPort {
    fn scope_stamp(&self) -> String {
        self.inner.scope_stamp()
    }

    fn list_projects<'a>(
        &'a self,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::ProjectPage> {
        Box::pin(async move { self.inner.list_projects().await })
    }

    fn get_project<'a>(
        &'a self,
        id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, Option<erpx_projects_product_ui::Project>> {
        Box::pin(async move { self.inner.get_project(id).await })
    }

    fn list_milestones<'a>(
        &'a self,
        project_id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::MilestonePage> {
        Box::pin(async move { self.inner.list_milestones(project_id).await })
    }

    fn get_wbs<'a>(
        &'a self,
        project_id: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, Option<erpx_projects_product_ui::Wbs>> {
        Box::pin(async move { self.inner.get_wbs(project_id).await })
    }

    fn get_worker_startup<'a>(
        &'a self,
        selection: &'a erpx_projects_product_ui::WorkerSelection,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerStartupView> {
        Box::pin(async move {
            let seeded = self.seeded(selection);
            self.inner.get_worker_startup(&seeded).await
        })
    }

    fn list_worker_accounts<'a>(
        &'a self,
        query: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerAccountsPage> {
        Box::pin(async move { self.inner.list_worker_accounts(query).await })
    }

    fn list_worker_people<'a>(
        &'a self,
        query: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::WorkerPeoplePage> {
        Box::pin(async move { self.inner.list_worker_people(query).await })
    }

    fn prepare_worker<'a>(
        &'a self,
        input: &'a erpx_projects_product_ui::PrepareWorker,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PrepareWorkerReceipt> {
        Box::pin(async move { self.inner.prepare_worker(input).await })
    }

    fn preview_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a erpx_projects_product_ui::WorkerPlacement,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PlacementPreview> {
        Box::pin(async move { self.inner.preview_worker_placement(person_id, input).await })
    }

    fn submit_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        input: &'a erpx_projects_product_ui::WorkerPlacement,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::PlacementReceipt> {
        Box::pin(async move { self.inner.submit_worker_placement(person_id, input).await })
    }

    fn cancel_worker_placement<'a>(
        &'a self,
        person_id: &'a str,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> erpx_projects_product_ui::port::Fut<'a, erpx_projects_product_ui::CancelWorkerReceipt> {
        Box::pin(async move {
            self.inner
                .cancel_worker_placement(person_id, case_id, expected_version, key)
                .await
        })
    }
}

#[component]
pub(super) fn ProjectWorkersView(
    port: ProjectsPort,
    slug: String,
    account: Option<String>,
    person: String,
) -> Element {
    let seed_person = if person.is_empty() {
        None
    } else {
        Some(person.clone())
    };
    let seeded: Arc<dyn erpx_projects_product_ui::ProjectsPort> = Arc::new(WorkerSeedPort {
        inner: port.0,
        account,
        person: seed_person,
    });
    erpx_projects_product_ui::ProjectWorkers(seeded, slug, person)
}

#[component]
pub(super) fn ProjectsPanel(port: ProjectsPort, slug: String) -> Element {
    let entry = projects_entry(&slug, projects_raw_route(&slug));
    let linked_screen = match &entry {
        ProjectsEntry::List => ProjectsScreen::Projects,
        ProjectsEntry::Link(ProjectsLink::Record(_, _)) => ProjectsScreen::Record,
        ProjectsEntry::Link(ProjectsLink::Wbs(_)) => ProjectsScreen::Wbs,
        ProjectsEntry::Link(ProjectsLink::Milestones(_)) => ProjectsScreen::Milestones,
        ProjectsEntry::Link(ProjectsLink::Members(_)) => ProjectsScreen::Members,
        ProjectsEntry::Link(ProjectsLink::Graph(_)) => ProjectsScreen::Graph,
        ProjectsEntry::Link(ProjectsLink::TaskNew(..)) => ProjectsScreen::TaskNew,
        ProjectsEntry::Link(ProjectsLink::Worker { .. }) => ProjectsScreen::Workers,
        ProjectsEntry::Index | ProjectsEntry::Nav | ProjectsEntry::Unavailable => {
            ProjectsScreen::Home
        }
    };
    let linked_record = match &entry {
        ProjectsEntry::Link(ProjectsLink::Record(id, section)) => Some((id.clone(), *section)),
        _ => None,
    };
    let linked_id = match &entry {
        ProjectsEntry::Link(ProjectsLink::Record(id, _)) => Some(id.clone()),
        ProjectsEntry::Link(ProjectsLink::Wbs(id)) => Some(id.clone()),
        ProjectsEntry::Link(ProjectsLink::Milestones(id)) => Some(id.clone()),
        ProjectsEntry::Link(ProjectsLink::Members(id)) => Some(id.clone()),
        ProjectsEntry::Link(ProjectsLink::Graph(id)) => Some(id.clone()),
        ProjectsEntry::Link(ProjectsLink::TaskNew(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_person = match &entry {
        ProjectsEntry::Link(ProjectsLink::Worker { person, .. }) => person.clone(),
        _ => None,
    };
    let linked_account = match &entry {
        ProjectsEntry::Link(ProjectsLink::Worker { account, .. }) => account.clone(),
        _ => None,
    };
    let linked_due = match &entry {
        ProjectsEntry::Link(ProjectsLink::TaskNew(_, due)) => due.clone(),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut text = use_signal(|| linked_id.clone().unwrap_or_default());
    let mut picked = use_signal(|| linked_id.clone());
    let mut section_text = use_signal(String::new);
    let mut section_pick: Signal<Option<String>> =
        use_signal(|| linked_record.as_ref().map(|(_, section)| (*section).to_owned()));
    let mut worker_text = use_signal(|| linked_person.clone().unwrap_or_default());
    let mut worker_pick = use_signal(|| linked_person.clone());
    let mut task_due = use_signal(|| linked_due.clone());
    let mut seen_slug = use_signal(|| slug.clone());
    let mut seen_entry = use_signal(|| entry.clone());
    let slug_changed = *seen_slug.read() != slug;
    let entry_changed = *seen_entry.read() != entry;
    if slug_changed || entry_changed {
        let prev = seen_entry.read().clone();
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        if slug_changed {
            screen.set(linked_screen);
            text.set(linked_id.clone().unwrap_or_default());
            picked.set(linked_id.clone());
            section_text.set(String::new());
            section_pick.set(linked_record.as_ref().map(|(_, section)| (*section).to_owned()));
            worker_text.set(linked_person.clone().unwrap_or_default());
            worker_pick.set(linked_person.clone());
            task_due.set(linked_due.clone());
        } else if let Some(next) = projects_follow(&prev, &entry) {
            match next {
                ProjectsEntry::Index | ProjectsEntry::Nav => screen.set(ProjectsScreen::Home),
                ProjectsEntry::List => screen.set(ProjectsScreen::Projects),
                ProjectsEntry::Link(ProjectsLink::Record(id, section)) => {
                    screen.set(ProjectsScreen::Record);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(Some(section.to_owned()));
                }
                ProjectsEntry::Link(ProjectsLink::Wbs(id)) => {
                    screen.set(ProjectsScreen::Wbs);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(None);
                }
                ProjectsEntry::Link(ProjectsLink::Milestones(id)) => {
                    screen.set(ProjectsScreen::Milestones);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(None);
                }
                ProjectsEntry::Link(ProjectsLink::Members(id)) => {
                    screen.set(ProjectsScreen::Members);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(None);
                }
                ProjectsEntry::Link(ProjectsLink::Graph(id)) => {
                    screen.set(ProjectsScreen::Graph);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(None);
                }
                ProjectsEntry::Link(ProjectsLink::TaskNew(id, due)) => {
                    screen.set(ProjectsScreen::TaskNew);
                    text.set(id.clone());
                    picked.set(Some(id));
                    section_text.set(String::new());
                    section_pick.set(None);
                    task_due.set(due);
                }
                ProjectsEntry::Link(ProjectsLink::Worker { person, .. }) => {
                    screen.set(ProjectsScreen::Workers);
                    worker_text.set(person.clone().unwrap_or_default());
                    worker_pick.set(person);
                }
                ProjectsEntry::Unavailable => {}
            }
        }
    }
    if entry == ProjectsEntry::Unavailable {
        return rsx! {
            section { class: "fx-card", aria_label: "Projects record link unavailable",
                h2 { class: "fx-h2", "Record link unavailable" }
                p { class: "fx-muted", "This record link is unavailable. It may belong to another workspace, or the record id or section is invalid." }
            }
        };
    }
    let now = *screen.read();
    let value = text.read().clone();
    let picked_id = picked.read().clone();
    let section_value = section_text.read().clone();
    let picked_section = section_pick.read().clone();
    let worker_value = worker_text.read().clone();
    let worker_picked = worker_pick.read().clone();
    let task_due_value = task_due.read().clone();
    let task_due_text = task_due_value.clone().unwrap_or_default();
    let worker_account = linked_account.clone().unwrap_or_default();
    let seed_account = if worker_picked == linked_person {
        linked_account.clone()
    } else {
        None
    };
    let back_href = projects_back_href(&slug);
    let back_link = if (now == ProjectsScreen::Record && picked_id.is_some())
        || (now == ProjectsScreen::Wbs && picked_id.is_some())
        || (now == ProjectsScreen::Milestones && picked_id.is_some())
        || (now == ProjectsScreen::Members && picked_id.is_some())
        || (now == ProjectsScreen::Graph && picked_id.is_some())
        || (now == ProjectsScreen::TaskNew && picked_id.is_some())
        || (now == ProjectsScreen::Workers && worker_picked.is_some())
    {
        back_href.clone()
    } else {
        None
    };
    rsx! {
        section { class: "fx-card", aria_label: "Projects",
            nav { class: "fx-tiles", aria_label: "Projects screens",
                button {
                    class: if now == ProjectsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Home { "true" } else { "false" },
                    aria_label: "Open home",
                    onclick: move |_| screen.set(ProjectsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Projects { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Projects { "true" } else { "false" },
                    aria_label: "Open projects",
                    onclick: move |_| screen.set(ProjectsScreen::Projects),
                    span { class: "fx-tile-label", "Projects" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Record { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Record { "true" } else { "false" },
                    aria_label: "Open project record",
                    onclick: move |_| screen.set(ProjectsScreen::Record),
                    span { class: "fx-tile-label", "Project record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Milestones { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Milestones { "true" } else { "false" },
                    aria_label: "Open milestones",
                    onclick: move |_| screen.set(ProjectsScreen::Milestones),
                    span { class: "fx-tile-label", "Milestones" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Members { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Members { "true" } else { "false" },
                    aria_label: "Open members",
                    onclick: move |_| screen.set(ProjectsScreen::Members),
                    span { class: "fx-tile-label", "Members" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Wbs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Wbs { "true" } else { "false" },
                    aria_label: "Open work breakdown",
                    onclick: move |_| screen.set(ProjectsScreen::Wbs),
                    span { class: "fx-tile-label", "Work breakdown" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Actuals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Actuals { "true" } else { "false" },
                    aria_label: "Open actuals",
                    onclick: move |_| screen.set(ProjectsScreen::Actuals),
                    span { class: "fx-tile-label", "Actuals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Graph { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Graph { "true" } else { "false" },
                    aria_label: "Open project graph",
                    onclick: move |_| screen.set(ProjectsScreen::Graph),
                    span { class: "fx-tile-label", "Project graph" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Handoffs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Handoffs { "true" } else { "false" },
                    aria_label: "Open handoffs",
                    onclick: move |_| screen.set(ProjectsScreen::Handoffs),
                    span { class: "fx-tile-label", "Handoffs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Tasks { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Tasks { "true" } else { "false" },
                    aria_label: "Open project tasks",
                    onclick: move |_| screen.set(ProjectsScreen::Tasks),
                    span { class: "fx-tile-label", "Project tasks" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Structure { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Structure { "true" } else { "false" },
                    aria_label: "Open structure",
                    onclick: move |_| screen.set(ProjectsScreen::Structure),
                    span { class: "fx-tile-label", "Structure" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Attachments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Attachments { "true" } else { "false" },
                    aria_label: "Open attachments",
                    onclick: move |_| screen.set(ProjectsScreen::Attachments),
                    span { class: "fx-tile-label", "Attachments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == ProjectsScreen::Workers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Workers { "true" } else { "false" },
                    aria_label: "Open project workers",
                    onclick: move |_| screen.set(ProjectsScreen::Workers),
                    span { class: "fx-tile-label", "Project workers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            if let Some(href) = &back_link {
                a { class: "fx-btn", href: "{href}", "Back to list" }
            }
            match now {
                ProjectsScreen::Home => rsx! {
                    ProjectsHomeView { port: port.clone(), slug: slug.clone() }
                },
                ProjectsScreen::Projects => rsx! {
                    ProjectListView { port: port.clone(), slug: slug.clone() }
                },
                ProjectsScreen::Record => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{section_value}",
                            placeholder: "Section (leave blank for overview)",
                            aria_label: "Project section",
                            oninput: move |evt| section_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| {
                                picked.set(projects_id(&text.read()));
                                section_pick.set(project_section(&section_text.read()).map(|section| section.to_owned()));
                            },
                            "Open project"
                        }
                    }
                    if let (Some(id), Some(section)) = (&picked_id, &picked_section) {
                        div { key: "record-{section}-{id}",
                            ProjectRecordSectionView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: section.clone() }
                        }
                    } else if picked_id.is_some() {
                        p { class: "fx-muted", "Enter a supported project section: overview, tasks, structure, actuals, handoff, or documents." }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the project record." }
                    }
                },
                ProjectsScreen::Milestones => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open milestones"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            MilestoneListView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the milestones." }
                    }
                },
                ProjectsScreen::Members => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open members"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectMembersView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the members." }
                    }
                },
                ProjectsScreen::Wbs => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open work breakdown"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            WbsRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the work breakdown." }
                    }
                },
                ProjectsScreen::Actuals => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open actuals"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectActualsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the actuals." }
                    }
                },
                ProjectsScreen::Graph => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open project graph"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectGraphView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the project graph." }
                    }
                },
                ProjectsScreen::Handoffs => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open handoffs"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectHandoffsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the handoffs." }
                    }
                },
                ProjectsScreen::Tasks => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open project tasks"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectTasksView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the project tasks." }
                    }
                },
                ProjectsScreen::TaskNew => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open new task"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "task-new-{id}-{task_due_text}",
                            ProjectTaskNewView { port: port.clone(), slug: slug.clone(), id: id.clone(), due: task_due_value.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the new task." }
                    }
                },
                ProjectsScreen::Structure => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open structure"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectStructureView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the structure." }
                    }
                },
                ProjectsScreen::Attachments => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open attachments"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectAttachmentsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the attachments." }
                    }
                },
                ProjectsScreen::Workers => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{worker_value}",
                            placeholder: "Person ID",
                            aria_label: "Person ID",
                            oninput: move |evt| worker_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_worker_id(&worker_value).is_none(),
                            onclick: move |_| worker_pick.set(projects_worker_id(&worker_text.read())),
                            "Open worker detail"
                        }
                    }
                    if let Some(person) = &worker_picked {
                        div { key: "worker-{person}-{worker_account}",
                            ProjectWorkersView { port: port.clone(), slug: slug.clone(), account: seed_account.clone(), person: person.clone() }
                        }
                    } else {
                        div { key: "worker-startup-{slug}-{worker_account}",
                            ProjectWorkersView { port: port.clone(), slug: slug.clone(), account: seed_account.clone(), person: String::new() }
                        }
                    }
                },
            }
        }
    }
}

pub(super) fn evidence_upload_ok(base: &str, url: &str) -> bool {
    learn_upload_ok(base, url)
}

pub(super) struct ProjectsBytes {
    pub(super) inner: Live,
    pub(super) base: String,
}

pub(super) fn project_attachment_download_ok(base: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if url.is_empty()
        || url.chars().any(|ch| {
            ch.is_control() || ch.is_whitespace() || ch == '\\' || ch == '@' || ch == '#'
        })
    {
        return false;
    }
    let path = url
        .strip_suffix("?variant=original")
        .or_else(|| url.strip_suffix("?variant=preview"));
    let Some(path) = path else {
        return false;
    };
    let rest = if base.is_empty() {
        path
    } else {
        let Some(rest) = path.strip_prefix(base) else {
            return false;
        };
        if origin_of(path) != origin_of(base) {
            return false;
        }
        rest
    };
    let parts: Vec<&str> = rest.split('/').collect();
    parts.len() == 10
        && parts[0].is_empty()
        && parts[1] == "api"
        && parts[2] == "v1"
        && parts[3] == "holdings"
        && parts[5] == "projects"
        && parts[7] == "attachment-links"
        && parts[9] == "content"
        && parts.iter().skip(1).all(|segment| upload_segment_ok(segment))
}

pub(super) fn projects_bytes(
    inner: Live,
    base: String,
) -> Arc<dyn erpx_projects_product_ui::BytesTransport> {
    Arc::new(ProjectsBytes { inner, base })
}

impl Live {
    pub fn projects_upload_transport(
        self,
        base: &str,
    ) -> Option<Arc<dyn erpx_projects_product_ui::BytesTransport>> {
        let base = base.trim_end_matches('/');
        self.blocked
            .is_none()
            .then(|| projects_bytes(self, base.to_owned()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_projects_product_ui::BytesTransport for ProjectsBytes {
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

    fn get_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<erpx_projects_product_ui::BinaryResponse, String> {
        if !project_attachment_download_ok(&self.base, url) {
            return Err("attachment download URL refused".to_owned());
        }
        let (status, headers, body) = self.inner.get_binary(url, headers, 10 * 1024 * 1024)?;
        Ok(erpx_projects_product_ui::BinaryResponse {
            status,
            headers,
            body,
        })
    }

    fn save_bytes(&self, name: &str, body: &[u8]) -> Result<(), String> {
        use std::io::Write;
        fn refused() -> String {
            "attachment download refused".to_owned()
        }
        if erpx_projects_product_ui::attachment_download_name(name).is_none()
            || body.is_empty()
            || body.len() > 10 * 1024 * 1024
        {
            return Err(refused());
        }
        let dir = visit_download_dir().ok_or_else(refused)?;
        let path = dir.join(name);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|_| refused())?;
        if file.write_all(body).is_err() {
            drop(file);
            let _ = std::fs::remove_file(&path);
            return Err(refused());
        }
        Ok(())
    }

    fn download_available(&self) -> bool {
        self.inner.blocked.is_none() && visit_download_dir().is_some()
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_projects_product_ui::BytesTransport for ProjectsBytes {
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
        let xhr = web_sys::XmlHttpRequest::new().map_err(recruit_xhr_text)?;
        xhr.open_with_async("PUT", url, false)
            .map_err(recruit_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(recruit_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(recruit_xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(recruit_xhr_text)?,
            body: xhr
                .response_text()
                .map_err(recruit_xhr_text)?
                .unwrap_or_default(),
        })
    }
}
