use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::{Element, VirtualDom, use_signal};
use dioxus::signals::{ReadableExt, Signal, WritableExt};
use erpx_legal_portal_product_ui::port::{
    BillingRow, CommandAck, CommandSource, CommentRow, DocSummary, EnrollInput, EnvelopeRow, Fut,
    LegalPortalError, LegalPortalPort, PendingAction, PendingKind, PortalCommandInput,
    PortalPreference,
    PortalPurchase, PreferenceInput, Share, ShareDetail, Snapshot, UploadFile,
};
use erpx_legal_portal_product_ui::{
    Continue, LegalEnroll, LegalPortalEntry, LegalPortalLaunch, PortalHome, PortalHomePreselected,
    ShareRecord,
};

#[derive(Clone)]
struct H {
    port: Arc<dyn LegalPortalPort>,
    slug: String,
}

#[derive(Clone)]
struct HP {
    port: Arc<dyn LegalPortalPort>,
    slug: String,
    share: Option<String>,
}

#[derive(Clone)]
struct R {
    port: Arc<dyn LegalPortalPort>,
    slug: String,
    id: String,
}

#[derive(Clone)]
struct C {
    port: Arc<dyn LegalPortalPort>,
    slug: String,
    share: String,
}

#[derive(Clone)]
struct E {
    port: Arc<dyn LegalPortalPort>,
    token: String,
    central: Option<String>,
}

fn hp(port: Arc<dyn LegalPortalPort>) -> H {
    H {
        port,
        slug: "acme".to_owned(),
    }
}

fn hpp(port: Arc<dyn LegalPortalPort>, share: Option<&str>) -> HP {
    HP {
        port,
        slug: "acme".to_owned(),
        share: share.map(str::to_owned),
    }
}

