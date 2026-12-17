//! Owner-local HTTP ingress for the native POS workspace/day read.
//!
//! Transport facts only: registered Host/Holding target, exact origin, exact
//! bounded query parameters and business-error mapping. Normal Account session
//! resolution, the selected Company/branch, package admission and the
//! serializable owner read remain composition responsibilities behind
//! [`PosWorkspaceHttpBackend`]. This router never mints a session, actor or
//! entitlement and never runs SQL.
use crate::domain::read::{
    MAX_QUERY_BYTES, MAX_SAFE_INTEGER, MAX_SALES, POS_PERMISSION_NAMES, PosWorkspaceQuery,
    PosWorkspaceTab, SEARCH_MAX_CHARS, WORKSPACE_KEYS, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type PosWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PosWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub query: PosWorkspaceQuery,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct PosWorkspaceHttpResponse {
    /// Owner workspace payload, exactly [`WORKSPACE_KEYS`].
    pub data: serde_json::Value,
    /// Validated current context rendered by the composition backend.
    pub context: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct PosFrontWorkspaceHttpResponse {
    pub data: crate::domain::read::PosFrontWorkspace,
    pub context: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct PosCatalogueSettingsHttpResponse {
    pub data: crate::domain::read::PosCatalogueSettings,
    pub context: serde_json::Value,
}

#[derive(Clone, Debug)]
pub struct PosBackofficeWorkspaceHttpResponse {
    pub data: crate::domain::read::PosBackofficeWorkspace,
    pub context: serde_json::Value,
}
pub struct PosBackofficeHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub query: PosWorkspaceQuery,
    pub finance_mode: bool,
    pub movement_id: Option<String>,
    pub headers: &'a HeaderMap,
}
pub struct PosDayReportHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub branch_id: String,
    pub business_date: String,
    pub headers: &'a HeaderMap,
}
impl PosWorkspaceHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({ "data": self.data, "context": self.context })
    }
}

/// Composition-owned Account session, scope, package admission and owner-unit
/// adapter. The router never derives a permission, Company, branch or purchase.
pub trait PosWorkspaceHttpBackend: Send + Sync {
    /// Configured Company authority for dispatch. The incoming selector only
    /// chooses this backend; normal Account authorization still admits reads.
    fn company_id(&self) -> &str;

    fn read_backoffice<'a>(
        &'a self,
        _: PosBackofficeHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosBackofficeWorkspaceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_BACKOFFICE_WORKSPACE_UNAVAILABLE",
                "POS settings and reports are unavailable.",
            ))
        })
    }
    fn read_day_report<'a>(
        &'a self,
        _: PosDayReportHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_DAY_REPORT_UNAVAILABLE",
                "The POS day report is unavailable.",
            ))
        })
    }
    fn read_catalogue<'a>(
        &'a self,
        _: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosCatalogueSettingsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_CATALOGUE_SETTINGS_UNAVAILABLE",
                "Native catalogue settings are unavailable.",
            ))
        })
    }
    fn read_front<'a>(
        &'a self,
        _: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosFrontWorkspaceHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_FRONT_WORKSPACE_UNAVAILABLE",
                "The front POS workspace is unavailable.",
            ))
        })
    }

    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse>;
}

pub struct PosWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PosWorkspaceHttpBackend>,
}

pub struct PosWorkspaceHttpState {
    targets: BTreeMap<(String, String, String), PosWorkspaceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SOURCE_INVALID",
        "The POS workspace could not be read back.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

/// Percent-decode one query component. `+` is a space, as in the retained
/// `URLSearchParams`/form encoding.
fn decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes.get(index + 1).copied().ok_or_else(request_invalid)?;
                let low = bytes.get(index + 2).copied().ok_or_else(request_invalid)?;
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                decoded.push(
                    hex(high).ok_or_else(request_invalid)? * 16
                        + hex(low).ok_or_else(request_invalid)?,
                );
                index += 3;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).map_err(|_| request_invalid())
}

