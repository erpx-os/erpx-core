use std::sync::{Arc, Mutex};

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::port::{
    CustomerError, Doc, Fut, SupportEvidenceLink, SupportEvidenceSet, command_headers, data_of,
    map_status, scoped_headers, stale_org_error,
};
use crate::view_state::{error_line, retryable};

pub const UPLOAD_MAX_BYTES: i64 = 10 * 1024 * 1024;
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const TARGET_TYPE: &str = "customer_access_binding";
const PURPOSE_KEY: &str = "customer_support_evidence";
const COMPONENT_KIND: &str = "action";
const SUPPORT_COMPONENT: &str = "request_support";

#[derive(Clone, PartialEq, Eq)]
pub struct UploadFile {
    pub name: String,
    pub media_type: String,
    pub bytes: Arc<Vec<u8>>,
}

impl std::fmt::Debug for UploadFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadFile")
            .field("name", &self.name)
            .field("media_type", &self.media_type)
            .field("bytes_len", &self.bytes.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceReservation {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceUpload {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub source_id: String,
    pub state: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkStatus {
    pub link_id: String,
    pub set_id: String,
    pub source_state: Option<String>,
    pub link_state: String,
    pub scan_attempts: i64,
    pub scan_last_result: Option<String>,
    pub preview_available: bool,
    pub bindable: bool,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
    pub withdrawn_at: Option<i64>,
}

pub trait BytesTransport: Send + Sync {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String>;
}

pub trait AttachmentPort: Send + Sync {
    fn create_set<'a>(&'a self, _doc: &'a Doc, _key: &'a str) -> Fut<'a, SupportEvidenceSet> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support evidence uploads are not available for this document.".into(),
            ))
        })
    }
    fn reserve_file<'a>(
        &'a self,
        _set_id: &'a str,
        _filename: &'a str,
        _media_type: &'a str,
        _bytes_len: i64,
        _key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support evidence uploads are not available for this document.".into(),
            ))
        })
    }
    fn upload_file<'a>(
        &'a self,
        _reservation: &'a EvidenceReservation,
        _media_type: &'a str,
        _bytes: &'a [u8],
    ) -> Fut<'a, EvidenceUpload> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support evidence uploads are not available for this document.".into(),
            ))
        })
    }
    fn link_status<'a>(&'a self, _link_id: &'a str) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support evidence files are not available for this document.".into(),
            ))
        })
    }
    fn withdraw_file<'a>(
        &'a self,
        _link_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            Err(CustomerError::Invalid(
                "Support evidence files are not available for this document.".into(),
            ))
        })
    }
    fn upload_available(&self) -> bool {
        false
    }
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 11] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/gif",
        "image/webp",
        "text/plain",
        "application/zip",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "application/msword",
    ];
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if MEDIA.contains(&lowered.as_str()) {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    let media = if lowered.ends_with(".pdf") {
        "application/pdf"
    } else if lowered.ends_with(".jpg") || lowered.ends_with(".jpeg") {
        "image/jpeg"
    } else if lowered.ends_with(".png") {
        "image/png"
    } else if lowered.ends_with(".gif") {
        "image/gif"
    } else if lowered.ends_with(".webp") {
        "image/webp"
    } else if lowered.ends_with(".txt") {
        "text/plain"
    } else if lowered.ends_with(".zip") {
        "application/zip"
    } else if lowered.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lowered.ends_with(".xlsx") {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else if lowered.ends_with(".pptx") {
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    } else if lowered.ends_with(".doc") {
        "application/msword"
    } else {
        return None;
    };
    Some(media.to_owned())
}

pub fn upload_file_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.chars().count() <= 255
        && !name.chars().any(char::is_control)
        && upload_media_type(&file.name, Some(&file.media_type)).as_deref()
            == Some(file.media_type.as_str())
        && (1..=UPLOAD_MAX_BYTES as usize).contains(&file.bytes.len())
}

pub fn evidence_create_key(doc: &Doc) -> String {
    command_key(
        "customer-evidence-create",
        &[doc.id.as_str(), &doc.binding_version.to_string()],
    )
}