fn rp(port: Arc<dyn LegalPortalPort>, id: &str) -> R {
    R {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn cp(port: Arc<dyn LegalPortalPort>, share: &str) -> C {
    C {
        port,
        slug: "acme".to_owned(),
        share: share.to_owned(),
    }
}

fn ep(port: Arc<dyn LegalPortalPort>, token: &str) -> E {
    E {
        port,
        token: token.to_owned(),
        central: None,
    }
}

fn ec(port: Arc<dyn LegalPortalPort>, token: &str) -> E {
    E {
        port,
        token: token.to_owned(),
        central: Some("https://account.example".to_owned()),
    }
}

fn home(p: H) -> Element {
    PortalHome(p.port, p.slug)
}

fn home_picked(p: HP) -> Element {
    PortalHomePreselected(p.port, p.slug, p.share)
}

fn record(p: R) -> Element {
    ShareRecord(p.port, p.slug, p.id, "a".repeat(64))
}

fn cont(p: C) -> Element {
    Continue(p.port, p.slug, p.share)
}

fn enroll(p: E) -> Element {
    LegalEnroll(p.port, p.token, p.central)
}

#[derive(Clone)]
struct EntryHost {
    host_key: Option<String>,
}

#[derive(Clone)]
struct Launch {
    host_key: Option<String>,
    next: Option<String>,
}

fn entry_host(host_key: Option<&str>) -> EntryHost {
    EntryHost {
        host_key: host_key.map(str::to_owned),
    }
}

fn launch(host_key: Option<&str>, next: Option<&str>) -> Launch {
    Launch {
        host_key: host_key.map(str::to_owned),
        next: next.map(str::to_owned),
    }
}

fn entry(p: EntryHost) -> Element {
    LegalPortalEntry(p.host_key)
}

fn launch_screen(p: Launch) -> Element {
    LegalPortalLaunch(p.host_key, p.next)
}

fn text(m: &Mutations) -> String {
    let mut s = String::new();
    for e in &m.edits {
        match e {
            Mutation::CreateText { value } | Mutation::SetText { value }
                if value.len() <= 512 =>
            {
                s.push_str(value);
                s.push('\n');
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } if value.len() <= 512 => {
                s.push_str(value);
                s.push('\n');
            }
            _ => {}
        }
    }
    s
}

fn settle(dom: &mut VirtualDom) -> String {
    let mut s = text(&dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        s.push_str(&text(&mutations));
        if done {
            break;
        }
    }
    s
}

fn disabled_count(m: &Mutations) -> usize {
    m.edits
        .iter()
        .filter(|e| {
            matches!(
                e,
                Mutation::SetAttribute {
                    name,
                    value: AttributeValue::Bool(true),
                    ..
                } if name == "disabled"
            )
        })
        .count()
}

fn settle_disabled(dom: &mut VirtualDom) -> usize {
    let mut n = disabled_count(&dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        n += disabled_count(&mutations);
        if done {
            break;
        }
    }
    n
}

fn sh(id: &str, name: &str, version: i64) -> Share {
    Share {
        id: id.to_owned(),
        document_id: format!("doc-{id}"),
        expires_at: 1_800_000_000_000,
        user_id: None,
        name: name.to_owned(),
        version,
        checksum: format!("sum-{id}"),
    }
}

fn counsel() -> ShareDetail {
    ShareDetail {
        share_id: "s1".to_owned(),
        kind: "counsel".to_owned(),
        doc: DocSummary {
            name: "NDA draft".to_owned(),
            body: "Body text".to_owned(),
            version: 2,
            checksum: "sum1".to_owned(),
        },
        comments: vec![CommentRow {
            body: "Please review".to_owned(),
            created_at: 1_700_000_000_000,
        }],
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
        signing_enabled: false,
        purchase: None,
    }
}

fn request() -> ShareDetail {
    ShareDetail {
        share_id: "s2".to_owned(),
        kind: "request".to_owned(),
        doc: DocSummary {
            name: "MSA exhibit".to_owned(),
            body: "Request body".to_owned(),
            version: 3,
            checksum: "sum2".to_owned(),
        },
        comments: Vec::new(),
        envelopes: Vec::new(),
        billing: Vec::new(),
        signing_enabled: false,
        purchase: None,
    }
}

fn named_detail(name: &str) -> ShareDetail {
    let mut detail = counsel();
    detail.doc.name = name.to_owned();
    detail
}

struct Fake {
    shares: Vec<Share>,
    details: Vec<ShareDetail>,
    fail: Option<LegalPortalError>,
    swap: bool,
    download_fail: bool,
    snap_picked: Arc<AtomicUsize>,
    snap_scope: String,
    snap_block: Arc<AtomicBool>,
    snap_wake: Arc<Mutex<Option<Waker>>>,
    cmd_calls: Arc<AtomicUsize>,
    cmd_scopes: Arc<Mutex<Vec<String>>>,
    cmd_err: Option<LegalPortalError>,
    cmd_block: Arc<AtomicBool>,
    cmd_wake: Arc<Mutex<Option<Waker>>>,
    pending_action: Option<PendingAction>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            shares: vec![sh("s1", "NDA draft", 2), sh("s2", "MSA exhibit", 3)],
            details: vec![counsel(), request()],
            fail: None,
            swap: false,
            download_fail: false,
            snap_picked: Arc::new(AtomicUsize::new(0)),
            snap_scope: "a".repeat(64),
            snap_block: Arc::new(AtomicBool::new(false)),
            snap_wake: Arc::new(Mutex::new(None)),
            cmd_calls: Arc::new(AtomicUsize::new(0)),
            cmd_scopes: Arc::new(Mutex::new(Vec::new())),
            cmd_err: None,
            cmd_block: Arc::new(AtomicBool::new(false)),
            cmd_wake: Arc::new(Mutex::new(None)),
            pending_action: None,
        }
    }

    fn empty() -> Self {
        Self {
            shares: Vec::new(),
            details: Vec::new(),
            fail: None,
            swap: false,
            download_fail: false,
            snap_picked: Arc::new(AtomicUsize::new(0)),
            snap_scope: "a".repeat(64),
            snap_block: Arc::new(AtomicBool::new(false)),
            snap_wake: Arc::new(Mutex::new(None)),
            cmd_calls: Arc::new(AtomicUsize::new(0)),
            cmd_scopes: Arc::new(Mutex::new(Vec::new())),
            cmd_err: None,
            cmd_block: Arc::new(AtomicBool::new(false)),
            cmd_wake: Arc::new(Mutex::new(None)),
            pending_action: None,
        }
    }

    fn gated_snap() -> Self {
        Self {
            snap_block: Arc::new(AtomicBool::new(true)),
            ..Self::sample()
        }
    }

    fn gated_cmd() -> Self {
        Self {
            cmd_block: Arc::new(AtomicBool::new(true)),
            ..Self::sample()
        }
    }

    fn unknown_outcome(share_id: &str) -> Self {
        Self {
            pending_action: Some(PendingAction {
                kind: PendingKind::Command,
                share_id: share_id.to_owned(),
                needs_file: false,
                name: None,
            }),
            ..Self::sample()
        }
    }

    fn signing_off() -> Self {
        let mut frozen = counsel();
        frozen.signing_enabled = false;
        Self {
            details: vec![frozen, request()],
            ..Self::sample()
        }
    }

    fn download_denied() -> Self {
        Self {
            download_fail: true,
            ..Self::sample()
        }
    }

    fn down() -> Self {
        Self {
            fail: Some(LegalPortalError::Unavailable(
                "legal store is down".to_owned(),
            )),
            ..Self::sample()
        }
    }

    fn unauthorized() -> Self {
        Self {
            fail: Some(LegalPortalError::Unauthorized),
            ..Self::sample()
        }
    }

    fn forbidden() -> Self {
        Self {
            fail: Some(LegalPortalError::Forbidden(
                "No access to this document.".to_owned(),
            )),
            ..Self::sample()
        }
    }

    fn mismatched() -> Self {
        Self {
            swap: true,
            ..Self::sample()
        }
    }

    fn denied() -> Self {
        let mut frozen = counsel();
        frozen.purchase = Some(PortalPurchase {
            settle_existing: false,
            history: false,
            revision: "rev-1".to_owned(),
        });
        Self {
            details: vec![frozen, request()],
            ..Self::sample()
        }
    }

    fn history_denied() -> Self {
        let mut frozen = counsel();
        frozen.purchase = Some(PortalPurchase {
            settle_existing: true,
            history: false,
            revision: "rev-1".to_owned(),
        });
        Self {
            details: vec![frozen, request()],
            ..Self::sample()
        }
    }

    fn request_with_billing() -> Self {
        let mut bloated = request();
        bloated.billing = vec![BillingRow {
            id: "b1".to_owned(),
            title: "Review".to_owned(),
            state: "draft".to_owned(),
            minutes: "30".to_owned(),
            amount: "500".to_owned(),
        }];
        Self {
            details: vec![counsel(), bloated],
            ..Self::sample()
        }
    }

    fn arc(self) -> Arc<dyn LegalPortalPort> {
        Arc::new(self)
    }

    fn ready<'a, T: std::marker::Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(e) => Err(e),
                None => Ok(value),
            }
        })
    }
}

fn prefs() -> PortalPreference {
    PortalPreference {
        pinned_ids: Some(vec!["share:s2".to_owned()]),
        version: 3,
    }
}