/// Exact retained query shape: `sale`, `shift`, `q`, `tab`, `limit`, `cursor` and
/// `finance`, each at most once, with the retained bounds. `finance` is
/// the retained `1`/`0` source-mode flag (as on the backoffice parser);
/// an empty `cursor` is no cursor, as in the retained paginator. Cursor
/// decoding stays with the application/domain layer, which only consumes
/// it for the history sales page.
fn parse_query(query: Option<&str>) -> Result<PosWorkspaceQuery, BusinessError> {
    let mut parsed = PosWorkspaceQuery::default();
    let Some(query) = query.filter(|value| !value.is_empty()) else {
        return Ok(parsed);
    };
    if query.chars().count() > MAX_QUERY_BYTES {
        return Err(request_invalid());
    }
    let mut seen = [false; 7];
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').ok_or_else(request_invalid)?;
        let name = decode(name)?;
        let value = decode(value)?;
        let slot = match name.as_str() {
            "sale" => 0,
            "q" => 1,
            "tab" => 2,
            "limit" => 3,
            "cursor" => 4,
            "finance" => 5,
            "shift" => 6,
            _ => return Err(request_invalid()),
        };
        if seen[slot] {
            return Err(request_invalid());
        }
        seen[slot] = true;
        match name.as_str() {
            "sale" if !value.is_empty() => parsed.sale_id = Some(value),
            "shift" if !value.is_empty() => parsed.shift_id = Some(value),
            "q" => parsed.search = value,
            "tab" if !value.is_empty() => {
                parsed.tab = Some(PosWorkspaceTab::parse(&value).ok_or_else(request_invalid)?);
            }
            "limit" => {
                if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(request_invalid());
                }
                let limit: usize = value.parse().map_err(|_| request_invalid())?;
                if !(1..=MAX_SALES).contains(&limit) {
                    return Err(request_invalid());
                }
                parsed.limit = limit;
            }
            "cursor" => {
                if !value.is_empty() {
                    parsed.cursor = Some(value);
                }
            }
            "finance" => {
                parsed.finance_mode = match value.as_str() {
                    "1" => true,
                    "0" => false,
                    _ => return Err(request_invalid()),
                };
            }
            _ => {}
        }
    }
    if parsed.search.chars().count() > SEARCH_MAX_CHARS
        || parsed.search.chars().any(char::is_control)
    {
        return Err(request_invalid());
    }
    parsed.validate()?;
    Ok(parsed)
}

fn integer(value: &serde_json::Value) -> bool {
    value
        .as_i64()
        .is_some_and(|number| (-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&number))
}

