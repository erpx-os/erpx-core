use std::collections::BTreeSet;
use std::fmt;

use erpx_client::wire::{command_key as shared_command_key, error_message, escape, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde_json::{Map, Value};

use crate::port::{EngagementError, Fut};

pub const ASSET_PAGE_LIMIT: usize = 500;
pub const ASSET_JSON_LIMIT: usize = 65_536;
pub const ASSET_KINDS: [&str; 4] = ["form", "content", "domain", "provider"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetAction {
    Activate,
    Reject,
    Retire,
}

impl AssetAction {
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "activate" => Some(Self::Activate),
            "reject" => Some(Self::Reject),
            "retire" => Some(Self::Retire),
            _ => None,
        }
    }

    pub fn wire(self) -> &'static str {
        match self {
            Self::Activate => "activate",
            Self::Reject => "reject",
            Self::Retire => "retire",
        }
    }

    pub fn operation(self) -> &'static str {
        match self {
            Self::Activate => "marketing.asset.activate",
            Self::Reject => "marketing.asset.reject",
            Self::Retire => "marketing.asset.retire",
        }
    }

    pub fn requires_independent_review(self) -> bool {
        !matches!(self, Self::Retire)
    }

    pub fn expected_status(self) -> &'static str {
        match self {
            Self::Activate | Self::Reject => "draft",
            Self::Retire => "active",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::Activate => "active",
            Self::Reject => "rejected",
            Self::Retire => "retired",
        }
    }
}

impl fmt::Display for AssetAction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.wire())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CreateAsset {
    pub kind: String,
    pub name: String,
    pub configuration: Map<String, Value>,
    pub preview: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewAsset {
    pub action: AssetAction,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AssetRow {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub status: String,
    pub version: i64,
    pub configuration_valid: bool,
    pub consent_required: bool,
    pub references_valid: bool,
    pub files_readiness_required: bool,
    pub preview_json: String,
    pub created_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetReadiness {
    pub activatable: bool,
    pub blockers: Vec<String>,
    pub files_readiness_required: bool,
}

pub trait MarketingAssetPort: Send + Sync {
    fn scope_stamp(&self) -> String {
        String::new()
    }

    fn actor_id(&self) -> Option<String> {
        None
    }

    fn list_assets<'a>(&'a self) -> Fut<'a, Vec<AssetRow>>;

    fn create_asset<'a>(&'a self, input: &'a CreateAsset) -> Fut<'a, AssetReceipt>;

    fn review_asset<'a>(
        &'a self,
        asset_id: &'a str,
        input: &'a ReviewAsset,
    ) -> Fut<'a, AssetReceipt>;

    fn activate_asset<'a>(
        &'a self,
        asset_id: &'a str,
        expected_version: i64,
        reason: &'a str,
    ) -> Fut<'a, AssetReceipt> {
        Box::pin(async move {
            let actor = self.actor_id();
            if AssetAction::Activate.requires_independent_review()
                && !actor.as_deref().is_some_and(valid_id)
            {
                return Err(independent_review_required());
            }
            let input = build_review_asset(AssetAction::Activate, expected_version, reason)?;
            self.review_asset(asset_id, &input).await
        })
    }

    fn reject_asset<'a>(
        &'a self,
        asset_id: &'a str,
        expected_version: i64,
        reason: &'a str,
    ) -> Fut<'a, AssetReceipt> {
        Box::pin(async move {
            let actor = self.actor_id();
            if AssetAction::Reject.requires_independent_review()
                && !actor.as_deref().is_some_and(valid_id)
            {
                return Err(independent_review_required());
            }
            let input = build_review_asset(AssetAction::Reject, expected_version, reason)?;
            self.review_asset(asset_id, &input).await
        })
    }

    fn retire_asset<'a>(
        &'a self,
        asset_id: &'a str,
        expected_version: i64,
        reason: &'a str,
    ) -> Fut<'a, AssetReceipt> {
        Box::pin(async move {
            let input = build_review_asset(AssetAction::Retire, expected_version, reason)?;
            self.review_asset(asset_id, &input).await
        })
    }
}

fn bad() -> EngagementError {
    EngagementError::Unavailable("malformed marketing asset response".into())
}

fn invalid(message: &str) -> EngagementError {
    EngagementError::Invalid(message.into())
}

fn independent_review_required() -> EngagementError {
    EngagementError::Denied(
        "an independent reviewer who did not create this asset must record this decision".into(),
    )
}

fn secret_key(key: &str) -> bool {
    let lowered = key.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "api-key",
        "authorization",
        "credential",
        "privatekey",
        "private_key",
        "accesskey",
        "access_key",
        "session",
        "cookie",
    ]
    .iter()
    .any(|part| lowered.contains(part))
}

