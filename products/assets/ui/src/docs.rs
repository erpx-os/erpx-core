use std::sync::Arc;

use dioxus::prelude::*;

use crate::AssetsPort;

use crate::port::{doc_file_error, doc_media};

use crate::port::{ASSET_DOCS, AssetsError, DocBind, DocCreate, DocLink, DocQuery, DocReserve, DocSet, DocStatus, DocWithdraw, WORK_DOCS};

use crate::shared::{AssignPort, Row, docs_dirty, error_line, fail_block, join_bits, retry_after_reject, work_reason_error};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocFile {
    pub name: String,
    pub media: String,
    pub bytes: Arc<Vec<u8>>,
}

pub fn doc_hash(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

pub fn doc_current<'a>(sets: &'a [DocSet], version: i64) -> Option<&'a DocSet> {
    sets.iter()
        .find(|set| set.version == version && set.state == "draft")
        .or_else(|| sets.iter().find(|set| set.version == version))
}

pub fn doc_history<'a>(sets: &'a [DocSet], current: Option<&DocSet>) -> Vec<&'a DocSet> {
    let current_id = current.map(|set| set.id.as_str());
    sets.iter()
        .filter(|set| set.state == "bound" && Some(set.id.as_str()) != current_id)
        .collect()
}

pub fn doc_active(link: &DocLink) -> bool {
    !matches!(link.link_state.as_str(), "withdrawn" | "expired")
}

pub fn doc_ready(link: &DocLink) -> bool {
    doc_active(link) && link.source_state.as_deref() == Some("available")
}

pub fn doc_ready_count(set: &DocSet) -> usize {
    set.links.iter().filter(|link| doc_ready(link)).count()
}

pub fn doc_max_files(set: &DocSet) -> usize {
    (set.max_files.clamp(1, 100)) as usize
}

pub fn doc_bindable(set: &DocSet) -> bool {
    if set.state != "draft" {
        return false;
    }
    let ready = doc_ready_count(set);
    ready >= 1
        && ready as i64 >= set.required.max(0)
        && set.links.iter().filter(|link| doc_active(link)).all(doc_ready)
}

pub fn doc_link_state(link: &DocLink) -> String {
    match link.source_state.as_deref() {
        Some("available") => format!("Ready · {}", link.link_state),
        Some("scanning") | Some("quarantined") => "Scanning".to_owned(),
        Some("scan_error") => "Scan error".to_owned(),
        Some("malware_rejected") => "Rejected by scan".to_owned(),
        Some("destroyed") => "Destroyed".to_owned(),
        Some(other) => other.to_owned(),
        None => link.link_state.clone(),
    }
}

pub fn doc_link_row(link: &DocLink) -> Row {
    let size = link
        .bytes
        .map(|value| format!("{} B", value.max(0)))
        .unwrap_or_else(|| "size unknown".to_owned());
    Row {
        id: link.id.clone(),
        title: link.filename.clone(),
        sub: join_bits(&[&link.media, &size, &doc_link_state(link)]),
        amount: String::new(),
    }
}

pub fn doc_key(kind: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        Some(format!("assets-doc-{kind}-{nonce}"))
    } else {
        None
    }
}