/// Exact bounded backend response: the workspace key set, array/object kinds,
/// the fixed permission map and the fixed summary/entitlement shapes. The
/// history sales-page mode additionally carries the retained `salesPage`
/// object, whose items are exactly the workspace sales.
fn valid_data(value: &serde_json::Value, sales_page_active: bool) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    let expected_keys = WORKSPACE_KEYS.len() + usize::from(sales_page_active);
    if object.len() != expected_keys
        || !WORKSPACE_KEYS.iter().all(|key| object.contains_key(*key))
    {
        return false;
    }
    if sales_page_active {
        let Some(page) = object.get("salesPage").and_then(serde_json::Value::as_object) else {
            return false;
        };
        if page.len() != 4
            || page.get("items") != Some(&object["sales"])
            || !page
                .get("previousCursor")
                .is_some_and(|cursor| cursor.is_null() || cursor.is_string())
            || !page
                .get("nextCursor")
                .is_some_and(|cursor| cursor.is_null() || cursor.is_string())
            || !page
                .get("hasMore")
                .is_some_and(serde_json::Value::is_boolean)
        {
            return false;
        }
        if page["items"]
            .as_array()
            .is_none_or(|items| items.len() > crate::domain::read::SALES_PAGE_SIZE)
        {
            return false;
        }
        if page["hasMore"].as_bool() != Some(page["nextCursor"].is_string()) {
            return false;
        }
    } else if object.contains_key("salesPage") {
        return false;
    }
    if !object["registers"].is_array()
        || !object["shifts"].is_array()
        || !object["cashMovements"].is_array()
        || !object["sales"].is_array()
        || !object["lines"].is_array()
        || !object["payments"].is_array()
        || !(object["settings"].is_null() || object["settings"].is_object())
        || !(object["sale"].is_null() || object["sale"].is_object())
        || !object["cashSummary"].is_object()
        || !object["day"].is_object()
        || !object["permissions"].is_object()
        || !object["entitlements"].is_object()
        || !(object["purchases"].is_null() || object["purchases"].is_object())
        || !object["businessDate"].is_string()
        || !object["userId"].is_string()
        || !object["companyId"].is_string()
        || !(object["branchId"].is_null() || object["branchId"].is_string())
    {
        return false;
    }
    let permissions = &object["permissions"];
    if permissions.as_object().is_none_or(|map| {
        map.len() != POS_PERMISSION_NAMES.len()
            || !POS_PERMISSION_NAMES
                .iter()
                .all(|name| map.get(*name).is_some_and(serde_json::Value::is_boolean))
    }) {
        return false;
    }
    let summary = &object["cashSummary"];
    if summary.as_object().is_none_or(|map| {
        map.len() != 4
            || [
                "pendingCount",
                "pendingMinor",
                "approvedCount",
                "approvedMinor",
            ]
            .iter()
            .any(|key| map.get(*key).is_none_or(|value| !integer(value)))
    }) {
        return false;
    }
    let entitlements = &object["entitlements"];
    if entitlements.as_object().is_none_or(|map| {
        map.len() != 2
            || !map
                .get("packageEnforced")
                .is_some_and(serde_json::Value::is_boolean)
            || !map
                .get("roomChargeEnabled")
                .is_some_and(serde_json::Value::is_boolean)
    }) {
        return false;
    }
    let day = &object["day"];
    day.as_object().is_some_and(|map| {
        map.len() == 3
            && map
                .get("businessDate")
                .is_some_and(serde_json::Value::is_string)
            && map
                .get("state")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|state| matches!(state, "open" | "prepared" | "confirmed"))
            && map
                .get("close")
                .is_some_and(|close| close.is_null() || close.is_object())
    })
}