fn decoded_key(key: &str) -> String {
    let bytes = key.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(pair) = bytes.get(index + 1..index + 3)
            && pair.iter().all(u8::is_ascii_hexdigit)
            && let Ok(hex) = std::str::from_utf8(pair)
            && let Ok(value) = u8::from_str_radix(hex, 16)
        {
            decoded.push(value);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

fn credential_param(key: &str) -> bool {
    let lowered = decoded_key(key).to_ascii_lowercase();
    secret_key(&lowered)
        || matches!(
            lowered.as_str(),
            "auth" | "sig" | "signature" | "x-amz-signature" | "x-amz-credential" | "x-goog-signature"
        )
}

fn credential_url(text: &str) -> bool {
    fn unsafe_url(candidate: &str) -> bool {
        candidate.split("//").skip(1).any(|rest| {
            rest.split(|ch: char| matches!(ch, '/' | '?' | '#') || (ch.is_whitespace() && !ch.is_control()))
                .next()
                .is_some_and(|authority| {
                    authority.contains('@') || authority.contains("%40") || authority.chars().any(char::is_control)
                })
        }) || candidate.split(['?', '&', '#', ';'])
            .skip(1)
            .filter_map(|part| part.split_once('='))
            .any(|(key, _)| credential_param(key.trim()))
    }
    let mut candidate = text.replace('\\', "/");
    for _ in 0..=3 {
        if unsafe_url(&candidate) {
            return true;
        }
        if candidate.contains(['\t', '\r', '\n']) {
            let normalized = candidate.replace(['\t', '\r', '\n'], "");
            if unsafe_url(&normalized) {
                return true;
            }
            candidate = normalized;
        }
        if !candidate.contains('%') {
            return false;
        }
        let decoded = decoded_key(&candidate).replace('\\', "/");
        if decoded == candidate {
            return false;
        }
        candidate = decoded;
    }
    true
}

fn secret_keys_clean(value: &Value) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .all(|(key, item)| !secret_key(key) && !credential_url(key) && secret_keys_clean(item)),
        Value::Array(items) => items.iter().all(secret_keys_clean),
        Value::String(text) => !credential_url(text),
        _ => true,
    }
}

fn preview_map(text: &str) -> Option<Map<String, Value>> {
    let preview = json_object(text)?;
    secret_keys_clean(&Value::Object(preview.clone())).then_some(preview)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn independent_actor(actor: Option<&str>, creator: Option<&str>) -> bool {
    matches!(
        (actor, creator),
        (Some(actor), Some(creator)) if valid_id(actor) && valid_id(creator) && actor != creator
    )
}

fn trimmed_valid(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    let count = trimmed.chars().count();
    if (min..=max).contains(&count) && !value.contains('\0') {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn json_object(text: &str) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Some(map),
        _ => None,
    }
}

fn form_refs_valid(configuration: &Map<String, Value>) -> bool {
    for key in ["contentAssetId", "mediaPublicationId"] {
        if let Some(item) = configuration.get(key) {
            let Some(text) = item.as_str() else {
                return false;
            };
            if !(1..=180).contains(&text.chars().count()) {
                return false;
            }
        }
        if key == "contentAssetId"
            && let Some(number) = configuration.get("contentVersion")
        {
            let Some(version) = number.as_i64() else {
                return false;
            };
            if !(1..=9_007_199_254_740_991).contains(&version) {
                return false;
            }
        }
    }
    let has_content = configuration.contains_key("contentAssetId");
    let has_version = configuration.contains_key("contentVersion");
    if has_content != has_version {
        return false;
    }
    !(configuration.contains_key("mediaPublicationId") && !has_content)
}

fn form_requires_files_readiness(configuration: &Map<String, Value>) -> bool {
    ["contentAssetId", "mediaPublicationId"]
        .iter()
        .any(|key| configuration.get(*key).is_some_and(|value| !value.is_null()))
}

pub fn build_create_asset(
    kind: &str,
    name: &str,
    configuration: &Map<String, Value>,
    preview: &Map<String, Value>,
) -> Result<CreateAsset, EngagementError> {
    if !ASSET_KINDS.contains(&kind) {
        return Err(invalid("choose a supported asset kind"));
    }
    let name = trimmed_valid(name, 2, 160)
        .ok_or_else(|| invalid("asset name needs 2 to 160 characters"))?;
    for payload in [configuration, preview] {
        let serialized = serde_json::to_string(&Value::Object(payload.clone()))
            .map_err(|_| EngagementError::Unavailable("asset presentation could not be read".into()))?;
        if serialized.chars().count() > ASSET_JSON_LIMIT {
            return Err(invalid("asset presentation is too large"));
        }
    }
    if !secret_keys_clean(&Value::Object(configuration.clone())) {
        return Err(invalid(
            "asset configuration must not contain credential fields",
        ));
    }
    if !secret_keys_clean(&Value::Object(preview.clone())) {
        return Err(invalid("asset preview must not contain credential fields"));
    }
    if kind == "form" {
        if configuration.get("consentRequired").and_then(Value::as_bool) != Some(true) {
            return Err(invalid(
                "lead capture forms must require consent before they can be saved",
            ));
        }
        if !form_refs_valid(configuration) {
            return Err(invalid("review the form presentation references"));
        }
    }
    Ok(CreateAsset {
        kind: kind.to_owned(),
        name,
        configuration: configuration.clone(),
        preview: preview.clone(),
    })
}

pub fn build_review_asset(
    action: AssetAction,
    expected_version: i64,
    reason: &str,
) -> Result<ReviewAsset, EngagementError> {
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err(invalid("reload the asset before reviewing it"));
    }
    let reason = trimmed_valid(reason, 3, 3000)
        .ok_or_else(|| invalid("review reason needs 3 to 3000 characters"))?;
    Ok(ReviewAsset {
        action,
        expected_version,
        reason,
    })
}

