use std::collections::BTreeSet;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use erpx_client::legal_wire;
use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::{Context, ContextIdentity, Transport, TransportResponse};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub id: String,
    pub document_id: String,
    pub expires_at: i64,
    pub user_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub checksum: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPreference {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreferenceInput {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrollInput {
    pub token: String,
    pub name: String,
    pub password: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocSummary {
    pub name: String,
    pub body: String,
    pub version: i64,
    pub checksum: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommentRow {
    pub body: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvelopeRow {
    pub id: String,
    pub state: String,
    pub consent: String,
    pub signer_state: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingRow {
    pub id: String,
    pub title: String,
    pub state: String,
    pub minutes: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalPurchase {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareDetail {
    pub share_id: String,
    pub kind: String,
    pub doc: DocSummary,
    pub comments: Vec<CommentRow>,
    pub envelopes: Vec<EnvelopeRow>,
    pub billing: Vec<BillingRow>,
    pub signing_enabled: bool,
    pub purchase: Option<PortalPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSource {
    pub share_id: String,
    pub version: i64,
    pub checksum: String,
}

impl CommandSource {
    pub fn of(detail: &ShareDetail) -> Self {
        Self {
            share_id: detail.share_id.clone(),
            version: detail.doc.version,
            checksum: detail.doc.checksum.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillingInput {
    pub entry_type: String,
    pub description: String,
    pub minutes: String,
    pub amount: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalCommandInput {
    pub action: String,
    pub envelope_id: Option<String>,
    pub body: Option<String>,
    pub consent: Option<String>,
    pub billing: Option<BillingInput>,
}

impl PortalCommandInput {
    pub fn accept() -> Self {
        Self {
            action: "accept".to_owned(),
            envelope_id: None,
            body: None,
            consent: None,
            billing: None,
        }
    }

    pub fn comment(body: String) -> Self {
        Self {
            action: "comment".to_owned(),
            envelope_id: None,
            body: Some(body),
            consent: None,
            billing: None,
        }
    }

    pub fn view(envelope_id: String) -> Self {
        Self {
            action: "view".to_owned(),
            envelope_id: Some(envelope_id),
            body: None,
            consent: None,
            billing: None,
        }
    }

    pub fn sign(envelope_id: String, consent: String) -> Self {
        Self {
            action: "sign".to_owned(),
            envelope_id: Some(envelope_id),
            body: None,
            consent: Some(consent),
            billing: None,
        }
    }

    pub fn decline(envelope_id: String) -> Self {
        Self {
            action: "decline".to_owned(),
            envelope_id: Some(envelope_id),
            body: None,
            consent: None,
            billing: None,
        }
    }

    pub fn billing(input: BillingInput) -> Self {
        Self {
            action: "billing.submit".to_owned(),
            envelope_id: None,
            body: None,
            consent: None,
            billing: Some(input),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PendingKind {
    Command,
    Upload,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingAction {
    pub kind: PendingKind,
    pub share_id: String,
    pub needs_file: bool,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandAck {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub shares: Vec<Share>,
    pub detail: Option<ShareDetail>,
    pub preferences: PortalPreference,
    pub command_scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegalPortalError {
    Unauthorized,
    Forbidden(String),
    NotFound,
    Conflict(String),
    Unavailable(String),
    Invalid(String),
}

impl fmt::Display for LegalPortalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LegalPortalError::Unauthorized => write!(f, "unauthorized"),
            LegalPortalError::Forbidden(message) => write!(f, "forbidden: {message}"),
            LegalPortalError::NotFound => write!(f, "not found"),
            LegalPortalError::Conflict(message) => write!(f, "conflict: {message}"),
            LegalPortalError::Unavailable(message) => write!(f, "unavailable: {message}"),
            LegalPortalError::Invalid(message) => write!(f, "invalid request: {message}"),
        }
    }
}

impl std::error::Error for LegalPortalError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, LegalPortalError>> + Send + 'a>>;

pub trait LegalPortalPort: Send + Sync {
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>>;

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>>;

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot>;

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference>;

    fn save_preferences<'a>(
        &'a self,
        input: &'a PreferenceInput,
    ) -> Fut<'a, PortalPreference>;

    fn enroll<'a>(&'a self, input: &'a EnrollInput) -> Fut<'a, ()>;

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String>;

    fn pending(&self, scope: &str) -> Option<PendingAction>;

    fn command<'a>(
        &'a self,
        source: &'a CommandSource,
        scope: &'a str,
        input: &'a PortalCommandInput,
    ) -> Fut<'a, CommandAck>;

    fn upload<'a>(
        &'a self,
        source: &'a CommandSource,
        scope: &'a str,
        file: &'a UploadFile,
    ) -> Fut<'a, CommandAck>;

    fn recover<'a>(
        &'a self,
        scope: &'a str,
        file: Option<&'a UploadFile>,
    ) -> Fut<'a, Option<CommandAck>>;

    fn download_url(&self, share_id: &str) -> Result<String, LegalPortalError>;
}

pub trait UploadTransport {
    fn post_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

const COMMAND_ACTIONS: [&str; 6] = [
    "accept",
    "comment",
    "view",
    "sign",
    "decline",
    "billing.submit",
];
pub(crate) const SIGNING_REFUSED: &str = "Signing through ERPX is unavailable in this release. Import the signed original for independent review.";
const MAX_COMMAND_BODY_UNITS: usize = 20_000;
const MAX_BILLING_TEXT_UNITS: usize = 12_000;
const MAX_BILLING_MINUTES: i64 = 100_000;
const MAX_UPLOAD_BYTES: usize = 10 * 1024 * 1024;
const MAX_UPLOAD_NAME_UNITS: usize = 200;
const UPLOAD_PDF_MEDIA: &str = "application/pdf";
const UPLOAD_DOCX_MEDIA: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const MAX_PINS: usize = 6;
const MAX_PIN_UNITS: usize = 240;
const MAX_PREFERENCE_BODY: usize = 4096;
const MAX_ENROLL_TOKEN_UNITS: usize = 8000;
const MAX_ENROLL_NAME_UNITS: usize = 100;
const MIN_ENROLL_PASSWORD_UNITS: usize = 12;
const MAX_ENROLL_PASSWORD_UNITS: usize = 200;
const MAX_ENROLL_BODY: usize = 16000;
const MAX_COMMENTS: usize = 100;
const MAX_BILLING: usize = 100;
const MAX_ENVELOPES: usize = 10;
const MAX_TEXT_BYTES: usize = 1024;
const RESERVED: [&str; 3] = ["quick-access", "presentation-snapshot", "continue"];

pub struct HttpLegalPortalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
    held: Mutex<Option<HeldAttempt>>,
    pin_key: Mutex<Option<(String, String)>>,
    enroll_key: Mutex<Option<(String, String, String)>>,
    in_flight: Mutex<bool>,
    file_cache: Mutex<Option<Arc<UploadFile>>>,
}

fn definitive_rejection(status: u16) -> bool {
    (400..500).contains(&status) && !matches!(status, 408 | 429)
}

fn drop_retained_key(slot: &Mutex<Option<(String, String)>>, key: &str) {
    let mut retained = slot.lock().unwrap_or_else(|poison| poison.into_inner());
    if retained.as_ref().is_some_and(|(_, saved)| saved == key) {
        *retained = None;
    }
}

fn drop_retained_enroll_key(slot: &Mutex<Option<(String, String, String)>>, key: &str) {
    let mut retained = slot.lock().unwrap_or_else(|poison| poison.into_inner());
    if retained.as_ref().is_some_and(|(_, _, saved)| saved == key) {
        *retained = None;
    }
}

impl<T: Transport> HttpLegalPortalPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            context_user: None,
            transport,
            held: Mutex::new(None),
            pin_key: Mutex::new(None),
            enroll_key: Mutex::new(None),
            in_flight: Mutex::new(false),
            file_cache: Mutex::new(None),
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        let next = (!user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
        .then_some(user_id);
        if self.context_user != next {
            self.context_user = next;
            *self.held.lock().unwrap_or_else(|p| p.into_inner()) = None;
            *self.pin_key.lock().unwrap_or_else(|p| p.into_inner()) = None;
            *self.enroll_key.lock().unwrap_or_else(|p| p.into_inner()) = None;
            *self.file_cache.lock().unwrap_or_else(|p| p.into_inner()) = None;
        }
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out = legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            ![
                "x-erpx-context-module",
                "x-erpx-context-destination",
                "x-erpx-context-proof",
                "x-erpx-context-role",
                "x-erpx-context-roles",
            ]
            .iter()
            .any(|seen| seen.eq_ignore_ascii_case(name))
                && (self.context_user.is_some()
                    || !name.eq_ignore_ascii_case("x-erpx-context-user"))
        });
        out
    }

    fn url(&self, suffix: &str) -> String {
        legal_wire::portal_url(&self.base, &self.slug, suffix)
    }

    fn send(&self, suffix: &str) -> Result<TransportResponse, FetchError> {
        valid_slug(&self.slug)?;
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(FetchError::Transport)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        let status = reply.status;
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        })
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, LegalPortalError> {
        self.send(suffix).map_err(FetchError::into_error)
    }

    fn get_opt(
        &self,
        suffix: &str,
        not_found_codes: &[&str],
    ) -> Result<Option<TransportResponse>, LegalPortalError> {
        match self.send(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(FetchError::Http {
                status: 404,
                code: Some(code),
                ..
            }) if not_found_codes.contains(&code.as_str()) => Ok(None),
            Err(error) => Err(error.into_error()),
        }
    }

    fn fetch_list(&self) -> Result<Vec<Share>, LegalPortalError> {
        let reply = self.get("")?;
        let data = data_of(&reply.body)?;
        shares_of(&data)
    }

    fn fetch_get(&self, share_id: &str) -> Result<Option<ShareDetail>, LegalPortalError> {
        detail_id(share_id)?;
        if RESERVED.contains(&share_id) {
            return Err(LegalPortalError::Invalid(
                "choose a current Legal portal share".into(),
            ));
        }
        let suffix = format!("/{}", escape(share_id));
        let Some(reply) = self.get_opt(&suffix, &["LEGAL_SHARE_UNAVAILABLE", "NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        Ok(Some(detail_of(&data, share_id, false)?))
    }

    fn fetch_snapshot(&self, share_id: Option<&str>) -> Result<Snapshot, LegalPortalError> {
        let suffix = match share_id {
            Some(id) => {
                detail_id(id)?;
                format!("/presentation-snapshot?share={}", escape(id))
            }
            None => "/presentation-snapshot".to_owned(),
        };
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        snapshot_of(&data, share_id)
    }

    fn fetch_preferences(&self) -> Result<PortalPreference, LegalPortalError> {
        let reply = self.get("/quick-access")?;
        let data = data_of(&reply.body)?;
        preference_of(&data)
    }

    fn fetch_save_preferences(
        &self,
        input: &PreferenceInput,
    ) -> Result<PortalPreference, LegalPortalError> {
        valid_slug(&self.slug).map_err(FetchError::into_error)?;
        let body = preference_body(input)?;
        let mut retained = self.pin_key.lock().unwrap_or_else(|p| p.into_inner());
        let (key, reused) = match retained.as_ref() {
            Some((saved, key)) if *saved == body => (key.clone(), true),
            Some(_) => {
                return Err(LegalPortalError::Invalid(
                    "Check the previous shortcuts result before changing them.".into(),
                ));
            }
            None => {
                let key = mint_uuid().ok_or_else(|| {
                    LegalPortalError::Invalid(
                        "Secure request key is unavailable. Reload the page, then try again."
                            .into(),
                    )
                })?;
                *retained = Some((body.clone(), key.clone()));
                (key, false)
            }
        };
        drop(retained);
        let headers = self.write_headers(&key, "application/json", None);
        let reply = match self.transport.post(&self.url("/quick-access"), &headers, &body) {
            Ok(reply) => reply,
            Err(message) => return Err(LegalPortalError::Unavailable(message)),
        };
        let status = reply.status;
        if (200..300).contains(&status) {
            let data = data_of(&reply.body)?;
            let preference = preference_of(&data)?;
            let echoed = match (&input.pinned_ids, preference.pinned_ids.as_deref()) {
                (None, None) => true,
                (Some(want), Some(got)) => want.as_slice() == got,
                _ => false,
            };
            if !echoed || preference.version < input.expected_version {
                return Err(malformed());
            }
            drop_retained_key(&self.pin_key, &key);
            return Ok(preference);
        }
        if definitive_rejection(status)
            && !(reused && matches!(status, 401 | 403 | 404 | 409))
        {
            drop_retained_key(&self.pin_key, &key);
        }
        Err(FetchError::Http {
            status,
            code: error_code(&reply.body),
            message: error_message(&reply.body).unwrap_or_else(|| format!("http {status}")),
        }
        .into_error())
    }

    fn fetch_continue(&self, share_id: &str) -> Result<String, LegalPortalError> {
        detail_id(share_id)?;
        let suffix = format!("/continue?share={}", escape(share_id));
        let reply = self.get(&suffix)?;
        let data = data_of(&reply.body)?;
        let target = data
            .get("target")
            .and_then(Value::as_str)
            .filter(|value| valid_target(value, &self.slug))
            .ok_or_else(|| {
                LegalPortalError::Unavailable("malformed target in Legal portal response".into())
            })?;
        Ok(target.to_owned())
    }

    fn fetch_enroll(&self, input: &EnrollInput) -> Result<(), LegalPortalError> {
        let body = enroll_body(input)?;
        let mut retained = self
            .enroll_key
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let (key, reused) = match retained.as_ref() {
            Some((_, saved, key)) if *saved == body => (key.clone(), true),
            Some((saved_token, _, _)) if *saved_token == input.token => {
                return Err(LegalPortalError::Invalid(
                    "Check the previous enrollment result before changing your details."
                        .into(),
                ));
            }
            _ => {
                let key = mint_uuid().ok_or_else(|| {
                    LegalPortalError::Invalid(
                        "Secure request key is unavailable. Reload the page, then try again."
                            .into(),
                    )
                })?;
                *retained = Some((input.token.clone(), body.clone(), key.clone()));
                (key, false)
            }
        };
        drop(retained);
        let headers = self.enroll_headers(&key, "application/json");
        let url = legal_wire::enroll_url(&self.base);
        let reply = match self.transport.post(&url, &headers, &body) {
            Ok(reply) => reply,
            Err(_) => {
                return Err(LegalPortalError::Unavailable(
                    "Unable to complete enrollment. Try again.".into(),
                ));
            }
        };
        let status = reply.status;
        if !(200..300).contains(&status) {
            if definitive_rejection(status)
                && !(reused && matches!(status, 401 | 403 | 404 | 409))
            {
                drop_retained_enroll_key(&self.enroll_key, &key);
            }
            return Err(FetchError::Http {
                status,
                code: error_code(&reply.body),
                message: error_message(&reply.body)
                    .unwrap_or_else(|| format!("http {status}")),
            }
            .into_error());
        }
        let data = data_of(&reply.body)?;
        if !exact_keys(&data, &["enrolled"]) || data.get("enrolled") != Some(&Value::Bool(true)) {
            return Err(malformed());
        }
        drop_retained_enroll_key(&self.enroll_key, &key);
        Ok(())
    }

    fn begin(&self) -> Result<(), LegalPortalError> {
        let mut flight = self
            .in_flight
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        if *flight {
            return Err(LegalPortalError::Invalid(
                "Wait for the current shared-document action to finish.".into(),
            ));
        }
        *flight = true;
        Ok(())
    }

    fn end(&self) {
        let mut flight = self
            .in_flight
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *flight = false;
    }

    fn scope_stamp(&self) -> String {
        let base =
            ContextIdentity::stamp_with_user(&self.context, self.context_user.as_deref());
        ContextIdentity::stamp_with_selector(&base, &self.send_headers())
    }

    fn held_for(&self, scope: &str) -> Option<HeldAttempt> {
        {
            let mem = self.held.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(held) = mem.as_ref()
                && held.scope == scope
            {
                return Some(held.clone());
            }
        }
        let raw = storage_get(&storage_key(scope))?;
        let (attempt, uncertain) = attempt_from_saved(&raw, &self.url(""), &self.scope_stamp())?;
        let held = HeldAttempt {
            scope: scope.to_owned(),
            attempt,
            uncertain,
        };
        let mut mem = self.held.lock().unwrap_or_else(|p| p.into_inner());
        *mem = Some(held.clone());
        Some(held)
    }

    fn persist(&self, held: &HeldAttempt) {
        {
            let mut mem = self.held.lock().unwrap_or_else(|p| p.into_inner());
            *mem = Some(held.clone());
        }
        storage_set(
            &storage_key(&held.scope),
            &serialize_held(held, &self.url(""), &self.scope_stamp()),
        );
    }

    fn clear_held(&self, scope: &str) {
        {
            let mut mem = self.held.lock().unwrap_or_else(|p| p.into_inner());
            if mem.as_ref().is_some_and(|held| held.scope == scope) {
                *mem = None;
            }
        }
        storage_remove(&storage_key(scope));
    }

    fn mark_uncertain(&self, held: &HeldAttempt) {
        let current = {
            let mem = self.held.lock().unwrap_or_else(|p| p.into_inner());
            mem.clone()
        };
        if let Some(current) = current
            && current.scope == held.scope
            && current.attempt.key() == held.attempt.key()
        {
            self.persist(&HeldAttempt {
                uncertain: true,
                ..held.clone()
            });
        }
    }

    fn write_headers(
        &self,
        key: &str,
        content_type: &str,
        upload: Option<(&str, &str)>,
    ) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .send_headers()
            .into_iter()
            .filter(|(name, _)| {
                ![
                    "content-type",
                    "idempotency-key",
                    "x-file-name",
                    "x-legal-upload-recovery",
                ]
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .collect();
        out.push(("content-type".to_owned(), content_type.to_owned()));
        out.push(("idempotency-key".to_owned(), key.to_owned()));
        if let Some((name, _)) = upload {
            out.push(("x-file-name".to_owned(), escape(name)));
            out.push((
                "x-legal-upload-recovery".to_owned(),
                "status-v1".to_owned(),
            ));
        }
        out
    }

    fn enroll_headers(&self, key: &str, content_type: &str) -> Vec<(String, String)> {
        let mut out = self.write_headers(key, content_type, None);
        out.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("cookie")
                && !name.eq_ignore_ascii_case("authorization")
                && !name.eq_ignore_ascii_case("host")
                && !name.eq_ignore_ascii_case("origin")
                && !name.to_ascii_lowercase().starts_with("x-erpx-")
        });
        if let Some(origin) = enroll_origin_of(&self.base) {
            if let Some(host) = enroll_host_of(&origin) {
                out.push(("host".to_owned(), host));
            }
            out.push(("origin".to_owned(), origin));
        }
        out
    }

    fn pending_action(&self, scope: &str) -> Option<PendingAction> {
        if !valid_scope(scope) {
            return None;
        }
        let held = self.held_for(scope)?;
        Some(match &held.attempt {
            Attempt::Command { source, .. } => PendingAction {
                kind: PendingKind::Command,
                share_id: source.share_id.clone(),
                needs_file: false,
                name: None,
            },
            Attempt::Upload { source, name, .. } => PendingAction {
                kind: PendingKind::Upload,
                share_id: source.share_id.clone(),
                needs_file: self
                    .file_cache
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_none(),
                name: Some(name.clone()),
            },
        })
    }
}

impl<T: Transport + UploadTransport> HttpLegalPortalPort<T> {
    fn transmit<F: FnOnce() -> Result<TransportResponse, String>>(
        &self,
        held: &HeldAttempt,
        fingerprint: Option<String>,
        send: F,
    ) -> Result<CommandAck, LegalPortalError> {
        let reply = match send() {
            Ok(reply) => reply,
            Err(message) => {
                self.mark_uncertain(held);
                return Err(LegalPortalError::Unavailable(message));
            }
        };
        let status = reply.status;
        let definitive =
            (400..500).contains(&status) && !matches!(status, 408 | 429);
        let keep_unknown =
            held.uncertain && matches!(status, 401 | 403 | 404 | 409);
        let cleared = definitive && !keep_unknown;
        if cleared {
            self.clear_held(&held.scope);
        }
        let fail = |message: String, was_cleared: bool| {
            if !was_cleared {
                self.mark_uncertain(held);
            }
            LegalPortalError::Invalid(message)
        };
        let payload: Value = match serde_json::from_str(&reply.body) {
            Ok(value) => value,
            Err(_) => {
                return Err(fail(
                    if cleared {
                        "The request was rejected. Review the retained draft."
                    } else {
                        "The result could not be read. Check the previous result before sending another action."
                    }
                    .to_owned(),
                    cleared,
                ));
            }
        };
        if !(200..300).contains(&status) {
            let message = error_message(&reply.body).unwrap_or_else(|| {
                "The request was not acknowledged. Check the previous result.".to_owned()
            });
            return Err(fail(message, cleared));
        }
        let data = payload.get("data");
        if let Some(outcome) = data.and_then(|value| value.get("uploadOutcome")) {
            let valid = fingerprint.is_some()
                && status == 200
                && exact_keys(outcome, &["id", "outcome", "requestFingerprint"])
                && outcome.get("id").and_then(Value::as_str)
                    == Some(held.attempt.key())
                && outcome.get("outcome").and_then(Value::as_str) == Some("not-applied")
                && outcome
                    .get("requestFingerprint")
                    .and_then(Value::as_str)
                    == fingerprint.as_deref();
            if !valid {
                return Err(fail(
                    "The previous upload outcome could not be confirmed. Check its original request."
                        .to_owned(),
                    false,
                ));
            }
            self.clear_held(&held.scope);
            return Err(LegalPortalError::Invalid(
                "The previous upload was not applied because its source changed. Your selected file was retained. Review it and submit again with a new key."
                    .to_owned(),
            ));
        }
        let expected = match &held.attempt {
            Attempt::Command { source, .. } => source.share_id.clone(),
            Attempt::Upload { key, .. } => key.clone(),
        };
        let ack = match data {
            Some(value) if exact_keys(value, &["id"]) => {
                value.get("id").and_then(Value::as_str)
            }
            _ => None,
        };
        if ack != Some(expected.as_str()) {
            return Err(fail(
                "The response did not acknowledge this exact shared-document action. Check the previous result."
                    .to_owned(),
                false,
            ));
        }
        self.clear_held(&held.scope);
        Ok(CommandAck { id: expected })
    }

    fn do_command(
        &self,
        source: &CommandSource,
        scope: &str,
        input: &PortalCommandInput,
    ) -> Result<CommandAck, LegalPortalError> {
        valid_slug(&self.slug).map_err(FetchError::into_error)?;
        if !valid_scope(scope) {
            return Err(LegalPortalError::Invalid(
                "Invalid portal command.".into(),
            ));
        }
        validate_source(source)?;
        validate_input(input)?;
        let body = command_body(source, input);
        let held = match self.held_for(scope) {
            Some(held) => {
                let reuse = matches!(
                    &held.attempt,
                    Attempt::Command { source: prior, body: prior_body, .. }
                        if same_source(prior, source) && *prior_body == body
                );
                if !reuse {
                    return Err(LegalPortalError::Invalid(
                        "A previous action has an uncertain result. Check its original details before sending a different action."
                            .into(),
                    ));
                }
                held
            }
            None => HeldAttempt {
                scope: scope.to_owned(),
                attempt: Attempt::Command {
                    key: mint_uuid().ok_or_else(|| {
                        LegalPortalError::Invalid(
                            "Secure request key is unavailable. Reload the page, then try again."
                                .into(),
                        )
                    })?,
                    source: source.clone(),
                    body: body.clone(),
                },
                uncertain: false,
            },
        };
        self.persist(&held);
        let headers = self.write_headers(held.attempt.key(), "application/json", None);
        let url = self.url("");
        self.transmit(&held, None, || {
            self.transport.post(&url, &headers, &body)
        })
    }

    fn do_upload(
        &self,
        source: &CommandSource,
        scope: &str,
        file: &UploadFile,
    ) -> Result<CommandAck, LegalPortalError> {
        valid_slug(&self.slug).map_err(FetchError::into_error)?;
        if !valid_scope(scope) {
            return Err(LegalPortalError::Invalid(
                "Invalid portal command.".into(),
            ));
        }
        validate_source(source)?;
        let checksum = validate_upload_file(file)?;
        let size = file.bytes.len() as i64;
        let held = match self.held_for(scope) {
            Some(held) => {
                let reuse = matches!(
                    &held.attempt,
                    Attempt::Upload { source: prior, name, media_type, size: prior_size, checksum: prior_checksum, .. }
                        if same_source(prior, source)
                            && *name == file.name
                            && *media_type == file.media_type
                            && *prior_size == size
                            && *prior_checksum == checksum
                );
                if !reuse {
                    return Err(LegalPortalError::Invalid(
                        "A previous action has an uncertain result. Check its original details before sending a different file or action."
                            .into(),
                    ));
                }
                held
            }
            None => HeldAttempt {
                scope: scope.to_owned(),
                attempt: Attempt::Upload {
                    key: mint_uuid().ok_or_else(|| {
                        LegalPortalError::Invalid(
                            "Secure request key is unavailable. Reload the page, then try again."
                                .into(),
                        )
                    })?,
                    source: source.clone(),
                    name: file.name.clone(),
                    media_type: file.media_type.clone(),
                    size,
                    checksum: checksum.clone(),
                },
                uncertain: false,
            },
        };
        self.persist(&held);
        {
            let mut cache = self
                .file_cache
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            *cache = Some(Arc::new(file.clone()));
        }
        let fingerprint = Some(upload_request_fingerprint(
            &source.share_id,
            &file.name,
            &file.media_type,
            file.bytes.len(),
            &checksum,
        ));
        let headers = self.write_headers(
            held.attempt.key(),
            &file.media_type,
            Some((&file.name, &file.media_type)),
        );
        let url = self.url(&format!("/{}/upload", escape(&source.share_id)));
        let result = self.transmit(&held, fingerprint, || {
            self.transport.post_bytes(&url, &headers, &file.bytes)
        });
        if result.is_ok() {
            let mut cache = self
                .file_cache
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            *cache = None;
        }
        result
    }

    fn do_recover(
        &self,
        scope: &str,
        file: Option<&UploadFile>,
    ) -> Result<Option<CommandAck>, LegalPortalError> {
        valid_slug(&self.slug).map_err(FetchError::into_error)?;
        if !valid_scope(scope) {
            return Err(LegalPortalError::Invalid(
                "Invalid portal command.".into(),
            ));
        }
        let Some(held) = self.held_for(scope) else {
            return Ok(None);
        };
        match &held.attempt {
            Attempt::Command { .. } => {
                let attempt = held.attempt.clone();
                let body = match &attempt {
                    Attempt::Command { body, .. } => body.clone(),
                    Attempt::Upload { .. } => String::new(),
                };
                self.persist(&held);
                let headers =
                    self.write_headers(held.attempt.key(), "application/json", None);
                let url = self.url("");
                self.transmit(&held, None, || {
                    self.transport.post(&url, &headers, &body)
                })
                .map(Some)
            }
            Attempt::Upload { source, .. } => {
                let source = source.clone();
                let cached = {
                    let cache = self
                        .file_cache
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner());
                    cache.clone()
                };
                let chosen = match file {
                    Some(file) => file,
                    None => match cached {
                        Some(cache) => {
                            return self.do_upload(&source, scope, &cache).map(Some);
                        }
                        None => {
                            return Err(LegalPortalError::Invalid(
                                "Reselect the same original file to check the previous upload."
                                    .into(),
                            ));
                        }
                    },
                };
                self.do_upload(&source, scope, chosen).map(Some)
            }
        }
    }

    fn download_url_inner(&self, share_id: &str) -> Result<String, LegalPortalError> {
        valid_slug(&self.slug).map_err(FetchError::into_error)?;
        detail_id(share_id)?;
        if RESERVED.contains(&share_id) {
            return Err(LegalPortalError::Invalid(
                "choose a current Legal portal share".into(),
            ));
        }
        Ok(self.url(&format!("/{}/download", escape(share_id))))
    }
}

impl<T: Transport + UploadTransport + Send + Sync> LegalPortalPort
    for HttpLegalPortalPort<T>
{
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>> {
        Box::pin(async move { self.fetch_list() })
    }

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>> {
        Box::pin(async move { self.fetch_get(share_id) })
    }

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot> {
        Box::pin(async move { self.fetch_snapshot(share_id) })
    }

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference> {
        Box::pin(async move { self.fetch_preferences() })
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PreferenceInput,
    ) -> Fut<'a, PortalPreference> {
        Box::pin(async move {
            self.begin()?;
            let result = self.fetch_save_preferences(input);
            self.end();
            result
        })
    }

    fn enroll<'a>(&'a self, input: &'a EnrollInput) -> Fut<'a, ()> {
        Box::pin(async move {
            self.begin()?;
            let result = self.fetch_enroll(input);
            self.end();
            result
        })
    }

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String> {
        Box::pin(async move { self.fetch_continue(share_id) })
    }

    fn pending(&self, scope: &str) -> Option<PendingAction> {
        self.pending_action(scope)
    }

    fn command<'a>(
        &'a self,
        source: &'a CommandSource,
        scope: &'a str,
        input: &'a PortalCommandInput,
    ) -> Fut<'a, CommandAck> {
        Box::pin(async move {
            self.begin()?;
            let result = self.do_command(source, scope, input);
            self.end();
            result
        })
    }

    fn upload<'a>(
        &'a self,
        source: &'a CommandSource,
        scope: &'a str,
        file: &'a UploadFile,
    ) -> Fut<'a, CommandAck> {
        Box::pin(async move {
            self.begin()?;
            let result = self.do_upload(source, scope, file);
            self.end();
            result
        })
    }

    fn recover<'a>(
        &'a self,
        scope: &'a str,
        file: Option<&'a UploadFile>,
    ) -> Fut<'a, Option<CommandAck>> {
        Box::pin(async move {
            self.begin()?;
            let result = self.do_recover(scope, file);
            self.end();
            result
        })
    }

    fn download_url(&self, share_id: &str) -> Result<String, LegalPortalError> {
        self.download_url_inner(share_id)
    }
}

enum FetchError {
    Transport(String),
    Http {
        status: u16,
        code: Option<String>,
        message: String,
    },
    Invalid(String),
}

impl FetchError {
    fn into_error(self) -> LegalPortalError {
        match self {
            FetchError::Transport(message) => LegalPortalError::Unavailable(message),
            FetchError::Invalid(message) => LegalPortalError::Invalid(message),
            FetchError::Http {
                status, message, ..
            } => match status {
                401 => LegalPortalError::Unauthorized,
                403 => LegalPortalError::Forbidden(message),
                404 => LegalPortalError::NotFound,
                409 => LegalPortalError::Conflict(message),
                400 | 422 => LegalPortalError::Invalid(message),
                _ => LegalPortalError::Unavailable(message),
            },
        }
    }
}

fn malformed() -> LegalPortalError {
    LegalPortalError::Unavailable("malformed row in Legal portal response".into())
}

fn valid_slug(slug: &str) -> Result<(), FetchError> {
    if slug.is_empty() {
        return Err(FetchError::Invalid("holding slug is required".into()));
    }
    if !erpx_client::slug(slug) {
        return Err(FetchError::Invalid("choose a current Legal portal".into()));
    }
    Ok(())
}

fn detail_id(id: &str) -> Result<(), LegalPortalError> {
    if id.is_empty() {
        return Err(LegalPortalError::Invalid("record id is required".into()));
    }
    if id.encode_utf16().count() > 200 || id.contains('/') || id.chars().any(char::is_control) {
        return Err(LegalPortalError::Invalid(
            "choose a current Legal portal share".into(),
        ));
    }
    Ok(())
}

fn valid_target(value: &str, slug: &str) -> bool {
    !value.is_empty()
        && value.len() <= 2048
        && value.starts_with(&format!("/legal-portal/{slug}?share="))
        && !value.contains("..")
        && !value.contains("//")
        && !value.contains('\\')
        && !value.chars().any(char::is_control)
}

fn data_of(body: &str) -> Result<Value, LegalPortalError> {
    legal_wire::data_of(body).map_err(LegalPortalError::Unavailable)
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    erpx_client::wire::text_of(row, key).map(str::to_owned)
}

fn bounded_text(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key)?;
    legal_wire::bounded_text_value(&value, false).then_some(value)
}

