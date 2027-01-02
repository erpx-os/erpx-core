use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::escape;

use crate::port::{
    BillingInput, BillingRow, CommentRow, CommandSource, EnrollInput, EnvelopeRow,
    LegalPortalError, LegalPortalPort, PendingAction, PendingKind, PortalCommandInput,
    PortalPreference, PortalPurchase, PreferenceInput, Share, ShareDetail, SIGNING_REFUSED,
    Snapshot, UploadFile, upload_media_type,
};

const MAX_PINS: usize = 6;

const CSS: &str = include_str!("legal-portal.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRow {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub href: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a LegalPortalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, LegalPortalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &LegalPortalError) -> String {
    match error {
        LegalPortalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        LegalPortalError::Forbidden(message) => message.clone(),
        LegalPortalError::NotFound => "That shared document was not found.".to_owned(),
        LegalPortalError::Conflict(message) => message.clone(),
        LegalPortalError::Unavailable(message) => message.clone(),
        LegalPortalError::Invalid(message) => message.clone(),
    }
}

fn enroll_error_line(error: &LegalPortalError) -> String {
    match error {
        LegalPortalError::Unauthorized => "Unable to complete enrollment. Try again.".to_owned(),
        LegalPortalError::NotFound => "Invitation expired or unavailable.".to_owned(),
        other => error_line(other),
    }
}

pub fn retryable(error: &LegalPortalError) -> bool {
    matches!(
        error,
        LegalPortalError::Unauthorized | LegalPortalError::Unavailable(_)
    )
}

pub fn share_row(share: &Share) -> ShareRow {
    ShareRow {
        id: share.id.clone(),
        title: share.name.clone(),
        sub: format!("v{}", share.version),
        expires_at: share.expires_at,
    }
}

pub fn share_rows(shares: &[Share]) -> Vec<ShareRow> {
    shares.iter().map(share_row).collect()
}

pub fn pin_id(share_id: &str) -> String {
    format!("share:{share_id}")
}

pub fn toggle_pin(pinned: &Option<Vec<String>>, share_id: &str) -> Option<Vec<String>> {
    let pin = pin_id(share_id);
    match pinned {
        None => Some(vec![pin]),
        Some(list) if list.iter().any(|seen| seen == &pin) => {
            Some(list.iter().filter(|seen| *seen != &pin).cloned().collect())
        }
        Some(list) if list.len() < MAX_PINS => {
            let mut next = list.clone();
            next.push(pin);
            Some(next)
        }
        Some(_) => None,
    }
}

pub fn move_pin(pinned: &Option<Vec<String>>, share_id: &str, up: bool) -> Option<Vec<String>> {
    let list = pinned.as_ref()?;
    let pin = pin_id(share_id);
    let at = list.iter().position(|seen| seen == &pin)?;
    if up {
        if at == 0 {
            return None;
        }
        let mut next = list.clone();
        next.swap(at, at - 1);
        Some(next)
    } else {
        if at + 1 >= list.len() {
            return None;
        }
        let mut next = list.clone();
        next.swap(at, at + 1);
        Some(next)
    }
}

pub fn quick_items(slug: &str, shares: &[Share]) -> Vec<QuickItem> {
    shares
        .iter()
        .map(|share| QuickItem {
            id: pin_id(&share.id),
            title: if share.name.is_empty() {
                "Shared document".to_owned()
            } else {
                share.name.clone()
            },
            description: format!("Version {}", share.version),
            href: format!("/legal-portal/{}?share={}", escape(slug), escape(&share.id)),
        })
        .collect()
}

pub fn expiry_text(millis: i64) -> String {
    if millis < 0 {
        return "unknown".to_owned();
    }
    let days = millis.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn pinned_first(shares: &[Share], preference: &PortalPreference) -> Vec<Share> {
    let Some(pins) = &preference.pinned_ids else {
        return shares.to_vec();
    };
    let mut out: Vec<Share> = Vec::with_capacity(shares.len());
    for pin in pins {
        let Some(id) = pin.strip_prefix("share:") else {
            continue;
        };
        if let Some(share) = shares.iter().find(|share| share.id == id) {
            out.push(share.clone());
        }
    }
    let mut rest: Vec<Share> = shares
        .iter()
        .filter(|share| !out.iter().any(|seen| seen.id == share.id))
        .cloned()
        .collect();
    out.append(&mut rest);
    out
}

pub fn detail_matches(detail: &ShareDetail, id: &str) -> bool {
    detail.share_id == id
}

pub fn pending_matches(pending: &Option<PendingAction>, id: &str) -> bool {
    pending.as_ref().is_some_and(|action| action.share_id == id)
}

fn tagged<T>(got: Option<&(u64, T)>, seq: u64) -> Option<&T> {
    got.and_then(|(seen, value)| (*seen == seq).then_some(value))
}

fn tagged_pick<'a, T>(
    got: Option<&'a (u64, Option<String>, T)>,
    seq: u64,
    want: &Option<String>,
) -> Option<&'a T> {
    got.and_then(|(seen, picked, value)| (*seen == seq && picked == want).then_some(value))
}

fn intent_stale(want: &Intent, current: &str) -> bool {
    match want {
        Intent::Command { source, .. } | Intent::Upload { source, .. } => {
            source.share_id.as_str() != current
        }
        Intent::Recover { share_id, .. } => share_id.as_str() != current,
    }
}

pub fn can_submit(purchase: &Option<PortalPurchase>) -> bool {
    purchase.as_ref().map(|buy| buy.settle_existing) != Some(false)
}

pub fn can_recover(purchase: &Option<PortalPurchase>) -> bool {
    purchase.as_ref().map(|buy| buy.history) != Some(false)
}

pub fn can_sign(_detail: &ShareDetail, _envelope: &EnvelopeRow) -> bool {
    false
}

pub fn can_decline(_detail: &ShareDetail, _envelope: &EnvelopeRow) -> bool {
    false
}

pub fn can_view(envelope: &EnvelopeRow) -> bool {
    envelope.state == "sent" && envelope.signer_state == "pending"
}

pub fn can_bill(detail: &ShareDetail) -> bool {
    detail.kind == "counsel"
}

pub fn can_view_billing(detail: &ShareDetail) -> bool {
    can_bill(detail)
}

pub fn can_download(detail: &ShareDetail, current_id: &str, scope: &str) -> bool {
    detail.share_id == current_id && continue_ready(current_id) && valid_scope(scope)
}

pub fn billing_ready(
    entry_type: &str,
    description: &str,
    minutes: &str,
    amount: &str,
    evidence: &str,
) -> bool {
    if !matches!(entry_type, "time" | "fee" | "invoice") {
        return false;
    }
    for text in [description, evidence] {
        if !(3..=12_000).contains(&text.trim().encode_utf16().count()) {
            return false;
        }
    }
    let Ok(minutes) = minutes.trim().parse::<i64>() else {
        return false;
    };
    if !(0..=100_000).contains(&minutes) {
        return false;
    }
    let Ok(amount) = amount.trim().parse::<i64>() else {
        return false;
    };
    amount >= 0 && (entry_type != "time" || amount == 0)
}

pub fn billing_is_dirty(
    entry_type: &str,
    description: &str,
    minutes: &str,
    amount: &str,
    evidence: &str,
) -> bool {
    entry_type != "time"
        || !description.is_empty()
        || minutes != "0"
        || amount != "0"
        || !evidence.is_empty()
}

pub fn draft_dirty(comment: &str, has_file: bool, billing_dirty: bool, pending: bool) -> bool {
    !comment.is_empty() || has_file || billing_dirty || pending
}

pub fn needs_leave_confirm(dirty: bool, current: Option<&str>, want: &str) -> bool {
    dirty && current != Some(want)
}

pub fn home_href(slug: &str) -> String {
    format!("/legal-portal/{}", escape(slug))
}

pub fn continue_ready(share_id: &str) -> bool {
    !share_id.is_empty()
        && share_id.encode_utf16().count() <= 200
        && !share_id.contains('/')
        && !share_id.chars().any(char::is_control)
}

pub fn enroll_ready(token: &str, name: &str, password: &str) -> bool {
    !token.is_empty()
        && token.encode_utf16().count() <= 8000
        && (1..=100).contains(&name.trim().encode_utf16().count())
        && (12..=200).contains(&password.encode_utf16().count())
}

fn pw_unchanged(current: &str, sent: &str) -> bool {
    current == sent
}

fn sent_comment_unchanged(sent: &PortalCommandInput, current: &str) -> bool {
    sent.action == "comment" && sent.body.as_deref().unwrap_or("") == current
}

fn sent_billing_unchanged(sent: &PortalCommandInput, current: &BillingInput) -> bool {
    sent.action == "billing.submit" && sent.billing.as_ref() == Some(current)
}

fn recover_file(kind: PendingKind, file: Option<UploadFile>) -> Option<UploadFile> {
    match kind {
        PendingKind::Upload => file,
        PendingKind::Command => None,
    }
}

fn recovered_comment(current: &str, rows: &[CommentRow]) -> bool {
    !current.is_empty() && rows.iter().any(|row| row.body == current)
}

fn new_billing<'a>(rows: &'a [BillingRow], seen: &[String]) -> Vec<&'a BillingRow> {
    rows.iter()
        .filter(|row| !seen.iter().any(|id| id == &row.id))
        .collect()
}

