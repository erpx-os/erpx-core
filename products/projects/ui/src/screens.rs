use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    MemberPage, Milestone, MilestonePage, Project, ProjectMember, ProjectPage, ProjectsError,
    ProjectsPort, SaveProject, TransitionMilestone, Wbs, js_trim,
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
        ProjectsError::Conflict(message) => message.clone(),
        ProjectsError::Unavailable(message) => message.clone(),
        ProjectsError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &ProjectsError) -> bool {
    matches!(
        error,
        ProjectsError::Unauthorized
            | ProjectsError::Conflict(_)
            | ProjectsError::Unavailable(_)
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

pub fn member_row(member: &ProjectMember) -> Row {
    Row {
        id: member.user_id.clone(),
        title: member.user_id.clone(),
        sub: "Member".to_owned(),
    }
}

pub fn project_rows(page: &ProjectPage) -> Vec<Row> {
    page.items.iter().map(project_row).collect()
}

pub fn member_rows(page: &MemberPage) -> Vec<Row> {
    page.items.iter().map(member_row).collect()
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

pub fn find_member<'a>(page: &'a MemberPage, id: &str) -> Option<&'a ProjectMember> {
    page.items.iter().find(|member| member.user_id == id)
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

pub fn pick_member(page: &MemberPage, id: &str) -> Pick {
    match find_member(page, id) {
        Some(member) => Pick::Show(member.user_id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn member_role(member: &ProjectMember, owner_id: Option<&str>) -> Option<&'static str> {
    match owner_id {
        Some(owner) if owner == member.user_id => Some("Project owner"),
        Some(_) => Some("Member"),
        None => None,
    }
}

pub fn member_ids(text: &str) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.split(|ch| ch == ',' || ch == '\n' || ch == '\r') {
        let found = js_trim(part);
        if found.is_empty() {
            continue;
        }
        let len = found.chars().count();
        if !(1..=160).contains(&len) || found.chars().any(char::is_control) {
            return Err("Review the member list.".to_owned());
        }
        if !out.iter().any(|seen| seen == found) {
            out.push(found.to_owned());
        }
    }
    if out.len() > 200 {
        return Err("Review the member list.".to_owned());
    }
    Ok(out)
}

pub fn save_draft(
    id: &str,
    title: &str,
    description: &str,
    members_text: &str,
    expected_version: i64,
) -> Result<SaveProject, String> {
    if id.is_empty() {
        return Err("Reload the project and try again.".to_owned());
    }
    if expected_version < 1 {
        return Err("Reload the project and try again.".to_owned());
    }
    let title_len = js_trim(title).chars().count();
    if !(2..=200).contains(&title_len) {
        return Err("Enter a title of 2 to 200 characters.".to_owned());
    }
    if js_trim(description).chars().count() > 10_000 {
        return Err("Review the project brief.".to_owned());
    }
    Ok(SaveProject {
        id: Some(id.to_owned()),
        title: title.to_owned(),
        description: description.to_owned(),
        member_user_ids: member_ids(members_text)?,
        expected_version,
    })
}

pub fn milestone_actions(state: &str) -> Vec<&'static str> {
    match state {
        "planned" => vec!["start", "complete", "cancel"],
        "in_progress" => vec!["complete", "cancel"],
        "completed" => vec!["reopen"],
        _ => Vec::new(),
    }
}

pub fn action_label(action: &str) -> &'static str {
    match action {
        "start" => "Start",
        "complete" => "Complete",
        "reopen" => "Reopen",
        "cancel" => "Cancel",
        _ => "Transition",
    }
}

pub fn transition_key(nonce: &str, expected_version: i64) -> String {
    format!("mile-trans-{nonce}-v{expected_version}")
}

fn transition_nonce() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(nonce)
    } else {
        None
    }
}