impl LegalPortalPort for Fake {
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>> {
        self.ready(self.shares.clone())
    }

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>> {
        if self.fail.is_none()
            && self.swap
            && self
                .details
                .iter()
                .any(|detail| detail.share_id != share_id)
        {
            return Box::pin(async {
                Err(LegalPortalError::Unavailable(
                    "share id mismatch in Legal portal response".to_owned(),
                ))
            });
        }
        let found = self
            .details
            .iter()
            .find(|detail| detail.share_id == share_id)
            .cloned();
        self.ready(found)
    }

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot> {
        if share_id.is_some() {
            self.snap_picked.fetch_add(1, Ordering::SeqCst);
        }
        let problem = if self.fail.is_some() {
            None
        } else if let Some(id) = share_id {
            if self.swap {
                Some(LegalPortalError::Unavailable(
                    "share id mismatch in Legal portal response".to_owned(),
                ))
            } else if self.details.iter().any(|detail| detail.share_id == id) {
                None
            } else {
                Some(LegalPortalError::NotFound)
            }
        } else {
            None
        };
        let snap = Snapshot {
            shares: self.shares.clone(),
            detail: if problem.is_some() {
                None
            } else {
                share_id.and_then(|id| {
                    self.details
                        .iter()
                        .find(|detail| detail.share_id == id)
                        .cloned()
                })
            },
            preferences: prefs(),
            command_scope: self.snap_scope.clone(),
        };
        if self.snap_block.load(Ordering::SeqCst) {
            let flag = self.snap_block.clone();
            let wake = self.snap_wake.clone();
            let fail = self.fail.clone();
            let problem = problem.clone();
            return Box::pin(async move {
                std::future::poll_fn(move |cx| {
                    if !flag.load(Ordering::SeqCst) {
                        Poll::Ready(())
                    } else {
                        *wake.lock().expect("wake lock") = Some(cx.waker().clone());
                        Poll::Pending
                    }
                })
                .await;
                match fail {
                    Some(e) => Err(e),
                    None => match problem {
                        Some(e) => Err(e),
                        None => Ok(snap),
                    },
                }
            });
        }
        if let Some(e) = problem {
            return Box::pin(async move { Err(e) });
        }
        self.ready(snap)
    }

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference> {
        self.ready(prefs())
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PreferenceInput,
    ) -> Fut<'a, PortalPreference> {
        let saved = PortalPreference {
            pinned_ids: input.pinned_ids.clone(),
            version: input.expected_version + 1,
        };
        self.ready(saved)
    }

    fn enroll<'a>(&'a self, _input: &'a EnrollInput) -> Fut<'a, ()> {
        self.ready(())
    }

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String> {
        self.ready(format!("/legal-portal/acme?share={share_id}"))
    }

    fn pending(&self, _scope: &str) -> Option<PendingAction> {
        self.pending_action.clone()
    }

    fn command<'a>(
        &'a self,
        _source: &'a CommandSource,
        scope: &'a str,
        _input: &'a PortalCommandInput,
    ) -> Fut<'a, CommandAck> {
        self.cmd_calls.fetch_add(1, Ordering::SeqCst);
        self.cmd_scopes
            .lock()
            .expect("scope lock")
            .push(scope.to_owned());
        if self.cmd_block.load(Ordering::SeqCst) {
            let flag = self.cmd_block.clone();
            let wake = self.cmd_wake.clone();
            let problem = self.cmd_err.clone();
            return Box::pin(async move {
                std::future::poll_fn(move |cx| {
                    if !flag.load(Ordering::SeqCst) {
                        Poll::Ready(())
                    } else {
                        *wake.lock().expect("wake lock") = Some(cx.waker().clone());
                        Poll::Pending
                    }
                })
                .await;
                match problem {
                    Some(e) => Err(e),
                    None => Ok(CommandAck {
                        id: "ack-1".to_owned(),
                    }),
                }
            });
        }
        Box::pin(async {
            Err(LegalPortalError::Invalid(
                "Use the original shared-document action.".into(),
            ))
        })
    }

    fn upload<'a>(
        &'a self,
        _source: &'a CommandSource,
        _scope: &'a str,
        _file: &'a UploadFile,
    ) -> Fut<'a, CommandAck> {
        Box::pin(async {
            Err(LegalPortalError::Invalid(
                "Select a PDF or DOCX between 1 byte and 10 MB.".into(),
            ))
        })
    }

    fn recover<'a>(
        &'a self,
        _scope: &str,
        _file: Option<&'a UploadFile>,
    ) -> Fut<'a, Option<CommandAck>> {
        Box::pin(async { Ok(None) })
    }

    fn download_url(&self, share_id: &str) -> Result<String, LegalPortalError> {
        if self.download_fail {
            return Err(LegalPortalError::Forbidden(
                "No access to this document.".to_owned(),
            ));
        }
        Ok(format!("/legal-portal/acme/{share_id}/download"))
    }
}

fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
}

fn lacks(text: &str, needle: &str) {
    assert!(!text.contains(needle), "unexpected {needle:?} in:\n{text}");
}

#[test]
fn home_renders_rows_pins_and_quick_access() {
    let mut dom = VirtualDom::new_with_props(home, hp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Legal portal · acme",
        "Legal portal",
        "Only document versions explicitly shared with your account appear here.",
        "NDA draft · v2",
        "MSA exhibit · v3",
        "Access expires 2027-01-15",
        "Pin NDA draft",
        "Unpin MSA exhibit",
        "Pin a document to keep it first in quick access.",
        "NDA draft · Version 2",
        "MSA exhibit · Version 3",
        "/legal-portal/acme?share=s1",
        "/legal-portal/acme?share=s2",
    ] {
        has(&text, needle);
    }
    let pinned_at = text.find("MSA exhibit · Version 3").expect("pinned quick item");
    let plain_at = text.find("NDA draft · Version 2").expect("plain quick item");
    assert!(pinned_at < plain_at, "pinned quick item must come first:\n{text}");
}

#[test]
fn home_renders_empty_state() {
    let mut dom = VirtualDom::new_with_props(home, hp(Fake::empty().arc()));
    let text = settle(&mut dom);
    has(&text, "No documents have been shared with this verified account.");
    lacks(&text, "NDA draft");
    lacks(&text, "Pin a document to keep it first in quick access.");
}

#[test]
fn home_renders_retryable_error() {
    let mut dom = VirtualDom::new_with_props(home, hp(Fake::down().arc()));
    let text = settle(&mut dom);
    has(&text, "legal store is down");
    has(&text, "Try again");
}

#[test]
fn home_renders_forbidden_without_retry() {
    let mut dom = VirtualDom::new_with_props(home, hp(Fake::forbidden().arc()));
    let text = settle(&mut dom);
    has(&text, "No access to this document.");
    lacks(&text, "Try again");
}