fn safe_int(row: &Value, key: &str) -> Option<i64> {
    legal_wire::safe_int(row.get(key)?)
}

fn exact_keys(row: &Value, want: &[&str]) -> bool {
    legal_wire::exact_keys(row, want)
}

fn shares_of(data: &Value) -> Result<Vec<Share>, LegalPortalError> {
    if !data.is_array() {
        return Err(LegalPortalError::Unavailable(
            "missing shares in Legal portal response".into(),
        ));
    }
    let wires = legal_wire::shares_wire(data, false).ok_or_else(malformed)?;
    Ok(wires
        .into_iter()
        .map(|wire| Share {
            id: wire.id,
            document_id: wire.document_id,
            expires_at: wire.expires_at,
            user_id: wire.user_id,
            name: wire.name,
            version: wire.version,
            checksum: wire.checksum,
        })
        .collect())
}

fn preference_of(data: &Value) -> Result<PortalPreference, LegalPortalError> {
    let wire = legal_wire::preference_wire(data).ok_or_else(malformed)?;
    Ok(PortalPreference {
        pinned_ids: wire.pinned_ids,
        version: wire.version,
    })
}

fn row_text(row: &Value, key: &str) -> Option<String> {
    match row.get(key) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Null) | None => Some(String::new()),
        _ => None,
    }
}

