use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Milestone, MilestonePage, Project, ProjectPage, ProjectsError, ProjectsPort, Wbs,
};

const CSS: &str = include_str!("projects.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a ProjectsError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, ProjectsError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn day_text(millis: i64) -> String {
    if millis <= 0 {
        return "—".to_owned();
    }
    let days = millis.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn error_line(error: &ProjectsError) -> String {
    match error {
        ProjectsError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        ProjectsError::NotFound => "That record was not found.".to_owned(),
        ProjectsError::Unavailable(message) => message.clone(),
        ProjectsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ProjectsError) -> bool {
    matches!(
        error,
        ProjectsError::Unauthorized | ProjectsError::Unavailable(_)
    )
}

pub fn project_row(project: &Project) -> Row {
    Row {
        id: project.id.clone(),
        title: project.title.clone(),
        sub: join_bits(&[&project.state, &project.owner]),
    }
}

pub fn milestone_row(milestone: &Milestone) -> Row {
    Row {
        id: milestone.id.clone(),
        title: milestone.title.clone(),
        sub: join_bits(&[
            &milestone.state,
            &milestone.owner,
            &day_text(milestone.due_at),
        ]),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn project_rows(page: &ProjectPage) -> Vec<Row> {
    page.items.iter().map(project_row).collect()
}

pub fn milestone_rows(page: &MilestonePage) -> Vec<Row> {
    page.items.iter().map(milestone_row).collect()
}

pub fn find_project<'a>(page: &'a ProjectPage, id: &str) -> Option<&'a Project> {
    page.items.iter().find(|project| project.id == id)
}

pub fn find_milestone<'a>(page: &'a MilestonePage, id: &str) -> Option<&'a Milestone> {
    page.items.iter().find(|milestone| milestone.id == id)
}