#[test]
fn home_preselected_renders_inline_detail() {
    let mut dom =
        VirtualDom::new_with_props(home_picked, hpp(Fake::sample().arc(), Some("s1")));
    let text = settle(&mut dom);
    for needle in [
        "Legal portal · acme",
        "NDA draft · v2",
        "SHA-256: sum1",
        "Kind: counsel",
        "Body text",
        "Accept invitation",
        "Shared discussion",
        "Please review",
    ] {
        has(&text, needle);
    }
}

#[test]
fn home_preselected_renders_inline_not_found() {
    let mut dom =
        VirtualDom::new_with_props(home_picked, hpp(Fake::sample().arc(), Some("gone")));
    let text = settle(&mut dom);
    has(&text, "NDA draft · v2");
    has(&text, "Shared document not found");
    has(
        &text,
        "It may belong to another account, or it may no longer be available.",
    );
}

#[test]
fn home_preselected_missing_shows_not_found_without_other_record_or_actions() {
    let mut dom =
        VirtualDom::new_with_props(home_picked, hpp(Fake::sample().arc(), Some("gone")));
    let text = settle(&mut dom);
    has(&text, "NDA draft · v2");
    has(&text, "Shared document not found");
    has(
        &text,
        "It may belong to another account, or it may no longer be available.",
    );
    for needle in [
        "Body text",
        "Request body",
        "SHA-256: sum1",
        "SHA-256: sum2",
        "Kind: counsel",
        "Kind: request",
        "Accept invitation",
        "Download original",
        "Send comment",
        "Submit revised document",
        "Submit time or fees for review",
        "I reviewed this document",
    ] {
        lacks(&text, needle);
    }
}

#[test]
fn share_record_renders_counsel_detail_and_actions() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s1"));
    let text = settle(&mut dom);
    for needle in [
        "Shared document",
        "← Shared documents",
        "/legal-portal/acme",
        "NDA draft · v2",
        "SHA-256: sum1",
        "Kind: counsel",
        "Body text",
        "Download original",
        "/legal-portal/acme/s1/download",
        "Accept invitation",
        "Submit a revised PDF or DOCX (up to 10 MB)",
        "Submit revised document",
        "Shared discussion",
        "Please review",
        "Send comment",
        "Submitted time or fees",
        "Review · draft · 30 minutes · 500 minor units",
        "Submit time or fees for review",
        "Signature · sent",
        "I agree",
        "Verify MFA",
        "/security",
        "I reviewed this document",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    ] {
        has(&text, needle);
    }
    lacks(&text, "Accept and sign");
    lacks(&text, "Decline");
    lacks(&text, "before signing.");
}

#[test]
fn share_record_renders_request_without_billing_or_signing() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s2"));
    let text = settle(&mut dom);
    for needle in [
        "MSA exhibit · v3",
        "SHA-256: sum2",
        "Kind: request",
        "Request body",
        "Accept invitation",
    ] {
        has(&text, needle);
    }
    lacks(&text, "Submitted time or fees");
    lacks(&text, "Signature ·");
    lacks(&text, "Accept and sign");
    lacks(&text, "Decline");
    lacks(
        &text,
        "Signing through ERPX is unavailable in this release.",
    );
}

#[test]
fn share_record_loads_detail_through_snapshot_with_purchase() {
    let picked = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::denied();
    fake.snap_picked = picked.clone();
    let mut dom = VirtualDom::new_with_props(record, rp(fake.arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "NDA draft · v2");
    has(&text, "Accept invitation");
    assert!(
        picked.load(Ordering::SeqCst) > 0,
        "detail must load through the selected snapshot"
    );
}

#[test]
fn share_record_denied_purchase_disables_commands_but_keeps_history() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::denied().arc(), "s1"));
    let denied_text = settle(&mut dom);
    has(&denied_text, "NDA draft · v2");
    has(&denied_text, "Body text");
    has(&denied_text, "Accept invitation");
    has(&denied_text, "Submitted time or fees");
    has(&denied_text, "Review · draft · 30 minutes · 500 minor units");
    let denied = Live::start(Fake::denied());
    assert!(denied.button_disabled("Accept invitation"));
    assert!(denied.input_disabled("lp-upload"));
    assert!(denied.button_disabled("Submit revised document"));
    assert!(denied.button_disabled("Send comment"));
    assert!(denied.button_disabled("Submit time or fees for review"));
    assert!(denied.button_disabled("I reviewed this document"));
    let allowed = Live::start(Fake::sample());
    assert!(!allowed.button_disabled("Accept invitation"));
    assert!(!allowed.input_disabled("lp-upload"));
    assert!(!allowed.button_disabled("Submit time or fees for review"));
    assert!(!allowed.button_disabled("I reviewed this document"));
}

#[test]
fn share_record_invalid_id_renders_not_found_without_calling_port() {
    let picked = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.snap_picked = picked.clone();
    let mut dom = VirtualDom::new_with_props(record, rp(fake.arc(), "a/b"));
    let text = settle(&mut dom);
    has(&text, "Shared document not found");
    assert_eq!(picked.load(Ordering::SeqCst), 0);
}

#[test]
fn home_preselected_invalid_share_keeps_list_and_renders_not_found() {
    let picked = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.snap_picked = picked.clone();
    let mut dom = VirtualDom::new_with_props(home_picked, hpp(fake.arc(), Some("a/b")));
    let text = settle(&mut dom);
    has(&text, "NDA draft · v2");
    has(&text, "Shared document not found");
    assert_eq!(picked.load(Ordering::SeqCst), 0);
}

#[test]
fn share_record_renders_not_found() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "gone"));
    let text = settle(&mut dom);
    has(&text, "Shared document not found");
    has(
        &text,
        "It may belong to another account, or it may no longer be available.",
    );
}

