//! Owner-local HTTP ingress for the native Account switcher routes.
//!
//! Mirrors the TypeScript adapter in
//! `modules/work-projection/server/src/adapters/account-switcher.ts`
//! (`switcherContextRequest:66`, `roleSelectionRequest:74`): same-origin Host
//! authorization, envelope, `Cache-Control: private, no-store`, origin /
//! content-type / size / schema gates and the provider + workspace CAS
//! ordering of `:66-108`. Transport facts and check ordering live here; the
//! Account session, launcher choices, role-choice reads, selections and the
//! product handoff are composition backend operations behind
//! [`AccountSwitcherBackend`] (no Rust ports exist yet for the identity
//! provider-switcher / product-workspace launchers), following the sibling
//! read pattern of `work_report_read_http` / `work_home_unread_http`.
//!
//! `accountContinueRequest` (`account-switcher.ts:110-139`) is shipped as
//! `GET /account/continue` (page route, not an `/api/v1` route): sanitized
//! `next`, optional holding-route rewrite, owner page access per matched
//! workspace, denied/422 fallback to the configured `apps` handoff, the
//! `resume=1` postMessage HTML with nonce CSP, else a 303 to the request
//! origin. Holding helpers, configured handoff and request origin are
//! backend ports with pure public-profile implementations in
//! `account_switcher_launcher_ports`; identity product page access stays
//! behind the existing fail-closed product-policy blocker in the Postgres
//! ports. This module registers the two API routes below plus the continue
//! page route.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Request, Response, Router, State, StatusCode, body,
    get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type AccountSwitcherFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherUser {
    pub id: String,
    pub name: String,
    pub email: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SwitcherWorkspaceKind {
    Work,
    Admin,
    Front,
}

impl SwitcherWorkspaceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Admin => "admin",
            Self::Front => "front",
        }
    }
}

/// One mapped launcher choice, as built by TS `workspaces()` (`:30-37`).
/// `holding`/`company`/`workspace`/`branch`/`scope` are the structured
/// launcher fields the TS `ProductLaunchChoice` carried; `purchase_purpose`
/// and `source_record` are product-only (`None`/`false` for admin).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherWorkspace {
    pub key: String,
    pub label: String,
    pub kind: SwitcherWorkspaceKind,
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub scope: crate::domain::account_switcher::HoldingWorkspaceScope,
    pub purchase_purpose: Option<String>,
    pub source_record: bool,
    pub management: bool,
    pub product_id: String,
    pub company_id: String,
    pub target: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SwitcherRoleVersion {
    Number(i64),
    Text(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherRole {
    pub id: String,
    pub label: String,
    pub version: SwitcherRoleVersion,
    pub selected: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherRoles {
    pub roles: Vec<SwitcherRole>,
    pub revision: i64,
}

/// Front daily-workspace scope parsed by TS `frontParts()` (`:38-42`).
/// `company_id` is the workspace Company the TS leg read from the matched
/// launcher choice (`workspace.companyId`); without it the Front role port
/// cannot resolve the Company inside the Holding unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontRoleScope {
    pub holding: String,
    pub app: String,
    pub location: String,
    pub company_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
    pub version: String,
}

/// Provider switcher seed read by `providerSwitcherStore(request).read()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderContext {
    pub account_key: String,
    pub context_key: String,
    pub selected_id: String,
    pub revision: i64,
    pub choices: Vec<ProviderChoice>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SwitcherPageAccess {
    pub target: Option<String>,
    pub choose_role: String,
}

/// Composition owns the Account session, launcher choices, identity role
/// reads/selections and the configured product handoff. Errors returned
/// here must carry the same codes the TS operations raise (for example
/// `INVALID_WORKSPACE` from target validation, or the provider store's
/// denied 403/404 in `inspect`).
pub trait AccountSwitcherBackend: Send + Sync {
    fn session_user<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, SwitcherUser>;
    fn workspaces<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, Vec<SwitcherWorkspace>>;
    fn front_role_state<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles>;
    /// Admin/product role choices; composition validates the workspace
    /// target (`adminWorkspaceTarget` / `productWorkspaceTarget`).
    fn work_role_choices<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
    ) -> AccountSwitcherFuture<'a, SwitcherRoles>;
    fn provider_read<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> AccountSwitcherFuture<'a, ProviderContext>;
    fn select_provider<'a>(
        &'a self,
        headers: &'a HeaderMap,
        assignment_id: &'a str,
        idempotency_key: &'a str,
    ) -> AccountSwitcherFuture<'a, ()>;
    fn select_front_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        scope: &'a FrontRoleScope,
        assignment_id: &'a str,
        version: i64,
        revision: i64,
    ) -> AccountSwitcherFuture<'a, ()>;
    fn select_admin_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()>;
    fn select_product_role<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        assignment_id: &'a str,
        revision: i64,
        version: i64,
    ) -> AccountSwitcherFuture<'a, ()>;
    /// `configuredProductHandoff(product_id, path)`; `None` renders `null`,
    /// exactly as the TS adapter serializes a null href.
    fn product_handoff(&self, product_id: &str, path: &str) -> Option<String>;
    fn product_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess>;
    fn admin_page_access<'a>(
        &'a self,
        headers: &'a HeaderMap,
        workspace: &'a SwitcherWorkspace,
        path: &'a str,
    ) -> AccountSwitcherFuture<'a, SwitcherPageAccess>;
    fn configured_product_handoff(&self, product_id: &str, path: &str) -> Option<String> {
        self.product_handoff(product_id, path)
    }
    fn request_product_origin(&self, _audience: &str, _headers: &HeaderMap) -> Option<String> {
        None
    }
    fn holding_host_for_host(&self, _host: &str) -> Option<String> {
        None
    }
    fn parse_holding_route(&self, _holding_slug: &str, _pathname: &str) -> Option<String> {
        None
    }
    fn holding_ui_url(&self, _value: &str, _company: Option<&str>) -> Option<String> {
        None
    }
    fn holding_front_ui_url(&self, _value: &str, _app: &str) -> Option<String> {
        None
    }
}