pub fn doc_upload_blocker(
    editable: bool,
    version: i64,
    upload_ok: bool,
    set: Option<&DocSet>,
) -> Option<String> {
    if !editable {
        return Some(
            "Your role can review attached files in this workspace but cannot add new ones."
                .to_owned(),
        );
    }
    if version < 1 {
        return Some(
            "This record has no current version to attach files against. Refresh and try again."
                .to_owned(),
        );
    }
    if let Some(set) = set {
        if set.state == "bound" {
            return Some("These files are locked to the record. Refresh to review them.".to_owned());
        }
        let active_count = set.links.iter().filter(|link| doc_active(link)).count();
        if active_count >= doc_max_files(set) {
            return Some(format!(
                "This set already holds the maximum of {} files.",
                doc_max_files(set)
            ));
        }
    }
    if !upload_ok {
        return Some(
            "File uploads are not available in this workspace. You can still review attached files."
                .to_owned(),
        );
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocUp {
    pub purpose: String,
    pub set_id: Option<String>,
    pub name: String,
    pub media: String,
    pub size: i64,
    pub hash: String,
    pub caption: String,
    pub create_key: String,
    pub reserve_key: String,
}

pub fn same_doc_up(held: &DocUp, purpose: &str, file: &DocFile, caption: &str) -> bool {
    held.purpose == purpose
        && held.name == file.name
        && held.media == file.media
        && held.size == file.bytes.len() as i64
        && held.hash == doc_hash(&file.bytes)
        && held.caption == caption.trim()
}

pub fn doc_up_error(
    held: &DocUp,
    purpose: &str,
    file: &DocFile,
    caption: &str,
) -> Option<&'static str> {
    if same_doc_up(held, purpose, file, caption) {
        None
    } else {
        Some("Retry the submitted upload first, or refresh the record to start again.")
    }
}

pub fn doc_up_retry_error(
    held: &DocUp,
    purpose: &str,
    file: Option<&DocFile>,
    caption: &str,
) -> Option<&'static str> {
    match file {
        Some(file) => doc_up_error(held, purpose, file, caption),
        None => Some("Retry the submitted upload first, or refresh the record to start again."),
    }
}

pub fn same_doc_bind(held: &DocBind, set_id: &str, version: i64) -> bool {
    held.set_id == set_id && held.version == version
}

pub fn same_doc_withdraw(held: &DocWithdraw, link_id: &str, reason: &str) -> bool {
    held.link_id == link_id && held.reason == reason.trim()
}

#[allow(clippy::too_many_arguments)]
fn doc_link_actions(
    link: DocLink,
    prefix: String,
    reason_now: String,
    busy_any: bool,
    mut reason: Signal<String>,
    mut validation: Signal<Option<String>>,
    mut wd_intent: Signal<Option<DocWithdraw>>,
    mut status_link: Signal<Option<String>>,
    wd_submit: Resource<Result<Option<DocStatus>, AssetsError>>,
    status_read: Resource<Result<Option<DocStatus>, AssetsError>>,
) -> Element {
    let status_id = link.id.clone();
    let withdraw_id = link.id.clone();
    rsx! {
        div { class: "ast-form-actions",
            if matches!(link.source_state.as_deref(), Some("scanning") | Some("quarantined")) {
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    disabled: busy_any,
                    onclick: move |_| {
                        status_link.set(Some(status_id.clone()));
                        let mut r = status_read;
                        r.restart();
                    },
                    "Refresh scan status"
                }
            }
            label { class: "ast-form-label", r#for: "{prefix}-wd-{link.id}",
                "Withdraw reason"
                input {
                    id: "{prefix}-wd-{link.id}",
                    class: "ast-input",
                    value: "{reason_now}",
                    disabled: busy_any,
                    oninput: move |event| reason.set(event.value()),
                }
            }
            button {
                class: "ast-btn ast-btn-ghost",
                type: "button",
                disabled: busy_any,
                onclick: move |_| {
                    if wd_intent.read().is_some() && wd_submit.pending() {
                        return;
                    }
                    let reason_text = reason.read().clone();
                    if let Some(held) = wd_intent.read().clone() {
                        if !same_doc_withdraw(&held, &withdraw_id, &reason_text) {
                            validation.set(Some("Retry the submitted withdrawal first, or choose the file again.".to_owned()));
                            return;
                        }
                        let mut s = wd_submit;
                        s.restart();
                        return;
                    }
                    if let Some(message) = work_reason_error(&reason_text) {
                        validation.set(Some(message.to_owned()));
                        return;
                    }
                    let Some(key) = doc_key("withdraw") else {
                        validation.set(Some("This withdrawal could not be started. Refresh the record and try again.".to_owned()));
                        return;
                    };
                    wd_intent.set(Some(DocWithdraw {
                        link_id: withdraw_id.clone(),
                        reason: reason_text.trim().to_owned(),
                        key,
                    }));
                    validation.set(None);
                    let mut s = wd_submit;
                    s.restart();
                    s.clear();
                },
                "Withdraw file"
            }
        }
    }
}