#[test]
fn share_record_renders_sign_in_required() {
    let mut dom =
        VirtualDom::new_with_props(record, rp(Fake::unauthorized().arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "Sign-in required");
    has(
        &text,
        "Sign-in required — your session has expired. Sign in again, then try again.",
    );
    has(&text, "Try again");
}

#[test]
fn share_record_renders_share_id_mismatch() {
    let mut dom =
        VirtualDom::new_with_props(record, rp(Fake::mismatched().arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "share id mismatch in Legal portal response");
    has(&text, "Try again");
    lacks(&text, "The shared-document source changed.");
    lacks(&text, "Request body");
}

#[test]
fn continue_renders_ready_link() {
    let mut dom = VirtualDom::new_with_props(cont, cp(Fake::sample().arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "Legal portal · acme");
    has(&text, "Your shared document is ready.");
    has(&text, "Open shared document");
    has(&text, "/legal-portal/acme?share=s1");
}

#[test]
fn continue_renders_not_found_for_invalid_share() {
    let mut dom =
        VirtualDom::new_with_props(cont, cp(Fake::sample().arc(), "bad/id"));
    let text = settle(&mut dom);
    has(&text, "Shared document not found");
    has(
        &text,
        "It may belong to another account, or it may no longer be available.",
    );
    lacks(&text, "Open shared document");
}

#[test]
fn continue_renders_retryable_error() {
    let mut dom = VirtualDom::new_with_props(cont, cp(Fake::down().arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "legal store is down");
    has(&text, "Try again");
}

#[test]
fn enroll_renders_form() {
    let mut dom = VirtualDom::new_with_props(enroll, ep(Fake::sample().arc(), "tok-1"));
    let text = settle(&mut dom);
    has(&text, "Accept your Legal invitation");
    has(
        &text,
        "Create an account for the email address that received this invitation. Verify that email before opening shared documents.",
    );
    has(&text, "Your name");
    has(&text, "Choose a password");
    has(&text, "Create invited account and send verification");
    has(
        &text,
        "Already have an ERPX account? Sign in and open the portal link in your invitation.",
    );
    has(&text, "/login");
    lacks(&text, "Open the complete invitation link from your email.");
}

#[test]
fn enroll_renders_missing_token_hint() {
    let mut dom = VirtualDom::new_with_props(enroll, ep(Fake::sample().arc(), ""));
    let text = settle(&mut dom);
    has(&text, "Accept your Legal invitation");
    has(&text, "Open the complete invitation link from your email.");
}

#[test]
fn enroll_central_renders_account_link() {
    let mut dom = VirtualDom::new_with_props(enroll, ec(Fake::sample().arc(), "tok-1"));
    let text = settle(&mut dom);
    has(&text, "Accept your Legal invitation");
    has(
        &text,
        "Continue on ERPX Account to create and verify the exact invited account. Your document is opened separately through its original invitation policy.",
    );
    has(&text, "Continue on ERPX Account");
    has(&text, "https://account.example#token=tok-1");
    lacks(&text, "Your name");
}

#[test]
fn enroll_central_without_token_renders_disabled_hint() {
    let mut dom = VirtualDom::new_with_props(enroll, ec(Fake::sample().arc(), ""));
    let text = settle(&mut dom);
    has(&text, "Continue on ERPX Account");
    has(&text, "Open the complete invitation link from your email.");
    lacks(&text, "Your name");
}

#[test]
fn entry_renders_guidance_for_legal_portal_host_only() {
    let mut dom = VirtualDom::new_with_props(entry, entry_host(Some("legal-portal")));
    let text = settle(&mut dom);
    has(&text, "Legal Portal");
    has(&text, "Use your verified document invitation.");
    lacks(&text, "NDA draft");
    lacks(&text, "Not found");
}

#[test]
fn entry_renders_not_found_without_private_data_for_unknown_hosts() {
    for host in [None, Some("portal"), Some("forms")] {
        let mut dom = VirtualDom::new_with_props(entry, entry_host(host));
        let text = settle(&mut dom);
        has(&text, "Not found");
        has(&text, "This page is not available.");
        lacks(&text, "Use your verified document invitation.");
        lacks(&text, "NDA draft");
    }
}

#[test]
fn launch_renders_validated_target_without_credentials() {
    let mut dom = VirtualDom::new_with_props(
        launch_screen,
        launch(
            Some("legal-portal"),
            Some("/legal-portal/acme?share=s1&token=secret"),
        ),
    );
    let text = settle(&mut dom);
    has(&text, "Legal Portal");
    has(&text, "Open Legal Portal");
    has(&text, "/legal-portal/acme?share=s1");
    lacks(&text, "secret");
    lacks(&text, "Not found");
}

#[test]
fn launch_renders_not_found_and_leaks_no_target_for_foreign_next() {
    for next in [
        Some("/legal-portal/enroll"),
        Some("//evil.test/legal-portal/acme"),
        Some("/customer-portal/acme"),
    ] {
        let mut dom = VirtualDom::new_with_props(
            launch_screen,
            launch(Some("legal-portal"), next),
        );
        let text = settle(&mut dom);
        has(&text, "Not found");
        lacks(&text, "Open Legal Portal");
        lacks(&text, "evil.test");
    }
    let mut dom = VirtualDom::new_with_props(
        launch_screen,
        launch(Some("portal"), Some("/legal-portal/acme")),
    );
    let text = settle(&mut dom);
    has(&text, "Not found");
    lacks(&text, "/legal-portal/acme");
}

#[test]
fn share_record_suppresses_sensitive_detail_for_forbidden_and_stale_source() {
    let sensitive = [
        "NDA draft · v2",
        "SHA-256: sum1",
        "Kind: counsel",
        "Body text",
        "Download original",
        "/legal-portal/acme/s1/download",
        "Accept invitation",
        "Submit revised document",
        "Please review",
        "Send comment",
        "Review · draft · 30 minutes · 500 minor units",
        "Submit time or fees for review",
        "Signature · sent",
        "I agree",
        "I reviewed this document",
        "Verify MFA",
        "/security",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    ];
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s1"));
    let allowed = settle(&mut dom);
    for needle in sensitive {
        has(&allowed, needle);
    }
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::forbidden().arc(), "s1"));
    let denied = settle(&mut dom);
    has(&denied, "No access to this document.");
    for needle in sensitive {
        lacks(&denied, needle);
    }
    lacks(&denied, "Accept and sign");
    lacks(&denied, "Decline");
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::mismatched().arc(), "s1"));
    let stale = settle(&mut dom);
    has(&stale, "share id mismatch in Legal portal response");
    for needle in sensitive {
        lacks(&stale, needle);
    }
    lacks(&stale, "Accept and sign");
    lacks(&stale, "Decline");
    for needle in ["MSA exhibit", "Request body", "SHA-256: sum2", "Kind: request"] {
        lacks(&stale, needle);
    }
    let mut dom =
        VirtualDom::new_with_props(home_picked, hpp(Fake::mismatched().arc(), Some("s1")));
    let inline = settle(&mut dom);
    has(&inline, "NDA draft · v2");
    has(&inline, "share id mismatch in Legal portal response");
    for needle in sensitive {
        if needle != "NDA draft · v2" {
            lacks(&inline, needle);
        }
    }
    lacks(&inline, "Request body");
    lacks(&inline, "Accept and sign");
    lacks(&inline, "Decline");
}