fn continue_workspace_matches(
    choice: &SwitcherWorkspace,
    audience: &str,
    company_id: Option<&str>,
    from: &str,
) -> bool {
    if choice.product_id != audience {
        return false;
    }
    if company_id.is_some_and(|company| choice.company_id != company) {
        return false;
    }
    match choice.kind {
        SwitcherWorkspaceKind::Front => {
            let base = choice.target.strip_suffix('/').unwrap_or(&choice.target);
            from == choice.target || from.starts_with(&format!("{base}/"))
        }
        SwitcherWorkspaceKind::Work | SwitcherWorkspaceKind::Admin => {
            let pathname = from.split(['?', '#']).next().unwrap_or_default();
            let base = match choice.target.rfind('/') {
                Some(index) => &choice.target[..index],
                None => &choice.target[..choice.target.len().saturating_sub(1)],
            };
            pathname.starts_with(&format!("{base}/"))
        }
    }
}

fn encode_location(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte <= b' ' || byte >= 0x7f {
            encoded.push_str(&format!("%{byte:02X}"));
        } else {
            encoded.push(byte as char);
        }
    }
    encoded
}

fn resolve_location(destination: &str, origin: &str) -> String {
    let encoded = encode_location(destination);
    if encoded.contains("://") {
        encoded
    } else if encoded.starts_with('/') {
        format!("{origin}{encoded}")
    } else {
        format!("{origin}/{encoded}")
    }
}

fn resume_nonce() -> String {
    use std::io::Read as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let mut bytes = [0u8; 18];
    #[cfg(unix)]
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        let _ = file.read_exact(&mut bytes);
    }
    if bytes == [0u8; 18] {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_nanos() as u64)
            .unwrap_or_default();
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut mixed = nanos
            ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ serial.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 30;
        mixed = mixed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 27;
        mixed = mixed.wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        bytes[..8].copy_from_slice(&mixed.to_be_bytes());
        bytes[8..16].copy_from_slice(&mixed.reverse_bits().to_be_bytes());
        bytes[16] = (mixed >> 8) as u8;
        bytes[17] = (mixed >> 40) as u8;
    }
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::with_capacity(24);
    for chunk in bytes.chunks(3) {
        let value = ((chunk[0] as u32) << 16) | ((chunk[1] as u32) << 8) | chunk[2] as u32;
        encoded.push(ALPHABET[(value >> 18) as usize & 63] as char);
        encoded.push(ALPHABET[(value >> 12) as usize & 63] as char);
        encoded.push(ALPHABET[(value >> 6) as usize & 63] as char);
        encoded.push(ALPHABET[value as usize & 63] as char);
    }
    encoded
}

pub struct AccountSwitcherTarget {
    /// Exact Host header value this target answers for.
    pub host: String,
    /// Authorized audience for the Host (`apps`, `admin` or a product id),
    /// as resolved by TS `authorizedHost()` (`:61-65`).
    pub audience: String,
    /// Exact browser origin for this audience on this Host.
    pub origin: String,
    pub backend: Arc<dyn AccountSwitcherBackend>,
}

pub struct AccountSwitcherHttpState {
    targets: BTreeMap<String, AccountSwitcherTarget>,
}

pub const MAX_ROLE_SELECTION_BYTES: usize = 8192;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn validation() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Select a current assigned role.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Select a role in this application.",
    )
}

fn json_required() -> BusinessError {
    BusinessError::invalid("JSON_REQUIRED", "Submit the displayed role choice.")
}

fn too_large() -> BusinessError {
    BusinessError::invalid("REQUEST_TOO_LARGE", "This request is too large.")
}

fn denied(error: &BusinessError) -> bool {
    // TS `denied()`: ApiError with status 403 or 404 (`:25`).
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// First header value, like TS `Headers.get` (composition Hosts are exact).
/// An undecodable value reads as absent: TS compares the garbled string,
/// which never equals a registered Host/origin, never starts with
/// `application/json` and never matches the idempotency-key shape.
fn header_first<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    Ok(headers.get(name).and_then(|value| value.to_str().ok()))
}

fn valid_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http") || authority.is_empty() || authority.chars().count() > 255 {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.chars().count() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
    {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.chars().count() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        }
    }
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.code {
        "REQUEST_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        "JSON_REQUIRED" => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        },
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

fn user_json(user: &SwitcherUser) -> Value {
    json!({"id": user.id, "name": user.name, "email": user.email})
}

/// TS `HoldingWorkspaceScope` wire shape (`work-projection-ui/lib/workspace`).
fn scope_json(scope: &crate::domain::account_switcher::HoldingWorkspaceScope) -> Value {
    use crate::domain::account_switcher::HoldingWorkspaceScope;
    match scope {
        HoldingWorkspaceScope::Holding { holding_slug } => {
            json!({"kind": "holding", "holdingSlug": holding_slug})
        }
        HoldingWorkspaceScope::Branch {
            holding_slug,
            branch_slug,
        } => json!({"kind": "branch", "holdingSlug": holding_slug, "branchSlug": branch_slug}),
        HoldingWorkspaceScope::Department {
            holding_slug,
            branch_slug,
            department_slug,
        } => {
            let mut value = json!({
                "kind": "department",
                "holdingSlug": holding_slug,
                "departmentSlug": department_slug,
            });
            if let Some(branch_slug) = branch_slug {
                value["branchSlug"] = json!(branch_slug);
            }
            value
        }
    }
}

fn workspace_json(workspace: &SwitcherWorkspace) -> Value {
    json!({
        "key": workspace.key,
        "label": workspace.label,
        "kind": workspace.kind.as_str(),
        "holding": workspace.holding,
        "company": workspace.company,
        "workspace": workspace.workspace,
        "branch": workspace.branch,
        "scope": scope_json(&workspace.scope),
        "purchasePurpose": workspace.purchase_purpose,
        "sourceRecord": workspace.source_record,
        "management": workspace.management,
        "productId": workspace.product_id,
        "companyId": workspace.company_id,
        "target": workspace.target,
    })
}

fn role_json(role: &SwitcherRole) -> Value {
    let version = match &role.version {
        SwitcherRoleVersion::Number(number) => json!(number),
        SwitcherRoleVersion::Text(text) => json!(text),
    };
    json!({"id": role.id, "label": role.label, "version": version, "selected": role.selected})
}

fn provider_json(provider: &ProviderContext) -> Value {
    json!({
        "accountKey": provider.account_key,
        "contextKey": provider.context_key,
        "selectedId": provider.selected_id,
        "revision": provider.revision,
        "choices": provider
            .choices
            .iter()
            .map(|choice| json!({"id": choice.id, "label": choice.label, "version": choice.version}))
            .collect::<Vec<_>>(),
    })
}

/// Percent-decodes one query/path component (`+` is a space only in
/// queries; TS path decoding uses `decodeURIComponent`, which keeps `+`).
fn percent_decode(input: &str, plus_as_space: bool) -> String {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' if plus_as_space => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| (byte as char).to_digit(16);
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        decoded.push((high * 16 + low) as u8);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

/// First value wins, like `URLSearchParams.get`.
pub fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name, true) == key {
            return Some(percent_decode(value, true));
        }
    }
    None
}

