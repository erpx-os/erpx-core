use std::sync::{Arc};
use dioxus::prelude::*;
use crate::port::{Assignment, CAP_COURSES, Course, CourseAction, CourseChange, CoursePage, CourseRequest, LearnError, LearnPort, PurchaseControls, PurchasePurpose, UploadFile, WorkspaceAccess, purchased, upload_media_type};
use crate::assignments::{EnrollDraft, EnrollHandlers, course_assignments, enroll_block, enroll_resumable, enroll_stale, mint_nonce_key, plan_enroll_purchased, progress_bar, progress_of, state_label};
use crate::documents::{DocRetry, DocumentAddDraft, DocumentBindDraft, DocumentManageHandlers, DocumentManageView, can_bind_document_set, can_manage_course_documents, can_read_course_documents, can_read_course_documents_purchased, course_doc_target_at, doc_add_resumable, doc_bind_resumable, doc_retry_action, doc_target_version, documents_block, plan_document_add, plan_document_bind};
use crate::metrics::{purchases_state};
use crate::shared::{CSS, LearnGuard, PACKAGE_TEXT, Row, View, dash, dur_text, fail_block, fail_plain, head, held_stale_block, join_bits, learn_scope, learn_sync_guard, not_found, pick_blocked, replay_held, scoped_view, score_text, settle_scope, submit_busy, text_ok};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LearnCourseDraft {
    pub enroll_learner: String,
    pub enroll_due: String,
    pub enroll_reason: String,
    pub review_pick: CourseAction,
    pub review_reason: String,
    pub doc_picked: bool,
}

impl Default for LearnCourseDraft {
    fn default() -> Self {
        Self {
            enroll_learner: String::new(),
            enroll_due: String::new(),
            enroll_reason: String::new(),
            review_pick: CourseAction::Publish,
            review_reason: String::new(),
            doc_picked: false,
        }
    }
}

pub fn learn_course_dirty(draft: &LearnCourseDraft, baseline: &LearnCourseDraft, held: bool) -> bool {
    held || draft != baseline
}

pub fn course_row(course: &Course) -> Row {
    Row {
        id: course.id.clone(),
        title: course.title.clone(),
        sub: join_bits(&[&course.provider, &course.state]),
        amount: dur_text(course.duration_min),
    }
}

pub fn course_rows(page: &CoursePage) -> Vec<Row> {
    page.items.iter().map(course_row).collect()
}

pub fn course_matches(course: &Course, term: &str) -> bool {
    let term = term.trim().to_lowercase();
    term.is_empty() || course.title.to_lowercase().contains(&term)
}

pub fn filter_courses(items: &[Course], term: &str) -> Vec<Course> {
    items
        .iter()
        .filter(|item| course_matches(item, term))
        .cloned()
        .collect()
}

pub fn course_change_resumable(
    held: &Option<CourseChangeDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && course_change_ok(&draft.change.reason)
                && course.is_some_and(|course| {
                    access.is_some_and(|access| {
                        draft.course_id == course.id
                            && draft.change.expected_version == course.version
                            && course_actions_for_purchased(course, access, controls)
                                .contains(&draft.change.action)
                    })
                })
        })
}

pub fn course_change_stale(
    held: &Option<CourseChangeDraft>,
    error: Option<&LearnError>,
    course: Option<&Course>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && !course_change_resumable(held, error, course, access, controls)
}

pub fn create_resumable(
    held: &Option<CourseCreateDraft>,
    error: Option<&LearnError>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            !draft.key.is_empty()
                && access.is_some_and(|access| {
                    draft.actor_id == access.actor_id
                        && can_create_course_purchased(access, controls)
                        && course_create_ok(
                            &draft.request.title,
                            &draft.request.description,
                            &draft.request.provider,
                            &draft.request.duration_minutes.to_string(),
                            draft.request.required_for.as_deref().unwrap_or(""),
                        )
                })
        })
}

pub fn create_stale(
    held: &Option<CourseCreateDraft>,
    error: Option<&LearnError>,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    replay_held(held, error) && !create_resumable(held, error, access, controls)
}

pub fn course_create_list_refresh(
    seen: &Option<String>,
    scope: &str,
    saved: Option<&Course>,
) -> Option<String> {
    let course = saved?;
    if course.id.is_empty() {
        return None;
    }
    let tag = format!("{scope}\u{1f}{}", course.id);
    if seen.as_ref() == Some(&tag) {
        None
    } else {
        Some(tag)
    }
}

pub fn published_courses(items: &[Course]) -> Vec<Course> {
    items
        .iter()
        .filter(|item| item.state == "published")
        .cloned()
        .collect()
}

pub fn assign_course_of(items: &[Course], course_id: &str) -> Option<Course> {
    let want = course_id.trim();
    if want.is_empty() {
        return None;
    }
    published_courses(items)
        .into_iter()
        .find(|item| item.id == want)
}

pub fn duration_of(text: &str) -> Option<i64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = text.parse::<i64>().ok()?;
    if (1..=9_007_199_254_740_991).contains(&value) {
        Some(value)
    } else {
        None
    }
}