#[test]
fn share_record_disabled_signing_leaks_no_actions_but_keeps_authorized_detail() {
    for fake in [Fake::signing_off(), Fake::sample()] {
        let mut dom = VirtualDom::new_with_props(record, rp(fake.arc(), "s1"));
        let text = settle(&mut dom);
        for needle in [
            "NDA draft · v2",
            "SHA-256: sum1",
            "Kind: counsel",
            "Body text",
            "Download original",
            "/legal-portal/acme/s1/download",
            "Accept invitation",
            "Please review",
            "Submitted time or fees",
            "Review · draft · 30 minutes · 500 minor units",
            "Signature · sent",
            "I agree",
            "I reviewed this document",
            "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
        ] {
            has(&text, needle);
        }
        lacks(&text, "Accept and sign");
        lacks(&text, "Decline");
    }
}

#[test]
fn share_record_download_denied_hides_link_but_keeps_authorized_detail() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s1"));
    let allowed = settle(&mut dom);
    has(&allowed, "Download original");
    has(&allowed, "/legal-portal/acme/s1/download");
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::download_denied().arc(), "s1"));
    let denied = settle(&mut dom);
    for needle in [
        "NDA draft · v2",
        "SHA-256: sum1",
        "Body text",
        "Accept invitation",
        "Please review",
        "Review · draft · 30 minutes · 500 minor units",
        "Signature · sent",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    ] {
        has(&denied, needle);
    }
    lacks(&denied, "Download original");
    lacks(&denied, "/legal-portal/acme/s1/download");
    lacks(&denied, "Accept and sign");
    lacks(&denied, "Decline");
}

#[test]
fn share_record_history_denied_for_forbidden_and_stale_but_visible_when_authorized() {
    let history = [
        "Please review",
        "Submitted time or fees",
        "Review · draft · 30 minutes · 500 minor units",
        "Signature · sent",
        "I agree",
    ];
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s1"));
    let allowed = settle(&mut dom);
    for needle in history {
        has(&allowed, needle);
    }
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::forbidden().arc(), "s1"));
    let denied = settle(&mut dom);
    has(&denied, "No access to this document.");
    for needle in history {
        lacks(&denied, needle);
    }
    lacks(&denied, "Download original");
    lacks(&denied, "/legal-portal/acme/s1/download");
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::mismatched().arc(), "s1"));
    let stale = settle(&mut dom);
    has(&stale, "share id mismatch in Legal portal response");
    for needle in history {
        lacks(&stale, needle);
    }
    for needle in ["Request body", "SHA-256: sum2", "Kind: request"] {
        lacks(&stale, needle);
    }
    lacks(&stale, "Download original");
    lacks(&stale, "/legal-portal/acme/s1/download");
}

#[test]
fn share_record_history_denied_keeps_authorized_detail_and_billing_action() {
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::sample().arc(), "s1"));
    let allowed = settle(&mut dom);
    has(&allowed, "Submitted time or fees");
    has(&allowed, "Review · draft · 30 minutes · 500 minor units");
    has(&allowed, "Submit time or fees for review");
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::history_denied().arc(), "s1"));
    let denied = settle(&mut dom);
    for needle in [
        "NDA draft · v2",
        "SHA-256: sum1",
        "Kind: counsel",
        "Body text",
        "Download original",
        "/legal-portal/acme/s1/download",
        "Accept invitation",
        "Please review",
        "Signature · sent",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
        "Submit time or fees for review",
    ] {
        has(&denied, needle);
    }
    has(&denied, "Submitted time or fees");
    has(&denied, "Review · draft · 30 minutes · 500 minor units");
    lacks(&denied, "Accept and sign");
    lacks(&denied, "Decline");
    let denied_disabled =
        settle_disabled(&mut VirtualDom::new_with_props(record, rp(Fake::history_denied().arc(), "s1")));
    assert!(
        denied_disabled <= 2,
        "history denial must keep billing commands enabled: {denied_disabled}"
    );
}

#[test]
fn share_record_unauthorized_billing_reads_remain_hidden() {
    let billing = [
        "Submitted time or fees",
        "Review · draft · 30 minutes · 500 minor units",
        "Submit time or fees for review",
    ];
    let mut dom =
        VirtualDom::new_with_props(record, rp(Fake::unauthorized().arc(), "s1"));
    let unsigned = settle(&mut dom);
    has(&unsigned, "Sign-in required");
    for needle in billing {
        lacks(&unsigned, needle);
    }
    lacks(&unsigned, "NDA draft · v2");
    let mut dom = VirtualDom::new_with_props(record, rp(Fake::forbidden().arc(), "s1"));
    let denied = settle(&mut dom);
    has(&denied, "No access to this document.");
    for needle in billing {
        lacks(&denied, needle);
    }
    lacks(&denied, "NDA draft · v2");
    let mut dom =
        VirtualDom::new_with_props(record, rp(Fake::request_with_billing().arc(), "s2"));
    let request = settle(&mut dom);
    has(&request, "MSA exhibit · v3");
    has(&request, "Request body");
    for needle in billing {
        lacks(&request, needle);
    }
}