/// TS `frontParts()` (`:38-42`): daily workspace target path segments.
pub fn front_parts(workspace: &SwitcherWorkspace) -> Result<FrontRoleScope, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "INVALID_FRONT_WORKSPACE",
            "Select an authorized daily workspace.",
        )
    };
    if !matches!(workspace.product_id.as_str(), "pos" | "pms") {
        return Err(invalid());
    }
    let pathname = workspace
        .target
        .split(['?', '#'])
        .next()
        .unwrap_or_default();
    let parts: Vec<String> = pathname
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| percent_decode(part, false))
        .collect();
    if parts.len() < 3 {
        return Err(invalid());
    }
    Ok(FrontRoleScope {
        holding: parts[0].clone(),
        app: workspace.product_id.clone(),
        location: parts[2..].join("/"),
        company_id: workspace.company_id.clone(),
    })
}

fn json_int(value: &Value) -> Option<i64> {
    if let Some(int) = value.as_i64()
        && (value.is_i64() || value.is_u64()) {
            return Some(int);
        }
    let float = value.as_f64()?;
    if float.fract() == 0.0 && float.abs() < 9_223_372_036_854_775_808.0 {
        Some(float as i64)
    } else {
        None
    }
}

fn bounded_text(value: &Value, min: usize, max: usize) -> Result<String, BusinessError> {
    let text = value.as_str().ok_or_else(validation)?;
    // Zod string bounds count UTF-16 code units (`account-switcher.ts:23`).
    let length = text.encode_utf16().count();
    if !(min..=max).contains(&length) {
        return Err(validation());
    }
    Ok(text.to_owned())
}

/// Validated role-selection body (TS `inputSchema`, `:24`, strict object).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoleSelectionInput {
    pub workspace_key: String,
    pub assignment_id: String,
    pub revision: i64,
    pub version: SwitcherRoleVersion,
    pub account_key: String,
}

pub fn parse_role_selection(value: &Value) -> Result<RoleSelectionInput, BusinessError> {
    let object = value.as_object().ok_or_else(validation)?;
    if object.len() != 5 {
        return Err(validation());
    }
    let field = |key: &str| object.get(key).ok_or_else(validation);
    let version_value = field("version")?;
    let version = if let Some(number) = json_int(version_value) {
        if number <= 0 {
            return Err(validation());
        }
        SwitcherRoleVersion::Number(number)
    } else if let Some(text) = version_value.as_str() {
        if text.chars().count() != 64
            || !text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(validation());
        }
        SwitcherRoleVersion::Text(text.to_owned())
    } else {
        return Err(validation());
    };
    let revision = json_int(field("revision")?)
        .filter(|value| *value >= 0)
        .ok_or_else(validation)?;
    Ok(RoleSelectionInput {
        workspace_key: bounded_text(field("workspaceKey")?, 1, 4096)?,
        assignment_id: bounded_text(field("assignmentId")?, 1, 128)?,
        revision,
        version,
        account_key: bounded_text(field("accountKey")?, 1, 128)?,
    })
}

fn valid_idempotency_key(key: &str) -> bool {
    (8..=128).contains(&key.chars().count())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':' | b'-'))
}

