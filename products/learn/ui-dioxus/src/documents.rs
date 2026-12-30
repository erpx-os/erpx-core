use std::sync::{Arc};
use dioxus::prelude::*;
use crate::port::{AssignmentDetail, CAP_CERTIFICATES, CAP_COURSES, Course, DocumentLink, DocumentPage, LearnError, LearnPort, PurchaseControls, PurchasePurpose, UploadFile, WorkspaceAccess, purchased, upload_file_ok};
use crate::assignments::{mint_nonce_key, state_label};
use crate::shared::{PACKAGE_TEXT, fail_block, fail_plain, held_stale_block, join_bits, replay_held};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocRetry {
    Bind,
    Add,
    RefreshOnly,
    Fresh,
}

pub fn doc_retry_action(
    add_held: bool,
    bind_held: bool,
    add_stale: bool,
    bind_stale: bool,
) -> DocRetry {
    if bind_held {
        DocRetry::Bind
    } else if add_held {
        DocRetry::Add
    } else if add_stale || bind_stale {
        DocRetry::RefreshOnly
    } else {
        DocRetry::Fresh
    }
}

pub fn can_read_course_documents(course: &Course) -> bool {
    course.can_read_documents
        && !course.id.trim().is_empty()
        && (1..=9_007_199_254_740_991).contains(&course.version)
}

pub fn can_read_certificate_documents(detail: &AssignmentDetail) -> bool {
    detail.can_read_documents
        && (1..=9_007_199_254_740_991).contains(&detail.version)
}

pub fn can_read_course_documents_purchased(
    course: &Course,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_read_course_documents(course)
        && purchased(controls, CAP_COURSES, PurchasePurpose::History)
}

pub fn can_read_certificate_documents_purchased(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    can_read_certificate_documents(detail)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::History)
}

pub fn size_text(bytes: Option<i64>) -> String {
    match bytes {
        Some(value) if value < 0 => "—".to_owned(),
        Some(value) if value < 1024 => format!("{value} B"),
        Some(value) if value < 1024 * 1024 => format!("{} KB", value.saturating_add(1023) / 1024),
        Some(value) => format!("{} MB", value.saturating_add(524_288) / 1_048_576),
        None => "—".to_owned(),
    }
}

fn document_line(link: &DocumentLink) -> String {
    let state = if link.ready() {
        "Ready".to_owned()
    } else {
        state_label(&link.link_state)
    };
    join_bits(&[&link.filename, &link.media_type, &size_text(link.bytes), &state])
}

pub fn document_lines(page: &DocumentPage) -> Vec<String> {
    let mut out = Vec::new();
    for set in &page.items {
        for link in &set.links {
            out.push(document_line(link));
        }
    }
    out
}

pub fn document_active(link: &DocumentLink) -> bool {
    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
}

pub fn document_preview_ok(link: &DocumentLink) -> bool {
    document_active(link) && link.preview_available && !link.id.trim().is_empty()
}

pub fn document_download_ok(link: &DocumentLink) -> bool {
    document_active(link)
        && link.source_state.as_deref() == Some("available")
        && !link.id.trim().is_empty()
}

pub fn can_manage_course_documents(
    course: &Course,
    access: Option<&WorkspaceAccess>,
    controls: Option<&PurchaseControls>,
) -> bool {
    course.can_manage_documents
        && !course.id.trim().is_empty()
        && (1..=9_007_199_254_740_991).contains(&course.version)
        && access.is_some()
        && purchased(controls, CAP_COURSES, PurchasePurpose::NewWork)
}

pub fn can_manage_certificate_documents(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
) -> bool {
    detail.can_manage_documents
        && (1..=9_007_199_254_740_991).contains(&detail.version)
        && purchased(controls, CAP_CERTIFICATES, PurchasePurpose::SettleExisting)
        && !matches!(&detail.certificate, Some(cert) if !cert.revocation_id.trim().is_empty())
}