fn doc_of(row: &Value) -> Option<DocSummary> {
    if !row.is_object() {
        return None;
    }
    let body = match row.get("body") {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        _ => return None,
    };
    Some(DocSummary {
        name: bounded_text(row, "name")?,
        body,
        version: safe_int(row, "version").filter(|value| *value >= 0)?,
        checksum: bounded_text(row, "checksum")?,
    })
}

fn comment_of(row: &Value) -> Option<CommentRow> {
    if !row.is_object() {
        return None;
    }
    Some(CommentRow {
        body: row_text(row, "body")?,
        created_at: safe_int(row, "created_at").filter(|value| *value >= 0)?,
    })
}

fn envelope_of(row: &Value) -> Option<EnvelopeRow> {
    if !row.is_object() {
        return None;
    }
    let id = row_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    Some(EnvelopeRow {
        id,
        state: row_text(row, "state")?,
        consent: row_text(row, "consent")?,
        signer_state: row_text(row, "signer_state")?,
        expires_at: safe_int(row, "expires_at").filter(|value| *value >= 0)?,
    })
}

fn billing_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn billing_of(row: &Value) -> Option<BillingRow> {
    if !row.is_object() {
        return None;
    }
    let id = row_text(row, "id")?;
    if id.is_empty() {
        return None;
    }
    let data = row.get("data");
    if data.is_some_and(|value| !value.is_null() && !value.is_object()) {
        return None;
    }
    let cell = data.and_then(Value::as_object);
    Some(BillingRow {
        id,
        title: row_text(row, "title")?,
        state: row_text(row, "state")?,
        minutes: billing_text(cell.and_then(|object| object.get("minutes"))),
        amount: billing_text(cell.and_then(|object| object.get("amount"))),
    })
}

