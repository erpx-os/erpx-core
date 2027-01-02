use std::sync::{Arc, Mutex};

use dioxus::prelude::*;
use erpx_client::{Context, Transport};
use erpx_client::legal_wire;
use erpx_client::wire::{escape, valid_command_key};
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key};
use crate::port::{CustomerError, Fut, command_headers, map_status, stale_org_error};
use crate::view_state::{error_line, retryable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalShare {
    pub id: String,
    pub document_id: String,
    pub expires_at: i64,
    pub user_id: Option<String>,
    pub name: String,
    pub version: i64,
    pub checksum: String,
}

impl LegalShare {
    pub fn pin_id(&self) -> String {
        format!("share:{}", self.id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegalPreference {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegalPurchase {
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegalDetail {
    pub share_id: String,
    pub doc: Option<Value>,
    pub comments: Vec<Value>,
    pub envelopes: Vec<Value>,
    pub kind: String,
    pub billing: Vec<Value>,
    pub signing_enabled: bool,
    pub purchase: Option<LegalPurchase>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LegalSnapshot {
    pub initial: Vec<LegalShare>,
    pub initial_detail: Option<LegalDetail>,
    pub preferences: LegalPreference,
    pub command_scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnrollOutcome {
    pub enrolled: bool,
}

pub trait LegalPortalPort: Send + Sync {
    fn snapshot<'a>(&'a self, share: Option<&'a str>) -> Fut<'a, LegalSnapshot>;
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<LegalShare>>;
    fn get_detail<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<LegalDetail>>;
    fn enroll<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, EnrollOutcome>;
}

pub struct HttpLegalPortalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Arc<Mutex<Option<Context>>>,
    context_user: Arc<Mutex<Option<String>>>,
    generation: Arc<Mutex<u64>>,
    transport: T,
}

const DETAIL_KEYS: [&str; 6] = ["billing", "comments", "doc", "envelopes", "kind", "shareId"];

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
            context: Arc::new(Mutex::new(None)),
            context_user: Arc::new(Mutex::new(None)),
            generation: Arc::new(Mutex::new(0)),
            transport,
        }
    }

    pub(crate) fn with_live(
        mut self,
        context: Arc<Mutex<Option<Context>>>,
        generation: Arc<Mutex<u64>>,
        context_user: Arc<Mutex<Option<String>>>,
    ) -> Self {
        self.context = context;
        self.generation = generation;
        self.context_user = context_user;
        self
    }

    fn check_stamp(
        &self,
        stamp: &(u64, Option<Context>, Option<String>),
    ) -> Result<(), CustomerError> {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        if *generation == stamp.0 && *context == stamp.1 && *user == stamp.2 {
            Ok(())
        } else {
            Err(stale_org_error())
        }
    }

    fn stamp_headers(
        &self,
    ) -> ((u64, Option<Context>, Option<String>), Vec<(String, String)>) {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let headers =
            legal_wire::scoped_headers(&self.headers, context.as_ref(), user.as_deref());
        ((*generation, context.clone(), user.clone()), headers)
    }

    pub fn for_enroll(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Option<Self> {
        let origin = enroll_origin_of(&base_url.into())?;
        let authority = enroll_host_of(&origin)?;
        let mut kept: Vec<(String, String)> = headers
            .into_iter()
            .filter(|(name, _)| {
                !(name.eq_ignore_ascii_case("cookie")
                    || name.eq_ignore_ascii_case("authorization")
                    || name.eq_ignore_ascii_case("host")
                    || name.eq_ignore_ascii_case("origin")
                    || name.eq_ignore_ascii_case("content-type")
                    || name.to_ascii_lowercase().starts_with("x-erpx-"))
            })
            .collect();
        kept.push(("origin".to_owned(), origin.clone()));
        kept.push(("host".to_owned(), authority));
        Some(Self {
            base: origin,
            slug: holding_slug.into(),
            headers: kept,
            context: Arc::new(Mutex::new(None)),
            context_user: Arc::new(Mutex::new(None)),
            generation: Arc::new(Mutex::new(0)),
            transport,
        })
    }

    fn slug_valid(&self) -> bool {
        erpx_client::slug(&self.slug)
    }

    fn check_base(&self) -> Result<(), CustomerError> {
        if self.base.is_empty() {
            return Err(CustomerError::Invalid("portal address is required".into()));
        }
        Ok(())
    }

    fn check_slug(&self) -> Result<(), CustomerError> {
        if !self.slug_valid() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn portal_url(&self, suffix: &str) -> String {
        legal_wire::portal_url(&self.base, &self.slug, suffix)
    }

    fn enroll_url(&self) -> String {
        legal_wire::enroll_url(&self.base)
    }

    fn get_url(&self, url: &str) -> Result<String, CustomerError> {
        let (stamp, headers) = self.stamp_headers();
        let reply = self.transport.get(url, &headers);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply.body);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, url: &str) -> Result<Option<String>, CustomerError> {
        match self.get_url(url) {
            Ok(body) => Ok(Some(body)),
            Err(CustomerError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn snapshot_sync(&self, share: Option<&str>) -> Result<LegalSnapshot, CustomerError> {
        self.check_slug()?;
        if let Some(selected) = share
            && !valid_share_id(selected)
        {
            return Err(CustomerError::Invalid(
                "shared document is unavailable".into(),
            ));
        }
        let suffix = match share {
            Some(selected) => format!("/presentation-snapshot?share={}", escape(selected)),
            None => "/presentation-snapshot".to_owned(),
        };
        let body = self.get_url(&self.portal_url(&suffix))?;
        let data = data_of(&body)?;
        snapshot_of(&data, share)
    }

    fn list_sync(&self) -> Result<Vec<LegalShare>, CustomerError> {
        self.check_slug()?;
        let body = self.get_url(&self.portal_url(""))?;
        let data = data_of(&body)?;
        shares_of(&data)
    }

    fn detail_sync(&self, share_id: &str) -> Result<Option<LegalDetail>, CustomerError> {
        self.check_slug()?;
        if !valid_share_id(share_id) {
            return Err(CustomerError::Invalid(
                "shared document is unavailable".into(),
            ));
        }
        let url = self.portal_url(&format!("/{}", escape(share_id)));
        match self.get_opt(&url)? {
            Some(body) => {
                let data = data_of(&body)?;
                Ok(Some(detail_of(&data, share_id)?))
            }
            None => Ok(None),
        }
    }

    fn enroll_sync(
        &self,
        token: &str,
        name: &str,
        password: &str,
        key: &str,
    ) -> Result<EnrollOutcome, CustomerError> {
        self.check_base()?;
        if !valid_command_key(key) {
            return Err(CustomerError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let name = name.trim();
        if !valid_enroll_inputs(token, name, password) {
            return Err(CustomerError::Invalid(
                "Check the invitation link, your name, and your password, then try again.".into(),
            ));
        }
        let body = serde_json::json!({
            "token": token,
            "name": name,
            "password": password
        })
        .to_string();
        let (stamp, source) = self.stamp_headers();
        let mut headers: Vec<(String, String)> = Vec::new();
        let mut seen_origin = false;
        for (header_name, value) in source {
            if header_name.eq_ignore_ascii_case("cookie")
                || header_name.eq_ignore_ascii_case("authorization")
                || header_name.to_ascii_lowercase().starts_with("x-erpx-")
            {
                continue;
            }
            if header_name.eq_ignore_ascii_case("content-type") {
                continue;
            }
            if header_name.eq_ignore_ascii_case("idempotency-key") {
                continue;
            }
            if header_name.eq_ignore_ascii_case("origin") {
                if seen_origin {
                    continue;
                }
                seen_origin = true;
            }
            headers.push((header_name, value));
        }
        let headers = command_headers(headers, key);
        let reply = self.transport.post(&self.enroll_url(), &headers, &body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            let data = data_of(&reply.body)?;
            return enroll_outcome_of(&data);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> LegalPortalPort for HttpLegalPortalPort<T> {
    fn snapshot<'a>(&'a self, share: Option<&'a str>) -> Fut<'a, LegalSnapshot> {
        Box::pin(async move { self.snapshot_sync(share) })
    }

    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<LegalShare>> {
        Box::pin(async move { self.list_sync() })
    }

    fn get_detail<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { self.detail_sync(share_id) })
    }

    fn enroll<'a>(
        &'a self,
        token: &'a str,
        name: &'a str,
        password: &'a str,
        key: &'a str,
    ) -> Fut<'a, EnrollOutcome> {
        Box::pin(async move { self.enroll_sync(token, name, password, key) })
    }
}

pub fn valid_share_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.contains('/')
}

pub fn enroll_origin_of(base: &str) -> Option<String> {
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

pub fn enroll_host_of(origin: &str) -> Option<String> {
    let checked = enroll_origin_of(origin)?;
    checked.split_once("://").map(|(_, rest)| rest.to_owned())
}

pub fn preset_share(requested: Option<&str>) -> Option<String> {
    requested
        .filter(|value| valid_share_id(value) && !value.chars().any(char::is_control))
        .map(str::to_owned)
}

pub fn share_ready(snapshot: &LegalSnapshot, share_id: &str) -> bool {
    snapshot.initial.iter().any(|share| share.id == share_id)
        && snapshot
            .initial_detail
            .as_ref()
            .is_some_and(|detail| detail.share_id == share_id)
}

pub fn bound_detail<'a>(snapshot: &'a LegalSnapshot, pick: &Option<String>) -> Option<&'a LegalDetail> {
    let want = pick.as_deref()?;
    snapshot
        .initial_detail
        .as_ref()
        .filter(|detail| detail.share_id == want && share_ready(snapshot, want))
}

pub fn fresh_detail<'a>(
    snapshot: &'a LegalSnapshot,
    pick: &Option<String>,
    pending: bool,
) -> Option<&'a LegalDetail> {
    if pending {
        None
    } else {
        bound_detail(snapshot, pick)
    }
}

pub async fn snapshot_with_preset(
    port: &dyn LegalPortalPort,
    requested: Option<String>,
) -> Result<(LegalSnapshot, Option<String>), CustomerError> {
    let want = preset_share(requested.as_deref());
    match port.snapshot(want.as_deref()).await {
        Ok(snapshot) => {
            if let Some(want) = &want
                && !share_ready(&snapshot, want)
            {
                let fallback = port.snapshot(None).await?;
                return Ok((fallback, Some(want.clone())));
            }
            Ok((snapshot, None))
        }
        Err(CustomerError::NotFound) if want.is_some() => {
            let fallback = port.snapshot(None).await?;
            Ok((fallback, want))
        }
        Err(error) => Err(error),
    }
}

pub fn valid_enroll_inputs(token: &str, name: &str, password: &str) -> bool {
    !token.is_empty()
        && token.encode_utf16().count() <= 8000
        && (1..=100).contains(&name.trim().encode_utf16().count())
        && (12..=200).contains(&password.encode_utf16().count())
}

pub fn enroll_name_error(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        Some("Enter your name.".to_owned())
    } else if name.encode_utf16().count() > 100 || name.chars().any(char::is_control) {
        Some("Record a name of at most 100 characters.".to_owned())
    } else {
        None
    }
}

pub fn enroll_password_error(password: &str) -> Option<String> {
    let units = password.encode_utf16().count();
    if units < 12 {
        Some("Choose a password of at least 12 characters.".to_owned())
    } else if units > 200 {
        Some("Record a password of at most 200 characters.".to_owned())
    } else {
        None
    }
}

pub fn pinned_share_ids(preferences: &LegalPreference) -> Vec<String> {
    match &preferences.pinned_ids {
        Some(ids) => ids
            .iter()
            .filter_map(|pin| pin.strip_prefix("share:"))
            .map(str::to_owned)
            .collect(),
        None => Vec::new(),
    }
}

pub fn is_pinned(preferences: &LegalPreference, share: &LegalShare) -> bool {
    match &preferences.pinned_ids {
        Some(ids) => ids.iter().any(|pin| pin == &share.pin_id()),
        None => false,
    }
}

pub const ROBOTS: &str = "noindex, nofollow";

pub fn valid_lang(value: &str) -> bool {
    let units = value.encode_utf16().count();
    if !(2..=35).contains(&units)
        || value.starts_with('-')
        || value.ends_with('-')
        || value.contains("--")
        || value.chars().any(|ch| !(ch.is_ascii_alphanumeric() || ch == '-'))
    {
        return false;
    }
    let mut parts = value.split('-');
    let Some(head) = parts.next() else {
        return false;
    };
    if !(2..=3).contains(&head.len()) || !head.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return false;
    }
    parts.all(|part| (2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric()))
}

pub fn legal_lang(value: Option<&str>) -> String {
    match value {
        Some(lang) if valid_lang(lang) => lang.to_owned(),
        _ => "en".to_owned(),
    }
}

pub fn blocked(error: &CustomerError) -> bool {
    matches!(error, CustomerError::Unauthorized)
}

pub fn authorized(slug: &str, error: Option<&CustomerError>) -> bool {
    erpx_client::slug(slug) && !error.is_some_and(blocked)
}

fn bad_snapshot() -> CustomerError {
    CustomerError::Unavailable("invalid legal portal snapshot".into())
}

fn bad_shares() -> CustomerError {
    CustomerError::Unavailable("invalid legal portal shares".into())
}

fn bad_detail() -> CustomerError {
    CustomerError::Unavailable("invalid legal portal detail".into())
}

fn data_of(body: &str) -> Result<Value, CustomerError> {
    legal_wire::data_of(body).map_err(CustomerError::Unavailable)
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn bounded_text(value: &str) -> bool {
    legal_wire::bounded_text_value(value, true)
}

fn shares_of(data: &Value) -> Result<Vec<LegalShare>, CustomerError> {
    let wires = legal_wire::shares_wire(data, true).ok_or_else(bad_shares)?;
    let mut shares = Vec::with_capacity(wires.len());
    for wire in wires {
        if shares.iter().any(|seen: &LegalShare| seen.id == wire.id) {
            return Err(bad_shares());
        }
        shares.push(LegalShare {
            id: wire.id,
            document_id: wire.document_id,
            expires_at: wire.expires_at,
            user_id: wire.user_id,
            name: wire.name,
            version: wire.version,
            checksum: wire.checksum,
        });
    }
    Ok(shares)
}

fn preference_of(data: &Value) -> Result<LegalPreference, CustomerError> {
    let wire = legal_wire::preference_wire(data).ok_or_else(bad_snapshot)?;
    Ok(LegalPreference {
        pinned_ids: wire.pinned_ids,
        version: wire.version,
    })
}

fn object_rows(data: &Value, key: &str) -> Result<Vec<Value>, CustomerError> {
    let rows = data
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(bad_detail)?;
    if !rows.iter().all(|row| row.is_object()) {
        return Err(bad_detail());
    }
    Ok(rows.clone())
}

fn detail_of(data: &Value, selected: &str) -> Result<LegalDetail, CustomerError> {
    let Some(object) = data.as_object() else {
        return Err(bad_detail());
    };
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    if !DETAIL_KEYS.iter().all(|key| keys.contains(key))
        || !keys
            .iter()
            .all(|key| DETAIL_KEYS.contains(key) || *key == "signingEnabled" || *key == "purchase")
    {
        return Err(bad_detail());
    }
    if data.get("signingEnabled").and_then(Value::as_bool) != Some(false) {
        return Err(bad_detail());
    }
    let share_id = text_of(data, &["shareId"]);
    if !bounded_text(&share_id) || share_id != selected {
        return Err(bad_detail());
    }
    let kind = text_of(data, &["kind"]);
    if !bounded_text(&kind) {
        return Err(bad_detail());
    }
    let doc = match data.get("doc") {
        Some(Value::Null) => None,
        Some(value) if value.is_object() => Some(value.clone()),
        _ => return Err(bad_detail()),
    };
    let purchase = match data.get("purchase") {
        None => None,
        Some(value) => {
            let wire = legal_wire::purchase_wire(value, true).ok_or_else(bad_detail)?;
            Some(LegalPurchase {
                settle_existing: wire.settle_existing,
                history: wire.history,
                revision: wire.revision,
            })
        }
    };
    Ok(LegalDetail {
        share_id,
        doc,
        comments: object_rows(data, "comments")?,
        envelopes: object_rows(data, "envelopes")?,
        kind,
        billing: object_rows(data, "billing")?,
        signing_enabled: false,
        purchase,
    })
}

fn snapshot_of(data: &Value, selected: Option<&str>) -> Result<LegalSnapshot, CustomerError> {
    let command_scope = legal_wire::snapshot_head(data, selected).ok_or_else(bad_snapshot)?;
    let initial_data = data.get("initial").ok_or_else(bad_snapshot)?;
    let initial = shares_of(initial_data)?;
    let preferences_data = data.get("preferences").ok_or_else(bad_snapshot)?;
    let preferences = preference_of(preferences_data)?;
    let initial_detail = match selected {
        Some(want) => {
            let detail_data = data.get("initialDetail").ok_or_else(bad_snapshot)?;
            Some(detail_of(detail_data, want)?)
        }
        None => None,
    };
    if let Some(detail) = &initial_detail
        && !initial.iter().any(|share| share.id == detail.share_id)
    {
        return Err(bad_snapshot());
    }
    Ok(LegalSnapshot {
        initial,
        initial_detail,
        preferences,
        command_scope,
    })
}

fn enroll_outcome_of(data: &Value) -> Result<EnrollOutcome, CustomerError> {
    match data.get("enrolled").and_then(Value::as_bool) {
        Some(true) => Ok(EnrollOutcome { enrolled: true }),
        _ => Err(CustomerError::Unavailable(
            "invalid enrollment reply".into(),
        )),
    }
}

const CSS: &str = include_str!("customer.css");
const ENROLLED_TEXT: &str =
    "Check your invited email address to verify the account and return to the portal.";

fn legal_head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "cus-head",
            p { class: "cus-eyebrow", "Legal portal · {slug}" }
            h1 { class: "cus-title", "{title}" }
        }
    }
}

fn legal_fail(error: &CustomerError, retry: Callback<()>) -> Element {
    rsx! {
        div { class: "cus-load-error",
            p { class: "cus-error", role: "alert", "{error_line(error)}" }
            if retryable(error) {
                button {
                    class: "cus-btn cus-btn-ghost",
                    type: "button",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    }
}

fn legal_detail_block(detail: &LegalDetail) -> Element {
    rsx! {
        div { class: "cus-card",
            h2 { class: "cus-h2", "Shared document" }
            dl { class: "cus-fields",
                div { class: "cus-field", dt { "Kind" } dd { "{detail.kind}" } }
                div { class: "cus-field", dt { "Comments" } dd { "{detail.comments.len()}" } }
                div { class: "cus-field", dt { "Envelopes" } dd { "{detail.envelopes.len()}" } }
                div { class: "cus-field", dt { "Billing entries" } dd { "{detail.billing.len()}" } }
                div { class: "cus-field", dt { "Signing" } dd { "Unavailable in the portal" } }
            }
            if let Some(purchase) = &detail.purchase {
                p { class: "cus-note", "Purchase controls revision {purchase.revision}." }
            }
            if detail.doc.is_none() {
                p { class: "cus-note", "No document summary is attached to this share yet." }
            }
        }
    }
}

fn legal_blocked_panel() -> Element {
    rsx! {
        div { class: "cus-empty", role: "alert",
            p { class: "cus-empty-title", "This link is not available for this workspace." }
            p { class: "cus-muted", "Open the legal portal from your workspace sign-in, or use the link exactly as it was sent to you." }
        }
    }
}

fn legal_blocked(slug: &str, lang: &str) -> Element {
    rsx! {
        div { class: "cus-root", lang: "{lang}",
            meta { name: "robots", content: "{ROBOTS}" }
            style { "{CSS}" }
            {legal_head("Legal portal", slug)}
            {legal_blocked_panel()}
        }
    }
}

fn legal_gated_home(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
) -> Element {
    let lang = legal_lang(None);
    if !authorized(&holding_slug, None) {
        return legal_blocked(&holding_slug, &lang);
    }
    legal_portal_home(port, holding_slug, share, lang)
}

#[allow(non_snake_case)]
pub fn LegalPortalHome(port: Arc<dyn LegalPortalPort>, holding_slug: String) -> Element {
    legal_gated_home(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn LegalPortalHomePreselected(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
) -> Element {
    legal_gated_home(port, holding_slug, share)
}

#[allow(non_snake_case)]
pub fn LegalPortalRoot(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
    lang: Option<String>,
) -> Element {
    let lang = legal_lang(lang.as_deref());
    if !authorized(&holding_slug, None) {
        return legal_blocked(&holding_slug, &lang);
    }
    rsx! {
        div { class: "cus-root", lang: "{lang}",
            meta { name: "robots", content: "{ROBOTS}" }
            style { "{CSS}" }
            {legal_head("Legal portal", &holding_slug)}
            section { id: "customer-legal", class: "cus-home-section", aria_label: "Legal portal",
                h2 { class: "cus-h2", "Legal portal" }
                div { key: "legal-root-{holding_slug}-{lang}",
                    {legal_portal_home(port, holding_slug, share, lang.clone())}
                }
            }
        }
    }
}

fn legal_portal_home(
    port: Arc<dyn LegalPortalPort>,
    holding_slug: String,
    share: Option<String>,
    lang: String,
) -> Element {
    let preset = preset_share(share.as_deref());
    let mut picked = use_signal(|| preset.clone());
    let mut seen_preset = use_signal(|| preset.clone());
    if *seen_preset.peek() != preset {
        seen_preset.set(preset.clone());
        picked.set(preset.clone());
    }
    let first = port.clone();
    let load = use_resource(move || {
        let p = first.clone();
        async move {
            let want = picked.read().clone();
            snapshot_with_preset(p.as_ref(), want).await
        }
    });
    let mut seen_pick = use_signal(|| preset.clone());
    use_effect(move || {
        let now = picked.read().clone();
        if *seen_pick.read() != now {
            seen_pick.set(now);
            let mut current = load;
            current.restart();
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut current = load;
        current.restart();
    });
    let pending = load.pending();
    let got = load.read();
    rsx! {
        div { class: "cus-root", lang: "{lang}",
            meta { name: "robots", content: "{ROBOTS}" }
            style { "{CSS}" }
            {legal_head("Shared legal documents", &holding_slug)}
            match got.as_ref() {
                None => rsx! {
                    p { class: "cus-muted", role: "status", "Loading shared documents…" }
                },
                Some(Err(error)) => {
                    if blocked(error) {
                        rsx! {
                            {legal_blocked_panel()}
                        }
                    } else {
                        rsx! {
                            {legal_fail(error, retry)}
                        }
                    }
                }
                Some(Ok((snapshot, stale))) => {
                    let pinned = pinned_share_ids(&snapshot.preferences);
                    let current_pick = picked.read().clone();
                    let rows: Vec<(String, String, String, bool, bool)> = snapshot
                        .initial
                        .iter()
                        .map(|share| {
                            (
                                share.id.clone(),
                                share.name.clone(),
                                share.document_id.clone(),
                                is_pinned(&snapshot.preferences, share),
                                current_pick.as_deref() == Some(share.id.as_str()),
                            )
                        })
                        .collect();
                    rsx! {
                        if stale.is_some() {
                            p { class: "cus-note", role: "status", "That shared document is no longer available. Select another shared document below." }
                        }
                        section { class: "cus-tiles", aria_label: "Legal portal summary",
                            div { class: "cus-tile",
                                span { class: "cus-tile-label", "Shared documents" }
                                span { class: "cus-tile-value", "{snapshot.initial.len()}" }
                                span { class: "cus-tile-caption", "First page" }
                            }
                            div { class: "cus-tile",
                                span { class: "cus-tile-label", "Pinned" }
                                span { class: "cus-tile-value", "{pinned.len()}" }
                                span { class: "cus-tile-caption", "Quick access" }
                            }
                        }
                        if rows.is_empty() {
                            div { class: "cus-empty",
                                p { class: "cus-empty-title", "No shared documents" }
                                p { class: "cus-muted", "No documents are shared with your account in this workspace yet." }
                            }
                        }
                        div { class: "cus-rows",
                            for row in rows {
                                button {
                                    key: "{row.0}",
                                    class: if row.4 { "cus-row cus-row-active" } else { "cus-row" },
                                    type: "button",
                                    onclick: move |_| picked.set(Some(row.0.clone())),
                                    span {
                                        span { class: "cus-row-title", "{row.1}" }
                                        span { class: "cus-row-sub", "{row.2}" }
                                    }
                                    span { class: "cus-row-amount",
                                        if row.3 { "Pinned" }
                                    }
                                }
                            }
                        }
                        if let Some(detail) = fresh_detail(&snapshot, &current_pick, pending) {
                            {legal_detail_block(detail)}
                        }
                        p { class: "cus-note", "Select a shared document to load its details. Access is checked again by the legal portal service." }
                    }
                }
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct EnrollIntent {
    pub token: String,
    pub name: String,
    pub password: String,
    pub key: String,
}

impl std::fmt::Debug for EnrollIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnrollIntent")
            .field("token", &"***")
            .field("name", &self.name)
            .field("password", &"***")
            .field("key", &"***")
            .finish()
    }
}

pub fn enroll_key() -> Option<String> {
    mint_key("lenroll")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EnrollView {
    Idle,
    Sending,
    Enrolled,
    Failed(CustomerError),
}

pub fn enroll_view_for(
    intent: Option<&EnrollIntent>,
    result: Option<&Result<Option<EnrollOutcome>, CustomerError>>,
) -> EnrollView {
    let Some(_) = intent else {
        return EnrollView::Idle;
    };
    match result {
        None => EnrollView::Sending,
        Some(Ok(Some(outcome))) => {
            if outcome.enrolled {
                EnrollView::Enrolled
            } else {
                EnrollView::Failed(CustomerError::Unavailable(
                    "invalid enrollment reply".to_owned(),
                ))
            }
        }
        Some(Ok(None)) => EnrollView::Sending,
        Some(Err(error)) => EnrollView::Failed(error.clone()),
    }
}

#[allow(non_snake_case)]
pub fn LegalEnrollForm(port: Arc<dyn LegalPortalPort>, token: String) -> Element {
    legal_enroll_form(port, token, legal_lang(None))
}

fn legal_enroll_form(port: Arc<dyn LegalPortalPort>, token: String, lang: String) -> Element {
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let mut intent = use_signal(|| None::<EnrollIntent>);
    let mut local = use_signal(|| None::<CustomerError>);
    let first = port.clone();
    let submit = use_resource(move || {
        let p = first.clone();
        async move {
            let want = intent.read().clone();
            match want {
                None => Ok(None),
                Some(current) => {
                    let outcome = p
                        .enroll(&current.token, &current.name, &current.password, &current.key)
                        .await?;
                    Ok(Some(outcome))
                }
            }
        }
    });
    let got = submit.read();
    let view = if intent.read().is_none() {
        match local.read().as_ref() {
            Some(error) => EnrollView::Failed(error.clone()),
            None => enroll_view_for(intent.read().as_ref(), got.as_ref()),
        }
    } else {
        enroll_view_for(intent.read().as_ref(), got.as_ref())
    };
    let name_error = enroll_name_error(&name.read());
    let password_error = enroll_password_error(&password.read());
    let armed = !token.is_empty() && valid_enroll_inputs(&token, &name.read(), &password.read());
    let token_for_submit = token.clone();
    let submit_now = move |_: ()| {
        let candidate_token = token_for_submit.clone();
        let candidate_name = name.read().trim().to_owned();
        let candidate_password = password.read().clone();
        if !valid_enroll_inputs(&candidate_token, &candidate_name, &candidate_password) {
            return;
        }
        match enroll_key() {
            Some(key) => {
                local.set(None);
                intent.set(Some(EnrollIntent {
                    token: candidate_token,
                    name: candidate_name,
                    password: candidate_password,
                    key,
                }));
                password.set(String::new());
            }
            None => local.set(Some(entropy_error())),
        }
    };
    let on_submit = Callback::new(submit_now);
    let retry = Callback::new(move |_: ()| {
        let mut current = submit;
        current.restart();
    });
    rsx! {
        div { class: "cus-root", lang: "{lang}",
            meta { name: "robots", content: "{ROBOTS}" }
            style { "{CSS}" }
            {legal_head("Accept your Legal invitation", "")}
            if token.is_empty() {
                div { class: "cus-empty", role: "alert",
                    p { class: "cus-empty-title", "Invitation link required" }
                    p { class: "cus-muted", "Open the complete invitation link from your email, then continue here." }
                }
            } else {
                match &view {
                    EnrollView::Enrolled => rsx! {
                        div { class: "cus-ack", role: "status",
                            p { class: "cus-empty-title", "Account created" }
                            p { class: "cus-muted", "{ENROLLED_TEXT}" }
                        }
                    },
                    EnrollView::Sending => rsx! {
                        div { class: "cus-ack",
                            p { class: "cus-muted", role: "status", "Creating your invited account…" }
                            form {
                                onsubmit: move |event| event.prevent_default(),
                                label { class: "cus-support-label", r#for: "legal-enroll-name", "Your name" }
                                input {
                                    id: "legal-enroll-name",
                                    class: "cus-input",
                                    value: "",
                                    disabled: true,
                                }
                                label { class: "cus-support-label", r#for: "legal-enroll-password", "Choose a password" }
                                input {
                                    id: "legal-enroll-password",
                                    class: "cus-input",
                                    type: "password",
                                    value: "",
                                    disabled: true,
                                }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn",
                                        type: "button",
                                        disabled: true,
                                        "Creating…"
                                    }
                                }
                            }
                        }
                    },
                    EnrollView::Idle | EnrollView::Failed(_) => rsx! {
                        p { class: "cus-muted", "Create an account for the email address that received this invitation. Verify that email before opening shared documents." }
                        if let EnrollView::Failed(error) = &view {
                            {legal_fail(error, retry)}
                        }
                        form {
                            onsubmit: move |event| event.prevent_default(),
                            label { class: "cus-support-label", r#for: "legal-enroll-name", "Your name" }
                            input {
                                id: "legal-enroll-name",
                                class: "cus-input",
                                autocomplete: "name",
                                maxlength: "100",
                                value: "{name.read()}",
                                oninput: move |event| name.set(event.value()),
                            }
                            if let Some(message) = &name_error {
                                if !name.read().trim().is_empty() {
                                    p { class: "cus-error", role: "alert", "{message}" }
                                }
                            }
                            label { class: "cus-support-label", r#for: "legal-enroll-password", "Choose a password" }
                            input {
                                id: "legal-enroll-password",
                                class: "cus-input",
                                type: "password",
                                autocomplete: "new-password",
                                value: "{password.read()}",
                                oninput: move |event| password.set(event.value()),
                            }
                            if let Some(message) = &password_error {
                                if !password.read().is_empty() {
                                    p { class: "cus-error", role: "alert", "{message}" }
                                }
                            }
                            div { class: "cus-ack-actions",
                                button {
                                    class: "cus-btn",
                                    type: "button",
                                    disabled: !armed,
                                    onclick: move |_| on_submit.call(()),
                                    "Create invited account and send verification"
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
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};

    use super::*;
    use erpx_client::TransportResponse;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    #[test]
    fn enroll_intent_credentials_stay_out_of_debug() {
        let intent = EnrollIntent {
            token: "enroll-secret".into(),
            name: "Ada".into(),
            password: "password-secret".into(),
            key: "key-secret".into(),
        };
        let rendered = format!("{intent:?}");
        assert!(!rendered.contains("enroll-secret"), "{rendered}");
        assert!(!rendered.contains("password-secret"), "{rendered}");
        assert!(!rendered.contains("key-secret"), "{rendered}");
        assert_eq!(intent.token, "enroll-secret");
        assert_eq!(intent.password, "password-secret");
    }

    fn snapshot(ids: &[&str], detail: Option<&str>) -> LegalSnapshot {
        LegalSnapshot {
            initial: ids
                .iter()
                .map(|id| LegalShare {
                    id: (*id).to_owned(),
                    document_id: "doc-1".to_owned(),
                    expires_at: 1,
                    user_id: None,
                    name: "Doc".to_owned(),
                    version: 0,
                    checksum: "sum".to_owned(),
                })
                .collect(),
            initial_detail: detail.map(|share_id| LegalDetail {
                share_id: share_id.to_owned(),
                doc: None,
                comments: Vec::new(),
                envelopes: Vec::new(),
                kind: "document".to_owned(),
                billing: Vec::new(),
                signing_enabled: false,
                purchase: None,
            }),
            preferences: LegalPreference {
                pinned_ids: None,
                version: 0,
            },
            command_scope: "0".repeat(64),
        }
    }

    struct FakePort {
        replies: Mutex<VecDeque<Result<LegalSnapshot, CustomerError>>>,
        asked: Mutex<Vec<Option<String>>>,
    }

    impl FakePort {
        fn new(replies: Vec<Result<LegalSnapshot, CustomerError>>) -> Self {
            Self {
                replies: Mutex::new(replies.into()),
                asked: Mutex::new(Vec::new()),
            }
        }
    }

    impl LegalPortalPort for FakePort {
        fn snapshot<'a>(&'a self, share: Option<&'a str>) -> Fut<'a, LegalSnapshot> {
            self.asked.lock().unwrap().push(share.map(str::to_owned));
            let reply = self.replies.lock().unwrap().pop_front().unwrap();
            Box::pin(async move { reply })
        }

        fn list_shares<'a>(&'a self) -> Fut<'a, Vec<LegalShare>> {
            Box::pin(async move { Err(CustomerError::Unavailable("unused".to_owned())) })
        }

        fn get_detail<'a>(&'a self, _share_id: &'a str) -> Fut<'a, Option<LegalDetail>> {
            Box::pin(async move { Err(CustomerError::Unavailable("unused".to_owned())) })
        }

        fn enroll<'a>(
            &'a self,
            _token: &'a str,
            _name: &'a str,
            _password: &'a str,
            _key: &'a str,
        ) -> Fut<'a, EnrollOutcome> {
            Box::pin(async move { Err(CustomerError::Unavailable("unused".to_owned())) })
        }
    }

    fn futures_block<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context, Poll};
        let waker = std::task::Waker::noop().clone();
        let mut context = Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn preset_share_rejects_unusable_values() {
        assert_eq!(preset_share(Some("share-1")).as_deref(), Some("share-1"));
        assert_eq!(preset_share(None), None);
        assert_eq!(preset_share(Some("")), None);
        assert_eq!(preset_share(Some("a/b")), None);
        assert_eq!(preset_share(Some("a\u{0001}b")), None);
    }

    #[test]
    fn preset_loads_selected_detail_when_ready() {
        let port = FakePort::new(vec![Ok(snapshot(&["s1"], Some("s1")))]);
        let (got, stale) =
            futures_block(snapshot_with_preset(&port, Some("s1".to_owned()))).unwrap();
        assert_eq!(stale, None);
        assert!(share_ready(&got, "s1"));
        assert_eq!(
            port.asked.lock().unwrap().clone(),
            vec![Some("s1".to_owned())]
        );
    }

    #[test]
    fn stale_preset_falls_back_to_unselected_list() {
        let port = FakePort::new(vec![
            Err(CustomerError::NotFound),
            Ok(snapshot(&["s2"], None)),
        ]);
        let (got, stale) =
            futures_block(snapshot_with_preset(&port, Some("gone".to_owned()))).unwrap();
        assert_eq!(stale.as_deref(), Some("gone"));
        assert_eq!(got.initial.len(), 1);
        assert_eq!(
            port.asked.lock().unwrap().clone(),
            vec![Some("gone".to_owned()), None]
        );
    }

    #[test]
    fn missing_preset_detail_is_treated_as_stale() {
        let port = FakePort::new(vec![
            Ok(snapshot(&["s2"], None)),
            Ok(snapshot(&["s2"], None)),
        ]);
        let (_, stale) =
            futures_block(snapshot_with_preset(&port, Some("gone".to_owned()))).unwrap();
        assert_eq!(stale.as_deref(), Some("gone"));
    }

    #[test]
    fn bound_detail_requires_current_pick_ready_share() {
        let ready = snapshot(&["s1", "s2"], Some("s1"));
        assert_eq!(
            bound_detail(&ready, &Some("s1".to_owned())).map(|detail| detail.share_id.as_str()),
            Some("s1")
        );
        assert_eq!(bound_detail(&ready, &Some("s2".to_owned())), None);
        assert_eq!(bound_detail(&ready, &None), None);
        let foreign = snapshot(&["s2"], Some("s1"));
        assert_eq!(bound_detail(&foreign, &Some("s1".to_owned())), None);
        let unselected = snapshot(&["s1"], None);
        assert_eq!(bound_detail(&unselected, &Some("s1".to_owned())), None);
    }

    #[test]
    fn fresh_detail_hides_previous_pick_detail_while_refresh_pends() {
        let first = snapshot(&["s1", "s2"], Some("s1"));
        let pick1 = Some("s1".to_owned());
        let pick2 = Some("s2".to_owned());
        assert_eq!(
            fresh_detail(&first, &pick1, false).map(|detail| detail.share_id.as_str()),
            Some("s1")
        );
        assert!(bound_detail(&first, &pick1).is_some());
        assert_eq!(fresh_detail(&first, &pick1, true), None);
        assert_eq!(fresh_detail(&first, &pick2, true), None);
        assert_eq!(fresh_detail(&first, &pick2, false), None);
        let refreshed = snapshot(&["s1", "s2"], Some("s2"));
        assert_eq!(
            fresh_detail(&refreshed, &pick2, false).map(|detail| detail.share_id.as_str()),
            Some("s2")
        );
        assert_eq!(fresh_detail(&refreshed, &pick1, false), None);
    }

    #[test]
    fn legal_lang_validates_and_falls_back_to_en() {
        assert_eq!(legal_lang(Some("th")), "th");
        assert_eq!(legal_lang(Some("th-TH")), "th-TH");
        assert_eq!(legal_lang(Some("zh-Hant")), "zh-Hant");
        assert_eq!(legal_lang(Some("en")), "en");
        assert_eq!(legal_lang(None), "en");
        assert_eq!(legal_lang(Some("")), "en");
        assert_eq!(legal_lang(Some("e")), "en");
        assert_eq!(legal_lang(Some("en_US")), "en");
        assert_eq!(legal_lang(Some("en--US")), "en");
        assert_eq!(legal_lang(Some("-en")), "en");
        assert_eq!(legal_lang(Some("en-")), "en");
        assert_eq!(legal_lang(Some("123")), "en");
        assert_eq!(legal_lang(Some("en US")), "en");
        assert_eq!(legal_lang(Some("en\u{0001}")), "en");
    }

    #[test]
    fn authorized_root_requires_valid_slug_and_unblocked_access() {
        assert!(authorized("acme", None));
        assert!(!authorized("", None));
        assert!(!authorized("Acme", None));
        assert!(!authorized("acme", Some(&CustomerError::Unauthorized)));
        assert!(authorized("acme", Some(&CustomerError::Unavailable("down".to_owned()))));
        assert!(blocked(&CustomerError::Unauthorized));
        assert!(!blocked(&CustomerError::NotFound));
        assert_eq!(ROBOTS, "noindex, nofollow");
    }

    #[derive(Clone)]
    struct LegalWrap(Arc<dyn LegalPortalPort>);

    impl PartialEq for LegalWrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct LegalHomeProps {
        port: LegalWrap,
        slug: String,
        share: Option<String>,
    }

    fn legal_home_root(props: LegalHomeProps) -> Element {
        LegalPortalHomePreselected(props.port.0, props.slug, props.share)
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn has_text(texts: &[String], needle: &str) -> bool {
        texts.iter().any(|text| text.contains(needle))
    }

    fn mount_legal(props: LegalHomeProps) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(legal_home_root, props);
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn invalid_slug_home_never_calls_port() {
        let fake = Arc::new(FakePort::new(vec![Ok(snapshot(&["s1"], None))]));
        let port: Arc<dyn LegalPortalPort> = fake.clone();
        let texts = mount_legal(LegalHomeProps {
            port: LegalWrap(port),
            slug: "Acme".to_owned(),
            share: Some("s1".to_owned()),
        });
        assert!(fake.asked.lock().unwrap().is_empty(), "{texts:?}");
        assert!(
            has_text(&texts, "not available for this workspace"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Try again"), "{texts:?}");
    }

    #[test]
    fn unauthorized_home_shows_blocked_without_retry() {
        let fake = Arc::new(FakePort::new(vec![Err(CustomerError::Unauthorized)]));
        let port: Arc<dyn LegalPortalPort> = fake.clone();
        let texts = mount_legal(LegalHomeProps {
            port: LegalWrap(port),
            slug: "acme".to_owned(),
            share: None,
        });
        assert_eq!(fake.asked.lock().unwrap().clone(), vec![None]);
        assert!(
            has_text(&texts, "not available for this workspace"),
            "{texts:?}"
        );
        assert!(!has_text(&texts, "Try again"), "{texts:?}");
    }

    #[test]
    fn valid_slug_home_loads_shared_documents() {
        let fake = Arc::new(FakePort::new(vec![Ok(snapshot(&["s1"], None))]));
        let port: Arc<dyn LegalPortalPort> = fake.clone();
        let texts = mount_legal(LegalHomeProps {
            port: LegalWrap(port),
            slug: "acme".to_owned(),
            share: None,
        });
        assert_eq!(fake.asked.lock().unwrap().clone(), vec![None]);
        assert!(has_text(&texts, "Shared legal documents"), "{texts:?}");
        assert!(
            !has_text(&texts, "not available for this workspace"),
            "{texts:?}"
        );
    }

    #[test]
    fn preset_errors_other_than_not_found_do_not_fallback() {
        let port = FakePort::new(vec![Err(CustomerError::Unauthorized)]);
        let got = futures_block(snapshot_with_preset(&port, Some("s1".to_owned())));
        assert!(matches!(got, Err(CustomerError::Unauthorized)));
        assert_eq!(port.asked.lock().unwrap().len(), 1);
        let port = FakePort::new(vec![Err(CustomerError::NotFound)]);
        let got = futures_block(snapshot_with_preset(&port, None));
        assert!(matches!(got, Err(CustomerError::NotFound)));
        assert_eq!(port.asked.lock().unwrap().len(), 1);
    }

    #[test]
    fn enroll_origin_accepts_only_clean_account_origins() {
        assert_eq!(
            enroll_origin_of("https://account-dev-erpx.jesadakorn.com/").as_deref(),
            Some("https://account-dev-erpx.jesadakorn.com")
        );
        assert_eq!(
            enroll_origin_of("https://account.example.test:8443").as_deref(),
            Some("https://account.example.test:8443")
        );
        assert_eq!(
            enroll_origin_of("http://127.0.0.1:3101").as_deref(),
            Some("http://127.0.0.1:3101")
        );
        assert_eq!(
            enroll_origin_of("http://[::1]:3101").as_deref(),
            Some("http://[::1]:3101")
        );
        assert_eq!(enroll_origin_of("http://account.example.test"), None);
        assert_eq!(enroll_origin_of("https://user@account.example.test"), None);
        assert_eq!(enroll_origin_of("https://account.example.test/path"), None);
        assert_eq!(enroll_origin_of("https://account.example.test:0"), None);
        assert_eq!(enroll_origin_of("https://account.example.test:0443"), None);
        assert_eq!(enroll_origin_of("javascript://account.example.test"), None);
        assert_eq!(
            enroll_host_of("https://account.example.test:8443").as_deref(),
            Some("account.example.test:8443")
        );
    }

    #[derive(Clone, Default)]
    struct FakeTransport {
        calls: Arc<Mutex<Vec<(String, Vec<(String, String)>, String)>>>,
    }

    impl Transport for FakeTransport {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), String::new()));
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"enrolled\":true}}".to_owned(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"enrolled\":true}}".to_owned(),
            })
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls
                .lock()
                .unwrap()
                .push((url.to_owned(), headers.to_vec(), body.to_owned()));
            Ok(TransportResponse {
                status: 200,
                body: "{\"data\":{\"enrolled\":true}}".to_owned(),
            })
        }
    }

    fn sent_headers(fake: &FakeTransport) -> Vec<(String, String)> {
        fake.calls.lock().unwrap()[0].1.clone()
    }

    #[test]
    fn enroll_port_posts_only_to_account_origin_without_credentials() {
        let fake = FakeTransport::default();
        let port = HttpLegalPortalPort::for_enroll(
            "https://account-dev-erpx.jesadakorn.com/",
            "acme",
            vec![
                ("cookie".to_owned(), "session=secret".to_owned()),
                ("authorization".to_owned(), "Bearer secret".to_owned()),
                ("host".to_owned(), "acme.example.test".to_owned()),
                ("origin".to_owned(), "https://evil.example.test".to_owned()),
                ("x-erpx-context-company".to_owned(), "c1".to_owned()),
                ("accept".to_owned(), "application/json".to_owned()),
            ],
            fake.clone(),
        )
        .unwrap();
        let outcome = port
            .enroll_sync("invite-secret", "Ada", "password-password", "lenroll-test-key-0001")
            .unwrap();
        assert!(outcome.enrolled);
        let calls = fake.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].0,
            "https://account-dev-erpx.jesadakorn.com/api/legal-portal/enroll"
        );
        assert!(!calls[0].0.contains("invite-secret"));
        assert!(calls[0].2.contains("\"token\":\"invite-secret\""));
        let headers = sent_headers(&fake);
        for blocked in ["cookie", "authorization", "x-erpx-context-company"] {
            assert!(
                !headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(blocked)),
                "{headers:?}"
            );
        }
        let origins: Vec<&str> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("origin"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(origins, vec!["https://account-dev-erpx.jesadakorn.com"]);
        let hosts: Vec<&str> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("host"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(hosts, vec!["account-dev-erpx.jesadakorn.com"]);
        let keys: Vec<&str> = headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.as_str())
            .collect();
        assert_eq!(keys, vec!["lenroll-test-key-0001"]);
    }

    #[test]
    fn plain_enroll_sync_still_strips_session_credentials() {
        let fake = FakeTransport::default();
        let port = HttpLegalPortalPort::new(
            "https://acme.example.test",
            "acme",
            vec![
                ("cookie".to_owned(), "session=secret".to_owned()),
                ("Authorization".to_owned(), "Bearer secret".to_owned()),
                ("x-erpx-workspace-branch".to_owned(), "b1".to_owned()),
            ],
            fake.clone(),
        );
        port.enroll_sync("invite-secret", "Ada", "password-password", "lenroll-test-key-0001")
            .unwrap();
        let headers = sent_headers(&fake);
        assert!(
            !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("cookie")
                    || name.eq_ignore_ascii_case("authorization")
                    || name.to_ascii_lowercase().starts_with("x-erpx-")),
            "{headers:?}"
        );
    }

    #[test]
    fn empty_base_reads_use_relative_same_origin_and_enroll_stays_strict() {
        #[derive(Clone)]
        struct Queued {
            calls: Arc<Mutex<Vec<String>>>,
            replies: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
        }

        impl Transport for Queued {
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
                url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                self.calls.lock().unwrap().push(url.to_owned());
                Ok(TransportResponse {
                    status: 200,
                    body: "{\"data\":{\"enrolled\":true}}".to_owned(),
                })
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

        let scope = "0".repeat(64);
        let empty = format!(
            "{{\"data\":{{\"initial\":[],\"preferences\":{{\"pinnedIds\":null,\"version\":0}},\"commandScope\":\"{scope}\"}}}}"
        );
        let queued = Queued {
            calls: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                [(401, "{}".to_owned()), (200, empty), (404, "{}".to_owned())].into(),
            )),
        };
        let port = HttpLegalPortalPort::new("", "acme", Vec::new(), queued.clone());
        assert_eq!(
            port.snapshot_sync(Some("s1")),
            Err(CustomerError::Unauthorized)
        );
        assert!(blocked(&CustomerError::Unauthorized));
        assert_eq!(
            port.snapshot_sync(None)
                .expect("empty snapshot")
                .initial
                .len(),
            0
        );
        assert_eq!(port.detail_sync("s1").expect("absent detail"), None);
        let calls = queued.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec![
                "/api/legal-portal/acme/presentation-snapshot?share=s1".to_owned(),
                "/api/legal-portal/acme/presentation-snapshot".to_owned(),
                "/api/legal-portal/acme/s1".to_owned(),
            ]
        );
        assert_eq!(
            port.enroll_sync(
                "invite-secret",
                "Ada",
                "password-password",
                "lenroll-test-key-0001"
            ),
            Err(CustomerError::Invalid(
                "portal address is required".to_owned()
            ))
        );
        assert_eq!(queued.calls.lock().unwrap().len(), 3);
    }

    #[test]
    fn legal_portal_list_rejects_response_after_organization_change() {
        #[derive(Clone)]
        struct BumpingTransport {
            generation: Arc<Mutex<u64>>,
        }

        impl Transport for BumpingTransport {
            fn get(
                &self,
                _url: &str,
                _headers: &[(String, String)],
            ) -> Result<TransportResponse, String> {
                if let Ok(mut held) = self.generation.lock() {
                    *held = held.wrapping_add(1);
                }
                Ok(TransportResponse {
                    status: 200,
                    body: "{\"data\":[]}".to_owned(),
                })
            }

            fn post(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                Ok(TransportResponse {
                    status: 200,
                    body: "{\"data\":{\"enrolled\":true}}".to_owned(),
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
                    body: "{\"data\":{\"enrolled\":true}}".to_owned(),
                })
            }
        }

        let generation = Arc::new(Mutex::new(0));
        let port = HttpLegalPortalPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            BumpingTransport {
                generation: generation.clone(),
            },
        )
        .with_live(
            Arc::new(Mutex::new(None)),
            generation,
            Arc::new(Mutex::new(None)),
        );
        let outcome = port.list_sync();
        assert!(matches!(
            outcome,
            Err(CustomerError::Unavailable(message)) if message.contains("organization changed")
        ));
    }

    #[test]
    fn actor_switch_mid_flight_discards_get_and_enroll_replies() {
        #[derive(Clone)]
        struct ActorSwap {
            user: Arc<Mutex<Option<String>>>,
            swap: bool,
            status: u16,
            body: String,
            transport_error: Option<String>,
        }

        impl ActorSwap {
            fn reply(&self) -> Result<TransportResponse, String> {
                if self.swap {
                    *self.user.lock().unwrap() = Some("user-2".to_owned());
                }
                if let Some(error) = &self.transport_error {
                    return Err(error.clone());
                }
                Ok(TransportResponse {
                    status: self.status,
                    body: self.body.clone(),
                })
            }
        }

        impl Transport for ActorSwap {
            fn get(
                &self,
                _url: &str,
                _headers: &[(String, String)],
            ) -> Result<TransportResponse, String> {
                self.reply()
            }

            fn post(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                self.reply()
            }

            fn patch(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<TransportResponse, String> {
                self.reply()
            }
        }

        fn make(
            swap: bool,
            status: u16,
            body: &str,
            transport_error: Option<&str>,
        ) -> HttpLegalPortalPort<ActorSwap> {
            let user = Arc::new(Mutex::new(Some("user-1".to_owned())));
            HttpLegalPortalPort::new(
                "https://acme.example.test",
                "acme",
                Vec::new(),
                ActorSwap {
                    user: user.clone(),
                    swap,
                    status,
                    body: body.to_owned(),
                    transport_error: transport_error.map(str::to_owned),
                },
            )
            .with_live(Arc::new(Mutex::new(None)), Arc::new(Mutex::new(0)), user)
        }

        assert_eq!(
            make(false, 200, "{}", Some("dial-reset-9911")).list_sync(),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        assert_eq!(
            make(true, 200, "{}", Some("dial-reset-9911")).list_sync(),
            Err(stale_org_error())
        );
        let error = make(
            true,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        )
        .list_sync()
        .expect_err("swapped failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("co1-secret-9911"));
        assert_eq!(
            make(true, 200, "{\"data\":[]}", None).list_sync(),
            Err(stale_org_error())
        );
        assert_eq!(
            make(false, 200, "{}", Some("dial-reset-9911")).enroll_sync(
                "invite-secret",
                "Ada",
                "password-password",
                "lenroll-test-key-0001",
            ),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        assert_eq!(
            make(true, 200, "{}", Some("dial-reset-9911")).enroll_sync(
                "invite-secret",
                "Ada",
                "password-password",
                "lenroll-test-key-0001",
            ),
            Err(stale_org_error())
        );
        assert_eq!(
            make(true, 200, "{\"data\":{\"enrolled\":true}}", None).enroll_sync(
                "invite-secret",
                "Ada",
                "password-password",
                "lenroll-test-key-0001",
            ),
            Err(stale_org_error())
        );
    }
}