pub fn can_bind_document_set(page: &DocumentPage) -> Option<String> {
    page.items
        .iter()
        .find(|set| {
            set.state == "draft"
                && !set.links.is_empty()
                && set.links.iter().all(|link| {
                    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
                        && link.source_state.as_deref() == Some("available")
                })
        })
        .map(|set| set.id.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentAddDraft {
    pub target_id: String,
    pub expected_version: i64,
    pub file: UploadFile,
    pub key: String,
}

pub fn plan_document_add(
    current: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    file: &UploadFile,
) -> Option<DocumentAddDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 180
        || !(1..=9_007_199_254_740_991).contains(&expected_version)
        || !upload_file_ok(file)
    {
        return None;
    }
    let key = match current {
        Some(held)
            if held.target_id == target_id
                && held.expected_version == expected_version
                && held.file == *file
                && !held.key.is_empty() =>
        {
            held.key.clone()
        }
        _ => mint_nonce_key(target_id, expected_version, "document-add")?,
    };
    Some(DocumentAddDraft {
        target_id: target_id.to_owned(),
        expected_version,
        file: file.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentBindDraft {
    pub set_id: String,
    pub target_id: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_document_bind(
    current: &Option<DocumentBindDraft>,
    page: &DocumentPage,
    target_id: &str,
    expected_version: i64,
) -> Option<DocumentBindDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 180
        || !(1..=9_007_199_254_740_991).contains(&expected_version)
    {
        return None;
    }
    let set_id = can_bind_document_set(page)?;
    let key = match current {
        Some(held)
            if held.set_id == set_id
                && held.target_id == target_id
                && held.expected_version == expected_version
                && !held.key.is_empty() =>
        {
            held.key.clone()
        }
        _ => mint_nonce_key(&set_id, expected_version, "document-bind")?,
    };
    Some(DocumentBindDraft {
        set_id,
        target_id: target_id.to_owned(),
        expected_version,
        key,
    })
}

pub fn doc_add_resumable(
    held: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            draft.target_id == target_id.trim()
                && draft.expected_version == expected_version
                && !draft.key.is_empty()
                && upload_file_ok(&draft.file)
        })
}

pub fn doc_add_stale(
    held: &Option<DocumentAddDraft>,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error) && !doc_add_resumable(held, target_id, expected_version, error)
}

pub fn doc_bind_resumable(
    held: &Option<DocumentBindDraft>,
    set_id: &str,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && held.as_ref().is_some_and(|draft| {
            draft.set_id == set_id.trim()
                && draft.target_id == target_id.trim()
                && draft.expected_version == expected_version
                && !draft.key.is_empty()
        })
}

pub fn doc_bind_stale(
    held: &Option<DocumentBindDraft>,
    set_id: &str,
    target_id: &str,
    expected_version: i64,
    error: Option<&LearnError>,
) -> bool {
    replay_held(held, error)
        && !doc_bind_resumable(held, set_id, target_id, expected_version, error)
}

pub fn course_doc_target(
    course: Option<&Course>,
    controls: Option<&PurchaseControls>,
    ready: bool,
) -> Option<(String, i64)> {
    let course = course?;
    course_doc_target_at(Some(course), controls, ready, course.version)
}

pub fn course_doc_target_at(
    course: Option<&Course>,
    controls: Option<&PurchaseControls>,
    ready: bool,
    version: i64,
) -> Option<(String, i64)> {
    let course = course?;
    if ready
        && can_read_course_documents_purchased(course, controls)
        && (1..=9_007_199_254_740_991).contains(&version)
    {
        Some((course.id.clone(), version))
    } else {
        None
    }
}

pub fn doc_target_version(page: Option<&DocumentPage>, fallback: i64) -> i64 {
    page.and_then(|page| {
        page.items
            .iter()
            .map(|set| set.expected_target_version)
            .filter(|version| (1..=9_007_199_254_740_991).contains(version))
            .max()
    })
    .unwrap_or(fallback)
}

pub fn certificate_doc_target_at(
    detail: &AssignmentDetail,
    controls: Option<&PurchaseControls>,
    ready: bool,
    version: i64,
) -> Option<(String, i64)> {
    if ready
        && can_read_certificate_documents_purchased(detail, controls)
        && (1..=9_007_199_254_740_991).contains(&version)
    {
        Some((detail.assignment.id.clone(), version))
    } else {
        None
    }
}

pub struct DocumentManageHandlers {
    pub pick: Callback<dioxus::html::FileData>,
    pub submit: Callback<()>,
    pub bind: Callback<String>,
    pub retry: Callback<()>,
    pub dismiss: Callback<()>,
}

pub struct DocumentManageView {
    pub input_id: String,
    pub available: bool,
    pub file_name: Option<String>,
    pub pick_error: Option<String>,
    pub busy: bool,
    pub held: bool,
    pub stale: bool,
    pub saved: bool,
    pub bindable_set: Option<String>,
    pub error: Option<LearnError>,
    pub handlers: DocumentManageHandlers,
}

pub(crate) fn documents_block(
    title: &str,
    page: Option<&DocumentPage>,
    waiting: bool,
    blocked: bool,
    error: Option<&LearnError>,
    retry: Callback<()>,
    manage: Option<DocumentManageView>,
    port: &Arc<dyn LearnPort>,
) -> Element {
    if page.is_none() && !waiting && !blocked && error.is_none() && manage.is_none() {
        return rsx! {};
    }
    let links: Vec<DocumentLink> = page
        .map(|page| {
            page.items
                .iter()
                .flat_map(|set| set.links.iter().cloned())
                .collect()
        })
        .unwrap_or_default();
    rsx! {
        div { class: "lrn-docs-block",
            h3 { class: "lrn-h3", "{title}" }
            if waiting {
                p { class: "lrn-muted", "Loading documents…" }
            }
            if blocked {
                p { class: "lrn-muted", "{PACKAGE_TEXT}" }
            }
            if let Some(error) = error {
                {fail_block(error, retry)}
            }
            if page.is_some() {
                if links.is_empty() {
                    p { class: "lrn-muted", "No documents yet." }
                }
                if !links.is_empty() {
                    ul { class: "lrn-docs",
                        for link in links.clone() {
                            li { key: "{link.id}", "{document_line(&link)}"
                                if document_preview_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, true) {
                                        a {
                                            class: "lrn-btn lrn-btn-ghost",
                                            href: "{href}",
                                            target: "_blank",
                                            rel: "noopener noreferrer",
                                            aria_label: "Open sanitized preview of {link.filename}",
                                            "Preview"
                                        }
                                    }
                                }
                                if document_download_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, false) {
                                        a {
                                            class: "lrn-btn lrn-btn-ghost",
                                            href: "{href}",
                                            aria_label: "Download {link.filename}",
                                            "Download"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(manage) = manage {
                div { class: "lrn-actions-block",
                    if !manage.available {
                        p { class: "lrn-muted", "Adding documents is not available in this workspace." }
                    }
                    if manage.available {
                        div { class: "lrn-filter",
                            label { class: "lrn-label", r#for: "{manage.input_id}", "Document (PDF or image, up to 10 MB)" }
                            input {
                                id: "{manage.input_id}",
                                class: "lrn-input",
                                r#type: "file",
                                accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                                disabled: manage.busy || manage.held || manage.stale,
                                onchange: move |event| {
                                    if let Some(data) = event.files().into_iter().next() {
                                        manage.handlers.pick.call(data);
                                    }
                                },
                            }
                        }
                        if let Some(name) = &manage.file_name {
                            p { class: "lrn-muted", "{name}" }
                        }
                        if let Some(message) = &manage.pick_error {
                            p { class: "lrn-error", role: "alert", "{message}" }
                        }
                        div { class: "lrn-actions",
                            button {
                                class: "lrn-btn",
                                disabled: manage.busy || manage.held || manage.stale || manage.file_name.is_none(),
                                onclick: move |_| manage.handlers.submit.call(()),
                                if manage.busy { "Adding…" } else { "Add document" }
                            }
                            if let Some(set_id) = &manage.bindable_set {
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    disabled: manage.busy || manage.held || manage.stale,
                                    onclick: {
                                        let set_id = set_id.clone();
                                        move |_| manage.handlers.bind.call(set_id.clone())
                                    },
                                    "Bind documents"
                                }
                            }
                            if manage.held {
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    disabled: manage.busy,
                                    onclick: move |_| manage.handlers.retry.call(()),
                                    "Retry submitted document action"
                                }
                            }
                        }
                        if manage.saved && !manage.held {
                            div { class: "lrn-actions",
                                p { class: "lrn-muted", role: "status", "Document saved." }
                                button {
                                    class: "lrn-btn lrn-btn-ghost",
                                    onclick: move |_| manage.handlers.retry.call(()),
                                    "Refresh documents"
                                }
                            }
                        }
                        if let Some(error) = &manage.error {
                            if manage.stale {
                                {fail_plain(error)}
                                {held_stale_block(manage.handlers.dismiss)}
                            }
                            if !manage.stale {
                                {fail_block(error, manage.handlers.retry)}
                            }
                        }
                    }
                }
            }
        }
    }
}