fn purchase_of(row: &Value) -> Option<Option<PortalPurchase>> {
    match row.get("purchase") {
        None => Some(None),
        Some(value) => legal_wire::purchase_wire(value, false).map(|wire| {
            Some(PortalPurchase {
                settle_existing: wire.settle_existing,
                history: wire.history,
                revision: wire.revision,
            })
        }),
    }
}

fn rows_of<T>(
    data: &Value,
    key: &str,
    cap: usize,
    of: fn(&Value) -> Option<T>,
) -> Result<Vec<T>, LegalPortalError> {
    let rows = data.get(key).and_then(Value::as_array).ok_or_else(|| {
        LegalPortalError::Unavailable(format!("missing {key} in Legal portal response"))
    })?;
    if rows.len() > cap {
        return Err(malformed());
    }
    rows.iter()
        .map(of)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(malformed)
}

fn detail_of(
    data: &Value,
    want: &str,
    from_snapshot: bool,
) -> Result<ShareDetail, LegalPortalError> {
    if !data.is_object() {
        return Err(malformed());
    }
    let allowed: &[&str] = &[
        "billing",
        "comments",
        "doc",
        "envelopes",
        "kind",
        "purchase",
        "shareId",
        "signingEnabled",
    ];
    let keys: Vec<&str> = data
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    if from_snapshot && !keys.contains(&"signingEnabled") {
        return Err(malformed());
    }
    if !keys.iter().all(|key| allowed.contains(key)) {
        return Err(malformed());
    }
    for key in ["shareId", "kind", "doc", "comments", "envelopes", "billing"] {
        if !keys.contains(&key) {
            return Err(malformed());
        }
    }
    let share_id = bounded_text(data, "shareId").ok_or_else(malformed)?;
    if share_id != want {
        return Err(LegalPortalError::Unavailable(
            "share id mismatch in Legal portal response".into(),
        ));
    }
    let signing_enabled = match data.get("signingEnabled") {
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(malformed()),
        None => false,
    };
    if from_snapshot && signing_enabled {
        return Err(malformed());
    }
    let doc = data.get("doc").and_then(doc_of).ok_or_else(|| {
        LegalPortalError::Unavailable("shared document unavailable in Legal portal response".into())
    })?;
    Ok(ShareDetail {
        share_id,
        kind: bounded_text(data, "kind").ok_or_else(malformed)?,
        doc,
        comments: rows_of(data, "comments", MAX_COMMENTS, comment_of)?,
        envelopes: rows_of(data, "envelopes", MAX_ENVELOPES, envelope_of)?,
        billing: rows_of(data, "billing", MAX_BILLING, billing_of)?,
        signing_enabled,
        purchase: purchase_of(data).ok_or_else(malformed)?,
    })
}

fn snapshot_of(data: &Value, selected: Option<&str>) -> Result<Snapshot, LegalPortalError> {
    let scope = legal_wire::snapshot_head(data, selected).ok_or_else(malformed)?;
    let shares = shares_of(data.get("initial").ok_or_else(|| {
        LegalPortalError::Unavailable("missing shares in Legal portal response".into())
    })?)?;
    let preferences = match data.get("preferences") {
        Some(value) => preference_of(value)?,
        None => return Err(malformed()),
    };
    let detail = match selected {
        Some(want) => Some(detail_of(
            data.get("initialDetail").ok_or_else(malformed)?,
            want,
            true,
        )?),
        None => None,
    };
    Ok(Snapshot {
        shares,
        detail,
        preferences,
        command_scope: scope,
    })
}

#[derive(Clone, Debug, PartialEq)]
enum Attempt {
    Command {
        key: String,
        source: CommandSource,
        body: String,
    },
    Upload {
        key: String,
        source: CommandSource,
        name: String,
        media_type: String,
        size: i64,
        checksum: String,
    },
}

impl Attempt {
    fn key(&self) -> &str {
        match self {
            Attempt::Command { key, .. } => key,
            Attempt::Upload { key, .. } => key,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct HeldAttempt {
    scope: String,
    attempt: Attempt,
    uncertain: bool,
}

fn units(value: &str) -> usize {
    value.encode_utf16().count()
}

fn valid_scope(scope: &str) -> bool {
    legal_wire::valid_command_scope(scope)
}

fn enroll_origin_of(base: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    let (scheme, rest) = base.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    if rest.is_empty()
        || rest.contains(['/', '?', '#', '@'])
        || rest.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return None;
    }
    let (host, port) = if let Some(bracket) = rest.strip_prefix('[') {
        let (inside, tail) = bracket.split_once(']')?;
        if inside.is_empty() {
            return None;
        }
        let port = if tail.is_empty() {
            None
        } else {
            Some(tail.strip_prefix(':')?)
        };
        (format!("[{}]", inside.to_ascii_lowercase()), port)
    } else {
        match rest.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (rest.to_owned(), None),
        }
    };
    if host.is_empty() || (!host.starts_with('[') && host.contains(':')) {
        return None;
    }
    if let Some(port) = port
        && !((1..=5).contains(&port.len())
            && !(port.len() > 1 && port.starts_with('0'))
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && port.parse::<u16>().is_ok_and(|value| value > 0))
    {
        return None;
    }
    let host = host.to_ascii_lowercase();
    if scheme == "http" && !matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]") {
        return None;
    }
    match port {
        Some(port) => Some(format!("{scheme}://{host}:{port}")),
        None => Some(format!("{scheme}://{host}")),
    }
}

fn enroll_host_of(origin: &str) -> Option<String> {
    let checked = enroll_origin_of(origin)?;
    checked.split_once("://").map(|(_, rest)| rest.to_owned())
}

pub fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

fn mint_uuid() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &nonce[0..8],
        &nonce[8..12],
        &nonce[12..16],
        &nonce[16..20],
        &nonce[20..32]
    ))
}

fn same_source(a: &CommandSource, b: &CommandSource) -> bool {
    a.share_id == b.share_id && a.version == b.version && a.checksum == b.checksum
}

fn validate_source(source: &CommandSource) -> Result<(), LegalPortalError> {
    detail_id(&source.share_id)?;
    if source.version < 0
        || source.version > legal_wire::SAFE_INT
        || source.checksum.is_empty()
        || source.checksum.len() > MAX_TEXT_BYTES
    {
        return Err(LegalPortalError::Invalid(
            "Use the original shared-document action.".into(),
        ));
    }
    Ok(())
}