pub fn create_asset_key(input: &CreateAsset) -> String {
    shared_command_key(
        "marketing-asset-create",
        &[
            &input.kind,
            &input.name,
            &serde_json::to_string(&Value::Object(input.configuration.clone())).unwrap_or_default(),
            &serde_json::to_string(&Value::Object(input.preview.clone())).unwrap_or_default(),
        ],
    )
}

pub fn review_asset_key(asset_id: &str, input: &ReviewAsset) -> String {
    shared_command_key(
        "marketing-asset-review",
        &[
            asset_id,
            input.action.wire(),
            &input.expected_version.to_string(),
            &input.reason,
        ],
    )
}

pub fn asset_preview_of(row: &AssetRow) -> Result<Map<String, Value>, EngagementError> {
    preview_map(&row.preview_json).ok_or_else(bad)
}

pub fn asset_preview_lines(row: &AssetRow) -> Vec<String> {
    let Ok(preview) = asset_preview_of(row) else {
        return vec!["Preview is unavailable for this asset.".to_owned()];
    };
    if preview.is_empty() {
        return vec!["No preview fields are saved for this asset.".to_owned()];
    }
    let mut keys: Vec<&String> = preview.keys().collect();
    keys.sort();
    keys.iter()
        .map(|key| {
            let value = &preview[*key];
            let rendered = match value {
                Value::String(text) => text.clone(),
                Value::Bool(flag) => flag.to_string(),
                Value::Number(number) => number.to_string(),
                Value::Null => "not set".to_owned(),
                Value::Array(_) => "list".to_owned(),
                Value::Object(_) => "details".to_owned(),
            };
            format!("{key}: {rendered}")
        })
        .collect()
}

pub fn asset_readiness(row: &AssetRow) -> AssetReadiness {
    let mut blockers = Vec::new();
    if row.status != "draft" {
        blockers.push("only a draft asset can be activated or rejected".into());
    }
    if row.version < 1 {
        blockers.push("reload the asset before reviewing it".into());
    }
    if !row.configuration_valid {
        blockers.push("review the saved asset configuration".into());
    }
    if preview_map(&row.preview_json).is_none() {
        blockers.push("review the saved asset preview".into());
    }
    let mut files_readiness_required = false;
    if row.kind == "form" {
        if !row.consent_required {
            blockers.push("lead capture forms must require consent before activation".into());
        }
        if !row.references_valid {
            blockers.push("review the form presentation references".into());
        }
        files_readiness_required = row.files_readiness_required;
        if files_readiness_required {
            blockers.push(
                "the server must confirm Files publication readiness before activation".into(),
            );
        }
    }
    AssetReadiness {
        activatable: blockers.is_empty(),
        blockers,
        files_readiness_required,
    }
}

pub fn asset_action_ready(
    row: &AssetRow,
    action: AssetAction,
    actor_id: Option<&str>,
) -> Result<(), EngagementError> {
    if row.status != action.expected_status() || row.version < 1 {
        return Err(EngagementError::Conflict(format!(
            "this asset is not ready to {}",
            action.wire()
        )));
    }
    if action.requires_independent_review()
        && !independent_actor(actor_id, row.created_by.as_deref())
    {
        return Err(independent_review_required());
    }
    if action == AssetAction::Activate && !asset_readiness(row).activatable {
        return Err(EngagementError::Conflict(
            "this asset is not ready to activate".into(),
        ));
    }
    Ok(())
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn int_of(row: &Value, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|key| {
        row.get(*key).and_then(Value::as_i64).or_else(|| {
            row.get(*key)
                .and_then(Value::as_str)
                .and_then(|value| value.trim().parse::<i64>().ok())
        })
    })
}

fn data_of(body: &str) -> Result<Value, EngagementError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| EngagementError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| EngagementError::Unavailable("missing data envelope".into()))
}

fn asset_row_of(row: &Value) -> Result<AssetRow, EngagementError> {
    let configuration_json = text_of(row, &["configuration_json", "configurationJson"]);
    let configuration = json_object(&configuration_json);
    if configuration.is_none()
        || configuration_json.chars().count() > ASSET_JSON_LIMIT
    {
        return Err(bad());
    }
    let configuration = configuration.expect("checked object");
    let created_by = text_of(row, &["created_by", "createdBy"]);
    let created_by = if created_by.is_empty() {
        None
    } else if valid_id(&created_by) {
        Some(created_by)
    } else {
        return Err(bad());
    };
    let raw_preview = text_of(row, &["preview_json", "previewJson"]);
    let preview_json = (raw_preview.chars().count() <= ASSET_JSON_LIMIT)
        .then(|| preview_map(&raw_preview))
        .flatten()
        .map(|preview| Value::Object(preview).to_string())
        .unwrap_or_default();
    let asset = AssetRow {
        id: text_of(row, &["id"]),
        kind: text_of(row, &["kind"]),
        name: text_of(row, &["name"]),
        status: text_of(row, &["status"]),
        version: int_of(row, &["version"]).unwrap_or(0),
        configuration_valid: true,
        consent_required: configuration
            .get("consentRequired")
            .and_then(Value::as_bool)
            == Some(true),
        references_valid: form_refs_valid(&configuration),
        files_readiness_required: form_requires_files_readiness(&configuration),
        preview_json,
        created_by,
    };
    if !valid_id(&asset.id)
        || !ASSET_KINDS.contains(&asset.kind.as_str())
        || asset.name.trim().chars().count() < 2
        || asset.name.trim().chars().count() > 160
        || !matches!(asset.status.as_str(), "draft" | "active" | "rejected" | "retired")
        || asset.version < 1
    {
        return Err(bad());
    }
    Ok(asset)
}

