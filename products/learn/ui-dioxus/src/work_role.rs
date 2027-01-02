use dioxus::prelude::*;
use crate::port::{LearnError};
use crate::shared::{CSS, SIGN_IN_TEXT, error_line, head};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleOption {
    pub assignment_id: String,
    pub assignment_version: i64,
    pub label: String,
    pub purchase_purpose: String,
    pub source_record: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkRoleChoices {
    pub company_name: String,
    pub revision: i64,
    pub selected_id: Option<String>,
    pub target: Option<String>,
    pub options: Vec<WorkRoleOption>,
}

pub enum WorkRoleView<'a> {
    Denied,
    Wait,
    SignIn,
    Empty,
    Fail(&'a LearnError),
    Redirect(String),
    Ready(&'a WorkRoleChoices),
}

pub fn work_role_access_label(purpose: &str, source_record: bool, th: bool) -> Option<&'static str> {
    if source_record {
        return Some(if th {
            "เฉพาะงานที่ได้รับสิทธิ์"
        } else {
            "Authorized work"
        });
    }
    match purpose {
        "new-work" => None,
        "history" => Some(if th {
            "ประวัติเท่านั้น"
        } else {
            "History only"
        }),
        _ => Some(if th {
            "งานเดิมและประวัติ"
        } else {
            "Existing work and history"
        }),
    }
}

pub fn work_role_launch_path(company_id: &str, target: &str) -> String {
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company_id),
        erpx_client::wire::escape(target)
    )
}

pub fn work_role_launch_action(holding_routing: bool, audience: &str) -> String {
    if holding_routing && !audience.trim().is_empty() {
        format!("/launch?app={}", erpx_client::wire::escape(audience.trim()))
    } else {
        "/launch".to_owned()
    }
}

pub fn work_role_view<'a>(
    valid_input: bool,
    notice_access_changed: bool,
    company_id: &str,
    target: &str,
    result: Option<&'a Result<WorkRoleChoices, LearnError>>,
) -> WorkRoleView<'a> {
    if !valid_input {
        return WorkRoleView::Denied;
    }
    match result {
        None => WorkRoleView::Wait,
        Some(Err(LearnError::Unauthorized)) => WorkRoleView::SignIn,
        Some(Err(LearnError::NotFound | LearnError::PackageRequired)) => WorkRoleView::Empty,
        Some(Err(error)) => WorkRoleView::Fail(error),
        Some(Ok(choices)) => {
            let live = choices
                .target
                .as_deref()
                .is_some_and(|value| !value.is_empty());
            if live && !notice_access_changed {
                WorkRoleView::Redirect(work_role_launch_path(company_id, target))
            } else {
                WorkRoleView::Ready(choices)
            }
        }
    }
}

#[allow(non_snake_case)]

#[allow(clippy::too_many_arguments)]
pub fn ChooseWorkRole(
    valid_input: bool,
    notice_access_changed: bool,
    holding_routing: bool,
    audience: String,
    company_id: String,
    target: String,
    product_label: String,
    th: bool,
    choices: Option<Result<WorkRoleChoices, LearnError>>,
) -> Element {
    let view = work_role_view(
        valid_input,
        notice_access_changed,
        &company_id,
        &target,
        choices.as_ref(),
    );
    let heading = if th {
        "เลือกบทบาททำงาน"
    } else {
        "Choose a work role"
    };
    let instruction = if th {
        "เลือกบทบาทที่จะใช้ในพื้นที่ทำงานนี้"
    } else {
        "Choose the role to use in this workspace."
    };
    let changed_text = if th {
        "สิทธิ์หรือบทบาทเปลี่ยนไป โปรดตรวจรายการล่าสุดและเลือกอีกครั้ง"
    } else {
        "Your access or selected role changed. Review the current choices and choose again."
    };
    let none_text = if th {
        "ไม่มีบทบาทและแพ็กเกจที่พร้อมใช้สำหรับหน้านี้ โปรดกลับไปเลือกพื้นที่ทำงาน"
    } else {
        "No current role and package can open this page. Return to Apps to choose a workspace."
    };
    let submit_text = if th { "ใช้บทบาทนี้" } else { "Use this role" };
    let launch_action = work_role_launch_action(holding_routing, &audience);
    let (state_text, redirect_now, choices_now) = match view {
        WorkRoleView::Denied => (Some(error_line(&LearnError::NotFound)), None, None),
        WorkRoleView::Wait => (Some("Loading…".to_owned()), None, None),
        WorkRoleView::SignIn => (Some(SIGN_IN_TEXT.to_owned()), None, None),
        WorkRoleView::Empty => (Some(none_text.to_owned()), None, None),
        WorkRoleView::Fail(error) => (Some(error_line(error)), None, None),
        WorkRoleView::Redirect(path) => (None, Some(path), None),
        WorkRoleView::Ready(choices) => (None, None, Some(choices.clone())),
    };
    rsx! {
        div { class: "lrn-root",
            style { "{CSS}" }
            {head(heading, &audience)}
            if let Some(text) = &state_text {
                p { class: "lrn-muted", role: "alert", "{text}" }
            }
            if let Some(choices_now) = &choices_now {
                p { class: "lrn-muted", "{choices_now.company_name} · {product_label}" }
                p { class: "lrn-muted", "{instruction}" }
                if notice_access_changed {
                    p { class: "lrn-notice-title", role: "alert", "{changed_text}" }
                }
                for option in &choices_now.options {
                    form {
                        key: "{option.assignment_id}",
                        method: "post",
                        action: "{launch_action}",
                        strong { "{option.label}" }
                        if let Some(detail) = work_role_access_label(&option.purchase_purpose, option.source_record, th) {
                            span { class: "lrn-muted", " {detail}" }
                        }
                        input { type: "hidden", name: "companyId", value: "{company_id}" }
                        input { type: "hidden", name: "next", value: "{target}" }
                        input { type: "hidden", name: "assignmentId", value: "{option.assignment_id}" }
                        input { type: "hidden", name: "assignmentVersion", value: "{option.assignment_version}" }
                        input { type: "hidden", name: "revision", value: "{choices_now.revision}" }
                        div {
                            button { class: "lrn-btn", type: "submit", "{submit_text}" }
                        }
                    }
                }
            }
            if let Some(path) = &redirect_now {
                a { class: "lrn-btn", href: "{path}", "Continue" }
            }
        }
    }
}