#[derive(Clone)]
struct SwitchP {
    first: Arc<dyn LegalPortalPort>,
    second: Arc<dyn LegalPortalPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_record(p: SwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let port = if *on.read() {
        p.second.clone()
    } else {
        p.first.clone()
    };
    ShareRecord(port, "acme".to_owned(), "s1".to_owned(), "a".repeat(64))
}

#[test]
fn share_record_denied_switch_clears_authorized_detail_on_same_mount() {
    let picked = Arc::new(AtomicUsize::new(0));
    let mut fake = Fake::sample();
    fake.snap_picked = picked.clone();
    let gate = Arc::new(Mutex::new(None));
    let mut forbidden = Fake::forbidden();
    forbidden.snap_block = Arc::new(AtomicBool::new(true));
    let hold = forbidden.snap_block.clone();
    let wake = forbidden.snap_wake.clone();
    let mut live = Live::start_switch(fake, forbidden, gate.clone());
    for needle in [
        "NDA draft · v2",
        "SHA-256: sum1",
        "Body text",
        "Download original",
        "Accept invitation",
        "Please review",
        "Signature · sent",
        "I reviewed this document",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
    ] {
        assert!(live.showing(needle), "{needle}");
    }
    assert!(live_els(&live.tree).iter().any(|idx| live.tree.els[*idx]
        .attrs
        .iter()
        .any(|(key, value)| key == "href" && value == "/legal-portal/acme/s1/download")));
    assert!(!live.showing("No access to this document."));
    assert!(!live.showing("Accept and sign"));
    assert!(!live.showing("Decline"));
    assert!(
        picked.load(Ordering::SeqCst) > 0,
        "detail must load through the selected snapshot"
    );
    live.dom.in_runtime(|| {
        let mut on = gate
            .lock()
            .expect("gate lock")
            .expect("switch signal");
        on.set(true);
    });
    let first = live.dom.render_immediate_to_vec();
    live.tree.apply(first);
    assert!(live.showing("Loading…"));
    hold.store(false, Ordering::SeqCst);
    if let Some(waker) = wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("No access to this document."));
    for needle in [
        "NDA draft · v2",
        "SHA-256: sum1",
        "Body text",
        "Download original",
        "/legal-portal/acme/s1/download",
        "Accept invitation",
        "Please review",
        "Signature · sent",
        "I agree",
        "I reviewed this document",
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review.",
        "Accept and sign",
        "Decline",
    ] {
        assert!(!live.showing(needle), "{needle}");
    }
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("#root")],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El::blank(&tag));
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                    let kids = std::mem::take(&mut self.els[node].kids);
                    for kid in kids {
                        self.els[kid].parent = None;
                    }
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut out = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }
}

fn live_els(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn button_idx(tree: &Tree, needle: &str) -> usize {
    live_els(tree)
        .into_iter()
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains(needle))
        .expect("button not found")
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
    fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
        dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
        dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
        dioxus::html::geometry::PagePoint::new(0.0, 0.0)
    }
}

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData { panic!("unsupported") }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
    }
    fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
    fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
    fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
    fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
    fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
    fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
    fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
    fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
    fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
}

impl Live {
    fn start(fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(record, rp(fake.arc(), "s1")),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switch(
        first: Fake,
        second: Fake,
        gate: Arc<Mutex<Option<Signal<bool>>>>,
    ) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                switch_record,
                SwitchP {
                    first: first.arc(),
                    second: second.arc(),
                    gate,
                },
            ),
            tree: Tree::new(),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn click(&mut self, needle: &str) {
        let id = self
            .tree
            .id_of(button_idx(&self.tree, needle))
            .expect("button element id");
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn button_disabled(&self, needle: &str) -> bool {
        let idx = button_idx(&self.tree, needle);
        self.tree.els[idx]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value == "true")
    }

    fn input_disabled(&self, id: &str) -> bool {
        let idx = live_els(&self.tree)
            .into_iter()
            .find(|idx| {
                self.tree.els[*idx].tag == "input"
                    && self.tree.els[*idx]
                        .attrs
                        .iter()
                        .any(|(key, value)| key == "id" && value == id)
            })
            .expect("input not found");
        self.tree.els[idx]
            .attrs
            .iter()
            .any(|(key, value)| key == "disabled" && value == "true")
    }

    fn has_form(&self) -> bool {
        live_els(&self.tree).iter().any(|idx| self.tree.els[*idx].tag == "form")
    }
}

#[test]
fn record_accept_fires_once_despite_repeat_clicks() {
    let fake = Fake::gated_cmd();
    let calls = fake.cmd_calls.clone();
    let hold = fake.cmd_block.clone();
    let wake = fake.cmd_wake.clone();
    let mut live = Live::start(fake);
    assert!(live.showing("NDA draft · v2"));
    assert!(!live.has_form());
    assert!(!live.button_disabled("Accept invitation"));
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    live.click("Accept invitation");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(live.button_disabled("Accept invitation"));
    live.click("Accept invitation");
    live.click("Accept invitation");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    hold.store(false, Ordering::SeqCst);
    if let Some(waker) = wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("The exact shared-document action was saved."));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!live.button_disabled("Accept invitation"));
}