fn asset_values(body: &str) -> Result<Vec<Value>, EngagementError> {
    let data = data_of(body)?;
    let rows = data
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > ASSET_PAGE_LIMIT {
        return Err(bad());
    }
    Ok(rows.clone())
}

fn asset_rows(rows: &[Value]) -> Result<Vec<AssetRow>, EngagementError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for row in rows {
        let asset = asset_row_of(row)?;
        if !seen.insert(asset.id.clone()) {
            return Err(bad());
        }
        out.push(asset);
    }
    Ok(out)
}

pub fn assets_of(body: &str) -> Result<Vec<AssetRow>, EngagementError> {
    asset_rows(&asset_values(body)?)
}

fn assets_of_scoped(body: &str, company: Option<&str>) -> Result<Vec<AssetRow>, EngagementError> {
    let raw = asset_values(body)?;
    if let Some(company) = company
        && !company.is_empty()
        && raw
            .iter()
            .any(|row| text_of(row, &["company_id", "companyId"]) != company)
    {
        return Err(bad());
    }
    asset_rows(&raw)
}

fn receipt_of(data: &Value) -> Result<AssetReceipt, EngagementError> {
    let receipt = AssetReceipt {
        id: text_of(data, &["id"]),
        status: text_of(data, &["status"]),
        version: int_of(data, &["version"]).unwrap_or(0),
        name: match data.get("name") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => return Err(bad()),
        },
    };
    if !valid_id(&receipt.id) || receipt.version < 1 {
        return Err(bad());
    }
    Ok(receipt)
}

pub fn create_asset_receipt_of(
    body: &str,
    kind: &str,
    key: &str,
) -> Result<AssetReceipt, EngagementError> {
    let receipt = receipt_of(&data_of(body)?)?;
    if receipt.id != format!("marketing-{kind}-{key}")
        || receipt.status != "draft"
        || receipt.version != 1
    {
        return Err(bad());
    }
    Ok(receipt)
}

pub fn review_asset_receipt_of(
    body: &str,
    asset_id: &str,
    action: AssetAction,
    expected_version: i64,
) -> Result<AssetReceipt, EngagementError> {
    let receipt = receipt_of(&data_of(body)?)?;
    if receipt.id != asset_id
        || receipt.status != action.status()
        || receipt.version != expected_version + 1
    {
        return Err(bad());
    }
    Ok(receipt)
}

pub struct HttpMarketingAssetPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<erpx_client::Context>,
    actor: Option<String>,
    transport: T,
}