fn preference_body(input: &PreferenceInput) -> Result<String, LegalPortalError> {
    let invalid = || LegalPortalError::Invalid("Choose up to six unique shortcuts.".into());
    if !(0..=legal_wire::SAFE_INT).contains(&input.expected_version) {
        return Err(invalid());
    }
    if let Some(pins) = &input.pinned_ids {
        let mut seen = BTreeSet::new();
        if pins.len() > MAX_PINS
            || pins.iter().any(|pin| {
                let units = pin.encode_utf16().count();
                units == 0 || units > MAX_PIN_UNITS || !seen.insert(pin.as_str())
            })
        {
            return Err(invalid());
        }
    }
    let mut object = Map::new();
    object.insert(
        "expectedVersion".to_owned(),
        serde_json::json!(input.expected_version),
    );
    object.insert(
        "pinnedIds".to_owned(),
        serde_json::to_value(&input.pinned_ids).map_err(|_| invalid())?,
    );
    let body = Value::Object(object).to_string();
    if body.len() > MAX_PREFERENCE_BODY {
        return Err(LegalPortalError::Invalid("Request exceeds 4 KB.".into()));
    }
    Ok(body)
}

fn enroll_body(input: &EnrollInput) -> Result<String, LegalPortalError> {
    let name = input.name.trim();
    if input.token.is_empty()
        || units(&input.token) > MAX_ENROLL_TOKEN_UNITS
        || !(1..=MAX_ENROLL_NAME_UNITS).contains(&units(name))
        || !(MIN_ENROLL_PASSWORD_UNITS..=MAX_ENROLL_PASSWORD_UNITS)
            .contains(&units(&input.password))
    {
        return Err(LegalPortalError::Invalid("Invalid input.".into()));
    }
    let mut object = Map::new();
    object.insert(
        "token".to_owned(),
        Value::String(input.token.clone()),
    );
    object.insert("name".to_owned(), Value::String(name.to_owned()));
    object.insert(
        "password".to_owned(),
        Value::String(input.password.clone()),
    );
    let body = Value::Object(object).to_string();
    if body.len() > MAX_ENROLL_BODY {
        return Err(LegalPortalError::Invalid("Request exceeds 16 KB.".into()));
    }
    Ok(body)
}

fn invalid_billing() -> LegalPortalError {
    LegalPortalError::Invalid("Invalid billing submission.".into())
}