pub fn course_create_ok(
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> bool {
    let required_for = required_for.trim();
    text_ok(title, 3, 160)
        && text_ok(description, 3, 3000)
        && text_ok(provider, 2, 160)
        && duration_of(duration).is_some()
        && (required_for.is_empty() || text_ok(required_for, 2, 120))
}

pub fn can_create_course(access: &WorkspaceAccess) -> bool {
    can_create_course_purchased(access, None)
}

pub fn can_create_course_purchased(
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
) -> bool {
    access.can_write
        && !access.actor_id.trim().is_empty()
        && purchased(controls, CAP_COURSES, PurchasePurpose::NewWork)
}

pub fn course_actions_for(course: &Course, access: &WorkspaceAccess) -> Vec<CourseAction> {
    course_actions_for_purchased(course, access, None)
}

pub fn course_actions_for_purchased(
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
) -> Vec<CourseAction> {
    if !access.can_write
        || !access.can_review
        || access.actor_id.trim().is_empty()
        || course.id.is_empty()
        || course.version < 1
        || course.created_by.trim().is_empty()
        || course.created_by == access.actor_id
    {
        return Vec::new();
    }
    [CourseAction::Publish, CourseAction::Reject, CourseAction::Retire]
        .into_iter()
        .filter(|action| {
            action.allows(&course.state)
                && purchased(
                    controls,
                    CAP_COURSES,
                    if *action == CourseAction::Publish {
                        PurchasePurpose::NewWork
                    } else {
                        PurchasePurpose::SettleExisting
                    },
                )
        })
        .collect()
}

pub fn course_change_ok(reason: &str) -> bool {
    text_ok(reason, 3, 3000)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseCreateDraft {
    pub actor_id: String,
    pub request: CourseRequest,
    pub key: String,
}

pub fn plan_create_course(
    current: &Option<CourseCreateDraft>,
    access: &WorkspaceAccess,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> Option<CourseCreateDraft> {
    if !can_create_course(access)
        || !course_create_ok(title, description, provider, duration, required_for)
    {
        return None;
    }
    let required_for = required_for.trim();
    let request = CourseRequest {
        title: title.trim().to_owned(),
        description: description.trim().to_owned(),
        provider: provider.trim().to_owned(),
        duration_minutes: duration_of(duration)?,
        required_for: if required_for.is_empty() {
            None
        } else {
            Some(required_for.to_owned())
        },
    };
    if let Some(held) = current {
        if held.actor_id == access.actor_id && held.request == request && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let key = mint_nonce_key(&access.actor_id, 1, "course-create")?;
    Some(CourseCreateDraft {
        actor_id: access.actor_id.clone(),
        request,
        key,
    })
}

pub fn plan_create_course_purchased(
    current: &Option<CourseCreateDraft>,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
) -> Option<CourseCreateDraft> {
    if !can_create_course_purchased(access, controls) {
        return None;
    }
    plan_create_course(current, access, title, description, provider, duration, required_for)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CourseChangeDraft {
    pub course_id: String,
    pub change: CourseChange,
    pub key: String,
}

pub fn plan_course_change(
    current: &Option<CourseChangeDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    action: CourseAction,
    reason: &str,
) -> Option<CourseChangeDraft> {
    if !course_actions_for(course, access).contains(&action) || !course_change_ok(reason) {
        return None;
    }
    let change = CourseChange {
        action,
        expected_version: course.version,
        reason: reason.trim().to_owned(),
    };
    if let Some(held) = current {
        if held.course_id == course.id && held.change == change && !held.key.is_empty() {
            return Some(held.clone());
        }
    }
    let tag = format!("course-{}", action.wire());
    let key = mint_nonce_key(&course.id, course.version, &tag)?;
    Some(CourseChangeDraft {
        course_id: course.id.clone(),
        change,
        key,
    })
}

pub fn plan_course_change_purchased(
    current: &Option<CourseChangeDraft>,
    course: &Course,
    access: &WorkspaceAccess,
    controls: Option<&PurchaseControls>,
    action: CourseAction,
    reason: &str,
) -> Option<CourseChangeDraft> {
    if !course_actions_for_purchased(course, access, controls).contains(&action) {
        return None;
    }
    plan_course_change(current, course, access, action, reason)
}

fn course_detail(course: &Course) -> Element {
    rsx! {
        dl { class: "lrn-fields",
            div { class: "lrn-field", dt { "Title" } dd { "{course.title}" } }
            div { class: "lrn-field", dt { "Description" } dd { "{course.description}" } }
            div { class: "lrn-field", dt { "Provider" } dd { "{course.provider}" } }
            div { class: "lrn-field", dt { "Duration" } dd { "{dur_text(course.duration_min)}" } }
            div { class: "lrn-field", dt { "Required for" } dd { "{course.required_for}" } }
            div { class: "lrn-field", dt { "State" } dd { "{course.state}" } }
            div { class: "lrn-field", dt { "Version" } dd { "{course.version}" } }
            div { class: "lrn-field", dt { "Created by" } dd { "{dash(&course.created_by)}" } }
        }
    }
}

pub struct CourseCreateHandlers {
    pub title: Callback<String>,
    pub description: Callback<String>,
    pub provider: Callback<String>,
    pub duration: Callback<String>,
    pub required_for: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn course_create_block(
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    title: &str,
    description: &str,
    provider: &str,
    duration: &str,
    required_for: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseCreateHandlers,
) -> Element {
    let createable = match access {
        Some(value) => can_create_course_purchased(value, controls),
        None => false,
    };
    let blocked_text = match access {
        Some(value) if can_create_course(value) => PACKAGE_TEXT,
        _ => "Only a user with write access can create courses.",
    };
    let ready = createable
        && course_create_ok(title, description, provider, duration, required_for);
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Create a course" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Course created" }
                    p { class: "lrn-muted", "{done.title} · {state_label(&done.state)} · version {done.version}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh courses" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading course options…" }
                }
                if let Some(value) = access {
                    if !createable {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    if createable {
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-title", "Title" }
                                input {
                                    id: "lrn-course-title",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Course title",
                                    value: "{title}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.title.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-provider", "Provider" }
                                input {
                                    id: "lrn-course-provider",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Provider",
                                    value: "{provider}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.provider.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-duration", "Duration (minutes)" }
                                input {
                                    id: "lrn-course-duration",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "60",
                                    value: "{duration}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.duration.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-required", "Required for (optional)" }
                                input {
                                    id: "lrn-course-required",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "All staff",
                                    value: "{required_for}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.required_for.call(event.value()),
                                }
                            }
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-description", "Description" }
                                input {
                                    id: "lrn-course-description",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "What does this course cover?",
                                    value: "{description}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.description.call(event.value()),
                                }
                            }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: saving || stale || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Creating…" } else { "Create course" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Creating…" }
                            }
                        }
                        if value.can_write {
                            p { class: "lrn-muted", "New courses start as drafts for independent review." }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if stale {
                    {fail_plain(error)}
                    {held_stale_block(h.dismiss)}
                }
                if !locked && !stale {
                    {fail_plain(error)}
                }
            }
        }
    }
}

pub struct CourseReviewHandlers {
    pub pick: Callback<CourseAction>,
    pub reason: Callback<String>,
    pub submit: Callback<()>,
    pub refresh: Callback<()>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

fn course_review_block(
    course: &Course,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
    pick: CourseAction,
    reason: &str,
    saving: bool,
    locked: bool,
    stale: bool,
    saved: Option<&Course>,
    error: Option<&LearnError>,
    h: CourseReviewHandlers,
) -> Element {
    let actions = match access {
        Some(value) => course_actions_for_purchased(course, value, controls),
        None => Vec::new(),
    };
    let ready = actions.contains(&pick) && course_change_ok(reason);
    let blocked_text = match access {
        Some(value) if !value.can_write || !value.can_review => {
            "Only a reviewer with write access can review this course.".to_owned()
        }
        Some(value)
            if !course.created_by.trim().is_empty() && course.created_by == value.actor_id =>
        {
            "The course creator cannot review this course. Another reviewer must act.".to_owned()
        }
        Some(value) if !course_actions_for(course, value).is_empty() => {
            PACKAGE_TEXT.to_owned()
        }
        _ => "This course can no longer be reviewed.".to_owned(),
    };
    rsx! {
        div { class: "lrn-actions-block",
            h3 { class: "lrn-h3", "Review course" }
            if let Some(done) = saved {
                div { class: "lrn-notice", role: "status",
                    p { class: "lrn-notice-title", "Course reviewed" }
                    p { class: "lrn-muted", "{state_label(&done.state)} · version {done.version}" }
                    div { class: "lrn-actions",
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.refresh.call(()), "Refresh course" }
                        button { class: "lrn-btn lrn-btn-ghost", onclick: move |_| h.dismiss.call(()), "Dismiss" }
                    }
                }
            }
            if saved.is_none() {
                if access.is_none() {
                    p { class: "lrn-muted", "Loading review options…" }
                }
                if let Some(_value) = access {
                    if actions.is_empty() {
                        p { class: "lrn-muted", "{blocked_text}" }
                    }
                    if !actions.is_empty() {
                        div { class: "lrn-controls", role: "group", aria_label: "Course review action",
                            for act in actions.clone() {
                                button {
                                    key: "{act.wire()}",
                                    class: if act == pick { "lrn-chip lrn-chip-active" } else { "lrn-chip" },
                                    aria_pressed: if act == pick { "true" } else { "false" },
                                    disabled: saving || locked,
                                    onclick: move |_| h.pick.call(act),
                                    "{act.label()}"
                                }
                            }
                        }
                        div { class: "lrn-form",
                            div { class: "lrn-filter",
                                label { class: "lrn-label", r#for: "lrn-course-review-reason", "Review reason" }
                                input {
                                    id: "lrn-course-review-reason",
                                    class: "lrn-input",
                                    r#type: "text",
                                    placeholder: "Why is this course being reviewed this way?",
                                    value: "{reason}",
                                    disabled: saving || locked,
                                    oninput: move |event| h.reason.call(event.value()),
                                }
                            }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: saving || stale || !ready,
                                onclick: move |_| h.submit.call(()),
                                if saving { "Saving…" } else { "{pick.label()}" }
                            }
                            if saving {
                                span { class: "lrn-muted", role: "status", "Saving…" }
                            }
                        }
                    }
                }
            }
            if let Some(error) = error {
                if locked {
                    {fail_block(error, h.retry)}
                }
                if stale {
                    {fail_plain(error)}
                    {held_stale_block(h.dismiss)}
                }
                if !locked && !stale {
                    {fail_plain(error)}
                }
            }
        }
    }
}

fn course_progress_block(items: &[Assignment], course_id: &str) -> Element {
    let enrolled = course_assignments(items, course_id);
    let progress = progress_of(&enrolled);
    let avg = match progress.avg_bps {
        Some(bps) => score_text(Some(bps)),
        None => "—".to_owned(),
    };
    rsx! {
        div { class: "lrn-course-progress",
            h3 { class: "lrn-h3", "Enrollment progress" }
            if enrolled.is_empty() {
                p { class: "lrn-muted", "No enrollments for this course yet." }
            }
            if !enrolled.is_empty() {
                {progress_bar(&progress)}
                dl { class: "lrn-fields",
                    div { class: "lrn-field", dt { "Assigned" } dd { "{progress.assigned}" } }
                    div { class: "lrn-field", dt { "In progress" } dd { "{progress.in_progress}" } }
                    div { class: "lrn-field", dt { "Completed" } dd { "{progress.completed}" } }
                    div { class: "lrn-field", dt { "Average score" } dd { "{avg}" } }
                }
                div { class: "lrn-rows",
                    for item in enrolled.clone() {
                        div { key: "{item.id}", class: "lrn-row lrn-row-static",
                            span {
                                span { class: "lrn-row-title", "{item.learner_name}" }
                                span { class: "lrn-row-sub", "{state_label(&item.state)} · Due {item.due_date}" }
                            }
                            span { class: "lrn-row-amount", "{score_text(item.score_bps)}" }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseList(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    initial_search: Option<String>,
) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, ""));
    let scope_now = learn_scope(&port, &holding_slug, "");
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_courses().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut search = use_signal(move || initial_search.clone().unwrap_or_default());
    let mut enroll_learner = use_signal(String::new);
    let mut enroll_due = use_signal(String::new);
    let mut enroll_reason = use_signal(String::new);
    let mut enroll_draft = use_signal(|| None::<EnrollDraft>);
    let mut create_title = use_signal(String::new);
    let mut create_description = use_signal(String::new);
    let mut create_provider = use_signal(String::new);
    let mut create_duration = use_signal(String::new);
    let mut create_required = use_signal(String::new);
    let mut create_draft = use_signal(|| None::<CourseCreateDraft>);
    let mut create_list_seen = use_signal(|| None::<String>);
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_course(&id).await,
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let third = port.clone();
    let enroll = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let access = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let eighth = port.clone();
    let purchases = use_resource(move || {
        let p = eighth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let sixth = port.clone();
    let create_write = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = create_draft.read().clone();
            match current {
                Some(want) => p.create_course(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let review_write = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        picked.set(None);
        enroll_draft.set(None);
        create_draft.set(None);
        review_draft.set(None);
    }
    let got = list.read();
    let (items, list_error, list_ready) = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None, true),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, false),
    };
    let waiting = !list_ready && list_error.is_none();
    let search_now = search.read().clone();
    let rows = filter_courses(&items, &search_now)
        .iter()
        .map(course_row)
        .collect::<Vec<Row>>();
    let want = picked.read().clone();
    let got_record = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match scoped_view((*got_enroll).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let enroll_waiting = (*got_enroll).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_enroll = Callback::new(move |_: ()| {
        let mut r = enroll;
        r.restart();
    });
    let retry_access = Callback::new(move |_: ()| {
        let mut r = access;
        r.restart();
    });
    let retry_purchases = Callback::new(move |_: ()| {
        let mut r = purchases;
        r.restart();
    });
    let got_access = access.read();
    let (shown_access, access_error, access_ready) =
        match scoped_view((*got_access).as_ref(), &scope_now) {
            View::Ready(value) => (Some(value.clone()), None, true),
            View::Fail(error) => (None, Some(error.clone()), false),
            View::Wait => (None, None, false),
        };
    let got_purchases = purchases.read();
    let purchases_error = match scoped_view((*got_purchases).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let (shown_purchases, purchases_ready) =
        purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let denied = matches!(
        access_error,
        Some(LearnError::Unauthorized | LearnError::Forbidden)
    ) || matches!(
        purchases_error,
        Some(LearnError::Unauthorized | LearnError::Forbidden)
    );
    let denied_error = if matches!(access_error, Some(LearnError::Unauthorized | LearnError::Forbidden)) {
        access_error.clone()
    } else {
        purchases_error.clone()
    };
    let retry_denied = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut a = access;
        a.restart();
        let mut p = purchases;
        p.restart();
    });
    let rows = if denied { Vec::new() } else { rows };
    let want = if denied { None } else { want };
    let shown_course = match scoped_view((*got_record).as_ref(), &scope_now) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let record_ready = matches!(
        scoped_view((*got_record).as_ref(), &scope_now),
        View::Ready(_)
    );
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && enroll_write.pending();
    let learner_now = enroll_learner.read().clone();
    let due_now = enroll_due.read().clone();
    let enroll_reason_now = enroll_reason.read().clone();
    let enroll_handlers = EnrollHandlers {
        learner: Callback::new(move |value: String| enroll_learner.set(value)),
        due: Callback::new(move |value: String| enroll_due.set(value)),
        reason: Callback::new(move |value: String| enroll_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if enroll_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    course_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_enroll_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    &learner_for_submit,
                    &due_for_submit,
                    &reason_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            let mut e = enroll;
            e.restart();
            let mut a = access;
            a.restart();
            enroll_draft.set(None);
            enroll_learner.set(String::new());
            enroll_due.set(String::new());
            enroll_reason.set(String::new());
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut rw = review_write;
            rw.restart();
            let mut w = enroll_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = enroll_fail.clone();
            let write_for_retry = enroll_write;
            let draft_for_retry = enroll_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_retry.pending()) {
                    return;
                }
                if !enroll_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    course_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = enroll_write;
            Callback::new(move |_: ()| {
                enroll_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_review_write = review_write.read();
    let saved_review = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && review_write.pending();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => {
            course_actions_for_purchased(course, value, shown_purchases.as_ref())
        }
        _ => Vec::new(),
    };
    let review_pick_raw = review_pick.read().clone();
    let review_pick_now = if review_actions_now.contains(&review_pick_raw) {
        review_pick_raw
    } else {
        review_actions_now
            .first()
            .copied()
            .unwrap_or(CourseAction::Publish)
    };
    let review_handlers = CourseReviewHandlers {
        pick: Callback::new(move |value: CourseAction| review_pick.set(value)),
        reason: Callback::new(move |value: String| review_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if course_change_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    course_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_course_change_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    pick_for_submit,
                    &reason_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            let mut a = access;
            a.restart();
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut w = review_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = review_fail.clone();
            let write_for_retry = review_write;
            let draft_for_retry = review_draft;
            Callback::new(move |_: ()| {
                if !course_change_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    course_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = review_write;
            Callback::new(move |_: ()| {
                review_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_create_write = create_write.read();
    let saved_course = match scoped_view((*got_create_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let create_fail = match scoped_view((*got_create_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let create_saving = create_draft.read().is_some() && create_write.pending();
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got = create_write.read();
        let saved = match scoped_view((*got).as_ref(), &effect_scope) {
            View::Ready(Some(item)) => Some(item.clone()),
            _ => None,
        };
        let seen = create_list_seen.read().clone();
        if let Some(tag) = course_create_list_refresh(&seen, &effect_scope, saved.as_ref()) {
            create_list_seen.set(Some(tag));
            let mut l = list;
            l.restart();
        }
    });
    let create_title_now = create_title.read().clone();
    let create_description_now = create_description.read().clone();
    let create_provider_now = create_provider.read().clone();
    let create_duration_now = create_duration.read().clone();
    let create_required_now = create_required.read().clone();
    let create_handlers = CourseCreateHandlers {
        title: Callback::new(move |value: String| create_title.set(value)),
        description: Callback::new(move |value: String| create_description.set(value)),
        provider: Callback::new(move |value: String| create_provider.set(value)),
        duration: Callback::new(move |value: String| create_duration.set(value)),
        required_for: Callback::new(move |value: String| create_required.set(value)),
        submit: {
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let title_for_submit = create_title_now.clone();
            let description_for_submit = create_description_now.clone();
            let provider_for_submit = create_provider_now.clone();
            let duration_for_submit = create_duration_now.clone();
            let required_for_submit = create_required_now.clone();
            let error_for_submit = create_fail.clone();
            let write_for_submit = create_write;
            let mut draft_for_submit = create_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if create_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_create_course_purchased(
                    &draft_for_submit.read().clone(),
                    &value,
                    purchases_for_submit.as_ref(),
                    &title_for_submit,
                    &description_for_submit,
                    &provider_for_submit,
                    &duration_for_submit,
                    &required_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut l = list;
            l.restart();
            create_draft.set(None);
            create_title.set(String::new());
            create_description.set(String::new());
            create_provider.set(String::new());
            create_duration.set(String::new());
            create_required.set(String::new());
            let mut w = create_write;
            w.restart();
        }),
        retry: {
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = create_fail.clone();
            let write_for_retry = create_write;
            let draft_for_retry = create_draft;
            Callback::new(move |_: ()| {
                if !create_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = create_write;
            Callback::new(move |_: ()| {
                create_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let enroll_pick_held = replay_held(&enroll_draft.read().clone(), enroll_fail.as_ref());
    let review_pick_held = replay_held(&review_draft.read().clone(), review_fail.as_ref());
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Courses", &holding_slug)}
            section { class: "lrn-card", aria_label: "Courses",
                h2 { class: "lrn-h2", "Courses" }
                if waiting && !denied && list_error.is_none() {
                    p { class: "lrn-muted", "Loading…" }
                }
                if !denied {
                    if let Some(error) = &list_error {
                        {fail_block(error, retry_list)}
                    }
                }
                if !waiting && list_error.is_none() && !denied && !items.is_empty() {
                    div { class: "lrn-filter",
                        label { class: "lrn-label", r#for: "lrn-course-search", "Search courses" }
                        input {
                            id: "lrn-course-search",
                            class: "lrn-input",
                            r#type: "text",
                            maxlength: "120",
                            placeholder: "Search this view",
                            value: "{search_now}",
                            oninput: move |event| search.set(event.value()),
                        }
                    }
                }
                if !waiting && list_error.is_none() && !denied && items.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No courses yet" }
                        p { class: "lrn-muted", "New courses will appear here as soon as they arrive." }
                    }
                }
                if !waiting && list_error.is_none() && !denied && !items.is_empty() && rows.is_empty() {
                    p { class: "lrn-muted", "No courses match your search." }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                if pick_blocked(&[enroll_pick_held, review_pick_held]) {
                                    return;
                                }
                                picked.set(Some(row.id.clone()));
                                enroll_draft.set(None);
                                enroll_learner.set(String::new());
                                enroll_due.set(String::new());
                                enroll_reason.set(String::new());
                                review_draft.set(None);
                                review_reason.set(String::new());
                                review_pick.set(CourseAction::Publish);
                                let mut rw = review_write;
                                rw.restart();
                                let mut w = enroll_write;
                                w.restart();
                            },
                            span {
                                span { class: "lrn-row-title", "{row.title}" }
                                span { class: "lrn-row-sub", "{row.sub}" }
                            }
                            span { class: "lrn-row-amount", "{row.amount}" }
                        }
                    }
                }
                if denied {
                    if let Some(error) = &denied_error {
                        {fail_block(error, retry_denied)}
                    }
                }
                if list_ready {
                    if !denied {
                        if let Some(error) = &access_error {
                            {fail_block(error, retry_access)}
                        }
                        if let Some(error) = &purchases_error {
                            {fail_block(error, retry_purchases)}
                        }
                    }
                    if access_ready && purchases_ready {
                        {course_create_block(shown_access.as_ref(), shown_purchases.as_ref(), &create_title_now, &create_description_now, &create_provider_now, &create_duration_now, &create_required_now, create_saving, create_resumable(&create_draft.read().clone(), create_fail.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), create_stale(&create_draft.read().clone(), create_fail.as_ref(), shown_access.as_ref(), shown_purchases.as_ref()), saved_course.as_ref(), create_fail.as_ref(), create_handlers)}
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course {id}" }
                    match scoped_view((*got_record).as_ref(), &scope_now) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {course_review_block(course, shown_access.as_ref(), shown_purchases.as_ref(), review_pick_now, &review_reason_now, review_saving, course_change_resumable(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), course_change_stale(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            {enroll_block(course, shown_access.as_ref(), shown_purchases.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, enroll_resumable(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), enroll_stale(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                        },
                        View::Ready(None) => not_found("Course not found"),
                    }
                    if record_ready && enroll_waiting {
                        p { class: "lrn-muted", "Loading enrollment progress…" }
                    }
                    if record_ready {
                        if let Some(error) = &enroll_error {
                            {fail_block(error, retry_enroll)}
                        }
                    }
                    if record_ready && !enroll_waiting && enroll_error.is_none() {
                        {course_progress_block(&enroll_items, id)}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseRecord(port: Arc<dyn LearnPort>, holding_slug: String, id: String) -> Element {
    course_record_inner(port, holding_slug, id, false)
}

fn course_record_inner(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    supplement: bool,
) -> Element {
    let mut scope_sig = use_signal(|| learn_scope(&port, &holding_slug, &id));
    let mut want_sig = use_signal(|| id.clone());
    let scope_now = learn_scope(&port, &holding_slug, &id);
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let want = want_sig.read().clone();
            let out = { p.get_course(&want).await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let second = port.clone();
    let enroll = use_resource(move || {
        let p = second.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.list_assignments().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut enroll_learner = use_signal(String::new);
    let mut enroll_due = use_signal(String::new);
    let mut enroll_reason = use_signal(String::new);
    let mut enroll_draft = use_signal(|| None::<EnrollDraft>);
    let mut review_pick = use_signal(|| CourseAction::Publish);
    let mut review_reason = use_signal(String::new);
    let mut review_draft = use_signal(|| None::<CourseChangeDraft>);
    let mut course_baseline = use_signal(|| None::<LearnCourseDraft>);
    let guard_ctx = try_consume_context::<LearnGuard>();
    let third = port.clone();
    let access = use_resource(move || {
        let p = third.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_workspace_access().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let seventh = port.clone();
    let purchases = use_resource(move || {
        let p = seventh.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.get_purchase_controls().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fourth = port.clone();
    let enroll_write = use_resource(move || {
        let p = fourth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = enroll_draft.read().clone();
            match current {
                Some(want) => p.create_assignment(&want.request, &want.key).await.map(Some),
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let fifth = port.clone();
    let review_write = use_resource(move || {
        let p = fifth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = review_draft.read().clone();
            match current {
                Some(want) => {
                    p.change_course(&want.course_id, &want.change, &want.key)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut doc_target = use_signal(|| None::<(String, i64)>);
    let sixth = port.clone();
    let docs = use_resource(move || {
        let p = sixth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match doc_target.read().clone() {
                Some((doc_id, doc_version)) => {
                    p.list_course_documents(&doc_id, doc_version).await.map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let mut doc_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_add_draft = use_signal(|| None::<DocumentAddDraft>);
    let mut doc_bind_draft = use_signal(|| None::<DocumentBindDraft>);
    let eighth = port.clone();
    let doc_available = use_resource(move || {
        let p = eighth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = { p.document_upload_available().await };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let doc_pick_read = use_resource(move || {
        let picked = doc_picked;
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => {
                                    match UploadFile::new(name, media_type, bytes.to_vec()) {
                                        Some(file) => Ok(Some(file)),
                                        None => Err(
                                            "Select a PDF or image between 1 byte and 10 MB."
                                                .to_owned(),
                                        ),
                                    }
                                }
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err("Select a PDF or image between 1 byte and 10 MB.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let ninth = port.clone();
    let doc_write = use_resource(move || {
        let p = ninth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_add_draft.read().clone();
            match current {
                Some(want) => {
                    p.add_course_document(
                        &want.file,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    let tenth = port.clone();
    let doc_bind_write = use_resource(move || {
        let p = tenth.clone();
        async move {
            let fetched = scope_sig.read().clone();
            let out = {
            let current = doc_bind_draft.read().clone();
            match current {
                Some(want) => {
                    p.bind_course_documents(
                        &want.set_id,
                        &want.target_id,
                        want.expected_version,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        };
            settle_scope(move || (*scope_sig.peek()).clone(), fetched, out).await
        }
    });
    if *scope_sig.peek() != scope_now {
        scope_sig.set(scope_now.clone());
        enroll_draft.set(None);
        enroll_learner.set(String::new());
        enroll_due.set(String::new());
        enroll_reason.set(String::new());
        review_draft.set(None);
        review_reason.set(String::new());
        review_pick.set(CourseAction::Publish);
        doc_target.set(None);
        doc_picked.set(None);
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        course_baseline.set(None);
    }
    if *want_sig.peek() != id {
        want_sig.set(id.clone());
    }
    use_effect(move || {
        let effect_scope = scope_sig.read().clone();
        let got_purchases = purchases.read();
        let (controls, ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &effect_scope));
        let got_record = record.read();
        let shown = match scoped_view((*got_record).as_ref(), &effect_scope) {
            View::Ready(Some(course)) => Some(course.clone()),
            _ => None,
        };
        let got_docs = docs.read();
        let read_page = match scoped_view((*got_docs).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_write = doc_write.read();
        let write_page = match scoped_view((*got_write).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let got_bind = doc_bind_write.read();
        let bind_page = match scoped_view((*got_bind).as_ref(), &effect_scope) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        };
        let effective = bind_page.or(write_page).or(read_page);
        let want = shown.as_ref().and_then(|course| {
            course_doc_target_at(
                shown.as_ref(),
                controls.as_ref(),
                ready,
                doc_target_version(effective.as_ref(), course.version),
            )
        });
        if doc_target.read().clone() != want {
            doc_target.set(want);
            let mut d = docs;
            d.restart();
        }
    });
    let got = record.read();
    let got_enroll = enroll.read();
    let (enroll_items, enroll_error) = match scoped_view((*got_enroll).as_ref(), &scope_now) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let enroll_waiting = (*got_enroll).is_none();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_enroll = Callback::new(move |_: ()| {
        let mut r = enroll;
        r.restart();
    });
    let got_access = access.read();
    let shown_access = match scoped_view((*got_access).as_ref(), &scope_now) {
        View::Ready(value) => Some(value.clone()),
        _ => None,
    };
    let got_purchases = purchases.read();
    let (shown_purchases, purchases_ready) = purchases_state(scoped_view((*got_purchases).as_ref(), &scope_now));
    let shown_course = match scoped_view((*got).as_ref(), &scope_now) {
        View::Ready(Some(course)) => Some(course.clone()),
        _ => None,
    };
    let record_ready = matches!(
        scoped_view((*got).as_ref(), &scope_now),
        View::Ready(_)
    );
    let got_docs = docs.read();
    let docs_page = match scoped_view((*got_docs).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let docs_error = match scoped_view((*got_docs).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let docs_blocked = purchases_ready
        && shown_course.as_ref().is_some_and(|course| {
            can_read_course_documents(course)
                && !can_read_course_documents_purchased(course, shown_purchases.as_ref())
        });
    let docs_waiting = ((*got_docs).is_none() && doc_target.read().is_some())
        || (shown_course.as_ref().is_some_and(can_read_course_documents) && !purchases_ready);
    let retry_docs = Callback::new(move |_: ()| {
        let mut d = docs;
        d.restart();
    });
    let got_enroll_write = enroll_write.read();
    let saved_assignment = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let enroll_fail = match scoped_view((*got_enroll_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let enroll_saving = enroll_draft.read().is_some() && enroll_write.pending();
    let learner_now = enroll_learner.read().clone();
    let due_now = enroll_due.read().clone();
    let enroll_reason_now = enroll_reason.read().clone();
    let enroll_handlers = EnrollHandlers {
        learner: Callback::new(move |value: String| enroll_learner.set(value)),
        due: Callback::new(move |value: String| enroll_due.set(value)),
        reason: Callback::new(move |value: String| enroll_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let learner_for_submit = learner_now.clone();
            let due_for_submit = due_now.clone();
            let reason_for_submit = enroll_reason_now.clone();
            let error_for_submit = enroll_fail.clone();
            let write_for_submit = enroll_write;
            let mut draft_for_submit = enroll_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_submit.pending()) {
                    return;
                }
                if enroll_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    course_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_enroll_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    &learner_for_submit,
                    &due_for_submit,
                    &reason_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            let mut e = enroll;
            e.restart();
            let mut a = access;
            a.restart();
            enroll_draft.set(None);
            enroll_learner.set(String::new());
            enroll_due.set(String::new());
            enroll_reason.set(String::new());
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut rw = review_write;
            rw.restart();
            let mut w = enroll_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = enroll_fail.clone();
            let write_for_retry = enroll_write;
            let draft_for_retry = enroll_draft;
            Callback::new(move |_: ()| {
                if submit_busy(write_for_retry.pending()) {
                    return;
                }
                if !enroll_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    course_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = enroll_write;
            Callback::new(move |_: ()| {
                enroll_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_review_write = review_write.read();
    let saved_review = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Ready(Some(item)) => Some(item.clone()),
        _ => None,
    };
    let review_fail = match scoped_view((*got_review_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let review_saving = review_draft.read().is_some() && review_write.pending();
    let review_reason_now = review_reason.read().clone();
    let review_actions_now = match (&shown_course, &shown_access) {
        (Some(course), Some(value)) => {
            course_actions_for_purchased(course, value, shown_purchases.as_ref())
        }
        _ => Vec::new(),
    };
    let review_pick_raw = review_pick.read().clone();
    let review_pick_now = if review_actions_now.contains(&review_pick_raw) {
        review_pick_raw
    } else {
        review_actions_now
            .first()
            .copied()
            .unwrap_or(CourseAction::Publish)
    };
    let review_handlers = CourseReviewHandlers {
        pick: Callback::new(move |value: CourseAction| review_pick.set(value)),
        reason: Callback::new(move |value: String| review_reason.set(value)),
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let pick_for_submit = review_pick_now;
            let reason_for_submit = review_reason_now.clone();
            let error_for_submit = review_fail.clone();
            let write_for_submit = review_write;
            let mut draft_for_submit = review_draft;
            Callback::new(move |_: ()| {
                if course_change_resumable(
                    &draft_for_submit.read().clone(),
                    error_for_submit.as_ref(),
                    course_for_submit.as_ref(),
                    access_for_submit.as_ref(),
                    purchases_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                let Some(value) = access_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_course_change_purchased(
                    &draft_for_submit.read().clone(),
                    &course,
                    &value,
                    purchases_for_submit.as_ref(),
                    pick_for_submit,
                    &reason_for_submit,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        refresh: Callback::new(move |_: ()| {
            let mut r = record;
            r.restart();
            let mut a = access;
            a.restart();
            review_draft.set(None);
            review_reason.set(String::new());
            review_pick.set(CourseAction::Publish);
            let mut w = review_write;
            w.restart();
        }),
        retry: {
            let course_for_retry = shown_course.clone();
            let access_for_retry = shown_access.clone();
            let purchases_for_retry = shown_purchases.clone();
            let error_for_retry = review_fail.clone();
            let write_for_retry = review_write;
            let draft_for_retry = review_draft;
            Callback::new(move |_: ()| {
                if !course_change_resumable(
                    &draft_for_retry.read().clone(),
                    error_for_retry.as_ref(),
                    course_for_retry.as_ref(),
                    access_for_retry.as_ref(),
                    purchases_for_retry.as_ref(),
                ) {
                    return;
                }
                let mut r = write_for_retry;
                r.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = review_write;
            Callback::new(move |_: ()| {
                review_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
            })
        },
    };
    let got_doc_available = doc_available.read();
    let doc_upload_ok = matches!(scoped_view((*got_doc_available).as_ref(), &scope_now), View::Ready(true));
    let doc_ready_file = match &*doc_pick_read.read() {
        Some((tag, Ok(Some(file)))) if *tag == scope_now => Some(file.clone()),
        _ => None,
    };
    let doc_pick_error = match &*doc_pick_read.read() {
        Some((tag, Err(message))) if *tag == scope_now => Some(message.clone()),
        _ => None,
    };
    let got_doc_write = doc_write.read();
    let doc_saved = match scoped_view((*got_doc_write).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let doc_fail = match scoped_view((*got_doc_write).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_doc_bind = doc_bind_write.read();
    let doc_bind_saved = match scoped_view((*got_doc_bind).as_ref(), &scope_now) {
        View::Ready(Some(page)) => Some(page.clone()),
        _ => None,
    };
    let doc_bind_fail = match scoped_view((*got_doc_bind).as_ref(), &scope_now) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let doc_effective_page = doc_bind_saved
        .clone()
        .or_else(|| doc_saved.clone())
        .or_else(|| docs_page.clone());
    let doc_version = shown_course
        .as_ref()
        .map(|course| doc_target_version(doc_effective_page.as_ref(), course.version));
    let doc_add_held = shown_course.as_ref().is_some_and(|course| {
        doc_add_resumable(
            &doc_add_draft.read().clone(),
            &course.id,
            doc_version.unwrap_or(course.version),
            doc_fail.as_ref(),
        )
    });
    let doc_bind_held = shown_course.as_ref().is_some_and(|course| {
        doc_effective_page
            .as_ref()
            .and_then(can_bind_document_set)
            .is_some_and(|set_id| {
                doc_bind_resumable(
                    &doc_bind_draft.read().clone(),
                    &set_id,
                    &course.id,
                    doc_version.unwrap_or(course.version),
                    doc_bind_fail.as_ref(),
                )
            })
    });
    let doc_held = doc_add_held || doc_bind_held;
    let doc_busy = (doc_add_draft.read().is_some() && doc_write.pending())
        || (doc_bind_draft.read().is_some() && doc_bind_write.pending());
    let course_draft_now = LearnCourseDraft {
        enroll_learner: learner_now.clone(),
        enroll_due: due_now.clone(),
        enroll_reason: enroll_reason_now.clone(),
        review_pick: review_pick.read().clone(),
        review_reason: review_reason_now.clone(),
        doc_picked: doc_picked.read().is_some(),
    };
    if course_baseline.peek().is_none() {
        course_baseline.set(Some(course_draft_now.clone()));
    }
    if saved_assignment.is_some()
        || saved_review.is_some()
        || doc_saved.is_some()
        || doc_bind_saved.is_some()
    {
        if !matches!(&*course_baseline.peek(), Some(base) if base == &course_draft_now) {
            course_baseline.set(Some(course_draft_now.clone()));
        }
    }
    let course_held = enroll_resumable(
        &enroll_draft.read().clone(),
        enroll_fail.as_ref(),
        shown_course.as_ref(),
        shown_access.as_ref(),
        shown_purchases.as_ref(),
    ) || course_change_resumable(
        &review_draft.read().clone(),
        review_fail.as_ref(),
        shown_course.as_ref(),
        shown_access.as_ref(),
        shown_purchases.as_ref(),
    ) || doc_held;
    let course_dirty = matches!(&*course_baseline.peek(), Some(base) if learn_course_dirty(&course_draft_now, base, course_held));
    learn_sync_guard(&guard_ctx, course_dirty);
    let doc_manageable = purchases_ready
        && shown_course.as_ref().is_some_and(|course| {
            can_manage_course_documents(course, shown_access.as_ref(), shown_purchases.as_ref())
        });
    let doc_handlers = DocumentManageHandlers {
        pick: {
            let pick_read = doc_pick_read;
            Callback::new(move |data: dioxus::html::FileData| {
                doc_picked.set(Some(data));
                let mut r = pick_read;
                r.restart();
            })
        },
        submit: {
            let course_for_submit = shown_course.clone();
            let access_for_submit = shown_access.clone();
            let purchases_for_submit = shown_purchases.clone();
            let ready_for_submit = purchases_ready;
            let version_for_submit = doc_version;
            let file_for_submit = doc_ready_file.clone();
            let error_for_submit = doc_fail.clone();
            let write_for_submit = doc_write;
            let mut draft_for_submit = doc_add_draft;
            Callback::new(move |_: ()| {
                let Some(course) = course_for_submit.clone() else {
                    return;
                };
                if !ready_for_submit
                    || !can_manage_course_documents(
                        &course,
                        access_for_submit.as_ref(),
                        purchases_for_submit.as_ref(),
                    )
                {
                    return;
                }
                if doc_add_resumable(
                    &draft_for_submit.read().clone(),
                    &course.id,
                    version_for_submit.unwrap_or(course.version),
                    error_for_submit.as_ref(),
                ) {
                    let mut r = write_for_submit;
                    r.restart();
                    return;
                }
                let Some(file) = file_for_submit.clone() else {
                    return;
                };
                if replay_held(&draft_for_submit.read().clone(), error_for_submit.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_add(
                    &draft_for_submit.read().clone(),
                    &course.id,
                    version_for_submit.unwrap_or(course.version),
                    &file,
                ) else {
                    return;
                };
                draft_for_submit.set(Some(planned));
                let mut r = write_for_submit;
                r.restart();
            })
        },
        bind: {
            let course_for_bind = shown_course.clone();
            let version_for_bind = doc_version;
            let access_for_bind = shown_access.clone();
            let purchases_for_bind = shown_purchases.clone();
            let ready_for_bind = purchases_ready;
            let page_for_bind = doc_effective_page.clone();
            let error_for_bind = doc_bind_fail.clone();
            let write_for_bind = doc_bind_write;
            let mut draft_for_bind = doc_bind_draft;
            Callback::new(move |set_id: String| {
                let Some(course) = course_for_bind.clone() else {
                    return;
                };
                if !ready_for_bind
                    || !can_manage_course_documents(
                        &course,
                        access_for_bind.as_ref(),
                        purchases_for_bind.as_ref(),
                    )
                {
                    return;
                }
                if doc_bind_resumable(
                    &draft_for_bind.read().clone(),
                    &set_id,
                    &course.id,
                    version_for_bind.unwrap_or(course.version),
                    error_for_bind.as_ref(),
                ) {
                    let mut r = write_for_bind;
                    r.restart();
                    return;
                }
                let Some(page) = page_for_bind.clone() else {
                    return;
                };
                if replay_held(&draft_for_bind.read().clone(), error_for_bind.as_ref()) {
                    return;
                }
                let Some(planned) = plan_document_bind(
                    &draft_for_bind.read().clone(),
                    &page,
                    &course.id,
                    version_for_bind.unwrap_or(course.version),
                ) else {
                    return;
                };
                draft_for_bind.set(Some(planned));
                let mut r = write_for_bind;
                r.restart();
            })
        },
        retry: {
            let write_for_retry = doc_write;
            let bind_for_retry = doc_bind_write;
            let docs_for_retry = docs;
            let add_held = doc_add_held && doc_manageable;
            let bind_held = doc_bind_held && doc_manageable;
            let add_stale = replay_held(&doc_add_draft.read().clone(), doc_fail.as_ref())
                && !doc_add_held;
            let bind_stale =
                replay_held(&doc_bind_draft.read().clone(), doc_bind_fail.as_ref())
                    && !doc_bind_held;
            let mut add_for_retry = doc_add_draft;
            let mut bind_draft_for_retry = doc_bind_draft;
            Callback::new(move |_: ()| {
                match doc_retry_action(add_held, bind_held, add_stale, bind_stale) {
                    DocRetry::Bind => {
                        let mut r = bind_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::Add => {
                        let mut r = write_for_retry;
                        r.restart();
                        return;
                    }
                    DocRetry::RefreshOnly => {
                        let mut d = docs_for_retry;
                        d.restart();
                        return;
                    }
                    DocRetry::Fresh => {}
                }
                add_for_retry.set(None);
                bind_draft_for_retry.set(None);
                let mut w = write_for_retry;
                w.restart();
                let mut b = bind_for_retry;
                b.restart();
                let mut d = docs_for_retry;
                d.restart();
            })
        },
        dismiss: {
            let write_for_dismiss = doc_write;
            let bind_for_dismiss = doc_bind_write;
            Callback::new(move |_: ()| {
                doc_add_draft.set(None);
                doc_bind_draft.set(None);
                let mut r = write_for_dismiss;
                r.restart();
                let mut b = bind_for_dismiss;
                b.restart();
            })
        },
    };
    let doc_manage = if doc_manageable {
        Some(DocumentManageView {
            input_id: "lrn-course-documents-file".to_owned(),
            available: doc_upload_ok,
            file_name: doc_ready_file.as_ref().map(|file| {
                format!("{} · {} bytes", file.name.trim(), file.bytes.len())
            }),
            pick_error: doc_pick_error,
            busy: doc_busy,
            held: doc_held,
            stale: (replay_held(&doc_add_draft.read().clone(), doc_fail.as_ref()) && !doc_add_held) || (replay_held(&doc_bind_draft.read().clone(), doc_bind_fail.as_ref()) && !doc_bind_held),
            saved: (doc_saved.is_some() || doc_bind_saved.is_some()) && !doc_held,
            bindable_set: doc_effective_page.as_ref().and_then(can_bind_document_set),
            error: doc_bind_fail.clone().or_else(|| doc_fail.clone()),
            handlers: doc_handlers,
        })
    } else {
        None
    };
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Course", &holding_slug)}
            section { class: "lrn-card", aria_label: "Course record",
                match scoped_view((*got).as_ref(), &scope_now) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(course)) => rsx! {
                            {course_detail(course)}
                            {documents_block("Course material", doc_effective_page.as_ref(), docs_waiting && doc_effective_page.is_none(), docs_blocked, docs_error.as_ref(), retry_docs, doc_manage, &port)}
                            {course_review_block(course, shown_access.as_ref(), shown_purchases.as_ref(), review_pick_now, &review_reason_now, review_saving, course_change_resumable(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), course_change_stale(&review_draft.read().clone(), review_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_review.as_ref(), review_fail.as_ref(), review_handlers)}
                            if !supplement {
                                {enroll_block(course, shown_access.as_ref(), shown_purchases.as_ref(), &learner_now, &due_now, &enroll_reason_now, enroll_saving, enroll_resumable(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), enroll_stale(&enroll_draft.read().clone(), enroll_fail.as_ref(), Some(course), shown_access.as_ref(), shown_purchases.as_ref()), saved_assignment.as_ref(), enroll_fail.as_ref(), enroll_handlers)}
                            }
                        },
                    View::Ready(None) => not_found("Course not found"),
                }
                if record_ready && enroll_waiting {
                    p { class: "lrn-muted", "Loading enrollment progress…" }
                }
                if record_ready {
                    if let Some(error) = &enroll_error {
                        {fail_block(error, retry_enroll)}
                    }
                }
                if record_ready && !enroll_waiting && enroll_error.is_none() {
                    {course_progress_block(&enroll_items, &id)}
                }
            }
        }
    }
}

pub fn record_section(section: Option<&str>) -> Option<&'static str> {
    match section {
        None | Some("") | Some("overview") => Some("overview"),
        Some(_) => None,
    }
}

#[allow(non_snake_case)]
pub fn CourseRecordSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Course", &holding_slug)}
                section { class: "lrn-card", aria_label: "Course record",
                    {not_found("Course not found")}
                }
            }
        }
    } else {
        CourseRecord(port, holding_slug, id)
    }
}

#[allow(non_snake_case)]
pub fn CourseRecordPane(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
) -> Element {
    course_record_inner(port, holding_slug, id, true)
}

#[allow(non_snake_case)]
pub fn CourseRecordPaneSection(
    port: Arc<dyn LearnPort>,
    holding_slug: String,
    id: String,
    section: Option<String>,
) -> Element {
    if record_section(section.as_deref()).is_none() {
        rsx! {
            div { class: "lrn-root",
                style { "{CSS}" }
                {head("Course", &holding_slug)}
                section { class: "lrn-card", aria_label: "Course record",
                    {not_found("Course not found")}
                }
            }
        }
    } else {
        CourseRecordPane(port, holding_slug, id)
    }
}