#[test]
fn record_command_error_clears_intent_and_keeps_detail() {
    let fake = Fake::sample();
    let calls = fake.cmd_calls.clone();
    let mut live = Live::start(fake);
    live.click("Accept invitation");
    assert!(live.showing("Use the original shared-document action."));
    assert!(live.showing("NDA draft · v2"));
    assert!(!live.button_disabled("Accept invitation"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn record_pending_unknown_outcome_shows_recover_only_on_originating_share() {
    let here = Fake::unknown_outcome("s1");
    let here_calls = here.cmd_calls.clone();
    let live = Live::start(here);
    assert!(live.showing("The previous action has no confirmed result. Check its original request before submitting different work."));
    assert!(live.showing("Check previous result"));
    assert!(!live.button_disabled("Check previous result"));
    assert!(live.button_disabled("Accept invitation"));
    assert_eq!(here_calls.load(Ordering::SeqCst), 0);
    let other = Fake::unknown_outcome("s2");
    let other_calls = other.cmd_calls.clone();
    let live = Live::start(other);
    assert!(live.showing("The previous action for another shared document has no confirmed result. Open that document to check its original request before submitting different work."));
    assert!(!live.showing("Check previous result"));
    assert!(live.button_disabled("Accept invitation"));
    assert_eq!(other_calls.load(Ordering::SeqCst), 0);
    let mut denied = Fake::history_denied();
    denied.pending_action = Some(PendingAction {
        kind: PendingKind::Command,
        share_id: "s1".to_owned(),
        needs_file: false,
        name: None,
    });
    let denied_calls = denied.cmd_calls.clone();
    let live = Live::start(denied);
    assert!(live.showing("Check previous result"));
    assert!(live.button_disabled("Check previous result"));
    assert!(live.button_disabled("Accept invitation"));
    assert_eq!(denied_calls.load(Ordering::SeqCst), 0);
    let mut upload = Fake::unknown_outcome("s1");
    upload.pending_action = Some(PendingAction {
        kind: PendingKind::Upload,
        share_id: "s1".to_owned(),
        needs_file: true,
        name: Some("revised.pdf".to_owned()),
    });
    let upload_calls = upload.cmd_calls.clone();
    let live = Live::start(upload);
    assert!(live.showing("The previous upload has no confirmed result."));
    assert!(live.showing("Reselect the same file: revised.pdf."));
    assert!(live.button_disabled("Check previous result"));
    assert!(live.button_disabled("Accept invitation"));
    assert_eq!(upload_calls.load(Ordering::SeqCst), 0);
}

#[test]
fn deferred_old_actor_command_after_switch_is_discarded_and_new_scope_retained() {
    let mut old = Fake::gated_cmd();
    old.details = vec![named_detail("Old actor shared document"), request()];
    old.cmd_err = Some(LegalPortalError::Invalid(
        "STALE_OLD_ACTOR_ERROR".to_owned(),
    ));
    let old_calls = old.cmd_calls.clone();
    let old_scopes = old.cmd_scopes.clone();
    let old_hold = old.cmd_block.clone();
    let old_wake = old.cmd_wake.clone();
    let mut new = Fake::gated_cmd();
    new.details = vec![named_detail("New actor shared document"), request()];
    new.snap_scope = "b".repeat(64);
    let new_calls = new.cmd_calls.clone();
    let new_scopes = new.cmd_scopes.clone();
    let new_hold = new.cmd_block.clone();
    let new_wake = new.cmd_wake.clone();
    let gate = Arc::new(Mutex::new(None));
    let mut live = Live::start_switch(old, new, gate.clone());
    assert!(live.showing("Old actor shared document · v2"));
    assert!(!live.showing("STALE_OLD_ACTOR_ERROR"));
    assert!(!live.showing("The exact shared-document action was saved."));
    live.click("Accept invitation");
    assert_eq!(old_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *old_scopes.lock().expect("scope lock"),
        vec!["a".repeat(64)]
    );
    assert!(live.button_disabled("Accept invitation"));
    live.dom.in_runtime(|| {
        let mut on = gate.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    live.settle();
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("Old actor shared document"));
    assert!(!live.button_disabled("Accept invitation"));
    old_hold.store(false, Ordering::SeqCst);
    if let Some(waker) = old_wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("Old actor shared document"));
    assert!(!live.showing("STALE_OLD_ACTOR_ERROR"));
    assert!(!live.showing("The exact shared-document action was saved."));
    assert_eq!(new_calls.load(Ordering::SeqCst), 0);
    live.click("Accept invitation");
    assert_eq!(new_calls.load(Ordering::SeqCst), 1);
    assert_eq!(old_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *new_scopes.lock().expect("scope lock"),
        vec!["b".repeat(64)]
    );
    new_hold.store(false, Ordering::SeqCst);
    if let Some(waker) = new_wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("The exact shared-document action was saved."));
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("STALE_OLD_ACTOR_ERROR"));
}

#[test]
fn deferred_old_actor_snapshot_after_switch_is_discarded_and_new_scope_retained() {
    let mut old = Fake::gated_snap();
    old.details = vec![named_detail("Old actor shared document"), request()];
    old.fail = Some(LegalPortalError::Unavailable(
        "STALE_OLD_SNAPSHOT_ERROR".to_owned(),
    ));
    let old_hold = old.snap_block.clone();
    let old_wake = old.snap_wake.clone();
    let mut new = Fake::gated_cmd();
    new.details = vec![named_detail("New actor shared document"), request()];
    new.snap_scope = "b".repeat(64);
    let new_calls = new.cmd_calls.clone();
    let new_scopes = new.cmd_scopes.clone();
    let new_hold = new.cmd_block.clone();
    let new_wake = new.cmd_wake.clone();
    let gate = Arc::new(Mutex::new(None));
    let mut live = Live::start_switch(old, new, gate.clone());
    assert!(live.showing("Loading…"));
    assert!(!live.showing("Old actor shared document"));
    assert!(!live.showing("New actor shared document"));
    live.dom.in_runtime(|| {
        let mut on = gate.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    live.settle();
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("STALE_OLD_SNAPSHOT_ERROR"));
    old_hold.store(false, Ordering::SeqCst);
    if let Some(waker) = old_wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("Old actor shared document"));
    assert!(!live.showing("STALE_OLD_SNAPSHOT_ERROR"));
    assert_eq!(new_calls.load(Ordering::SeqCst), 0);
    live.click("Accept invitation");
    assert_eq!(new_calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        *new_scopes.lock().expect("scope lock"),
        vec!["b".repeat(64)]
    );
    new_hold.store(false, Ordering::SeqCst);
    if let Some(waker) = new_wake.lock().expect("wake lock").take() {
        waker.wake();
    }
    live.settle();
    assert!(live.showing("The exact shared-document action was saved."));
    assert!(live.showing("New actor shared document · v2"));
    assert!(!live.showing("STALE_OLD_SNAPSHOT_ERROR"));
}