pub fn transition_draft(
    project_id: &str,
    milestone: &Milestone,
    action: &str,
    reason: &str,
    key: &str,
) -> Result<TransitionMilestone, String> {
    if project_id.is_empty() || milestone.version < 1 {
        return Err("Reload the milestone and try again.".to_owned());
    }
    if !milestone_actions(&milestone.state)
        .iter()
        .any(|seen| *seen == action)
    {
        return Err("Choose an action available for this milestone state.".to_owned());
    }
    let reason_len = js_trim(reason).chars().count();
    if !(3..=2000).contains(&reason_len) {
        return Err("Enter a reason of 3 to 2000 characters.".to_owned());
    }
    let key_len = key.chars().count();
    if !(8..=180).contains(&key_len)
        || key.chars().any(|c| char::is_control(c) || char::is_whitespace(c))
    {
        return Err("Reload the milestone and try again.".to_owned());
    }
    Ok(TransitionMilestone {
        project_id: project_id.to_owned(),
        milestone_id: milestone.id.clone(),
        action: action.to_owned(),
        expected_version: milestone.version,
        reason: reason.to_owned(),
        key: key.to_owned(),
    })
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
            div { class: "proj-field", dt { "Version" } dd { "{milestone.version}" } }
            div { class: "proj-field", dt { "Due" } dd { "{day_text(milestone.due_at)}" } }
            div { class: "proj-field", dt { "Owner" } dd { "{milestone.owner}" } }
            div { class: "proj-field", dt { "Depends on" } dd { "{depends}" } }
            div { class: "proj-field", dt { "Blocked by" } dd { "{blocked}" } }
        }
    }
}