impl<T: Transport> HttpMarketingAssetPort<T> {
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
            actor: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: erpx_client::Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_actor(mut self, actor: impl Into<String>) -> Self {
        let actor = actor.into();
        if valid_id(&actor) {
            self.actor = Some(actor);
        }
        self
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/marketing{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        erpx_client::legal_wire::scoped_headers(&self.headers, self.context.as_ref(), None)
    }

    fn scoped_key(&self, namespace: &str, parts: &[&str]) -> String {
        let company = self.context.as_ref().map_or("", |context| context.company());
        let assignment = self.context.as_ref().map_or("", |context| context.assignment());
        let branch = self
            .context
            .as_ref()
            .and_then(|context| context.branch())
            .unwrap_or("");
        let department = self
            .context
            .as_ref()
            .and_then(|context| context.department())
            .unwrap_or("");
        let mut scoped: Vec<&str> = vec![&self.slug, company, assignment, branch, department];
        scoped.extend(parts.iter().copied());
        shared_command_key(namespace, &scoped)
    }

    fn reply_error(status: u16, body: &str) -> EngagementError {
        let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
        match status {
            401 => EngagementError::Unauthorized,
            403 => EngagementError::Denied(message),
            404 => EngagementError::NotFound,
            409 => EngagementError::Conflict(message),
            400 | 422 => EngagementError::Invalid(message),
            _ => EngagementError::Unavailable(message),
        }
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, EngagementError> {
        if self.slug.is_empty() {
            return Err(invalid("holding slug is required"));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(EngagementError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(reply)
        } else {
            Err(Self::reply_error(reply.status, &reply.body))
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, EngagementError> {
        if self.slug.is_empty() {
            return Err(invalid("holding slug is required"));
        }
        let mut headers = self.send_headers();
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(EngagementError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            Ok(reply)
        } else {
            Err(Self::reply_error(reply.status, &reply.body))
        }
    }
}

impl<T: Transport + Send + Sync> MarketingAssetPort for HttpMarketingAssetPort<T> {
    fn scope_stamp(&self) -> String {
        let mut parts: Vec<String> = vec![shared_command_key("marketing-asset-scope", &[&self.slug])];
        for (name, value) in &self.headers {
            let digest = shared_command_key("marketing-asset-header", &[name, value]);
            parts.push(shared_command_key(
                "marketing-asset-header-name",
                &[name, &digest],
            ));
        }
        parts.push(shared_command_key(
            "marketing-asset-actor",
            &[self.actor.as_deref().unwrap_or("")],
        ));
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        format!(
            "{}:{}",
            shared_command_key("marketing-asset-scope-all", &refs),
            erpx_client::ContextIdentity::stamp_of(&self.context)
        )
    }

    fn actor_id(&self) -> Option<String> {
        self.actor.clone()
    }

    fn list_assets<'a>(&'a self) -> Fut<'a, Vec<AssetRow>> {
        Box::pin(async move {
            let reply = self.get("/assets")?;
            let company = self
                .context
                .as_ref()
                .map(|context| context.company())
                .filter(|company| !company.is_empty());
            assets_of_scoped(&reply.body, company)
        })
    }

    fn create_asset<'a>(&'a self, input: &'a CreateAsset) -> Fut<'a, AssetReceipt> {
        Box::pin(async move {
            let built = build_create_asset(
                &input.kind,
                &input.name,
                &input.configuration,
                &input.preview,
            )?;
            let base_key = create_asset_key(&built);
            let key = self.scoped_key(
                "marketing-asset-create",
                &[&built.kind, &built.name, &base_key],
            );
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "entity": "asset",
                "action": "create",
                "kind": built.kind,
                "name": built.name,
                "configuration": Value::Object(built.configuration.clone()),
                "preview": Value::Object(built.preview.clone()),
            })
            .to_string();
            let reply = self.post("/assets", &body, &key)?;
            create_asset_receipt_of(&reply.body, &built.kind, &key)
        })
    }

    fn review_asset<'a>(
        &'a self,
        asset_id: &'a str,
        input: &'a ReviewAsset,
    ) -> Fut<'a, AssetReceipt> {
        Box::pin(async move {
            if !valid_id(asset_id) {
                return Err(invalid("review the asset request"));
            }
            let built = build_review_asset(input.action, input.expected_version, &input.reason)?;
            let actor = self.actor_id();
            if built.action.requires_independent_review()
                && !actor.as_deref().is_some_and(valid_id)
            {
                return Err(independent_review_required());
            }
            let base_key = review_asset_key(asset_id, &built);
            let key = self.scoped_key(
                "marketing-asset-review",
                &[asset_id, built.action.wire(), &base_key],
            );
            if !valid_command_key(&key) {
                return Err(EngagementError::Unavailable(
                    "a secure reference could not be created".into(),
                ));
            }
            let body = serde_json::json!({
                "entity": "asset",
                "id": asset_id,
                "action": built.action.wire(),
                "expectedVersion": built.expected_version,
                "reason": built.reason,
            })
            .to_string();
            let suffix = format!("/assets/{}/changes", escape(asset_id));
            let reply = self.post(&suffix, &body, &key)?;
            review_asset_receipt_of(&reply.body, asset_id, built.action, built.expected_version)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(preview_json: &str) -> AssetRow {
        AssetRow {
            id: "asset-1".to_owned(),
            kind: "content".to_owned(),
            name: "Spring page".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            configuration_valid: true,
            consent_required: true,
            references_valid: true,
            files_readiness_required: false,
            preview_json: preview_json.to_owned(),
            created_by: Some("creator-1".to_owned()),
        }
    }

    #[test]
    fn create_rejects_credential_fields_in_preview_without_echoing_the_value() {
        let preview: Map<String, Value> = serde_json::from_str(
            "{\"title\":\"Spring\",\"nested\":[{\"apiKey\":\"marker-value\"}]}",
        )
        .unwrap();
        let error = build_create_asset("content", "Spring page", &Map::new(), &preview)
            .unwrap_err()
            .to_string();
        assert!(error.contains("preview must not contain credential fields"));
        assert!(!error.contains("marker-value"));
        assert!(!error.contains("apiKey"));
    }

    #[test]
    fn create_accepts_preview_without_credential_fields() {
        let preview: Map<String, Value> =
            serde_json::from_str("{\"title\":\"Spring\"}").unwrap();
        assert!(build_create_asset("content", "Spring page", &Map::new(), &preview).is_ok());
    }

    #[test]
    fn create_rejects_credential_bearing_urls_in_preview_without_echoing_secrets() {
        for preview_text in [
            "{\"link\":\"https://user:marker-value@example.invalid/spring\"}",
            "{\"link\":\"https://example.invalid/spring?token=marker-value\"}",
            "{\"link\":\"https://example.invalid/spring?ref=home&api_key=marker-value\"}",
            "{\"link\":\"https://example.invalid/spring#access_token=marker-value\"}",
            "{\"link\":\"https://example.invalid/spring?to%6ben=marker-value\"}",
            "{\"links\":[\"https://example.invalid/spring?password=marker-value\"]}",
            "{\"nested\":{\"link\":\"//user:marker-value@example.invalid/spring\"}}",
            "{\"link\":\"see https://user:marker-value@example.invalid/spring now\"}",
            "{\"link\":\"?secret=marker-value\"}",
        ] {
            let preview: Map<String, Value> = serde_json::from_str(preview_text).unwrap();
            let error = build_create_asset("content", "Spring page", &Map::new(), &preview)
                .unwrap_err()
                .to_string();
            assert!(error.contains("preview must not contain credential fields"), "{preview_text}");
            assert!(!error.contains("marker-value"), "{preview_text}");
            assert!(!error.contains("example.invalid"), "{preview_text}");
        }
        for preview_text in [
            "{\"link\":\"https://example.invalid/spring?ref=home#top\"}",
            "{\"link\":\"https://example.invalid/users/user@example.invalid\"}",
            "{\"contact\":\"user@example.invalid\"}",
            "{\"link\":\"/spring?author=creator-1\"}",
        ] {
            let preview: Map<String, Value> = serde_json::from_str(preview_text).unwrap();
            assert!(
                build_create_asset("content", "Spring page", &Map::new(), &preview).is_ok(),
                "{preview_text}"
            );
        }
    }

    #[test]
    fn withheld_or_encoded_preview_cannot_be_displayed_or_activated() {
        for preview in [
            r#"{"url":"https://host.invalid/?to%6\tBen=marker"}"#,
            r#"{"url":"https://host.invalid/?to\tken=marker"}"#,
            r#"{"url":"https://host.invalid/?to%250D%250Aken=marker"}"#,
            r#"{"url":"https:/\n/user:marker@host.invalid"}"#,
            r#"{"url":"https://user:\tmarker@host.invalid"}"#,
            r#"{"url":"https://user:\nmarker@host.invalid"}"#,
            r#"{"url":"https://host%250D.invalid/page"}"#,
            r#"{"nested":["https%253A%252F%252Fuser%253Amarker%2540host.invalid"]}"#,
            "",
            r#"{"url":"see //user:marker%40host.invalid/page"}"#,
            r#"{"https%3A%2F%2Fuser%3Amarker%40host.invalid":"link"}"#,
            r#"{"link":"?%2561uth=marker"}"#,
        ] {
            let body = wrapped_body(&[asset_json("asset-1", preview)]);
            let rows = assets_of(&body).unwrap();
            assert!(rows[0].preview_json.is_empty());
            assert!(!asset_readiness(&rows[0]).activatable);
        }
        let duplicate = r#"{"nested":{"url":"?token=marker","url":"safe"}}"#;
        let body = wrapped_body(&[asset_json("asset-1", duplicate)]);
        let rows = assets_of(&body).unwrap();
        assert_eq!(rows[0].preview_json, r#"{"nested":{"url":"safe"}}"#);
        assert!(!rows[0].preview_json.contains("marker"));
        assert!(preview_map(r#"{"link":"/offer?%ไทย=50%"}"#).is_some());
    }

    #[test]
    fn saved_preview_with_credential_url_is_unavailable_and_not_activatable() {
        let dirty = row("{\"link\":\"https://user:marker-value@example.invalid/spring\"}");
        assert!(asset_preview_of(&dirty).is_err());
        let lines = asset_preview_lines(&dirty);
        assert_eq!(lines, vec!["Preview is unavailable for this asset.".to_owned()]);
        assert!(lines.iter().all(|line| !line.contains("marker-value")));
        assert!(lines.iter().all(|line| !line.contains("example.invalid")));
        assert!(!asset_readiness(&dirty).activatable);
        let clean = row("{\"link\":\"https://example.invalid/spring?ref=home\"}");
        assert!(asset_preview_of(&clean).is_ok());
        assert!(asset_readiness(&clean).activatable);
    }

    #[test]
    fn saved_preview_with_credential_url_is_sanitized_per_row() {
        let body = wrapped_body(&[
            asset_json(
                "dirty-1",
                "{\"link\":\"https://example.invalid/spring?auth=marker-value\"}",
            ),
            asset_json("clean-1", "{\"title\":\"Spring\"}"),
        ]);
        let rows = assets_of(&body).expect("dirty preview must not block other rows");
        assert!(rows[0].preview_json.is_empty());
        assert!(!rows[0].preview_json.contains("marker-value"));
        assert!(!asset_readiness(&rows[0]).activatable);
        assert_eq!(rows[1].preview_json, "{\"title\":\"Spring\"}");
        assert!(asset_readiness(&rows[1]).activatable);
    }

    #[test]
    fn saved_preview_with_credential_fields_is_unavailable_and_not_activatable() {
        let dirty = row("{\"title\":\"Spring\",\"password\":\"marker-value\"}");
        assert!(asset_preview_of(&dirty).is_err());
        let lines = asset_preview_lines(&dirty);
        assert_eq!(lines, vec!["Preview is unavailable for this asset.".to_owned()]);
        assert!(!asset_readiness(&dirty).activatable);
        assert!(
            asset_readiness(&dirty)
                .blockers
                .iter()
                .any(|blocker| blocker == "review the saved asset preview")
        );
        let clean = row("{\"title\":\"Spring\"}");
        assert!(asset_preview_of(&clean).is_ok());
        assert!(asset_readiness(&clean).activatable);
    }

    fn asset_json(id: &str, preview_json: &str) -> Value {
        serde_json::json!({
            "id": id,
            "company_id": "co-1",
            "kind": "content",
            "name": "Spring page",
            "status": "draft",
            "version": 1,
            "configuration_json": "{}",
            "preview_json": preview_json,
            "created_by": "creator-1",
        })
    }

    fn wrapped_body(rows: &[Value]) -> String {
        serde_json::json!({ "data": { "assets": rows } }).to_string()
    }

    #[test]
    fn wrapped_assets_object_reads_rows_and_scope_rejects_other_company() {
        let body = wrapped_body(&[asset_json("asset-1", "{\"title\":\"Spring\"}")]);
        let rows = assets_of(&body).expect("wrapped assets");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "asset-1");
        assert!(assets_of_scoped(&body, Some("co-1")).is_ok());
        assert!(assets_of_scoped(&body, Some("co-2")).is_err());
        assert!(assets_of_scoped(&body, None).is_ok());
    }

    #[test]
    fn bare_data_array_and_other_envelopes_are_rejected() {
        let row = asset_json("asset-1", "{}");
        assert!(assets_of(&serde_json::json!({ "data": [row.clone()] }).to_string()).is_err());
        assert!(assets_of(&serde_json::json!({ "data": {} }).to_string()).is_err());
        assert!(assets_of(&serde_json::json!({ "data": { "assets": {} } }).to_string()).is_err());
        assert!(assets_of(&serde_json::json!({ "data": { "items": [row] } }).to_string()).is_err());
        assert_eq!(
            assets_of(&serde_json::json!({ "data": { "assets": [] } }).to_string())
                .expect("empty wrapped assets")
                .len(),
            0
        );
    }

    #[test]
    fn dirty_preview_fails_closed_for_its_row_without_blocking_other_rows() {
        let body = wrapped_body(&[
            asset_json(
                "dirty-1",
                "{\"title\":\"Spring\",\"password\":\"marker-value\"}",
            ),
            asset_json("clean-1", "{\"title\":\"Spring\"}"),
        ]);
        let rows = assets_of(&body).expect("dirty preview must not block other rows");
        assert_eq!(rows.len(), 2);
        let dirty = &rows[0];
        assert!(dirty.preview_json.is_empty());
        assert!(!dirty.preview_json.contains("marker-value"));
        let lines = asset_preview_lines(dirty);
        assert_eq!(lines, vec!["Preview is unavailable for this asset.".to_owned()]);
        assert!(lines.iter().all(|line| !line.contains("marker-value")));
        assert!(lines.iter().all(|line| !line.contains("password")));
        assert!(!asset_readiness(dirty).activatable);
        let clean = &rows[1];
        assert_eq!(clean.preview_json, "{\"title\":\"Spring\"}");
        assert!(asset_readiness(clean).activatable);
        assert_eq!(
            asset_preview_lines(clean),
            vec!["title: Spring".to_owned()]
        );
    }

    #[test]
    fn malformed_and_oversized_previews_are_sanitized_per_row() {
        let oversized = format!("{{\"title\":\"{}\"}}", "x".repeat(ASSET_JSON_LIMIT));
        let body = wrapped_body(&[
            asset_json("bad-1", "not-json"),
            asset_json("bad-2", &oversized),
            asset_json("bad-3", "[1,2]"),
            asset_json("clean-1", "{\"title\":\"Spring\"}"),
        ]);
        let rows = assets_of(&body).expect("dirty previews must not block other rows");
        assert_eq!(rows.len(), 4);
        assert!(rows[..3].iter().all(|dirty| dirty.preview_json.is_empty()));
        assert!(rows[..3].iter().all(|dirty| !asset_readiness(dirty).activatable));
        assert_eq!(rows[3].preview_json, "{\"title\":\"Spring\"}");
        assert!(asset_readiness(&rows[3]).activatable);
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
        let waker = Waker::noop();
        let mut context = TaskContext::from_waker(waker);
        let mut future = Box::pin(future);
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("test future must be ready"),
        }
    }

    struct AssetListServer {
        body: String,
        gets: std::sync::Mutex<Vec<String>>,
    }

    impl Transport for AssetListServer {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.gets.lock().expect("gets lock").push(url.to_owned());
            Ok(TransportResponse {
                status: 200,
                body: self.body.clone(),
            })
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

    #[test]
    fn http_list_reads_assets_endpoint_and_scopes_to_context_company() {
        let context = erpx_client::Context::new(
            "co-1",
            "as-7",
            42,
            3,
            Some("main".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("context");
        let server = AssetListServer {
            body: wrapped_body(&[
                asset_json("clean-1", "{\"title\":\"Spring\"}"),
                asset_json("dirty-1", "{\"token\":\"marker-value\"}"),
            ]),
            gets: std::sync::Mutex::new(Vec::new()),
        };
        let port = HttpMarketingAssetPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            server,
        )
        .with_context(context.clone());
        let rows = run(port.list_assets()).expect("scoped wrapped assets");
        assert_eq!(rows.len(), 2);
        assert!(rows[1].preview_json.is_empty());
        assert!(!rows[1].preview_json.contains("marker-value"));
        let gets = port.transport.gets.lock().expect("gets lock").clone();
        assert_eq!(
            gets,
            vec![
                "http://127.0.0.1:3100/api/v1/holdings/acme/marketing/assets".to_owned()
            ]
        );
        let other = HttpMarketingAssetPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            AssetListServer {
                body: {
                    let mut row = asset_json("clean-1", "{\"title\":\"Spring\"}");
                    row["company_id"] = Value::String("co-2".to_owned());
                    wrapped_body(&[row])
                },
                gets: std::sync::Mutex::new(Vec::new()),
            },
        )
        .with_context(context);
        assert!(run(other.list_assets()).is_err());
    }

    #[test]
    fn action_ready_preserves_valid_independent_reviewer_and_rejects_self_review() {
        let clean = row("{\"title\":\"Spring\"}");
        assert!(asset_action_ready(&clean, AssetAction::Activate, Some("reviewer-1")).is_ok());
        assert!(asset_action_ready(&clean, AssetAction::Reject, Some("reviewer-1")).is_ok());
        assert!(asset_action_ready(&clean, AssetAction::Activate, Some("creator-1")).is_err());
        assert!(asset_action_ready(&clean, AssetAction::Reject, Some("creator-1")).is_err());
        let mut active = clean.clone();
        active.status = "active".to_owned();
        assert!(asset_action_ready(&active, AssetAction::Retire, None).is_ok());
        assert!(asset_action_ready(&active, AssetAction::Retire, Some("creator-1")).is_ok());
    }

    #[test]
    fn action_ready_rejects_padded_blank_missing_and_malformed_creator_or_actor() {
        let clean = row("{\"title\":\"Spring\"}");
        for actor in [
            None,
            Some(""),
            Some("   "),
            Some(" creator-1"),
            Some("creator-1 "),
            Some(" reviewer-1 "),
            Some("\treviewer-1"),
            Some("reviewer\n-1"),
        ] {
            assert!(
                asset_action_ready(&clean, AssetAction::Activate, actor).is_err(),
                "{actor:?}"
            );
            assert!(
                asset_action_ready(&clean, AssetAction::Reject, actor).is_err(),
                "{actor:?}"
            );
        }
        for creator in [
            None,
            Some(""),
            Some("   "),
            Some(" creator-1"),
            Some("creator-1 "),
            Some(" reviewer-1 "),
        ] {
            let mut dirty = clean.clone();
            dirty.created_by = creator.map(str::to_owned);
            assert!(
                asset_action_ready(&dirty, AssetAction::Activate, Some("reviewer-1")).is_err(),
                "{creator:?}"
            );
            assert!(
                asset_action_ready(&dirty, AssetAction::Activate, Some(" creator-1 ")).is_err(),
                "{creator:?}"
            );
        }
        let long = "r".repeat(201);
        assert!(asset_action_ready(&clean, AssetAction::Activate, Some(&long)).is_err());
    }

    #[test]
    fn parsed_creator_fails_closed_when_padded_or_blank_and_preserves_valid_id() {
        for creator in [" creator-1", "creator-1 ", "   ", "creator\t-1"] {
            let mut parsed = asset_json("asset-1", "{}");
            parsed["created_by"] = Value::String(creator.to_owned());
            assert!(assets_of(&wrapped_body(&[parsed])).is_err(), "{creator:?}");
        }
        let rows = assets_of(&wrapped_body(&[asset_json("asset-1", "{}")])).unwrap();
        assert_eq!(rows[0].created_by.as_deref(), Some("creator-1"));
        let mut missing = asset_json("asset-1", "{}");
        missing["created_by"] = Value::String(String::new());
        let rows = assets_of(&wrapped_body(&[missing])).unwrap();
        assert_eq!(rows[0].created_by, None);
    }

    #[test]
    fn http_actor_preserves_valid_id_and_rejects_padded_blank_actor() {
        let make = |actor: &str| {
            HttpMarketingAssetPort::new(
                "http://127.0.0.1:3100",
                "acme",
                Vec::new(),
                AssetListServer {
                    body: wrapped_body(&[]),
                    gets: std::sync::Mutex::new(Vec::new()),
                },
            )
            .with_actor(actor)
        };
        assert_eq!(make("reviewer-1").actor_id().as_deref(), Some("reviewer-1"));
        assert_eq!(make(" reviewer-1 ").actor_id(), None);
        assert_eq!(make("   ").actor_id(), None);
        assert_eq!(make("").actor_id(), None);
        let denied = run(make(" reviewer-1 ").activate_asset("asset-1", 1, "checked")).unwrap_err();
        assert!(matches!(denied, EngagementError::Denied(_)), "{denied:?}");
    }

    struct RevokedServer;

    impl Transport for RevokedServer {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: 403,
                body: "{\"error\":{\"message\":\"revoked\"}}".to_owned(),
            })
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

    #[test]
    fn scope_stamp_changes_with_actor() {
        let empty = || AssetListServer {
            body: wrapped_body(&[]),
            gets: std::sync::Mutex::new(Vec::new()),
        };
        let port = |actor: Option<&str>| {
            let http = HttpMarketingAssetPort::new(
                "http://127.0.0.1:3100",
                "acme",
                Vec::new(),
                empty(),
            );
            match actor {
                Some(actor) => http.with_actor(actor),
                None => http,
            }
        };
        let reviewer = port(Some("reviewer-1"));
        let other = port(Some("reviewer-2"));
        let revoked = port(None);
        assert_ne!(reviewer.scope_stamp(), other.scope_stamp());
        assert_ne!(reviewer.scope_stamp(), revoked.scope_stamp());
        assert_eq!(reviewer.scope_stamp(), port(Some("reviewer-1")).scope_stamp());
    }

    #[test]
    fn http_list_revoked_returns_denied() {
        let port = HttpMarketingAssetPort::new(
            "http://127.0.0.1:3100",
            "acme",
            Vec::new(),
            RevokedServer,
        );
        let error = run(port.list_assets()).unwrap_err();
        assert!(matches!(error, EngagementError::Denied(_)), "{error:?}");
        assert!(crate::engagement_cleared(&error));
    }
}
