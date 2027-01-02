use dioxus::prelude::*;
use std::sync::Arc;
use crate::port::{Job, ServiceError, ServicePort, UploadFile, VisitFilesPage, VisitLink, VisitPurpose, VisitSet, visit_file_ok, visit_media_type};
use crate::shared::{Row, SvcPort, View, error_line, fail_block, job_reload, join_bits, retryable, selection_current, view};
use crate::issue::{intent_key};

pub fn visit_purpose_of(wire: &str) -> Option<VisitPurpose> {
    VisitPurpose::ALL
        .into_iter()
        .find(|purpose| purpose.wire() == wire)
}

pub fn visit_size_text(bytes: Option<i64>) -> String {
    match bytes {
        Some(value) if value >= 1024 * 1024 => {
            if value < 10 * 1024 * 1024 {
                format!("{:.1} MB", value as f64 / 1048576.0)
            } else {
                format!("{} MB", (value as f64 / 1048576.0).round() as i64)
            }
        }
        Some(value) if value >= 1024 => format!("{} KB", (value + 1023) / 1024),
        Some(value) if value >= 0 => format!("{value} B"),
        _ => "—".to_owned(),
    }
}

pub fn visit_link_state_text(link: &VisitLink) -> String {
    if link.link_state == "bound" {
        "Bound".to_owned()
    } else if link.ready() {
        "Available".to_owned()
    } else if let Some(state) = &link.source_state {
        state.clone()
    } else {
        link.link_state.clone()
    }
}

pub fn visit_link_row(link: &VisitLink) -> Row {
    Row {
        id: link.id.clone(),
        title: link.filename.trim().to_owned(),
        sub: join_bits(&[
            &link.media_type,
            &visit_size_text(link.bytes),
            &visit_link_state_text(link),
        ]),
        tag: link.link_state.clone(),
    }
}

pub fn visit_file_download_ok(link: &VisitLink) -> bool {
    link.ready()
        && !link.id.trim().is_empty()
        && link.source_id.as_deref().is_some_and(|id| !id.trim().is_empty())
        && link.bytes.is_some_and(|size| (1..=crate::port::VISIT_UPLOAD_MAX_BYTES).contains(&size))
}

pub fn visit_current_set(page: &VisitFilesPage, expected_version: i64) -> Option<VisitSet> {
    page.items
        .iter()
        .find(|set| set.state == "draft" && set.expected_target_version == expected_version)
        .or_else(|| {
            page.items
                .iter()
                .find(|set| set.expected_target_version == expected_version)
        })
        .cloned()
}

pub fn visit_history_sets(page: &VisitFilesPage, expected_version: i64) -> Vec<VisitSet> {
    let current_id = visit_current_set(page, expected_version).map(|set| set.id);
    page.items
        .iter()
        .filter(|set| set.state == "bound" && Some(&set.id) != current_id.as_ref())
        .cloned()
        .collect()
}

pub fn visit_add_open(can_edit: bool, status: &str) -> bool {
    can_edit && !matches!(status, "billed" | "cancelled")
}

pub fn visit_caption_ok(text: &str) -> bool {
    text.trim().chars().count() <= 1000
}

pub fn visit_withdraw_ok(reason: &str) -> bool {
    (3..=3000).contains(&reason.trim().chars().count())
}

pub fn visit_bind_open(page: &VisitFilesPage, expected_version: i64) -> bool {
    visit_current_set(page, expected_version)
        .is_some_and(|set| set.expected_target_version == expected_version && set.bindable())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitAddDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub file: UploadFile,
    pub caption: Option<String>,
    pub key: String,
}

pub fn visit_add_replay_held(
    held: Option<&VisitAddDraft>,
    job_id: &str,
    purpose: VisitPurpose,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.job_id == job_id && draft.purpose == purpose)
        && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitBindDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub set_id: String,
    pub key: String,
}

pub fn visit_bind_replay_held(
    held: Option<&VisitBindDraft>,
    set_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.set_id == set_id) && error.is_some_and(retryable)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VisitWithdrawDraft {
    pub job_id: String,
    pub purpose: VisitPurpose,
    pub expected_version: i64,
    pub link_id: String,
    pub reason: String,
    pub key: String,
}

pub fn visit_withdraw_replay_held(
    held: Option<&VisitWithdrawDraft>,
    link_id: &str,
    error: Option<&ServiceError>,
) -> bool {
    held.is_some_and(|draft| draft.link_id == link_id) && error.is_some_and(retryable)
}

