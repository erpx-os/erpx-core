use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::{Element, VirtualDom};
use erpx_legal_portal_product_ui::port::{
    BillingRow, CommandAck, CommandSource, CommentRow, DocSummary, EnrollInput, EnvelopeRow, Fut,
    LegalPortalError, LegalPortalPort, PendingAction, PortalCommandInput, PortalPreference,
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
        signing_enabled: true,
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

struct Fake {
    shares: Vec<Share>,
    details: Vec<ShareDetail>,
    fail: Option<LegalPortalError>,
    swap: bool,
    snap_picked: Arc<AtomicUsize>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            shares: vec![sh("s1", "NDA draft", 2), sh("s2", "MSA exhibit", 3)],
            details: vec![counsel(), request()],
            fail: None,
            swap: false,
            snap_picked: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn empty() -> Self {
        Self {
            shares: Vec::new(),
            details: Vec::new(),
            fail: None,
            swap: false,
            snap_picked: Arc::new(AtomicUsize::new(0)),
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
        let found = if self.swap {
            self.details
                .iter()
                .find(|detail| detail.share_id != share_id)
                .cloned()
        } else {
            self.details
                .iter()
                .find(|detail| detail.share_id == share_id)
                .cloned()
        };
        self.ready(found)
    }

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot> {
        if share_id.is_some() {
            self.snap_picked.fetch_add(1, Ordering::SeqCst);
        }
        let snap = Snapshot {
            shares: self.shares.clone(),
            detail: share_id.and_then(|id| {
                self.details
                    .iter()
                    .find(|detail| {
                        if self.swap {
                            detail.share_id != id
                        } else {
                            detail.share_id == id
                        }
                    })
                    .cloned()
            }),
            preferences: prefs(),
            command_scope: "a".repeat(64),
        };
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
        None
    }

    fn command<'a>(
        &'a self,
        _source: &'a CommandSource,
        _scope: &'a str,
        _input: &'a PortalCommandInput,
    ) -> Fut<'a, CommandAck> {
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
        "before signing.",
        "I reviewed this document",
        "Accept and sign",
        "Decline",
    ] {
        has(&text, needle);
    }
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
    has(&denied_text, "Accept invitation");
    has(&denied_text, "Review · draft · 30 minutes · 500 minor units");
    let denied =
        settle_disabled(&mut VirtualDom::new_with_props(record, rp(Fake::denied().arc(), "s1")));
    let allowed = settle_disabled(&mut VirtualDom::new_with_props(
        record,
        rp(Fake::sample().arc(), "s1"),
    ));
    assert!(
        denied >= 7,
        "denied purchase must disable every command: {denied}"
    );
    assert!(allowed <= 2, "allowed purchase leaves commands enabled: {allowed}");
    assert!(denied > allowed + 4);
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
fn share_record_renders_source_changed() {
    let mut dom =
        VirtualDom::new_with_props(record, rp(Fake::mismatched().arc(), "s1"));
    let text = settle(&mut dom);
    has(&text, "The shared-document source changed.");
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
        "Create an account for the email address that received this invitation. Verify that email before opening shared documents. Signing also requires MFA.",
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