impl PosWorkspaceHttpState {
    pub fn new(targets: Vec<PosWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || CompanyId::new(target.backend.company_id()).is_err()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.backend.company_id().to_owned(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POS_WORKSPACE_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_inner(headers, holding_slug, query, false, false, false)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    pub async fn read_front(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_inner(headers, holding_slug, query, true, false, false)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    pub async fn read_catalogue(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_inner(headers, holding_slug, query, false, true, false)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    pub async fn read_backoffice(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_inner(headers, holding_slug, query, false, false, true)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    /// Exact `GET .../pos` handler: mirrors the retained Next route, which
    /// serves `tab=settings|reports` from the backoffice read and every
    /// other query (including `cursor` and `finance=1`) from the workspace
    /// read. The tab peek only picks the branch; both branches re-parse
    /// and validate the full query exactly as their dedicated routes do.
    pub async fn read_exact(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        if exact_is_backoffice(query) {
            self.read_backoffice(headers, holding_slug, query).await
        } else {
            self.read(headers, holding_slug, query).await
        }
    }
    pub async fn read_day_report(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_day_report_inner(headers, holding_slug, query, false)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    /// Retained TS catch-all `GET pos/day/report` alias: same read as
    /// `pos/day-report`, except a missing `branch` query falls back to the
    /// forwarded workspace-branch header (TS `actor.branchId ?? branch`).
    pub async fn read_day_report_alias(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self
            .read_day_report_inner(headers, holding_slug, query, true)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    async fn read_day_report_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        header_branch_fallback: bool,
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|v| CompanyId::new(*v).is_ok())
            .ok_or_else(request_invalid)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?.is_some_and(|v| v != target.origin) {
            return Err(origin_forbidden());
        }
        let query = query
            .filter(|q| q.chars().count() <= MAX_QUERY_BYTES)
            .ok_or_else(request_invalid)?;
        let mut branch = None;
        let mut date = None;
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').ok_or_else(request_invalid)?;
            let key = decode(key)?;
            let value = decode(value)?;
            match key.as_str() {
                "branch" if branch.is_none() => branch = Some(value),
                "date" if date.is_none() => date = Some(value),
                _ => return Err(request_invalid()),
            }
        }
        let branch = branch
            .filter(|b| erpx_platform_shared_server::public::RecordId::new(b.as_str()).is_ok())
            .or_else(|| {
                if header_branch_fallback {
                    unique_header(headers, "x-erpx-workspace-branch")
                        .ok()
                        .flatten()
                        .and_then(|value| {
                            erpx_platform_shared_server::public::RecordId::new(value)
                                .ok()
                                .map(|value| value.as_str().to_owned())
                        })
                } else {
                    None
                }
            })
            .ok_or_else(request_invalid)?;
        let date = date
            .filter(|d| valid_report_date(d))
            .ok_or_else(request_invalid)?;
        let response = target
            .backend
            .read_day_report(PosDayReportHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                branch_id: branch.clone(),
                business_date: date.clone(),
                headers,
            })
            .await?;
        if response
            .data
            .get("companyId")
            .and_then(serde_json::Value::as_str)
            != Some(company)
            || response
                .data
                .get("branchId")
                .and_then(serde_json::Value::as_str)
                != Some(branch.as_str())
            || response
                .data
                .get("businessDate")
                .and_then(serde_json::Value::as_str)
                != Some(date.as_str())
            || response
                .context
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                != Some(company)
        {
            return Err(source_invalid());
        }
        Ok(response.value())
    }
    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        front: bool,
        catalogue: bool,
        backoffice: bool,
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(request_invalid)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|value| value != target.origin)
        {
            return Err(origin_forbidden());
        }
        if catalogue && query.is_some_and(|query| !query.is_empty()) {
            return Err(request_invalid());
        }
        let (query, finance_mode, movement_id) = if backoffice {
            parse_backoffice_query(query)?
        } else {
            (parse_query(query)?, false, None)
        };
        if front
            && !matches!(
                query.tab,
                None | Some(
                    PosWorkspaceTab::Sale
                        | PosWorkspaceTab::Kitchen
                        | PosWorkspaceTab::Shifts
                        | PosWorkspaceTab::History
                )
            )
        {
            return Err(request_invalid());
        }
        if backoffice
            && !matches!(
                query.tab,
                Some(PosWorkspaceTab::Settings | PosWorkspaceTab::Reports)
            )
        {
            return Err(request_invalid());
        }
        let sales_page_active = query.sales_page_active();
        let request = PosWorkspaceHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            query,
            headers,
        };
        let response = if backoffice {
            let response = target
                .backend
                .read_backoffice(PosBackofficeHttpRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    query: request.query,
                    finance_mode,
                    movement_id,
                    headers: request.headers,
                })
                .await?;
            PosWorkspaceHttpResponse {
                data: serde_json::to_value(response.data).map_err(|_| source_invalid())?,
                context: response.context,
            }
        } else if catalogue {
            let response = target.backend.read_catalogue(request).await?;
            PosWorkspaceHttpResponse {
                data: serde_json::to_value(response.data).map_err(|_| source_invalid())?,
                context: response.context,
            }
        } else if front {
            let response = target.backend.read_front(request).await?;
            PosWorkspaceHttpResponse {
                data: serde_json::to_value(response.data).map_err(|_| source_invalid())?,
                context: response.context,
            }
        } else {
            target.backend.read(request).await?
        };
        if (!front && !catalogue && !backoffice && !valid_data(&response.data, sales_page_active))
            || !response.context.is_object()
            || response
                .data
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                != Some(company)
            || response
                .context
                .get("companyId")
                .and_then(serde_json::Value::as_str)
                != Some(company)
        {
            return Err(source_invalid());
        }
        Ok(response.value())
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn exact_is_backoffice(query: Option<&str>) -> bool {
    let Some(query) = query else { return false };
    query.split('&').any(|pair| {
        pair.split_once('=').is_some_and(|(name, value)| {
            decode(name).is_ok_and(|name| name == "tab")
                && decode(value)
                    .is_ok_and(|value| value == "settings" || value == "reports")
        })
    })
}

/// Retained TS catch-all `GET pos/day/report` (alias of `pos/day-report`).
pub const DAY_REPORT_ALIAS_PATH: &str = "/api/v1/holdings/{holding_slug}/pos/day/report";
/// Native `GET pos/day-report`.
pub const DAY_REPORT_PATH: &str = "/api/v1/holdings/{holding_slug}/pos/day-report";

pub fn pos_workspace_router(targets: Vec<PosWorkspaceHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pos",
            get(read_exact_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pos/backoffice-workspace",
            get(read_backoffice_workspace),
        )
        .route(DAY_REPORT_PATH, get(read_day_report))
        .route(DAY_REPORT_ALIAS_PATH, get(read_day_report_alias))
        .route(
            "/api/v1/holdings/{holding_slug}/pos/catalogue-settings",
            get(read_catalogue_settings),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pos/workspace",
            get(read_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pos/front-workspace",
            get(read_front_workspace),
        )
        .with_state(Arc::new(PosWorkspaceHttpState::new(targets)?)))
}

async fn read_front_workspace(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_front(request.headers(), &slug, request.uri().query())
        .await
}

async fn read_workspace(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read(request.headers(), &slug, request.uri().query())
        .await
}

async fn read_exact_workspace(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_exact(request.headers(), &slug, request.uri().query())
        .await
}

async fn read_catalogue_settings(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_catalogue(request.headers(), &slug, request.uri().query())
        .await
}

fn valid_report_date(value: &str) -> bool {
    let b = value.as_bytes();
    if value.chars().count() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || !b
            .iter()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
    {
        return false;
    }
    let y: u32 = value[..4].parse().unwrap_or(0);
    let m: usize = value[5..7].parse().unwrap_or(0);
    let d: u32 = value[8..].parse().unwrap_or(0);
    let leap = y.is_multiple_of(4) && (!y.is_multiple_of(100) || y.is_multiple_of(400));
    let days = [
        0,
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    y >= 1 && (1..=12).contains(&m) && d >= 1 && d <= days[m]
}
async fn read_backoffice_workspace(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_backoffice(request.headers(), &slug, request.uri().query())
        .await
}
async fn read_day_report(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_day_report(request.headers(), &slug, request.uri().query())
        .await
}
async fn read_day_report_alias(
    State(state): State<Arc<PosWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state
        .read_day_report_alias(request.headers(), &slug, request.uri().query())
        .await
}

fn parse_backoffice_query(
    raw: Option<&str>,
) -> Result<(PosWorkspaceQuery, bool, Option<String>), BusinessError> {
    let raw = raw
        .filter(|q| q.chars().count() <= MAX_QUERY_BYTES)
        .ok_or_else(request_invalid)?;
    let mut finance = None;
    let mut cursor_seen = false;
    let mut movement = None;
    let mut others = Vec::new();
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or_else(request_invalid)?;
        match decode(key)?.as_str() {
            "finance" => {
                if finance.is_some() {
                    return Err(request_invalid());
                }
                finance = Some(match decode(value)?.as_str() {
                    "1" => true,
                    "0" => false,
                    _ => return Err(request_invalid()),
                });
            }
            "cursor" => {
                if cursor_seen {
                    return Err(request_invalid());
                }
                cursor_seen = true;
                let value = decode(value)?;
                if value.chars().count() > MAX_QUERY_BYTES || value.chars().any(char::is_control) {
                    return Err(request_invalid());
                }
            }
            "movement" => {
                if movement.is_some() {
                    return Err(request_invalid());
                }
                let value = decode(value)?;
                if erpx_platform_shared_server::public::RecordId::new(value.as_str()).is_err() {
                    return Err(request_invalid());
                }
                movement = Some(value);
            }
            _ => others.push(pair),
        }
    }
    Ok((
        parse_query(Some(&others.join("&")))?,
        finance.unwrap_or(false),
        movement,
    ))
}