fn member_detail(member: &ProjectMember, owner_id: Option<&str>) -> Element {
    let role = member_role(member, owner_id).unwrap_or_default();
    rsx! {
        dl { class: "proj-fields",
            div { class: "proj-field", dt { "User" } dd { "{member.user_id}" } }
            if !role.is_empty() {
                div { class: "proj-field", dt { "Role" } dd { "{role}" } }
            }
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

#[derive(Clone)]
struct EditorPort(Arc<dyn ProjectsPort>);

impl PartialEq for EditorPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn ProjectEditorPanel(
    port: EditorPort,
    project: Project,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    ProjectEditor(port.0, project, members, members_ready, on_saved)
}

#[allow(non_snake_case)]
fn ProjectEditor(
    port: Arc<dyn ProjectsPort>,
    project: Project,
    members: Vec<String>,
    members_ready: bool,
    on_saved: Callback<()>,
) -> Element {
    let seed_title = project.title.clone();
    let seed_description = project.description.clone();
    let seed_members = members.join(", ");
    let mut title = use_signal(|| seed_title.clone());
    let mut description = use_signal(|| seed_description.clone());
    let mut members_text = use_signal(|| seed_members.clone());
    let mut intent = use_signal(|| None::<SaveProject>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.save_project(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let project_id = project.id.clone();
    let save_id = project_id.clone();
    let expected_version = project.version;
    let save_blocked = submitting || !members_ready || receipt.is_some();
    rsx! {
        div { class: "proj-editor", aria_label: "Edit project",
            h3 { class: "proj-h3", "Edit project" }
            p { class: "proj-muted", "Version {expected_version} · Changes save the title, brief and complete member list." }
            if !members_ready {
                p { class: "proj-muted", role: "status", "Saving is available once the member list has loaded." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Project saved" }
                    p { class: "proj-muted", "Project {done.id} is now version {done.version}. Reload to review the updated record." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload project"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_same)}
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            div { class: "proj-form",
                label { class: "proj-label", r#for: "proj-title-{project_id}", "Title" }
                input {
                    id: "proj-title-{project_id}",
                    class: "proj-input",
                    value: "{title_now}",
                    disabled: save_blocked,
                    oninput: move |event| title.set(event.value()),
                }
                label { class: "proj-label", r#for: "proj-desc-{project_id}", "Brief" }
                textarea {
                    id: "proj-desc-{project_id}",
                    class: "proj-input",
                    value: "{description_now}",
                    disabled: save_blocked,
                    oninput: move |event| description.set(event.value()),
                }
                label { class: "proj-label", r#for: "proj-members-{project_id}", "Members (user ids, comma separated)" }
                textarea {
                    id: "proj-members-{project_id}",
                    class: "proj-input",
                    value: "{members_now}",
                    disabled: save_blocked,
                    oninput: move |event| members_text.set(event.value()),
                }
                button {
                    class: "proj-btn",
                    type: "button",
                    disabled: save_blocked,
                    onclick: move |_| {
                        match save_draft(
                            &save_id,
                            &title.read().clone(),
                            &description.read().clone(),
                            &members_text.read().clone(),
                            expected_version,
                        ) {
                            Ok(draft) => {
                                validation.set(None);
                                intent.set(Some(draft));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => {
                                intent.set(None);
                                validation.set(Some(message));
                            }
                        }
                    },
                    if submitting { "Saving…" } else { "Save project" }
                }
            }
        }
    }
}

#[component]
fn MilestoneTransitionPanel(
    port: EditorPort,
    project_id: String,
    milestone: Milestone,
    on_saved: Callback<()>,
) -> Element {
    MilestoneTransition(port.0, project_id, milestone, on_saved)
}

#[allow(non_snake_case)]
fn MilestoneTransition(
    port: Arc<dyn ProjectsPort>,
    project_id: String,
    milestone: Milestone,
    on_saved: Callback<()>,
) -> Element {
    let actions = milestone_actions(&milestone.state);
    let seed_action = actions
        .first()
        .map(|seen| seen.to_string())
        .unwrap_or_default();
    let mut action = use_signal(|| seed_action.clone());
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<TransitionMilestone>);
    let mut validation = use_signal(|| None::<String>);
    let submit_port = port.clone();
    let submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                Some(draft) => p.transition_milestone(&draft).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let held = intent.read().is_some();
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let fields_blocked = submitting || held || receipt.is_some();
    let retry_same = Callback::new(move |_: ()| {
        let mut s = submit;
        s.restart();
    });
    let reload = Callback::new(move |_: ()| {
        intent.set(None);
        validation.set(None);
        let mut s = submit;
        s.restart();
        on_saved.call(());
    });
    let milestone_id = milestone.id.clone();
    let milestone_state = milestone.state.clone();
    let milestone_version = milestone.version;
    let draft_project = project_id.clone();
    let draft_milestone = milestone.clone();
    rsx! {
        div { class: "proj-editor", aria_label: "Transition milestone",
            h3 { class: "proj-h3", "Milestone transition" }
            p { class: "proj-muted", "State {milestone_state} · Version {milestone_version} · Only the project owner may transition this milestone. The server re-checks owner, version and prerequisites." }
            if actions.is_empty() {
                p { class: "proj-muted", role: "status", "No transition is available from this state." }
            }
            if let Some(done) = &receipt {
                div { class: "proj-empty", role: "status",
                    p { class: "proj-empty-title", "Milestone transitioned" }
                    p { class: "proj-muted", "Milestone {done.id} is now {done.state} (version {done.version}). Reload to review the updated milestone." }
                    button {
                        class: "proj-btn proj-btn-ghost",
                        onclick: move |_| reload.call(()),
                        "Reload milestones"
                    }
                }
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_same)}
            }
            if let Some(message) = &validation_now {
                p { class: "proj-error", role: "alert", "{message}" }
            }
            if !actions.is_empty() {
                div { class: "proj-form",
                    span { class: "proj-label", "Transition" }
                    div { class: "proj-tabs", role: "group", aria_label: "Milestone transitions",
                        for act in actions.clone() {
                            button {
                                key: "{act}",
                                class: if action_now == act { "proj-tab proj-tab-active" } else { "proj-tab" },
                                aria_pressed: if action_now == act { "true" } else { "false" },
                                disabled: fields_blocked,
                                onclick: move |_| action.set(act.to_owned()),
                                "{action_label(act)}"
                            }
                        }
                    }
                    label { class: "proj-label", r#for: "mile-reason-{milestone_id}", "Reason" }
                    textarea {
                        id: "mile-reason-{milestone_id}",
                        class: "proj-input",
                        value: "{reason_now}",
                        disabled: fields_blocked,
                        oninput: move |event| reason.set(event.value()),
                    }
                    button {
                        class: "proj-btn",
                        type: "button",
                        disabled: fields_blocked,
                        onclick: move |_| {
                            if intent.read().is_some() {
                                let mut s = submit;
                                s.restart();
                                return;
                            }
                            match transition_nonce() {
                                Some(nonce) => {
                                    let key = transition_key(&nonce, milestone_version);
                                    match transition_draft(
                                        &draft_project,
                                        &draft_milestone,
                                        &action.read().clone(),
                                        &reason.read().clone(),
                                        &key,
                                    ) {
                                        Ok(draft) => {
                                            validation.set(None);
                                            intent.set(Some(draft));
                                            let mut s = submit;
                                            s.restart();
                                        }
                                        Err(message) => {
                                            validation.set(Some(message));
                                        }
                                    }
                                }
                                None => {
                                    validation.set(Some("Refresh the page and try again.".to_owned()));
                                }
                            }
                        },
                        if submitting { "Transitioning…" } else { "Transition milestone" }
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
                    Some(project_id) => p.list_milestones(&project_id).await,
                    None => Ok(MilestonePage { items: Vec::new() }),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(MilestonePage { items: Vec::new() }),
            }
        }
    });
    let third = port.clone();
    let members = use_resource(move || {
        let p = third.clone();
        let projects = projects;
        async move {
            let got = projects.read();
            match (*got).as_ref() {
                Some(Ok(page)) => match first_project_id(page) {
                    Some(project_id) => p.list_members(&project_id).await,
                    None => Ok(MemberPage { items: Vec::new() }),
                },
                Some(Err(error)) => Err(error.clone()),
                None => Ok(MemberPage { items: Vec::new() }),
            }
        }
    });
    let mut picked_milestone = use_signal(|| None::<String>);
    let mut picked_member = use_signal(|| None::<String>);
    let got_projects = projects.read();
    let (proj_value, proj_caption) = tile(view((*got_projects).as_ref()), |page: &ProjectPage| {
        (page.items.len(), "Visible projects".to_owned())
    });
    let owner_id = match (*got_projects).as_ref() {
        Some(Ok(page)) => page.items.first().map(|project| project.owner.clone()),
        _ => None,
    };
    let got_milestones = milestones.read();
    let (mile_value, mile_caption) =
        tile(view((*got_milestones).as_ref()), |page: &MilestonePage| {
            (page.items.len(), "Milestones in first project".to_owned())
        });
    let got_members = members.read();
    let (member_value, member_caption) = tile(view((*got_members).as_ref()), |page: &MemberPage| {
        (page.items.len(), "Members in first project".to_owned())
    });
    let projects_waiting = (*got_projects).is_none();
    let want_milestone = picked_milestone.read().clone();
    let want_member = picked_member.read().clone();
    let retry_milestones = Callback::new(move |_: ()| {
        let mut r = milestones;
        r.restart();
    });
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let first_project = match (*got_projects).as_ref() {
        Some(Ok(page)) => page.items.first().cloned(),
        _ => None,
    };
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let reload_home = Callback::new(move |_: ()| {
        let mut p = projects;
        p.restart();
        let mut m = milestones;
        m.restart();
        let mut mb = members;
        mb.restart();
    });
    let reload_home_milestones = Callback::new(move |_: ()| {
        let mut p = projects;
        p.restart();
        let mut m = milestones;
        m.restart();
        let mut mb = members;
        mb.restart();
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
                div { class: "proj-tile",
                    span { class: "proj-tile-label", "Members" }
                    span { class: "proj-tile-value", "{member_value}" }
                    span { class: "proj-tile-caption", "{member_caption}" }
                }
            }
            if let Some(project) = &first_project {
                section { class: "proj-card", aria_label: "First project",
                    h2 { class: "proj-h2", "First project" }
                    {project_detail(project)}
                    ProjectEditorPanel {
                        key: "edit-{project.id}-v{project.version}-{roster_key}",
                        port: EditorPort(port.clone()),
                        project: project.clone(),
                        members: roster_ids.clone(),
                        members_ready: roster_ready,
                        on_saved: reload_home,
                    }
                }
            }
            section { class: "proj-card", aria_label: "First project milestones",
                h2 { class: "proj-h2", "Milestones in first project" }
                if projects_waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if !projects_waiting {
                    match view((*got_milestones).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_milestones),
                        View::Ready(page) => rsx! {
                            if page.items.is_empty() {
                                div { class: "proj-empty",
                                    p { class: "proj-empty-title", "No milestones yet" }
                                    p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                                }
                            }
                            div { class: "proj-rows",
                                for row in milestone_rows(page) {
                                    button {
                                        key: "{row.id}",
                                        class: if want_milestone.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                        aria_pressed: if want_milestone.as_ref() == Some(&row.id) { "true" } else { "false" },
                                        onclick: move |_| picked_milestone.set(Some(row.id.clone())),
                                        span {
                                            span { class: "proj-row-title", "{row.title}" }
                                            span { class: "proj-row-sub", "{row.sub}" }
                                        }
                                    }
                                }
                            }
                            if let Some(id) = &want_milestone {
                                match find_milestone(page, id) {
                                    Some(milestone) => rsx! {
                                        div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                            {milestone_detail(milestone)}
                                            MilestoneTransitionPanel {
                                                port: EditorPort(port.clone()),
                                                project_id: milestone.project_id.clone(),
                                                milestone: milestone.clone(),
                                                on_saved: reload_home_milestones,
                                            }
                                        }
                                    },
                                    None => not_found("Milestone not found"),
                                }
                            }
                        },
                    }
                }
            }
            section { class: "proj-card", aria_label: "First project members",
                h2 { class: "proj-h2", "Members in first project" }
                if projects_waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if !projects_waiting {
                    match view((*got_members).as_ref()) {
                        View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_members),
                        View::Ready(page) => rsx! {
                            if page.items.is_empty() {
                                div { class: "proj-empty",
                                    p { class: "proj-empty-title", "No members yet" }
                                    p { class: "proj-muted", "Members will appear here as soon as they join the project." }
                                }
                            }
                            div { class: "proj-rows",
                                for row in member_rows(page) {
                                    button {
                                        key: "{row.id}",
                                        class: if want_member.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                        aria_pressed: if want_member.as_ref() == Some(&row.id) { "true" } else { "false" },
                                        onclick: move |_| picked_member.set(Some(row.id.clone())),
                                        span {
                                            span { class: "proj-row-title", "{row.title}" }
                                            span { class: "proj-row-sub", "{row.sub}" }
                                        }
                                    }
                                }
                            }
                            if let Some(id) = &want_member {
                                match find_member(page, id) {
                                    Some(member) => member_detail(member, owner_id.as_deref()),
                                    None => not_found("Member not found"),
                                }
                            }
                        },
                    }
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
    let third = port.clone();
    let milestones = use_resource(move || {
        let p = third.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.list_milestones(&id).await,
                None => Ok(MilestonePage { items: Vec::new() }),
            }
        }
    });
    let fourth = port.clone();
    let members = use_resource(move || {
        let p = fourth.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.list_members(&id).await,
                None => Ok(MemberPage { items: Vec::new() }),
            }
        }
    });
    let mut tab = use_signal(|| "details".to_owned());
    let mut picked_milestone = use_signal(|| None::<String>);
    let mut picked_member = use_signal(|| None::<String>);
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (project_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let owner_id = match (*got_record).as_ref() {
        Some(Ok(Some(project))) => Some(project.owner.clone()),
        _ => None,
    };
    let got_milestones = milestones.read();
    let got_members = members.read();
    let current_tab = tab.read().clone();
    let want_milestone = picked_milestone.read().clone();
    let want_member = picked_member.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_milestones = Callback::new(move |_: ()| {
        let mut r = milestones;
        r.restart();
    });
    let retry_members = Callback::new(move |_: ()| {
        let mut r = members;
        r.restart();
    });
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let reload_project = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut m = members;
        m.restart();
    });
    let reload_milestones = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
        let mut ms = milestones;
        ms.restart();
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
                            onclick: move |_| {
                                picked.set(Some(row.id.clone()));
                                picked_milestone.set(None);
                                picked_member.set(None);
                                tab.set("details".to_owned());
                            },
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
                    div { class: "proj-tabs", role: "tablist", aria_label: "Project sections",
                        button {
                            class: if current_tab == "details" { "proj-tab proj-tab-active" } else { "proj-tab" },
                            role: "tab",
                            aria_selected: if current_tab == "details" { "true" } else { "false" },
                            onclick: move |_| tab.set("details".to_owned()),
                            "Details"
                        }
                        button {
                            class: if current_tab == "milestones" { "proj-tab proj-tab-active" } else { "proj-tab" },
                            role: "tab",
                            aria_selected: if current_tab == "milestones" { "true" } else { "false" },
                            onclick: move |_| tab.set("milestones".to_owned()),
                            "Milestones"
                        }
                        button {
                            class: if current_tab == "members" { "proj-tab proj-tab-active" } else { "proj-tab" },
                            role: "tab",
                            aria_selected: if current_tab == "members" { "true" } else { "false" },
                            onclick: move |_| tab.set("members".to_owned()),
                            "Members"
                        }
                    }
                    if current_tab == "details" {
                        match view((*got_record).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_record),
                            View::Ready(Some(project)) => rsx! {
                                {project_detail(project)}
                                ProjectEditorPanel {
                                    key: "edit-{project.id}-v{project.version}-{roster_key}",
                                    port: EditorPort(port.clone()),
                                    project: project.clone(),
                                    members: roster_ids.clone(),
                                    members_ready: roster_ready,
                                    on_saved: reload_project,
                                }
                            },
                            View::Ready(None) => not_found("Project not found"),
                        }
                    }
                    if current_tab == "milestones" {
                        match view((*got_milestones).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_milestones),
                            View::Ready(page) => rsx! {
                                if page.items.is_empty() {
                                    div { class: "proj-empty",
                                        p { class: "proj-empty-title", "No milestones yet" }
                                        p { class: "proj-muted", "New milestones will appear here as soon as they arrive." }
                                    }
                                }
                                div { class: "proj-rows",
                                    for row in milestone_rows(page) {
                                        button {
                                            key: "{row.id}",
                                            class: if want_milestone.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                            aria_pressed: if want_milestone.as_ref() == Some(&row.id) { "true" } else { "false" },
                                            onclick: move |_| picked_milestone.set(Some(row.id.clone())),
                                            span {
                                                span { class: "proj-row-title", "{row.title}" }
                                                span { class: "proj-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                                if let Some(milestone_id) = &want_milestone {
                                    match find_milestone(page, milestone_id) {
                                        Some(milestone) => rsx! {
                                            div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                                {milestone_detail(milestone)}
                                                MilestoneTransitionPanel {
                                                    port: EditorPort(port.clone()),
                                                    project_id: milestone.project_id.clone(),
                                                    milestone: milestone.clone(),
                                                    on_saved: reload_milestones,
                                                }
                                            }
                                        },
                                        None => not_found("Milestone not found"),
                                    }
                                }
                            },
                        }
                    }
                    if current_tab == "members" {
                        match view((*got_members).as_ref()) {
                            View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_members),
                            View::Ready(page) => rsx! {
                                if page.items.is_empty() {
                                    div { class: "proj-empty",
                                        p { class: "proj-empty-title", "No members yet" }
                                        p { class: "proj-muted", "Members will appear here as soon as they join the project." }
                                    }
                                }
                                div { class: "proj-rows",
                                    for row in member_rows(page) {
                                        button {
                                            key: "{row.id}",
                                            class: if want_member.as_ref() == Some(&row.id) { "proj-row proj-row-active" } else { "proj-row" },
                                            aria_pressed: if want_member.as_ref() == Some(&row.id) { "true" } else { "false" },
                                            onclick: move |_| picked_member.set(Some(row.id.clone())),
                                            span {
                                                span { class: "proj-row-title", "{row.title}" }
                                                span { class: "proj-row-sub", "{row.sub}" }
                                            }
                                        }
                                    }
                                }
                                if let Some(member_id) = &want_member {
                                    match find_member(page, member_id) {
                                        Some(member) => member_detail(member, owner_id.as_deref()),
                                        None => not_found("Member not found"),
                                    }
                                }
                            },
                        }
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
    let second = port.clone();
    let want_members = id.clone();
    let members = use_resource(move || {
        let p = second.clone();
        let want_members = want_members.clone();
        async move {
            if want_members.is_empty() {
                Err(ProjectsError::Invalid("project id is required".into()))
            } else {
                p.list_members(&want_members).await
            }
        }
    });
    let got = record.read();
    let got_members = members.read();
    let (roster_ids, roster_ready) = match (*got_members).as_ref() {
        Some(Ok(page)) => (
            page.items
                .iter()
                .map(|member| member.user_id.clone())
                .collect::<Vec<String>>(),
            true,
        ),
        _ => (Vec::new(), false),
    };
    let roster_key = format!("{}-{}", roster_ready, roster_ids.join(","));
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let reload_project = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut m = members;
        m.restart();
    });
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Project", &holding_slug)}
            section { class: "proj-card", aria_label: "Project record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "proj-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(project)) => rsx! {
                        {project_detail(project)}
                        ProjectEditorPanel {
                            key: "edit-{project.id}-v{project.version}-{roster_key}",
                            port: EditorPort(port.clone()),
                            project: project.clone(),
                            members: roster_ids.clone(),
                            members_ready: roster_ready,
                            on_saved: reload_project,
                        }
                    },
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
    let reload_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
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
                        Some(milestone) => rsx! {
                            div { key: "mile-{milestone.id}-v{milestone.version}-{milestone.state}",
                                {milestone_detail(milestone)}
                                MilestoneTransitionPanel {
                                    port: EditorPort(port.clone()),
                                    project_id: project_id.clone(),
                                    milestone: milestone.clone(),
                                    on_saved: reload_list,
                                }
                            }
                        },
                        None => not_found("Milestone not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProjectMembers(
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
                p.list_members(&want_project).await
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page, rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), member_rows(page), None),
        View::Fail(error) => (None, Vec::new(), Some(error.clone())),
        View::Wait => (None, Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let picked_member = page
        .as_ref()
        .zip(want.as_ref())
        .and_then(|(page, id)| find_member(page, id).cloned());
    rsx! {
        div { class: "proj-root",
            style { "{CSS}" }
            {head("Members", &holding_slug)}
            section { class: "proj-card", aria_label: "Project members",
                h2 { class: "proj-h2", "Members" }
                if waiting {
                    p { class: "proj-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "proj-empty",
                        p { class: "proj-empty-title", "No members yet" }
                        p { class: "proj-muted", "Members will appear here as soon as they join the project." }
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
                section { class: "proj-card", aria_label: "Member record",
                    h2 { class: "proj-h2", "Member {id}" }
                    match &picked_member {
                        Some(member) => member_detail(member, None),
                        None => not_found("Member not found"),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn member_page() -> MemberPage {
        MemberPage {
            items: vec![
                ProjectMember {
                    user_id: "user-1".to_owned(),
                },
                ProjectMember {
                    user_id: "user-2".to_owned(),
                },
            ],
        }
    }

    #[test]
    fn member_list_then_record_selection() {
        let page = member_page();
        let rows = member_rows(&page);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].title, "user-1");
        assert_eq!(rows[0].sub, "Member");
        assert_eq!(pick_member(&page, "user-2"), Pick::Show("user-2".to_owned()));
        assert_eq!(pick_member(&page, "gone"), Pick::Missing("gone".to_owned()));
        assert!(find_member(&page, "user-1").is_some());
        assert!(find_member(&page, "gone").is_none());
        let empty = MemberPage { items: Vec::new() };
        assert!(member_rows(&empty).is_empty());
        assert_eq!(pick_member(&empty, "user-1"), Pick::Missing("user-1".to_owned()));
    }

    #[test]
    fn member_ids_split_trim_dedupe_and_validate() {
        assert_eq!(
            member_ids("user-1, user-2\nuser-1,, user-3 ").expect("ids"),
            vec![
                "user-1".to_owned(),
                "user-2".to_owned(),
                "user-3".to_owned()
            ]
        );
        assert!(member_ids("").expect("empty").is_empty());
        assert!(member_ids(" , \n").expect("blank").is_empty());
        assert_eq!(
            member_ids("bad\tid").expect_err("control id"),
            "Review the member list."
        );
        let long = "x".repeat(161);
        assert_eq!(
            member_ids(&long).expect_err("long id"),
            "Review the member list."
        );
    }

    #[test]
    fn save_draft_builds_update_or_rejects_locally() {
        let draft = save_draft("project-1", "  Alpha site ", " Brief ", "user-1, user-2", 2)
            .expect("draft");
        assert_eq!(draft.id.as_deref(), Some("project-1"));
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.member_user_ids, vec!["user-1", "user-2"]);
        assert_eq!(
            save_draft("project-1", " x ", "", "", 2).expect_err("short title"),
            "Enter a title of 2 to 200 characters."
        );
        assert_eq!(
            save_draft("", "Alpha site", "", "", 2).expect_err("missing id"),
            "Reload the project and try again."
        );
        assert_eq!(
            save_draft("project-1", "Alpha site", "", "", 0).expect_err("bad version"),
            "Reload the project and try again."
        );
    }

    #[test]
    fn member_role_derives_from_project_owner() {
        let owner = ProjectMember {
            user_id: "user-1".to_owned(),
        };
        let other = ProjectMember {
            user_id: "user-2".to_owned(),
        };
        assert_eq!(member_role(&owner, Some("user-1")), Some("Project owner"));
        assert_eq!(member_role(&other, Some("user-1")), Some("Member"));
        assert_eq!(member_role(&owner, None), None);
    }

    fn mile(state: &str, version: i64) -> Milestone {
        Milestone {
            id: "milestone-1".to_owned(),
            project_id: "project-1".to_owned(),
            title: "Foundation".to_owned(),
            description: String::new(),
            state: state.to_owned(),
            version,
            due_at: 0,
            owner: "user-1".to_owned(),
            overdue: false,
            depends_on: Vec::new(),
            blocked_by: Vec::new(),
        }
    }

    #[test]
    fn milestone_actions_follow_state() {
        assert_eq!(milestone_actions("planned"), vec!["start", "complete", "cancel"]);
        assert_eq!(milestone_actions("in_progress"), vec!["complete", "cancel"]);
        assert_eq!(milestone_actions("completed"), vec!["reopen"]);
        assert!(milestone_actions("cancelled").is_empty());
        assert!(milestone_actions("unknown").is_empty());
        assert_eq!(action_label("reopen"), "Reopen");
    }

    #[test]
    fn transition_draft_builds_or_rejects_locally() {
        let key = transition_key("0123456789abcdef0123456789abcdef", 2);
        assert_eq!(key, "mile-trans-0123456789abcdef0123456789abcdef-v2");
        assert!((8..=180).contains(&key.len()));
        let draft = transition_draft("project-1", &mile("planned", 2), "start", " Kick off ", &key)
            .expect("draft");
        assert_eq!(draft.milestone_id, "milestone-1");
        assert_eq!(draft.expected_version, 2);
        assert_eq!(draft.key, key);
        assert_eq!(
            transition_draft("project-1", &mile("completed", 2), "start", "Kick off", &key)
                .expect_err("start from completed"),
            "Choose an action available for this milestone state."
        );
        assert_eq!(
            transition_draft("project-1", &mile("planned", 2), "start", " x ", &key)
                .expect_err("short reason"),
            "Enter a reason of 3 to 2000 characters."
        );
        assert_eq!(
            transition_draft("project-1", &mile("planned", 0), "start", "Kick off", &key)
                .expect_err("bad version"),
            "Reload the milestone and try again."
        );
        assert_eq!(
            transition_draft("", &mile("planned", 2), "start", "Kick off", &key)
                .expect_err("missing project"),
            "Reload the milestone and try again."
        );
    }
}