fn sha256_hex(bytes: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut state: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut padded = bytes.to_vec();
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for index in 0..16 {
            w[index] = u32::from_be_bytes([
                chunk[index * 4],
                chunk[index * 4 + 1],
                chunk[index * 4 + 2],
                chunk[index * 4 + 3],
            ]);
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7) ^ w[index - 15].rotate_right(18) ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17) ^ w[index - 2].rotate_right(19) ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h) =
            (state[0], state[1], state[2], state[3], state[4], state[5], state[6], state[7]);
        for index in 0..64 {
            let big_s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(big_s1)
                .wrapping_add(ch)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let big_s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = big_s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
    let mut out = String::with_capacity(64);
    for word in state {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

pub fn evidence_reserve_key(set_id: &str, file: &UploadFile) -> String {
    let digest = sha256_hex(&file.bytes);
    command_key(
        "customer-evidence-reserve",
        &[
            set_id,
            file.name.trim(),
            file.media_type.as_str(),
            &file.bytes.len().to_string(),
            &digest,
        ],
    )
}

pub fn evidence_withdraw_key(link_id: &str, reason: &str) -> String {
    command_key(
        "customer-evidence-withdraw",
        &[link_id, reason.trim()],
    )
}

pub fn evidence_set_for_upload(sets: &[SupportEvidenceSet], doc: &Doc) -> Option<String> {
    sets.iter()
        .find(|set| {
            set.state == "draft"
                && set.component_ref == SUPPORT_COMPONENT
                && set.expected_target_version == doc.binding_version
        })
        .map(|set| set.id.clone())
}

fn valid_id(value: &str) -> bool {
    (1..=180).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

fn bounded_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && !value.chars().any(char::is_control)
}

fn check_key(key: &str) -> Result<(), CustomerError> {
    if valid_command_key(key) {
        Ok(())
    } else {
        Err(CustomerError::Invalid(
            "Use a valid Idempotency-Key for this action.".into(),
        ))
    }
}

fn check_doc(doc: &Doc) -> Result<(), CustomerError> {
    if !valid_id(&doc.id) {
        return Err(CustomerError::Invalid(
            "portal document id is required".into(),
        ));
    }
    if doc.binding_version < 1 {
        return Err(CustomerError::Invalid(
            "Document access version is missing. Refresh the document, then try again.".into(),
        ));
    }
    Ok(())
}

fn bad_reply() -> CustomerError {
    CustomerError::Unavailable("invalid support evidence reply".into())
}

fn text_of(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn created_set_of(data: &Value, doc: &Doc) -> Result<SupportEvidenceSet, CustomerError> {
    if text_of(data, "targetType").as_deref() != Some(TARGET_TYPE)
        || text_of(data, "targetId").as_deref() != Some(doc.id.as_str())
        || text_of(data, "componentKind").as_deref() != Some(COMPONENT_KIND)
        || text_of(data, "purposeKey").as_deref() != Some(PURPOSE_KEY)
    {
        return Err(bad_reply());
    }
    let id = text_of(data, "id").filter(|value| valid_id(value)).ok_or_else(bad_reply)?;
    let component_ref = match data.get("componentRef") {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        Some(_) => return Err(bad_reply()),
    };
    let expected = data
        .get("expectedTargetVersion")
        .and_then(Value::as_i64)
        .filter(|value| (1..=MAX_SAFE).contains(value))
        .ok_or_else(bad_reply)?;
    let required_count = data
        .get("requiredCount")
        .and_then(Value::as_i64)
        .filter(|value| (0..=MAX_SAFE).contains(value))
        .ok_or_else(bad_reply)?;
    let state = text_of(data, "state")
        .filter(|value| bounded_text(value, 32))
        .ok_or_else(bad_reply)?;
    let link_rows = data
        .get("links")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= 100)
        .ok_or_else(bad_reply)?;
    let mut links = Vec::new();
    for link in link_rows {
        let link_id = text_of(link, "id").filter(|value| valid_id(value)).ok_or_else(bad_reply)?;
        let filename = text_of(link, "filename")
            .filter(|value| bounded_text(value, 255))
            .ok_or_else(bad_reply)?;
        let link_state = text_of(link, "linkState")
            .filter(|value| bounded_text(value, 64))
            .ok_or_else(bad_reply)?;
        let source_state = match link.get("sourceState") {
            Some(Value::String(value)) => value.clone(),
            Some(Value::Null) | None => String::new(),
            Some(_) => return Err(bad_reply()),
        };
        if links.iter().any(|seen: &SupportEvidenceLink| seen.id == link_id) {
            return Err(bad_reply());
        }
        links.push(SupportEvidenceLink {
            id: link_id,
            filename,
            source_state,
            link_state,
        });
    }
    let set = SupportEvidenceSet {
        id,
        component_ref,
        expected_target_version: expected,
        required_count,
        state,
        links,
    };
    if set.component_ref != SUPPORT_COMPONENT
        || set.state != "draft"
        || set.expected_target_version != doc.binding_version
    {
        return Err(bad_reply());
    }
    Ok(set)
}

fn reservation_of(data: &Value) -> Result<EvidenceReservation, CustomerError> {
    Ok(EvidenceReservation {
        upload_intent_id: text_of(data, "uploadIntentId")
            .filter(|value| valid_id(value))
            .ok_or_else(bad_reply)?,
        attachment_link_id: text_of(data, "attachmentLinkId")
            .filter(|value| valid_id(value))
            .ok_or_else(bad_reply)?,
        upload_url: text_of(data, "uploadUrl")
            .filter(|value| bounded_text(value, 2048))
            .ok_or_else(bad_reply)?,
        expires_at: data
            .get("expiresAt")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(bad_reply)?,
    })
}

fn upload_of(
    data: &Value,
    reservation: &EvidenceReservation,
) -> Result<EvidenceUpload, CustomerError> {
    let upload = EvidenceUpload {
        upload_intent_id: text_of(data, "uploadIntentId").ok_or_else(bad_reply)?,
        attachment_link_id: text_of(data, "attachmentLinkId").ok_or_else(bad_reply)?,
        source_id: text_of(data, "sourceId")
            .filter(|value| valid_id(value))
            .ok_or_else(bad_reply)?,
        state: text_of(data, "state")
            .filter(|value| bounded_text(value, 64))
            .ok_or_else(bad_reply)?,
    };
    if upload.upload_intent_id != reservation.upload_intent_id
        || upload.attachment_link_id != reservation.attachment_link_id
        || text_of(data, "status").as_deref() != Some("scan_pending")
    {
        return Err(bad_reply());
    }
    Ok(upload)
}

fn opt_int(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(value) => value.as_i64().map(Some),
        None => None,
    }
}

fn safe_opt(row: &Value, key: &str) -> Option<Option<i64>> {
    match opt_int(row, key)? {
        None => Some(None),
        Some(value) if (0..=MAX_SAFE).contains(&value) => Some(Some(value)),
        _ => None,
    }
}

fn opt_bounded(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(text)) if bounded_text(text, max) => Some(Some(text.clone())),
        _ => None,
    }
}