pub fn visit_purpose_change_locked(
    locked_add: bool,
    locked_bind: bool,
    locked_withdraw: bool,
    saving_add: bool,
    saving_bind: bool,
    saving_withdraw: bool,
) -> bool {
    locked_add || locked_bind || locked_withdraw || saving_add || saving_bind || saving_withdraw
}

#[component]
fn VisitDownloadButton(port: SvcPort, link: VisitLink, href: String) -> Element {
    let mut pending = use_signal(|| false);
    let mut failed = use_signal(|| false);
    let name = link.filename.clone();
    rsx! {
        button {
            class: "svc-btn svc-btn-ghost",
            disabled: pending(),
            aria_label: "Download {name}",
            onclick: move |_| {
                if pending() {
                    return;
                }
                let port = port.0.clone();
                let link = link.clone();
                let href = href.clone();
                pending.set(true);
                failed.set(false);
                spawn(async move {
                    failed.set(!port.download_visit_file(&link, &href).await);
                    pending.set(false);
                });
            },
            if pending() { "Downloading…" } else { "Download" }
        }
        if failed() {
            span { class: "svc-error", role: "alert", "Download unavailable. Refresh the visit and try again." }
        }
    }
}

#[allow(non_snake_case)]
pub fn VisitFilesPanel(
    port: Arc<dyn ServicePort>,
    job: Job,
    can_edit: bool,
    refresh: Callback<()>,
) -> Element {
    let job_id = job.id.clone();
    let job_version = job.version;
    let mut purpose = use_signal(|| VisitPurpose::SitePhoto);
    let mut picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut caption_text = use_signal(String::new);
    let mut withdraw_reason = use_signal(String::new);
    let mut withdraw_link = use_signal(|| None::<String>);
    let mut add_draft = use_signal(|| None::<VisitAddDraft>);
    let mut bind_draft = use_signal(|| None::<VisitBindDraft>);
    let mut withdraw_draft = use_signal(|| None::<VisitWithdrawDraft>);
    let mut key_error = use_signal(|| None::<String>);
    let files_port = port.clone();
    let files_job = job_id.clone();
    let files = use_resource(move || {
        let p = files_port.clone();
        let want = files_job.clone();
        async move {
            loop {
                let started = *purpose.read();
                let result = p.list_visit_files(&want, started, job_version).await;
                if selection_current(&started, &*purpose.read()) {
                    return result;
                }
            }
        }
    });
    let avail_port = port.clone();
    let upload_ok = use_resource(move || {
        let p = avail_port.clone();
        async move { p.visit_files_upload_available().await }
    });
    let pick_picked = picked;
    let pick_read = use_resource(move || {
        let chosen = pick_picked;
        async move {
            match chosen.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    let invalid = "Select a file between 1 byte and 10 MB.";
                        match visit_media_type(&name, data.content_type().as_deref()) {
                            Some(media_type) if (1..=10_485_760u64).contains(&size) => {
                                match data.read_bytes().await {
                                    Ok(bytes) => {
                                        match UploadFile::new(name, media_type, bytes.to_vec()) {
                                            Some(file) => Ok(Some(file)),
                                            None => Err(invalid.to_owned()),
                                        }
                                    }
                                    Err(_) => Err("The selected file could not be read.".to_owned()),
                                }
                            }
                            _ => Err(invalid.to_owned()),
                        }
                }
                None => Ok(None),
            }
        }
    });
    let add_port = port.clone();
    let add_write = use_resource(move || {
        let p = add_port.clone();
        async move {
            let current = add_draft.read().clone();
            match current {
                Some(want) => {
                    p.add_visit_file(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.file,
                        want.caption.as_deref(),
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let bind_port = port.clone();
    let bind_write = use_resource(move || {
        let p = bind_port.clone();
        async move {
            let current = bind_draft.read().clone();
            match current {
                Some(want) => {
                    p.bind_visit_files(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.set_id,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let withdraw_port = port.clone();
    let withdraw_write = use_resource(move || {
        let p = withdraw_port.clone();
        async move {
            let current = withdraw_draft.read().clone();
            match current {
                Some(want) => {
                    p.withdraw_visit_file(
                        &want.job_id,
                        want.purpose,
                        want.expected_version,
                        &want.link_id,
                        &want.reason,
                        &want.key,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let purpose_now = *purpose.read();
    let editable = visit_add_open(can_edit, &job.status);
    let got_files = files.read();
    let list_page = match view((*got_files).as_ref()) {
        View::Ready(page) => Some(page.clone()),
        _ => None,
    };
    let hidden = list_page.as_ref().is_some_and(|page| !page.available);
    let waiting_files = (*got_files).is_none();
    let list_error = match view((*got_files).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saved_page = |value: Option<&Result<Option<VisitFilesPage>, ServiceError>>| match value {
        Some(Ok(Some(page))) => Some(page.clone()),
        _ => None,
    };
    let got_add = add_write.read();
    let got_bind = bind_write.read();
    let got_withdraw = withdraw_write.read();
    let saved_add = saved_page((*got_add).as_ref());
    let saved_bind = saved_page((*got_bind).as_ref());
    let saved_withdraw = saved_page((*got_withdraw).as_ref());
    let add_error = match view((*got_add).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let bind_error = match view((*got_bind).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let withdraw_error = match view((*got_withdraw).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let shown_page = saved_bind
        .clone()
        .or_else(|| saved_withdraw.clone())
        .or_else(|| saved_add.clone())
        .or_else(|| list_page.clone());
    let current_set = shown_page
        .as_ref()
        .and_then(|page| visit_current_set(page, job_version));
    let history_sets = shown_page
        .as_ref()
        .map(|page| visit_history_sets(page, job_version))
        .unwrap_or_default();
    let bindable_now = shown_page
        .as_ref()
        .is_some_and(|page| visit_bind_open(page, job_version));
    let current_ready = current_set
        .as_ref()
        .map(|set| set.links.iter().filter(|link| link.ready()).count())
        .unwrap_or(0);
    let current_required_suffix = if current_set
        .as_ref()
        .map(|set| set.required_count)
        == Some(1)
    {
        ""
    } else {
        "s"
    };
    let upload_available = match (*upload_ok.read()).as_ref() {
        Some(Ok(value)) => Some(*value),
        _ => None,
    };
    let ready_file = match &*pick_read.read() {
        Some(Ok(Some(file))) if visit_file_ok(purpose_now, file) => Some(file.clone()),
        _ => None,
    };
    let pick_error = match &*pick_read.read() {
        Some(Err(message)) => Some(message.clone()),
        Some(Ok(None)) => None,
        Some(Ok(Some(file))) if !visit_file_ok(purpose_now, file) => Some(
            if purpose_now.allows_pdf() {
                "Select a PDF or image between 1 byte and 10 MB.".to_owned()
            } else {
                "Site photos must be an image between 1 byte and 10 MB.".to_owned()
            },
        ),
        _ => None,
    };
    let picked_name = match &*pick_read.read() {
        Some(Ok(Some(file))) => Some(format!(
            "{} · {} bytes",
            file.name.trim(),
            file.bytes.len()
        )),
        _ => None,
    };
    let caption_now = caption_text.read().clone();
    let withdraw_reason_now = withdraw_reason.read().clone();
    let withdraw_link_now = withdraw_link.read().clone();
    let held_add_now = add_draft.read().clone();
    let held_bind_now = bind_draft.read().clone();
    let held_withdraw_now = withdraw_draft.read().clone();
    let locked_add = visit_add_replay_held(
        held_add_now.as_ref(),
        &job_id,
        purpose_now,
        add_error.as_ref(),
    );
    let locked_bind = visit_bind_replay_held(
        held_bind_now.as_ref(),
        current_set.as_ref().map(|set| set.id.as_str()).unwrap_or(""),
        bind_error.as_ref(),
    );
    let locked_withdraw = visit_withdraw_replay_held(
        held_withdraw_now.as_ref(),
        withdraw_link_now.as_deref().unwrap_or(""),
        withdraw_error.as_ref(),
    );
    let saving_add =
        add_draft.read().is_some() && *add_write.state().read() == UseResourceState::Pending;
    let saving_bind =
        bind_draft.read().is_some() && *bind_write.state().read() == UseResourceState::Pending;
    let saving_withdraw = withdraw_draft.read().is_some()
        && *withdraw_write.state().read() == UseResourceState::Pending;
    let purpose_locked = visit_purpose_change_locked(
        locked_add,
        locked_bind,
        locked_withdraw,
        saving_add,
        saving_bind,
        saving_withdraw,
    );
    let key_error_now = key_error.read().clone();
    let job_for_actions = job_id.clone();
    let submit_add = {
        let job_for_submit = job_for_actions.clone();
        let ready_for_submit = ready_file.clone();
        Callback::new(move |_: ()| {
            if add_draft.read().is_some() && add_write.pending() {
                return;
            }
            if !editable || locked_add || upload_available != Some(true) {
                return;
            }
            let Some(file) = ready_for_submit.clone() else {
                return;
            };
            let text = caption_text.read().clone();
            if !visit_caption_ok(&text) {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            let caption = text.trim();
            add_draft.set(Some(VisitAddDraft {
                job_id: job_for_submit.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                file,
                caption: (!caption.is_empty()).then(|| caption.to_owned()),
                key,
            }));
        })
    };
    let submit_bind = {
        let set_for_submit = current_set.clone();
        let job_for_bind = job_for_actions.clone();
        Callback::new(move |_: ()| {
            if bind_draft.read().is_some() && bind_write.pending() {
                return;
            }
            if !editable || locked_bind || !bindable_now {
                return;
            }
            let Some(set) = set_for_submit.clone() else {
                return;
            };
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            bind_draft.set(Some(VisitBindDraft {
                job_id: job_for_bind.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                set_id: set.id.clone(),
                key,
            }));
        })
    };
    let submit_withdraw = {
        let set_for_submit = current_set.clone();
        Callback::new(move |link_id: String| {
            if withdraw_draft.read().is_some() && withdraw_write.pending() {
                return;
            }
            if !editable || locked_withdraw {
                return;
            }
            let text = withdraw_reason.read().clone();
            if !visit_withdraw_ok(&text) {
                return;
            }
            let Some(set) = set_for_submit.clone() else {
                return;
            };
            if !set
                .links
                .iter()
                .any(|link| link.id == link_id && link.link_state == "draft" && link.active())
            {
                return;
            }
            let Some(key) = intent_key() else {
                key_error.set(Some(
                    "A secure submission key could not be created. Try again.".to_owned(),
                ));
                return;
            };
            key_error.set(None);
            withdraw_draft.set(Some(VisitWithdrawDraft {
                job_id: job_for_actions.clone(),
                purpose: purpose_now,
                expected_version: job_version,
                link_id: link_id.clone(),
                reason: text.trim().to_owned(),
                key,
            }));
            withdraw_link.set(Some(link_id));
        })
    };
    let retry_files = Callback::new(move |_: ()| {
        let mut r = files;
        r.restart();
    });
    let retry_add = Callback::new(move |_: ()| {
        let mut r = add_write;
        r.restart();
    });
    let retry_bind = Callback::new(move |_: ()| {
        let mut r = bind_write;
        r.restart();
    });
    let retry_withdraw = Callback::new(move |_: ()| {
        let mut r = withdraw_write;
        r.restart();
    });
    let refresh_files = Callback::new(move |_: ()| {
        if purpose_locked {
            return;
        }
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        picked.set(None);
        caption_text.set(String::new());
        key_error.set(None);
        let mut r = files;
        r.restart();
    });
    let refresh_job = Callback::new(move |_: ()| {
        if purpose_locked {
            return;
        }
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        key_error.set(None);
        let mut r = files;
        r.restart();
        refresh.call(());
    });
    let purpose_change = Callback::new(move |value: String| {
        if purpose_locked {
            return;
        }
        purpose.set(visit_purpose_of(&value).unwrap_or(VisitPurpose::SitePhoto));
        picked.set(None);
        caption_text.set(String::new());
        withdraw_link.set(None);
        withdraw_reason.set(String::new());
        add_draft.set(None);
        bind_draft.set(None);
        withdraw_draft.set(None);
        key_error.set(None);
    });
    let dismiss_add = Callback::new(move |_: ()| {
        add_draft.set(None);
        key_error.set(None);
    });
    let dismiss_bind = Callback::new(move |_: ()| {
        bind_draft.set(None);
        key_error.set(None);
    });
    let dismiss_withdraw = Callback::new(move |_: ()| {
        withdraw_draft.set(None);
        key_error.set(None);
    });
    rsx! {
        if !hidden {
            section { class: "svc-card", aria_label: "Field visit files",
                h2 { class: "svc-h2", "Field visit files" }
                p { class: "svc-muted", "Files stay private and must pass a security scan before they can be bound to this visit." }
                div { class: "svc-field",
                    label { class: "svc-label", r#for: "svc-visit-purpose", "Document purpose" }
                    select {
                        id: "svc-visit-purpose",
                        class: "svc-input",
                        value: "{purpose_now.wire()}",
                        disabled: purpose_locked,
                        onchange: move |event| purpose_change.call(event.value()),
                        for item in VisitPurpose::ALL {
                            option { key: "{item.wire()}", value: "{item.wire()}", selected: item == purpose_now, "{item.label()}" }
                        }
                    }
                    p { class: "svc-muted", "{purpose_now.description()}" }
                }
                if waiting_files {
                    p { class: "svc-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_files)}
                }
                if !waiting_files && list_error.is_none() {
                    if let Some(set) = &current_set {
                        p { class: "svc-muted",
                            "{purpose_now.label()} · {set.state} · {set.active_links().len()} of {set.max_files} files"
                            if set.required_count > 0 {
                                " · {set.required_count} required"
                            }
                        }
                        if set.links.is_empty() {
                            p { class: "svc-muted", "No {purpose_now.label()} files yet." }
                        }
                        if !set.links.is_empty() {
                            ul { class: "svc-lines",
                                for link in set.links.clone() {
                                    li { key: "{link.id}",
                                        {visit_link_row(&link).title}
                                        " · {visit_link_row(&link).sub}"
                                        if let Some(caption) = &link.caption {
                                            if !caption.trim().is_empty() {
                                                div { class: "svc-muted", "{caption}" }
                                            }
                                        }
                                        if visit_file_download_ok(&link) && port.visit_download_available() {
                                            if let Some(href) = port.visit_file_href(&link.id, false) {
                                                VisitDownloadButton {
                                                    key: "{job_version}:{set.id}:{link.id}:{link.created_at}",
                                                    port: SvcPort(port.clone()),
                                                    link: link.clone(),
                                                    href: href,
                                                }
                                            }
                                        }
                                        if editable && link.link_state == "draft" && link.active() {
                                            if withdraw_link_now.as_deref() == Some(link.id.as_str()) {
                                                div { class: "svc-field",
                                                    label { class: "svc-label", r#for: "svc-withdraw-reason", "Reason" }
                                                    input {
                                                        id: "svc-withdraw-reason",
                                                        class: "svc-input",
                                                        value: "{withdraw_reason_now}",
                                                        disabled: saving_withdraw || locked_withdraw,
                                                        oninput: move |event| withdraw_reason.set(event.value()),
                                                    }
                                                    div { class: "svc-actions",
                                                        button {
                                                            class: "svc-btn svc-btn-ghost",
                                                            disabled: saving_withdraw || locked_withdraw || !visit_withdraw_ok(&withdraw_reason_now),
                                                            onclick: {
                                                                let link_id = link.id.clone();
                                                                move |_| submit_withdraw.call(link_id.clone())
                                                            },
                                                            if saving_withdraw { "Withdrawing…" } else { "Confirm withdrawal" }
                                                        }
                                                        button {
                                                            class: "svc-btn svc-btn-ghost",
                                                            disabled: saving_withdraw || locked_withdraw,
                                                            onclick: move |_| {
                                                                withdraw_link.set(None);
                                                                withdraw_reason.set(String::new());
                                                            },
                                                            "Cancel withdrawal"
                                                        }
                                                    }
                                                }
                                            } else {
                                                div { class: "svc-actions",
                                                    button {
                                                        class: "svc-btn svc-btn-ghost",
                                                        disabled: saving_withdraw || locked_withdraw,
                                                        onclick: {
                                                            let link_id = link.id.clone();
                                                            move |_| withdraw_link.set(Some(link_id.clone()))
                                                        },
                                                        "Withdraw file"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if set.state == "draft" && set.required_count > 0 && (current_ready as i64) < set.required_count {
                            p { class: "svc-muted", "This visit needs {set.required_count} ready {purpose_now.label()} file{current_required_suffix}. {current_ready} ready so far. Add files and wait for each security scan to pass before binding." }
                        } else if set.state == "draft" && !set.active_links().is_empty() && !set.bindable() {
                            p { class: "svc-muted", "Wait for every selected file to pass its security scan." }
                        }
                    } else {
                        p { class: "svc-muted", "No {purpose_now.label()} files yet." }
                    }
                    for set in history_sets.clone() {
                        p { class: "svc-muted", "{purpose_now.label()} · bound · {set.active_links().len()} attached" }
                    }
                }
                if let Some(message) = key_error_now.as_deref() {
                    p { class: "svc-error", role: "alert", "{message}" }
                }
                if saved_add.is_some() && !locked_add {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "File added. Refresh to reload visit files." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_files.call(()), "Refresh visit files" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_add.call(()), "Dismiss" }
                        }
                    }
                }
                if saved_bind.is_some() && !locked_bind {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "Files bound to this visit. Refresh the job to reload its new version." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_bind.call(()), "Dismiss" }
                        }
                    }
                }
                if saved_withdraw.is_some() && !locked_withdraw {
                    div { class: "svc-notice", role: "status",
                        p { class: "svc-notice-title", "Saved" }
                        p { class: "svc-muted", "File withdrawn. Refresh to reload visit files." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_files.call(()), "Refresh visit files" }
                            button { class: "svc-btn svc-btn-ghost", onclick: move |_| dismiss_withdraw.call(()), "Dismiss" }
                        }
                    }
                }
                if locked_add {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This file submission was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_add, onclick: move |_| retry_add.call(()), "Retry submitted file" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_add, onclick: move |_| dismiss_add.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &add_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_add)}
                    }
                }
                if locked_bind {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This binding was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_bind, onclick: move |_| retry_bind.call(()), "Retry submitted binding" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_bind, onclick: move |_| dismiss_bind.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &bind_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_bind)}
                    }
                }
                if locked_withdraw {
                    div { class: "svc-notice", role: "alert",
                        p { class: "svc-muted", "This withdrawal was saved but not confirmed. Retry the original submission or dismiss it." }
                        div { class: "svc-actions",
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_withdraw, onclick: move |_| retry_withdraw.call(()), "Retry submitted withdrawal" }
                            button { class: "svc-btn svc-btn-ghost", disabled: saving_withdraw, onclick: move |_| dismiss_withdraw.call(()), "Dismiss" }
                        }
                    }
                } else if let Some(error) = &withdraw_error {
                    if job_reload(error) {
                        div { class: "svc-load-error",
                            p { class: "svc-error", role: "alert", "{error_line(error)}" }
                            button { class: "svc-btn svc-btn-ghost", disabled: purpose_locked, onclick: move |_| refresh_job.call(()), "Refresh job" }
                        }
                    } else {
                        {fail_block(error, retry_withdraw)}
                    }
                }
                if !editable {
                    p { class: "svc-muted", "You do not have access to change visit files in this workspace. You can still view the job." }
                } else if upload_available == Some(false) {
                    p { class: "svc-muted", "Adding visit files is not available in this workspace." }
                } else if upload_available.is_none() {
                    p { class: "svc-muted", "Loading…" }
                } else {
                    div { class: "svc-field",
                        label { class: "svc-label", r#for: "svc-visit-file", "Visit file" }
                        input {
                            id: "svc-visit-file",
                            class: "svc-input",
                            r#type: "file",
                            accept: if purpose_now.allows_pdf() { ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif" } else { ".jpg,.jpeg,.png,.webp,.heic,.heif" },
                            disabled: saving_add || locked_add,
                            onchange: move |event| {
                                if let Some(data) = event.files().into_iter().next() {
                                    picked.set(Some(data));
                                }
                            },
                        }
                        if let Some(name) = &picked_name {
                            p { class: "svc-muted", "{name}" }
                        }
                        if let Some(message) = &pick_error {
                            p { class: "svc-error", role: "alert", "{message}" }
                        }
                    }
                    div { class: "svc-field",
                        label { class: "svc-label", r#for: "svc-visit-caption", "Caption for the next file (optional)" }
                        input {
                            id: "svc-visit-caption",
                            class: "svc-input",
                            value: "{caption_now}",
                            disabled: saving_add || locked_add,
                            oninput: move |event| caption_text.set(event.value()),
                        }
                    }
                    div { class: "svc-actions",
                        button {
                            class: "svc-btn",
                            disabled: saving_add || locked_add || ready_file.is_none() || !visit_caption_ok(&caption_now),
                            onclick: move |_| submit_add.call(()),
                            if saving_add { "Adding…" } else { "Add file" }
                        }
                        if bindable_now {
                            button {
                                class: "svc-btn svc-btn-ghost",
                                disabled: saving_bind || locked_bind,
                                onclick: move |_| submit_bind.call(()),
                                if saving_bind { "Binding…" } else { "Bind files" }
                            }
                        }
                    }
                }
            }
        }
    }
}