fn form_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let decoded = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                match decoded {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn enroll_token_from_hash(hash: &str) -> String {
    let raw = hash.strip_prefix('#').unwrap_or(hash);
    for pair in raw.split('&') {
        let (key, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if key == "token" {
            return form_decode(value);
        }
    }
    String::new()
}

pub fn central_enroll_href(base: &str, token: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    if base.is_empty() || token.is_empty() {
        return None;
    }
    Some(format!("{base}#token={}", escape(token)))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryView {
    Guidance,
    NotFound,
}

pub fn entry_view(host_key: Option<&str>) -> EntryView {
    match host_key {
        Some("legal-portal") => EntryView::Guidance,
        _ => EntryView::NotFound,
    }
}

pub fn entry_text(view: EntryView) -> Option<(&'static str, &'static str)> {
    match view {
        EntryView::Guidance => Some(("Legal Portal", "Use your verified document invitation.")),
        EntryView::NotFound => None,
    }
}

pub fn slug_ready(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug != "enroll"
        && slug != "continue"
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

pub fn page_meta() -> (&'static str, &'static str, &'static str) {
    (
        "ERPX · Work connected",
        "A calm, connected workplace for enterprise operations.",
        "noindex, nofollow",
    )
}

fn head_meta() -> Element {
    let (title, description, robots) = page_meta();
    rsx! {
        document::Title { "{title}" }
        document::Meta { name: "description", content: "{description}" }
        document::Meta { name: "robots", content: "{robots}" }
    }
}

fn percent_decode_strict(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hex = value.get(index + 1..index + 3)?;
            if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn launch_target(host_key: Option<&str>, next: Option<&str>) -> Option<String> {
    if entry_view(host_key) != EntryView::Guidance {
        return None;
    }
    let value = next?;
    if value.is_empty()
        || value.encode_utf16().count() > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|ch| ch == '\\' || ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    let decoded = percent_decode_strict(value)?;
    if decoded.starts_with("//") || decoded.chars().any(|ch| ch == '\\' || ch.is_control()) {
        return None;
    }
    let (before_hash, fragment) = match value.split_once('#') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    let (path, query) = match before_hash.split_once('?') {
        Some((head, tail)) => (head, Some(tail)),
        None => (before_hash, None),
    };
    let slug = path.strip_prefix("/legal-portal/")?;
    if !slug_ready(slug) {
        return None;
    }
    let kept: Vec<&str> = query
        .unwrap_or("")
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or("");
            !matches!(
                form_decode(name).as_str(),
                "code" | "state" | "token" | "session_token" | "_rsc"
            )
        })
        .collect();
    let mut target = path.to_owned();
    if !kept.is_empty() {
        target.push('?');
        target.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment.filter(|text| !text.is_empty()) {
        target.push('#');
        target.push_str(fragment);
    }
    Some(target)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RecoverSeen {
    draft: String,
    comments: Option<usize>,
    billing: Option<Vec<String>>,
}

#[derive(Clone, PartialEq)]
enum Intent {
    Command {
        source: CommandSource,
        input: PortalCommandInput,
    },
    Upload {
        source: CommandSource,
        file: UploadFile,
    },
    Recover {
        share_id: String,
        file: Option<UploadFile>,
        kind: PendingKind,
        seen: RecoverSeen,
    },
}

fn valid_scope(scope: &str) -> bool {
    scope.len() == 64
        && scope
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn scope_or<'a>(fresh: &'a str, fallback: &'a str) -> &'a str {
    if valid_scope(fresh) {
        fresh
    } else {
        fallback
    }
}

fn clear_resource<T: 'static>(r: dioxus::hooks::Resource<T>) {
    let mut r = r;
    r.clear();
}

#[derive(Clone, PartialEq)]
enum Leave {
    Share(String),
    Href(String),
}

fn guarded_leave(dirty: bool, href: &str) -> Option<Leave> {
    if dirty {
        Some(Leave::Href(href.to_owned()))
    } else {
        None
    }
}

fn leave_href(href: &str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(window) = web_sys::window() {
        let _ = window.location().set_href(href);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = href;
}

const LEAVE_STAY_ID: &str = "lp-leave-stay";
const LEAVE_GO_ID: &str = "lp-leave-go";
const LEAVE_IDS: [&str; 2] = [LEAVE_STAY_ID, LEAVE_GO_ID];

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_by_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_by_id(_id: &str) {}

fn leave_dialog(stay: Callback<()>, go: Callback<()>, mut focused: Signal<usize>) -> Element {
    rsx! {
        div { class: "lp-leave-backdrop",
            div { class: "lp-leave", role: "dialog", aria_label: "Leave unsaved shared-document work?", aria_modal: "true",
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Escape) {
                        stay.call(());
                    }
                    if evt.key() == Key::Named(NamedKey::Tab) {
                        evt.prevent_default();
                        let next = trap_next(
                            *focused.read(),
                            LEAVE_IDS.len(),
                            evt.modifiers().contains(Modifiers::SHIFT),
                        );
                        focused.set(next);
                        focus_by_id(LEAVE_IDS[next]);
                    }
                },
                h2 { "Leave unsaved shared-document work?" }
                p { class: "lp-muted", "Your draft has not been saved. Any action with an uncertain result keeps its original key for review in this account session." }
                div { class: "lp-actions",
                    button {
                        id: LEAVE_STAY_ID,
                        class: "lp-btn lp-btn-ghost",
                        autofocus: true,
                        onfocus: move |_| focused.set(0),
                        onclick: move |_| stay.call(()),
                        "Keep editing"
                    }
                    button {
                        id: LEAVE_GO_ID,
                        class: "lp-btn",
                        onfocus: move |_| focused.set(1),
                        onclick: move |_| go.call(()),
                        "Leave this draft"
                    }
                }
            }
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "lp-head",
            p { class: "lp-eyebrow", "Legal portal · {slug}" }
            h1 { class: "lp-title", "{title}" }
        }
    }
}

fn fail_block(error: &LegalPortalError, retry: Callback<()>) -> Element {
    if *error == LegalPortalError::Unauthorized {
        rsx! {
            div { class: "lp-card", role: "alert",
                p { class: "lp-empty-title", "Sign-in required" }
                p { class: "lp-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "lp-btn lp-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "lp-card", role: "alert",
                p { class: "lp-error", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "lp-btn lp-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn detail_block(
    port: Arc<dyn LegalPortalPort>,
    detail: &ShareDetail,
    scope: &str,
    refresh: Callback<()>,
    back_href: Option<String>,
    draft: Signal<bool>,
    leave: Callback<Leave>,
) -> Element {
    rsx! {
        div { class: "lp-card",
            if let Some(href) = &back_href {
                {
                    let guard_href = href.clone();
                    let guard_draft = draft;
                    let guard_leave = leave;
                    rsx! {
                        a {
                            href: "{href}",
                            onclick: move |evt| {
                                if cfg!(target_arch = "wasm32")
                                    && let Some(target) =
                                        guarded_leave(*guard_draft.read(), &guard_href)
                                {
                                    evt.prevent_default();
                                    guard_leave.call(target);
                                }
                            },
                            "← Shared documents"
                        }
                    }
                }
            }
            h2 { "{detail.doc.name} · v{detail.doc.version}" }
            p { class: "lp-meta", "SHA-256: {detail.doc.checksum}" }
            p { class: "lp-meta", "Kind: {detail.kind}" }
            pre { class: "lp-pre", "{detail.doc.body}" }
            { DetailActions(port, detail.clone(), scope.to_owned(), refresh, draft, leave) }
        }
    }
}

#[allow(non_snake_case)]
fn envelope_block(
    envelope: EnvelopeRow,
    _detail: &ShareDetail,
    source: CommandSource,
    submit: Callback<Intent>,
    saving: bool,
    busy: bool,
    submit_ok: bool,
    draft: Signal<bool>,
    leave: Callback<Leave>,
) -> Element {
    let pending = can_view(&envelope);
    let view_id = envelope.id.clone();
    let view_source = source;
    rsx! {
        div { class: "lp-card",
            h3 { "Signature · {envelope.state}" }
            p { class: "lp-pre", "{envelope.consent}" }
            p {
                {
                    let mfa_draft = draft;
                    let mfa_leave = leave;
                    rsx! {
                        a {
                            href: "/security",
                            onclick: move |evt| {
                                if cfg!(target_arch = "wasm32")
                                    && let Some(target) =
                                        guarded_leave(*mfa_draft.read(), "/security")
                                {
                                    evt.prevent_default();
                                    mfa_leave.call(target);
                                }
                            },
                            "Verify MFA"
                        }
                    }
                }
            }
            if pending {
                div { class: "lp-actions",
                    button {
                        class: "lp-btn lp-btn-ghost",
                        disabled: saving || busy || !submit_ok,
                        onclick: move |_| {
                            submit.call(Intent::Command {
                                source: view_source.clone(),
                                input: PortalCommandInput::view(view_id.clone()),
                            });
                        },
                        "I reviewed this document"
                    }
                }
                p { class: "lp-muted", role: "status", "{SIGNING_REFUSED}" }
            }
        }
    }
}

#[allow(non_snake_case)]
fn DetailActions(
    port: Arc<dyn LegalPortalPort>,
    detail: ShareDetail,
    scope: String,
    refresh: Callback<()>,
    draft: Signal<bool>,
    leave: Callback<Leave>,
) -> Element {
    let source = CommandSource::of(&detail);
    let accept_source = source.clone();
    let upload_source = source.clone();
    let comment_source = source.clone();
    let billing_source = source.clone();
    let view_source = source.clone();
    let mut comment = use_signal(String::new);
    let mut billing_open = use_signal(|| false);
    let mut entry_type = use_signal(|| "time".to_owned());
    let mut description = use_signal(String::new);
    let mut minutes = use_signal(|| "0".to_owned());
    let mut amount = use_signal(|| "0".to_owned());
    let mut evidence = use_signal(String::new);
    let mut file = use_signal(|| None::<UploadFile>);
    let mut picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut intent = use_signal(|| None::<Intent>);
    let mut notice = use_signal(String::new);
    let mut error = use_signal(String::new);
    let mut pending = use_signal(|| port.pending(&scope));
    let mut held_sent = use_signal(|| None::<PortalCommandInput>);
    let mut recover_seen = use_signal(|| None::<RecoverSeen>);
    let mut live_ctx = use_signal(|| (port.clone(), scope.clone()));
    let mut seq = use_signal(|| 0u64);
    let picked_read = use_resource(move || {
        let picked = picked;
        async move {
            let g = *seq.peek();
            let picked_now = picked.read().clone();
            let out = match picked_now {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=10 * 1024 * 1024).contains(&size) => {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(UploadFile {
                                    name,
                                    media_type,
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => {
                                    Err("The selected file could not be read.".to_owned())
                                }
                            }
                        }
                        _ => Err(
                            "Select a PDF or DOCX between 1 byte and 10 MB.".to_owned()
                        ),
                    }
                }
                None => Ok(None),
            };
            (g, out)
        }
    });
    use_effect(move || {
        let picked_now = picked_read.read();
        match tagged((*picked_now).as_ref(), *seq.read()) {
            Some(Ok(Some(picked_file))) => {
                if file.read().as_ref() != Some(picked_file) {
                    file.set(Some(picked_file.clone()));
                    error.set(String::new());
                }
            }
            Some(Err(message)) => {
                if error.read().as_str() != message.as_str() {
                    error.set(message.clone());
                }
            }
            _ => {}
        }
    });
    let result = use_resource(move || {
        async move {
            let want = intent.read().clone();
            match want {
                Some(Intent::Command { source, input }) => {
                    let (p, scope) = live_ctx.read().clone();
                    p.command(&source, &scope, &input).await.map(Some)
                }
                Some(Intent::Upload { source, file }) => {
                    let (p, scope) = live_ctx.read().clone();
                    p.upload(&source, &scope, &file).await.map(Some)
                }
                Some(Intent::Recover { file, .. }) => {
                    let (p, scope) = live_ctx.read().clone();
                    p.recover(&scope, file.as_ref()).await
                }
                None => Ok(None),
            }
        }
    });
    let mut cur_id = use_signal(|| detail.share_id.clone());
    let mut seen_id = use_signal(|| detail.share_id.clone());
    if cur_id.read().as_str() != detail.share_id {
        cur_id.set(detail.share_id.clone());
    }
    let ctx_changed = {
        let cur = live_ctx.peek();
        !Arc::ptr_eq(&cur.0, &port) || cur.1.as_str() != scope.as_str()
    };
    if ctx_changed {
        live_ctx.set((port.clone(), scope.clone()));
        let g = *seq.peek();
        seq.set(g + 1);
        clear_resource(picked_read);
        clear_resource(result);
        intent.set(None);
        comment.set(String::new());
        billing_open.set(false);
        entry_type.set("time".to_owned());
        description.set(String::new());
        minutes.set("0".to_owned());
        amount.set("0".to_owned());
        evidence.set(String::new());
        file.set(None);
        picked.set(None);
        notice.set(String::new());
        error.set(String::new());
        pending.set(port.pending(&scope));
        held_sent.set(None);
        recover_seen.set(None);
    }
    let recover_base = recover_seen.read().clone();
    if let Some(mut seen) = recover_base {
        let comments_grew = seen
            .comments
            .is_some_and(|count| detail.comments.len() > count);
        let billing_grew = seen
            .billing
            .as_ref()
            .is_some_and(|ids| !new_billing(&detail.billing, ids).is_empty());
        let mut consumed = false;
        if comments_grew {
            if let Some(count) = seen.comments
                && *comment.peek() == seen.draft
                && recovered_comment(
                    &seen.draft,
                    detail.comments.get(count..).unwrap_or(&[]),
                )
            {
                comment.set(String::new());
            }
            seen.comments = None;
            consumed = true;
        }
        if billing_grew {
            seen.billing = None;
            consumed = true;
        }
        if consumed {
            if seen.comments.is_none() && seen.billing.is_none() {
                recover_seen.set(None);
            } else {
                recover_seen.set(Some(seen));
            }
        }
    }
    use_effect(move || {
        if seen_id.read().as_str() == cur_id.read().as_str() {
            return;
        }
        seen_id.set(cur_id.read().clone());
        let g = *seq.peek();
        seq.set(g + 1);
        intent.set(None);
        let (live_port, live_scope) = live_ctx.read().clone();
        pending.set(live_port.pending(&live_scope));
        comment.set(String::new());
        billing_open.set(false);
        entry_type.set("time".to_owned());
        description.set(String::new());
        minutes.set("0".to_owned());
        amount.set("0".to_owned());
        evidence.set(String::new());
        file.set(None);
        picked.set(None);
        notice.set(String::new());
        error.set(String::new());
        held_sent.set(None);
        recover_seen.set(None);
        let mut r = picked_read;
        r.restart();
    });
    use_effect(move || {
        let Some(want) = intent.read().clone() else {
            return;
        };
        let got = result.read().clone();
        if result.pending() {
            return;
        }
        let stale = intent_stale(&want, cur_id.read().as_str());
        if stale {
            intent.set(None);
            return;
        }
        let (live_port, live_scope) = live_ctx.read().clone();
        match &got {
            Some(Ok(Some(_ack))) => {
                match &want {
                    Intent::Command { input, .. } => {
                        if sent_comment_unchanged(input, &comment.read()) {
                            comment.set(String::new());
                        }
                        if sent_billing_unchanged(
                            input,
                            &BillingInput {
                                entry_type: entry_type.read().clone(),
                                description: description.read().clone(),
                                minutes: minutes.read().clone(),
                                amount: amount.read().clone(),
                                evidence: evidence.read().clone(),
                            },
                        ) {
                            entry_type.set("time".to_owned());
                            description.set(String::new());
                            minutes.set("0".to_owned());
                            amount.set("0".to_owned());
                            evidence.set(String::new());
                            billing_open.set(false);
                        }
                    }
                    Intent::Upload { file: sent, .. } => {
                        if file.read().as_ref() == Some(sent) {
                            file.set(None);
                        }
                    }
                    Intent::Recover {
                        file: sent,
                        kind,
                        seen,
                        ..
                    } => {
                        if let Some(done) = held_sent.read().clone() {
                            if sent_comment_unchanged(&done, &comment.read()) {
                                comment.set(String::new());
                            }
                            if sent_billing_unchanged(
                                &done,
                                &BillingInput {
                                    entry_type: entry_type.read().clone(),
                                    description: description.read().clone(),
                                    minutes: minutes.read().clone(),
                                    amount: amount.read().clone(),
                                    evidence: evidence.read().clone(),
                                },
                            ) {
                                entry_type.set("time".to_owned());
                                description.set(String::new());
                                minutes.set("0".to_owned());
                                amount.set("0".to_owned());
                                evidence.set(String::new());
                                billing_open.set(false);
                            }
                        } else if *kind == PendingKind::Command {
                            recover_seen.set(Some(seen.clone()));
                        }
                        if let Some(sent) = sent
                            && file.read().as_ref() == Some(sent)
                        {
                            file.set(None);
                        }
                    }
                }
                notice.set("The exact shared-document action was saved.".to_owned());
                pending.set(live_port.pending(&live_scope));
                held_sent.set(None);
                intent.set(None);
                refresh.call(());
            }
            Some(Ok(None)) => {
                let now_pending = live_port.pending(&live_scope);
                if now_pending.is_none() {
                    held_sent.set(None);
                }
                pending.set(now_pending);
                intent.set(None);
            }
            Some(Err(problem)) => {
                error.set(error_line(problem));
                let now_pending = live_port.pending(&live_scope);
                if now_pending.is_none() {
                    held_sent.set(None);
                } else if let Intent::Command { input, .. } = &want {
                    if now_pending
                        .as_ref()
                        .is_some_and(|action| action.kind == crate::port::PendingKind::Command)
                    {
                        held_sent.set(Some(input.clone()));
                    }
                }
                pending.set(now_pending);
                intent.set(None);
            }
            None => {}
        }
    });
    let mut draft_out = draft;
    use_effect(move || {
        let dirty = draft_dirty(
            &comment.read(),
            file.read().is_some(),
            billing_is_dirty(
                &entry_type.read(),
                &description.read(),
                &minutes.read(),
                &amount.read(),
                &evidence.read(),
            ),
            pending.read().is_some(),
        );
        if *draft_out.read() != dirty {
            draft_out.set(dirty);
        }
    });
    let submit = Callback::new(move |next: Intent| {
        if intent.read().is_some() {
            return;
        }
        error.set(String::new());
        notice.set(String::new());
        intent.set(Some(next));
        let mut r = result;
        r.restart();
    });
    let saving = intent.read().is_some();
    let pending_now = pending.read().clone();
    let error_now = error.read().clone();
    let notice_now = notice.read().clone();
    let comment_now = comment.read().clone();
    let file_now = file.read().clone();
    let submit_ok = can_submit(&detail.purchase);
    let recover_ok = can_recover(&detail.purchase);
    let billing_dirty = billing_is_dirty(
        &entry_type.read(),
        &description.read(),
        &minutes.read(),
        &amount.read(),
        &evidence.read(),
    );
    let billing_open_now = billing_open.read().clone();
    let busy_note = pending_now.is_some();
    let entry_now = entry_type.read().clone();
    let description_now = description.read().clone();
    let minutes_now = minutes.read().clone();
    let amount_now = amount.read().clone();
    let evidence_now = evidence.read().clone();
    let (live_port, live_scope) = live_ctx.read().clone();
    let current_id = cur_id.read().clone();
    let pending_here = pending_matches(&pending_now, &current_id);
    let recover_id = current_id.clone();
    let download_href = if can_download(&detail, &current_id, &live_scope) {
        let suffix = format!("/{}/download", escape(&detail.share_id));
        live_port
            .download_url(&current_id)
            .ok()
            .filter(|href| href.ends_with(&suffix))
    } else {
        None
    };
    let pending_kind_word = if pending_now
        .as_ref()
        .is_some_and(|action| action.kind == crate::port::PendingKind::Upload)
    {
        "upload"
    } else {
        "action"
    };
    let pending_name = pending_now
        .as_ref()
        .and_then(|action| action.name.clone())
        .unwrap_or_default();
    let recover_kind = pending_now.as_ref().map(|action| action.kind);
    let recover_seen = RecoverSeen {
        draft: comment_now.clone(),
        comments: Some(detail.comments.len()),
        billing: Some(
            detail
                .billing
                .iter()
                .map(|row| row.id.clone())
                .collect(),
        ),
    };
    rsx! {
        div { class: "lp-actions-col",
            if !error_now.is_empty() {
                p { class: "lp-error", role: "alert", "{error_now}" }
            }
            if !notice_now.is_empty() {
                div { class: "lp-notice", role: "status",
                    p { "{notice_now}" }
                }
            }
            if let Some(pending_action) = &pending_now {
                div { class: "lp-notice", role: "status",
                    if pending_here {
                        p {
                            "The previous {pending_kind_word} has no confirmed result. Check its original request before submitting different work."
                            if pending_action.needs_file {
                                " Reselect the same file: {pending_name}."
                            }
                        }
                    } else {
                        p { "The previous action for another shared document has no confirmed result. Open that document to check its original request before submitting different work." }
                    }
                    if pending_here {
                        button {
                            class: "lp-btn lp-btn-ghost",
                            disabled: saving || !recover_ok || (pending_action.needs_file && file_now.is_none()),
                            onclick: move |_| {
                                let kind = recover_kind.unwrap_or(PendingKind::Command);
                                submit.call(Intent::Recover {
                                    share_id: recover_id.clone(),
                                    file: recover_file(kind, file.read().clone()),
                                    kind,
                                    seen: recover_seen.clone(),
                                });
                            },
                            "Check previous result"
                        }
                    }
                }
            }
            if let Some(href) = &download_href {
                a { href: "{href}", download: "", "Download original" }
            }
            div { class: "lp-actions",
                button {
                    class: "lp-btn lp-btn-ghost",
                    disabled: saving || busy_note || !submit_ok,
                    onclick: move |_| {
                        submit.call(Intent::Command {
                            source: accept_source.clone(),
                            input: PortalCommandInput::accept(),
                        });
                    },
                    "Accept invitation"
                }
            }
            div { class: "lp-field",
                label { r#for: "lp-upload", "Submit a revised PDF or DOCX (up to 10 MB)" }
                input {
                    id: "lp-upload",
                    class: "lp-input",
                    r#type: "file",
                    accept: ".pdf,.docx",
                    disabled: !submit_ok && !pending_now.as_ref().is_some_and(|p| p.needs_file),
                    onchange: move |evt| {
                        if let Some(data) = evt.files().into_iter().next() {
                            picked.set(Some(data));
                            let mut r = picked_read;
                            r.restart();
                        }
                    },
                }
                if let Some(picked_file) = &file_now {
                    p { class: "lp-meta", "Selected: {picked_file.name}" }
                }
            }
            div { class: "lp-actions",
                button {
                    class: "lp-btn lp-btn-ghost",
                    disabled: saving || file_now.is_none() || busy_note || !submit_ok,
                    onclick: move |_| {
                        if let Some(picked_file) = file.read().clone() {
                            submit.call(Intent::Upload {
                                source: upload_source.clone(),
                                file: picked_file,
                            });
                        }
                    },
                    "Submit revised document"
                }
            }
            h3 { "Shared discussion" }
            for comment_row in &detail.comments {
                p { class: "lp-pre", "{comment_row.body}" }
            }
            div { class: "lp-field",
                label { r#for: "lp-comment", "Comment" }
                textarea {
                    id: "lp-comment",
                    class: "lp-input",
                    rows: "3",
                    value: "{comment_now}",
                    oninput: move |evt| comment.set(evt.value()),
                }
            }
            div { class: "lp-actions",
                button {
                    class: "lp-btn lp-btn-ghost",
                    disabled: saving || comment_now.trim().is_empty() || busy_note || !submit_ok,
                    onclick: move |_| {
                        submit.call(Intent::Command {
                            source: comment_source.clone(),
                            input: PortalCommandInput::comment(comment.read().clone()),
                        });
                    },
                    "Send comment"
                }
            }
            if can_bill(&detail) {
                if can_view_billing(&detail) && !detail.billing.is_empty() {
                    h3 { "Submitted time or fees" }
                    for row in &detail.billing {
                        p { "{row.title} · {row.state} · {row.minutes} minutes · {row.amount} minor units" }
                    }
                }
                div { class: "lp-actions",
                    button {
                        class: "lp-btn lp-btn-ghost",
                        disabled: busy_note || (!submit_ok && !billing_dirty),
                        onclick: move |_| billing_open.set(true),
                        "Submit time or fees for review"
                    }
                }
                if billing_open_now {
                    div { class: "lp-card",
                        h3 { "Submit time or fees for review" }
                        div { class: "lp-field",
                            label { r#for: "lp-billing-type", "Type" }
                            select {
                                id: "lp-billing-type",
                                class: "lp-input",
                                value: "{entry_now}",
                                onchange: move |evt| entry_type.set(evt.value()),
                                option { value: "time", "Time" }
                                option { value: "fee", "Fee" }
                                option { value: "invoice", "Invoice" }
                            }
                        }
                        div { class: "lp-field",
                            label { r#for: "lp-billing-description", "Work description" }
                            textarea {
                                id: "lp-billing-description",
                                class: "lp-input",
                                rows: "3",
                                value: "{description_now}",
                                oninput: move |evt| description.set(evt.value()),
                            }
                        }
                        div { class: "lp-field",
                            label { r#for: "lp-billing-minutes", "Minutes" }
                            input {
                                id: "lp-billing-minutes",
                                class: "lp-input",
                                r#type: "number",
                                min: "0",
                                value: "{minutes_now}",
                                oninput: move |evt| minutes.set(evt.value()),
                            }
                        }
                        div { class: "lp-field",
                            label { r#for: "lp-billing-amount", "Amount in engagement currency minor units" }
                            input {
                                id: "lp-billing-amount",
                                class: "lp-input",
                                r#type: "number",
                                min: "0",
                                value: "{amount_now}",
                                oninput: move |evt| amount.set(evt.value()),
                            }
                        }
                        div { class: "lp-field",
                            label { r#for: "lp-billing-evidence", "Timesheet / invoice evidence" }
                            textarea {
                                id: "lp-billing-evidence",
                                class: "lp-input",
                                rows: "3",
                                value: "{evidence_now}",
                                oninput: move |evt| evidence.set(evt.value()),
                            }
                        }
                        div { class: "lp-actions",
                            button {
                                class: "lp-btn lp-btn-ghost",
                                disabled: saving || busy_note || !submit_ok || !billing_ready(&entry_now, &description_now, &minutes_now, &amount_now, &evidence_now),
                                onclick: move |_| {
                                    submit.call(Intent::Command {
                                        source: billing_source.clone(),
                                        input: PortalCommandInput::billing(BillingInput {
                                            entry_type: entry_type.read().clone(),
                                            description: description.read().clone(),
                                            minutes: minutes.read().clone(),
                                            amount: amount.read().clone(),
                                            evidence: evidence.read().clone(),
                                        }),
                                    });
                                },
                                "Submit for internal review"
                            }
                            button {
                                class: "lp-btn lp-btn-ghost",
                                disabled: saving || busy_note,
                                onclick: move |_| billing_open.set(false),
                                "Close"
                            }
                        }
                    }
                }
            }
            for envelope in detail.envelopes.clone() {
                {
                    envelope_block(
                        envelope,
                        &detail,
                        view_source.clone(),
                        submit,
                        saving,
                        busy_note,
                        submit_ok,
                        draft,
                        leave,
                    )
                }
            }
        }
    }
}

fn entry_not_found() -> Element {
    rsx! {
        div { class: "lp-root",
            style { "{CSS}" }
            {head_meta()}
            main { class: "lp-card", aria_label: "Legal Portal", role: "alert",
                h1 { class: "lp-title", "Not found" }
                p { class: "lp-muted", "This page is not available." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LegalPortalEntry(host_key: Option<String>) -> Element {
    match entry_text(entry_view(host_key.as_deref())) {
        Some((title, message)) => rsx! {
            div { class: "lp-root",
                style { "{CSS}" }
                {head_meta()}
                main { class: "lp-card", aria_label: "Legal Portal",
                    h1 { class: "lp-title", "{title}" }
                    p { class: "lp-muted", "{message}" }
                }
            }
        },
        None => entry_not_found(),
    }
}

#[allow(non_snake_case)]
pub fn LegalPortalLaunch(host_key: Option<String>, next: Option<String>) -> Element {
    match launch_target(host_key.as_deref(), next.as_deref()) {
        Some(target) => rsx! {
            div { class: "lp-root",
                style { "{CSS}" }
                {head_meta()}
                main { class: "lp-card", aria_label: "Legal Portal",
                    h1 { class: "lp-title", "Legal Portal" }
                    p { class: "lp-muted", "Use your verified document invitation." }
                    a { href: "{target}", class: "lp-btn lp-btn-ghost", "Open Legal Portal" }
                }
            }
        },
        None => entry_not_found(),
    }
}

fn not_found() -> Element {
    rsx! {
        div { class: "lp-empty", role: "status",
            p { class: "lp-empty-title", "Shared document not found" }
            p { class: "lp-muted", "It may belong to another account, or it may no longer be available." }
        }
    }
}

#[allow(non_snake_case)]
pub fn ShareRecord(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    id: String,
    command_scope: String,
) -> Element {
    let mut live_ctx =
        use_signal(|| (port.clone(), holding_slug.clone(), id.clone(), command_scope.clone()));
    let mut seq = use_signal(|| 0u64);
    let record = use_resource(move || {
        async move {
            let (p, slug, want, _) = live_ctx.read().clone();
            let g = *seq.peek();
            let out = if continue_ready(&want) && slug_ready(&slug) {
                p.snapshot(Some(&want)).await
            } else {
                Err(LegalPortalError::NotFound)
            };
            (g, out)
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let mut draft = use_signal(|| false);
    let mut leave = use_signal(|| None::<Leave>);
    let mut leave_focus = use_signal(|| 0usize);
    let ctx_changed = {
        let cur = live_ctx.peek();
        !Arc::ptr_eq(&cur.0, &port)
            || cur.1.as_str() != holding_slug.as_str()
            || cur.2.as_str() != id.as_str()
            || cur.3.as_str() != command_scope.as_str()
    };
    if ctx_changed {
        live_ctx.set((
            port.clone(),
            holding_slug.clone(),
            id.clone(),
            command_scope.clone(),
        ));
        let g = *seq.peek();
        seq.set(g + 1);
        clear_resource(record);
        draft.set(false);
        leave.set(None);
    }
    let got = record.read();
    let fresh = tagged((*got).as_ref(), *seq.read());
    let ask_leave = Callback::new(move |target: Leave| {
        leave_focus.set(0);
        leave.set(Some(target));
    });
    let stay = Callback::new(move |_: ()| leave.set(None));
    let go = Callback::new(move |_: ()| {
        if let Some(Leave::Href(href)) = leave.read().clone() {
            leave_href(&href);
        }
        leave.set(None);
    });
    rsx! {
        div { class: "lp-root", id: "legal-portal-content",
            style { "{CSS}" }
            {head_meta()}
            a { class: "lp-skip", href: "#legal-portal-content", "Skip to shared documents" }
            {head("Shared document", &holding_slug)}
            match view(if ctx_changed { None } else { fresh }) {
                View::Wait => rsx! { p { class: "lp-muted", "Loading…" } },
                View::Fail(LegalPortalError::NotFound) => not_found(),
                View::Fail(error) => fail_block(error, retry),
                View::Ready(snapshot) => {
                    match &snapshot.detail {
                        Some(detail) if detail_matches(detail, &id) => {
                            let scope = scope_or(&snapshot.command_scope, &command_scope).to_owned();
                            detail_block(port.clone(), detail, &scope, retry, Some(home_href(&holding_slug)), draft, ask_leave)
                        }
                        Some(_) => rsx! {
                            p { class: "lp-error", role: "alert", "The shared-document source changed." }
                        },
                        None => not_found(),
                    }
                }
            }
            if leave.read().is_some() {
                { leave_dialog(stay, go, leave_focus) }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalHome(port: Arc<dyn LegalPortalPort>, holding_slug: String) -> Element {
    portal_home(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn Continue(port: Arc<dyn LegalPortalPort>, holding_slug: String, share: String) -> Element {
    let mut live_ctx =
        use_signal(|| (port.clone(), holding_slug.clone(), share.clone()));
    let mut seq = use_signal(|| 0u64);
    let ready = continue_ready(&share) && slug_ready(&holding_slug);
    let target = use_resource(move || {
        async move {
            let (p, slug, want) = live_ctx.read().clone();
            let g = *seq.peek();
            let out = if continue_ready(&want) && slug_ready(&slug) {
                p.continue_target(&want).await
            } else {
                Err(LegalPortalError::Invalid(
                    "choose a current Legal portal share".into(),
                ))
            };
            (g, out)
        }
    });
    let ctx_changed = {
        let cur = live_ctx.peek();
        !Arc::ptr_eq(&cur.0, &port)
            || cur.1.as_str() != holding_slug.as_str()
            || cur.2.as_str() != share.as_str()
    };
    if ctx_changed {
        live_ctx.set((port.clone(), holding_slug.clone(), share.clone()));
        let g = *seq.peek();
        seq.set(g + 1);
        clear_resource(target);
    }
    let got = target.read();
    let fresh = tagged((*got).as_ref(), *seq.read());
    let retry = Callback::new(move |_: ()| {
        let mut t = target;
        t.restart();
    });
    rsx! {
        div { class: "lp-root",
            style { "{CSS}" }
            {head_meta()}
            {head("Legal portal", &holding_slug)}
            if !ready {
                div { class: "lp-empty", role: "alert",
                    p { class: "lp-empty-title", "Shared document not found" }
                    p { class: "lp-muted", "It may belong to another account, or it may no longer be available." }
                }
            } else {
                match view(if ctx_changed { None } else { fresh }) {
                    View::Wait => rsx! { p { class: "lp-muted", "Opening shared document…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(href) => rsx! {
                        div { class: "lp-card", role: "status",
                            p { "Your shared document is ready." }
                            a { href: "{href}", "Open shared document" }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LegalEnroll(
    port: Arc<dyn LegalPortalPort>,
    token: String,
    central_enrollment_href: Option<String>,
) -> Element {
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut intent = use_signal(|| None::<EnrollInput>);
    let mut notice = use_signal(String::new);
    let mut problem = use_signal(String::new);
    let mut live_ctx = use_signal(|| (port.clone(), token.clone()));
    let mut seq = use_signal(|| 0u64);
    let result = use_resource(move || {
        async move {
            let g = *seq.peek();
            let want = intent.read().clone();
            let out = match want {
                Some(input) => {
                    let (p, _) = live_ctx.read().clone();
                    p.enroll(&input).await.map(Some)
                }
                None => Ok(None),
            };
            (g, out)
        }
    });
    use_effect(move || {
        let Some(want) = intent.read().clone() else {
            return;
        };
        let got = result.read();
        if result.pending() {
            return;
        }
        match tagged((*got).as_ref(), *seq.read()) {
            Some(Ok(Some(_))) => {
                notice.set(
                    "Check your invited email address to verify the account and return to the portal."
                        .to_owned(),
                );
                problem.set(String::new());
                let current_pw = password.read().clone();
                if pw_unchanged(&current_pw, &want.password) {
                    password.set(String::new());
                }
                intent.set(None);
            }
            Some(Ok(None)) => {
                intent.set(None);
            }
            Some(Err(error)) => {
                notice.set(String::new());
                problem.set(enroll_error_line(error));
                intent.set(None);
            }
            None => {}
        }
    });
    let ctx_changed = {
        let cur = live_ctx.peek();
        !Arc::ptr_eq(&cur.0, &port) || cur.1.as_str() != token.as_str()
    };
    if ctx_changed {
        live_ctx.set((port.clone(), token.clone()));
        let g = *seq.peek();
        seq.set(g + 1);
        clear_resource(result);
        intent.set(None);
        name.set(String::new());
        password.set(String::new());
        notice.set(String::new());
        problem.set(String::new());
    }
    if let Some(base) = &central_enrollment_href {
        let href = central_enroll_href(base, &token);
        return rsx! {
            div { class: "lp-root",
                style { "{CSS}" }
                {head_meta()}
                div { class: "lp-head",
                    h1 { class: "lp-title", "Accept your Legal invitation" }
                    p { class: "lp-muted", "Continue on ERPX Account to create and verify the exact invited account. Your document is opened separately through its original invitation policy." }
                }
                match &href {
                    Some(target) => rsx! {
                        a { href: "{target}", class: "lp-btn lp-btn-ghost", "Continue on ERPX Account" }
                    },
                    None => rsx! {
                        a { class: "lp-btn lp-btn-ghost", aria_disabled: "true", "Continue on ERPX Account" }
                        p { class: "lp-muted", "Open the complete invitation link from your email." }
                    },
                }
            }
        };
    }
    let token_submit = token.clone();
    let submit = Callback::new(move |_: MouseEvent| {
        if intent.read().is_some() {
            return;
        }
        let input = EnrollInput {
            token: token_submit.clone(),
            name: name.read().clone(),
            password: password.read().clone(),
        };
        if !enroll_ready(&input.token, &input.name, &input.password) {
            return;
        }
        notice.set(String::new());
        problem.set(String::new());
        intent.set(Some(input));
        let mut r = result;
        r.restart();
    });
    let saving = intent.read().is_some();
    let name_now = name.read().clone();
    let password_now = password.read().clone();
    let notice_now = notice.read().clone();
    let problem_now = problem.read().clone();
    let ready_now = enroll_ready(&token, &name_now, &password_now);
    rsx! {
        div { class: "lp-root",
            style { "{CSS}" }
            {head_meta()}
            div { class: "lp-head",
                h1 { class: "lp-title", "Accept your Legal invitation" }
                p { class: "lp-muted", "Create an account for the email address that received this invitation. Verify that email before opening shared documents." }
            }
            if !problem_now.is_empty() {
                p { class: "lp-error", role: "alert", "{problem_now}" }
            }
            if !notice_now.is_empty() {
                div { class: "lp-notice", role: "status",
                    p { "{notice_now}" }
                }
            } else if token.is_empty() {
                p { class: "lp-muted", role: "status", "Open the complete invitation link from your email." }
            }
            div { class: "lp-field",
                label { r#for: "lp-enroll-name", "Your name" }
                input {
                    id: "lp-enroll-name",
                    class: "lp-input",
                    r#type: "text",
                    autocomplete: "name",
                    maxlength: "100",
                    value: "{name_now}",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "lp-field",
                label { r#for: "lp-enroll-password", "Choose a password" }
                input {
                    id: "lp-enroll-password",
                    class: "lp-input",
                    r#type: "password",
                    autocomplete: "new-password",
                    minlength: "12",
                    maxlength: "200",
                    value: "{password_now}",
                    oninput: move |evt| password.set(evt.value()),
                }
            }
            div { class: "lp-actions",
                button {
                    class: "lp-btn lp-btn-ghost",
                    disabled: saving || !ready_now,
                    onclick: submit,
                    "Create invited account and send verification"
                }
            }
            a { href: "/login", "Already have an ERPX account? Sign in and open the portal link in your invitation." }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalHomePreselected(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
) -> Element {
    portal_home(port, holding_slug, share)
}

fn portal_home(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
) -> Element {
    let mut live_ctx = use_signal(|| (port.clone(), holding_slug.clone()));
    let mut seq = use_signal(|| 0u64);
    let home = use_resource(move || {
        async move {
            let (p, slug) = live_ctx.read().clone();
            let g = *seq.peek();
            let out = if slug_ready(&slug) {
                p.snapshot(None).await
            } else {
                Err(LegalPortalError::NotFound)
            };
            (g, out)
        }
    });
    let mut seen_share = use_signal(|| share.clone());
    let mut picked = use_signal(|| share.clone());
    let record = use_resource(move || {
        async move {
            let (p, slug) = live_ctx.read().clone();
            let g = *seq.peek();
            let want_id = picked.read().clone();
            let out = match want_id.clone() {
                Some(id) if continue_ready(&id) && slug_ready(&slug) => {
                    p.snapshot(Some(&id)).await.map(Some)
                }
                Some(_) => Err(LegalPortalError::NotFound),
                None => Ok(None),
            };
            (g, want_id, out)
        }
    });
    let mut pref = use_signal(|| None::<PortalPreference>);
    let mut pin_intent = use_signal(|| None::<PreferenceInput>);
    let mut pin_notice = use_signal(String::new);
    let mut pin_error = use_signal(String::new);
    let saved = use_resource(move || {
        async move {
            let want = pin_intent.read().clone();
            match want {
                Some(input) => {
                    let (p, _) = live_ctx.read().clone();
                    p.save_preferences(&input).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        let got = home.read();
        let fresh = match tagged((*got).as_ref(), *seq.read()) {
            Some(Ok(snapshot)) => Some(snapshot.preferences.clone()),
            _ => None,
        };
        if let Some(fresh) = fresh {
            let cur_version = pref.read().as_ref().map(|cur| cur.version);
            if cur_version.is_none_or(|version| fresh.version > version) {
                pref.set(Some(fresh));
            }
        }
    });
    use_effect(move || {
        let got = record.read();
        let want_now = picked.read().clone();
        let fresh = match tagged_pick((*got).as_ref(), *seq.read(), &want_now) {
            Some(Ok(Some(snapshot))) => Some(snapshot.preferences.clone()),
            _ => None,
        };
        if let Some(fresh) = fresh {
            let cur_version = pref.read().as_ref().map(|cur| cur.version);
            if cur_version.is_none_or(|version| fresh.version > version) {
                pref.set(Some(fresh));
            }
        }
    });
    use_effect(move || {
        if pin_intent.read().is_none() {
            return;
        }
        let got_saved = saved.read();
        if saved.pending() {
            return;
        }
        match &*got_saved {
            Some(Ok(Some(done))) => {
                pref.set(Some(done.clone()));
                pin_notice.set("Shortcuts saved.".to_owned());
                pin_error.set(String::new());
                pin_intent.set(None);
            }
            Some(Ok(None)) => {
                pin_intent.set(None);
            }
            Some(Err(LegalPortalError::Conflict(_))) => {
                pin_intent.set(None);
                pin_notice
                    .set("Your shortcuts changed elsewhere. Review the latest order.".to_owned());
                pin_error.set(String::new());
                let mut h = home;
                h.restart();
            }
            Some(Err(error)) => {
                pin_error.set(error_line(error));
                pin_intent.set(None);
            }
            None => {}
        }
    });
    let mut draft = use_signal(|| false);
    let mut leave = use_signal(|| None::<Leave>);
    let mut leave_focus = use_signal(|| 0usize);
    let ctx_changed = {
        let cur = live_ctx.peek();
        !Arc::ptr_eq(&cur.0, &port) || cur.1.as_str() != holding_slug.as_str()
    };
    if ctx_changed {
        live_ctx.set((port.clone(), holding_slug.clone()));
        let g = *seq.peek();
        seq.set(g + 1);
        clear_resource(home);
        clear_resource(record);
        clear_resource(saved);
        seen_share.set(share.clone());
        picked.set(share.clone());
        pref.set(None);
        pin_intent.set(None);
        pin_notice.set(String::new());
        pin_error.set(String::new());
        draft.set(false);
        leave.set(None);
    }
    if *seen_share.peek() != share {
        seen_share.set(share.clone());
        picked.set(share.clone());
    }
    let ask_leave = Callback::new(move |target: Leave| {
        leave_focus.set(0);
        leave.set(Some(target));
    });
    let stay = Callback::new(move |_: ()| leave.set(None));
    let go = Callback::new(move |_: ()| {
        match leave.read().clone() {
            Some(Leave::Share(id)) => picked.set(Some(id)),
            Some(Leave::Href(href)) => leave_href(&href),
            None => {}
        }
        leave.set(None);
    });
    let open = Callback::new(move |id: String| {
        if needs_leave_confirm(*draft.read(), picked.read().as_deref(), &id) {
            leave_focus.set(0);
            leave.set(Some(Leave::Share(id)));
        } else {
            picked.set(Some(id));
        }
    });
    let toggle = Callback::new(move |id: String| {
        if pin_intent.read().is_some() {
            return;
        }
        let Some(cur) = pref.read().clone() else {
            return;
        };
        let Some(next) = toggle_pin(&cur.pinned_ids, &id) else {
            return;
        };
        pin_error.set(String::new());
        pin_notice.set(String::new());
        pin_intent.set(Some(PreferenceInput {
            pinned_ids: Some(next),
            expected_version: cur.version,
        }));
        let mut s = saved;
        s.restart();
    });
    let reorder = Callback::new(move |(id, up): (String, bool)| {
        if pin_intent.read().is_some() {
            return;
        }
        let Some(cur) = pref.read().clone() else {
            return;
        };
        let Some(next) = move_pin(&cur.pinned_ids, &id, up) else {
            return;
        };
        pin_error.set(String::new());
        pin_notice.set(String::new());
        pin_intent.set(Some(PreferenceInput {
            pinned_ids: Some(next),
            expected_version: cur.version,
        }));
        let mut s = saved;
        s.restart();
    });
    let move_up = Callback::new(move |id: String| reorder.call((id, true)));
    let move_down = Callback::new(move |id: String| reorder.call((id, false)));
    let pin_saving = pin_intent.read().is_some();
    let got = home.read();
    let fresh_home = tagged((*got).as_ref(), *seq.read());
    let retry_home = Callback::new(move |_: ()| {
        let mut h = home;
        h.restart();
    });
    let want = picked.read().clone();
    let got_record = record.read();
    let fresh_record = tagged_pick((*got_record).as_ref(), *seq.read(), &want);
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_both = Callback::new(move |_: ()| {
        let mut h = home;
        h.restart();
        let mut r = record;
        r.restart();
    });
    let slug_now = holding_slug.clone();
    let pref_now = pref.read().clone();
    let pin_notice_now = pin_notice.read().clone();
    let pin_error_now = pin_error.read().clone();
    if !slug_ready(&holding_slug) {
        return rsx! {
            div { class: "lp-root",
                style { "{CSS}" }
                {head_meta()}
                {not_found()}
            }
        };
    }
    rsx! {
        div { class: "lp-root", id: "legal-portal-content",
            style { "{CSS}" }
            {head_meta()}
            a { class: "lp-skip", href: "#legal-portal-content", "Skip to shared documents" }
            {head("Legal portal", &holding_slug)}
            p { class: "lp-muted", "Only document versions explicitly shared with your account appear here." }
            match view(if ctx_changed { None } else { fresh_home }) {
                View::Wait => rsx! { p { class: "lp-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_home),
                View::Ready(snapshot) => rsx! {
                    {home_block(snapshot, &slug_now, want.clone(), open, pref_now.as_ref().unwrap_or(&snapshot.preferences), pin_saving, pin_notice_now, pin_error_now, toggle, move_up, move_down, draft, ask_leave)}
                    match (&want, fresh_record) {
                        (Some(id), Some(Ok(Some(picked_snapshot))))
                            if picked_snapshot
                                .detail
                                .as_ref()
                                .is_some_and(|detail| detail_matches(detail, id)) =>
                        {
                            let detail_scope = scope_or(
                                &picked_snapshot.command_scope,
                                &snapshot.command_scope,
                            )
                            .to_owned();
                            match &picked_snapshot.detail {
                                Some(detail) => detail_block(port.clone(), detail, &detail_scope, retry_both, None, draft, ask_leave),
                                None => not_found(),
                            }
                        }
                        (Some(_), Some(Ok(Some(picked_snapshot))))
                            if picked_snapshot.detail.is_none() =>
                        {
                            not_found()
                        }
                        (Some(_), Some(Ok(Some(_)))) => rsx! {
                            p { class: "lp-error", role: "alert", "The shared-document source changed." }
                        },
                        (Some(_), Some(Ok(None))) => not_found(),
                        (Some(_), Some(Err(LegalPortalError::NotFound))) => not_found(),
                        (Some(_), Some(Err(error))) => fail_block(error, retry_record),
                        (Some(_), None) => rsx! { p { class: "lp-muted", "Opening shared document…" } },
                        (None, _) => rsx! {},
                    }
                },
            }
            if leave.read().is_some() {
                { leave_dialog(stay, go, leave_focus) }
            }
        }
    }
}

fn home_block(
    snapshot: &Snapshot,
    slug: &str,
    _want: Option<String>,
    open: Callback<String>,
    preference: &PortalPreference,
    saving: bool,
    notice: String,
    error: String,
    toggle: Callback<String>,
    move_up: Callback<String>,
    move_down: Callback<String>,
    draft: Signal<bool>,
    leave: Callback<Leave>,
) -> Element {
    let rows = share_rows(&snapshot.shares);
    let rail = pinned_first(&snapshot.shares, preference);
    let items = quick_items(slug, &rail);
    rsx! {
        section { class: "lp-card", aria_label: "Shared documents",
            if !error.is_empty() {
                p { class: "lp-error", role: "alert", "{error}" }
            }
            if !notice.is_empty() {
                p { class: "lp-meta", role: "status", "{notice}" }
            }
            if rows.is_empty() {
                p { class: "lp-muted", "No documents have been shared with this verified account." }
            }
            div { class: "lp-list",
                for row in rows {
                    {
                        let open_id = row.id.clone();
                        let pin_share = row.id.clone();
                        let move_up_share = row.id.clone();
                        let move_down_share = row.id.clone();
                        let pressed = preference
                            .pinned_ids
                            .as_ref()
                            .is_some_and(|list| list.contains(&pin_id(&row.id)));
                        let can_toggle = toggle_pin(&preference.pinned_ids, &row.id).is_some();
                        let can_up = move_pin(&preference.pinned_ids, &row.id, true).is_some();
                        let can_down = move_pin(&preference.pinned_ids, &row.id, false).is_some();
                        let pin_label = if pressed {
                            format!("Unpin {}", row.title)
                        } else {
                            format!("Pin {}", row.title)
                        };
                        rsx! {
                            div { class: "lp-rowbox",
                                button {
                                    class: "lp-btn lp-row",
                                    onclick: move |_| open.call(open_id.clone()),
                                    span { "{row.title} · {row.sub}" }
                                    span { class: "lp-meta", "Access expires {expiry_text(row.expires_at)}" }
                                }
                                button {
                                    class: "lp-btn lp-btn-ghost lp-pin",
                                    disabled: saving || !can_toggle,
                                    aria_pressed: if pressed { "true" } else { "false" },
                                    aria_label: "{pin_label}",
                                    onclick: move |_| toggle.call(pin_share.clone()),
                                    if pressed { "Unpin" } else { "Pin" }
                                }
                                if pressed {
                                    button {
                                        class: "lp-btn lp-btn-ghost lp-pin",
                                        disabled: saving || !can_up,
                                        aria_label: "Move up: {row.title}",
                                        onclick: move |_| move_up.call(move_up_share.clone()),
                                        "Move up"
                                    }
                                    button {
                                        class: "lp-btn lp-btn-ghost lp-pin",
                                        disabled: saving || !can_down,
                                        aria_label: "Move down: {row.title}",
                                        onclick: move |_| move_down.call(move_down_share.clone()),
                                        "Move down"
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !snapshot.shares.is_empty() {
                p { class: "lp-meta", "Pin a document to keep it first in quick access. Use Move up and Move down to arrange pinned shortcuts." }
            }
            if !items.is_empty() {
                div { class: "lp-list", aria_label: "Quick access",
                    for item in items {
                        {
                            let guard_href = item.href.clone();
                            let guard_draft = draft;
                            let guard_leave = leave;
                            rsx! {
                                a {
                                    href: "{item.href}",
                                    onclick: move |evt| {
                                        if cfg!(target_arch = "wasm32")
                                            && let Some(target) =
                                                guarded_leave(*guard_draft.read(), &guard_href)
                                        {
                                            evt.prevent_default();
                                            guard_leave.call(target);
                                        }
                                    },
                                    "{item.title} · {item.description}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{
        Intent, LEAVE_IDS, Leave, billing_is_dirty, can_decline, can_download, can_sign,
        can_view_billing, draft_dirty, enroll_error_line, guarded_leave, intent_stale, move_pin,
        needs_leave_confirm,
        RecoverSeen, new_billing, page_meta, pending_matches, pin_id, pw_unchanged, recover_file,
        recovered_comment, sent_billing_unchanged, sent_comment_unchanged, slug_ready, tagged,
        tagged_pick, trap_next,
    };
    use crate::port::LegalPortalError;
    use crate::port::{
        BillingInput, BillingRow, CommentRow, CommandSource, DocSummary, EnvelopeRow,
        PendingAction, PendingKind, PortalCommandInput, PortalPurchase, ShareDetail, UploadFile,
    };

    #[test]
    fn draft_dirty_mirrors_legacy_truthiness() {
        assert!(!draft_dirty("", false, false, false));
        assert!(draft_dirty("x", false, false, false));
        assert!(draft_dirty(" ", false, false, false));
        assert!(draft_dirty("", true, false, false));
        assert!(draft_dirty("", false, true, false));
        assert!(draft_dirty("", false, false, true));
    }

    #[test]
    fn billing_is_dirty_mirrors_empty_billing() {
        assert!(!billing_is_dirty("time", "", "0", "0", ""));
        assert!(billing_is_dirty("fee", "", "0", "0", ""));
        assert!(billing_is_dirty("time", "x", "0", "0", ""));
        assert!(billing_is_dirty("time", "", "1", "0", ""));
        assert!(billing_is_dirty("time", "", "0", "1", ""));
        assert!(billing_is_dirty("time", "", "0", "0", "x"));
    }

    #[test]
    fn guarded_leave_only_when_dirty() {
        assert!(matches!(
            guarded_leave(true, "/security"),
            Some(Leave::Href(href)) if href == "/security"
        ));
        assert!(guarded_leave(false, "/security").is_none());
    }

    #[test]
    fn slug_ready_mirrors_the_launch_slug_rule() {
        assert!(slug_ready("acme"));
        assert!(slug_ready("acme-1_x"));
        assert!(!slug_ready(""));
        assert!(!slug_ready("enroll"));
        assert!(!slug_ready("continue"));
        assert!(!slug_ready("ac/me"));
        assert!(!slug_ready("ac me"));
        assert!(!slug_ready("ACME"));
        assert!(slug_ready(&"a".repeat(128)));
        assert!(!slug_ready(&"a".repeat(129)));
    }

    #[test]
    fn page_meta_matches_the_legacy_layout_metadata() {
        assert_eq!(
            page_meta(),
            (
                "ERPX · Work connected",
                "A calm, connected workplace for enterprise operations.",
                "noindex, nofollow",
            )
        );
    }

    #[test]
    fn needs_leave_confirm_only_for_dirty_switch() {
        assert!(!needs_leave_confirm(false, Some("s1"), "s2"));
        assert!(!needs_leave_confirm(true, Some("s1"), "s1"));
        assert!(needs_leave_confirm(true, Some("s1"), "s2"));
        assert!(needs_leave_confirm(true, None, "s1"));
    }

    #[test]
    fn move_pin_swaps_neighbours_and_stops_at_ends() {
        let pins = Some(vec![pin_id("s1"), pin_id("s2"), pin_id("s3")]);
        assert_eq!(
            move_pin(&pins, "s2", true),
            Some(vec![pin_id("s2"), pin_id("s1"), pin_id("s3")])
        );
        assert_eq!(
            move_pin(&pins, "s2", false),
            Some(vec![pin_id("s1"), pin_id("s3"), pin_id("s2")])
        );
        assert_eq!(move_pin(&pins, "s1", true), None);
        assert_eq!(move_pin(&pins, "s3", false), None);
        assert_eq!(move_pin(&pins, "missing", true), None);
        assert_eq!(move_pin(&None, "s1", true), None);
        assert_eq!(move_pin(&Some(vec![pin_id("s1")]), "s1", false), None);
    }

    fn denied_detail(history: Option<bool>) -> ShareDetail {
        ShareDetail {
            share_id: "s1".to_owned(),
            kind: "counsel".to_owned(),
            doc: DocSummary {
                name: "NDA draft".to_owned(),
                body: "Body text".to_owned(),
                version: 2,
                checksum: "sum1".to_owned(),
            },
            comments: Vec::new(),
            envelopes: vec![EnvelopeRow {
                id: "e1".to_owned(),
                state: "sent".to_owned(),
                consent: "I agree".to_owned(),
                signer_state: "pending".to_owned(),
                expires_at: 1_800_000_000_000,
            }],
            billing: vec![BillingRow {
                id: "b1".to_owned(),
                title: "Review".to_owned(),
                state: "draft".to_owned(),
                minutes: "30".to_owned(),
                amount: "500".to_owned(),
            }],
            signing_enabled: true,
            purchase: history.map(|history| PortalPurchase {
                settle_existing: true,
                history,
                revision: "rev-1".to_owned(),
            }),
        }
    }

    #[test]
    fn billing_rows_visible_for_authorized_counsel_regardless_of_purchase_flags() {
        assert!(can_view_billing(&denied_detail(Some(false))));
        assert!(can_view_billing(&denied_detail(Some(true))));
        assert!(can_view_billing(&denied_detail(None)));
        let mut denied = denied_detail(Some(false));
        if let Some(purchase) = &mut denied.purchase {
            purchase.settle_existing = false;
        }
        assert!(can_view_billing(&denied));
        let mut request = denied_detail(Some(true));
        request.kind = "request".to_owned();
        assert!(!can_view_billing(&request));
    }

    #[test]
    fn download_denied_for_stale_share_or_scope() {
        let detail = denied_detail(Some(true));
        let scope = "a".repeat(64);
        assert!(can_download(&detail, "s1", &scope));
        assert!(!can_download(&detail, "s2", &scope));
        assert!(!can_download(&detail, "s1", "stale-scope"));
        assert!(!can_download(&detail, "s1", &"A".repeat(64)));
        assert!(!can_download(&detail, "s1", ""));
        assert!(!can_download(&detail, "", &scope));
    }

    #[test]
    fn enroll_denied_shows_invitation_message_not_shared_document() {
        assert_eq!(
            enroll_error_line(&LegalPortalError::NotFound),
            "Invitation expired or unavailable."
        );
        assert_eq!(
            enroll_error_line(&LegalPortalError::Unauthorized),
            "Unable to complete enrollment. Try again."
        );
        assert_eq!(
            enroll_error_line(&LegalPortalError::Forbidden(
                "Continue invitation enrollment on ERPX Account.".to_owned()
            )),
            "Continue invitation enrollment on ERPX Account."
        );
        assert_eq!(
            enroll_error_line(&LegalPortalError::Conflict("already accepted".to_owned())),
            "already accepted"
        );
        assert_eq!(
            enroll_error_line(&LegalPortalError::Invalid("bad name".to_owned())),
            "bad name"
        );
        assert_eq!(
            enroll_error_line(&LegalPortalError::Unavailable(
                "Unable to complete enrollment. Try again.".to_owned()
            )),
            "Unable to complete enrollment. Try again."
        );
    }

    #[test]
    fn enroll_pw_cleared_only_when_field_matches_submitted() {
        assert!(pw_unchanged("correct horse battery", "correct horse battery"));
        assert!(!pw_unchanged("edited mid-flight", "correct horse battery"));
        assert!(!pw_unchanged("", "correct horse battery"));
    }

    #[test]
    fn sent_fields_clear_only_when_unchanged() {
        let comment = PortalCommandInput::comment("hello".to_owned());
        assert!(sent_comment_unchanged(&comment, "hello"));
        assert!(!sent_comment_unchanged(&comment, "edited"));
        assert!(!sent_comment_unchanged(&comment, ""));
        assert!(!sent_comment_unchanged(&PortalCommandInput::accept(), ""));
        let billing = BillingInput {
            entry_type: "time".to_owned(),
            description: "Work done".to_owned(),
            minutes: "30".to_owned(),
            amount: "0".to_owned(),
            evidence: "Timesheet".to_owned(),
        };
        let sent = PortalCommandInput::billing(billing.clone());
        assert!(sent_billing_unchanged(&sent, &billing));
        let mut edited = billing.clone();
        edited.minutes = "31".to_owned();
        assert!(!sent_billing_unchanged(&sent, &edited));
        assert!(!sent_billing_unchanged(&comment, &billing));
    }

    #[test]
    fn recover_file_only_for_upload_and_recovered_rows_match() {
        let file = UploadFile {
            name: "x.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(vec![1]),
        };
        assert_eq!(
            recover_file(PendingKind::Command, Some(file.clone())),
            None
        );
        assert_eq!(
            recover_file(PendingKind::Upload, Some(file.clone())),
            Some(file)
        );
        assert_eq!(recover_file(PendingKind::Upload, None), None);
        let comments = vec![CommentRow {
            body: "hello".to_owned(),
            created_at: 1,
        }];
        assert!(recovered_comment("hello", &comments));
        assert!(!recovered_comment("edited", &comments));
        assert!(!recovered_comment("", &comments));
        let rows = vec![
            BillingRow {
                id: "b1".to_owned(),
                title: "Work done".to_owned(),
                state: "draft".to_owned(),
                minutes: "30".to_owned(),
                amount: "0".to_owned(),
            },
            BillingRow {
                id: "b0".to_owned(),
                title: "Work done".to_owned(),
                state: "draft".to_owned(),
                minutes: "30".to_owned(),
                amount: "0".to_owned(),
            },
        ];
        let fresh = new_billing(&rows, &["b0".to_owned()]);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].id, "b1");
        assert!(new_billing(&rows, &["b0".to_owned(), "b1".to_owned()]).is_empty());
        let reversed: Vec<BillingRow> = rows.iter().rev().cloned().collect();
        let fresh_reversed = new_billing(&reversed, &["b0".to_owned()]);
        assert_eq!(fresh_reversed.len(), 1);
        assert_eq!(fresh_reversed[0].id, "b1");
        assert_eq!(new_billing(&rows, &[]).len(), 2);
    }

    #[test]
    fn pending_and_intent_match_only_originating_share() {
        let pending = |share_id: &str| {
            Some(PendingAction {
                kind: PendingKind::Command,
                share_id: share_id.to_owned(),
                needs_file: false,
                name: None,
            })
        };
        assert!(pending_matches(&pending("s1"), "s1"));
        assert!(!pending_matches(&pending("s1"), "s2"));
        assert!(!pending_matches(&None, "s1"));
        assert!(!pending_matches(&pending("s1"), ""));

        let detail = denied_detail(Some(true));
        let source = CommandSource::of(&detail);
        let command = Intent::Command {
            source: source.clone(),
            input: PortalCommandInput::accept(),
        };
        assert!(!intent_stale(&command, "s1"));
        assert!(intent_stale(&command, "s2"));

        let upload = Intent::Upload {
            source,
            file: UploadFile {
                name: "x.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
                bytes: Arc::new(vec![1]),
            },
        };
        assert!(!intent_stale(&upload, "s1"));
        assert!(intent_stale(&upload, "s2"));

        let recover = Intent::Recover {
            share_id: "s1".to_owned(),
            file: None,
            kind: PendingKind::Command,
            seen: RecoverSeen {
                draft: String::new(),
                comments: Some(0),
                billing: Some(vec!["b0".to_owned()]),
            },
        };
        assert!(!intent_stale(&recover, "s1"));
        assert!(intent_stale(&recover, "s2"));
        assert!(intent_stale(&recover, ""));
    }

    #[test]
    fn leave_trap_next_cycles_and_recovers_from_stale_index() {
        assert_eq!(trap_next(0, 2, false), 1);
        assert_eq!(trap_next(1, 2, false), 0);
        assert_eq!(trap_next(0, 2, true), 1);
        assert_eq!(trap_next(1, 2, true), 0);
        assert_eq!(trap_next(0, 0, false), 0);
        assert_eq!(trap_next(0, 0, true), 0);
        assert_eq!(trap_next(0, 1, false), 0);
        assert_eq!(trap_next(0, 1, true), 0);
        assert_eq!(trap_next(9, 2, false), 0);
        assert_eq!(trap_next(9, 2, true), 1);
    }

    #[test]
    fn leave_trap_cycles_through_dialog_targets() {
        let mut current = 0;
        for _ in 0..LEAVE_IDS.len() * 2 {
            current = trap_next(current, LEAVE_IDS.len(), false);
            assert!(current < LEAVE_IDS.len());
        }
        assert_eq!(current, 0);
        for _ in 0..LEAVE_IDS.len() * 2 {
            current = trap_next(current, LEAVE_IDS.len(), true);
            assert!(current < LEAVE_IDS.len());
        }
        assert_eq!(current, 0);
    }

    #[test]
    fn signing_stays_fail_closed_without_owner_contract() {
        let mut detail = denied_detail(Some(true));
        let sent = detail.envelopes[0].clone();
        assert!(detail.signing_enabled);
        assert!(!can_sign(&detail, &sent));
        assert!(!can_decline(&detail, &sent));
        detail.signing_enabled = false;
        assert!(!can_sign(&detail, &sent));
        assert!(!can_decline(&detail, &sent));
        detail.signing_enabled = true;
        let mut no_consent = sent.clone();
        no_consent.consent = String::new();
        assert!(!can_sign(&detail, &no_consent));
        assert!(!can_decline(&detail, &no_consent));
        let mut viewed = sent.clone();
        viewed.signer_state = "viewed".to_owned();
        assert!(!can_sign(&detail, &viewed));
        assert!(!can_decline(&detail, &viewed));
        let mut completed = sent;
        completed.state = "completed".to_owned();
        assert!(!can_sign(&detail, &completed));
        assert!(!can_decline(&detail, &completed));
    }

    #[test]
    fn stale_tagged_fetch_rejected_for_data_and_error() {
        let data: Option<(u64, Result<i32, LegalPortalError>)> = Some((1, Ok(7)));
        assert!(matches!(tagged(data.as_ref(), 1), Some(Ok(7))));
        assert!(tagged(data.as_ref(), 2).is_none());
        let problem: Option<(u64, Result<i32, LegalPortalError>)> =
            Some((1, Err(LegalPortalError::NotFound)));
        assert!(matches!(
            tagged(problem.as_ref(), 1),
            Some(Err(LegalPortalError::NotFound))
        ));
        assert!(tagged(problem.as_ref(), 2).is_none());
        let none: Option<&(u64, Result<i32, LegalPortalError>)> = None;
        assert!(tagged(none, 1).is_none());
    }

    #[test]
    fn stale_picked_fetch_rejected_until_selection_matches() {
        let got: Option<(u64, Option<String>, Result<i32, LegalPortalError>)> =
            Some((1, Some("s1".to_owned()), Ok(7)));
        let same = Some("s1".to_owned());
        let other = Some("s2".to_owned());
        assert!(matches!(tagged_pick(got.as_ref(), 1, &same), Some(Ok(7))));
        assert!(tagged_pick(got.as_ref(), 1, &other).is_none());
        assert!(tagged_pick(got.as_ref(), 1, &None).is_none());
        assert!(tagged_pick(got.as_ref(), 2, &same).is_none());
        let stale_err: Option<(u64, Option<String>, Result<i32, LegalPortalError>)> =
            Some((1, Some("s1".to_owned()), Err(LegalPortalError::NotFound)));
        assert!(matches!(
            tagged_pick(stale_err.as_ref(), 1, &same),
            Some(Err(LegalPortalError::NotFound))
        ));
        assert!(tagged_pick(stale_err.as_ref(), 2, &same).is_none());
        assert!(tagged_pick(stale_err.as_ref(), 1, &other).is_none());
    }
}