pub fn first_project_id(page: &ProjectPage) -> Option<String> {
    page.items.first().map(|project| project.id.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_project(page: &ProjectPage, id: &str) -> Pick {
    match find_project(page, id) {
        Some(project) => Pick::Show(project.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_milestone(page: &MilestonePage, id: &str) -> Pick {
    match find_milestone(page, id) {
        Some(milestone) => Pick::Show(milestone.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, String)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, caption) = of(page);
            (count.to_string(), caption)
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "proj-head",
            p { class: "proj-eyebrow", "Projects · {slug}" }
            h1 { class: "proj-title", "{title}" }
        }
    }
}

fn fail_block(error: &ProjectsError, retry: Callback<()>) -> Element {
    if *error == ProjectsError::Unauthorized {
        rsx! {
            div { class: "proj-signin", role: "alert",
                p { class: "proj-signin-title", "Sign-in required" }
                p { class: "proj-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "proj-btn proj-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "proj-load-error",
                p { class: "proj-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "proj-empty",
            p { class: "proj-empty-title", "{title}" }
            p { class: "proj-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn project_detail(project: &Project) -> Element {
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Title" } dd { "{project.title}" } }
            div { class: "proj-field", dt { "Description" } dd { "{project.description}" } }
            div { class: "proj-field", dt { "Owner" } dd { "{project.owner}" } }
            div { class: "proj-field", dt { "State" } dd { "{project.state}" } }
            div { class: "proj-field", dt { "Version" } dd { "{project.version}" } }
            div { class: "proj-field", dt { "Updated" } dd { "{day_text(project.updated_at)}" } }
        }
    }
}

fn milestone_detail(milestone: &Milestone) -> Element {
    let depends = milestone.depends_on.join(", ");
    let blocked = milestone.blocked_by.join(", ");
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "Title" } dd { "{milestone.title}" } }
            div { class: "proj-field", dt { "Description" } dd { "{milestone.description}" } }
            div { class: "proj-field", dt { "State" } dd { "{milestone.state}" } }
            div { class: "proj-field", dt { "Due" } dd { "{day_text(milestone.due_at)}" } }
            div { class: "proj-field", dt { "Owner" } dd { "{milestone.owner}" } }
            div { class: "proj-field", dt { "Depends on" } dd { "{depends}" } }
            div { class: "proj-field", dt { "Blocked by" } dd { "{blocked}" } }
        }
    }
}

fn wbs_detail(wbs: &Wbs) -> Element {
    rsx! {
        {project_detail(&wbs.project)}
        div { class: "proj-rows",
            for milestone in wbs.milestones.clone() {
                div { class: "proj-row", key: "{milestone.id}",
                    span {
                        span { class: "proj-row-title", "{milestone.title}" }
                        span { class: "proj-row-sub", "{join_bits(&[&milestone.state, &milestone.owner])}" }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectsHome(port: Arc<dyn ProjectsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let projects = use_resource(move || {
        let p = first.clone();
        async move { p.list_projects().await }
    });
    let second = port.clone();
    let milestones = use_resource(move || {
        let p = second.clone();
        let projects = projects;
        async move {
            let got = projects.read();
            match (*got).as_ref() {
                Some(Ok(page)) => match first_project_id(page) {
                    Some(project_id) => p.list_milestones(&project_id).await.map(|page| page.items.len()),
                    None => Ok(0),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(0),
            }
        }
    });
    let got_projects = projects.read();
    let (proj_value, proj_caption) = tile(view((*got_projects).as_ref()), |page: &ProjectPage| {
        (page.items.len(), "Visible projects".to_owned())
    });
    let got_milestones = milestones.read();
    let (mile_value, mile_caption) = tile(view((*got_milestones).as_ref()), |count: &usize| {
        (*count, "Milestones in first project".to_owned())
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Projects home", &holding_slug)}
            section { class: "proj-tiles", aria_label: "Projects summary",
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Projects" }
                    span { class: "proj-tile-value", "{proj_value}" }
                    span { class: "proj-tile-caption", "{proj_caption}" }
                }
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Milestones" }
                    span { class: "proj-tile-value", "{mile_value}" }
                    span { class: "proj-tile-caption", "{mile_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectList(port: Arc<dyn ProjectsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_projects().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_project(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (project_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Projects", &holding_slug)}
            section { class: "proj-card", aria_label: "Projects",
                h2 { class: "proj-h2", "Projects" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No projects yet" }
                        p { class: "proj-muted", "New projects will appear here as soon as they arrive." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Project record",
                    h2 { class: "proj-h2", "Project {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(project)) => project_detail(project),
                        View::Ready(None) => not_found("Project not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectRecord(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                p.get_project(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project", &holding_slug)}
            section { class: "proj-card", aria_label: "Project record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(project)) => project_detail(project),
                    View::Ready(None) => not_found("Project not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MilestoneList(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    let first = port.clone();
    let want_project = project_id.clone();
    let list = use_resource(move || {
        let p = first.clone();
        let want_project = want_project.clone();
        async move {
            if want_project.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                p.list_milestones(&want_project).await
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), milestone_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_milestone = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_milestone(page, id).cloned());
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Milestones", &holding_slug)}
            section { class: "proj-card", aria_label: "Milestones",
                h2 { class: "proj-h2", "Milestones" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No milestones yet" }
                        p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                    }
                }
                div { class: "proj-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "proj-row-title", "{row.title}" }
                                span { class: "proj-row-sub", "{row.sub}" }
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "proj-card", aria_label: "Milestone record",
                    h2 { class: "proj-h2", "Milestone {id}" }
                    match &picked_milestone {
                        Some(milestone) => milestone_detail(milestone),
                        None => not_found("Milestone not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WbsRecord(
    port: Arc<dyn ProjectsPort>,
    holding_slug: String,
    project_id: String,
) -> Element {
    let first = port.clone();
    let want = project_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                p.get_wbs(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Work breakdown", &holding_slug)}
            section { class: "proj-card", aria_label: "Work breakdown record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(wbs)) => wbs_detail(wbs),
                    View::Ready(None) => not_found("Work breakdown not found"),
                }
            }
        }
    }
}