impl AccountSwitcherHttpState {
    pub fn new(targets: Vec<AccountSwitcherTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.host.chars().count() > 253
                || target.host.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
                || target.host.contains('/')
                || target.audience.is_empty()
                || target.audience.chars().count() > 64
                || !target.audience.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured.insert(target.host.clone(), target).is_some()
            {
                return Err(BusinessError::invalid(
                    "ACCOUNT_SWITCHER_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Host targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> Result<&'a AccountSwitcherTarget, BusinessError> {
        let host = header_first(headers, "host")?.ok_or_else(not_found)?;
        self.targets.get(host).ok_or_else(not_found)
    }

    async fn roles_for(
        backend: &dyn AccountSwitcherBackend,
        headers: &HeaderMap,
        workspace: &SwitcherWorkspace,
    ) -> Result<SwitcherRoles, BusinessError> {
        match workspace.kind {
            SwitcherWorkspaceKind::Front => {
                let scope = front_parts(workspace)?;
                backend.front_role_state(headers, &scope).await
            }
            SwitcherWorkspaceKind::Admin | SwitcherWorkspaceKind::Work => {
                backend.work_role_choices(headers, workspace).await
            }
        }
    }

    /// `GET /api/v1/account/switcher-context` (`switcherContextRequest`).
    pub async fn context(&self, headers: &HeaderMap, query: Option<&str>) -> Response {
        match self.context_inner(headers, query.unwrap_or_default()).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn context_inner(
        &self,
        headers: &HeaderMap,
        query: &str,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers)?;
        let backend = target.backend.as_ref();
        if query_param(query, "check").as_deref() == Some("1") {
            let user = backend.session_user(headers).await?;
            return Ok(json_response(
                StatusCode::OK,
                json!({"data": {"user": user_json(&user)}}),
            ));
        }
        let user = backend.session_user(headers).await?;
        let choices = backend.workspaces(headers).await?;
        let workspace_key = query_param(query, "workspace");
        let workspace = workspace_key
            .as_ref()
            .and_then(|key| choices.iter().find(|choice| choice.key == *key));
        let (roles, revision) = match workspace {
            Some(found) => {
                let state = Self::roles_for(backend, headers, found).await?;
                (state.roles, state.revision)
            }
            None => (Vec::new(), 0),
        };
        let provider = match backend.provider_read(headers).await {
            Ok(provider) => Some(provider),
            Err(error) if denied(&error) => None,
            Err(error) => return Err(error),
        };
        Ok(json_response(
            StatusCode::OK,
            json!({"data": {
                "user": user_json(&user),
                "workspaces": choices.iter().map(workspace_json).collect::<Vec<_>>(),
                "workspace": workspace.map(workspace_json),
                "roles": roles.iter().map(role_json).collect::<Vec<_>>(),
                "revision": revision,
                "provider": provider.as_ref().map(provider_json),
            }}),
        ))
    }

    /// `POST /api/v1/account/role-selection` (`roleSelectionRequest`).
    ///
    /// `body` is `None` when the transport body exceeded
    /// [`MAX_ROLE_SELECTION_BYTES`]; the 413 still follows the origin and
    /// content-type checks exactly as in TS `:77-79`.
    pub async fn select_role(&self, headers: &HeaderMap, body: Option<&[u8]>) -> Response {
        match self.select_role_inner(headers, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn select_role_inner(
        &self,
        headers: &HeaderMap,
        body: Option<&[u8]>,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers)?;
        let backend = target.backend.as_ref();
        if header_first(headers, "origin")? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let content_type = header_first(headers, "content-type")?;
        if !content_type.is_some_and(|value| value.starts_with("application/json")) {
            return Err(json_required());
        }
        let body = body
            .filter(|bytes| bytes.len() <= MAX_ROLE_SELECTION_BYTES)
            .ok_or_else(too_large)?;
        let raw: Value = serde_json::from_slice(body).map_err(|_| validation())?;
        let input = parse_role_selection(&raw)?;
        let user = backend.session_user(headers).await?;
        if input.account_key != user.id {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ACCOUNT_CHANGED",
                "Your account changed. Review the current roles.",
            ));
        }
        if input.workspace_key == "provider" {
            let before = backend.provider_read(headers).await?;
            let cas_ok = before.revision == input.revision
                && before.choices.iter().any(|choice| {
                    choice.id == input.assignment_id
                        && matches!(&input.version, SwitcherRoleVersion::Text(version) if choice.version == *version)
                });
            if !cas_ok {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "PROVIDER_CONTEXT_CHANGED",
                    "Review the current Platform roles.",
                ));
            }
            let key = header_first(headers, "idempotency-key")?;
            if !key.is_some_and(valid_idempotency_key) {
                return Err(BusinessError::invalid(
                    "IDEMPOTENCY_KEY_REQUIRED",
                    "Use a captured role request key.",
                ));
            }
            backend
                .select_provider(headers, &input.assignment_id, key.unwrap())
                .await?;
            let href = if target.audience == "admin" {
                Some("/provider".to_owned())
            } else {
                backend.product_handoff("admin", "/provider")
            };
            return Ok(json_response(
                StatusCode::OK,
                json!({"data": {"href": href}}),
            ));
        }
        let choices = backend.workspaces(headers).await?;
        let version = match input.version {
            SwitcherRoleVersion::Number(number) => Some(number),
            SwitcherRoleVersion::Text(_) => None,
        };
        let workspace = choices
            .iter()
            .find(|choice| choice.key == input.workspace_key)
            .filter(|_| version.is_some());
        let Some(workspace) = workspace else {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your workspace access changed. Review the current choices.",
            ));
        };
        let version = version.unwrap();
        match workspace.kind {
            SwitcherWorkspaceKind::Front => {
                let scope = front_parts(workspace)?;
                let state = backend.front_role_state(headers, &scope).await?;
                let option = state.roles.iter().find(|option| {
                    option.id == input.assignment_id
                        && option.version == SwitcherRoleVersion::Number(version)
                });
                if option.is_none() {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "WORK_CONTEXT_CHANGED",
                        "Review the current daily roles.",
                    ));
                }
                backend
                    .select_front_role(
                        headers,
                        &scope,
                        &input.assignment_id,
                        version,
                        input.revision,
                    )
                    .await?;
            }
            SwitcherWorkspaceKind::Admin => {
                backend
                    .select_admin_role(
                        headers,
                        workspace,
                        &input.assignment_id,
                        input.revision,
                        version,
                    )
                    .await?;
            }
            SwitcherWorkspaceKind::Work => {
                backend
                    .select_product_role(
                        headers,
                        workspace,
                        &input.assignment_id,
                        input.revision,
                        version,
                    )
                    .await?;
            }
        }
        let href = if target.audience == workspace.product_id {
            Some(workspace.target.clone())
        } else {
            backend.product_handoff(&workspace.product_id, &workspace.target)
        };
        Ok(json_response(
            StatusCode::OK,
            json!({"data": {"href": href}}),
        ))
    }

    pub async fn account_continue(&self, headers: &HeaderMap, query: Option<&str>) -> Response {
        match self
            .account_continue_inner(headers, query.unwrap_or_default())
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn account_continue_inner(
        &self,
        headers: &HeaderMap,
        query: &str,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers)?;
        let backend = target.backend.as_ref();
        let host = header_first(headers, "host")?.ok_or_else(not_found)?;
        let mut from = crate::domain::account_switcher::safe_product_return_path(
            query_param(query, "next").as_deref(),
        );
        let holding_slug = backend.holding_host_for_host(host);
        if let Some(slug) = &holding_slug {
            let pathname = from.split(['?', '#']).next().unwrap_or_default();
            if let Some(internal) = backend.parse_holding_route(slug, pathname) {
                from = internal;
            }
        }
        let user = backend.session_user(headers).await?;
        let apps_handoff = backend.configured_product_handoff("apps", "/");
        let mut destination: Option<String> = apps_handoff.clone();
        let decision = async {
            if target.audience == "apps" || from == "/" {
                destination = Some("/".into());
            } else if target.audience == "admin"
                && (from == "/provider" || from.starts_with("/provider/"))
            {
                backend.provider_read(headers).await?;
                destination = Some(from.clone());
            } else {
                let choices = backend.workspaces(headers).await?;
                let company_id = query_param(query, "companyId");
                let workspace = choices.iter().find(|choice| {
                    continue_workspace_matches(
                        choice,
                        &target.audience,
                        company_id.as_deref(),
                        &from,
                    )
                });
                match workspace {
                    Some(found) if found.kind == SwitcherWorkspaceKind::Front => {
                        destination = Some(from.clone());
                    }
                    Some(found) if found.kind == SwitcherWorkspaceKind::Admin => {
                        let access = backend.admin_page_access(headers, found, &from).await?;
                        destination = Some(access.target.unwrap_or(access.choose_role));
                    }
                    Some(found) => {
                        let access =
                            backend.product_page_access(headers, found, &from).await?;
                        destination = Some(access.target.unwrap_or(access.choose_role));
                    }
                    None => {}
                }
            }
            Ok::<(), BusinessError>(())
        }
        .await;
        if let Err(error) = decision {
            if !denied(&error) && error.kind != FailureKind::InvalidInput {
                return Err(error);
            }
        }
        let own_origin = backend
            .request_product_origin(&target.audience, headers)
            .unwrap_or_else(|| target.origin.clone());
        if query_param(query, "resume").as_deref() == Some("1") {
            let nonce = resume_nonce();
            let ok = query_param(query, "account").as_deref() == Some(user.id.as_str())
                && destination.as_ref() != apps_handoff.as_ref();
            let payload = serde_json::to_string(
                &json!({"type": "erpx:account-resumed", "ok": ok, "userId": user.id}),
            )
            .unwrap_or_default()
            .replace('<', "\\u003c");
            let origin_json = serde_json::to_string(&own_origin).unwrap_or_default();
            let html = format!(
                "<!doctype html><meta charset=\"utf-8\"><script nonce=\"{nonce}\">parent.postMessage({payload},{origin_json})</script>"
            );
            let mut response = (StatusCode::OK, html).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_str(&format!(
                    "default-src 'none'; script-src 'nonce-{nonce}'; frame-ancestors {own_origin}"
                ))
                .unwrap_or_else(|_| HeaderValue::from_static("default-src 'none'")),
            );
            return Ok(secured(response));
        }
        let mut resolved = destination.unwrap_or_else(|| "/".into());
        if holding_slug.is_some() {
            let company_id = query_param(query, "companyId");
            let mapped = backend.holding_ui_url(&resolved, company_id.as_deref()).or_else(|| {
                matches!(target.audience.as_str(), "pos" | "pms")
                    .then(|| backend.holding_front_ui_url(&resolved, &target.audience))
                    .flatten()
            });
            if let Some(mapped) = mapped {
                resolved = mapped;
            }
        }
        let location = resolve_location(&resolved, &own_origin);
        let mut response = (StatusCode::SEE_OTHER, ()).into_response();
        response.headers_mut().insert(
            header::LOCATION,
            HeaderValue::from_str(&location)
                .unwrap_or_else(|_| HeaderValue::from_bytes(location.as_bytes()).unwrap()),
        );
        Ok(secured(response))
    }
}