fn link_status_of(data: &Value, link_id: &str) -> Result<LinkStatus, CustomerError> {
    let bad = || CustomerError::Unavailable("malformed support evidence status".into());
    let scan = data.get("scan").filter(|value| value.is_object()).ok_or_else(bad)?;
    let status = LinkStatus {
        link_id: text_of(data, "linkId").ok_or_else(bad)?,
        set_id: text_of(data, "setId")
            .filter(|value| valid_id(value))
            .ok_or_else(bad)?,
        source_state: opt_bounded(data, "sourceState", 64).ok_or_else(bad)?,
        link_state: text_of(data, "linkState")
            .filter(|value| bounded_text(value, 64))
            .ok_or_else(bad)?,
        scan_attempts: scan
            .get("attempts")
            .and_then(Value::as_i64)
            .filter(|value| (0..=12).contains(value))
            .ok_or_else(bad)?,
        scan_last_result: opt_bounded(scan, "lastResult", 64).ok_or_else(bad)?,
        preview_available: data
            .get("previewAvailable")
            .and_then(Value::as_bool)
            .ok_or_else(bad)?,
        bindable: data.get("bindable").and_then(Value::as_bool).ok_or_else(bad)?,
        expires_at: data
            .get("expiresAt")
            .and_then(Value::as_i64)
            .filter(|value| (0..=MAX_SAFE).contains(value))
            .ok_or_else(bad)?,
        bound_at: safe_opt(data, "boundAt").ok_or_else(bad)?,
        withdrawn_at: safe_opt(data, "withdrawnAt").ok_or_else(bad)?,
    };
    if status.link_id != link_id {
        return Err(bad());
    }
    Ok(status)
}

fn withdraw_reason(reason: &str) -> Result<String, CustomerError> {
    let reason = reason.trim();
    if !(3..=1000).contains(&reason.chars().count()) || reason.chars().any(char::is_control) {
        return Err(CustomerError::Invalid(
            "Add a withdrawal reason of at least 3 characters.".into(),
        ));
    }
    Ok(reason.to_owned())
}

pub struct HttpAttachmentPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Arc<Mutex<Option<Context>>>,
    context_user: Arc<Mutex<Option<String>>>,
    generation: Arc<Mutex<u64>>,
    transport: T,
    upload_transport: Option<Arc<dyn BytesTransport>>,
}

