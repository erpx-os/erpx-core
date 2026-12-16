use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Assignment, AssignmentPage, Course, CoursePage, LearnError, LearnPort,
};

const CSS: &str = include_str!("learn.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a LearnError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LearnError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn dur_text(minutes: i64) -> String {
    format!("{minutes} min")
}

pub fn score_text(score_bps: Option<i64>) -> String {
    match score_bps {
        None => String::new(),
        Some(bps) => {
            let sign = if bps < 0 { "-" } else { "" };
            let abs = bps.unsigned_abs();
            let whole = abs / 100;
            let rest = abs % 100;
            if rest == 0 {
                format!("{sign}{whole}%")
            } else if rest % 10 == 0 {
                format!("{sign}{whole}.{}%", rest / 10)
            } else {
                format!("{sign}{whole}.{rest:02}%")
            }
        }
    }
}

pub fn error_line(error: &LearnError) -> String {
    match error {
        LearnError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LearnError::NotFound => "That record was not found.".to_owned(),
        LearnError::Unavailable(message) => message.clone(),
        LearnError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &LearnError) -> bool {
    matches!(
        error,
        LearnError::Unauthorized | LearnError::Unavailable(_)
    )
}

pub fn course_row(course: &Course) -> Row {
    Row {
        id: course.id.clone(),
        title: if course.title.is_empty() {
            course.id.clone()
        } else {
            course.title.clone()
        },
        sub: join_bits(&[&course.provider, &course.state]),
        amount: dur_text(course.duration_min),
    }
}

pub fn assignment_row(assignment: &Assignment) -> Row {
    Row {
        id: assignment.id.clone(),
        title: if assignment.course_title.is_empty() {
            assignment.id.clone()
        } else {
            assignment.course_title.clone()
        },
        sub: join_bits(&[&assignment.learner_name, &assignment.state]),
        amount: score_text(assignment.score_bps),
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

pub fn course_rows(page: &CoursePage) -> Vec<Row> {
    page.items.iter().map(course_row).collect()
}

pub fn assignment_rows(page: &AssignmentPage) -> Vec<Row> {
    page.items.iter().map(assignment_row).collect()
}

pub fn find_course<'a>(page: &'a CoursePage, id: &str) -> Option<&'a Course> {
    page.items.iter().find(|course| course.id == id)
}

pub fn find_assignment<'a>(page: &'a AssignmentPage, id: &str) -> Option<&'a Assignment> {
    page.items.iter().find(|item| item.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_course(page: &CoursePage, id: &str) -> Pick {
    match find_course(page, id) {
        Some(course) => Pick::Show(course.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_assignment(page: &AssignmentPage, id: &str) -> Pick {
    match find_assignment(page, id) {
        Some(assignment) => Pick::Show(assignment.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "First page".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "lrn-head",
            p { class: "lrn-eyebrow", "Learn · {slug}" }
            h1 { class: "lrn-title", "{title}" }
        }
    }
}

fn fail_block(error: &LearnError, retry: Callback<()>) -> Element {
    if *error == LearnError::Unauthorized {
        rsx! {
            div { class: "lrn-signin", role: "alert",
                p { class: "lrn-signin-title", "Sign-in required" }
                p { class: "lrn-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "lrn-btn lrn-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "lrn-load-error",
                p { class: "lrn-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "lrn-btn lrn-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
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
        }
    }
}

fn assignment_detail(assignment: &Assignment) -> Element {
    let score = match assignment.score_bps {
        Some(_) => score_text(assignment.score_bps),
        None => "—".to_owned(),
    };
    rsx! {
        dl { class: "lrn-fields",
            div { class: "lrn-field", dt { "Course" } dd { "{assignment.course_title}" } }
            div { class: "lrn-field", dt { "Learner" } dd { "{assignment.learner_name}" } }
            div { class: "lrn-field", dt { "Due date" } dd { "{assignment.due_date}" } }
            div { class: "lrn-field", dt { "State" } dd { "{assignment.state}" } }
            div { class: "lrn-field", dt { "Score" } dd { "{score}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "lrn-empty",
            p { class: "lrn-empty-title", "{title}" }
            p { class: "lrn-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn LearnHome(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let courses = use_resource(move || {
        let p = first.clone();
        async move { p.list_courses().await }
    });
    let second = port.clone();
    let assignments = use_resource(move || {
        let p = second.clone();
        async move { p.list_assignments().await }
    });
    let got_courses = courses.read();
    let (course_value, course_caption) = tile(view((*got_courses).as_ref()), |page: &CoursePage| {
        page.items.len()
    });
    let got_assignments = assignments.read();
    let (assign_value, assign_caption) =
        tile(view((*got_assignments).as_ref()), |page: &AssignmentPage| {
            page.items.len()
        });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Learn home", &holding_slug)}
            section { class: "lrn-tiles", aria_label: "Learn summary",
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Courses" }
                    span { class: "lrn-tile-value", "{course_value}" }
                    span { class: "lrn-tile-caption", "{course_caption}" }
                }
                div { class: "lrn-tile",
                    span { class: "lrn-tile-label", "Assignments" }
                    span { class: "lrn-tile-value", "{assign_value}" }
                    span { class: "lrn-tile-caption", "{assign_caption}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_courses().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_course(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (course_rows(page), None),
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
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Courses", &holding_slug)}
            section { class: "lrn-card", aria_label: "Courses",
                h2 { class: "lrn-h2", "Courses" }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No courses yet" }
                        p { class: "lrn-muted", "New courses will appear here as soon as they arrive." }
                    }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "lrn-row-title", "{row.title}" }
                                span { class: "lrn-row-sub", "{row.sub}" }
                            }
                            span { class: "lrn-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Course record",
                    h2 { class: "lrn-h2", "Course {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(course)) => course_detail(course),
                        View::Ready(None) => not_found("Course not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CourseRecord(port: Arc<dyn LearnPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_course(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Course", &holding_slug)}
            section { class: "lrn-card", aria_label: "Course record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(course)) => course_detail(course),
                    View::Ready(None) => not_found("Course not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentList(port: Arc<dyn LearnPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_assignments().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_assignment(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (assignment_rows(page), None),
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
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignments", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignments",
                h2 { class: "lrn-h2", "Assignments" }
                if waiting {
                    p { class: "lrn-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "lrn-empty",
                        p { class: "lrn-empty-title", "No assignments yet" }
                        p { class: "lrn-muted", "New assignments will appear here as soon as they arrive." }
                    }
                }
                div { class: "lrn-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "lrn-row lrn-row-active" } else { "lrn-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "lrn-row-title", "{row.title}" }
                                span { class: "lrn-row-sub", "{row.sub}" }
                            }
                            span { class: "lrn-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "lrn-card", aria_label: "Assignment record",
                    h2 { class: "lrn-h2", "Assignment {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(assignment)) => assignment_detail(assignment),
                        View::Ready(None) => not_found("Assignment not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AssignmentRecord(
    port: Arc<dyn LearnPort>,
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
                Ok(None)
            } else {
                p.get_assignment(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head("Assignment", &holding_slug)}
            section { class: "lrn-card", aria_label: "Assignment record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "lrn-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(assignment)) => assignment_detail(assignment),
                    View::Ready(None) => not_found("Assignment not found"),
                }
            }
        }
    }
}
