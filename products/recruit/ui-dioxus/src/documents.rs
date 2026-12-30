use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{ApplicationDetail, ApplicationDocumentContext, Candidate, DocumentLink, DocumentPage, Offer, RecruitError, RecruitPort, UploadFile, upload_file_ok, upload_media_type};
use crate::shared::{RecPort, View, conflict_blocked, document_held, error_line, fail_block, flight_stamp, held_uncertain, held_without_error, hide_pending, join_bits, mint_proposal_key, scope_key, size_text, stamp_guard, view};

pub const CANDIDATE_DOCUMENT_LABELS: [(&str, &str); 4] = [
    ("cv", "CV / résumé"),
    ("portfolio", "Portfolio"),
    ("work_sample", "Work sample"),
    ("background_document", "Background document"),
];

pub fn candidate_document_label(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_LABELS
        .iter()
        .find(|(key, _)| *key == purpose)
        .map(|(_, label)| *label)
        .unwrap_or("Document")
}

const MAX_DOCUMENT_VERSION: i64 = 9_007_199_254_740_991;

fn documents_readable(ctx: &ApplicationDocumentContext) -> bool {
    match ctx.can_read_documents {
        Some(readable) => readable,
        None => ctx.can_manage_documents == Some(true),
    }
}

pub fn can_read_candidate_documents(ctx: &ApplicationDocumentContext) -> bool {
    documents_readable(ctx)
        && ctx
            .candidate_id
            .as_deref()
            .is_some_and(|id| !id.trim().is_empty())
        && ctx
            .candidate_version
            .is_some_and(|version| (1..=MAX_DOCUMENT_VERSION).contains(&version))
}

pub fn can_manage_candidate_documents(ctx: &ApplicationDocumentContext) -> bool {
    can_read_candidate_documents(ctx)
        && ctx.can_manage_documents == Some(true)
        && ctx.candidate_settle_existing != Some(false)
}

pub fn can_read_offer_documents(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> bool {
    documents_readable(ctx)
        && detail
            .offer
            .as_ref()
            .is_some_and(|offer| (1..=MAX_DOCUMENT_VERSION).contains(&offer.version))
}

pub const CANDIDATE_DOCUMENT_DESCRIPTIONS: [(&str, &str, &str); 4] = [
    (
        "cv",
        "Attach the candidate-provided CV for this retained candidate record.",
        "",
    ),
    (
        "portfolio",
        "Attach candidate portfolio material relevant to this application.",
        "",
    ),
    (
        "work_sample",
        "Attach a candidate-provided work sample with recorded consent.",
        "",
    ),
    (
        "background_document",
        "Attach authorized background or eligibility documents.",
        "Restricted to the assigned Talent owner and dedicated Talent document managers.",
    ),
];

pub const OFFER_DOCUMENT_DESCRIPTION: &str =
    "Attach the reviewed or signed offer revision. Candidate acceptance text remains separate workflow evidence.";

pub fn candidate_document_description(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_DESCRIPTIONS
        .iter()
        .find(|(key, _, _)| *key == purpose)
        .map(|(_, description, _)| *description)
        .unwrap_or("")
}

pub fn candidate_document_visibility(purpose: &str) -> &'static str {
    CANDIDATE_DOCUMENT_DESCRIPTIONS
        .iter()
        .find(|(key, _, _)| *key == purpose)
        .map(|(_, _, visibility)| *visibility)
        .unwrap_or("")
}

pub fn can_manage_offer_documents(
    ctx: &ApplicationDocumentContext,
    detail: &ApplicationDetail,
) -> bool {
    can_read_offer_documents(ctx, detail)
        && ctx.offer_documents_editable == Some(true)
        && ctx.offer_settle_existing != Some(false)
}