impl<T: Transport> HttpAttachmentPort<T> {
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
            upload_transport: None,
        }
    }

    pub fn with_upload_transport(mut self, transport: Arc<dyn BytesTransport>) -> Self {
        self.upload_transport = Some(transport);
        self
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
        let headers = scoped_headers(&self.headers, context.as_ref(), user.as_deref());
        ((*generation, context.clone(), user.clone()), headers)
    }

    fn check_slug(&self) -> Result<(), CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn evidence_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/customer-portal/{}/attachments{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, url: &str) -> Result<TransportResponse, CustomerError> {
        let (stamp, headers) = self.stamp_headers();
        let reply = self.transport.get(url, &headers);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(&self, url: &str, key: &str, body: &str) -> Result<TransportResponse, CustomerError> {
        let (stamp, mut source) = self.stamp_headers();
        source.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
        let headers = command_headers(source, key);
        let reply = self.transport.post(url, &headers, body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn upload_url_for(&self, reservation: &EvidenceReservation) -> Result<String, CustomerError> {
        let expected = format!(
            "/api/customer-portal/{}/attachments/uploads/{}/content",
            escape(&self.slug),
            escape(&reservation.upload_intent_id)
        );
        if reservation.upload_url == expected {
            return Ok(format!("{}{expected}", self.base));
        }
        if reservation
            .upload_url
            .strip_prefix(self.base.as_str())
            .is_some_and(|path| path == expected)
        {
            return Ok(reservation.upload_url.clone());
        }
        Err(bad_reply())
    }

    fn put_bytes(
        &self,
        url: &str,
        media_type: &str,
        body: &[u8],
    ) -> Result<TransportResponse, CustomerError> {
        let transport = self.upload_transport.as_ref().ok_or_else(|| {
            CustomerError::Unavailable(
                "Support evidence uploads are not available in this workspace.".into(),
            )
        })?;
        let (stamp, mut headers) = self.stamp_headers();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push(("content-type".to_owned(), media_type.to_owned()));
        let reply = transport.put_bytes(url, &headers, body);
        self.check_stamp(&stamp)?;
        let reply = reply.map_err(CustomerError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> AttachmentPort for HttpAttachmentPort<T> {
    fn create_set<'a>(&'a self, doc: &'a Doc, key: &'a str) -> Fut<'a, SupportEvidenceSet> {
        Box::pin(async move {
            self.check_slug()?;
            check_doc(doc)?;
            check_key(key)?;
            let body = serde_json::json!({
                "targetType": TARGET_TYPE,
                "targetId": doc.id,
                "componentKind": COMPONENT_KIND,
                "componentRef": SUPPORT_COMPONENT,
                "purposeKey": PURPOSE_KEY,
                "expectedTargetVersion": doc.binding_version,
            });
            let reply = self.post(
                &self.evidence_url("/attachment-sets"),
                key,
                &body.to_string(),
            )?;
            created_set_of(&data_of(&reply.body)?, doc)
        })
    }

    fn reserve_file<'a>(
        &'a self,
        set_id: &'a str,
        filename: &'a str,
        media_type: &'a str,
        bytes_len: i64,
        key: &'a str,
    ) -> Fut<'a, EvidenceReservation> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(set_id) {
                return Err(CustomerError::Invalid(
                    "evidence file set is required".into(),
                ));
            }
            let filename = filename.trim();
            if !bounded_text(filename, 255) {
                return Err(CustomerError::Invalid(
                    "Select a file with a name of at most 255 characters.".into(),
                ));
            }
            if !bounded_text(media_type, 100) {
                return Err(CustomerError::Invalid(
                    "Choose a supported evidence file.".into(),
                ));
            }
            if !(1..=UPLOAD_MAX_BYTES).contains(&bytes_len) {
                return Err(CustomerError::Invalid(
                    "Select an evidence file between 1 byte and 10 MB.".into(),
                ));
            }
            check_key(key)?;
            let body = serde_json::json!({
                "filename": filename,
                "mediaType": media_type,
                "bytes": bytes_len,
                "caption": null,
            });
            let reply = self.post(
                &self.evidence_url(&format!("/attachment-sets/{}/files", escape(set_id))),
                key,
                &body.to_string(),
            )?;
            reservation_of(&data_of(&reply.body)?)
        })
    }

    fn upload_file<'a>(
        &'a self,
        reservation: &'a EvidenceReservation,
        media_type: &'a str,
        bytes: &'a [u8],
    ) -> Fut<'a, EvidenceUpload> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(&reservation.upload_intent_id)
                || !valid_id(&reservation.attachment_link_id)
            {
                return Err(CustomerError::Invalid("evidence file is required".into()));
            }
            if !bounded_text(media_type, 100) {
                return Err(CustomerError::Invalid(
                    "Choose a supported evidence file.".into(),
                ));
            }
            if bytes.is_empty() || bytes.len() as i64 > UPLOAD_MAX_BYTES {
                return Err(CustomerError::Invalid(
                    "Select an evidence file between 1 byte and 10 MB.".into(),
                ));
            }
            let url = self.upload_url_for(reservation)?;
            let reply = self.put_bytes(&url, media_type, bytes)?;
            upload_of(&data_of(&reply.body)?, reservation)
        })
    }

    fn link_status<'a>(&'a self, link_id: &'a str) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(link_id) {
                return Err(CustomerError::Invalid("evidence file is required".into()));
            }
            let reply = self.get(
                &self.evidence_url(&format!("/attachment-links/{}/status", escape(link_id))),
            )?;
            link_status_of(&data_of(&reply.body)?, link_id)
        })
    }

    fn withdraw_file<'a>(
        &'a self,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, LinkStatus> {
        Box::pin(async move {
            self.check_slug()?;
            if !valid_id(link_id) {
                return Err(CustomerError::Invalid("evidence file is required".into()));
            }
            check_key(key)?;
            let reason = withdraw_reason(reason)?;
            let body = serde_json::json!({ "reason": reason });
            let reply = self.post(
                &self.evidence_url(&format!("/attachment-links/{}/withdraw", escape(link_id))),
                key,
                &body.to_string(),
            )?;
            let status = link_status_of(&data_of(&reply.body)?, link_id)?;
            if status.link_state != "withdrawn" || status.withdrawn_at.is_none() {
                return Err(CustomerError::Unavailable(
                    "malformed support evidence status".into(),
                ));
            }
            Ok(status)
        })
    }

    fn upload_available(&self) -> bool {
        self.upload_transport.is_some()
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct UploadIntent {
    pub doc: Doc,
    pub file: UploadFile,
    pub create_key: String,
}

impl std::fmt::Debug for UploadIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadIntent")
            .field("doc", &self.doc.id)
            .field("file", &self.file)
            .field("create_key", &"***")
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadView {
    Idle,
    Sending,
    Uploaded(EvidenceUpload),
    Failed(CustomerError),
}

pub fn upload_view_for(
    doc: &Doc,
    intent: Option<&UploadIntent>,
    result: Option<&Result<Option<EvidenceUpload>, CustomerError>>,
) -> UploadView {
    let Some(intent) = intent else {
        return UploadView::Idle;
    };
    if intent.doc.id != doc.id || intent.doc.binding_version != doc.binding_version {
        return UploadView::Idle;
    }
    match result {
        None => UploadView::Sending,
        Some(Ok(Some(uploaded))) => UploadView::Uploaded(uploaded.clone()),
        Some(Ok(None)) => UploadView::Sending,
        Some(Err(error)) => UploadView::Failed(error.clone()),
    }
}

const CSS: &str = include_str!("customer.css");
const UPLOADED_TEXT: &str =
    "Evidence file uploaded. It will be attached when its security scan passes.";
const UNAVAILABLE_TEXT: &str = "Adding evidence files is not available in this workspace.";

#[allow(non_snake_case)]
pub fn EvidenceUploadForm(
    port: Arc<dyn crate::port::CustomerPort>,
    doc: Doc,
    on_added: Callback<()>,
) -> Element {
    let attachment = port.attachment_port();
    let Some(attachment) = attachment else {
        return rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "{UNAVAILABLE_TEXT}" }
            }
        };
    };
    if !attachment.upload_available() {
        return rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "{UNAVAILABLE_TEXT}" }
            }
        };
    }
    let picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let upload_file = use_signal(|| None::<UploadFile>);
    let pick_failed = use_signal(|| None::<String>);
    let intent = use_signal(|| None::<UploadIntent>);
    let reported = use_signal(|| None::<String>);
    let seen_doc = use_signal(|| doc.id.clone());
    let pick_read = use_resource(move || {
        let picked = picked_file;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type) if (1..=(UPLOAD_MAX_BYTES as u64)).contains(&size) => {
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
                            "Select a PDF, image, or document between 1 byte and 10 MB."
                                .to_owned(),
                        ),
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        match &*pick_read.read() {
            Some(Ok(Some(file))) => {
                if upload_file.read().as_ref() != Some(file) {
                    let mut current = upload_file;
                    current.set(Some(file.clone()));
                }
                if pick_failed.read().is_some() {
                    let mut failed = pick_failed;
                    failed.set(None);
                }
            }
            Some(Err(message)) => {
                if pick_failed.read().as_deref() != Some(message.as_str()) {
                    let mut failed = pick_failed;
                    failed.set(Some(message.clone()));
                }
            }
            _ => {}
        }
    });
    let doc_now = doc.clone();
    use_effect(move || {
        if seen_doc.read().clone() == doc_now.id {
            return;
        }
        let mut seen = seen_doc;
        seen.set(doc_now.id.clone());
        let mut picked = picked_file;
        picked.set(None);
        let mut current_file = upload_file;
        current_file.set(None);
        let mut failed = pick_failed;
        failed.set(None);
        let mut current = intent;
        current.set(None);
        let mut done = reported;
        done.set(None);
    });
    let submit_port = port.clone();
    let upload_submit = use_resource(move || {
        let p = submit_port.clone();
        async move {
            match intent.read().clone() {
                None => Ok(None),
                Some(current) => {
                    let outcome: Result<EvidenceUpload, CustomerError> = async {
                        let Some(attachment) = p.attachment_port() else {
                            return Err(CustomerError::Invalid(UNAVAILABLE_TEXT.into()));
                        };
                        let sets = p.list_support_evidence(&current.doc).await?;
                        let set_id = match evidence_set_for_upload(&sets, &current.doc) {
                            Some(id) => id,
                            None => attachment
                                .create_set(&current.doc, &current.create_key)
                                .await?
                                .id,
                        };
                        let reserve_key = evidence_reserve_key(&set_id, &current.file);
                        let reservation = attachment
                            .reserve_file(
                                &set_id,
                                &current.file.name,
                                &current.file.media_type,
                                current.file.bytes.len() as i64,
                                &reserve_key,
                            )
                            .await?;
                        attachment
                            .upload_file(
                                &reservation,
                                &current.file.media_type,
                                &current.file.bytes,
                            )
                            .await
                    }
                    .await;
                    outcome.map(Some)
                }
            }
        }
    });
    let view = upload_view_for(&doc, intent.read().as_ref(), upload_submit.read().as_ref());
    let added = on_added;
    let effect_doc = doc.clone();
    let effect_submit = upload_submit;
    use_effect(move || {
        let Some(current) = intent.read().clone() else {
            return;
        };
        let now = upload_view_for(
            &effect_doc,
            Some(&current),
            effect_submit.read().as_ref(),
        );
        if let UploadView::Uploaded(_) = now {
            let stamp = format!("{}:{}", current.create_key, current.file.name);
            if reported.read().as_deref() != Some(stamp.as_str()) {
                let mut done = reported;
                done.set(Some(stamp));
                added.call(());
            }
        }
    });
    let ready_file = upload_file.read().clone().filter(upload_file_ok);
    let busy = matches!(view, UploadView::Sending);
    let submit_handle = upload_submit;
    let doc_for_submit = doc.clone();
    let on_upload = Callback::new(move |_: ()| {
        if intent.read().is_some() && busy {
            return;
        }
        let Some(file) = upload_file.read().clone().filter(upload_file_ok) else {
            return;
        };
        let current_doc = doc_for_submit.clone();
        let mut current = intent;
        current.set(Some(UploadIntent {
            create_key: evidence_create_key(&current_doc),
            doc: current_doc,
            file,
        }));
        let mut done = reported;
        done.set(None);
        let mut run = submit_handle;
        run.restart();
    });
    let retry_handle = upload_submit;
    let on_retry = Callback::new(move |_: ()| {
        let mut run = retry_handle;
        run.restart();
    });
    let pick_handle = pick_read;
    let on_pick = Callback::new(move |data: dioxus::html::FileData| {
        let mut picked = picked_file;
        picked.set(Some(data));
        let mut read = pick_handle;
        read.restart();
        let mut failed = pick_failed;
        failed.set(None);
    });
    let selected = upload_file.read().clone();
    let pick_error = pick_failed.read().clone();
    rsx! {
        div { class: "cus-ack",
            style { "{CSS}" }
            h3 { class: "cus-h2", "Add evidence files" }
            p { class: "cus-muted", "Optionally attach a photo or document that explains this support request. Every file is scanned before it can be sent." }
            label { class: "cus-support-label", r#for: "cus-evidence-file", "Photo or document (up to 10 MB)" }
            input {
                id: "cus-evidence-file",
                class: "cus-input",
                r#type: "file",
                accept: ".pdf,.jpg,.jpeg,.png,.gif,.webp,.txt,.doc,.docx,.xlsx,.pptx,.zip",
                disabled: busy,
                onchange: move |event| {
                    if let Some(data) = event.files().into_iter().next() {
                        on_pick.call(data);
                    }
                },
            }
            if let Some(file) = &selected {
                p { class: "cus-muted", "{file.name} · {file.bytes.len()} bytes" }
            }
            if let Some(message) = &pick_error {
                p { class: "cus-error", role: "alert", "{message}" }
            }
            div { class: "cus-ack-actions",
                button {
                    class: "cus-btn",
                    type: "button",
                    disabled: busy || ready_file.is_none(),
                    onclick: move |_| on_upload.call(()),
                    if busy { "Sending…" } else { "Add evidence file" }
                }
                if let UploadView::Failed(error) = &view {
                    if retryable(error) {
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| on_retry.call(()),
                            "Retry upload"
                        }
                    }
                }
            }
            match &view {
                UploadView::Uploaded(_) => rsx! {
                    p { class: "cus-muted", role: "status", "{UPLOADED_TEXT}" }
                },
                UploadView::Failed(error) => rsx! {
                    div { class: "cus-load-error",
                        p { class: "cus-error", role: "alert", "{error_line(error)}" }
                        p { class: "cus-muted", "The original upload has no confirmed result. Retry it exactly as submitted." }
                    }
                },
                _ => rsx! {},
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn reserve_key_binds_file_content() {
        let first = UploadFile {
            name: "evidence.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(b"first-bytes".to_vec()),
        };
        let same_size_other = UploadFile {
            name: "evidence.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(b"other-bytes".to_vec()),
        };
        let replay = UploadFile {
            name: "evidence.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            bytes: Arc::new(b"first-bytes".to_vec()),
        };
        assert_ne!(
            evidence_reserve_key("set-1", &first),
            evidence_reserve_key("set-1", &same_size_other)
        );
        assert_eq!(
            evidence_reserve_key("set-1", &first),
            evidence_reserve_key("set-1", &replay)
        );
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

    struct ActorSwap {
        user: Arc<Mutex<Option<String>>>,
        swapped: Option<String>,
        swap: bool,
        status: u16,
        body: String,
        transport_error: Option<String>,
    }

    impl ActorSwap {
        fn reply(&self) -> Result<TransportResponse, String> {
            if self.swap {
                *self.user.lock().unwrap() = self.swapped.clone();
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

    struct ActorSwapBytes {
        user: Arc<Mutex<Option<String>>>,
        swapped: Option<String>,
        swap: bool,
        status: u16,
        body: String,
        transport_error: Option<String>,
    }

    impl BytesTransport for ActorSwapBytes {
        fn put_bytes(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &[u8],
        ) -> Result<TransportResponse, String> {
            if self.swap {
                *self.user.lock().unwrap() = self.swapped.clone();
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

    fn actor_port(
        swap: bool,
        status: u16,
        body: &str,
        transport_error: Option<&str>,
    ) -> HttpAttachmentPort<ActorSwap> {
        let user = Arc::new(Mutex::new(Some("usr-old-7d2e".to_owned())));
        let stub = ActorSwap {
            user: user.clone(),
            swapped: Some("usr-new-51ab".to_owned()),
            swap,
            status,
            body: body.to_owned(),
            transport_error: transport_error.map(str::to_owned),
        };
        HttpAttachmentPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub).with_live(
            Arc::new(Mutex::new(None)),
            Arc::new(Mutex::new(0)),
            user,
        )
    }

    fn actor_upload_port(
        swap: bool,
        status: u16,
        body: &str,
        transport_error: Option<&str>,
    ) -> HttpAttachmentPort<ActorSwap> {
        let user = Arc::new(Mutex::new(Some("usr-old-7d2e".to_owned())));
        let stub = ActorSwap {
            user: user.clone(),
            swapped: Some("usr-new-51ab".to_owned()),
            swap: false,
            status: 200,
            body: String::new(),
            transport_error: None,
        };
        let bytes = ActorSwapBytes {
            user: user.clone(),
            swapped: Some("usr-new-51ab".to_owned()),
            swap,
            status,
            body: body.to_owned(),
            transport_error: transport_error.map(str::to_owned),
        };
        HttpAttachmentPort::new("http://127.0.0.1:4100", "acme", Vec::new(), stub)
            .with_live(
                Arc::new(Mutex::new(None)),
                Arc::new(Mutex::new(0)),
                user,
            )
            .with_upload_transport(Arc::new(bytes))
    }

    fn actor_doc() -> Doc {
        Doc {
            id: "bind-1".to_owned(),
            number: "DOC-1".to_owned(),
            kind: "invoice".to_owned(),
            state: "open".to_owned(),
            due_date: "2026-01-01".to_owned(),
            currency: "THB".to_owned(),
            shared_files: 0,
            binding_version: 1,
            order_id: String::new(),
            fulfillments: Vec::new(),
            pending_refunds: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn actor_reservation() -> EvidenceReservation {
        EvidenceReservation {
            upload_intent_id: "intent-1".to_owned(),
            attachment_link_id: "link-1".to_owned(),
            upload_url: "http://127.0.0.1:4100/api/customer-portal/acme/attachments/uploads/intent-1/content"
                .to_owned(),
            expires_at: 100,
        }
    }

    #[test]
    fn actor_switch_mid_flight_discards_status_success() {
        let body = "{\"data\":{\"linkId\":\"link-1\",\"setId\":\"set-1\",\"sourceState\":\"ready\",\"linkState\":\"pending\",\"scan\":{\"attempts\":0,\"lastResult\":null},\"previewAvailable\":false,\"bindable\":false,\"expiresAt\":100,\"boundAt\":null,\"withdrawnAt\":null}}";
        let port = actor_port(false, 200, body, None);
        assert_eq!(
            futures_block(port.link_status("link-1"))
                .expect("same actor status")
                .link_state,
            "pending"
        );
        let port = actor_port(true, 200, body, None);
        let error =
            futures_block(port.link_status("link-1")).expect_err("swapped actor status");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("usr-old-7d2e"));
        assert!(!error.to_string().contains("usr-new-51ab"));
    }

    #[test]
    fn actor_switch_mid_flight_discards_transport_failure() {
        let port = actor_port(false, 200, "{}", Some("dial-reset-9911"));
        assert_eq!(
            futures_block(port.link_status("link-1")),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        let port = actor_port(true, 200, "{}", Some("dial-reset-9911"));
        let error = futures_block(port.link_status("link-1"))
            .expect_err("swapped actor transport failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
        assert!(!error.to_string().contains("usr-old-7d2e"));
        assert!(!error.to_string().contains("usr-new-51ab"));
    }

    #[test]
    fn actor_switch_mid_flight_discards_non_2xx_failure() {
        let port = actor_port(
            false,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        );
        assert_eq!(
            futures_block(port.link_status("link-1")),
            Err(CustomerError::Conflict("co1-secret-9911".to_owned()))
        );
        let port = actor_port(
            true,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        );
        let error =
            futures_block(port.link_status("link-1")).expect_err("swapped actor conflict");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("co1-secret-9911"));
    }

    #[test]
    fn actor_switch_mid_flight_discards_write_transport_failure() {
        let doc = actor_doc();
        let port = actor_port(false, 200, "{}", Some("dial-reset-9911"));
        assert_eq!(
            futures_block(port.create_set(&doc, "test-key-1")),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        let port = actor_port(true, 200, "{}", Some("dial-reset-9911"));
        let error = futures_block(port.create_set(&doc, "test-key-1"))
            .expect_err("swapped actor write failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
        assert!(!error.to_string().contains("usr-new-51ab"));
    }

    #[test]
    fn actor_switch_mid_flight_discards_upload_outcomes() {
        let reservation = actor_reservation();
        let body = "{\"data\":{\"uploadIntentId\":\"intent-1\",\"attachmentLinkId\":\"link-1\",\"sourceId\":\"source-1\",\"state\":\"pending\",\"status\":\"scan_pending\"}}";
        let port = actor_upload_port(false, 200, body, None);
        assert_eq!(
            futures_block(port.upload_file(&reservation, "application/pdf", b"bytes"))
                .expect("same actor upload")
                .source_id,
            "source-1"
        );
        let port = actor_upload_port(true, 200, body, None);
        assert_eq!(
            futures_block(port.upload_file(&reservation, "application/pdf", b"bytes")),
            Err(stale_org_error())
        );
        let port = actor_upload_port(false, 200, "{}", Some("dial-reset-9911"));
        assert_eq!(
            futures_block(port.upload_file(&reservation, "application/pdf", b"bytes")),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        let port = actor_upload_port(true, 200, "{}", Some("dial-reset-9911"));
        let error = futures_block(port.upload_file(&reservation, "application/pdf", b"bytes"))
            .expect_err("swapped actor upload failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
    }
}