#[component]
pub(crate) fn DocPanel(
    port: AssignPort,
    target_type: String,
    target_id: String,
    version: i64,
    editable: bool,
    title: String,
    work: bool,
    on_dirty: Callback<bool>,
) -> Element {
    DocDocs(port.0, target_type, target_id, version, editable, title, work, on_dirty)
}

#[allow(non_snake_case)]
fn DocDocs(
    port: Arc<dyn AssetsPort>,
    target_type: String,
    target_id: String,
    version: i64,
    editable: bool,
    title: String,
    work: bool,
    on_dirty: Callback<bool>,
) -> Element {
    let mut live_port = use_signal(|| port.clone());
    let purposes: &'static [crate::port::DocPurpose] = if work { WORK_DOCS } else { ASSET_DOCS };
    let first_purpose = purposes.first().map(|item| item.key.to_owned()).unwrap_or_default();
    let first_purpose_value = first_purpose.clone();
    let mut purpose = use_signal(|| first_purpose.clone());
    let mut caption = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let mut doc_file = use_signal(|| None::<DocFile>);
    let pick_error = use_signal(|| None::<String>);
    let pick_read = use_resource(move || {
        let picked = picked_file.read().clone();
        async move {
            match picked {
                Some(data) => {
                    let name = data.name();
                    let size = data.size() as i64;
                    match doc_media(&name, data.content_type().as_deref()) {
                        Some(media) if doc_file_error(&name, Some(media), size).is_none() => {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(DocFile {
                                    name,
                                    media: media.to_owned(),
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => Err("The selected file could not be read.".to_owned()),
                            }
                        }
                        _ => Err(doc_file_error(&name, data.content_type().as_deref(), size)
                            .unwrap_or("Select a JPEG, PNG, WebP, HEIC, HEIF, or PDF file.")
                            .to_owned()),
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        match &*pick_read.read() {
            Some(Ok(Some(file))) => {
                let mut current = doc_file;
                if current.read().as_ref() != Some(file) {
                    current.set(Some(file.clone()));
                }
                let mut failed = pick_error;
                if failed.read().is_some() {
                    failed.set(None);
                }
            }
            Some(Err(message)) => {
                let mut failed = pick_error;
                if failed.read().as_deref() != Some(message.as_str()) {
                    failed.set(Some(message.clone()));
                }
            }
            _ => {}
        }
    });
    let list_type = target_type.clone();
    let list_id = target_id.clone();
    let list = use_resource(move || {
        let p = live_port.peek().clone();
        let target_type = list_type.clone();
        let target_id = list_id.clone();
        async move {
            let purpose_now = purpose.read().clone();
            p.list_docs(&DocQuery {
                target_type,
                target_id,
                purpose: purpose_now,
            })
            .await
        }
    });
    let mut up_intent = use_signal(|| None::<DocUp>);
    let up_type = target_type.clone();
    let up_id = target_id.clone();
    let up_submit = use_resource(move || {
        let p = live_port.peek().clone();
        let target_type = up_type.clone();
        let target_id = up_id.clone();
        async move {
            let Some(held) = up_intent.read().clone() else {
                return Ok(None);
            };
            let Some(file) = doc_file.read().clone() else {
                return Ok(None);
            };
            if let Some(message) = doc_up_retry_error(
                &held,
                &purpose.read().clone(),
                Some(&file),
                &caption.read().clone(),
            ) {
                return Err(AssetsError::Invalid(message.to_owned()));
            }
            let sets = p
                .list_docs(&DocQuery {
                    target_type: target_type.clone(),
                    target_id: target_id.clone(),
                    purpose: held.purpose.clone(),
                })
                .await?
                .unwrap_or_default();
            let set_id = match doc_current(&sets, version)
                .filter(|set| set.state == "draft")
                .map(|set| set.id.clone())
            {
                Some(id) => id,
                None => {
                    p.create_doc_set(&DocCreate {
                        target_type: target_type.clone(),
                        target_id: target_id.clone(),
                        purpose: held.purpose.clone(),
                        version,
                        key: held.create_key.clone(),
                    })
                    .await?
                    .id
                }
            };
            let upload = p
                .reserve_doc(&DocReserve {
                    set_id,
                    filename: file.name.clone(),
                    media: file.media.clone(),
                    bytes: file.bytes.len() as i64,
                    caption: Some(held.caption.clone()).filter(|value| !value.is_empty()),
                    key: held.reserve_key.clone(),
                })
                .await?;
            p.upload_doc(&upload, &file.media, &file.bytes).await.map(Some)
        }
    });
    let mut bind_intent = use_signal(|| None::<DocBind>);
    let bind_submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match bind_intent.read().clone() {
                Some(request) => p.bind_docs(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut wd_intent = use_signal(|| None::<DocWithdraw>);
    let wd_submit = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match wd_intent.read().clone() {
                Some(request) => p.withdraw_doc(&request).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut status_link = use_signal(|| None::<String>);
    let status_read = use_resource(move || {
        let p = live_port.peek().clone();
        async move {
            match status_link.read().clone() {
                Some(link_id) => p.doc_status(&link_id).await.map(Some),
                None => Ok(None),
            }
        }
    });
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let mut l = list;
        l.restart();
        let mut u = up_submit;
        u.restart();
        let mut b = bind_submit;
        b.restart();
        let mut w = wd_submit;
        w.restart();
        let mut t = status_read;
        t.restart();
    }
    let mut validation = use_signal(|| None::<String>);
    let mut edit_reported = use_signal(|| None::<bool>);
    use_effect(move || {
        let dirty = docs_dirty(
            &purpose.read().clone(),
            &first_purpose_value,
            &caption.read().clone(),
            &reason.read().clone(),
            picked_file.read().is_some() || doc_file.read().is_some(),
            up_intent.read().is_some()
                || bind_intent.read().is_some()
                || wd_intent.read().is_some(),
        );
        if *edit_reported.read() != Some(dirty) {
            edit_reported.set(Some(dirty));
            on_dirty.call(dirty);
        }
    });
    let got_list = list.read();
    let list_state: Result<Option<Vec<DocSet>>, AssetsError> = match (*got_list).as_ref() {
        None => return rsx! { div { class: "ast-assign", aria_label: "{title}", h3 { class: "ast-h3", "{title}" } p { class: "ast-muted", "Loading…" } } },
        Some(Ok(sets)) => Ok(sets.clone()),
        Some(Err(error)) => Err(error.clone()),
    };
    if let Err(error) = &list_state {
        let retry_list = Callback::new(move |_: ()| {
            let mut r = list;
            r.restart();
        });
        return rsx! {
            div { class: "ast-assign", aria_label: "{title}",
                h3 { class: "ast-h3", "{title}" }
                {fail_block(error, retry_list)}
            }
        };
    }
    let Some(sets) = list_state.ok().flatten() else {
        return rsx! {};
    };
    let purpose_now = purpose.read().clone();
    let selected = purposes
        .iter()
        .find(|item| item.key == purpose_now)
        .or_else(|| purposes.first());
    let current = doc_current(&sets, version).cloned();
    let history = doc_history(&sets, current.as_ref());
    let upload_ok = port.docs_upload_ok();
    let blocker = doc_upload_blocker(editable, version, upload_ok, current.as_ref());
    let caption_now = caption.read().clone();
    let reason_now = reason.read().clone();
    let file_now = doc_file.read().clone();
    let pick_error_now = pick_error.read().clone();
    let validation_now = validation.read().clone();
    let got_up = up_submit.read();
    let (up_done, up_error) = match ((*got_up).as_ref(), up_intent.read().clone()) {
        (Some(Ok(Some(link_id))), Some(_)) => (Some(link_id.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let up_busy = up_intent.read().is_some() && up_submit.pending();
    let got_bind = bind_submit.read();
    let (bind_done, bind_error) = match ((*got_bind).as_ref(), bind_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(held))
            if done.set_id == held.set_id && done.version > held.version =>
        {
            (Some(done.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable("document bind receipt mismatch".into())),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let bind_busy = bind_intent.read().is_some() && bind_submit.pending();
    let got_wd = wd_submit.read();
    let (wd_done, wd_error) = match ((*got_wd).as_ref(), wd_intent.read().clone()) {
        (Some(Ok(Some(status))), Some(held)) if status.link_id == held.link_id => {
            (Some(status.clone()), None)
        }
        (Some(Ok(Some(_))), Some(_)) => (
            None,
            Some(AssetsError::Unavailable("document withdrawal receipt mismatch".into())),
        ),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let wd_busy = wd_intent.read().is_some() && wd_submit.pending();
    let up_unknown = up_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let bind_unknown = bind_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let wd_unknown = wd_error
        .as_ref()
        .is_some_and(|error| !retry_after_reject(error));
    let got_status = status_read.read();
    let status_now = match (*got_status).as_ref() {
        Some(Ok(Some(status))) => Some(status.clone()),
        _ => None,
    };
    let on_upload = Callback::new(move |_: ()| {
        if up_intent.read().is_some() && up_submit.pending() {
            return;
        }
        let Some(file) = doc_file.read().clone() else {
            validation.set(Some("Choose a JPEG, PNG, WebP, HEIC, HEIF, or PDF file first.".to_owned()));
            return;
        };
        let purpose_now = purpose.read().clone();
        let caption_now = caption.read().clone();
        if let Some(held) = up_intent.read().clone() {
            if let Some(message) = doc_up_error(&held, &purpose_now, &file, &caption_now) {
                validation.set(Some(message.to_owned()));
                return;
            }
            let mut s = up_submit;
            s.restart();
            return;
        }
        if let Some(message) = doc_file_error(&file.name, Some(&file.media), file.bytes.len() as i64) {
            validation.set(Some(message.to_owned()));
            return;
        }
        if caption_now.trim().chars().count() > 500 {
            validation.set(Some("Caption must be 500 characters or fewer.".to_owned()));
            return;
        }
        let (Some(create_key), Some(reserve_key)) = (doc_key("create"), doc_key("reserve")) else {
            validation.set(Some("This upload could not be started. Refresh the record and try again.".to_owned()));
            return;
        };
        up_intent.set(Some(DocUp {
            purpose: purpose_now,
            set_id: None,
            name: file.name.clone(),
            media: file.media.clone(),
            size: file.bytes.len() as i64,
            hash: doc_hash(&file.bytes),
            caption: caption_now.trim().to_owned(),
            create_key,
            reserve_key,
        }));
        validation.set(None);
        let mut s = up_submit;
        s.restart();
        s.clear();
    });
    let current_for_bind = current.clone();
    let on_bind = Callback::new(move |_: ()| {
        if bind_intent.read().is_some() && bind_submit.pending() {
            return;
        }
        let Some(set) = current_for_bind.clone() else {
            return;
        };
        if let Some(held) = bind_intent.read().clone() {
            if !same_doc_bind(&held, &set.id, version) {
                validation.set(Some(
                    "Retry the submitted binding first, or refresh the record to start again."
                        .to_owned(),
                ));
                return;
            }
            let mut s = bind_submit;
            s.restart();
            return;
        }
        let Some(key) = doc_key("bind") else {
            validation.set(Some("This binding could not be started. Refresh the record and try again.".to_owned()));
            return;
        };
        bind_intent.set(Some(DocBind {
            set_id: set.id.clone(),
            version,
            key,
        }));
        validation.set(None);
        let mut s = bind_submit;
        s.restart();
        s.clear();
    });
    let on_withdraw_retry = Callback::new(move |_: ()| {
        let mut s = wd_submit;
        s.restart();
    });
    let on_bind_retry = Callback::new(move |_: ()| {
        let mut s = bind_submit;
        s.restart();
    });
    let on_up_retry = Callback::new(move |_: ()| {
        if up_intent.read().is_some() && up_submit.pending() {
            return;
        }
        if let Some(held) = up_intent.read().clone() {
            let file = doc_file.read().clone();
            if let Some(message) = doc_up_retry_error(
                &held,
                &purpose.read().clone(),
                file.as_ref(),
                &caption.read().clone(),
            ) {
                validation.set(Some(message.to_owned()));
                return;
            }
        }
        let mut s = up_submit;
        s.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let refresh_after_done = Callback::new(move |_: ()| {
        up_intent.set(None);
        bind_intent.set(None);
        wd_intent.set(None);
        validation.set(None);
        caption.set(String::new());
        reason.set(String::new());
        let mut f = doc_file;
        f.set(None);
        let mut p = picked_file;
        p.set(None);
        let mut a = up_submit;
        a.restart();
        let mut b = bind_submit;
        b.restart();
        let mut w = wd_submit;
        w.restart();
        let mut r = list;
        r.restart();
    });
    let prefix = format!("ast-doc-{}", target_type.replace('_', "-"));
    let busy_any = up_busy || bind_busy || wd_busy;
    rsx! {
        div { class: "ast-assign", aria_label: "{title}",
            h3 { class: "ast-h3", "{title}" }
            label { class: "ast-form-label", r#for: "{prefix}-purpose",
                "Document purpose"
                select {
                    id: "{prefix}-purpose",
                    class: "ast-input",
                    value: "{purpose_now}",
                    disabled: busy_any,
                    onchange: move |event| {
                        purpose.set(event.value());
                        let mut i = up_intent;
                        i.set(None);
                        let mut b = bind_intent;
                        b.set(None);
                        let mut w = wd_intent;
                        w.set(None);
                        validation.set(None);
                    },
                    for item in purposes.iter() {
                        option { key: "{item.key}", value: "{item.key}", "{item.label}" }
                    }
                }
            }
            if let Some(item) = selected {
                p { class: "ast-muted", "{item.desc}" }
            }
            if let Some(set) = &current {
                p { class: "ast-muted",
                    if set.state == "bound" {
                        "Attached files are locked to this record."
                    } else {
                        "{doc_ready_count(set)} of {doc_max_files(set)} files ready"
                        if set.required > 0 { " · {set.required} required" }
                    }
                }
                div { class: "ast-rows",
                    for link in set.links.clone() {
                        div { key: "doc-link-{link.id}", class: "ast-row",
                            span {
                                span { class: "ast-row-title", "{link.filename}" }
                                span { class: "ast-row-sub", "{doc_link_row(&link).sub}" }
                                if let Some(text) = &link.caption {
                                    span { class: "ast-row-sub", "{text}" }
                                }
                                if let Some(status) = &status_now {
                                    if status.link_id == link.id {
                                        if let Some(scan_error) = &status.scan_error {
                                            span { class: "ast-row-sub", "Scan: {scan_error}" }
                                        }
                                    }
                                }
                            }
                            if doc_ready(&link) {
                                if let Some(url) = port.doc_content_url(&link.id) {
                                    a { class: "ast-row-amount", href: "{url}", "Open file" }
                                }
                            }
                        }
                        if editable && set.state == "draft" && doc_active(&link) {
                            {doc_link_actions(link, prefix.clone(), reason_now.clone(), busy_any || wd_unknown, reason, validation, wd_intent, status_link, wd_submit, status_read)}
                        }
                    }
                }
                if set.links.iter().filter(|link| doc_active(link)).count() == 0 {
                    p { class: "ast-muted", "No files attached for this purpose yet." }
                }
            } else {
                p { class: "ast-muted", "No files attached for this purpose yet." }
            }
            if !history.is_empty() {
                h4 { class: "ast-h3", "Earlier attached files" }
                div { class: "ast-rows",
                    for past in history.clone() {
                        for link in past.links.clone() {
                            div { key: "doc-hist-{link.id}", class: "ast-row",
                                span {
                                    span { class: "ast-row-title", "{link.filename}" }
                                    span { class: "ast-row-sub", "{doc_link_row(&link).sub}" }
                                }
                                if doc_ready(&link) {
                                    if let Some(url) = port.doc_content_url(&link.id) {
                                        a { class: "ast-row-amount", href: "{url}", "Open file" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(message) = &blocker {
                p { class: "ast-muted", role: "status", "{message}" }
            } else {
                label { class: "ast-form-label", r#for: "{prefix}-file",
                    "Photo or document (up to 10 MB)"
                    input {
                        id: "{prefix}-file",
                        class: "ast-input",
                        r#type: "file",
                        accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                        disabled: busy_any,
                        onchange: move |event| {
                            if let Some(data) = event.files().into_iter().next() {
                                picked_file.set(Some(data));
                            }
                        },
                    }
                }
                if let Some(file) = &file_now {
                    p { class: "ast-muted", "{file.name} · {file.bytes.len()} bytes" }
                }
                if let Some(message) = &pick_error_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                label { class: "ast-form-label", r#for: "{prefix}-caption",
                    "Caption for the next file (optional)"
                    input {
                        id: "{prefix}-caption",
                        class: "ast-input",
                        maxlength: "500",
                        value: "{caption_now}",
                        disabled: busy_any,
                        oninput: move |event| caption.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "ast-error", role: "alert", "{message}" }
                }
                if up_done.is_some() {
                    p { class: "ast-muted", role: "status", "File uploaded and waiting for its scan. Refresh the files, then bind them to this record when they are ready." }
                    button {
                        class: "ast-btn ast-btn-ghost",
                        type: "button",
                        onclick: move |_| refresh_after_done.call(()),
                        "Refresh files"
                    }
                } else if let Some(error) = &up_error {
                    div { class: "ast-load-error",
                        p { class: "ast-error", role: "alert", "{error_line(error)}" }
                        div { class: "ast-form-actions",
                            if !up_unknown {
                                button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_up_retry.call(()), "Try again" }
                            }
                            button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                        }
                    }
                } else {
                    button {
                        class: "ast-btn",
                        type: "button",
                        disabled: busy_any || file_now.is_none(),
                        onclick: move |_| on_upload.call(()),
                        if up_busy { "Uploading…" } else { "Upload file" }
                    }
                }
            }
            if editable && version >= 1 {
                if let Some(set) = &current {
                    if set.state == "draft" {
                        if let Some(done) = &bind_done {
                            p { class: "ast-muted", role: "status", "Files attached. This record is now version {done.version}." }
                            button {
                                class: "ast-btn ast-btn-ghost",
                                type: "button",
                                onclick: move |_| refresh_after_done.call(()),
                                "Refresh files"
                            }
                        } else if let Some(error) = &bind_error {
                            div { class: "ast-load-error",
                                p { class: "ast-error", role: "alert", "{error_line(error)}" }
                                div { class: "ast-form-actions",
                                    if !bind_unknown {
                                        button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_bind_retry.call(()), "Try again" }
                                    }
                                    button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                                }
                            }
                        } else if doc_bindable(set) {
                            button {
                                class: "ast-btn",
                                type: "button",
                                disabled: busy_any,
                                onclick: move |_| on_bind.call(()),
                                if bind_busy { "Attaching…" } else { "Attach files to record" }
                            }
                        } else {
                            p { class: "ast-muted", "Files can be attached once every uploaded file has finished scanning." }
                        }
                    }
                }
            }
            if wd_done.is_some() {
                p { class: "ast-muted", role: "status", "File withdrawal recorded." }
                button {
                    class: "ast-btn ast-btn-ghost",
                    type: "button",
                    onclick: move |_| refresh_after_done.call(()),
                    "Refresh files"
                }
            } else if let Some(error) = &wd_error {
                div { class: "ast-load-error",
                    p { class: "ast-error", role: "alert", "{error_line(error)}" }
                    div { class: "ast-form-actions",
                        if !wd_unknown {
                            button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| on_withdraw_retry.call(()), "Try again" }
                        }
                        button { class: "ast-btn ast-btn-ghost", type: "button", onclick: move |_| refresh_after_done.call(()), "Refresh files" }
                    }
                }
            }
            button {
                class: "ast-btn ast-btn-ghost",
                type: "button",
                disabled: busy_any,
                onclick: move |_| retry_list.call(()),
                "Refresh files"
            }
        }
    }
}