fn document_line(link: &DocumentLink) -> String {
    let state = if link.ready() {
        "Ready".to_owned()
    } else {
        link.link_state.clone()
    };
    join_bits(&[
        &link.filename,
        &link.media_type,
        &size_text(link.bytes),
        &state,
    ])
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

pub fn document_add_key() -> Option<String> {
    mint_proposal_key("rec-document-add-")
}

pub fn document_bind_key() -> Option<String> {
    mint_proposal_key("rec-document-bind-")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentAddDraft {
    pub target_id: String,
    pub purpose: String,
    pub expected_version: i64,
    pub file: UploadFile,
    pub key: String,
}

pub fn plan_document_add(
    current: &Option<DocumentAddDraft>,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
    file: &UploadFile,
) -> Option<DocumentAddDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 200
        || purpose.trim().is_empty()
        || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
        || !upload_file_ok(file)
    {
        return None;
    }
    let key = match current {
        Some(held)
            if held.target_id == target_id
                && held.purpose == purpose
                && held.expected_version == expected_version
                && held.file == *file =>
        {
            held.key.clone()
        }
        _ => document_add_key()?,
    };
    Some(DocumentAddDraft {
        target_id: target_id.to_owned(),
        purpose: purpose.to_owned(),
        expected_version,
        file: file.clone(),
        key,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentBindDraft {
    pub set_id: String,
    pub target_id: String,
    pub purpose: String,
    pub expected_version: i64,
    pub key: String,
}

pub fn plan_document_bind(
    current: &Option<DocumentBindDraft>,
    page: &DocumentPage,
    target_id: &str,
    purpose: &str,
    expected_version: i64,
) -> Option<DocumentBindDraft> {
    let target_id = target_id.trim();
    if target_id.is_empty()
        || target_id.chars().count() > 200
        || purpose.trim().is_empty()
        || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
    {
        return None;
    }
    let set_id = can_bind_document_set(page)?;
    let key = match current {
        Some(held)
            if held.set_id == set_id
                && held.target_id == target_id
                && held.purpose == purpose
                && held.expected_version == expected_version =>
        {
            held.key.clone()
        }
        _ => document_bind_key()?,
    };
    Some(DocumentBindDraft {
        set_id,
        target_id: target_id.to_owned(),
        purpose: purpose.to_owned(),
        expected_version,
        key,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Candidate,
    Offer,
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn DocumentSection(
    port: Arc<dyn RecruitPort>,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    let scope = format!("{}\u{1f}{kind:?}\u{1f}{target_id}", scope_key("", &port));
    rsx! {
        DocumentSectionBodyView { key: "{scope}", port: RecPort(port), kind: kind, target_id: target_id, expected_version: expected_version, editable: editable, visible: visible }
    }
}

#[component]
fn DocumentSectionBodyView(
    port: RecPort,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    document_section_body(port.0, kind, target_id, expected_version, editable, visible)
}

#[allow(non_snake_case)]
fn document_section_body(
    port: Arc<dyn RecruitPort>,
    kind: DocumentKind,
    target_id: String,
    expected_version: i64,
    editable: bool,
    visible: bool,
) -> Element {
    let is_candidate = kind == DocumentKind::Candidate;
    let title = if is_candidate {
        "Candidate documents"
    } else {
        "Offer documents"
    };
    let input_id = if is_candidate {
        "rec-candidate-documents-file"
    } else {
        "rec-offer-documents-file"
    };
    let mut purpose_pick = use_signal(|| "cv".to_owned());
    let purpose_now = if is_candidate {
        let picked = purpose_pick.read().clone();
        if CANDIDATE_DOCUMENT_LABELS
            .iter()
            .any(|(key, _)| *key == picked.as_str())
        {
            picked
        } else {
            "cv".to_owned()
        }
    } else {
        crate::port::OFFER_DOCUMENT_PURPOSE.to_owned()
    };
    let want_target = target_id.clone();
    let list_port = port.clone();
    let docs = use_resource(move || {
        let p = list_port.clone();
        let target = want_target.clone();
        async move {
            let stamp = flight_stamp(&p);
            let purpose = if is_candidate {
                let picked = purpose_pick.read().clone();
                if CANDIDATE_DOCUMENT_LABELS
                    .iter()
                    .any(|(key, _)| *key == picked.as_str())
                {
                    picked
                } else {
                    "cv".to_owned()
                }
            } else {
                crate::port::OFFER_DOCUMENT_PURPOSE.to_owned()
            };
            if !visible
                || target.trim().is_empty()
                || !(1..=MAX_DOCUMENT_VERSION).contains(&expected_version)
            {
                return Ok(None);
            }
            let outcome = if is_candidate {
                p.list_candidate_documents(target.trim(), &purpose, expected_version)
                    .await
            } else {
                p.list_offer_documents(target.trim(), expected_version)
                    .await
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome.map(Some))
        }
    });
    let mut doc_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_add_draft = use_signal(|| None::<DocumentAddDraft>);
    let mut doc_bind_draft = use_signal(|| None::<DocumentBindDraft>);
    let available_port = port.clone();
    let doc_available = use_resource(move || {
        let p = available_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let outcome = if editable {
                p.document_upload_available().await
            } else {
                Ok(false)
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let doc_pick_read = use_resource(move || {
        let picked = doc_picked;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => match UploadFile::new(name, media_type, bytes.to_vec())
                                {
                                    Some(file) => Ok(Some(file)),
                                    None => Err(
                                        "Select a PDF or image between 1 byte and 10 MB."
                                            .to_owned(),
                                    ),
                                },
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err("Select a PDF or image between 1 byte and 10 MB.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        }
    });
    let add_port = port.clone();
    let doc_add = use_resource(move || {
        let p = add_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = doc_add_draft.read().clone();
            let outcome = match current {
                Some(want) => {
                    let page = if is_candidate {
                        p.add_candidate_document(
                            &want.file,
                            &want.target_id,
                            &want.purpose,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    } else {
                        p.add_offer_document(
                            &want.file,
                            &want.target_id,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    };
                    page.map(Some)
                }
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let bind_port = port.clone();
    let doc_bind = use_resource(move || {
        let p = bind_port.clone();
        async move {
            let stamp = flight_stamp(&p);
            let current = doc_bind_draft.read().clone();
            let outcome = match current {
                Some(want) => {
                    let page = if is_candidate {
                        p.bind_candidate_documents(
                            &want.set_id,
                            &want.target_id,
                            &want.purpose,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    } else {
                        p.bind_offer_documents(
                            &want.set_id,
                            &want.target_id,
                            want.expected_version,
                            &want.key,
                        )
                        .await
                    };
                    page.map(Some)
                }
                None => Ok(None),
            };
            stamp_guard(&stamp, &flight_stamp(&p), outcome)
        }
    });
    let docs_pending = *docs.state().read() == UseResourceState::Pending;
    let got_docs = docs.read();
    let docs_page = hide_pending(
        docs_pending,
        match view((*got_docs).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let docs_error = hide_pending(
        docs_pending,
        match view((*got_docs).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let docs_waiting = visible && (docs_pending || (*got_docs).is_none()) && docs_page.is_none();
    let retry_docs = Callback::new(move |_: ()| {
        let mut d = docs;
        d.restart();
    });
    let got_available = doc_available.read();
    let upload_ok = matches!(view((*got_available).as_ref()), View::Ready(true));
    let ready_file = match &*doc_pick_read.read() {
        Some(Ok(Some(file))) => Some(file.clone()),
        _ => None,
    };
    let pick_error = match &*doc_pick_read.read() {
        Some(Err(message)) => Some(message.clone()),
        _ => None,
    };
    let add_pending = *doc_add.state().read() == UseResourceState::Pending;
    let got_add = doc_add.read();
    let add_saved = hide_pending(
        add_pending,
        match view((*got_add).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let add_error = hide_pending(
        add_pending,
        match view((*got_add).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let bind_pending = *doc_bind.state().read() == UseResourceState::Pending;
    let got_bind = doc_bind.read();
    let bind_saved = hide_pending(
        bind_pending,
        match view((*got_bind).as_ref()) {
            View::Ready(Some(page)) => Some(page.clone()),
            _ => None,
        },
    );
    let bind_error = hide_pending(
        bind_pending,
        match view((*got_bind).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        },
    );
    let effective_page = bind_saved
        .clone()
        .or_else(|| add_saved.clone())
        .or_else(|| docs_page.clone());
    let write_error = bind_error.clone().or_else(|| add_error.clone());
    let held = document_held(
        doc_add_draft.read().is_some(),
        add_error.as_ref(),
        doc_bind_draft.read().is_some(),
        bind_error.as_ref(),
    );
    let busy = (doc_add_draft.read().is_some() && add_pending)
        || (doc_bind_draft.read().is_some() && bind_pending);
    let bindable_set = effective_page.as_ref().and_then(can_bind_document_set);
    let retry_add_error = add_error.clone();
    let retry_bind_error = bind_error.clone();
    let retry_write = Callback::new(move |_: ()| {
        if held_uncertain(doc_bind_draft.read().is_some(), retry_bind_error.as_ref()) {
            let mut r = doc_bind;
            r.restart();
            return;
        }
        if held_uncertain(doc_add_draft.read().is_some(), retry_add_error.as_ref()) {
            let mut r = doc_add;
            r.restart();
            return;
        }
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        let mut a = doc_add;
        a.restart();
        let mut b = doc_bind;
        b.restart();
        let mut d = docs;
        d.restart();
    });
    let refresh_docs = Callback::new(move |_: ()| {
        doc_add_draft.set(None);
        doc_bind_draft.set(None);
        doc_picked.set(None);
        let mut a = doc_add;
        a.restart();
        let mut b = doc_bind;
        b.restart();
        let mut p = doc_pick_read;
        p.restart();
        let mut d = docs;
        d.restart();
    });
    let submit_add = {
        let target_for_submit = target_id.clone();
        let purpose_for_submit = purpose_now.clone();
        let file_for_submit = ready_file.clone();
        let error_for_submit = add_error.clone();
        let bind_error_for_submit = bind_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(doc_add_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_submit.as_ref()) {
                return;
            }
            if held_without_error(doc_add_draft.read().is_some(), error_for_submit.as_ref()) {
                return;
            }
            if held_uncertain(
                doc_bind_draft.read().is_some(),
                bind_error_for_submit.as_ref(),
            ) {
                return;
            }
            let Some(file) = file_for_submit.clone() else {
                return;
            };
            let Some(planned) = plan_document_add(
                &doc_add_draft.read().clone(),
                &target_for_submit,
                &purpose_for_submit,
                expected_version,
                &file,
            ) else {
                return;
            };
            doc_add_draft.set(Some(planned));
        })
    };
    let submit_bind = {
        let target_for_bind = target_id.clone();
        let purpose_for_bind = purpose_now.clone();
        let page_for_bind = effective_page.clone();
        let error_for_bind = bind_error.clone();
        let add_error_for_bind = add_error.clone();
        Callback::new(move |_: ()| {
            if held_uncertain(doc_bind_draft.read().is_some(), error_for_bind.as_ref()) {
                return;
            }
            if conflict_blocked(error_for_bind.as_ref()) {
                return;
            }
            if held_without_error(doc_bind_draft.read().is_some(), error_for_bind.as_ref()) {
                return;
            }
            if held_uncertain(doc_add_draft.read().is_some(), add_error_for_bind.as_ref()) {
                return;
            }
            let Some(page) = page_for_bind.clone() else {
                return;
            };
            let Some(planned) = plan_document_bind(
                &doc_bind_draft.read().clone(),
                &page,
                &target_for_bind,
                &purpose_for_bind,
                expected_version,
            ) else {
                return;
            };
            doc_bind_draft.set(Some(planned));
        })
    };
    if !visible {
        return rsx! {};
    }
    let links: Vec<DocumentLink> = effective_page
        .as_ref()
        .map(|page| {
            page.items
                .iter()
                .flat_map(|set| set.links.iter().cloned())
                .collect()
        })
        .unwrap_or_default();
    let write_failed = matches!(write_error, Some(RecruitError::Conflict(_)));
    rsx! {
        div { class: "rec-actions",
            h3 { class: "rec-h3", "{title}" }
            if is_candidate {
                div { class: "rec-stages", role: "group", aria_label: "Candidate document type",
                    for (key, label) in CANDIDATE_DOCUMENT_LABELS {
                        button {
                            key: "{key}",
                            class: if key == purpose_now.as_str() { "rec-stage rec-stage-active" } else { "rec-stage" },
                            aria_pressed: if key == purpose_now.as_str() { "true" } else { "false" },
                            disabled: busy || held,
                            onclick: move |_| purpose_pick.set(key.to_owned()),
                            span { class: "rec-stage-label", "{label}" }
                        }
                    }
                }
            }
            if is_candidate {
                p { class: "rec-muted", "{candidate_document_description(&purpose_now)}" }
                if !candidate_document_visibility(&purpose_now).is_empty() {
                    p { class: "rec-muted", "{candidate_document_visibility(&purpose_now)}" }
                }
            } else {
                p { class: "rec-muted", "{OFFER_DOCUMENT_DESCRIPTION}" }
            }
            if docs_waiting {
                p { class: "rec-muted", "Loading documents…" }
            }
            if let Some(error) = &docs_error {
                {fail_block(error, retry_docs)}
            }
            if effective_page.is_some() {
                if links.is_empty() {
                    p { class: "rec-muted", "No documents yet." }
                }
                div { class: "rec-rows",
                    for link in links.clone() {
                        div { key: "{link.id}", class: "rec-row rec-row-static",
                            span {
                                span { class: "rec-row-title", "{document_line(&link)}" }
                            }
                            span { class: "rec-row-amount",
                                if document_preview_ok(&link) {
                                    if let Some(href) = port.document_href(&link.id, true) {
                                        a {
                                            class: "rec-btn rec-btn-ghost",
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
                                            class: "rec-btn rec-btn-ghost",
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
            if editable {
                if !upload_ok {
                    p { class: "rec-muted", "Adding documents is not available in this workspace." }
                }
                if upload_ok {
                    div { class: "rec-filter",
                        label { class: "rec-label", r#for: "{input_id}", "Document (PDF or image, up to 10 MB)" }
                        input {
                            id: "{input_id}",
                            class: "rec-input",
                            r#type: "file",
                            accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                            disabled: busy || held,
                            onchange: move |event| {
                                if let Some(data) = event.files().into_iter().next() {
                                    doc_picked.set(Some(data));
                                    let mut r = doc_pick_read;
                                    r.restart();
                                }
                            },
                        }
                    }
                    if let Some(file) = &ready_file {
                        p { class: "rec-muted", "{file.name} · {file.bytes.len()} bytes" }
                    }
                    if let Some(message) = &pick_error {
                        p { class: "rec-error", role: "alert", "{message}" }
                    }
                    div { class: "rec-change-actions",
                        button {
                            class: "rec-btn",
                            disabled: busy || held || ready_file.is_none(),
                            onclick: move |_| submit_add.call(()),
                            if busy { "Adding…" } else { "Add document" }
                        }
                        if bindable_set.is_some() {
                            button {
                                class: "rec-btn rec-btn-ghost",
                                disabled: busy || held,
                                onclick: move |_| submit_bind.call(()),
                                "Bind documents"
                            }
                        }
                        if held {
                            button {
                                class: "rec-btn rec-btn-ghost",
                                disabled: busy,
                                onclick: move |_| retry_write.call(()),
                                "Retry submitted document action"
                            }
                        }
                    }
                }
                if (add_saved.is_some() || bind_saved.is_some()) && !held && !write_failed {
                    div { class: "rec-change-actions",
                        p { class: "rec-muted", role: "status", "Document saved." }
                        button {
                            class: "rec-btn rec-btn-ghost",
                            onclick: move |_| refresh_docs.call(()),
                            "Refresh documents"
                        }
                    }
                }
                if let Some(error) = &write_error {
                    if matches!(error, RecruitError::Conflict(_)) {
                        div { class: "rec-load-error",
                            p { class: "rec-error", role: "alert", "{error_line(error)}" }
                            button {
                                class: "rec-btn rec-btn-ghost",
                                onclick: move |_| refresh_docs.call(()),
                                "Refresh documents"
                            }
                        }
                    } else {
                        {fail_block(error, retry_write)}
                    }
                }
            }
        }
    }
}