fn validate_input(input: &PortalCommandInput) -> Result<(), LegalPortalError> {
    if !COMMAND_ACTIONS.contains(&input.action.as_str()) {
        return Err(LegalPortalError::Invalid(
            "Use the original shared-document action.".into(),
        ));
    }
    if matches!(input.action.as_str(), "sign" | "decline") {
        return Err(LegalPortalError::Invalid(SIGNING_REFUSED.to_owned()));
    }
    match input.action.as_str() {
        "comment" => {
            let body = input
                .body
                .as_deref()
                .filter(|text| !text.trim().is_empty())
                .ok_or_else(|| LegalPortalError::Invalid("Enter a comment.".into()))?;
            if units(body) > MAX_COMMAND_BODY_UNITS {
                return Err(LegalPortalError::Invalid(
                    "Invalid portal command.".into(),
                ));
            }
        }
        "view" => {
            let envelope = input.envelope_id.as_deref().unwrap_or("");
            detail_id(envelope)
                .map_err(|_| LegalPortalError::Invalid("Invalid portal command.".into()))?;
        }
        "billing.submit" => {
            let billing = input.billing.as_ref().ok_or_else(invalid_billing)?;
            validate_billing(billing)?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_billing(billing: &BillingInput) -> Result<(), LegalPortalError> {
    if !matches!(billing.entry_type.as_str(), "time" | "fee" | "invoice") {
        return Err(invalid_billing());
    }
    for text in [&billing.description, &billing.evidence] {
        let trimmed = text.trim();
        if units(trimmed) < 3 || units(trimmed) > MAX_BILLING_TEXT_UNITS {
            return Err(invalid_billing());
        }
    }
    let minutes: i64 = billing
        .minutes
        .trim()
        .parse()
        .map_err(|_| invalid_billing())?;
    if !(0..=MAX_BILLING_MINUTES).contains(&minutes) {
        return Err(invalid_billing());
    }
    let amount: i64 = billing
        .amount
        .trim()
        .parse()
        .map_err(|_| invalid_billing())?;
    if amount < 0 {
        return Err(invalid_billing());
    }
    if billing.entry_type == "time" && amount != 0 {
        return Err(LegalPortalError::Invalid(
            "Submit charges separately as a fee or invoice.".into(),
        ));
    }
    Ok(())
}

fn command_body(source: &CommandSource, input: &PortalCommandInput) -> String {
    let mut object = Map::new();
    object.insert("action".to_owned(), Value::String(input.action.clone()));
    object.insert(
        "shareId".to_owned(),
        Value::String(source.share_id.clone()),
    );
    if let Some(envelope_id) = &input.envelope_id {
        object.insert("envelopeId".to_owned(), Value::String(envelope_id.clone()));
    }
    if let Some(body) = &input.body {
        object.insert("body".to_owned(), Value::String(body.clone()));
    }
    if let Some(consent) = &input.consent {
        object.insert("consent".to_owned(), Value::String(consent.clone()));
    }
    if let Some(billing) = &input.billing {
        object.insert(
            "entryType".to_owned(),
            Value::String(billing.entry_type.clone()),
        );
        object.insert(
            "description".to_owned(),
            Value::String(billing.description.clone()),
        );
        object.insert("minutes".to_owned(), Value::String(billing.minutes.clone()));
        object.insert("amount".to_owned(), Value::String(billing.amount.clone()));
        object.insert(
            "evidence".to_owned(),
            Value::String(billing.evidence.clone()),
        );
    }
    Value::Object(object).to_string()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn upload_fingerprint_input(
    share_id: &str,
    name: &str,
    media_type: &str,
    byte_len: usize,
    checksum: &str,
) -> String {
    serde_json::json!([share_id, name, media_type, byte_len, checksum]).to_string()
}

pub fn upload_request_fingerprint(
    share_id: &str,
    name: &str,
    media_type: &str,
    byte_len: usize,
    checksum: &str,
) -> String {
    sha256_hex(upload_fingerprint_input(share_id, name, media_type, byte_len, checksum).as_bytes())
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if lowered == UPLOAD_PDF_MEDIA || lowered == UPLOAD_DOCX_MEDIA {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    if lowered.ends_with(".pdf") {
        Some(UPLOAD_PDF_MEDIA.to_owned())
    } else if lowered.ends_with(".docx") {
        Some(UPLOAD_DOCX_MEDIA.to_owned())
    } else {
        None
    }
}

fn validate_upload_file(file: &UploadFile) -> Result<String, LegalPortalError> {
    if file.name.is_empty()
        || units(&file.name) > MAX_UPLOAD_NAME_UNITS
        || file.name.chars().any(char::is_control)
    {
        return Err(LegalPortalError::Invalid(
            "Invalid portal upload.".into(),
        ));
    }
    let select = || {
        LegalPortalError::Invalid(
            "Select a PDF or DOCX between 1 byte and 10 MB.".into(),
        )
    };
    if file.bytes.is_empty() || file.bytes.len() > MAX_UPLOAD_BYTES {
        return Err(select());
    }
    let magic = (file.media_type == UPLOAD_PDF_MEDIA && file.bytes.starts_with(b"%PDF-"))
        || (file.media_type == UPLOAD_DOCX_MEDIA && file.bytes.starts_with(b"PK\x03\x04"));
    if !magic {
        return Err(select());
    }
    Ok(sha256_hex(&file.bytes))
}

fn storage_key(scope: &str) -> String {
    format!("erpx:legal-portal:{scope}")
}

#[cfg(target_arch = "wasm32")]
fn storage_get(key: &str) -> Option<String> {
    web_sys::window()?
        .session_storage()
        .ok()
        .flatten()?
        .get_item(key)
        .ok()
        .flatten()
}

#[cfg(not(target_arch = "wasm32"))]
fn storage_get(_key: &str) -> Option<String> {
    None
}

#[cfg(target_arch = "wasm32")]
fn storage_set(key: &str, value: &str) {
    if let Some(storage) = web_sys::window()
        .and_then(|window| window.session_storage().ok().flatten())
    {
        let _ = storage.set_item(key, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn storage_set(_key: &str, _value: &str) {}

#[cfg(target_arch = "wasm32")]
fn storage_remove(key: &str) {
    if let Some(storage) = web_sys::window()
        .and_then(|window| window.session_storage().ok().flatten())
    {
        let _ = storage.remove_item(key);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn storage_remove(_key: &str) {}

fn serialize_held(held: &HeldAttempt, base_url: &str, scope_stamp: &str) -> String {
    let mut object = Map::new();
    object.insert(
        "scopeStamp".to_owned(),
        Value::String(scope_stamp.to_owned()),
    );
    match &held.attempt {
        Attempt::Command { key, source, body } => {
            object.insert("kind".to_owned(), Value::String("command".to_owned()));
            object.insert("path".to_owned(), Value::String(base_url.to_owned()));
            object.insert("key".to_owned(), Value::String(key.clone()));
            object.insert("source".to_owned(), source_json(source));
            object.insert("body".to_owned(), Value::String(body.clone()));
        }
        Attempt::Upload {
            key,
            source,
            name,
            media_type,
            size,
            checksum,
        } => {
            object.insert("kind".to_owned(), Value::String("upload".to_owned()));
            object.insert(
                "path".to_owned(),
                Value::String(format!("{}/{}/upload", base_url, escape(&source.share_id))),
            );
            object.insert("key".to_owned(), Value::String(key.clone()));
            object.insert("source".to_owned(), source_json(source));
            object.insert("name".to_owned(), Value::String(name.clone()));
            object.insert(
                "mediaType".to_owned(),
                Value::String(media_type.clone()),
            );
            object.insert("size".to_owned(), serde_json::json!(*size));
            object.insert("checksum".to_owned(), Value::String(checksum.clone()));
        }
    }
    object.insert("uncertain".to_owned(), Value::Bool(held.uncertain));
    Value::Object(object).to_string()
}

fn source_json(source: &CommandSource) -> Value {
    let mut object = Map::new();
    object.insert(
        "shareId".to_owned(),
        Value::String(source.share_id.clone()),
    );
    object.insert("version".to_owned(), serde_json::json!(source.version));
    object.insert(
        "checksum".to_owned(),
        Value::String(source.checksum.clone()),
    );
    Value::Object(object)
}

fn saved_int(value: &Value) -> Option<i64> {
    legal_wire::safe_int(value)
}

fn saved_source(value: &Value) -> Option<CommandSource> {
    Some(CommandSource {
        share_id: value.get("shareId")?.as_str()?.to_owned(),
        version: saved_int(value.get("version")?)?,
        checksum: value.get("checksum")?.as_str()?.to_owned(),
    })
}

fn attempt_from_saved(raw: &str, base_url: &str, scope_stamp: &str) -> Option<(Attempt, bool)> {
    let saved: Value = serde_json::from_str(raw).ok()?;
    if saved.get("scopeStamp")?.as_str()? != scope_stamp {
        return None;
    }
    let source = saved_source(saved.get("source")?)?;
    let key = saved.get("key")?.as_str()?.to_owned();
    let uncertain = saved.get("uncertain")?.as_bool()?;
    let path = saved.get("path")?.as_str()?;
    let attempt = match saved.get("kind")?.as_str()? {
        "command" => {
            if path != base_url {
                return None;
            }
            let body = saved.get("body")?.as_str()?.to_owned();
            let parsed: Value = serde_json::from_str(&body).ok()?;
            if parsed.get("shareId").and_then(Value::as_str) != Some(source.share_id.as_str())
                || !matches!(
                    parsed.get("action").and_then(Value::as_str),
                    Some("accept" | "comment" | "view" | "billing.submit")
                )
            {
                return None;
            }
            Attempt::Command { key, source, body }
        }
        "upload" => {
            let want_path =
                format!("{}/{}/upload", base_url, escape(&source.share_id));
            if path != want_path {
                return None;
            }
            Attempt::Upload {
                key,
                source,
                name: saved.get("name")?.as_str()?.to_owned(),
                media_type: saved.get("mediaType")?.as_str()?.to_owned(),
                size: saved_int(saved.get("size")?)?,
                checksum: saved.get("checksum")?.as_str()?.to_owned(),
            }
        }
        _ => return None,
    };
    Some((attempt, uncertain))
}

#[cfg(target_arch = "wasm32")]
impl UploadTransport for erpx_client::Browser {
    fn post_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        let xhr = web_sys::XmlHttpRequest::new().map_err(xhr_text)?;
        xhr.open_with_async("POST", url, false).map_err(xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(xhr_text)?;
            }
        }
        let array = js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(xhr_text)?;
        Ok(TransportResponse {
            status: xhr.status().map_err(xhr_text)?,
            body: xhr.response_text().map_err(xhr_text)?.unwrap_or_default(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
fn xhr_text(error: web_sys::wasm_bindgen::JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "browser request failed: network unavailable".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        posts: Mutex<Vec<(String, Vec<(String, String)>, String)>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                posts: Mutex::new(Vec::new()),
            }
        }
    }

    impl Transport for Fake {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts.lock().unwrap().push((
                url.to_owned(),
                headers.to_owned(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"id":"s1"}}"#.to_owned(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    impl UploadTransport for Fake {
        fn post_bytes(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &[u8],
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: r#"{"data":{"id":"s1"}}"#.to_owned(),
            })
        }
    }

    struct Scripted {
        posts: Mutex<Vec<(String, Vec<(String, String)>, String)>>,
        replies: Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
    }

    impl Scripted {
        fn new(replies: Vec<Result<TransportResponse, String>>) -> Self {
            Self {
                posts: Mutex::new(Vec::new()),
                replies: Mutex::new(replies.into()),
            }
        }
    }

    impl Transport for Scripted {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.posts.lock().unwrap().push((
                url.to_owned(),
                headers.to_owned(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("no scripted reply".to_owned()))
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    impl UploadTransport for Scripted {
        fn post_bytes(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &[u8],
        ) -> Result<TransportResponse, String> {
            self.post(url, headers, &String::from_utf8_lossy(body))
        }
    }

    fn scripted_reply(status: u16, body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: body.to_owned(),
        })
    }

    fn port() -> HttpLegalPortalPort<Fake> {
        HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Fake::new())
    }

    fn source() -> CommandSource {
        CommandSource {
            share_id: "s1".to_owned(),
            version: 2,
            checksum: "sum1".to_owned(),
        }
    }

    fn scope() -> String {
        "a".repeat(64)
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn authorized_accept_posts_exact_owner_wire_shape() {
        let port = port();
        let ack = port
            .do_command(&source(), &scope(), &PortalCommandInput::accept())
            .expect("accept command");
        assert_eq!(ack.id, "s1");
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].0, "http://127.0.0.1:4100/api/legal-portal/acme");
        assert_eq!(posts[0].2, r#"{"action":"accept","shareId":"s1"}"#);
        let key = header(&posts[0].1, "idempotency-key").expect("key header");
        assert!(valid_uuid(key), "{key}");
        assert_eq!(
            header(&posts[0].1, "content-type"),
            Some("application/json")
        );
        assert_eq!(port.pending_action(&scope()), None);
    }

    #[test]
    fn sign_is_denied_before_transport() {
        let port = port();
        let input = PortalCommandInput::sign("e1".to_owned(), "I agree".to_owned());
        assert_eq!(
            port.do_command(&source(), &scope(), &input),
            Err(LegalPortalError::Invalid(SIGNING_REFUSED.to_owned()))
        );
        assert!(port.transport.posts.lock().unwrap().is_empty());
        assert_eq!(port.pending_action(&scope()), None);
    }

    #[test]
    fn decline_is_denied_before_transport() {
        let port = port();
        let input = PortalCommandInput::decline("e1".to_owned());
        assert_eq!(
            port.do_command(&source(), &scope(), &input),
            Err(LegalPortalError::Invalid(SIGNING_REFUSED.to_owned()))
        );
        assert!(port.transport.posts.lock().unwrap().is_empty());
        assert_eq!(port.pending_action(&scope()), None);
    }

    #[test]
    fn malformed_sign_and_decline_are_refused_without_field_detail() {
        let port = port();
        let refused = Err(LegalPortalError::Invalid(SIGNING_REFUSED.to_owned()));
        let sign = PortalCommandInput::sign("bad/id".to_owned(), String::new());
        assert_eq!(port.do_command(&source(), &scope(), &sign), refused);
        let decline = PortalCommandInput::decline(String::new());
        assert_eq!(port.do_command(&source(), &scope(), &decline), refused);
        assert!(port.transport.posts.lock().unwrap().is_empty());
        assert_eq!(port.pending_action(&scope()), None);
    }

    #[test]
    fn stale_window_identity_never_overrides_current_scope() {
        let stale: Vec<(String, String)> = [
            ("host", "acme.jesadakorn.com"),
            ("authorization", "Bearer current"),
            ("x-custom", "kept"),
            ("x-erpx-context-company", "stale-company"),
            ("x-erpx-context-assignment", "stale-assignment"),
            ("x-erpx-context-revision", "99"),
            ("x-erpx-context-assignment-version", "99"),
            ("x-erpx-workspace-branch", "stale-branch"),
            ("x-erpx-workspace-department", "stale-department"),
            ("X-ERPX-CONTEXT-USER", "stale-user"),
            ("x-erpx-context-user", "stale-user-2"),
            ("x-erpx-context-role", "stale-role"),
            ("x-erpx-context-roles", "stale-roles"),
            ("x-erpx-context-module", "stale-module"),
            ("x-erpx-context-destination", "stale-destination"),
            ("x-erpx-context-proof", "stale-proof"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let absent = [
            "x-erpx-context-role",
            "x-erpx-context-roles",
            "x-erpx-context-module",
            "x-erpx-context-destination",
            "x-erpx-context-proof",
        ];
        let current = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            Fake::new(),
        )
        .with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("legal".to_owned()),
            )
            .expect("test context"),
        )
        .with_context_user("u-1");
        let headers = current.send_headers();
        assert_eq!(values(&headers, "x-erpx-context-company"), ["company-1"]);
        assert_eq!(values(&headers, "x-erpx-context-assignment"), ["assign-1"]);
        assert_eq!(values(&headers, "x-erpx-context-revision"), ["7"]);
        assert_eq!(
            values(&headers, "x-erpx-context-assignment-version"),
            ["3"]
        );
        assert_eq!(values(&headers, "x-erpx-workspace-branch"), ["main"]);
        assert_eq!(values(&headers, "x-erpx-workspace-department"), ["legal"]);
        assert_eq!(values(&headers, "x-erpx-context-user"), ["u-1"]);
        for name in absent {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(&headers, "host"), ["acme.jesadakorn.com"]);
        assert_eq!(values(&headers, "authorization"), ["Bearer current"]);
        assert_eq!(values(&headers, "x-custom"), ["kept"]);
        let unscoped = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale,
            Fake::new(),
        )
        .with_context_user("");
        let headers = unscoped.send_headers();
        for name in [
            "x-erpx-context-company",
            "x-erpx-context-assignment",
            "x-erpx-context-revision",
            "x-erpx-context-assignment-version",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
            "x-erpx-context-user",
        ] {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        for name in absent {
            assert!(values(&headers, name).is_empty(), "{name}");
        }
        assert_eq!(values(&headers, "host"), ["acme.jesadakorn.com"]);
        assert_eq!(values(&headers, "authorization"), ["Bearer current"]);
        assert_eq!(values(&headers, "x-custom"), ["kept"]);
    }

    #[test]
    fn stale_context_record_stripped_from_get_and_post_headers() {
        let stale: Vec<(String, String)> = [
            ("authorization", "Bearer current"),
            ("x-custom", "kept"),
            ("x-erpx-context-record", "stale-record"),
            ("X-ERPX-CONTEXT-RECORD", "stale-record-2"),
            ("x-erpx-context-company", "stale-company"),
            ("x-erpx-context-user", "stale-user"),
            ("x-erpx-context-module", "stale-module"),
            ("content-type", "text/plain"),
            ("idempotency-key", "stale-key"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let scoped = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale.clone(),
            Fake::new(),
        )
        .with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("legal".to_owned()),
            )
            .expect("test context"),
        )
        .with_context_user("u-1");
        let get_headers = scoped.send_headers();
        assert!(values(&get_headers, "x-erpx-context-record").is_empty());
        assert_eq!(values(&get_headers, "x-erpx-context-company"), ["company-1"]);
        assert_eq!(values(&get_headers, "x-erpx-context-user"), ["u-1"]);
        assert!(values(&get_headers, "x-erpx-context-module").is_empty());
        assert_eq!(values(&get_headers, "authorization"), ["Bearer current"]);
        assert_eq!(values(&get_headers, "x-custom"), ["kept"]);
        let post_headers = scoped.write_headers("key-1", "application/json", None);
        assert!(values(&post_headers, "x-erpx-context-record").is_empty());
        assert_eq!(values(&post_headers, "content-type"), ["application/json"]);
        assert_eq!(values(&post_headers, "idempotency-key"), ["key-1"]);
        assert_eq!(values(&post_headers, "x-erpx-context-company"), ["company-1"]);
        let enroll = scoped.enroll_headers("key-2", "application/json");
        assert!(values(&enroll, "x-erpx-context-record").is_empty());
        assert!(values(&enroll, "authorization").is_empty());
        assert!(values(&enroll, "cookie").is_empty());
        assert_eq!(values(&enroll, "origin"), ["http://127.0.0.1:4100"]);
        assert_eq!(values(&enroll, "host"), ["127.0.0.1:4100"]);
        let unscoped = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale,
            Fake::new(),
        );
        let bare = unscoped.send_headers();
        assert!(values(&bare, "x-erpx-context-record").is_empty());
        assert!(values(&bare, "x-erpx-context-company").is_empty());
        assert!(values(&bare, "x-erpx-context-user").is_empty());
        let ack = scoped
            .do_command(&source(), &scope(), &PortalCommandInput::accept())
            .expect("accept command");
        assert_eq!(ack.id, "s1");
        let posts = scoped.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 1);
        assert!(values(&posts[0].1, "x-erpx-context-record").is_empty());
        assert_eq!(values(&posts[0].1, "x-erpx-context-company"), ["company-1"]);
        assert_eq!(values(&posts[0].1, "x-erpx-context-user"), ["u-1"]);
    }

    #[test]
    fn rejected_second_user_stamp_clears_prior_actor() {
        let captured = vec![
            ("authorization".to_owned(), "Bearer current".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
        ];
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        for rejected in ["".to_owned(), "bad\u{7f}user".to_owned(), "a".repeat(257)] {
            let stamped = HttpLegalPortalPort::new(
                "http://127.0.0.1:4100",
                "acme",
                captured.clone(),
                Fake::new(),
            )
            .with_context_user("u-1")
            .with_context_user(rejected);
            let headers = stamped.send_headers();
            assert!(values(&headers, "x-erpx-context-user").is_empty());
            assert_eq!(values(&headers, "authorization"), ["Bearer current"]);
        }
        let replaced = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            captured,
            Fake::new(),
        )
        .with_context_user("u-1")
        .with_context_user("u-2");
        assert_eq!(
            values(&replaced.send_headers(), "x-erpx-context-user"),
            ["u-2"]
        );
    }

    #[test]
    fn replaced_actor_drops_held_attempt_context_keeps_it() {
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let held = || HeldAttempt {
            scope: scope(),
            attempt: Attempt::Command {
                key: "11111111-1111-1111-1111-111111111111".to_owned(),
                source: source(),
                body: r#"{"action":"accept","shareId":"s1"}"#.to_owned(),
            },
            uncertain: true,
        };
        let seeded = || {
            let stamped = port().with_context_user("u-1");
            *stamped.held.lock().unwrap() = Some(held());
            stamped
        };
        assert!(seeded().pending_action(&scope()).is_some());
        let cleared = seeded().with_context_user("bad\u{7f}user");
        assert_eq!(cleared.pending_action(&scope()), None);
        assert!(values(&cleared.send_headers(), "x-erpx-context-user").is_empty());
        let replaced = seeded().with_context_user("u-2");
        assert_eq!(replaced.pending_action(&scope()), None);
        assert_eq!(
            values(&replaced.send_headers(), "x-erpx-context-user"),
            ["u-2"]
        );
        let kept = seeded().with_context(
            Context::new(
                "company-1",
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("legal".to_owned()),
            )
            .expect("test context"),
        );
        assert!(kept.pending_action(&scope()).is_some());
        assert_eq!(
            values(&kept.send_headers(), "x-erpx-context-user"),
            ["u-1"]
        );
        assert_eq!(
            values(&kept.send_headers(), "x-erpx-context-company"),
            ["company-1"]
        );
    }

    #[test]
    fn view_posts_exact_owner_wire_shape() {
        let port = port();
        let ack = port
            .do_command(
                &source(),
                &scope(),
                &PortalCommandInput::view("e1".to_owned()),
            )
            .expect("view command");
        assert_eq!(ack.id, "s1");
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 1);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&posts[0].2).expect("posted body"),
            serde_json::json!({"action":"view","shareId":"s1","envelopeId":"e1"})
        );
        assert_eq!(port.pending_action(&scope()), None);
    }

    #[test]
    fn empty_base_snapshot_uses_relative_same_origin_and_maps_denials() {
        #[derive(Clone)]
        struct QueuedGets {
            calls: Arc<Mutex<Vec<String>>>,
            replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
        }

        impl Transport for QueuedGets {
            fn get(
                &self,
                url: &str,
                _headers: &[(String, String)],
            ) -> Result<TransportResponse, String> {
                self.calls.lock().unwrap().push(url.to_owned());
                let (status, body) = self
                    .replies
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("queued reply");
                Ok(TransportResponse { status, body })
            }

            fn post(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                unreachable!()
            }

            fn patch(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                unreachable!()
            }
        }

        impl UploadTransport for QueuedGets {
            fn post_bytes(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &[u8],
            ) -> Result<TransportResponse, String> {
                unreachable!()
            }
        }

        let scope = scope();
        let body = format!(
            "{{\"data\":{{\"commandScope\":\"{scope}\",\"initial\":[{{\"checksum\":\"sum1\",\"document_id\":\"d1\",\"expires_at\":4102444800,\"id\":\"s1\",\"name\":\"Doc\",\"user_id\":null,\"version\":2}}],\"initialDetail\":{{\"billing\":[],\"comments\":[],\"doc\":{{\"body\":\"text\",\"checksum\":\"sum1\",\"name\":\"Doc\",\"version\":2}},\"envelopes\":[],\"kind\":\"matter\",\"shareId\":\"s1\",\"signingEnabled\":false}},\"preferences\":{{\"pinnedIds\":null,\"version\":0}}}}}}"
        );
        let queued = QueuedGets {
            calls: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                [
                    (200, body),
                    (404, "{}".to_owned()),
                    (401, "{}".to_owned()),
                ]
                .into(),
            )),
        };
        let port = HttpLegalPortalPort::new("", "acme", Vec::new(), queued.clone());
        let snapshot = port.fetch_snapshot(Some("s1")).expect("snapshot");
        assert_eq!(snapshot.shares.len(), 1);
        assert_eq!(
            snapshot.detail.as_ref().map(|detail| detail.share_id.as_str()),
            Some("s1")
        );
        assert_eq!(
            port.fetch_snapshot(Some("gone")),
            Err(LegalPortalError::NotFound)
        );
        assert_eq!(
            port.fetch_snapshot(Some("s1")),
            Err(LegalPortalError::Unauthorized)
        );
        let calls = queued.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                "/api/legal-portal/acme/presentation-snapshot?share=s1".to_owned(),
                "/api/legal-portal/acme/presentation-snapshot?share=gone".to_owned(),
                "/api/legal-portal/acme/presentation-snapshot?share=s1".to_owned(),
            ]
        );
    }

    #[test]
    fn enroll_headers_pin_base_origin_and_host_without_session_stamps() {
        let stale: Vec<(String, String)> = [
            ("host", "acme.jesadakorn.com"),
            ("origin", "https://evil.example.test"),
            ("cookie", "session=secret"),
            ("authorization", "Bearer secret"),
            ("x-erpx-context-company", "stale-company"),
            ("x-erpx-context-user", "stale-user"),
            ("x-custom", "kept"),
        ]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
        let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
            headers
                .iter()
                .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
                .collect()
        };
        let pinned = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            stale,
            Fake::new(),
        )
        .enroll_headers("key-1", "application/json");
        for absent in ["cookie", "authorization", "x-erpx-context-company", "x-erpx-context-user"]
        {
            assert!(values(&pinned, absent).is_empty(), "{absent}");
        }
        assert_eq!(values(&pinned, "origin"), ["http://127.0.0.1:4100"]);
        assert_eq!(values(&pinned, "host"), ["127.0.0.1:4100"]);
        assert_eq!(values(&pinned, "x-custom"), ["kept"]);
        assert_eq!(values(&pinned, "idempotency-key"), ["key-1"]);
        let unpinned =
            HttpLegalPortalPort::new("", "acme", Vec::new(), Fake::new())
                .enroll_headers("key-1", "application/json");
        assert!(values(&unpinned, "origin").is_empty());
        assert!(values(&unpinned, "host").is_empty());
    }

    #[test]
    fn saved_attempt_never_loads_into_a_different_actor_scope() {
        let ctx = |company: &str| {
            Context::new(
                company,
                "assign-1",
                7,
                3,
                Some("main".to_owned()),
                Some("legal".to_owned()),
            )
            .expect("test context")
        };
        let held = HeldAttempt {
            scope: scope(),
            attempt: Attempt::Command {
                key: "11111111-1111-1111-1111-111111111111".to_owned(),
                source: source(),
                body: r#"{"action":"accept","shareId":"s1"}"#.to_owned(),
            },
            uncertain: true,
        };
        let owner =
            HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Fake::new())
                .with_context(ctx("company-1"))
                .with_context_user("u-a");
        let raw = serialize_held(&held, &owner.url(""), &owner.scope_stamp());
        let loaded = attempt_from_saved(&raw, &owner.url(""), &owner.scope_stamp())
            .expect("same scope loads");
        assert_eq!(loaded.0, held.attempt);
        assert!(loaded.1);
        let other_actor =
            HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Fake::new())
                .with_context(ctx("company-1"))
                .with_context_user("u-b");
        assert!(
            attempt_from_saved(&raw, &other_actor.url(""), &other_actor.scope_stamp()).is_none()
        );
        let other_company =
            HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Fake::new())
                .with_context(ctx("company-2"))
                .with_context_user("u-a");
        assert!(
            attempt_from_saved(&raw, &other_company.url(""), &other_company.scope_stamp())
                .is_none()
        );
        let unscoped = port();
        assert!(
            attempt_from_saved(&raw, &unscoped.url(""), &unscoped.scope_stamp()).is_none()
        );
    }

    #[test]
    fn plain_scope_stamp_binds_requested_company_selector() {
        let plain = |headers: Vec<(String, String)>| {
            HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", headers, Fake::new())
        };
        let selector = |value: &str| {
            vec![("x-erpx-requested-company".to_owned(), value.to_owned())]
        };
        let missing = plain(Vec::new());
        assert_eq!(missing.scope_stamp(), "1:||0|");
        let first = plain(selector("company-1"));
        assert_eq!(first.scope_stamp(), "1:||1|9:company-1;");
        assert_eq!(
            first.scope_stamp(),
            plain(selector("company-1")).scope_stamp()
        );
        assert_ne!(first.scope_stamp(), missing.scope_stamp());
        assert_ne!(
            first.scope_stamp(),
            plain(selector("company-2")).scope_stamp()
        );
        assert_ne!(plain(selector("")).scope_stamp(), missing.scope_stamp());
        let upper = plain(vec![(
            "X-ERPX-REQUESTED-COMPANY".to_owned(),
            "company-1".to_owned(),
        )]);
        assert_eq!(upper.scope_stamp(), first.scope_stamp());
        let multi = |values: &[&str]| {
            plain(
                values
                    .iter()
                    .map(|value| {
                        ("x-erpx-requested-company".to_owned(), (*value).to_owned())
                    })
                    .collect(),
            )
        };
        assert_eq!(multi(&[""]).scope_stamp(), "1:||1|0:;");
        assert_ne!(multi(&["1:||0|"]).scope_stamp(), missing.scope_stamp());
        assert_ne!(
            multi(&["ab", "c"]).scope_stamp(),
            multi(&["a", "bc"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a;1:b"]).scope_stamp(),
            multi(&["a", "b"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a|1:b;"]).scope_stamp(),
            multi(&["a"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a", "b"]).scope_stamp(),
            multi(&["b", "a"]).scope_stamp()
        );
        assert_ne!(
            multi(&["a"]).scope_stamp(),
            multi(&["a", "a"]).scope_stamp()
        );
        let framed_user = plain(Vec::new()).with_context_user("x|1|1:a;");
        assert_eq!(framed_user.scope_stamp(), "9:|x|1|1:a;|0|");
        assert_ne!(
            framed_user.scope_stamp(),
            plain(selector("a")).with_context_user("x").scope_stamp()
        );
        let held = HeldAttempt {
            scope: scope(),
            attempt: Attempt::Command {
                key: "11111111-1111-1111-1111-111111111111".to_owned(),
                source: source(),
                body: r#"{"action":"accept","shareId":"s1"}"#.to_owned(),
            },
            uncertain: true,
        };
        let raw = serialize_held(&held, &first.url(""), &first.scope_stamp());
        assert!(
            attempt_from_saved(&raw, &first.url(""), &first.scope_stamp()).is_some()
        );
        let other = plain(selector("company-2"));
        assert!(
            attempt_from_saved(&raw, &other.url(""), &other.scope_stamp()).is_none()
        );
        assert!(
            attempt_from_saved(&raw, &missing.url(""), &missing.scope_stamp()).is_none()
        );
    }

    #[test]
    fn pin_retry_after_5xx_and_malformed_success_reuses_key_and_blocks_change() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![
                scripted_reply(
                    500,
                    r#"{"error":{"code":"INTERNAL_ERROR","message":"boom"}}"#,
                ),
                scripted_reply(
                    200,
                    r#"{"data":{"pinnedIds":null,"version":2,"extra":1}}"#,
                ),
                scripted_reply(200, r#"{"data":{"pinnedIds":["share:s1"],"version":2}}"#),
                scripted_reply(200, r#"{"data":{"pinnedIds":["share:s1"],"version":2}}"#),
            ]),
        );
        let input = PreferenceInput {
            pinned_ids: Some(vec!["share:s1".to_owned()]),
            expected_version: 1,
        };
        let other = PreferenceInput {
            pinned_ids: Some(vec!["share:s2".to_owned()]),
            expected_version: 1,
        };
        assert!(port.fetch_save_preferences(&input).is_err());
        assert_eq!(
            port.fetch_save_preferences(&other),
            Err(LegalPortalError::Invalid(
                "Check the previous shortcuts result before changing them.".into()
            ))
        );
        assert!(port.fetch_save_preferences(&input).is_err());
        port.fetch_save_preferences(&input).expect("pin replay");
        port.fetch_save_preferences(&input).expect("save after success");
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 4);
        let key = |index: usize| {
            header(&posts[index].1, "idempotency-key")
                .expect("key header")
                .to_owned()
        };
        assert_eq!(key(0), key(1));
        assert_eq!(key(1), key(2));
        assert_ne!(key(2), key(3));
        assert_eq!(posts[0].2, posts[1].2);
        assert_eq!(posts[1].2, posts[2].2);
    }

    #[test]
    fn enroll_retry_after_5xx_and_malformed_success_reuses_key() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![
                scripted_reply(
                    503,
                    r#"{"error":{"code":"INTERNAL_ERROR","message":"boom"}}"#,
                ),
                scripted_reply(200, r#"{"data":{"enrolled":true,"extra":1}}"#),
                scripted_reply(200, r#"{"data":{"enrolled":true}}"#),
                scripted_reply(200, r#"{"data":{"enrolled":true}}"#),
            ]),
        );
        let input = EnrollInput {
            token: "tok-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            password: "correct horse battery".to_owned(),
        };
        assert!(port.fetch_enroll(&input).is_err());
        assert!(port.fetch_enroll(&input).is_err());
        port.fetch_enroll(&input).expect("enroll replay");
        port.fetch_enroll(&input).expect("enroll after success");
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 4);
        let key = |index: usize| {
            header(&posts[index].1, "idempotency-key")
                .expect("key header")
                .to_owned()
        };
        assert_eq!(key(0), key(1));
        assert_eq!(key(1), key(2));
        assert_ne!(key(2), key(3));
        assert_eq!(posts[0].2, posts[1].2);
        assert_eq!(posts[1].2, posts[2].2);
    }

    #[test]
    fn enroll_empty_token_never_reaches_transport() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![]),
        );
        let input = EnrollInput {
            token: String::new(),
            name: "Ada Lovelace".to_owned(),
            password: "correct horse battery".to_owned(),
        };
        assert_eq!(
            port.fetch_enroll(&input),
            Err(LegalPortalError::Invalid("Invalid input.".into()))
        );
        assert!(port.transport.posts.lock().unwrap().is_empty());
    }

    #[test]
    fn enroll_new_token_after_uncertain_outcome_mints_fresh_key() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![
                scripted_reply(
                    503,
                    r#"{"error":{"code":"INTERNAL_ERROR","message":"boom"}}"#,
                ),
                scripted_reply(200, r#"{"data":{"enrolled":true}}"#),
            ]),
        );
        let first = EnrollInput {
            token: "tok-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            password: "correct horse battery".to_owned(),
        };
        assert!(port.fetch_enroll(&first).is_err());
        let changed = EnrollInput {
            token: "tok-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            password: "a different passphrase".to_owned(),
        };
        assert_eq!(
            port.fetch_enroll(&changed),
            Err(LegalPortalError::Invalid(
                "Check the previous enrollment result before changing your details.".into()
            ))
        );
        let second = EnrollInput {
            token: "tok-2".to_owned(),
            ..first.clone()
        };
        port.fetch_enroll(&second).expect("enroll new token");
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 2);
        assert_ne!(
            header(&posts[0].1, "idempotency-key"),
            header(&posts[1].1, "idempotency-key")
        );
    }

    #[test]
    fn snapshot_detail_rejects_signing_enabled_true() {
        let detail = |signing: bool| {
            serde_json::json!({
                "billing": [],
                "comments": [],
                "doc": {"body": "Body text", "checksum": "sum1", "name": "NDA draft", "version": 2},
                "envelopes": [],
                "kind": "counsel",
                "shareId": "s1",
                "signingEnabled": signing,
            })
        };
        let snapshot = |signing: bool| {
            serde_json::json!({
                "commandScope": "a".repeat(64),
                "initial": [{
                    "checksum": "sum1",
                    "document_id": "d1",
                    "expires_at": 1800000000000i64,
                    "id": "s1",
                    "name": "NDA draft",
                    "user_id": null,
                    "version": 2,
                }],
                "initialDetail": detail(signing),
                "preferences": {"pinnedIds": null, "version": 1},
            })
        };
        assert_eq!(snapshot_of(&snapshot(true), Some("s1")), Err(malformed()));
        let accepted = snapshot_of(&snapshot(false), Some("s1")).expect("snapshot detail");
        assert!(!accepted.detail.expect("selected detail").signing_enabled);
        let direct = detail_of(&detail(true), "s1", false).expect("direct detail");
        assert!(direct.signing_enabled);
    }

    #[test]
    fn command_ack_with_extra_success_data_is_rejected_and_key_reused() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![
                scripted_reply(200, r#"{"data":{"id":"s1","extra":1}}"#),
                scripted_reply(200, r#"{"data":{"id":"s1"}}"#),
            ]),
        );
        assert_eq!(
            port.do_command(&source(), &scope(), &PortalCommandInput::accept()),
            Err(LegalPortalError::Invalid(
                "The response did not acknowledge this exact shared-document action. Check the previous result."
                    .into()
            ))
        );
        assert!(port.pending_action(&scope()).is_some());
        let ack = port
            .do_command(&source(), &scope(), &PortalCommandInput::accept())
            .expect("exact ack replay");
        assert_eq!(ack.id, "s1");
        assert_eq!(port.pending_action(&scope()), None);
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 2);
        assert_eq!(
            header(&posts[0].1, "idempotency-key"),
            header(&posts[1].1, "idempotency-key")
        );
    }

    #[test]
    fn legal_portal_pins_ack_echo_mismatch_retains_key() {
        let port = HttpLegalPortalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Scripted::new(vec![
                scripted_reply(
                    200,
                    r#"{"data":{"pinnedIds":["share:other"],"version":2}}"#,
                ),
                scripted_reply(200, r#"{"data":{"pinnedIds":["share:s1"],"version":2}}"#),
                scripted_reply(200, r#"{"data":{"pinnedIds":["share:s1"],"version":1}}"#),
            ]),
        );
        let input = PreferenceInput {
            pinned_ids: Some(vec!["share:s1".to_owned()]),
            expected_version: 1,
        };
        assert_eq!(port.fetch_save_preferences(&input), Err(malformed()));
        let saved = port.fetch_save_preferences(&input).expect("pin echo replay");
        assert_eq!(saved.version, 2);
        let stale = PreferenceInput {
            pinned_ids: Some(vec!["share:s1".to_owned()]),
            expected_version: 2,
        };
        assert_eq!(port.fetch_save_preferences(&stale), Err(malformed()));
        let posts = port.transport.posts.lock().unwrap();
        assert_eq!(posts.len(), 3);
        let key = |index: usize| {
            header(&posts[index].1, "idempotency-key")
                .expect("key header")
                .to_owned()
        };
        assert_eq!(key(0), key(1));
        assert_ne!(key(1), key(2));
        assert_eq!(posts[0].2, posts[1].2);
    }
}