async fn context_handler(
    State(state): State<Arc<AccountSwitcherHttpState>>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    state.context(&parts.headers, parts.uri.query()).await
}

async fn select_role_handler(
    State(state): State<Arc<AccountSwitcherHttpState>>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = body::to_bytes(body, MAX_ROLE_SELECTION_BYTES).await.ok();
    match bytes {
        Some(bytes) => state.select_role(&parts.headers, Some(&bytes)).await,
        None => state.select_role(&parts.headers, None).await,
    }
}

async fn continue_handler(
    State(state): State<Arc<AccountSwitcherHttpState>>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    state.account_continue(&parts.headers, parts.uri.query()).await
}

pub fn account_switcher_router(
    targets: Vec<AccountSwitcherTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(AccountSwitcherHttpState::new(targets)?);
    Ok(Router::new()
        .route("/api/v1/account/switcher-context", get(context_handler))
        .route("/api/v1/account/role-selection", post(select_role_handler))
        .route("/account/continue", get(continue_handler))
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace(product_id: &str, kind: SwitcherWorkspaceKind, target: &str) -> SwitcherWorkspace {
        SwitcherWorkspace {
            key: format!("https://example.test{target}"),
            label: "Holding · Company".into(),
            kind,
            holding: "Holding".into(),
            company: "Company".into(),
            workspace: "Company".into(),
            branch: None,
            scope: crate::domain::account_switcher::HoldingWorkspaceScope::Holding {
                holding_slug: "acme".into(),
            },
            purchase_purpose: Some("new-work".into()),
            source_record: false,
            management: false,
            product_id: product_id.into(),
            company_id: "company-1".into(),
            target: target.into(),
        }
    }

    #[test]
    fn parses_query_first_value_and_decodes() {
        assert_eq!(
            query_param("check=1&check=0", "check").as_deref(),
            Some("1")
        );
        assert_eq!(
            query_param(
                "workspace=https%3A%2F%2Fx.test%2Flaunch%3Fa%3D1",
                "workspace"
            )
            .as_deref(),
            Some("https://x.test/launch?a=1")
        );
        assert_eq!(query_param("other=1", "check"), None);
    }

    #[test]
    fn parses_front_parts_from_daily_target() {
        let front = workspace(
            "pos",
            SwitcherWorkspaceKind::Front,
            "/holdings/acme/pos/main/page?x=1",
        );
        let scope = front_parts(&front).unwrap();
        assert_eq!(scope.holding, "holdings");
        assert_eq!(scope.app, "pos");
        assert_eq!(scope.location, "pos/main/page");
        let short = workspace("pms", SwitcherWorkspaceKind::Front, "/holdings/acme");
        assert_eq!(
            front_parts(&short).unwrap_err().code,
            "INVALID_FRONT_WORKSPACE"
        );
        let work = workspace(
            "sales",
            SwitcherWorkspaceKind::Work,
            "/holdings/acme/sales/store/page",
        );
        assert_eq!(
            front_parts(&work).unwrap_err().code,
            "INVALID_FRONT_WORKSPACE"
        );
    }

    #[test]
    fn validates_role_selection_schema_strictly() {
        let valid = json!({
            "workspaceKey": "provider", "assignmentId": "a1", "revision": 3,
            "version": "a".repeat(64), "accountKey": "user-1"
        });
        let parsed = parse_role_selection(&valid).unwrap();
        assert_eq!(parsed.revision, 3);
        assert_eq!(parsed.version, SwitcherRoleVersion::Text("a".repeat(64)));

        let mut extra = valid.clone();
        extra
            .as_object_mut()
            .unwrap()
            .insert("extra".into(), json!(1));
        assert_eq!(
            parse_role_selection(&extra).unwrap_err().code,
            "VALIDATION_FAILED"
        );

        let mut negative = valid.clone();
        negative["revision"] = json!(-1);
        assert!(parse_role_selection(&negative).is_err());

        let mut bad_version = valid.clone();
        bad_version["version"] = json!(0);
        assert!(parse_role_selection(&bad_version).is_err());

        let mut numeric = valid.clone();
        numeric["version"] = json!(7);
        assert_eq!(
            parse_role_selection(&numeric).unwrap().version,
            SwitcherRoleVersion::Number(7)
        );
    }

    #[test]
    fn validates_idempotency_key_shape() {
        assert!(valid_idempotency_key("role-key-123"));
        assert!(valid_idempotency_key("a:b.c_d-e"));
        assert!(!valid_idempotency_key("short"));
        assert!(!valid_idempotency_key("has space in key"));
        assert!(!valid_idempotency_key(&"x".repeat(129)));
    }

    const PIN_HOST: &str = "sales.erpxbrowser.test:3102";
    const PIN_ORIGIN: &str = "http://127.0.0.1:3102";
    const PIN_ADMIN_HOST: &str = "admin.erpxbrowser.test:3102";
    const PIN_ADMIN_ORIGIN: &str = "http://127.0.0.1:3103";

    fn pin_work_workspace() -> SwitcherWorkspace {
        SwitcherWorkspace {
            key: "https://sales.example.test/launch?app=sales".into(),
            label: "Acme · Acme Co · Sales".into(),
            kind: SwitcherWorkspaceKind::Work,
            holding: "Acme".into(),
            company: "Acme Co".into(),
            workspace: "Acme Co".into(),
            branch: None,
            scope: crate::domain::account_switcher::HoldingWorkspaceScope::Holding {
                holding_slug: "acme".into(),
            },
            purchase_purpose: Some("new-work".into()),
            source_record: false,
            management: false,
            product_id: "sales".into(),
            company_id: "company-1".into(),
            target: "/holdings/acme/sales/orders".into(),
        }
    }

    fn pin_front_workspace() -> SwitcherWorkspace {
        SwitcherWorkspace {
            key: "https://pos.example.test/launch?app=pos".into(),
            label: "Acme · Acme Co · POS".into(),
            kind: SwitcherWorkspaceKind::Front,
            holding: "Acme".into(),
            company: "Acme Co".into(),
            workspace: "Acme Co".into(),
            branch: None,
            scope: crate::domain::account_switcher::HoldingWorkspaceScope::Department {
                holding_slug: "acme".into(),
                branch_slug: Some("pos".into()),
                department_slug: "counter-1".into(),
            },
            purchase_purpose: Some("history".into()),
            source_record: true,
            management: false,
            product_id: "pos".into(),
            company_id: "company-1".into(),
            target: "/acme/pos/counter-1/orders".into(),
        }
    }

    struct PinFake {
        provider_denied: bool,
        handoff_none: bool,
    }

    impl AccountSwitcherBackend for PinFake {
        fn session_user<'a>(&'a self, _: &'a HeaderMap) -> AccountSwitcherFuture<'a, SwitcherUser> {
            Box::pin(async move {
                Ok(SwitcherUser {
                    id: "user-1".into(),
                    name: "Ada".into(),
                    email: "ada@example.test".into(),
                })
            })
        }
        fn workspaces<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, Vec<SwitcherWorkspace>> {
            Box::pin(async move { Ok(vec![pin_work_workspace(), pin_front_workspace()]) })
        }
        fn front_role_state<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a FrontRoleScope,
        ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
            Box::pin(async move {
                Ok(SwitcherRoles {
                    roles: vec![SwitcherRole {
                        id: "assignment-front".into(),
                        label: "Cashier".into(),
                        version: SwitcherRoleVersion::Number(4),
                        selected: false,
                    }],
                    revision: 2,
                })
            })
        }
        fn work_role_choices<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
        ) -> AccountSwitcherFuture<'a, SwitcherRoles> {
            Box::pin(async move {
                Ok(SwitcherRoles {
                    roles: vec![SwitcherRole {
                        id: "assignment-work".into(),
                        label: "Seller".into(),
                        version: SwitcherRoleVersion::Number(7),
                        selected: true,
                    }],
                    revision: 9,
                })
            })
        }
        fn provider_read<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> AccountSwitcherFuture<'a, ProviderContext> {
            Box::pin(async move {
                if self.provider_denied {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PROVIDER_FORBIDDEN",
                        "No Platform roles.",
                    ));
                }
                Ok(ProviderContext {
                    account_key: "account-key".into(),
                    context_key: "context-key".into(),
                    selected_id: "assignment-provider".into(),
                    revision: 5,
                    choices: vec![ProviderChoice {
                        id: "assignment-provider".into(),
                        label: "Platform owner".into(),
                        version: "a".repeat(64),
                    }],
                })
            })
        }
        fn select_provider<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a str,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn select_front_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a FrontRoleScope,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn select_admin_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn select_product_role<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a SwitcherWorkspace,
            _: &'a str,
            _: i64,
            _: i64,
        ) -> AccountSwitcherFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn product_handoff(&self, product_id: &str, path: &str) -> Option<String> {
            if self.handoff_none {
                None
            } else {
                Some(format!(
                    "https://{product_id}.example.test/sso/start?next={path}"
                ))
            }
        }
        fn product_page_access<'a>(
            &'a self,
            _: &'a HeaderMap,
            workspace: &'a SwitcherWorkspace,
            path: &'a str,
        ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
            Box::pin(async move {
                Ok(SwitcherPageAccess {
                    target: Some(path.to_owned()),
                    choose_role: format!(
                        "/choose-work-role?companyId={}&next={path}",
                        workspace.company_id
                    ),
                })
            })
        }
        fn admin_page_access<'a>(
            &'a self,
            _: &'a HeaderMap,
            workspace: &'a SwitcherWorkspace,
            path: &'a str,
        ) -> AccountSwitcherFuture<'a, SwitcherPageAccess> {
            Box::pin(async move {
                Ok(SwitcherPageAccess {
                    target: Some(path.to_owned()),
                    choose_role: format!(
                        "/admin/choose-work-role?companyId={}&next={path}",
                        workspace.company_id
                    ),
                })
            })
        }
    }

    fn pin_state(backend: Arc<PinFake>) -> AccountSwitcherHttpState {
        AccountSwitcherHttpState::new(vec![
            AccountSwitcherTarget {
                host: PIN_HOST.into(),
                audience: "sales".into(),
                origin: PIN_ORIGIN.into(),
                backend: backend.clone(),
            },
            AccountSwitcherTarget {
                host: PIN_ADMIN_HOST.into(),
                audience: "admin".into(),
                origin: PIN_ADMIN_ORIGIN.into(),
                backend,
            },
        ])
        .unwrap()
    }

    fn pin_headers(
        host: &str,
        origin: Option<&str>,
        content_type: Option<&str>,
        key: Option<&str>,
    ) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", host.parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(content_type) = content_type {
            headers.insert("content-type", content_type.parse().unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers
    }

    fn pin_block_on<F: Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    async fn pin_body_text(response: Response) -> String {
        let bytes = body::to_bytes(response.into_body(), 16 * 1024)
            .await
            .unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    async fn pin_body_value(response: Response) -> Value {
        let bytes = body::to_bytes(response.into_body(), 16 * 1024)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn pin_selection(
        workspace_key: &str,
        assignment_id: &str,
        revision: i64,
        version: Value,
    ) -> Vec<u8> {
        serde_json::to_vec(&json!({
            "workspaceKey": workspace_key,
            "assignmentId": assignment_id,
            "revision": revision,
            "version": version,
            "accountKey": "user-1",
        }))
        .unwrap()
    }

    #[test]
    fn pins_context_exact_bodies() {
        let state = pin_state(Arc::new(PinFake {
            provider_denied: true,
            handoff_none: false,
        }));
        let response = pin_block_on(state.context(
            &pin_headers("unknown.test", None, None, None),
            Some("check=1"),
        ));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let response =
            pin_block_on(state.context(&pin_headers(PIN_HOST, None, None, None), Some("check=1")));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"user": {"id": "user-1", "name": "Ada", "email": "ada@example.test"}}})
        );

        let work = json!({
            "key": "https://sales.example.test/launch?app=sales", "label": "Acme · Acme Co · Sales",
            "kind": "work", "holding": "Acme", "company": "Acme Co", "workspace": "Acme Co",
            "branch": null, "scope": {"kind": "holding", "holdingSlug": "acme"},
            "purchasePurpose": "new-work", "sourceRecord": false, "management": false,
            "productId": "sales", "companyId": "company-1",
            "target": "/holdings/acme/sales/orders"
        });
        let front = json!({
            "key": "https://pos.example.test/launch?app=pos", "label": "Acme · Acme Co · POS",
            "kind": "front", "holding": "Acme", "company": "Acme Co", "workspace": "Acme Co",
            "branch": null,
            "scope": {"kind": "department", "holdingSlug": "acme", "branchSlug": "pos", "departmentSlug": "counter-1"},
            "purchasePurpose": "history", "sourceRecord": true, "management": false,
            "productId": "pos", "companyId": "company-1",
            "target": "/acme/pos/counter-1/orders"
        });
        let user = json!({"id": "user-1", "name": "Ada", "email": "ada@example.test"});
        let response = pin_block_on(state.context(&pin_headers(PIN_HOST, None, None, None), None));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"user": user.clone(), "workspaces": [work.clone(), front.clone()],
                "workspace": null, "roles": [], "revision": 0, "provider": null}})
        );

        let query = format!(
            "workspace={}",
            pin_front_workspace()
                .key
                .replace(':', "%3A")
                .replace('/', "%2F")
                .replace('?', "%3F")
                .replace('=', "%3D")
        );
        let response =
            pin_block_on(state.context(&pin_headers(PIN_HOST, None, None, None), Some(&query)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"user": user, "workspaces": [work, front.clone()],
                "workspace": front,
                "roles": [{"id": "assignment-front", "label": "Cashier", "version": 4, "selected": false}],
                "revision": 2, "provider": null}})
        );
    }

    #[test]
    fn pins_role_selection_exact_error_bodies() {
        let state = pin_state(Arc::new(PinFake {
            provider_denied: false,
            handoff_none: false,
        }));
        let hex = json!("a".repeat(64));
        let provider = pin_selection("provider", "assignment-provider", 5, hex.clone());
        let post = |origin: Option<&str>, ct: Option<&str>, key: Option<&str>| {
            pin_headers(PIN_HOST, origin, ct, key)
        };

        let response = pin_block_on(state.select_role(
            &post(
                Some("https://evil.test"),
                Some("application/json"),
                Some("role-key-123"),
            ),
            Some(&provider),
        ));
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Select a role in this application."}}"#
        );

        let response = pin_block_on(state.select_role(
            &post(Some(PIN_ORIGIN), Some("text/plain"), None),
            Some(&provider),
        ));
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"JSON_REQUIRED","message":"Submit the displayed role choice."}}"#
        );

        let response = pin_block_on(state.select_role(
            &post(Some(PIN_ORIGIN), Some("application/json"), None),
            None,
        ));
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"REQUEST_TOO_LARGE","message":"This request is too large."}}"#
        );

        let response = pin_block_on(state.select_role(
            &post(Some(PIN_ORIGIN), Some("application/json"), None),
            Some(b"not json"),
        ));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Select a current assigned role."}}"#
        );

        let changed = serde_json::to_vec(&json!({
            "workspaceKey": "provider", "assignmentId": "assignment-provider",
            "revision": 5, "version": hex.clone(), "accountKey": "someone-else"
        }))
        .unwrap();
        let response = pin_block_on(state.select_role(
            &post(
                Some(PIN_ORIGIN),
                Some("application/json"),
                Some("role-key-123"),
            ),
            Some(&changed),
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"ACCOUNT_CHANGED","message":"Your account changed. Review the current roles."}}"#
        );

        let stale = pin_selection("provider", "assignment-provider", 4, hex.clone());
        let response = pin_block_on(state.select_role(
            &post(Some(PIN_ORIGIN), Some("application/json"), None),
            Some(&stale),
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"PROVIDER_CONTEXT_CHANGED","message":"Review the current Platform roles."}}"#
        );

        let response = pin_block_on(state.select_role(
            &post(Some(PIN_ORIGIN), Some("application/json"), None),
            Some(&provider),
        ));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Use a captured role request key."}}"#
        );

        let unknown = pin_selection(
            "https://unknown.test/launch",
            "assignment-work",
            9,
            json!(7),
        );
        let response = pin_block_on(state.select_role(
            &post(
                Some(PIN_ORIGIN),
                Some("application/json"),
                Some("role-key-123"),
            ),
            Some(&unknown),
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your workspace access changed. Review the current choices."}}"#
        );

        let stale_front =
            pin_selection(&pin_front_workspace().key, "assignment-front", 2, json!(3));
        let response = pin_block_on(state.select_role(
            &post(
                Some(PIN_ORIGIN),
                Some("application/json"),
                Some("role-key-123"),
            ),
            Some(&stale_front),
        ));
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Review the current daily roles."}}"#
        );
    }

    #[test]
    fn pins_role_selection_success_hrefs() {
        let state = pin_state(Arc::new(PinFake {
            provider_denied: false,
            handoff_none: false,
        }));
        let hex = json!("a".repeat(64));

        let body = pin_selection("provider", "assignment-provider", 5, hex);
        let headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"href": "https://admin.example.test/sso/start?next=/provider"}})
        );

        let headers = pin_headers(
            PIN_ADMIN_HOST,
            Some(PIN_ADMIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"href": "/provider"}})
        );

        let body = pin_selection(&pin_work_workspace().key, "assignment-work", 9, json!(7));
        let headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"href": "/holdings/acme/sales/orders"}})
        );

        let body = pin_selection(&pin_front_workspace().key, "assignment-front", 2, json!(4));
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"href": "https://pos.example.test/sso/start?next=/acme/pos/counter-1/orders"}})
        );

        let no_handoff = pin_state(Arc::new(PinFake {
            provider_denied: false,
            handoff_none: true,
        }));
        let body = pin_selection("provider", "assignment-provider", 5, json!("a".repeat(64)));
        let headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        let response = pin_block_on(no_handoff.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            pin_block_on(pin_body_value(response)),
            json!({"data": {"href": null}})
        );
    }

    #[test]
    fn pins_continue_redirects_and_resume() {
        let state = pin_state(Arc::new(PinFake {
            provider_denied: true,
            handoff_none: false,
        }));
        let response = pin_block_on(state.account_continue(
            &pin_headers(PIN_HOST, None, None, None),
            Some("next=%2Fholdings%2Facme%2Fsales%2Forders%2F9&companyId=company-1"),
        ));
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers()["location"].to_str().unwrap(),
            format!("{PIN_ORIGIN}/holdings/acme/sales/orders/9")
        );

        let response = pin_block_on(state.account_continue(
            &pin_headers(PIN_HOST, None, None, None),
            Some("next=https%3A%2F%2Fevil.test%2Fx"),
        ));
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers()["location"].to_str().unwrap(),
            format!("{PIN_ORIGIN}/")
        );

        let response = pin_block_on(state.account_continue(
            &pin_headers(PIN_HOST, None, None, None),
            Some("next=%2Fholdings%2Facme%2Fsales%2Forders&resume=1&account=user-1"),
        ));
        assert_eq!(response.status(), StatusCode::OK);
        let text = pin_block_on(pin_body_text(response));
        assert!(text.contains("\"ok\":true"), "body: {text}");

        let response = pin_block_on(state.account_continue(
            &pin_headers(PIN_HOST, None, None, None),
            Some("next=%2Fholdings%2Facme%2Fsales%2Forders&resume=1&account=someone-else"),
        ));
        assert_eq!(response.status(), StatusCode::OK);
        let text = pin_block_on(pin_body_text(response));
        assert!(text.contains("\"ok\":false"), "body: {text}");

        let response = pin_block_on(state.account_continue(
            &pin_headers(PIN_ADMIN_HOST, None, None, None),
            Some("next=%2Fprovider"),
        ));
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers()["location"].to_str().unwrap(),
            "https://apps.example.test/sso/start?next=/"
        );
    }

    #[test]
    fn pins_undecodable_headers_and_decoding_bounds() {
        let state = pin_state(Arc::new(PinFake {
            provider_denied: false,
            handoff_none: false,
        }));
        let body = pin_selection("provider", "assignment-provider", 5, json!("a".repeat(64)));

        let mut headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        headers.insert("host", HeaderValue::from_bytes(&[0xff]).unwrap());
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        let mut headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        headers.insert("origin", HeaderValue::from_bytes(&[0xff]).unwrap());
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Select a role in this application."}}"#
        );

        let mut headers = pin_headers(
            PIN_HOST,
            Some(PIN_ORIGIN),
            Some("application/json"),
            Some("role-key-123"),
        );
        headers.insert("content-type", HeaderValue::from_bytes(&[0xff]).unwrap());
        let response = pin_block_on(state.select_role(&headers, Some(&body)));
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            pin_block_on(pin_body_text(response)),
            r#"{"error":{"code":"JSON_REQUIRED","message":"Submit the displayed role choice."}}"#
        );

        // Zod bounds count UTF-16 units: 65 astral chars = 130 > 128.
        let mut value = json!({
            "workspaceKey": "provider", "assignmentId": "\u{1F600}".repeat(65),
            "revision": 1, "version": "a".repeat(64), "accountKey": "user-1"
        });
        assert_eq!(
            parse_role_selection(&value).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        value["assignmentId"] = json!("a1");
        value["workspaceKey"] = json!("\u{1F600}".repeat(2048));
        assert!(parse_role_selection(&value).is_ok());
        value["workspaceKey"] = json!("\u{1F600}".repeat(2049));
        assert!(parse_role_selection(&value).is_err());

        // Path decoding keeps `+`; query decoding maps it to a space.
        let plus = SwitcherWorkspace {
            target: "/acme/pos/a+b/orders".into(),
            ..pin_front_workspace()
        };
        assert_eq!(front_parts(&plus).unwrap().location, "a+b/orders");
        assert_eq!(query_param("check=a+b", "check").as_deref(), Some("a b"));
    }
}
