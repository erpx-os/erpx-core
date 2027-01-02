use axum::{
    Router,
    body::HttpBody,
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use erpx_platform_shared_server::edge_identity::EdgeKey;
use std::{
    future::Future,
    io,
    net::{IpAddr, SocketAddr},
    pin::Pin,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use url::{Host, Url};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Holding {
    pub id: &'static str,
    pub slug: &'static str,
    pub host: &'static str,
}

impl Holding {
    pub fn origin(&self) -> String {
        format!("https://{}", self.host)
    }
}

pub static HOLDINGS: [Holding; 4] = [
    Holding {
        id: "h001",
        slug: "acme",
        host: "acme.jesadakorn.com",
    },
    Holding {
        id: "h002",
        slug: "northstar",
        host: "northstar.jesadakorn.com",
    },
    Holding {
        id: "h003",
        slug: "erpx",
        host: "admin.jesadakorn.com",
    },
    Holding {
        id: "h004",
        slug: "ezze",
        host: "ezze-dev.jesadakorn.com",
    },
];

pub const ACCOUNT_HOST: &str = "account-dev-erpx.jesadakorn.com";
pub const ACCOUNT_ORIGIN: &str = "https://account-dev-erpx.jesadakorn.com";
pub const ACCOUNT_NATIVE_PATHS: [&str; 2] = ["/account/device-return", "/account/launch"];
pub const RETIRED_CONSOLE_HOST: &str = "console-dev-erpx.jesadakorn.com";
pub const PRODUCT_COOKIE: &str = "__Host-erpx-product";

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    ForwardHolding(&'static Holding),
    ForwardAccount,
    ConsoleHealth,
    ForwardSsoStart {
        holding: &'static Holding,
        next: String,
    },
    SsoLoginRedirect {
        location: String,
    },
    MethodNotAllowed,
    GenericNotFound,
}

fn exact_host(raw: &str) -> Option<String> {
    if raw.is_empty()
        || raw.len() > 253
        || raw
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return None;
    }
    if raw.contains(['/', '\\', '@', ',', ';']) {
        return None;
    }
    let lowered = raw.to_ascii_lowercase();
    let host = match lowered.rsplit_once(':') {
        Some((name, port)) => {
            if port != "443" || name.contains(':') {
                return None;
            }
            name.to_owned()
        }
        None => lowered,
    };
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return None;
    }
    Some(host)
}

fn holding_for(host: &str) -> Option<&'static Holding> {
    HOLDINGS.iter().find(|holding| holding.host == host)
}

fn decoded(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut result = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let part = std::str::from_utf8(bytes.get(index + 1..index + 3)?).ok()?;
            result.push(u8::from_str_radix(part, 16).ok()?);
            index += 3;
        } else {
            result.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(result).ok()
}

fn forbidden_character(value: &str) -> bool {
    value
        .chars()
        .any(|character| character == '\\' || character.is_control())
}

pub fn sanitize_return(value: Option<&str>) -> String {
    sanitize_inner(value).unwrap_or_else(|| "/".to_owned())
}

fn sanitize_inner(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value.is_empty()
        || value.len() > 4096
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|character| character.is_whitespace() || character == '\u{feff}')
        || forbidden_character(value)
    {
        return None;
    }
    let plain = decoded(value)?;
    if plain.starts_with("//") || forbidden_character(&plain) {
        return None;
    }
    let mut url = Url::parse("https://sso-return.invalid")
        .ok()?
        .join(value)
        .ok()?;
    if url.origin().ascii_serialization() != "https://sso-return.invalid" {
        return None;
    }
    let path = decoded(url.path())?;
    if path == "/sso"
        || path.starts_with("/sso/")
        || path == "/api/auth"
        || path.starts_with("/api/auth/")
        || path == "/login"
        || path.starts_with("/login/")
        || path == "/product-entry"
        || path.starts_with("/product-entry/")
    {
        return None;
    }
    let pairs = url
        .query_pairs()
        .filter(|(key, _)| {
            !["code", "state", "token", "session_token", "_rsc"].contains(&key.as_ref())
        })
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect::<Vec<_>>();
    url.set_query(None);
    if !pairs.is_empty() {
        url.query_pairs_mut().extend_pairs(pairs);
    }
    Some(format!(
        "{}{}",
        url.path(),
        url.query()
            .filter(|query| !query.is_empty())
            .map(|query| format!("?{query}"))
            .unwrap_or_default()
    ))
}

fn sso_start_location(holding: &Holding, next: &str) -> String {
    let mut url = Url::parse(&holding.origin()).expect("registered Holding origin");
    url.set_path("/sso/start");
    url.query_pairs_mut().append_pair("next", next);
    url.to_string()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativePath {
    Exact,
    NearMiss,
    Other,
}

fn normalized(path: &str) -> String {
    let replaced = path.replace('\\', "/");
    let mut segments: Vec<&str> = Vec::new();
    for segment in replaced.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    format!("/{}", segments.join("/"))
}

fn native_path(path: &str) -> NativePath {
    if ACCOUNT_NATIVE_PATHS.contains(&path) {
        return NativePath::Exact;
    }
    if ACCOUNT_NATIVE_PATHS
        .iter()
        .any(|candidate| path.starts_with(candidate))
    {
        return NativePath::NearMiss;
    }
    if let Some(decoded_path) = decoded_fully(path) {
        let plain = normalized(&decoded_path);
        if ACCOUNT_NATIVE_PATHS.iter().any(|candidate| {
            decoded_path == *candidate
                || decoded_path.starts_with(&format!("{candidate}/"))
                || plain == *candidate
                || plain.starts_with(&format!("{candidate}/"))
        }) {
            return NativePath::NearMiss;
        }
    } else {
        let tolerant = decoded_tolerant(path);
        if ACCOUNT_NATIVE_PATHS
            .iter()
            .any(|candidate| tolerant.starts_with(candidate.as_bytes()))
        {
            return NativePath::NearMiss;
        }
        let plain = normalized(&String::from_utf8_lossy(&tolerant));
        if ACCOUNT_NATIVE_PATHS
            .iter()
            .any(|candidate| plain == *candidate || plain.starts_with(&format!("{candidate}/")))
        {
            return NativePath::NearMiss;
        }
    }
    NativePath::Other
}

pub fn decide(host: &str, method: Method, path: &str, next: Option<&str>) -> Decision {
    if !path.starts_with('/') {
        return Decision::GenericNotFound;
    }
    let Some(host) = exact_host(host) else {
        return Decision::GenericNotFound;
    };
    if host == RETIRED_CONSOLE_HOST {
        if matches!(method, Method::GET | Method::HEAD)
            && matches!(path, "/api/health" | "/api/ready")
        {
            return Decision::ConsoleHealth;
        }
        return Decision::GenericNotFound;
    }
    if host == ACCOUNT_HOST {
        match native_path(path) {
            NativePath::Exact => {
                return if matches!(method, Method::GET | Method::HEAD) {
                    Decision::ForwardAccount
                } else {
                    Decision::MethodNotAllowed
                };
            }
            NativePath::NearMiss => return Decision::GenericNotFound,
            NativePath::Other => {}
        }
        return match path {
            "/sso/authorize" if method == Method::GET => Decision::ForwardAccount,
            "/sso/authorize" | "/sso/start" | "/sso/callback" => Decision::GenericNotFound,
            _ => Decision::ForwardAccount,
        };
    }
    let Some(holding) = holding_for(&host) else {
        return Decision::GenericNotFound;
    };
    if native_path(path) != NativePath::Other {
        return Decision::GenericNotFound;
    }
    if finance_reports_company_noncanonical(holding, path) {
        return Decision::GenericNotFound;
    }
    if finance_sales_receipt_noncanonical(holding, path) {
        return Decision::GenericNotFound;
    }
    if marketing_landing_noncanonical(holding, path) {
        return Decision::GenericNotFound;
    }
    match path {
        "/login" => {
            if method == Method::GET {
                let next = sanitize_return(next);
                Decision::SsoLoginRedirect {
                    location: sso_start_location(holding, &next),
                }
            } else {
                Decision::MethodNotAllowed
            }
        }
        "/sso/start" => {
            if matches!(method, Method::GET | Method::HEAD) {
                Decision::ForwardSsoStart {
                    holding,
                    next: sanitize_return(next),
                }
            } else {
                Decision::MethodNotAllowed
            }
        }
        "/sso/authorize" => Decision::GenericNotFound,
        _ => Decision::ForwardHolding(holding),
    }
}

fn refusal_headers(response: &mut Response) {
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::CONTENT_TYPE, "text/plain; charset=utf-8"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::HeaderName::from_static("x-robots-tag"),
            "noindex, nofollow",
        ),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response.headers_mut().insert(
        HeaderName::from_static("content-security-policy"),
        HeaderValue::from_static(
            "default-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
        ),
    );
}

fn not_found(method: &Method) -> Response {
    let mut response = if *method == Method::HEAD {
        StatusCode::NOT_FOUND.into_response()
    } else {
        (StatusCode::NOT_FOUND, "Not Found\n").into_response()
    };
    refusal_headers(&mut response);
    response
}

fn method_not_allowed(method: &Method, allow: &'static str) -> Response {
    let mut response = if *method == Method::HEAD {
        StatusCode::METHOD_NOT_ALLOWED.into_response()
    } else {
        (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n").into_response()
    };
    refusal_headers(&mut response);
    response
        .headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static(allow));
    response
}

fn head_stripped(method: &Method, mut response: Response) -> Response {
    if *method == Method::HEAD {
        *response.body_mut() = axum::body::Body::empty();
    }
    response
}

fn redirect(location: &str) -> Response {
    let value = match HeaderValue::from_str(location) {
        Ok(value) => value,
        Err(_) => {
            let mut response = StatusCode::NOT_FOUND.into_response();
            refusal_headers(&mut response);
            return response;
        }
    };
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(header::LOCATION, value);
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn sso_redirect_response(location: &str) -> UpstreamResponse {
    let response = redirect(location);
    UpstreamResponse {
        status: response.status(),
        headers: response.headers().clone(),
        body: axum::body::Body::empty(),
    }
}

fn recovery_redirect_response(location: &str) -> UpstreamResponse {
    let mut response = sso_redirect_response(location);
    response.headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

async fn gate(mut request: Request, downstream: Next) -> Response {
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    let host_count = request.headers().get_all(header::HOST).iter().count();
    let host = if host_count == 1 {
        request
            .headers()
            .get(header::HOST)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .to_owned()
    } else {
        String::new()
    };
    let next_value = request.uri().query().and_then(|query| {
        url::form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == "next")
            .map(|(_, value)| value.into_owned())
    });
    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| path.clone());
    if let Some(location) =
        finance_reports_company_sso_location(&host, &method, &path_and_query, request.headers())
    {
        return redirect(&location);
    }
    if let Some(location) =
        finance_sales_receipt_sso_location(&host, &method, &path_and_query, request.headers())
    {
        return redirect(&location);
    }
    if let Some(location) =
        marketing_landing_sso_location(&host, &method, &path_and_query, request.headers())
    {
        return redirect(&location);
    }
    match decide(&host, method.clone(), &path, next_value.as_deref()) {
        Decision::GenericNotFound => not_found(&method),
        Decision::MethodNotAllowed => method_not_allowed(
            &method,
            if path == "/login" { "GET" } else { "GET, HEAD" },
        ),
        Decision::SsoLoginRedirect { location } => redirect(&location),
        Decision::ForwardSsoStart { holding, next } => {
            let location = sso_start_location(holding, &next);
            let uri = Url::parse(&location)
                .expect("validated SSO start location")
                .as_str()
                .parse()
                .expect("validated SSO start URI");
            *request.uri_mut() = uri;
            head_stripped(&method, downstream.run(request).await)
        }
        Decision::ForwardHolding(_) | Decision::ForwardAccount | Decision::ConsoleHealth => {
            head_stripped(&method, downstream.run(request).await)
        }
    }
}

pub struct UpstreamRequest {
    pub method: Method,
    pub path_and_query: String,
    pub headers: HeaderMap,
    pub body: axum::body::Body,
}

pub struct UpstreamResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: axum::body::Body,
}

pub struct UpgradeStream {
    pub read: Pin<Box<dyn AsyncRead + Send>>,
    pub write: Pin<Box<dyn AsyncWrite + Send>>,
}

pub struct UpgradeResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: axum::body::Body,
    pub stream: Option<UpgradeStream>,
}

impl From<UpstreamResponse> for UpgradeResponse {
    fn from(upstream: UpstreamResponse) -> Self {
        Self {
            status: upstream.status,
            headers: upstream.headers,
            body: upstream.body,
            stream: None,
        }
    }
}

pub trait Exchange: Send + Sync {
    fn call<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>>;

    fn call_upgrade<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpgradeResponse>> + Send + 'a>> {
        Box::pin(async move {
            let upstream = self.call(request).await?;
            if upstream.status == StatusCode::SWITCHING_PROTOCOLS {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "upstream upgrade unsupported",
                ));
            }
            Ok(UpgradeResponse::from(upstream))
        })
    }
}

const CF_CONNECTING_IP: &str = "cf-connecting-ip";
const PUBLIC_IP_HEADER: &str = "x-erpx-public-ip";
pub const EDGE_PROOF_HEADER: &str = "x-erpx-edge-proof";

#[derive(Clone)]
pub struct EdgeIdentity {
    key: EdgeKey,
    trust_cf_from_loopback: bool,
}

impl EdgeIdentity {
    pub fn new(key: EdgeKey, trust_cf_from_loopback: bool) -> Self {
        Self {
            key,
            trust_cf_from_loopback,
        }
    }

    fn activated(&self) -> bool {
        self.trust_cf_from_loopback
    }
}

fn client_ip_header(name: &str) -> bool {
    matches!(
        name,
        "cf-connecting-ip"
            | "forwarded"
            | "true-client-ip"
            | "x-client-ip"
            | "x-erpx-edge-proof"
            | "x-erpx-public-ip"
            | "x-forwarded-for"
            | "x-forwarded-host"
            | "x-forwarded-port"
            | "x-forwarded-proto"
            | "x-original-host"
            | "x-real-ip"
    )
}

fn single_cf_ip(headers: &HeaderMap) -> Option<IpAddr> {
    let cf_name = HeaderName::from_static(CF_CONNECTING_IP);
    let mut values = headers.get_all(&cf_name).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let value = value.to_str().ok()?;
    value.trim().parse::<IpAddr>().ok()
}

fn registered_slug(slug: &str) -> bool {
    HOLDINGS.iter().any(|holding| holding.slug == slug)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PublicShape {
    Booking,
    MarketingPublic,
    Submission,
    Presentation,
    Auth,
}

fn shape_of(method: &Method, path_and_query: &str) -> Option<(PublicShape, Option<String>)> {
    let path = path_and_query.split('?').next().unwrap_or("");
    if path == "/api/auth" || path.starts_with("/api/auth/") {
        return Some((PublicShape::Auth, None));
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "api", "public", "booking", slug, action] if !action.is_empty() => {
            let slug = decoded(slug)?;
            registered_slug(&slug).then_some((PublicShape::Booking, Some(slug)))
        }
        ["", "api", "public", "marketing", slug, form_id] if !form_id.is_empty() => {
            let slug = decoded(slug)?;
            registered_slug(&slug).then_some((PublicShape::MarketingPublic, Some(slug)))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "marketing",
            "public-forms",
            form_id,
            "submissions",
        ] if *method == Method::POST && !form_id.is_empty() => {
            let slug = decoded(slug)?;
            registered_slug(&slug).then_some((PublicShape::Submission, Some(slug)))
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "marketing",
            "public-forms",
            form_id,
            "presentation",
        ] if *method == Method::GET && !form_id.is_empty() => {
            let slug = decoded(slug)?;
            registered_slug(&slug).then_some((PublicShape::Presentation, Some(slug)))
        }
        _ => None,
    }
}

fn shape_ip_header(shape: PublicShape) -> Option<&'static str> {
    match shape {
        PublicShape::Booking | PublicShape::MarketingPublic | PublicShape::Auth => {
            Some(CF_CONNECTING_IP)
        }
        PublicShape::Submission => Some(PUBLIC_IP_HEADER),
        PublicShape::Presentation => None,
    }
}

fn resolve_identity_ip(
    shape: PublicShape,
    headers: &HeaderMap,
    peer: Option<IpAddr>,
    trust_cf_from_loopback: bool,
) -> Option<IpAddr> {
    let peer = peer?;
    if !peer.is_loopback() {
        return None;
    }
    if trust_cf_from_loopback {
        if let Some(ip) = single_cf_ip(headers) {
            return Some(ip);
        }
    }
    match shape {
        PublicShape::Submission | PublicShape::Presentation => None,
        PublicShape::Booking | PublicShape::MarketingPublic | PublicShape::Auth => Some(peer),
    }
}

fn hop(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

fn filtered(headers: &HeaderMap) -> HeaderMap {
    let mut tokens: Vec<String> = Vec::new();
    for value in headers.get_all(header::CONNECTION).iter() {
        if let Ok(value) = value.to_str() {
            tokens.extend(
                value
                    .split(',')
                    .map(|token| token.trim().to_ascii_lowercase())
                    .filter(|token| !token.is_empty()),
            );
        }
    }
    let mut result = HeaderMap::new();
    for (name, value) in headers {
        if hop(name.as_str())
            || client_ip_header(name.as_str())
            || tokens.iter().any(|token| token == name.as_str())
        {
            continue;
        }
        result.append(name.clone(), value.clone());
    }
    result
}

fn is_upgrade_request(headers: &HeaderMap) -> bool {
    let has_upgrade = headers
        .get_all(header::UPGRADE)
        .iter()
        .any(|value| value.to_str().is_ok_and(|value| !value.trim().is_empty()));
    has_upgrade
        && headers.get_all(header::CONNECTION).iter().any(|value| {
            value.to_str().is_ok_and(|value| {
                value
                    .split(',')
                    .any(|token| token.trim().eq_ignore_ascii_case("upgrade"))
            })
        })
}

fn filtered_upgrade_request(headers: &HeaderMap) -> HeaderMap {
    let mut result = filtered(headers);
    result.remove(header::CONTENT_LENGTH);
    result.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    for value in headers.get_all(header::UPGRADE).iter() {
        result.append(header::UPGRADE, value.clone());
    }
    result
}

fn filtered_upgrade_response(headers: &HeaderMap, fallback: Option<&HeaderValue>) -> HeaderMap {
    let mut result = filtered(headers);
    result.remove(header::CONTENT_LENGTH);
    result.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
    if headers.contains_key(header::UPGRADE) {
        for value in headers.get_all(header::UPGRADE).iter() {
            result.append(header::UPGRADE, value.clone());
        }
    } else if let Some(value) = fallback {
        result.insert(header::UPGRADE, value.clone());
    }
    result
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TcpUpstream {
    pub host: String,
    pub port: u16,
}

impl TcpUpstream {
    pub fn parse(raw: &str) -> Result<Self, String> {
        if raw.is_empty() || raw.trim() != raw {
            return Err("invalid ERPX_EDGE_UPSTREAM".to_owned());
        }
        let url =
            Url::parse(raw).map_err(|error| format!("invalid ERPX_EDGE_UPSTREAM: {error}"))?;
        if url.scheme() != "http" {
            return Err("ERPX_EDGE_UPSTREAM must use http".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("ERPX_EDGE_UPSTREAM must not carry credentials".to_owned());
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err("ERPX_EDGE_UPSTREAM must not carry a query or fragment".to_owned());
        }
        if url.path() != "/" {
            return Err("ERPX_EDGE_UPSTREAM path must be /".to_owned());
        }
        let host = match url.host() {
            Some(Host::Ipv4(address)) if address.is_loopback() => address.to_string(),
            Some(Host::Ipv6(address)) if address.is_loopback() => address.to_string(),
            Some(Host::Domain(domain)) if domain == "localhost" => domain.to_owned(),
            _ => return Err("ERPX_EDGE_UPSTREAM host must be loopback".to_owned()),
        };
        Ok(Self {
            host,
            port: url.port().unwrap_or(80),
        })
    }
}

async fn write_body(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    body: &mut axum::body::Body,
    chunked: bool,
) -> io::Result<()> {
    loop {
        let frame = std::future::poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await;
        let Some(frame) = frame else {
            break;
        };
        let frame = frame.map_err(|error| io::Error::other(format!("request body: {error}")))?;
        let Ok(data) = frame.into_data() else {
            continue;
        };
        if data.is_empty() {
            continue;
        }
        if chunked {
            writer
                .write_all(format!("{:x}\r\n", data.len()).as_bytes())
                .await?;
            writer.write_all(&data).await?;
            writer.write_all(b"\r\n").await?;
        } else {
            writer.write_all(&data).await?;
        }
    }
    if chunked {
        writer.write_all(b"0\r\n\r\n").await?;
    }
    writer.flush().await
}

async fn read_line_bounded<R>(reader: &mut R, limit: usize) -> io::Result<Vec<u8>>
where
    R: AsyncBufRead + Unpin,
{
    let mut line: Vec<u8> = Vec::new();
    let mut limited = (&mut *reader).take((limit + 1) as u64);
    let count = limited.read_until(b'\n', &mut line).await?;
    if count > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "line too large"));
    }
    Ok(line)
}

async fn read_head<R>(reader: &mut R) -> io::Result<(StatusCode, HeaderMap)>
where
    R: AsyncBufRead + Unpin,
{
    loop {
        let mut total = 0usize;
        let line = read_line_bounded(reader, 65536).await?;
        total += line.len();
        let text = String::from_utf8_lossy(&line);
        let mut parts = text.splitn(3, ' ');
        let _version = parts.next();
        let code: u16 = parts
            .next()
            .and_then(|part| part.trim().parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad status line"))?;
        let status = StatusCode::from_u16(code)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad status code"))?;
        let mut headers = HeaderMap::new();
        loop {
            let raw = read_line_bounded(reader, 65536).await?;
            let count = raw.len();
            total += count;
            if total > 65536 {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "head too large"));
            }
            if count == 0 || raw == b"\r\n" || raw == b"\n" {
                break;
            }
            let line = String::from_utf8_lossy(&raw);
            let Some((name, value)) = line.split_once(':') else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "bad header line",
                ));
            };
            let name = HeaderName::from_bytes(name.trim().as_bytes())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad header name"))?;
            let value = HeaderValue::from_bytes(value.trim().as_bytes())
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad header value"))?;
            headers.append(name, value);
        }
        if (100..200).contains(&u16::from(status)) && status != StatusCode::SWITCHING_PROTOCOLS {
            continue;
        }
        return Ok((status, headers));
    }
}

enum Framing {
    Empty,
    Chunked,
    Length(usize),
    Close,
}

fn framing_of(method: &Method, status: StatusCode, headers: &HeaderMap) -> io::Result<Framing> {
    if *method == Method::HEAD
        || matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED)
    {
        return Ok(Framing::Empty);
    }
    if headers
        .get_all(header::TRANSFER_ENCODING)
        .iter()
        .any(|value| {
            value
                .to_str()
                .is_ok_and(|value| value.to_ascii_lowercase().contains("chunked"))
        })
    {
        return Ok(Framing::Chunked);
    }
    if let Some(length) = headers.get(header::CONTENT_LENGTH) {
        let length: usize = length
            .to_str()
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "bad content-length"))?;
        return Ok(Framing::Length(length));
    }
    Ok(Framing::Close)
}

struct RecvStream {
    rx: tokio::sync::mpsc::Receiver<io::Result<axum::body::Bytes>>,
}

impl futures_util::Stream for RecvStream {
    type Item = io::Result<axum::body::Bytes>;

    fn poll_next(
        mut self: Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.rx.poll_recv(cx)
    }
}

type BodySender = tokio::sync::mpsc::Sender<io::Result<axum::body::Bytes>>;

async fn emit(tx: &BodySender, bytes: Vec<u8>) -> bool {
    tx.send(Ok(axum::body::Bytes::from(bytes))).await.is_ok()
}

async fn pump_inner(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    framing: Framing,
    tx: &BodySender,
) -> io::Result<()> {
    match framing {
        Framing::Empty => Ok(()),
        Framing::Chunked => loop {
            let line = read_line_bounded(reader, 65536).await?;
            let text = String::from_utf8_lossy(&line);
            let size_text = text.trim().split(';').next().unwrap_or("");
            let size = usize::from_str_radix(size_text, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
            if size == 0 {
                loop {
                    let trailer = read_line_bounded(reader, 65536).await?;
                    let count = trailer.len();
                    if count == 0 || trailer == b"\r\n" || trailer == b"\n" {
                        break;
                    }
                }
                return Ok(());
            }
            let mut remaining = size;
            while remaining > 0 {
                let take = remaining.min(16384);
                let mut chunk = vec![0u8; take];
                reader.read_exact(&mut chunk).await?;
                if !emit(tx, chunk).await {
                    return Ok(());
                }
                remaining -= take;
            }
            let mut crlf = [0u8; 2];
            reader.read_exact(&mut crlf).await?;
        },
        Framing::Length(mut remaining) => {
            while remaining > 0 {
                let take = remaining.min(16384);
                let mut chunk = vec![0u8; take];
                reader.read_exact(&mut chunk).await?;
                if !emit(tx, chunk).await {
                    return Ok(());
                }
                remaining -= take;
            }
            Ok(())
        }
        Framing::Close => {
            let mut buffer = vec![0u8; 16384];
            loop {
                let count = reader.read(&mut buffer).await?;
                if count == 0 {
                    return Ok(());
                }
                if !emit(tx, buffer[..count].to_vec()).await {
                    return Ok(());
                }
            }
        }
    }
}

async fn pump(
    mut reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    framing: Framing,
    tx: BodySender,
) {
    if let Err(error) = pump_inner(&mut reader, framing, &tx).await {
        let _ = tx.send(Err(error)).await;
    }
}

fn streamed_body(
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    framing: Framing,
    mut writer: tokio::net::tcp::OwnedWriteHalf,
) -> axum::body::Body {
    let (tx, rx) = tokio::sync::mpsc::channel(4);
    tokio::spawn(async move {
        pump(reader, framing, tx).await;
        let _ = writer.shutdown().await;
    });
    axum::body::Body::from_stream(RecvStream { rx })
}

impl TcpUpstream {
    async fn connect_write(
        &self,
        request: UpstreamRequest,
        upgrade: bool,
    ) -> io::Result<(
        BufReader<tokio::net::tcp::OwnedReadHalf>,
        tokio::net::tcp::OwnedWriteHalf,
    )> {
        let stream = tokio::net::TcpStream::connect((self.host.as_str(), self.port)).await?;
        let (read_half, mut writer) = stream.into_split();
        let chunked = !upgrade && !request.headers.contains_key(header::CONTENT_LENGTH);
        let mut head: Vec<u8> = Vec::new();
        head.extend_from_slice(
            format!("{} {} HTTP/1.1\r\n", request.method, request.path_and_query).as_bytes(),
        );
        if !request.headers.contains_key(header::HOST) {
            let authority = if self.host.contains(':') {
                format!("[{}]:{}", self.host, self.port)
            } else {
                format!("{}:{}", self.host, self.port)
            };
            head.extend_from_slice(format!("host: {authority}\r\n").as_bytes());
        }
        for (name, value) in &request.headers {
            head.extend_from_slice(name.as_str().as_bytes());
            head.extend_from_slice(b": ");
            head.extend_from_slice(value.as_bytes());
            head.extend_from_slice(b"\r\n");
        }
        if chunked {
            head.extend_from_slice(b"transfer-encoding: chunked\r\n");
        }
        if upgrade {
            head.extend_from_slice(b"\r\n");
        } else {
            head.extend_from_slice(b"connection: close\r\n\r\n");
        }
        writer.write_all(&head).await?;
        let mut body = request.body;
        write_body(&mut writer, &mut body, chunked).await?;
        Ok((BufReader::new(read_half), writer))
    }
}

impl Exchange for TcpUpstream {
    fn call<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
        Box::pin(async move {
            let method = request.method.clone();
            let (mut reader, writer) = self.connect_write(request, false).await?;
            let (status, headers) = read_head(&mut reader).await?;
            if status == StatusCode::SWITCHING_PROTOCOLS {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "upstream upgrade unsupported",
                ));
            }
            let body = streamed_body(reader, framing_of(&method, status, &headers)?, writer);
            Ok(UpstreamResponse {
                status,
                headers,
                body,
            })
        })
    }

    fn call_upgrade<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpgradeResponse>> + Send + 'a>> {
        Box::pin(async move {
            let method = request.method.clone();
            let (mut reader, writer) = self.connect_write(request, true).await?;
            let (status, headers) = read_head(&mut reader).await?;
            if status != StatusCode::SWITCHING_PROTOCOLS {
                let body = streamed_body(reader, framing_of(&method, status, &headers)?, writer);
                return Ok(UpgradeResponse {
                    status,
                    headers,
                    body,
                    stream: None,
                });
            }
            let leftover = reader.buffer().to_vec();
            let read = Box::pin(std::io::Cursor::new(leftover).chain(reader.into_inner()));
            Ok(UpgradeResponse {
                status,
                headers,
                body: axum::body::Body::empty(),
                stream: Some(UpgradeStream {
                    read,
                    write: Box::pin(writer),
                }),
            })
        })
    }
}

struct ForwardState {
    exchange: Arc<dyn Exchange>,
    identity: Option<EdgeIdentity>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn signed_proof(
    state: &ForwardState,
    method: &Method,
    authority: &str,
    path_and_query: &str,
    shape: PublicShape,
    slug: Option<&str>,
    ip: IpAddr,
) -> Option<String> {
    let identity = state.identity.as_ref()?;
    if !identity.activated() {
        return None;
    }
    let signed_shape = match shape {
        PublicShape::Booking => matches!(*method, Method::GET | Method::POST),
        PublicShape::Submission => *method == Method::POST,
        _ => false,
    };
    if !signed_shape {
        return None;
    }
    let holding = holding_for(&exact_host(authority)?)?;
    if slug != Some(holding.slug) {
        return None;
    }
    if !public_native_shape(method, holding, path_and_query) {
        return None;
    }
    Some(
        identity
            .key
            .sign(method.as_str(), authority, path_and_query, ip, now_secs()),
    )
}

fn plain_response(status: StatusCode, headers: &HeaderMap, body: axum::body::Body) -> Response {
    let mut builder = axum::http::Response::builder().status(status);
    for (name, value) in filtered(headers).iter() {
        builder = builder.header(name.clone(), value.clone());
    }
    match builder.body(body) {
        Ok(response) => response,
        Err(_) => bad_gateway(),
    }
}

fn switching_response(headers: &HeaderMap, fallback: Option<HeaderValue>) -> Response {
    let mut builder = axum::http::Response::builder().status(StatusCode::SWITCHING_PROTOCOLS);
    for (name, value) in filtered_upgrade_response(headers, fallback.as_ref()).iter() {
        builder = builder.header(name.clone(), value.clone());
    }
    match builder.body(axum::body::Body::empty()) {
        Ok(response) => response,
        Err(_) => bad_gateway(),
    }
}

async fn forward(State(state): State<Arc<ForwardState>>, mut request: Request) -> Response {
    let method = request.method().clone();
    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| "*".to_owned());
    let peer = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|peer| peer.0.ip());
    let authority = {
        let hosts: Vec<_> = request.headers().get_all(header::HOST).iter().collect();
        match hosts.as_slice() {
            [value] => value.to_str().ok().map(ToOwned::to_owned),
            _ => None,
        }
    };
    let asserted = shape_of(&method, &path_and_query).and_then(|(shape, slug)| {
        let trust = state
            .identity
            .as_ref()
            .is_some_and(|identity| identity.activated());
        let ip = resolve_identity_ip(shape, request.headers(), peer, trust)?;
        let name = shape_ip_header(shape)?;
        let proof = authority.as_deref().and_then(|authority| {
            signed_proof(
                &state,
                &method,
                authority,
                &path_and_query,
                shape,
                slug.as_deref(),
                ip,
            )
        });
        Some((name, ip, proof))
    });
    let upgrade = is_upgrade_request(request.headers());
    let on_upgrade = if upgrade {
        Some(hyper::upgrade::on(&mut request))
    } else {
        None
    };
    let client_upgrade = request.headers().get(header::UPGRADE).cloned();
    let mut headers = if upgrade {
        filtered_upgrade_request(request.headers())
    } else {
        filtered(request.headers())
    };
    if let Some((name, ip, proof)) = asserted {
        headers.insert(
            HeaderName::from_static(name),
            HeaderValue::from_str(&ip.to_string()).expect("validated client IP"),
        );
        if let Some(proof) = proof {
            headers.insert(
                HeaderName::from_static(EDGE_PROOF_HEADER),
                HeaderValue::from_str(&proof).expect("edge proof"),
            );
        }
    }
    let body = if upgrade {
        axum::body::Body::empty()
    } else {
        request.into_body()
    };
    let is_head = method == Method::HEAD;
    let exchange_request = UpstreamRequest {
        method,
        path_and_query,
        headers,
        body,
    };
    if upgrade {
        return match state.exchange.call_upgrade(exchange_request).await {
            Ok(upgraded) => {
                if let Some(upstream) = upgraded.stream {
                    if let Some(on_upgrade) = on_upgrade {
                        tokio::spawn(async move {
                            if let Ok(upgraded) = on_upgrade.await {
                                let (mut client_read, mut client_write) =
                                    tokio::io::split(hyper_util::rt::TokioIo::new(upgraded));
                                let UpgradeStream {
                                    read: mut upstream_read,
                                    write: mut upstream_write,
                                } = upstream;
                                let _ = tokio::try_join!(
                                    async move {
                                        let copied =
                                            tokio::io::copy(&mut client_read, &mut upstream_write)
                                                .await;
                                        let _ = upstream_write.shutdown().await;
                                        copied
                                    },
                                    async move {
                                        let copied =
                                            tokio::io::copy(&mut upstream_read, &mut client_write)
                                                .await;
                                        let _ = client_write.shutdown().await;
                                        copied
                                    },
                                );
                            }
                        });
                    }
                    switching_response(&upgraded.headers, client_upgrade)
                } else {
                    plain_response(upgraded.status, &upgraded.headers, upgraded.body)
                }
            }
            Err(_) => bad_gateway(),
        };
    }
    match state.exchange.call(exchange_request).await {
        Ok(mut upstream) => {
            if is_head {
                upstream.body = axum::body::Body::empty();
            }
            plain_response(upstream.status, &upstream.headers, upstream.body)
        }
        Err(_) => bad_gateway(),
    }
}

fn bad_gateway() -> Response {
    let mut response = (StatusCode::BAD_GATEWAY, "Bad Gateway\n").into_response();
    refusal_headers(&mut response);
    response
}

fn proxy_state(exchange: Arc<dyn Exchange>, identity: Option<EdgeIdentity>) -> Router {
    Router::new()
        .fallback(forward)
        .with_state(Arc::new(ForwardState { exchange, identity }))
        .layer(middleware::from_fn(gate))
}

pub fn proxy(exchange: Arc<dyn Exchange>) -> Router {
    proxy_state(exchange, None)
}

pub fn proxy_with_identity(exchange: Arc<dyn Exchange>, identity: Option<EdgeIdentity>) -> Router {
    proxy_state(exchange, identity)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Native,
    Fallback,
    Rejected,
}

fn has_product_cookie(headers: &HeaderMap) -> bool {
    let mut found = false;
    for value in headers.get_all(header::COOKIE).iter() {
        let Ok(value) = value.to_str() else {
            return false;
        };
        for part in value.split(';') {
            let Some((name, token)) = part.trim().split_once('=') else {
                continue;
            };
            if name != PRODUCT_COOKIE {
                continue;
            }
            let token = token.trim();
            if found
                || token.is_empty()
                || token
                    .chars()
                    .any(|character| character.is_whitespace() || character.is_control())
            {
                return false;
            }
            found = true;
        }
    }
    found
}

fn finance_reports_company_sso_location(
    host: &str,
    method: &Method,
    path_and_query: &str,
    headers: &HeaderMap,
) -> Option<String> {
    if !matches!(*method, Method::GET | Method::HEAD) || has_product_cookie(headers) {
        return None;
    }
    let host = exact_host(host)?;
    let holding = holding_for(&host)?;
    let path = path_and_query.split('?').next()?;
    if !path.starts_with('/') || path.contains('\\') || path.contains("//") {
        return None;
    }
    if !finance_reports_company_page_shape(holding, path) {
        return None;
    }
    let next = sanitize_return(Some(path_and_query));
    Some(sso_start_location(holding, &next))
}

fn finance_sales_receipt_sso_location(
    host: &str,
    method: &Method,
    path_and_query: &str,
    headers: &HeaderMap,
) -> Option<String> {
    if !matches!(*method, Method::GET | Method::HEAD) || has_product_cookie(headers) {
        return None;
    }
    let host = exact_host(host)?;
    let holding = holding_for(&host)?;
    let path = path_and_query.split('?').next()?;
    if !path.starts_with('/') || path.contains('\\') || path.contains("//") {
        return None;
    }
    if !finance_sales_receipt_page_shape(holding, path) {
        return None;
    }
    let next = sanitize_return(Some(path_and_query));
    Some(sso_start_location(holding, &next))
}

fn marketing_landing_sso_location(
    host: &str,
    method: &Method,
    path_and_query: &str,
    headers: &HeaderMap,
) -> Option<String> {
    if !matches!(*method, Method::GET | Method::HEAD) || has_product_cookie(headers) {
        return None;
    }
    let host = exact_host(host)?;
    let holding = holding_for(&host)?;
    let path = path_and_query.split('?').next()?;
    if !path.starts_with('/') || path.contains('\\') || path.contains("//") {
        return None;
    }
    if !marketing_landing_page_shape(holding, path) {
        return None;
    }
    let next = sanitize_return(Some(path_and_query));
    Some(sso_start_location(holding, &next))
}

pub const CATALOG_VERIFY_PATH: &str = "/api/v1/catalog/verify";
pub const SIGN_OUT_PATH: &str = "/api/auth/sign-out";

fn selector_unsafe(path: &str) -> bool {
    let Some(decoded_path) = decoded(path) else {
        return true;
    };
    decoded_path.contains('\\')
        || decoded_path.chars().any(|character| character.is_control())
        || decoded_path
            .split('/')
            .any(|segment| segment == "." || segment == "..")
}

fn public_native_shape(method: &Method, holding: &Holding, path_and_query: &str) -> bool {
    let path = path_and_query.split('?').next().unwrap_or("");
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    let slug_matches = |raw: &str| decoded(raw).is_some_and(|slug| slug == holding.slug);
    match segments.as_slice() {
        ["", "api", "public", "booking", slug, action]
            if matches!(*method, Method::GET | Method::POST)
                && !action.is_empty()
                && slug_matches(slug) =>
        {
            true
        }
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "marketing",
            "public-forms",
            form_id,
            "submissions",
        ] if *method == Method::POST && !form_id.is_empty() && slug_matches(slug) => true,
        [
            "",
            "api",
            "v1",
            "holdings",
            slug,
            "marketing",
            "public-forms",
            form_id,
            "presentation",
        ] if *method == Method::GET && !form_id.is_empty() && slug_matches(slug) => true,
        _ => false,
    }
}

fn learn_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "holdings", slug, "knowledge", "learning"] if *slug == holding.slug => true,
        ["", "holdings", slug, "knowledge", "learning", "courses"] if *slug == holding.slug => {
            true
        }
        ["", "holdings", slug, "knowledge", "learning", "mine"] if *slug == holding.slug => {
            true
        }
        ["", "holdings", slug, "knowledge", "learning", "settings"] if *slug == holding.slug => {
            true
        }
        [
            "",
            "holdings",
            slug,
            "knowledge",
            "learning",
            "settings",
            "learners",
        ] if *slug == holding.slug => true,
        [
            "",
            "holdings",
            slug,
            "knowledge",
            "learning",
            "settings",
            "learners",
            person_id,
        ] if *slug == holding.slug && !person_id.is_empty() => true,
        _ => false,
    }
}

fn finance_reports_company_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "holdings", slug, "finance", "reports", "company"] if *slug == holding.slug => {
            true
        }
        _ => false,
    }
}

fn finance_reports_company_noncanonical(holding: &Holding, path: &str) -> bool {
    let canonical = format!("/holdings/{}/finance/reports/company", holding.slug);
    if path == canonical || !path.contains('%') {
        return false;
    }
    if let Some(decoded_path) = decoded_fully(path) {
        return decoded_path == canonical || normalized(&decoded_path) == canonical;
    }
    let tolerant = decoded_tolerant(path);
    tolerant == canonical.as_bytes()
        || normalized(&String::from_utf8_lossy(&tolerant)) == canonical
}

fn finance_sales_receipt_id_ok(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && segment.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

fn finance_sales_receipt_decoded_shape(holding: &Holding, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    if segments.first() != Some(&"") || segments.get(1) != Some(&"holdings") {
        return false;
    }
    let Some(slug) = segments.get(2) else {
        return false;
    };
    if *slug != holding.slug || !sales_page_slug(slug) {
        return false;
    }
    let mut index = 3;
    if segments.get(index) == Some(&"branches") {
        match segments.get(index + 1) {
            Some(branch) if sales_page_slug(branch) => index += 2,
            _ => return false,
        }
        if segments.get(index) == Some(&"departments") {
            match segments.get(index + 1) {
                Some(department) if sales_page_slug(department) => index += 2,
                _ => return false,
            }
        }
    } else if segments.get(index) == Some(&"departments") {
        match segments.get(index + 1) {
            Some(department) if sales_page_slug(department) => index += 2,
            _ => return false,
        }
    }
    match &segments[index..] {
        ["finance", "documents", "sales", "receipts"] => true,
        ["finance", "documents", "sales", "receipts", id] => finance_sales_receipt_id_ok(id),
        _ => false,
    }
}

fn finance_sales_receipt_page_shape(holding: &Holding, path: &str) -> bool {
    !selector_unsafe(path) && finance_sales_receipt_decoded_shape(holding, path)
}

fn finance_sales_receipt_noncanonical(holding: &Holding, path: &str) -> bool {
    if !path.contains('%') {
        return false;
    }
    if let Some(decoded_path) = decoded_fully(path) {
        return finance_sales_receipt_decoded_shape(holding, &decoded_path)
            || finance_sales_receipt_decoded_shape(holding, &normalized(&decoded_path));
    }
    let tolerant = decoded_tolerant(path);
    let text = String::from_utf8_lossy(&tolerant);
    finance_sales_receipt_decoded_shape(holding, &text)
        || finance_sales_receipt_decoded_shape(holding, &normalized(&text))
}

fn marketing_landing_decoded_shape(holding: &Holding, path: &str) -> bool {
    let segments: Vec<&str> = path.split('/').collect();
    if segments.first() != Some(&"") || segments.get(1) != Some(&"holdings") {
        return false;
    }
    let Some(slug) = segments.get(2) else {
        return false;
    };
    if *slug != holding.slug || !sales_page_slug(slug) {
        return false;
    }
    let mut index = 3;
    if segments.get(index) == Some(&"branches") {
        match segments.get(index + 1) {
            Some(branch) if sales_page_slug(branch) => index += 2,
            _ => return false,
        }
        if segments.get(index) == Some(&"departments") {
            match segments.get(index + 1) {
                Some(department) if sales_page_slug(department) => index += 2,
                _ => return false,
            }
        }
    } else if segments.get(index) == Some(&"departments") {
        match segments.get(index + 1) {
            Some(department) if sales_page_slug(department) => index += 2,
            _ => return false,
        }
    }
    if segments.get(index) == Some(&"@record") {
        index += 1;
    }
    matches!(&segments[index..], ["marketing"] | ["customers-sales", "marketing"])
}

fn marketing_landing_page_shape(holding: &Holding, path: &str) -> bool {
    !selector_unsafe(path) && marketing_landing_decoded_shape(holding, path)
}

fn marketing_landing_noncanonical(holding: &Holding, path: &str) -> bool {
    if !path.contains('%') {
        return false;
    }
    if let Some(decoded_path) = decoded_fully(path) {
        return marketing_landing_decoded_shape(holding, &decoded_path)
            || marketing_landing_decoded_shape(holding, &normalized(&decoded_path));
    }
    let tolerant = decoded_tolerant(path);
    let text = String::from_utf8_lossy(&tolerant);
    marketing_landing_decoded_shape(holding, &text)
        || marketing_landing_decoded_shape(holding, &normalized(&text))
}

fn sales_page_slug(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn sales_page_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.chars().count() <= 200
        && !segment.contains('%')
        && !segment.contains('\\')
        && !segment
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn sales_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.first() != Some(&"") || segments.get(1) != Some(&"holdings") {
        return false;
    }
    let Some(slug) = segments.get(2) else {
        return false;
    };
    if *slug != holding.slug || !sales_page_slug(slug) {
        return false;
    }
    let mut index = 3;
    if segments.get(index) == Some(&"branches") {
        match segments.get(index + 1) {
            Some(branch) if sales_page_slug(branch) => index += 2,
            _ => return false,
        }
        if segments.get(index) == Some(&"departments") {
            match segments.get(index + 1) {
                Some(department) if sales_page_slug(department) => index += 2,
                _ => return false,
            }
        }
    } else if segments.get(index) == Some(&"departments") {
        match segments.get(index + 1) {
            Some(department) if sales_page_slug(department) => index += 2,
            _ => return false,
        }
    }
    if segments.get(index) == Some(&"@record") {
        index += 1;
    }
    match &segments[index..] {
        ["customers-sales", "sales", "documents", "sales", id] => sales_page_id(id),
        ["customers-sales", "sales", "documents", "sales", id, "overview"] => {
            sales_page_id(id)
        }
        _ => false,
    }
}

fn assets_page_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.chars().count() <= 180
        && segment.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

fn assets_maintenance_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "holdings", slug, "services", "assets", "maintenance"]
            if *slug == holding.slug =>
        {
            true
        }
        ["", "holdings", slug, "services", "assets", "maintenance", work_id]
            if *slug == holding.slug && assets_page_id(work_id) =>
        {
            true
        }
        _ => false,
    }
}

fn assets_plans_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.first() != Some(&"") || segments.get(1) != Some(&"holdings") {
        return false;
    }
    let Some(slug) = segments.get(2) else {
        return false;
    };
    if *slug != holding.slug {
        return false;
    }
    let mut index = 3;
    if segments.get(index) == Some(&"branches") {
        match segments.get(index + 1) {
            Some(branch) if sales_page_slug(branch) => index += 2,
            _ => return false,
        }
        if segments.get(index) == Some(&"departments") {
            match segments.get(index + 1) {
                Some(department) if sales_page_slug(department) => index += 2,
                _ => return false,
            }
        }
    } else if segments.get(index) == Some(&"departments") {
        match segments.get(index + 1) {
            Some(department) if sales_page_slug(department) => index += 2,
            _ => return false,
        }
    }
    match &segments[index..] {
        ["services", "assets", "plans"] => true,
        ["services", "assets", "plans", plan_id] => assets_page_id(plan_id),
        _ => false,
    }
}

fn assets_page_shape(holding: &Holding, path: &str) -> bool {
    if assets_maintenance_page_shape(holding, path) {
        return true;
    }
    if assets_plans_page_shape(holding, path) {
        return true;
    }
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "holdings", slug, "services", "assets", "register"] if *slug == holding.slug => {
            true
        }
        ["", "holdings", slug, "services", "assets", "register", asset_id]
            if *slug == holding.slug && assets_page_id(asset_id) =>
        {
            true
        }
        [
            "",
            "holdings",
            slug,
            "services",
            "assets",
            "register",
            asset_id,
            "overview",
        ] if *slug == holding.slug && assets_page_id(asset_id) => true,
        ["", "holdings", slug, "services", "assets", "accounting", asset_id]
            if *slug == holding.slug && assets_page_id(asset_id) =>
        {
            true
        }
        ["", "holdings", slug, "@record", "services", "assets", "register", asset_id]
            if *slug == holding.slug && assets_page_id(asset_id) =>
        {
            true
        }
        [
            "",
            "holdings",
            slug,
            "@record",
            "services",
            "assets",
            "register",
            asset_id,
            "overview",
        ] if *slug == holding.slug && assets_page_id(asset_id) => true,
        _ => false,
    }
}

fn legal_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    let kind_ok = |raw: &str| {
        matches!(
            raw,
            "request"
                | "matter"
                | "contract"
                | "obligation"
                | "compliance"
                | "license"
                | "corporate"
                | "ip"
                | "privacy"
                | "counsel"
                | "template"
                | "rule"
        )
    };
    let section_ok = |raw: &str| matches!(raw, "documents" | "activity");
    let id_ok = |raw: &str| {
        decoded(raw).is_some_and(|id| {
            !id.is_empty()
                && id.chars().count() <= 200
                && id.trim() == id
                && id != "."
                && id != ".."
                && !id.chars().any(|character| {
                    character.is_whitespace()
                        || character.is_control()
                        || character == '/'
                        || character == '\\'
                })
        })
    };
    let scope_ok = |raw: &str| {
        !raw.is_empty()
            && raw.chars().count() <= 200
            && !raw.contains('%')
            && raw != "."
            && raw != ".."
            && raw.trim() == raw
            && !raw.chars().any(|character| character.is_whitespace() || character.is_control())
    };
    match segments.as_slice() {
        ["", "legal", slug, kind, id, section]
            if *slug == holding.slug && kind_ok(kind) && id_ok(id) && section_ok(section) =>
        {
            true
        }
        ["", "holdings", slug, rest @ ..] if *slug == holding.slug => {
            let Some(services_at) = (0..rest.len().saturating_sub(1))
                .find(|&index| rest[index] == "services" && rest[index + 1] == "legal")
            else {
                return false;
            };
            let scope = &rest[..services_at];
            let scope_core: &[&str] = match scope.last() {
                Some(&"@record") => &scope[..scope.len() - 1],
                _ => scope,
            };
            let scope_valid = match scope_core {
                [] => true,
                ["branches", branch] => scope_ok(branch),
                ["departments", department] => scope_ok(department),
                ["branches", branch, "departments", department] => {
                    scope_ok(branch) && scope_ok(department)
                }
                _ => false,
            };
            let tail = &rest[services_at + 2..];
            scope_valid
                && matches!(tail, [kind, id, section] if kind_ok(kind) && id_ok(id) && section_ok(section))
        }
        _ => false,
    }
}

fn customer_portal_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "customer-portal", slug]
            if *slug == holding.slug && *slug != "tickets" && *slug != "enroll" =>
        {
            true
        }
        _ => false,
    }
}

fn apps_page_id(segment: &str) -> bool {
    decoded(segment).is_some_and(|id| {
        !id.is_empty()
            && id != "new"
            && id.trim() == id
            && id != "."
            && id != ".."
            && id.chars().count() <= 180
            && !id.contains('/')
            && !id.contains('\\')
            && !id.contains('%')
            && !id.chars().any(|character| character.is_control() || character.is_whitespace())
    })
}

fn apps_staff_task_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "holdings", slug, "staff-tasks"] if *slug == holding.slug => true,
        ["", "holdings", slug, "staff-tasks", ""] if *slug == holding.slug => true,
        ["", "holdings", slug, "projects-routines", "tasks", id]
            if *slug == holding.slug && apps_page_id(id) =>
        {
            true
        }
        ["", "holdings", slug, "projects-routines", "tasks", id, "overview"]
            if *slug == holding.slug && apps_page_id(id) =>
        {
            true
        }
        _ => false,
    }
}

fn projects_page_project_id(segment: &str) -> bool {
    decoded(segment).is_some_and(|id| {
        id.trim() == id
            && !id.is_empty()
            && id != "."
            && id != ".."
            && id.chars().count() <= 100
            && !id.contains('/')
            && !id.contains('\\')
            && !id
                .chars()
                .any(|character| character.is_control() || character.is_whitespace())
    })
}

fn projects_page_worker_id(segment: &str) -> bool {
    decoded(segment).is_some_and(|id| {
        !id.is_empty()
            && id != "."
            && id != ".."
            && id.len() <= 180
            && id.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
            })
    })
}

fn projects_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    if segments.first() != Some(&"") || segments.get(1) != Some(&"holdings") {
        return false;
    }
    let Some(slug) = segments.get(2) else {
        return false;
    };
    if *slug != holding.slug {
        return false;
    }
    let mut index = 3;
    if segments.get(index) == Some(&"branches") {
        match segments.get(index + 1) {
            Some(branch) if sales_page_slug(branch) => index += 2,
            _ => return false,
        }
        if segments.get(index) == Some(&"departments") {
            match segments.get(index + 1) {
                Some(department) if sales_page_slug(department) => index += 2,
                _ => return false,
            }
        }
    } else if segments.get(index) == Some(&"departments") {
        match segments.get(index + 1) {
            Some(department) if sales_page_slug(department) => index += 2,
            _ => return false,
        }
    }
    if segments.get(index) == Some(&"@record") {
        index += 1;
    }
    if segments.get(index) != Some(&"projects-routines") {
        return false;
    }
    let record_section = |segment: &str| {
        matches!(
            segment,
            "overview" | "tasks" | "structure" | "actuals" | "handoff" | "documents"
        )
    };
    let typed_section =
        |segment: &str| matches!(segment, "wbs" | "milestones" | "members" | "graph");
    match &segments[index + 1..] {
        [] => true,
        ["projects"] => true,
        ["projects", "settings"] => true,
        ["projects", "settings", "workers"] => true,
        ["projects", "settings", "workers", person] => projects_page_worker_id(person),
        ["projects", id] if *id != "settings" && projects_page_project_id(id) => true,
        ["projects", id, section]
            if *id != "settings"
                && projects_page_project_id(id)
                && (record_section(section) || typed_section(section)) =>
        {
            true
        }
        ["projects", id, "tasks", "new"] if *id != "settings" && projects_page_project_id(id) => {
            true
        }
        _ => false,
    }
}

fn support_desk_page_id(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && segment.chars().count() <= 200
        && segment.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

fn support_desk_page_shape(holding: &Holding, path: &str) -> bool {
    if selector_unsafe(path) {
        return false;
    }
    let segments: Vec<&str> = path.split('/').collect();
    match segments.as_slice() {
        ["", "support", slug, "desk", id]
            if *slug == holding.slug && support_desk_page_id(id) =>
        {
            true
        }
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NativePageFamily {
    Finance,
    Learn,
    Sales,
    Assets,
    Legal,
    CustomerPortal,
    AppsStaffTask,
    Projects,
}

fn native_page_family(holding: &Holding, path: &str) -> Option<NativePageFamily> {
    if finance_reports_company_page_shape(holding, path) {
        return Some(NativePageFamily::Finance);
    }
    if learn_page_shape(holding, path) {
        return Some(NativePageFamily::Learn);
    }
    if sales_page_shape(holding, path) {
        return Some(NativePageFamily::Sales);
    }
    if assets_page_shape(holding, path) {
        return Some(NativePageFamily::Assets);
    }
    if legal_page_shape(holding, path) {
        return Some(NativePageFamily::Legal);
    }
    if customer_portal_page_shape(holding, path) {
        return Some(NativePageFamily::CustomerPortal);
    }
    if apps_staff_task_page_shape(holding, path) {
        return Some(NativePageFamily::AppsStaffTask);
    }
    if projects_page_shape(holding, path) {
        return Some(NativePageFamily::Projects);
    }
    None
}

pub fn select_route(host: &str, path_and_query: &str, headers: &HeaderMap) -> Route {
    select_route_with_identity(host, &Method::GET, path_and_query, headers, false)
}

pub fn select_route_with_identity(
    host: &str,
    method: &Method,
    path_and_query: &str,
    headers: &HeaderMap,
    activated: bool,
) -> Route {
    let path = path_and_query.split('?').next().unwrap_or("");
    let host = exact_host(host);
    match native_path(path) {
        NativePath::Exact => {
            return if host.as_deref() == Some(ACCOUNT_HOST)
                && matches!(*method, Method::GET | Method::HEAD)
            {
                Route::Native
            } else {
                Route::Rejected
            };
        }
        NativePath::NearMiss => return Route::Rejected,
        NativePath::Other => {}
    }
    let Some(host) = host else {
        return Route::Fallback;
    };
    if !path.starts_with('/') || path.contains('\\') || path.contains("//") {
        return Route::Fallback;
    }
    if host == ACCOUNT_HOST && path == "/sso/authorize" {
        return if *method == Method::GET {
            Route::Native
        } else {
            Route::Rejected
        };
    }
    let Some(holding) = holding_for(&host) else {
        return Route::Fallback;
    };
    if finance_reports_company_noncanonical(holding, path) {
        return Route::Rejected;
    }
    if finance_sales_receipt_noncanonical(holding, path) {
        return Route::Rejected;
    }
    if marketing_landing_noncanonical(holding, path) {
        return Route::Rejected;
    }
    if activated && public_native_shape(method, holding, path_and_query) {
        return Route::Native;
    }
    if path == CATALOG_VERIFY_PATH {
        return if has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if native_page_family(holding, path) == Some(NativePageFamily::Learn) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if assets_maintenance_page_shape(holding, path) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if assets_plans_page_shape(holding, path) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if support_desk_page_shape(holding, path) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if native_page_family(holding, path) == Some(NativePageFamily::Finance) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if finance_sales_receipt_page_shape(holding, path) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if marketing_landing_page_shape(holding, path) {
        return if matches!(*method, Method::GET | Method::HEAD) && has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if native_page_family(holding, path).is_some() {
        return if has_product_cookie(headers) {
            Route::Native
        } else {
            Route::Fallback
        };
    }
    if *method == Method::POST && path == SIGN_OUT_PATH {
        return Route::Native;
    }
    let mut segments = path.split('/');
    if segments.next() != Some("")
        || segments.next() != Some("api")
        || segments.next() != Some("v1")
        || segments.next() != Some("holdings")
        || segments.next() != Some(holding.slug)
    {
        return Route::Fallback;
    }
    if selector_unsafe(path) {
        return Route::Fallback;
    }
    if has_product_cookie(headers) {
        Route::Native
    } else {
        Route::Fallback
    }
}

pub const WEB_BUNDLES: [&str; 2] = ["/blitz", "/dom"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WebRoute {
    Bundle(&'static str),
    Rejected,
    Legacy,
}

fn decoded_fully(path: &str) -> Option<String> {
    let mut current = path.to_owned();
    for _ in 0..8 {
        let next = decoded(&current)?;
        if next == current {
            return Some(next);
        }
        current = next;
    }
    let next = decoded(&current)?;
    if next == current { Some(current) } else { None }
}

fn decoded_tolerant(path: &str) -> Vec<u8> {
    fn hex_value(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let mut current = path.as_bytes().to_vec();
    for _ in 0..32 {
        let mut next = Vec::with_capacity(current.len());
        let mut index = 0;
        while index < current.len() {
            if current[index] == b'%' && index + 2 < current.len() {
                if let (Some(high), Some(low)) =
                    (hex_value(current[index + 1]), hex_value(current[index + 2]))
                {
                    next.push((high << 4) | low);
                    index += 3;
                    continue;
                }
            }
            next.push(current[index]);
            index += 1;
        }
        if next == current {
            break;
        }
        current = next;
    }
    current
}

fn web_path_unsafe(decoded_path: &str) -> bool {
    if decoded_path.contains('\\') || decoded_path.chars().any(|character| character.is_control()) {
        return true;
    }
    let segments: Vec<&str> = decoded_path.split('/').collect();
    segments.iter().enumerate().any(|(index, segment)| {
        (segment.is_empty()
            && index != 0
            && !(index + 1 == segments.len() && decoded_path.ends_with('/')))
            || *segment == "."
            || *segment == ".."
    })
}

fn web_route_inner(path_and_query: &str) -> WebRoute {
    let path = path_and_query.split('?').next().unwrap_or("");
    if !path.starts_with('/') {
        return WebRoute::Legacy;
    }
    let mut segments = path.split('/');
    if segments.next() != Some("") {
        return WebRoute::Legacy;
    }
    let bundle = segments.next().unwrap_or("");
    let prefix = WEB_BUNDLES.iter().copied().find(|candidate| {
        candidate
            .strip_prefix('/')
            .is_some_and(|name| name == bundle)
    });
    let Some(decoded_path) = decoded_fully(path) else {
        return if prefix.is_some() {
            WebRoute::Rejected
        } else {
            WebRoute::Legacy
        };
    };
    match prefix {
        Some(prefix) => {
            let mut decoded_segments = decoded_path.split('/');
            if decoded_segments.next() != Some("")
                || decoded_segments.next() != Some(bundle)
                || web_path_unsafe(&decoded_path)
            {
                WebRoute::Rejected
            } else {
                WebRoute::Bundle(prefix)
            }
        }
        None => {
            let decoded_bundle = decoded_path.split('/').nth(1).unwrap_or("");
            let encoded_claim = WEB_BUNDLES.iter().any(|candidate| {
                candidate
                    .strip_prefix('/')
                    .is_some_and(|name| name == decoded_bundle)
            });
            if encoded_claim && web_path_unsafe(&decoded_path) {
                WebRoute::Rejected
            } else {
                WebRoute::Legacy
            }
        }
    }
}

pub fn select_web_route(host: &str, path_and_query: &str) -> WebRoute {
    let Some(host) = exact_host(host) else {
        return WebRoute::Legacy;
    };
    if holding_for(&host).is_none() {
        return WebRoute::Legacy;
    }
    web_route_inner(path_and_query)
}

pub const ACCOUNT_RECOVERY_PATHS: [&str; 3] = ["/forgot-password", "/reset-password", "/login"];
pub const ACCOUNT_RECOVERY_BUNDLE: &str = "/dom";

fn account_recovery_canonical_location(path_and_query: &str) -> Option<String> {
    if path_and_query.contains('#')
        || path_and_query
            .chars()
            .any(|character| !('\u{21}'..='\u{7e}').contains(&character))
    {
        return None;
    }
    let (path, query) = match path_and_query.split_once('?') {
        Some((path, query)) => (path, format!("?{query}")),
        None => (path_and_query, String::new()),
    };
    for bundle in WEB_BUNDLES {
        if let Some(bare) = path.strip_prefix(bundle) {
            if ACCOUNT_RECOVERY_PATHS.contains(&bare) {
                return Some(format!("{ACCOUNT_ORIGIN}{bare}{query}"));
            }
        }
    }
    None
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AccountRecoveryRoute {
    Page,
    CanonicalRedirect,
    Asset(&'static str),
    Rejected,
    Legacy,
}

pub fn select_account_recovery_route(host: &str, path_and_query: &str) -> AccountRecoveryRoute {
    let Some(host) = exact_host(host) else {
        return AccountRecoveryRoute::Legacy;
    };
    if host != ACCOUNT_HOST {
        return AccountRecoveryRoute::Legacy;
    }
    let path = path_and_query.split('?').next().unwrap_or("");
    if ACCOUNT_RECOVERY_PATHS.contains(&path) {
        return AccountRecoveryRoute::Page;
    }
    match native_path(path) {
        NativePath::NearMiss => return AccountRecoveryRoute::Rejected,
        NativePath::Exact | NativePath::Other => {}
    }
    if ACCOUNT_RECOVERY_PATHS
        .iter()
        .any(|candidate| path.starts_with(candidate))
    {
        return AccountRecoveryRoute::Rejected;
    }
    if let Some(decoded_path) = decoded_fully(path) {
        if ACCOUNT_RECOVERY_PATHS.contains(&decoded_path.as_str())
            || ACCOUNT_RECOVERY_PATHS
                .iter()
                .any(|candidate| decoded_path.starts_with(&format!("{candidate}/")))
        {
            return AccountRecoveryRoute::Rejected;
        }
    } else {
        let tolerant = decoded_tolerant(path);
        if ACCOUNT_RECOVERY_PATHS
            .iter()
            .any(|candidate| tolerant.starts_with(candidate.as_bytes()))
        {
            return AccountRecoveryRoute::Rejected;
        }
    }
    if account_recovery_canonical_location(path_and_query).is_some() {
        return AccountRecoveryRoute::CanonicalRedirect;
    }
    let head = path_and_query.split(['?', '#']).next().unwrap_or("");
    if WEB_BUNDLES.iter().any(|bundle| {
        ACCOUNT_RECOVERY_PATHS
            .iter()
            .any(|bare| head == format!("{bundle}{bare}"))
    }) {
        return AccountRecoveryRoute::Rejected;
    }
    match web_route_inner(path_and_query) {
        WebRoute::Bundle(prefix) => AccountRecoveryRoute::Asset(prefix),
        WebRoute::Rejected => AccountRecoveryRoute::Rejected,
        WebRoute::Legacy => AccountRecoveryRoute::Legacy,
    }
}

fn web_target(path_and_query: &str, prefix: &str) -> String {
    let (path, query) = match path_and_query.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (path_and_query, None),
    };
    let last = path.rsplit('/').next().unwrap_or("");
    let asset = last
        .rsplit_once('.')
        .is_some_and(|(name, extension)| !name.is_empty() && !extension.is_empty());
    if asset {
        return path_and_query.to_owned();
    }
    match query {
        Some(query) => format!("{prefix}/index.html?{query}"),
        None => format!("{prefix}/index.html"),
    }
}

fn scrub_web_target(path_and_query: &str) -> String {
    let Some((path, query)) = path_and_query.split_once('?') else {
        return path_and_query.to_owned();
    };
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or(pair);
            let decoded_name = decoded(name).unwrap_or_else(|| name.to_owned());
            !decoded_name.eq_ignore_ascii_case("token")
                && !decoded_name.eq_ignore_ascii_case("error")
        })
        .collect();
    if kept.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", kept.join("&"))
    }
}

fn web_content_type(path: &str) -> Option<&'static str> {
    let path = path.split('?').next()?;
    let last = path.rsplit('/').next()?;
    let (_, extension) = last.rsplit_once('.')?;
    if extension.is_empty() {
        return None;
    }
    match extension.to_ascii_lowercase().as_str() {
        "css" => Some("text/css; charset=utf-8"),
        "gif" => Some("image/gif"),
        "html" => Some("text/html; charset=utf-8"),
        "ico" => Some("image/x-icon"),
        "jpeg" | "jpg" => Some("image/jpeg"),
        "js" | "mjs" => Some("text/javascript; charset=utf-8"),
        "json" => Some("application/json"),
        "png" => Some("image/png"),
        "svg" => Some("image/svg+xml"),
        "txt" => Some("text/plain; charset=utf-8"),
        "wasm" => Some("application/wasm"),
        "woff2" => Some("font/woff2"),
        _ => None,
    }
}

fn web_no_cache(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or("");
    if path.ends_with("/index.html") {
        return true;
    }
    let last = path.rsplit('/').next().unwrap_or("");
    let extension = last
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase());
    matches!(extension.as_deref(), Some("js" | "mjs" | "wasm"))
}

fn web_refused(method: &Method) -> UpstreamResponse {
    let mut response = StatusCode::NOT_FOUND.into_response();
    refusal_headers(&mut response);
    UpstreamResponse {
        status: StatusCode::NOT_FOUND,
        headers: response.headers().clone(),
        body: axum::body::Body::from(if *method == Method::HEAD {
            Vec::new()
        } else {
            b"Not Found\n".to_vec()
        }),
    }
}

fn web_scrubbed(mut request: UpstreamRequest, prefix: &str) -> UpstreamRequest {
    request.path_and_query = scrub_web_target(&web_target(&request.path_and_query, prefix));
    request.headers.remove(header::COOKIE);
    request.headers.remove(header::AUTHORIZATION);
    request
        .headers
        .remove(HeaderName::from_static("x-erpx-context-proof"));
    request
        .headers
        .remove(HeaderName::from_static(EDGE_PROOF_HEADER));
    request
        .headers
        .remove(HeaderName::from_static(CF_CONNECTING_IP));
    request
        .headers
        .remove(HeaderName::from_static(PUBLIC_IP_HEADER));
    request.headers.remove(header::REFERER);
    request
}

pub struct Cutover {
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    web: Option<Arc<dyn Exchange>>,
    account_recovery: bool,
    identity: Option<EdgeIdentity>,
}

impl Cutover {
    pub fn new(native: Arc<dyn Exchange>, fallback: Arc<dyn Exchange>) -> Self {
        Self {
            native,
            fallback,
            web: None,
            account_recovery: false,
            identity: None,
        }
    }

    pub fn new_with_web(
        native: Arc<dyn Exchange>,
        fallback: Arc<dyn Exchange>,
        web: Arc<dyn Exchange>,
    ) -> Self {
        Self {
            native,
            fallback,
            web: Some(web),
            account_recovery: false,
            identity: None,
        }
    }

    pub fn new_with_web_recovery(
        native: Arc<dyn Exchange>,
        fallback: Arc<dyn Exchange>,
        web: Arc<dyn Exchange>,
    ) -> Self {
        Self {
            native,
            fallback,
            web: Some(web),
            account_recovery: true,
            identity: None,
        }
    }

    pub fn with_edge_identity(mut self, identity: Option<EdgeIdentity>) -> Self {
        self.identity = identity;
        self
    }

    async fn serve_web(
        &self,
        mut request: UpstreamRequest,
        prefix: &str,
        recovery_page: bool,
    ) -> io::Result<UpstreamResponse> {
        let Some(web) = &self.web else {
            return self.fallback.call(request).await;
        };
        if !matches!(request.method, Method::GET | Method::HEAD) {
            return Ok(web_refused(&request.method));
        }
        request = web_scrubbed(request, prefix);
        let target = request.path_and_query.clone();
        let content_type = web_content_type(&target);
        let no_cache = web_no_cache(&target);
        let mut upstream = web.call(request).await?;
        upstream.headers.remove(header::SET_COOKIE);
        if upstream.status.is_success() {
            if let Some(content_type) = content_type {
                upstream
                    .headers
                    .insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
            }
            if no_cache {
                upstream
                    .headers
                    .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            }
        }
        if recovery_page {
            upstream.headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            upstream.headers.insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            upstream.headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
        }
        Ok(upstream)
    }

    async fn dispatch(&self, host: &str, request: UpstreamRequest) -> io::Result<UpstreamResponse> {
        match select_web_route(host, &request.path_and_query) {
            WebRoute::Rejected => Ok(web_refused(&request.method)),
            WebRoute::Bundle(prefix) => match &self.web {
                None => self.fallback.call(request).await,
                Some(_) => self.serve_web(request, prefix, false).await,
            },
            WebRoute::Legacy => {
                if let Some(location) = finance_reports_company_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location));
                }
                if let Some(location) = finance_sales_receipt_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location));
                }
                if let Some(location) = marketing_landing_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location));
                }
                let route = select_route_with_identity(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                    self.identity
                        .as_ref()
                        .is_some_and(|identity| identity.activated()),
                );
                match route {
                    Route::Native => self.native.call(request).await,
                    Route::Fallback => self.fallback.call(request).await,
                    Route::Rejected => Ok(web_refused(&request.method)),
                }
            }
        }
    }

    async fn dispatch_upgrade(
        &self,
        host: &str,
        request: UpstreamRequest,
    ) -> io::Result<UpgradeResponse> {
        match select_web_route(host, &request.path_and_query) {
            WebRoute::Rejected => Ok(web_refused(&request.method).into()),
            WebRoute::Bundle(prefix) => match &self.web {
                None => self.fallback.call_upgrade(request).await,
                Some(web) => {
                    if !matches!(request.method, Method::GET | Method::HEAD) {
                        return Ok(web_refused(&request.method).into());
                    }
                    web.call_upgrade(web_scrubbed(request, prefix)).await
                }
            },
            WebRoute::Legacy => {
                if let Some(location) = finance_reports_company_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location).into());
                }
                if let Some(location) = finance_sales_receipt_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location).into());
                }
                if let Some(location) = marketing_landing_sso_location(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                ) {
                    return Ok(sso_redirect_response(&location).into());
                }
                let route = select_route_with_identity(
                    host,
                    &request.method,
                    &request.path_and_query,
                    &request.headers,
                    self.identity
                        .as_ref()
                        .is_some_and(|identity| identity.activated()),
                );
                match route {
                    Route::Native => self.native.call_upgrade(request).await,
                    Route::Fallback => self.fallback.call_upgrade(request).await,
                    Route::Rejected => Ok(web_refused(&request.method).into()),
                }
            }
        }
    }
}

impl Exchange for Cutover {
    fn call<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
        Box::pin(async move {
            let host_count = request.headers.get_all(header::HOST).iter().count();
            let host = if host_count == 1 {
                request
                    .headers
                    .get(header::HOST)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("")
                    .to_owned()
            } else {
                String::new()
            };
            if self.account_recovery && self.web.is_some() {
                match select_account_recovery_route(&host, &request.path_and_query) {
                    AccountRecoveryRoute::Page => {
                        self.serve_web(request, ACCOUNT_RECOVERY_BUNDLE, true).await
                    }
                    AccountRecoveryRoute::CanonicalRedirect
                        if matches!(request.method, Method::GET | Method::HEAD) =>
                    {
                        match account_recovery_canonical_location(&request.path_and_query) {
                            Some(location) => Ok(recovery_redirect_response(&location)),
                            None => Ok(web_refused(&request.method)),
                        }
                    }
                    AccountRecoveryRoute::CanonicalRedirect => {
                        Ok(web_refused(&request.method))
                    }
                    AccountRecoveryRoute::Asset(prefix) => {
                        self.serve_web(request, prefix, false).await
                    }
                    AccountRecoveryRoute::Rejected => Ok(web_refused(&request.method)),
                    AccountRecoveryRoute::Legacy => self.dispatch(&host, request).await,
                }
            } else {
                self.dispatch(&host, request).await
            }
        })
    }

    fn call_upgrade<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpgradeResponse>> + Send + 'a>> {
        Box::pin(async move {
            let host_count = request.headers.get_all(header::HOST).iter().count();
            let host = if host_count == 1 {
                request
                    .headers
                    .get(header::HOST)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("")
                    .to_owned()
            } else {
                String::new()
            };
            if self.account_recovery && self.web.is_some() {
                match select_account_recovery_route(&host, &request.path_and_query) {
                    AccountRecoveryRoute::Page => {
                        if !matches!(request.method, Method::GET | Method::HEAD) {
                            return Ok(web_refused(&request.method).into());
                        }
                        let web = self.web.clone().expect("checked above");
                        let mut upgraded = web
                            .call_upgrade(web_scrubbed(request, ACCOUNT_RECOVERY_BUNDLE))
                            .await?;
                        if upgraded.stream.is_none() {
                            upgraded.headers.insert(
                                header::CACHE_CONTROL,
                                HeaderValue::from_static("private, no-store"),
                            );
                            upgraded.headers.insert(
                                header::REFERRER_POLICY,
                                HeaderValue::from_static("no-referrer"),
                            );
                            upgraded.headers.insert(
                                header::X_CONTENT_TYPE_OPTIONS,
                                HeaderValue::from_static("nosniff"),
                            );
                        }
                        Ok(upgraded)
                    }
                    AccountRecoveryRoute::CanonicalRedirect
                        if matches!(request.method, Method::GET | Method::HEAD) =>
                    {
                        match account_recovery_canonical_location(&request.path_and_query) {
                            Some(location) => Ok(recovery_redirect_response(&location).into()),
                            None => Ok(web_refused(&request.method).into()),
                        }
                    }
                    AccountRecoveryRoute::CanonicalRedirect => {
                        Ok(web_refused(&request.method).into())
                    }
                    AccountRecoveryRoute::Asset(prefix) => {
                        if !matches!(request.method, Method::GET | Method::HEAD) {
                            return Ok(web_refused(&request.method).into());
                        }
                        let web = self.web.clone().expect("checked above");
                        web.call_upgrade(web_scrubbed(request, prefix)).await
                    }
                    AccountRecoveryRoute::Rejected => Ok(web_refused(&request.method).into()),
                    AccountRecoveryRoute::Legacy => self.dispatch_upgrade(&host, request).await,
                }
            } else {
                self.dispatch_upgrade(&host, request).await
            }
        })
    }
}

fn proxy_cutover_router(cutover: Cutover, identity: Option<EdgeIdentity>) -> Router {
    proxy_state(Arc::new(cutover), identity)
}

pub fn proxy_cutover(native: Arc<dyn Exchange>, fallback: Arc<dyn Exchange>) -> Router {
    proxy_cutover_with_identity(native, fallback, None)
}

pub fn proxy_cutover_with_identity(
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    identity: Option<EdgeIdentity>,
) -> Router {
    let cutover = Cutover::new(native, fallback).with_edge_identity(identity.clone());
    proxy_cutover_router(cutover, identity)
}

pub fn proxy_cutover_web(
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    web: Arc<dyn Exchange>,
) -> Router {
    proxy_cutover_web_with_identity(native, fallback, web, None)
}

pub fn proxy_cutover_web_with_identity(
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    web: Arc<dyn Exchange>,
    identity: Option<EdgeIdentity>,
) -> Router {
    let cutover = Cutover::new_with_web(native, fallback, web).with_edge_identity(identity.clone());
    proxy_cutover_router(cutover, identity)
}

pub fn proxy_cutover_web_recovery(
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    web: Arc<dyn Exchange>,
) -> Router {
    proxy_cutover_web_recovery_with_identity(native, fallback, web, None)
}

pub fn proxy_cutover_web_recovery_with_identity(
    native: Arc<dyn Exchange>,
    fallback: Arc<dyn Exchange>,
    web: Arc<dyn Exchange>,
    identity: Option<EdgeIdentity>,
) -> Router {
    let cutover =
        Cutover::new_with_web_recovery(native, fallback, web).with_edge_identity(identity.clone());
    proxy_cutover_router(cutover, identity)
}

pub fn router(upstream: Router) -> Router {
    upstream.layer(middleware::from_fn(gate))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        extract::Query,
        http::{HeaderMap, Request as HttpRequest},
        routing::get,
    };
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tower::ServiceExt;

    async fn echo_next(Query(query): Query<HashMap<String, String>>) -> String {
        query.get("next").cloned().unwrap_or_default()
    }

    fn upstream() -> Router {
        router(
            Router::new()
                .route("/", get(|| async { "upstream" }))
                .route("/api/health", get(|| async { "upstream" }))
                .route("/sso/start", get(echo_next)),
        )
    }

    async fn call(method: Method, host: &str, uri: &str) -> (StatusCode, HeaderMap, String) {
        let request = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = upstream().oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[test]
    fn exact_hosts_only() {
        for holding in &HOLDINGS {
            assert_eq!(
                decide(holding.host, Method::GET, "/", None),
                Decision::ForwardHolding(holding)
            );
            assert_eq!(
                decide(
                    &format!(
                        "{holding_host}:443",
                        holding_host = holding.host.to_uppercase()
                    ),
                    Method::GET,
                    "/",
                    None
                ),
                Decision::ForwardHolding(holding)
            );
        }
        for host in [
            "acme.jesadakorn.com.",
            "sub.acme.jesadakorn.com",
            "acme.jesadakorn.com:8443",
            "acme.jesadakorn.com@evil.test",
            "erpx-internal.jesadakorn.com",
            "admin.erpx.com",
            "",
        ] {
            assert_eq!(
                decide(host, Method::GET, "/", None),
                Decision::GenericNotFound,
                "{host}"
            );
        }
    }

    #[test]
    fn retired_console_is_generic_except_health() {
        for method in [Method::GET, Method::HEAD] {
            for path in ["/api/health", "/api/ready"] {
                assert_eq!(
                    decide(RETIRED_CONSOLE_HOST, method.clone(), path, None),
                    Decision::ConsoleHealth
                );
            }
        }
        for (method, path) in [
            (Method::POST, "/api/health"),
            (Method::GET, "/"),
            (Method::GET, "/login"),
            (Method::GET, "/api/health/extra"),
        ] {
            assert_eq!(
                decide(RETIRED_CONSOLE_HOST, method, path, None),
                Decision::GenericNotFound
            );
        }
    }

    #[test]
    fn sso_paths_are_bound_to_their_host() {
        let holding = &HOLDINGS[0];
        assert_eq!(
            decide(ACCOUNT_HOST, Method::GET, "/sso/authorize", None),
            Decision::ForwardAccount
        );
        for (host, path) in [
            (ACCOUNT_HOST, "/sso/start"),
            (ACCOUNT_HOST, "/sso/callback"),
            (holding.host, "/sso/authorize"),
            ("evil.test", "/sso/start"),
        ] {
            assert_eq!(
                decide(host, Method::GET, path, None),
                Decision::GenericNotFound,
                "{host} {path}"
            );
        }
        assert_eq!(
            decide(holding.host, Method::GET, "/sso/callback", None),
            Decision::ForwardHolding(holding)
        );
    }

    #[test]
    fn account_sso_authorize_selects_native_get_only() {
        let unauthed = cookie_headers(&[]);
        assert_eq!(
            select_route_with_identity(
                ACCOUNT_HOST,
                &Method::GET,
                "/sso/authorize?transaction=t1",
                &unauthed,
                false,
            ),
            Route::Native
        );
        for method in [Method::HEAD, Method::POST, Method::PUT, Method::DELETE] {
            assert_eq!(
                select_route_with_identity(
                    ACCOUNT_HOST,
                    &method,
                    "/sso/authorize",
                    &unauthed,
                    false,
                ),
                Route::Rejected,
                "{method}"
            );
        }
        assert_eq!(
            select_route_with_identity(
                HOLDINGS[0].host,
                &Method::GET,
                "/sso/authorize",
                &unauthed,
                false,
            ),
            Route::Fallback
        );
        assert_eq!(
            select_route_with_identity(
                ACCOUNT_HOST,
                &Method::GET,
                "/sso/authorize/",
                &unauthed,
                false,
            ),
            Route::Fallback
        );
    }

    #[test]
    fn login_redirect_validates_next() {
        let holding = &HOLDINGS[0];
        assert_eq!(
            decide(
                holding.host,
                Method::GET,
                "/login",
                Some("/holdings/acme/finance?status=paid&code=x&state=y&token=z"),
            ),
            Decision::SsoLoginRedirect {
                location: "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%3Fstatus%3Dpaid".into(),
            }
        );
        for next in [
            "//evil.test/x",
            "/%2fevil.test",
            "/sso/start",
            "/api/auth/login",
            "https://evil.test/",
            "\\/evil.test",
        ] {
            assert_eq!(
                decide(holding.host, Method::GET, "/login", Some(next)),
                Decision::SsoLoginRedirect {
                    location: "https://acme.jesadakorn.com/sso/start?next=%2F".into(),
                },
                "{next}"
            );
        }
        assert_eq!(
            decide(holding.host, Method::POST, "/login", None),
            Decision::MethodNotAllowed
        );
    }

    #[test]
    fn sso_start_carries_only_sanitized_next() {
        assert_eq!(
            decide(
                HOLDINGS[1].host,
                Method::GET,
                "/sso/start",
                Some("/holdings/northstar/home?session_token=x&_rsc=y&page=2"),
            ),
            Decision::ForwardSsoStart {
                holding: &HOLDINGS[1],
                next: "/holdings/northstar/home?page=2".into(),
            }
        );
        assert_eq!(sanitize_return(None), "/");
        assert_eq!(sanitize_return(Some("")), "/");
    }

    #[test]
    fn sso_start_rejects_unsafe_methods_on_holding_hosts() {
        let holding = &HOLDINGS[0];
        for method in [Method::GET, Method::HEAD] {
            assert_eq!(
                decide(
                    holding.host,
                    method.clone(),
                    "/sso/start",
                    Some("//evil.test/x"),
                ),
                Decision::ForwardSsoStart {
                    holding,
                    next: "/".into(),
                },
                "{method}"
            );
        }
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
            Method::TRACE,
        ] {
            assert_eq!(
                decide(holding.host, method.clone(), "/sso/start", None),
                Decision::MethodNotAllowed,
                "{method}"
            );
        }
        for (host, method) in [
            (ACCOUNT_HOST, Method::GET),
            (ACCOUNT_HOST, Method::HEAD),
            (ACCOUNT_HOST, Method::POST),
            ("evil.test", Method::GET),
            ("evil.test", Method::POST),
        ] {
            assert_eq!(
                decide(host, method.clone(), "/sso/start", None),
                Decision::GenericNotFound,
                "{host} {method}"
            );
        }
    }

    #[test]
    fn account_native_paths_are_bound_to_the_account_host() {
        for path in ACCOUNT_NATIVE_PATHS {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    decide(ACCOUNT_HOST, method.clone(), path, None),
                    Decision::ForwardAccount,
                    "{method} {path}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
                Method::TRACE,
            ] {
                assert_eq!(
                    decide(ACCOUNT_HOST, method.clone(), path, None),
                    Decision::MethodNotAllowed,
                    "{method} {path}"
                );
            }
            for host in [HOLDINGS[0].host, RETIRED_CONSOLE_HOST, "unknown.test"] {
                assert_eq!(
                    decide(host, Method::GET, path, None),
                    Decision::GenericNotFound,
                    "{host} {path}"
                );
            }
        }
        for path in [
            "/%61ccount/device-return",
            "/account/device-return/",
            "/account/device-return/extra",
            "/account/device-returnx",
            "/account//device-return",
            "/account/%64evice-return",
            "/account%2fdevice-return",
            "/account/./device-return",
            "/account/launch/",
            "/account/launch/%2e%2e/secret",
            "/account/launch%zz",
            "/account\\device-return",
        ] {
            for host in [ACCOUNT_HOST, HOLDINGS[0].host] {
                assert_eq!(
                    decide(host, Method::GET, path, None),
                    Decision::GenericNotFound,
                    "{host} {path}"
                );
            }
        }
        assert_eq!(
            decide(ACCOUNT_HOST, Method::GET, "/account", None),
            Decision::ForwardAccount
        );
        assert_eq!(
            decide(HOLDINGS[0].host, Method::GET, "/account", None),
            Decision::ForwardHolding(&HOLDINGS[0])
        );
    }

    #[tokio::test]
    async fn router_forwards_registered_and_refuses_retired() {
        let (status, _, body) = call(Method::GET, "acme.jesadakorn.com", "/").await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "upstream"));

        let (status, headers, body) = call(Method::GET, RETIRED_CONSOLE_HOST, "/").await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        assert_eq!(
            headers["x-robots-tag"].to_str().unwrap(),
            "noindex, nofollow"
        );
        assert!(
            headers[header::CONTENT_SECURITY_POLICY]
                .to_str()
                .unwrap()
                .contains("default-src 'none'")
        );

        let (status, _, body) = call(Method::GET, RETIRED_CONSOLE_HOST, "/api/health").await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "upstream"));

        let (status, _, body) = call(Method::GET, "unknown.test", "/").await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
    }

    #[tokio::test]
    async fn router_login_and_sso_start() {
        let (status, headers, _) = call(
            Method::GET,
            "northstar.jesadakorn.com",
            "/login?next=%2Fholdings%2Fnorthstar%2Fhome%3Fcode%3Dx",
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers[header::LOCATION].to_str().unwrap(),
            "https://northstar.jesadakorn.com/sso/start?next=%2Fholdings%2Fnorthstar%2Fhome"
        );

        let (status, _, body) = call(
            Method::GET,
            "northstar.jesadakorn.com",
            "/sso/start?next=%2F%2fevil.test%2Fx",
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "/"));

        let (status, headers, body) = call(
            Method::POST,
            "northstar.jesadakorn.com",
            "/sso/start?next=%2Fholdings%2Fnorthstar%2Fhome",
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n")
        );
        assert_eq!(
            headers[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store"
        );
        assert_eq!(headers[header::ALLOW].to_str().unwrap(), "GET, HEAD");
        let (status, headers, _) = call(
            Method::POST,
            "northstar.jesadakorn.com",
            "/login?next=%2Fholdings%2Fnorthstar%2Fhome",
        )
        .await;
        assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
        assert_eq!(headers[header::ALLOW].to_str().unwrap(), "GET");
    }

    async fn echo(request: axum::extract::Request) -> Response {
        let uri = request.uri().to_string();
        let status = if uri.contains("status=500") {
            StatusCode::INTERNAL_SERVER_ERROR
        } else if uri.contains("status=201") {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        };
        let mut echoed = HeaderMap::new();
        for name in [
            "host",
            "cookie",
            "origin",
            "idempotency-key",
            "x-e2e",
            "x-hop",
            "connection",
            "keep-alive",
            "proxy-authorization",
            "upgrade",
        ] {
            let value = request
                .headers()
                .get(name)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("-");
            echoed.insert(
                HeaderName::from_bytes(format!("x-echo-{name}").as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        echoed.insert(
            header::SET_COOKIE,
            HeaderValue::from_static("session=abc; Path=/"),
        );
        if uri.contains("status=500") {
            echoed.insert(header::CONNECTION, HeaderValue::from_static("x-resp-hop"));
            echoed.insert(
                HeaderName::from_static("x-resp-hop"),
                HeaderValue::from_static("1"),
            );
        }
        let bytes = axum::body::to_bytes(request.into_body(), usize::MAX)
            .await
            .unwrap();
        let mut response = (status, bytes).into_response();
        response.headers_mut().extend(echoed);
        response
    }

    struct Echo {
        inner: Router,
        calls: Arc<AtomicUsize>,
    }

    impl Exchange for Echo {
        fn call<'a>(
            &'a self,
            request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                let mut builder = HttpRequest::builder()
                    .method(request.method)
                    .uri(request.path_and_query);
                for (name, value) in &request.headers {
                    builder = builder.header(name.clone(), value.clone());
                }
                let http_request = builder.body(request.body).map_err(io::Error::other)?;
                let response = self
                    .inner
                    .clone()
                    .oneshot(http_request)
                    .await
                    .map_err(io::Error::other)?;
                let status = response.status();
                let headers = response.headers().clone();
                let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                    .await
                    .map_err(io::Error::other)?;
                Ok(UpstreamResponse {
                    status,
                    headers,
                    body: axum::body::Body::from(bytes.to_vec()),
                })
            })
        }
    }

    struct Down;

    impl Exchange for Down {
        fn call<'a>(
            &'a self,
            _request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move { Err(io::Error::other("down")) })
        }
    }

    fn proxied() -> (Router, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        let echo = Echo {
            inner: Router::new().fallback(echo),
            calls: calls.clone(),
        };
        (proxy(Arc::new(echo)), calls)
    }

    async fn call_proxy(
        router: Router,
        method: Method,
        host: &str,
        uri: &str,
        body: &'static str,
    ) -> (StatusCode, HeaderMap, String) {
        let request = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host)
            .header(header::COOKIE, "session=abc")
            .header(header::ORIGIN, "https://acme.jesadakorn.com")
            .header("idempotency-key", "cmd-12345678")
            .header("x-e2e", "yes")
            .header(header::CONNECTION, "x-hop, keep-alive")
            .header("x-hop", "1")
            .header(HeaderName::from_static("keep-alive"), "timeout=5")
            .header("proxy-authorization", "Basic x")
            .header(header::UPGRADE, "h2c")
            .header(header::CONTENT_TYPE, "text/plain")
            .body(axum::body::Body::from(body))
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[test]
    fn upstream_validation() {
        assert_eq!(
            TcpUpstream::parse("http://127.0.0.1:4321").unwrap(),
            TcpUpstream {
                host: "127.0.0.1".into(),
                port: 4321,
            }
        );
        assert_eq!(
            TcpUpstream::parse("http://localhost:4321/").unwrap().host,
            "localhost"
        );
        assert_eq!(TcpUpstream::parse("http://[::1]:4321").unwrap().host, "::1");
        assert_eq!(TcpUpstream::parse("http://127.0.0.1").unwrap().port, 80);
        for raw in [
            "https://127.0.0.1:4321",
            "http://192.168.1.1:4321",
            "http://example.com:4321",
            "http://127.0.0.1:4321/api",
            "http://127.0.0.1:4321/?x=1",
            "http://127.0.0.1:4321/#frag",
            "http://user@127.0.0.1:4321",
            "http://user:pass@127.0.0.1:4321",
            "127.0.0.1:4321",
            "",
        ] {
            assert!(TcpUpstream::parse(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn filtered_strips_hop_by_hop_only() {
        let mut headers = HeaderMap::new();
        headers.insert(header::CONNECTION, HeaderValue::from_static("x-hop"));
        headers.insert(
            HeaderName::from_static("x-hop"),
            HeaderValue::from_static("1"),
        );
        headers.insert(header::COOKIE, HeaderValue::from_static("session=abc"));
        headers.insert(
            HeaderName::from_static("idempotency-key"),
            HeaderValue::from_static("cmd-12345678"),
        );
        let result = filtered(&headers);
        assert!(!result.contains_key("x-hop"));
        assert!(!result.contains_key(header::CONNECTION));
        assert_eq!(result[header::COOKIE].to_str().unwrap(), "session=abc");
        assert_eq!(result["idempotency-key"].to_str().unwrap(), "cmd-12345678");
    }

    #[tokio::test]
    async fn proxy_preserves_end_to_end_and_strips_hop_by_hop() {
        let (router, calls) = proxied();
        let (status, headers, body) = call_proxy(
            router,
            Method::POST,
            "acme.jesadakorn.com",
            "/echo?status=201",
            "payload",
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(body, "payload");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        for (name, expected) in [
            ("x-echo-host", "acme.jesadakorn.com"),
            ("x-echo-cookie", "session=abc"),
            ("x-echo-origin", "https://acme.jesadakorn.com"),
            ("x-echo-idempotency-key", "cmd-12345678"),
            ("x-echo-x-e2e", "yes"),
        ] {
            assert_eq!(headers[name].to_str().unwrap(), expected, "{name}");
        }
        for name in [
            "x-echo-x-hop",
            "x-echo-connection",
            "x-echo-keep-alive",
            "x-echo-proxy-authorization",
            "x-echo-upgrade",
        ] {
            assert_eq!(headers[name].to_str().unwrap(), "-", "{name}");
        }
        assert_eq!(
            headers[header::SET_COOKIE].to_str().unwrap(),
            "session=abc; Path=/"
        );
    }

    #[tokio::test]
    async fn proxy_returns_upstream_500_without_retry() {
        let (router, calls) = proxied();
        let (status, headers, body) = call_proxy(
            router,
            Method::POST,
            "acme.jesadakorn.com",
            "/echo?status=500",
            "payload",
        )
        .await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(body, "payload");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!headers.contains_key("x-resp-hop"));
        assert!(!headers.contains_key(header::CONNECTION));
        assert_eq!(
            headers[header::SET_COOKIE].to_str().unwrap(),
            "session=abc; Path=/"
        );
    }

    #[tokio::test]
    async fn proxy_gate_refusals_never_reach_upstream() {
        let (router, calls) = proxied();
        let (status, _, body) =
            call_proxy(router.clone(), Method::GET, "unknown.test", "/echo", "").await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        let (status, _, _) =
            call_proxy(router.clone(), Method::GET, RETIRED_CONSOLE_HOST, "/", "").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let (status, _, _) =
            call_proxy(router, Method::GET, RETIRED_CONSOLE_HOST, "/api/health", "").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn non_get_sso_authorize_on_account_host_is_generic_404() {
        let (router, calls) = proxied();
        let (status, _, body) =
            call_proxy(router, Method::POST, ACCOUNT_HOST, "/sso/authorize", "").await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn proxy_transport_failure_is_bad_gateway() {
        let (status, _, body) = call_proxy(
            proxy(Arc::new(Down)),
            Method::GET,
            "acme.jesadakorn.com",
            "/echo",
            "",
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::BAD_GATEWAY, "Bad Gateway\n")
        );
    }

    async fn spawn_upstream(app: Router) -> (TcpUpstream, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        (
            TcpUpstream {
                host: "127.0.0.1".into(),
                port,
            },
            handle,
        )
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_upstream_forwards_request_to_hyper_upstream() {
        let app = Router::new()
            .route("/health", get(|| async { "upstream" }))
            .fallback(|request: axum::extract::Request| async move {
                let bytes = axum::body::to_bytes(request.into_body(), usize::MAX)
                    .await
                    .unwrap();
                (StatusCode::OK, bytes).into_response()
            });
        let (upstream, handle) = spawn_upstream(app).await;
        let router = proxy(Arc::new(upstream));
        for _ in 0..10 {
            let request = HttpRequest::builder()
                .method(Method::GET)
                .uri("/health")
                .header(header::HOST, "acme.jesadakorn.com")
                .body(axum::body::Body::empty())
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(bytes.as_ref(), b"upstream");
            let request = HttpRequest::builder()
                .method(Method::POST)
                .uri("/echo")
                .header(header::HOST, "acme.jesadakorn.com")
                .header(header::CONTENT_TYPE, "text/plain")
                .body(axum::body::Body::from("payload"))
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(bytes.as_ref(), b"payload");
        }
        handle.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_upstream_relays_multi_mb_hyper_body_intact() {
        let app = Router::new().fallback(|| async {
            let stream = futures_util::stream::unfold(0usize, |index| async move {
                if index >= 32 {
                    return None;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
                let chunk = axum::body::Bytes::from(vec![index as u8; 128 * 1024]);
                Some((Ok::<_, io::Error>(chunk), index + 1))
            });
            let mut response = axum::response::Response::new(axum::body::Body::from_stream(stream));
            response.headers_mut().insert(
                header::CONTENT_LENGTH,
                HeaderValue::from_str(&(32 * 128 * 1024).to_string()).unwrap(),
            );
            response
        });
        let (upstream, handle) = spawn_upstream(app).await;
        let mut expected: Vec<u8> = Vec::with_capacity(32 * 128 * 1024);
        for index in 0..32u8 {
            expected.extend(std::iter::repeat_n(index, 128 * 1024));
        }
        let collected = tokio::time::timeout(std::time::Duration::from_secs(20), async {
            let response = call_tcp(upstream).await?;
            assert_eq!(response.status, StatusCode::OK);
            assert_eq!(
                response
                    .headers
                    .get(header::CONTENT_LENGTH)
                    .map(|value| value.to_str().unwrap()),
                Some("4194304")
            );
            axum::body::to_bytes(response.body, usize::MAX)
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(io::Error::other)
        })
        .await;
        handle.abort();
        let bytes = collected
            .expect("large-body relay timed out")
            .expect("large-body relay failed");
        assert_eq!(bytes.len(), expected.len());
        assert_eq!(bytes.as_slice(), expected.as_slice());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_upstream_preserves_repeated_set_cookie() {
        let app = Router::new().fallback(|| async {
            let mut response = StatusCode::OK.into_response();
            response.headers_mut().append(
                header::SET_COOKIE,
                HeaderValue::from_static("device=1; Path=/; HttpOnly"),
            );
            response.headers_mut().append(
                header::SET_COOKIE,
                HeaderValue::from_static("session=abc; Path=/; HttpOnly"),
            );
            response
        });
        let (upstream, handle) = spawn_upstream(app).await;
        let router = proxy(Arc::new(upstream));
        let request = HttpRequest::builder()
            .method(Method::GET)
            .uri("/sign-in")
            .header(header::HOST, "acme.jesadakorn.com")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let cookies: Vec<&str> = response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap())
            .collect();
        assert_eq!(
            cookies,
            vec![
                "device=1; Path=/; HttpOnly",
                "session=abc; Path=/; HttpOnly"
            ]
        );
        handle.abort();
    }

    async fn spawn_raw_upstream(response: Vec<u8>) -> (TcpUpstream, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                let mut request: Vec<u8> = Vec::new();
                let mut buffer = [0u8; 1024];
                loop {
                    match tokio::time::timeout(
                        std::time::Duration::from_millis(200),
                        socket.read(&mut buffer),
                    )
                    .await
                    {
                        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                        Ok(Ok(count)) => {
                            request.extend_from_slice(&buffer[..count]);
                            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                                break;
                            }
                        }
                    }
                }
                let _ = socket.write_all(&response).await;
                let _ = socket.shutdown().await;
            }
        });
        (
            TcpUpstream {
                host: "127.0.0.1".into(),
                port,
            },
            handle,
        )
    }

    async fn call_tcp(upstream: TcpUpstream) -> io::Result<UpstreamResponse> {
        upstream
            .call(UpstreamRequest {
                method: Method::GET,
                path_and_query: "/".into(),
                headers: HeaderMap::new(),
                body: axum::body::Body::empty(),
            })
            .await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_upstream_streams_lying_content_length_as_body_error() {
        let (upstream, handle) = spawn_raw_upstream(
            b"HTTP/1.1 200 OK\r\ncontent-length: 18446744073709551615\r\n\r\nx".to_vec(),
        )
        .await;
        let collected = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let response = call_tcp(upstream).await?;
            axum::body::to_bytes(response.body, usize::MAX)
                .await
                .map(|bytes| bytes.to_vec())
                .map_err(io::Error::other)
        })
        .await;
        handle.abort();
        assert!(collected.expect("upstream call timed out").is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn tcp_upstream_rejects_oversized_status_line() {
        let mut response = b"HTTP/1.1 200 ".to_vec();
        response.extend(std::iter::repeat_n(b'x', 70000));
        response.extend_from_slice(b"\r\n\r\n");
        let (upstream, handle) = spawn_raw_upstream(response).await;
        let result =
            tokio::time::timeout(std::time::Duration::from_secs(10), call_tcp(upstream)).await;
        handle.abort();
        assert!(result.expect("upstream call timed out").is_err());
    }

    async fn serve_edge(upstream: TcpUpstream) -> (SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            axum::serve(listener, proxy(Arc::new(upstream)))
                .await
                .unwrap();
        });
        (address, handle)
    }

    async fn read_raw_head(socket: &mut tokio::net::TcpStream) -> String {
        use tokio::io::AsyncReadExt;
        let mut data: Vec<u8> = Vec::new();
        let mut buffer = [0u8; 1024];
        while !data.windows(4).any(|window| window == b"\r\n\r\n") {
            let count = socket.read(&mut buffer).await.unwrap();
            assert!(count > 0);
            data.extend_from_slice(&buffer[..count]);
        }
        String::from_utf8_lossy(&data).into_owned()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn streaming_chunks_arrive_before_upstream_finishes() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let upstream_handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let _ = read_raw_head(&mut socket).await;
            socket
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\n\r\n5\r\nfirst\r\n")
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            socket.write_all(b"6\r\nsecond\r\n").await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            socket.write_all(b"5\r\nthird\r\n0\r\n\r\n").await.unwrap();
            let _ = socket.shutdown().await;
        });
        let upstream = TcpUpstream {
            host: "127.0.0.1".into(),
            port,
        };
        let (address, edge_handle) = serve_edge(upstream).await;
        let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
        client
            .write_all(
                b"GET /events HTTP/1.1\r\nhost: acme.jesadakorn.com\r\nconnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        let started = std::time::Instant::now();
        let mut received = String::new();
        let mut first_at: Option<std::time::Duration> = None;
        let mut buffer = [0u8; 1024];
        while !received.contains("third") {
            let count =
                tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut buffer))
                    .await
                    .expect("stream read timed out")
                    .unwrap();
            assert!(count > 0);
            received.push_str(&String::from_utf8_lossy(&buffer[..count]));
            if first_at.is_none() && received.contains("first") {
                first_at = Some(started.elapsed());
            }
        }
        let total_at_third = started.elapsed();
        let lowered = received.to_ascii_lowercase();
        assert!(lowered.contains("transfer-encoding: chunked"), "{received}");
        assert!(
            lowered.contains("content-type: text/event-stream"),
            "{received}"
        );
        assert!(received.contains("first") && received.contains("second"));
        assert!(
            first_at.unwrap() < std::time::Duration::from_millis(500),
            "first chunk buffered: {received}"
        );
        assert!(
            total_at_third >= std::time::Duration::from_millis(500),
            "upstream delays were not exercised"
        );
        drop(client);
        edge_handle.abort();
        upstream_handle.abort();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn websocket_upgrade_relays_both_ways_and_propagates_close() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let seen_head = Arc::new(std::sync::Mutex::new(String::new()));
        let saw_eof = Arc::new(std::sync::Mutex::new(false));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let upstream_seen = seen_head.clone();
        let upstream_eof = saw_eof.clone();
        let upstream_handle = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let head = read_raw_head(&mut socket).await;
            *upstream_seen.lock().unwrap() = head;
            socket
                .write_all(b"HTTP/1.1 101 Switching Protocols\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-accept: xyz\r\n\r\n")
                .await
                .unwrap();
            let mut hello = [0u8; 5];
            socket.read_exact(&mut hello).await.unwrap();
            assert_eq!(&hello, b"hello");
            socket.write_all(b"world").await.unwrap();
            let mut buffer = [0u8; 1024];
            loop {
                match socket.read(&mut buffer).await {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
            }
            *upstream_eof.lock().unwrap() = true;
            let _ = socket.write_all(b"goodbye").await;
            let _ = socket.shutdown().await;
        });
        let upstream = TcpUpstream {
            host: "127.0.0.1".into(),
            port,
        };
        let (address, edge_handle) = serve_edge(upstream).await;
        let sequence = async {
            let mut client = tokio::net::TcpStream::connect(address).await.unwrap();
            client
                .write_all(b"GET /ws HTTP/1.1\r\nhost: acme.jesadakorn.com\r\nconnection: Upgrade\r\nupgrade: websocket\r\nsec-websocket-key: abc123\r\nsec-websocket-version: 13\r\n\r\n")
                .await
                .unwrap();
            let head = read_raw_head(&mut client).await;
            let lowered = head.to_ascii_lowercase();
            assert!(lowered.contains("101 switching protocols"), "{head}");
            assert!(lowered.contains("sec-websocket-accept: xyz"), "{head}");
            assert!(lowered.contains("connection: upgrade"), "{head}");
            client.write_all(b"hello").await.unwrap();
            let mut received = String::new();
            let mut buffer = [0u8; 1024];
            while !received.contains("world") {
                let count = client.read(&mut buffer).await.unwrap();
                assert!(count > 0);
                received.push_str(&String::from_utf8_lossy(&buffer[..count]));
            }
            client.shutdown().await.unwrap();
            let mut tail = String::new();
            loop {
                let count = client.read(&mut buffer).await.unwrap();
                if count == 0 {
                    break;
                }
                tail.push_str(&String::from_utf8_lossy(&buffer[..count]));
            }
            assert!(tail.contains("goodbye"), "{tail}");
            tail
        };
        let _ = tokio::time::timeout(std::time::Duration::from_secs(10), sequence)
            .await
            .expect("upgrade sequence timed out");
        upstream_handle.await.unwrap();
        edge_handle.abort();
        let lowered = seen_head.lock().unwrap().to_ascii_lowercase();
        assert!(lowered.contains("upgrade: websocket"), "{lowered}");
        assert!(lowered.contains("sec-websocket-key: abc123"), "{lowered}");
        assert!(lowered.contains("connection: upgrade"), "{lowered}");
        assert!(!lowered.contains("connection: close"), "{lowered}");
        assert!(*saw_eof.lock().unwrap());
    }

    #[test]
    fn upgrade_detection_requires_connection_token() {
        let mut headers = HeaderMap::new();
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        assert!(!is_upgrade_request(&headers));
        headers.insert(header::CONNECTION, HeaderValue::from_static("keep-alive"));
        assert!(!is_upgrade_request(&headers));
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        assert!(is_upgrade_request(&headers));
        headers.insert(
            header::CONNECTION,
            HeaderValue::from_static("keep-alive, upgrade"),
        );
        assert!(is_upgrade_request(&headers));
        let mut bare = HeaderMap::new();
        bare.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        assert!(!is_upgrade_request(&bare));
    }

    #[test]
    fn upgrade_filters_preserve_handshake_and_drop_framing() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("acme.jesadakorn.com"),
        );
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.insert(
            HeaderName::from_static("sec-websocket-key"),
            HeaderValue::from_static("abc123"),
        );
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from_static("5"));
        headers.insert(header::COOKIE, HeaderValue::from_static("session=abc"));
        let out = filtered_upgrade_request(&headers);
        assert_eq!(out[header::CONNECTION].to_str().unwrap(), "Upgrade");
        assert_eq!(out[header::UPGRADE].to_str().unwrap(), "websocket");
        assert_eq!(out["sec-websocket-key"].to_str().unwrap(), "abc123");
        assert_eq!(out[header::COOKIE].to_str().unwrap(), "session=abc");
        assert!(!out.contains_key(header::CONTENT_LENGTH));
        let mut response = HeaderMap::new();
        response.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        response.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        response.insert(
            HeaderName::from_static("sec-websocket-accept"),
            HeaderValue::from_static("xyz"),
        );
        response.insert(header::CONTENT_LENGTH, HeaderValue::from_static("3"));
        let out = filtered_upgrade_response(&response, None);
        assert_eq!(out[header::CONNECTION].to_str().unwrap(), "Upgrade");
        assert_eq!(out["sec-websocket-accept"].to_str().unwrap(), "xyz");
        assert!(!out.contains_key(header::CONTENT_LENGTH));
    }

    #[tokio::test]
    async fn plain_http_with_upgrade_header_but_no_token_stays_buffered() {
        let (router, calls) = proxied();
        let request = HttpRequest::builder()
            .method(Method::GET)
            .uri("/echo")
            .header(header::HOST, "acme.jesadakorn.com")
            .header(header::CONNECTION, "keep-alive")
            .header(header::UPGRADE, "h2c")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(response.headers()["x-echo-upgrade"].to_str().unwrap(), "-");
        assert_eq!(
            response.headers()["x-echo-connection"].to_str().unwrap(),
            "-"
        );
    }

    fn cookie_headers(values: &[&str]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(header::COOKIE, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn cutover_selects_native_only_for_authenticated_holding_api() {
        let holding = &HOLDINGS[0];
        let native_path = "/api/v1/holdings/acme/iam?next=1";
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        assert_eq!(
            select_route(holding.host, native_path, &authed),
            Route::Native
        );
        assert_eq!(
            select_route(holding.host, "/api/v1/holdings/acme", &authed),
            Route::Native
        );
        assert_eq!(
            select_route(holding.host, "/api/v1/holdings/acme/", &authed),
            Route::Native
        );
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                native_path,
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
    }

    #[test]
    fn cutover_falls_back_without_exactly_one_product_cookie() {
        let holding = &HOLDINGS[0];
        let native_path = "/api/v1/holdings/acme/iam";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
            cookie_headers(&["__Host-erpx-product=tok-1", "__Host-erpx-product=tok-1"]),
            cookie_headers(&["__Host-erpx-product-x=tok-1"]),
            cookie_headers(&["erpx-product=tok-1"]),
        ] {
            assert_eq!(
                select_route(holding.host, native_path, &headers),
                Route::Fallback
            );
        }
    }

    #[test]
    fn cutover_falls_back_for_wrong_slug_host_or_smuggled_path() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        for (host, path) in [
            (holding.host, "/api/v1/holdings/northstar/iam"),
            (holding.host, "/api/v1/holdings/acmeevil/iam"),
            (holding.host, "/api/v1/holdings/acme%2fiam"),
            (holding.host, "/api/v1/holdings/ACME/iam"),
            (holding.host, "/api//v1/holdings/acme/iam"),
            (holding.host, "/api/v1/holdings/acme/../iam"),
            (holding.host, "/api/v1/holdings/acme/./iam"),
            (holding.host, "/api/v1/holdings/acme/%2e%2e/iam"),
            (holding.host, "/api/v1/holdings/acme/%2e%2e%5ciam"),
            (holding.host, "/api/v1/holdings/acme/%zz/iam"),
            (holding.host, "/api/v1/holdings/acme\\iam"),
            (holding.host, "/api/v1/holdings"),
            (ACCOUNT_HOST, "/api/v1/holdings/acme/iam"),
            (RETIRED_CONSOLE_HOST, "/api/v1/holdings/acme/iam"),
            ("unknown.test", "/api/v1/holdings/acme/iam"),
            ("sub.acme.jesadakorn.com", "/api/v1/holdings/acme/iam"),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[test]
    fn cutover_never_selects_native_outside_holding_api() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        for path in [
            "/",
            "/api/health",
            "/api/ready",
            "/api/auth/sign-in/email",
            "/internal/session-context",
            "/sso/start",
            "/login",
            "/holdings/acme/home",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Fallback,
                "{path}"
            );
        }
    }

    #[test]
    fn cutover_selects_native_for_catalog_verify_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        assert_eq!(
            select_route(holding.host, CATALOG_VERIFY_PATH, &authed),
            Route::Native
        );
        assert_eq!(
            select_route(holding.host, "/api/v1/catalog/verify?next=1", &authed),
            Route::Native
        );
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(
                select_route(holding.host, CATALOG_VERIFY_PATH, &headers),
                Route::Fallback
            );
        }
        for (host, path) in [
            (ACCOUNT_HOST, CATALOG_VERIFY_PATH),
            (RETIRED_CONSOLE_HOST, CATALOG_VERIFY_PATH),
            ("unknown.test", CATALOG_VERIFY_PATH),
            (holding.host, "/api/v1/catalog/verify/"),
            (holding.host, "/api/v1/catalog/verify/extra"),
            (holding.host, "/api/v1/catalog/VERIFY"),
            (holding.host, "/api/v1/catalog%2fverify"),
            (holding.host, "/api//v1/catalog/verify"),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[test]
    fn cutover_selects_native_for_sign_out_on_holding_hosts() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        let unauthed = cookie_headers(&[]);
        for headers in [&authed, &unauthed] {
            assert_eq!(
                select_route_with_identity(
                    holding.host,
                    &Method::POST,
                    SIGN_OUT_PATH,
                    headers,
                    false,
                ),
                Route::Native
            );
        }
        assert_eq!(
            select_route_with_identity(
                holding.host,
                &Method::POST,
                "/api/auth/sign-out?next=1",
                &authed,
                false,
            ),
            Route::Native
        );
        assert_eq!(
            select_route_with_identity(
                "ACME.JESADAKORN.COM:443",
                &Method::POST,
                SIGN_OUT_PATH,
                &authed,
                false,
            ),
            Route::Native
        );
        for method in [Method::GET, Method::PUT, Method::DELETE] {
            assert_eq!(
                select_route_with_identity(holding.host, &method, SIGN_OUT_PATH, &authed, false,),
                Route::Fallback,
                "{method}"
            );
        }
        assert_eq!(
            select_route(holding.host, SIGN_OUT_PATH, &authed),
            Route::Fallback
        );
        for (host, path) in [
            (ACCOUNT_HOST, SIGN_OUT_PATH),
            (RETIRED_CONSOLE_HOST, SIGN_OUT_PATH),
            ("unknown.test", SIGN_OUT_PATH),
            (holding.host, "/api/auth/sign-out/"),
            (holding.host, "/api/auth/sign-out/extra"),
            (holding.host, "/api/auth/SIGN-OUT"),
            (holding.host, "/api/auth/sign%2dout"),
            (holding.host, "/api//auth/sign-out"),
            (holding.host, "/api/auth/sign-outx"),
            (holding.host, "/api/auth/sign-in/email"),
        ] {
            assert_eq!(
                select_route_with_identity(host, &Method::POST, path, &authed, false),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[test]
    fn cutover_selects_native_for_account_native_paths_on_account_host() {
        let unauthed = cookie_headers(&[]);
        for path in ACCOUNT_NATIVE_PATHS {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(ACCOUNT_HOST, &method, path, &unauthed, false),
                    Route::Native,
                    "{method} {path}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ] {
                assert_eq!(
                    select_route_with_identity(ACCOUNT_HOST, &method, path, &unauthed, false),
                    Route::Rejected,
                    "{method} {path}"
                );
            }
            assert_eq!(
                select_route_with_identity(
                    ACCOUNT_HOST,
                    &Method::GET,
                    &format!("{path}?next=%2Fsecurity"),
                    &unauthed,
                    false,
                ),
                Route::Native,
                "{path}"
            );
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Legacy,
                "{path}"
            );
        }
        assert_eq!(
            select_route_with_identity(
                "ACCOUNT-DEV-ERPX.JESADAKORN.COM:443",
                &Method::GET,
                "/account/launch",
                &unauthed,
                false,
            ),
            Route::Native
        );
        for (host, path) in [
            (HOLDINGS[0].host, "/account/device-return"),
            (HOLDINGS[0].host, "/account/launch"),
            (RETIRED_CONSOLE_HOST, "/account/launch"),
            ("unknown.test", "/account/launch"),
            (ACCOUNT_HOST, "/account/device-return/"),
            (ACCOUNT_HOST, "/account/device-return/extra"),
            (ACCOUNT_HOST, "/account/device-returnx"),
            (ACCOUNT_HOST, "/account/launch/"),
            (ACCOUNT_HOST, "/%61ccount/device-return"),
            (ACCOUNT_HOST, "/account/%64evice-return"),
            (ACCOUNT_HOST, "/account//device-return"),
        ] {
            assert_eq!(
                select_route_with_identity(host, &Method::GET, path, &unauthed, false),
                Route::Rejected,
                "{host} {path}"
            );
        }
        for path in [
            "/account/device-return/",
            "/account/device-returnx",
            "/%61ccount/device-return",
            "/account/launch/%2e%2e/secret",
            "/account/launch%zz",
            "/account//launch",
            "/account/./launch",
            "/account\\launch",
            "/account/%2e/launch",
            "/x/../account/launch",
        ] {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Rejected,
                "{path}"
            );
        }
        for host in ["", ":8443", "account-dev-erpx.jesadakorn.com,evil.test"] {
            for path in ["/account/launch", "/account/device-return", "/account/launch/"] {
                assert_eq!(
                    select_route_with_identity(host, &Method::GET, path, &unauthed, false),
                    Route::Rejected,
                    "{host} {path}"
                );
            }
        }
    }

    #[test]
    fn native_page_family_selects_each_active_family_on_its_holding() {
        let holding = &HOLDINGS[0];
        for (path, family) in [
            (
                "/holdings/acme/finance/reports/company",
                NativePageFamily::Finance,
            ),
            (
                "/holdings/acme/knowledge/learning",
                NativePageFamily::Learn,
            ),
            (
                "/holdings/acme/knowledge/learning/courses",
                NativePageFamily::Learn,
            ),
            (
                "/holdings/acme/knowledge/learning/mine",
                NativePageFamily::Learn,
            ),
            (
                "/holdings/acme/knowledge/learning/settings/learners",
                NativePageFamily::Learn,
            ),
            (
                "/holdings/acme/customers-sales/sales/documents/sales/o1",
                NativePageFamily::Sales,
            ),
            (
                "/holdings/acme/services/assets/register/ast-1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/register",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/accounting/f1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/maintenance",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/maintenance/w1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/plans",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/assets/plans/p1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/branches/bkk/services/assets/plans",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/branches/bkk/services/assets/plans/p1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/departments/ops/services/assets/plans",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/departments/ops/services/assets/plans/p1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/branches/bkk/departments/ops/services/assets/plans",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/branches/bkk/departments/ops/services/assets/plans/p1",
                NativePageFamily::Assets,
            ),
            (
                "/holdings/acme/services/legal/contract/c1/documents",
                NativePageFamily::Legal,
            ),
            ("/customer-portal/acme", NativePageFamily::CustomerPortal),
            (
                "/holdings/acme/staff-tasks",
                NativePageFamily::AppsStaffTask,
            ),
            (
                "/holdings/acme/staff-tasks/",
                NativePageFamily::AppsStaffTask,
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1",
                NativePageFamily::AppsStaffTask,
            ),
            (
                "/holdings/acme/projects-routines/tasks/t1/overview",
                NativePageFamily::AppsStaffTask,
            ),
            (
                "/holdings/acme/projects-routines",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/p1",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/tasks",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/wbs",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/milestones",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/p1/tasks/new",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/settings/workers",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/projects-routines/projects/settings/workers/person-9",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/@record/projects-routines/projects/p1/overview",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/branches/bkk/projects-routines/projects/p1/graph",
                NativePageFamily::Projects,
            ),
            (
                "/holdings/acme/departments/ops/@record/projects-routines/projects/p1",
                NativePageFamily::Projects,
            ),
        ] {
            assert_eq!(native_page_family(holding, path), Some(family), "{path}");
        }
        for path in [
            "/holdings/acme/customers-sales/sales/documents/sales",
            "/holdings/acme/@record/services/assets/register",
            "/holdings/acme/services/assets/register/",
            "/holdings/acme/branches/bkk/services/assets/register",
            "/holdings/acme/services/assets/accounting",
            "/holdings/acme/services/assets/maintenance/w1/overview",
            "/holdings/acme/services/assets/maintenance/w1/history",
            "/holdings/acme/services/assets/maintenance/w1/",
            "/holdings/acme/services/assets/maintenance/",
            "/holdings/acme/@record/services/assets/maintenance/w1",
            "/holdings/acme/@record/services/assets/maintenance",
            "/holdings/acme/branches/bkk/services/assets/maintenance/w1",
            "/holdings/acme/departments/ops/services/assets/maintenance/w1",
            "/holdings/acme/services/assets/maintenance/%2e%2e",
            "/holdings/acme/services/assets/maintenance/a%2f1",
            "/holdings/acme/services/assets/maintenance/a%20b",
            "/holdings/acme/services/assets/plans/p1/overview",
            "/holdings/acme/services/assets/plans/p1/history",
            "/holdings/acme/services/assets/plans/p1/",
            "/holdings/acme/services/assets/plans/",
            "/holdings/acme/@record/services/assets/plans/p1",
            "/holdings/acme/@record/services/assets/plans",
            "/holdings/acme/branches//services/assets/plans/p1",
            "/holdings/acme/branches/BKK/services/assets/plans/p1",
            "/holdings/acme/branches/bkk/departments/services/assets/plans/p1",
            "/holdings/acme/departments/ops/branches/bkk/services/assets/plans/p1",
            "/holdings/acme/branches/bkk/@record/services/assets/plans/p1",
            "/holdings/acme/branches/bkk/services/assets/plans/p1/overview",
            "/holdings/northstar/branches/bkk/services/assets/plans/p1",
            "/holdings/acme/services/assets/plans/%2e%2e",
            "/holdings/acme/services/assets/plans/a%2f1",
            "/holdings/acme/services/assets/plans/a%20b",
            "/holdings/acme/@record/services/assets/accounting/f1",
            "/holdings/acme/services/legal/contract/c1/overview",
            "/customer-portal/northstar",
            "/holdings/acme/knowledge/learning/settings/learners/person-1/extra",
            "/holdings/northstar/knowledge/learning/settings/learners",
            "/holdings/acme/knowledge/learning/",
            "/holdings/acme/knowledge/learning/courses/",
            "/holdings/acme/knowledge/learning/courses/extra",
            "/holdings/acme/knowledge/learning/mine/",
            "/holdings/acme/knowledge/learning/mine/extra",
            "/holdings/northstar/knowledge/learning",
            "/holdings/northstar/knowledge/learning/courses",
            "/holdings/northstar/knowledge/learning/mine",
            "/holdings/ACME/knowledge/learning/courses",
            "/holdings/%61cme/knowledge/learning/mine",
            "/holdings/acme/knowledge/learning/%63ourses",
            "/holdings/acme/knowledge/learning/courses%2f..",
            "/holdings/acme/@record/knowledge/learning",
            "/holdings/acme/@record/knowledge/learning/courses",
            "/holdings/acme/@record/knowledge/learning/mine",
            "/holdings/acme/staff-tasks/t1",
            "/holdings/acme/projects-routines/tasks/new",
            "/holdings/acme/projects-routines/tasks/t1/history",
            "/holdings/northstar/staff-tasks",
            "/holdings/acme/projects-routines/",
            "/holdings/acme/projects-routines/projects/p1/",
            "/holdings/acme/projects-routines/projects/p1/history",
            "/holdings/acme/projects-routines/projects/settings/overview",
            "/holdings/acme/projects-routines/projects/settings/bogus",
            "/holdings/acme/projects-routines/other",
            "/holdings/northstar/projects-routines/projects/p1",
            "/holdings/acme/finance/reports",
            "/holdings/acme/finance/reports/group",
            "/holdings/acme/finance/reports/company/",
            "/holdings/acme/finance/reports/company/extra",
            "/holdings/northstar/finance/reports/company",
            "/holdings/ACME/finance/reports/company",
            "/holdings/%61cme/finance/reports/company",
            "/holdings/acme/finance/reports/%63ompany",
            "/holdings/acme/finance/reports/company%2f..",
            "/holdings/acme/@record/finance/reports/company",
            "/holdings/acme/branches/bkk/finance/reports/company",
            "/holdings/acme/departments/ops/finance/reports/company",
            "/holdings/acme/finance/reports/company/%2e%2e",
        ] {
            assert_eq!(native_page_family(holding, path), None, "{path}");
        }
    }

    #[test]
    fn cutover_selects_native_for_learn_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/knowledge/learning",
            "/holdings/acme/knowledge/learning?view=mine",
            "/holdings/acme/knowledge/learning?filter=a&filter=b",
            "/holdings/acme/knowledge/learning/courses",
            "/holdings/acme/knowledge/learning/courses?filter=a&filter=b&view=courses",
            "/holdings/acme/knowledge/learning/mine",
            "/holdings/acme/knowledge/learning/mine?filter=a&filter=b",
            "/holdings/acme/knowledge/learning/settings",
            "/holdings/acme/knowledge/learning/settings/learners",
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            "/holdings/acme/knowledge/learning/settings/learners?tab=1",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/knowledge/learning/settings/learners",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        for path in [
            "/holdings/acme/knowledge/learning",
            "/holdings/acme/knowledge/learning/courses",
            "/holdings/acme/knowledge/learning/mine",
            "/holdings/acme/knowledge/learning/settings",
            "/holdings/acme/knowledge/learning/settings/learners",
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, path, &authed, false),
                    Route::Native,
                    "{method} {path}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, path, &authed, false),
                    Route::Fallback,
                    "{method} {path}"
                );
                assert_eq!(
                    select_route_with_identity(
                        holding.host,
                        &method,
                        path,
                        &cookie_headers(&[]),
                        false
                    ),
                    Route::Fallback,
                    "{method} {path} unauthed"
                );
            }
            assert_eq!(
                select_route_with_identity(
                    holding.host,
                    &Method::GET,
                    path,
                    &cookie_headers(&[]),
                    false
                ),
                Route::Fallback,
                "GET {path} unauthed"
            );
        }
        let list = "/holdings/acme/knowledge/learning/settings/learners";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, list, &headers), Route::Fallback);
        }
        for path in [
            "/holdings/acme/knowledge/learning",
            "/holdings/acme/knowledge/learning?view=mine",
            "/holdings/acme/knowledge/learning/courses",
            "/holdings/acme/knowledge/learning/mine?filter=a",
        ] {
            assert_eq!(
                select_route(holding.host, path, &cookie_headers(&[])),
                Route::Fallback,
                "{path}"
            );
            assert_eq!(
                select_route(
                    holding.host,
                    path,
                    &cookie_headers(&["__Host-erpx-product="]),
                ),
                Route::Fallback,
                "{path}"
            );
        }
        for (host, path) in [
            (ACCOUNT_HOST, list),
            (RETIRED_CONSOLE_HOST, list),
            ("unknown.test", list),
            (
                holding.host,
                "/holdings/northstar/knowledge/learning/settings/learners",
            ),
            (
                holding.host,
                "/holdings/ACME/knowledge/learning/settings/learners",
            ),
            (
                holding.host,
                "/holdings/%61cme/knowledge/learning/settings/learners",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings/learners/person-1/extra",
            ),
            (holding.host, "/holdings/acme/knowledge/learning/settings/"),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings/learners/",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings/learners/..",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings/learners/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings\\learners",
            ),
            (
                holding.host,
                "/holdings//knowledge/learning/settings/learners",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/settings/unknown",
            ),
            (holding.host, "/holdings/acme/knowledge/learning/"),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/courses/",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/courses/extra",
            ),
            (holding.host, "/holdings/acme/knowledge/learning/mine/"),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/mine/extra",
            ),
            (
                holding.host,
                "/holdings/northstar/knowledge/learning/courses",
            ),
            (
                holding.host,
                "/holdings/northstar/knowledge/learning/mine?view=mine",
            ),
            (
                holding.host,
                "/holdings/ACME/knowledge/learning?view=mine",
            ),
            (
                holding.host,
                "/holdings/%61cme/knowledge/learning/courses",
            ),
            (
                holding.host,
                "/holdings/acme/knowledge/learning/%63ourses",
            ),
            (
                holding.host,
                "/holdings/acme/@record/knowledge/learning/courses",
            ),
            (
                holding.host,
                "/holdings/acme/@record/knowledge/learning/mine",
            ),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[test]
    fn cutover_selects_native_for_finance_reports_company_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        let path = "/holdings/acme/finance/reports/company";
        for candidate in [
            path,
            "/holdings/acme/finance/reports/company?view=company",
            "/holdings/acme/finance/reports/company?filter=a&filter=b",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Native,
                "{candidate}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                path,
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        for method in [Method::GET, Method::HEAD] {
            assert_eq!(
                select_route_with_identity(holding.host, &method, path, &authed, false),
                Route::Native,
                "{method} {path}"
            );
        }
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            assert_eq!(
                select_route_with_identity(holding.host, &method, path, &authed, false),
                Route::Fallback,
                "{method} {path}"
            );
            assert_eq!(
                select_route_with_identity(
                    holding.host,
                    &method,
                    path,
                    &cookie_headers(&[]),
                    false
                ),
                Route::Fallback,
                "{method} {path} unauthed"
            );
        }
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, path, &headers), Route::Fallback);
            assert_eq!(
                select_route_with_identity(holding.host, &Method::HEAD, path, &headers, false),
                Route::Fallback
            );
        }
        for (host, candidate) in [
            (ACCOUNT_HOST, path),
            (RETIRED_CONSOLE_HOST, path),
            ("unknown.test", path),
            (holding.host, "/holdings/acme/finance/reports"),
            (holding.host, "/holdings/acme/finance/reports/company/"),
            (holding.host, "/holdings/acme/finance/reports/company/extra"),
            (
                holding.host,
                "/holdings/northstar/finance/reports/company",
            ),
            (
                holding.host,
                "/holdings/ACME/finance/reports/company",
            ),
            (
                holding.host,
                "/holdings/acme/finance/reports/company/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/@record/finance/reports/company",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/finance/reports/company",
            ),
            (
                holding.host,
                "/holdings/acme/departments/ops/finance/reports/company",
            ),
        ] {
            assert_eq!(
                select_route(host, candidate, &authed),
                Route::Fallback,
                "{host} {candidate}"
            );
            assert_eq!(
                select_route_with_identity(host, &Method::GET, candidate, &authed, false),
                Route::Fallback,
                "{host} {candidate}"
            );
        }
    }

    #[test]
    fn finance_reports_company_anonymous_sso_location_requires_exact_valid_request() {
        let holding = &HOLDINGS[0];
        let path = "/holdings/acme/finance/reports/company";
        let expected = "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany";
        for method in [Method::GET, Method::HEAD] {
            assert_eq!(
                finance_reports_company_sso_location(
                    holding.host,
                    &method,
                    path,
                    &cookie_headers(&[]),
                )
                .as_deref(),
                Some(expected),
                "{method}"
            );
        }
        assert_eq!(
            finance_reports_company_sso_location(
                "ACME.JESADAKORN.COM:443",
                &Method::GET,
                path,
                &cookie_headers(&["theme=dark"]),
            )
            .as_deref(),
            Some(expected)
        );
        assert_eq!(
            finance_reports_company_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/finance/reports/company?view=company&code=x&state=y&token=z&session_token=s&_rsc=r",
                &cookie_headers(&[]),
            )
            .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fview%3Dcompany"
            )
        );
        for headers in [
            cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]),
            cookie_headers(&["__Host-erpx-product=tok-1"]),
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    finance_reports_company_sso_location(holding.host, &method, path, &headers),
                    None,
                    "{method}"
                );
            }
        }
        for headers in [
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
            cookie_headers(&["__Host-erpx-product=tok-1", "__Host-erpx-product=tok-1"]),
            cookie_headers(&["__Host-erpx-product-x=tok-1"]),
        ] {
            assert_eq!(
                finance_reports_company_sso_location(
                    holding.host,
                    &Method::GET,
                    path,
                    &headers
                )
                .as_deref(),
                Some(expected)
            );
        }
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(
                finance_reports_company_sso_location(
                    holding.host,
                    &method,
                    path,
                    &cookie_headers(&[]),
                ),
                None,
                "{method}"
            );
        }
        for (host, candidate) in [
            (ACCOUNT_HOST, path),
            (RETIRED_CONSOLE_HOST, path),
            ("unknown.test", path),
            ("sub.acme.jesadakorn.com", path),
            ("acme.jesadakorn.com:8443", path),
            ("acme.jesadakorn.com.", path),
            (holding.host, "/holdings/acme/finance/reports"),
            (holding.host, "/holdings/acme/finance/reports/company/"),
            (holding.host, "/holdings/acme/finance/reports/company/extra"),
            (holding.host, "/holdings/northstar/finance/reports/company"),
            (holding.host, "/holdings/ACME/finance/reports/company"),
            (holding.host, "/holdings/%61cme/finance/reports/company"),
            (holding.host, "/holdings/acme/finance/reports/%63ompany"),
            (holding.host, "/holdings/acme/finance/reports/company/%2e%2e"),
            (holding.host, "/holdings/acme/@record/finance/reports/company"),
            (holding.host, "/holdings/acme/branches/bkk/finance/reports/company"),
            (holding.host, "/holdings/acme/departments/ops/finance/reports/company"),
            (holding.host, "//holdings/acme/finance/reports/company"),
            (holding.host, "/holdings/acme/finance/reports\\company"),
        ] {
            assert_eq!(
                finance_reports_company_sso_location(
                    host,
                    &Method::GET,
                    candidate,
                    &cookie_headers(&[]),
                ),
                None,
                "{host} {candidate}"
            );
        }
    }

    #[tokio::test]
    async fn cutover_redirects_anonymous_finance_reports_company_to_sso_start() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, headers, body) = call_cutover_headers(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/finance/reports/company?view=company&code=x",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fview%3Dcompany"
            )
        );
        assert_eq!(body, "");
        let (status, headers, body) = call_cutover_headers(
            router.clone(),
            Method::HEAD,
            holding.host,
            "/holdings/acme/finance/reports/company",
            Some("__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"),
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany"
            )
        );
        assert_eq!(body, "");
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/finance/reports/company",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            "/holdings/acme/finance/reports/company",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/northstar/finance/reports/company",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, _) = call_cutover(
            router,
            Method::GET,
            "unknown.test",
            "/holdings/acme/finance/reports/company",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cutover_exchange_redirects_anonymous_finance_reports_company_without_gate() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let cutover = Cutover::new(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static(HOLDINGS[0].host));
        let request = UpstreamRequest {
            method: Method::GET,
            path_and_query: "/holdings/acme/finance/reports/company?view=company"
                .to_owned(),
            headers: headers.clone(),
            body: axum::body::Body::empty(),
        };
        let response = cutover.call(request).await.unwrap();
        assert_eq!(response.status, StatusCode::SEE_OTHER);
        assert_eq!(
            response.headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Freports%2Fcompany%3Fview%3Dcompany"
            )
        );
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let mut authed = headers;
        authed.insert(
            header::COOKIE,
            HeaderValue::from_static("__Host-erpx-product=tok-1"),
        );
        let request = UpstreamRequest {
            method: Method::GET,
            path_and_query: "/holdings/acme/finance/reports/company".to_owned(),
            headers: authed,
            body: axum::body::Body::empty(),
        };
        let response = cutover.call(request).await.unwrap();
        assert_eq!(response.status, StatusCode::OK);
        let bytes = axum::body::to_bytes(response.body, usize::MAX)
            .await
            .unwrap();
        assert_eq!(String::from_utf8(bytes.to_vec()).unwrap(), "native");
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn finance_reports_company_noncanonical_encoded_rejected() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        for candidate in [
            "/holdings/%61cme/finance/reports/company",
            "/holdings/acme/finance/reports/%63ompany",
            "/holdings/acme%2ffinance/reports/company",
            "/holdings/acme/finance%2Freports%2fcompany",
            "/holdings/%2561cme/finance/reports/company",
            "/holdings/acme/finance/reports/x/%2e%2e/company",
            "/holdings/acme/finance/%2e/reports/company",
            "/holdings/acme/finance%5creports/company",
            "/holdings/acme/finance/reports/company%2f",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Rejected,
                "{candidate}"
            );
            assert_eq!(
                select_route_with_identity(holding.host, &Method::POST, candidate, &authed, false),
                Route::Rejected,
                "POST {candidate}"
            );
            assert_eq!(
                finance_reports_company_sso_location(
                    holding.host,
                    &Method::GET,
                    candidate,
                    &cookie_headers(&[]),
                ),
                None,
                "sso {candidate}"
            );
            assert_eq!(
                decide(holding.host, Method::GET, candidate, None),
                Decision::GenericNotFound,
                "decide {candidate}"
            );
            assert_eq!(
                decide(holding.host, Method::POST, candidate, None),
                Decision::GenericNotFound,
                "decide POST {candidate}"
            );
        }
    }

    #[tokio::test]
    async fn finance_reports_company_noncanonical_encoded_cutover_refused() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        for (method, cookie) in [
            (Method::GET, Some("__Host-erpx-product=tok-1")),
            (Method::HEAD, Some("__Host-erpx-product=tok-1")),
            (Method::GET, None),
            (Method::POST, None),
        ] {
            let (status, body) = call_cutover(
                router.clone(),
                method.clone(),
                holding.host,
                "/holdings/%61cme/finance/reports/company",
                cookie,
            )
            .await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{method}");
            assert_eq!(body, if method == Method::HEAD { "" } else { "Not Found\n" });
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let cutover = Cutover::new(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static(HOLDINGS[0].host));
        headers.insert(
            header::COOKIE,
            HeaderValue::from_static("__Host-erpx-product=tok-1"),
        );
        let request = UpstreamRequest {
            method: Method::GET,
            path_and_query: "/holdings/acme/finance/reports/%63ompany".to_owned(),
            headers,
            body: axum::body::Body::empty(),
        };
        let response = cutover.call(request).await.unwrap();
        assert_eq!(response.status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn marketing_landing_cutover_requires_cookie_for_get_head_only() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        for candidate in [
            "/holdings/acme/marketing",
            "/holdings/acme/customers-sales/marketing",
            "/holdings/acme/customers-sales/marketing?view=landing&code=x",
            "/holdings/acme/marketing?next=/holdings/northstar/marketing&branch=evil",
            "/holdings/acme/branches/bkk/marketing",
            "/holdings/acme/branches/bkk/customers-sales/marketing",
            "/holdings/acme/departments/ops/marketing",
            "/holdings/acme/departments/ops/customers-sales/marketing",
            "/holdings/acme/branches/bkk/departments/ops/customers-sales/marketing",
            "/holdings/acme/@record/customers-sales/marketing",
            "/holdings/acme/branches/bkk/@record/marketing",
            "/holdings/acme/departments/ops/@record/customers-sales/marketing",
            "/holdings/acme/branches/bkk/departments/ops/@record/marketing",
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Native,
                    "{method} {candidate}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Fallback,
                    "{method} {candidate}"
                );
            }
            assert_eq!(
                select_route(holding.host, candidate, &cookie_headers(&[])),
                Route::Fallback,
                "unauthenticated {candidate}"
            );
        }
        for (host, candidate) in [
            (ACCOUNT_HOST, "/holdings/acme/marketing"),
            (RETIRED_CONSOLE_HOST, "/holdings/acme/customers-sales/marketing"),
            ("unknown.test", "/holdings/acme/marketing"),
            (holding.host, "/holdings/northstar/marketing"),
            (holding.host, "/holdings/northstar/customers-sales/marketing"),
            (holding.host, "/holdings/ACME/marketing"),
            (holding.host, "/holdings/acme/marketing/"),
            (holding.host, "/holdings/acme/marketing/extra"),
            (holding.host, "/holdings/acme/customers-sales/marketing/"),
            (holding.host, "/holdings/acme/customers-sales/marketing/extra"),
            (holding.host, "/holdings/acme/branches/marketing"),
            (holding.host, "/holdings/acme/branches/BKK/marketing"),
            (holding.host, "/holdings/acme/branches/bkk/branches/main/marketing"),
            (holding.host, "/holdings/acme/departments/marketing"),
            (holding.host, "/holdings/acme/branches/bkk"),
        ] {
            assert_eq!(
                select_route(host, candidate, &authed),
                Route::Fallback,
                "{host} {candidate}"
            );
        }
        assert_eq!(
            marketing_landing_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/customers-sales/marketing?view=landing&code=x&state=y",
                &cookie_headers(&[]),
            )
            .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Fcustomers-sales%2Fmarketing%3Fview%3Dlanding"
            )
        );
        assert_eq!(
            marketing_landing_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/branches/bkk/marketing",
                &authed,
            ),
            None
        );
        assert_eq!(
            marketing_landing_sso_location(
                holding.host,
                &Method::POST,
                "/holdings/acme/marketing",
                &cookie_headers(&[]),
            ),
            None
        );
        for candidate in [
            "/holdings/%61cme/marketing",
            "/holdings/acme/%6darketing",
            "/holdings/acme/customers-sales/%6darketing",
            "/holdings/acme/branches/%62kk/marketing",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Rejected,
                "{candidate}"
            );
            assert_eq!(
                decide(holding.host, Method::GET, candidate, None),
                Decision::GenericNotFound,
                "decide {candidate}"
            );
        }
    }

    #[test]
    fn finance_sales_receipt_cutover_requires_cookie_for_get_head_only() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        let path = "/holdings/acme/finance/documents/sales/receipts/receipt-1";
        for candidate in [
            path,
            "/holdings/acme/finance/documents/sales/receipts/receipt-1?view=full",
            "/holdings/acme/finance/documents/sales/receipts/a:b_c.d-1",
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Native,
                    "{method} {candidate}"
                );
            }
        }
        let max_id = "a".repeat(128);
        assert_eq!(
            select_route(
                holding.host,
                &format!("/holdings/acme/finance/documents/sales/receipts/{max_id}"),
                &authed
            ),
            Route::Native
        );
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            assert_eq!(
                select_route_with_identity(holding.host, &method, path, &authed, false),
                Route::Fallback,
                "{method}"
            );
        }
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, path, &headers), Route::Fallback);
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                path,
                &cookie_headers(&["__Host-erpx-product=tok-1"])
            ),
            Route::Native
        );
        let long_id = "a".repeat(129);
        for candidate in [
            "/holdings/acme/finance/documents/sales/receipts/",
            "/holdings/acme/finance/documents/sales/receipts/receipt-1/",
            "/holdings/acme/finance/documents/sales/receipts/receipt-1/export",
            "/holdings/acme/finance/documents/sales/receipts/receipt-1/extra",
            "/holdings/northstar/finance/documents/sales/receipts/receipt-1",
            "/holdings/ACME/finance/documents/sales/receipts/receipt-1",
            "/holdings/acme/@record/finance/documents/sales/receipts/receipt-1",
            "/holdings/acme/finance/documents/sales/receipts/.",
            "/holdings/acme/finance/documents/sales/receipts/..",
            "/holdings/acme/finance/documents/sales/receipts/%2e%2e",
            "/holdings/acme/finance/documents/sales/receipts/a%2f1",
            "/holdings/acme/finance/documents/sales/receipts/a%20b",
            "/holdings/acme/finance/documents/sales/receipts/a+b",
            "/holdings/acme/finance/documents/sales/receipts/%ff",
            "/holdings/acme/finance/documents/sales/receipts/%zz",
            "/holdings/acme/finance/documents/sales/receipts/a\\b",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Fallback,
                "{candidate}"
            );
            assert_eq!(
                finance_sales_receipt_sso_location(
                    holding.host,
                    &Method::GET,
                    candidate,
                    &cookie_headers(&[]),
                ),
                None,
                "sso {candidate}"
            );
        }
        assert_eq!(
            select_route(
                holding.host,
                &format!("/holdings/acme/finance/documents/sales/receipts/{long_id}"),
                &authed
            ),
            Route::Fallback
        );
        for host in [
            ACCOUNT_HOST,
            RETIRED_CONSOLE_HOST,
            "unknown.test",
            "sub.acme.jesadakorn.com",
            "acme.jesadakorn.com:8443",
            "acme.jesadakorn.com.",
        ] {
            assert_eq!(select_route(host, path, &authed), Route::Fallback, "{host}");
            assert_eq!(
                finance_sales_receipt_sso_location(
                    host,
                    &Method::GET,
                    path,
                    &cookie_headers(&[]),
                ),
                None,
                "sso {host}"
            );
        }
    }

    #[test]
    fn finance_sales_receipt_company_list_requires_cookie_for_get_head_only() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        let path = "/holdings/acme/finance/documents/sales/receipts";
        for candidate in [path, "/holdings/acme/finance/documents/sales/receipts?view=full"] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Native,
                    "{method} {candidate}"
                );
            }
        }
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE, Method::OPTIONS]
        {
            assert_eq!(
                select_route_with_identity(holding.host, &method, path, &authed, false),
                Route::Fallback,
                "{method}"
            );
        }
        assert_eq!(select_route(holding.host, path, &cookie_headers(&[])), Route::Fallback);
        assert_eq!(
            finance_sales_receipt_sso_location(holding.host, &Method::GET, path, &authed),
            None
        );
        assert_eq!(
            finance_sales_receipt_sso_location(holding.host, &Method::GET, path, &cookie_headers(&[]))
                .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%2Fsales%2Freceipts"
            )
        );
        for candidate in [
            "/holdings/acme/finance/documents/sales/receipts/",
            "/holdings/northstar/finance/documents/sales/receipts",
            "/holdings/ACME/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/%72eceipts",
            "/holdings/%61cme/finance/documents/sales/receipts",
            "/holdings/acme/finance/documents/sales/receipts/%2e%2e",
        ] {
            assert_eq!(
                finance_sales_receipt_sso_location(
                    holding.host,
                    &Method::GET,
                    candidate,
                    &cookie_headers(&[]),
                ),
                None,
                "sso {candidate}"
            );
            assert_ne!(
                select_route(holding.host, candidate, &authed),
                Route::Native,
                "{candidate}"
            );
        }
        assert_eq!(
            finance_sales_receipt_sso_location(
                "northstar.jesadakorn.com",
                &Method::GET,
                path,
                &cookie_headers(&[]),
            ),
            None
        );
    }

    #[test]
    fn finance_sales_receipt_anonymous_sso_location_requires_exact_valid_request() {
        let holding = &HOLDINGS[0];
        let path = "/holdings/acme/finance/documents/sales/receipts/receipt-1";
        let expected = "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%2Fsales%2Freceipts%2Freceipt-1";
        for method in [Method::GET, Method::HEAD] {
            assert_eq!(
                finance_sales_receipt_sso_location(
                    holding.host,
                    &method,
                    path,
                    &cookie_headers(&[]),
                )
                .as_deref(),
                Some(expected),
                "{method}"
            );
        }
        assert_eq!(
            finance_sales_receipt_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/finance/documents/sales/receipts/receipt-1?view=full&code=x&state=y&token=z&session_token=s&_rsc=r",
                &cookie_headers(&[]),
            )
            .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%2Fsales%2Freceipts%2Freceipt-1%3Fview%3Dfull"
            )
        );
        for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
            assert_eq!(
                finance_sales_receipt_sso_location(
                    holding.host,
                    &method,
                    path,
                    &cookie_headers(&[]),
                ),
                None,
                "{method}"
            );
        }
        for headers in [
            cookie_headers(&["__Host-erpx-product=tok-1"]),
            cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]),
        ] {
            assert_eq!(
                finance_sales_receipt_sso_location(holding.host, &Method::GET, path, &headers),
                None
            );
        }
        for headers in [
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
            cookie_headers(&["__Host-erpx-product-x=tok-1"]),
        ] {
            assert_eq!(
                finance_sales_receipt_sso_location(holding.host, &Method::GET, path, &headers)
                    .as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn finance_sales_receipt_noncanonical_encoded_rejected() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        for candidate in [
            "/holdings/%61cme/finance/documents/sales/receipts/receipt-1",
            "/holdings/acme/finance/documents/sales/%72eceipts/receipt-1",
            "/holdings/acme/finance/documents/sales/receipts/receipt%2d1",
            "/holdings/acme%2ffinance/documents/sales/receipts/receipt-1",
            "/holdings/%2561cme/finance/documents/sales/receipts/receipt-1",
            "/holdings/acme/finance/%2e/documents/sales/receipts/receipt-1",
            "/holdings/acme/finance/documents/sales/x/%2e%2e/receipts/receipt-1",
            "/holdings/acme/finance/documents/sales/receipts/receipt-1%2f",
            "/holdings/acme/finance%5cdocuments/sales/receipts/receipt-1",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Rejected,
                "{candidate}"
            );
            assert_eq!(
                select_route_with_identity(holding.host, &Method::POST, candidate, &authed, false),
                Route::Rejected,
                "POST {candidate}"
            );
            assert_eq!(
                finance_sales_receipt_sso_location(
                    holding.host,
                    &Method::GET,
                    candidate,
                    &cookie_headers(&[]),
                ),
                None,
                "sso {candidate}"
            );
            assert_eq!(
                decide(holding.host, Method::GET, candidate, None),
                Decision::GenericNotFound,
                "decide {candidate}"
            );
        }
    }

    #[test]
    fn finance_sales_receipt_scoped_requires_cookie_for_get_head_only() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        let anon = cookie_headers(&[]);
        for candidate in [
            "/holdings/acme/branches/bkk/finance/documents/sales/receipts",
            "/holdings/acme/branches/bkk/finance/documents/sales/receipts?view=full",
            "/holdings/acme/branches/bkk/finance/documents/sales/receipts/receipt-1",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/receipt:2026.01_1-9",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/r1",
            "/holdings/acme/departments/main/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/bkk-1_2/departments/ops-3/finance/documents/sales/receipts/r1?view=full",
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Native,
                    "{method} {candidate}"
                );
                assert!(
                    finance_sales_receipt_sso_location(holding.host, &method, candidate, &anon)
                        .is_some(),
                    "sso {method} {candidate}"
                );
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &anon, false),
                    Route::Fallback,
                    "anon {method} {candidate}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Fallback,
                    "{method} {candidate}"
                );
                assert_eq!(
                    finance_sales_receipt_sso_location(holding.host, &method, candidate, &anon),
                    None,
                    "sso {method} {candidate}"
                );
            }
            assert_eq!(
                finance_sales_receipt_sso_location(holding.host, &Method::GET, candidate, &authed),
                None,
                "sso authed {candidate}"
            );
        }
        assert_eq!(
            select_route(
                "northstar.jesadakorn.com",
                "/holdings/northstar/branches/main/departments/ops/finance/documents/sales/receipts/r1",
                &authed
            ),
            Route::Native
        );
        assert_eq!(
            select_route(
                holding.host,
                &format!(
                    "/holdings/acme/branches/{}/finance/documents/sales/receipts",
                    "b".repeat(128)
                ),
                &authed
            ),
            Route::Native
        );
        assert_eq!(
            select_route(
                holding.host,
                &format!(
                    "/holdings/acme/branches/main/departments/{}/finance/documents/sales/receipts/r1",
                    "d".repeat(128)
                ),
                &authed
            ),
            Route::Native
        );
        assert_eq!(
            finance_sales_receipt_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1",
                &anon
            )
            .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Ffinance%2Fdocuments%2Fsales%2Freceipts%2Fr1"
            )
        );
        assert_eq!(
            finance_sales_receipt_sso_location(
                holding.host,
                &Method::GET,
                "/holdings/acme/branches/main/finance/documents/sales/receipts?view=full&code=x&state=y&token=z",
                &anon
            )
            .as_deref(),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Ffinance%2Fdocuments%2Fsales%2Freceipts%3Fview%3Dfull"
            )
        );
        assert_eq!(
            finance_sales_receipt_sso_location(
                "northstar.jesadakorn.com",
                &Method::GET,
                "/holdings/acme/branches/main/finance/documents/sales/receipts",
                &anon
            ),
            None
        );
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(
                select_route(
                    holding.host,
                    "/holdings/acme/departments/ops/finance/documents/sales/receipts/r1",
                    &headers
                ),
                Route::Fallback
            );
        }
        assert_eq!(
            decide(
                holding.host,
                Method::GET,
                "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1",
                None
            ),
            Decision::ForwardHolding(holding)
        );
    }

    #[test]
    fn finance_sales_receipt_scoped_invalid_fallback_and_encoded_rejected() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["__Host-erpx-product=tok-1"]);
        let anon = cookie_headers(&[]);
        let overlong_branch = format!(
            "/holdings/acme/branches/{}/finance/documents/sales/receipts",
            "b".repeat(129)
        );
        let overlong_department = format!(
            "/holdings/acme/departments/{}/finance/documents/sales/receipts/r1",
            "d".repeat(129)
        );
        let overlong_id = format!(
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/{}",
            "x".repeat(129)
        );
        for candidate in [
            "/holdings/acme/branches/MAIN/finance/documents/sales/receipts",
            "/holdings/acme/departments/OPS/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/departments/OPS/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/branches/main/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/departments/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/r1/",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/r1/extra",
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1/overview",
            "/holdings/acme/@record/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/@record/finance/documents/sales/receipts",
            "/holdings/acme/departments/ops/@record/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/main/departments/ops/@record/finance/documents/sales/receipts/r1",
            "/holdings/acme/companies/co-1/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/companies/co-1/finance/documents/sales/receipts/r1",
            "/holdings/northstar/branches/main/finance/documents/sales/receipts",
            "/holdings/northstar/branches/main/departments/ops/finance/documents/sales/receipts/r1",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/%2e%2e",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/a%2f1",
            "/holdings/acme/departments/ops/finance/documents/sales/receipts/has%20space",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/a\\b",
            "/holdings/acme/branches//main/finance/documents/sales/receipts",
            overlong_branch.as_str(),
            overlong_department.as_str(),
            overlong_id.as_str(),
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Fallback,
                "{candidate}"
            );
            assert_eq!(
                finance_sales_receipt_sso_location(holding.host, &Method::GET, candidate, &anon),
                None,
                "sso {candidate}"
            );
        }
        for candidate in [
            "/holdings/acme/branches/%6dain/finance/documents/sales/receipts",
            "/holdings/acme/branches/%6dain/finance/documents/sales/receipts/r1",
            "/holdings/acme/departments/%6fps/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/departments/%6fps/finance/documents/sales/receipts/r1",
            "/holdings/%61cme/branches/main/finance/documents/sales/receipts",
            "/holdings/acme/branches/main/finance/documents/sales/%72eceipts",
            "/holdings/acme/branches/main/finance/documents/sales/receipts/receipt%2d1",
            "/holdings/acme/branches/main/finance/%2e/documents/sales/receipts",
            "/holdings/acme/branches/%256dain/finance/documents/sales/receipts",
        ] {
            assert_eq!(
                select_route(holding.host, candidate, &authed),
                Route::Rejected,
                "{candidate}"
            );
            assert_eq!(
                select_route_with_identity(holding.host, &Method::POST, candidate, &authed, false),
                Route::Rejected,
                "POST {candidate}"
            );
            assert_eq!(
                finance_sales_receipt_sso_location(holding.host, &Method::GET, candidate, &anon),
                None,
                "sso {candidate}"
            );
            assert_eq!(
                decide(holding.host, Method::GET, candidate, None),
                Decision::GenericNotFound,
                "decide {candidate}"
            );
        }
    }

    #[tokio::test]
    async fn finance_sales_receipt_cutover_sso_native_and_noncanonical_refused() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let path = "/holdings/acme/finance/documents/sales/receipts/receipt-1";
        let (status, headers, body) = call_cutover_headers(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/finance/documents/sales/receipts/receipt-1?view=full&code=x",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%2Fsales%2Freceipts%2Freceipt-1%3Fview%3Dfull"
            )
        );
        assert_eq!(body, "");
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            path,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(router.clone(), Method::POST, holding.host, path, None)
            .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/%61cme/finance/documents/sales/receipts/receipt-1",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not Found\n");
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn finance_sales_receipt_scoped_cutover_sso_native_and_noncanonical_refused() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, headers, body) = call_cutover_headers(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/branches/main/departments/ops/finance/documents/sales/receipts/r1?view=full&code=x",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers.get(header::LOCATION).and_then(|v| v.to_str().ok()),
            Some(
                "https://acme.jesadakorn.com/sso/start?next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Ffinance%2Fdocuments%2Fsales%2Freceipts%2Fr1%3Fview%3Dfull"
            )
        );
        assert_eq!(body, "");
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/departments/ops/finance/documents/sales/receipts",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            "/holdings/acme/branches/main/finance/documents/sales/receipts/r1",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/branches/%6dain/finance/documents/sales/receipts/r1",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not Found\n");
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    struct Marked {
        body: &'static str,
        calls: Arc<AtomicUsize>,
    }

    impl Exchange for Marked {
        fn call<'a>(
            &'a self,
            _request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(UpstreamResponse {
                    status: StatusCode::OK,
                    headers: HeaderMap::new(),
                    body: axum::body::Body::from(self.body),
                })
            })
        }
    }

    async fn call_cutover(
        router: Router,
        method: Method,
        host: &str,
        uri: &str,
        cookie: Option<&str>,
    ) -> (StatusCode, String) {
        let mut builder = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        let request = builder.body(axum::body::Body::empty()).unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    async fn call_cutover_headers(
        router: Router,
        method: Method,
        host: &str,
        uri: &str,
        cookie: Option<&str>,
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        let request = builder.body(axum::body::Body::empty()).unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn cutover_dispatches_native_or_fallback_without_retry() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            "/api/v1/holdings/acme/iam",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            "/api/v1/holdings/acme/iam",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/api/health",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
        let (status, _) = call_cutover(
            router,
            Method::GET,
            RETIRED_CONSOLE_HOST,
            "/api/v1/holdings/acme/iam",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cutover_native_failure_is_bad_gateway_without_fallback_retry() {
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Down),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let (status, body) = call_cutover(
            router,
            Method::POST,
            HOLDINGS[0].host,
            "/api/v1/holdings/acme/iam",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::BAD_GATEWAY, "Bad Gateway\n")
        );
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn web_route_allowlist_and_rejection() {
        let holding = HOLDINGS[0].host;
        for (path, expected) in [
            ("/blitz", WebRoute::Bundle("/blitz")),
            ("/blitz/", WebRoute::Bundle("/blitz")),
            ("/blitz/index.html", WebRoute::Bundle("/blitz")),
            (
                "/blitz/wasm/erpx-launcher_bg.wasm",
                WebRoute::Bundle("/blitz"),
            ),
            ("/dom/wasm/erpx-launcher.js?v=1", WebRoute::Bundle("/dom")),
            ("/dom/holdings/acme/home", WebRoute::Bundle("/dom")),
        ] {
            assert_eq!(select_web_route(holding, path), expected, "{path}");
        }
        for path in [
            "/",
            "/holdings/acme/home",
            "/api/health",
            "/blitzlike/wasm/x.js",
            "/BLITZ/wasm/x.js",
            "/%62litz/index.html",
            "/domx",
            "/favicon.ico",
        ] {
            assert_eq!(select_web_route(holding, path), WebRoute::Legacy, "{path}");
        }
        for host in [ACCOUNT_HOST, RETIRED_CONSOLE_HOST, "unknown.test"] {
            assert_eq!(
                select_web_route(host, "/blitz/index.html"),
                WebRoute::Legacy,
                "{host}"
            );
        }
        for path in [
            "/blitz/../secret",
            "/blitz/./index.html",
            "/blitz//index.html",
            "/blitz/%2e%2e/secret",
            "/blitz/wasm/%2e%2e%2fsecret",
            "/blitz/wasm%2f..%2fsecret",
            "/blitz/wasm\\..\\secret",
            "/blitz/%5c..%5csecret",
            "/blitz/%zz",
            "/blitz/%252e%252e/secret",
            "/blitz/wasm/%252e%252e%252fsecret",
            "/blitz/%252e%252e%255csecret",
            "/%62litz/%2e%2e/secret",
            "/blitz%2f%2e%2e%2fsecret",
            "/dom//wasm/x.js",
        ] {
            assert_eq!(
                select_web_route(holding, path),
                WebRoute::Rejected,
                "{path}"
            );
        }
    }

    struct WebStub {
        status: StatusCode,
        content_type: &'static str,
        calls: Arc<AtomicUsize>,
        paths: Arc<std::sync::Mutex<Vec<String>>>,
        seen: Arc<std::sync::Mutex<Vec<(Option<String>, Option<String>, Option<String>)>>>,
    }

    impl Exchange for WebStub {
        fn call<'a>(
            &'a self,
            request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.paths
                    .lock()
                    .unwrap()
                    .push(request.path_and_query.clone());
                self.seen.lock().unwrap().push((
                    request
                        .headers
                        .get(header::COOKIE)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                    request
                        .headers
                        .get(header::AUTHORIZATION)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                    request
                        .headers
                        .get(HeaderName::from_static("x-erpx-context-proof"))
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                ));
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static(self.content_type),
                );
                headers.insert(
                    header::SET_COOKIE,
                    HeaderValue::from_static("web=1; Path=/"),
                );
                Ok(UpstreamResponse {
                    status: self.status,
                    headers,
                    body: axum::body::Body::from(b"web".to_vec()),
                })
            })
        }
    }

    async fn call_web(
        router: Router,
        method: Method,
        host: &str,
        uri: &str,
        cookie: Option<&str>,
    ) -> (StatusCode, HeaderMap, String) {
        let mut builder = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host);
        if let Some(cookie) = cookie {
            builder = builder.header(header::COOKIE, cookie);
        }
        let request = builder.body(axum::body::Body::empty()).unwrap();
        let response = router.oneshot(request).await.unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn web_cutover_serves_bundle_without_hijacking_legacy() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let web_paths = Arc::new(std::sync::Mutex::new(Vec::new()));
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(WebStub {
                status: StatusCode::OK,
                content_type: "application/octet-stream",
                calls: web_calls.clone(),
                paths: web_paths.clone(),
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, headers, body) = call_web(
            router.clone(),
            Method::GET,
            holding.host,
            "/blitz/wasm/erpx-launcher_bg.wasm",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "web"));
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "application/wasm"
        );
        assert_eq!(headers[header::CACHE_CONTROL].to_str().unwrap(), "no-cache");
        let (status, headers, _) = call_web(
            router.clone(),
            Method::GET,
            holding.host,
            "/blitz/holdings/acme/home?tab=1",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "text/html; charset=utf-8"
        );
        assert_eq!(headers[header::CACHE_CONTROL].to_str().unwrap(), "no-cache");
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/home",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            "/api/v1/holdings/acme/iam",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        assert_eq!(
            web_paths.lock().unwrap().clone(),
            vec![
                "/blitz/wasm/erpx-launcher_bg.wasm".to_owned(),
                "/blitz/index.html?tab=1".to_owned()
            ]
        );
        let (status, _, body) = call_web(
            router.clone(),
            Method::POST,
            holding.host,
            "/blitz/index.html",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            holding.host,
            "/blitz/%2e%2e/secret",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        let (status, _, _) = call_web(
            router,
            Method::GET,
            RETIRED_CONSOLE_HOST,
            "/blitz/index.html",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(web_calls.load(Ordering::SeqCst), 2);
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn web_cutover_without_web_exchange_falls_back_unchanged() {
        let fallback_calls = Arc::new(AtomicUsize::new(0));
        let fallback_paths = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(WebStub {
                status: StatusCode::OK,
                content_type: "application/octet-stream",
                calls: fallback_calls.clone(),
                paths: fallback_paths.clone(),
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        let (status, headers, _) = call_web(
            router,
            Method::GET,
            HOLDINGS[0].host,
            "/blitz/holdings/acme/home",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "application/octet-stream"
        );
        assert_eq!(fallback_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            fallback_paths.lock().unwrap().clone(),
            vec!["/blitz/holdings/acme/home".to_owned()]
        );
    }

    #[tokio::test]
    async fn web_upstream_error_keeps_upstream_content_type() {
        let router = proxy_cutover_web(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(WebStub {
                status: StatusCode::NOT_FOUND,
                content_type: "application/octet-stream",
                calls: Arc::new(AtomicUsize::new(0)),
                paths: Arc::new(std::sync::Mutex::new(Vec::new())),
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        let (status, headers, _) = call_web(
            router,
            Method::GET,
            HOLDINGS[0].host,
            "/blitz/wasm/missing.wasm",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "application/octet-stream"
        );
        assert!(!headers.contains_key(header::CACHE_CONTROL));
    }

    #[tokio::test]
    async fn cutover_dispatches_catalog_verify_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            CATALOG_VERIFY_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            CATALOG_VERIFY_PATH,
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            ACCOUNT_HOST,
            CATALOG_VERIFY_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
        let (status, _) = call_cutover(
            router,
            Method::POST,
            RETIRED_CONSOLE_HOST,
            CATALOG_VERIFY_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cutover_dispatches_sign_out_to_native_on_holding_hosts() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            SIGN_OUT_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            holding.host,
            SIGN_OUT_PATH,
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::POST,
            ACCOUNT_HOST,
            SIGN_OUT_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            SIGN_OUT_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
        let (status, _) = call_cutover(
            router,
            Method::POST,
            RETIRED_CONSOLE_HOST,
            SIGN_OUT_PATH,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn cutover_dispatches_learn_pages_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let list = "/holdings/acme/knowledge/learning/settings/learners";
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            list,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            holding.host,
            "/holdings/acme/knowledge/learning/settings/learners/person-1",
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, body) =
            call_cutover(router.clone(), Method::GET, holding.host, list, None).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, body) = call_cutover(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            list,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
        let (status, _) = call_cutover(
            router,
            Method::GET,
            RETIRED_CONSOLE_HOST,
            list,
            Some("__Host-erpx-product=tok-1"),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn cutover_selects_native_for_sales_order_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1?recordSection=overview",
            "/holdings/acme/@record/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/departments/sales/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/departments/sales/@record/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/departments/sales/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/bkk/departments/sales/@record/customers-sales/sales/documents/sales/o1/overview",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/customers-sales/sales/documents/sales/o1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        let record = "/holdings/acme/customers-sales/sales/documents/sales/o1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, record, &headers), Route::Fallback);
        }
        let overlong = format!(
            "/holdings/acme/customers-sales/sales/documents/sales/{}",
            "a".repeat(201)
        );
        for (host, path) in [
            (ACCOUNT_HOST, record),
            (RETIRED_CONSOLE_HOST, record),
            ("unknown.test", record),
            (
                holding.host,
                "/holdings/northstar/customers-sales/sales/documents/sales/o1",
            ),
            (
                holding.host,
                "/holdings/ACME/customers-sales/sales/documents/sales/o1",
            ),
            (
                holding.host,
                "/holdings/%61cme/customers-sales/sales/documents/sales/o1",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/sales/o1/notes",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/quote/o1",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/sales/o1/overview/extra",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/sales/o1/",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/sales/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/customers-sales/sales/documents/sales/o%31",
            ),
            (
                holding.host,
                "/holdings/acme/branches/BKK/customers-sales/sales/documents/sales/o1",
            ),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
        assert_eq!(
            select_route(holding.host, &overlong, &authed),
            Route::Fallback
        );
    }

    #[test]
    fn cutover_selects_native_for_assets_register_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/services/assets/register",
            "/holdings/acme/services/assets/register?q=pump",
            "/holdings/acme/services/assets/register/ast-1",
            "/holdings/acme/services/assets/register/ast-1/overview",
            "/holdings/acme/services/assets/register/ast-1?tab=pay",
            "/holdings/acme/services/assets/accounting/f1",
            "/holdings/acme/services/assets/accounting/f1?tab=pay",
            "/holdings/acme/services/assets/maintenance",
            "/holdings/acme/services/assets/maintenance?x=1",
            "/holdings/acme/services/assets/maintenance/w1",
            "/holdings/acme/services/assets/maintenance/w1?x=1",
            "/holdings/acme/services/assets/plans",
            "/holdings/acme/services/assets/plans?x=1",
            "/holdings/acme/services/assets/plans/p1",
            "/holdings/acme/services/assets/plans/p1?x=1",
            "/holdings/acme/branches/bkk/services/assets/plans",
            "/holdings/acme/branches/bkk/services/assets/plans/p1",
            "/holdings/acme/departments/ops/services/assets/plans/p1",
            "/holdings/acme/branches/bkk/departments/ops/services/assets/plans/p1",
            "/holdings/acme/@record/services/assets/register/ast-1",
            "/holdings/acme/@record/services/assets/register/ast-1/overview",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/services/assets/register/ast-1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/services/assets/plans/p1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/branches/bkk/departments/ops/services/assets/plans/p1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/services/assets/maintenance/w1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        for path in [
            "/holdings/acme/services/assets/maintenance",
            "/holdings/acme/services/assets/maintenance/w1",
            "/holdings/acme/services/assets/plans",
            "/holdings/acme/services/assets/plans/p1",
            "/holdings/acme/branches/bkk/services/assets/plans/p1",
            "/holdings/acme/departments/ops/services/assets/plans",
        ] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, path, &authed, false),
                    Route::Native,
                    "{method} {path}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, path, &authed, false),
                    Route::Fallback,
                    "{method} {path}"
                );
            }
            assert_eq!(
                select_route_with_identity(
                    holding.host,
                    &Method::GET,
                    path,
                    &cookie_headers(&[]),
                    false
                ),
                Route::Fallback,
                "GET {path} unauthed"
            );
        }
        let record = "/holdings/acme/services/assets/register/ast-1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, record, &headers), Route::Fallback);
        }
        let overlong = format!(
            "/holdings/acme/services/assets/register/{}",
            "a".repeat(181)
        );
        for (host, path) in [
            (ACCOUNT_HOST, record),
            (RETIRED_CONSOLE_HOST, record),
            ("unknown.test", record),
            (
                holding.host,
                "/holdings/northstar/services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/ACME/services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/%61cme/services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/register/ast-1/overview/extra",
            ),
            (holding.host, "/holdings/acme/services/assets/register/ast-1/"),
            (holding.host, "/holdings/acme/services/assets/register/"),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/register",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/services/assets/register",
            ),
            (holding.host, "/holdings/acme/services/assets/register/.."),
            (holding.host, "/holdings/acme/services/assets/register/%2e%2e"),
            (holding.host, "/holdings/acme/services/assets/register/ast%201"),
            (
                holding.host,
                "/holdings/acme/services\\assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings//services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/acme/departments/ops/services/assets/register/ast-1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/register/ast-1/history",
            ),
            (holding.host, "/holdings/acme/services/assets"),
            (
                holding.host,
                "/holdings/acme/services/assets/maintenance/w1/overview",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/maintenance/w1/history",
            ),
            (holding.host, "/holdings/acme/services/assets/maintenance/w1/"),
            (holding.host, "/holdings/acme/services/assets/maintenance/"),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/maintenance",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/acme/departments/ops/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/maintenance/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/maintenance/a%2f1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/maintenance/a%20b",
            ),
            (
                holding.host,
                "/holdings/northstar/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/ACME/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/%61cme/services/assets/maintenance/w1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/plans/p1/overview",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/plans/p1/history",
            ),
            (holding.host, "/holdings/acme/services/assets/plans/p1/"),
            (holding.host, "/holdings/acme/services/assets/plans/"),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/plans",
            ),
            (
                holding.host,
                "/holdings/acme/branches//services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/BKK/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/departments/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/departments/ops/branches/bkk/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/@record/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/services/assets/plans/p1/overview",
            ),
            (
                holding.host,
                "/holdings/northstar/branches/bkk/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/plans/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/plans/a%2f1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/plans/a%20b",
            ),
            (
                holding.host,
                "/holdings/northstar/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/ACME/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/%61cme/services/assets/plans/p1",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/accounting",
            ),
            (
                holding.host,
                "/holdings/acme/services/assets/accounting/f1/overview",
            ),
            (
                holding.host,
                "/holdings/acme/@record/services/assets/accounting/f1",
            ),
            (holding.host, "/holdings/acme/services/assets/accounting/f1/"),
            (holding.host, "/holdings/acme/services/assets/bogus/a1"),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
        assert_eq!(
            select_route(holding.host, &overlong, &authed),
            Route::Fallback
        );
        let overlong_maintenance = format!(
            "/holdings/acme/services/assets/maintenance/{}",
            "a".repeat(181)
        );
        assert_eq!(
            select_route(holding.host, &overlong_maintenance, &authed),
            Route::Fallback
        );
        let overlong_plans = format!(
            "/holdings/acme/services/assets/plans/{}",
            "a".repeat(181)
        );
        assert_eq!(
            select_route(holding.host, &overlong_plans, &authed),
            Route::Fallback
        );
        let maintenance = "/holdings/acme/services/assets/maintenance/w1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(
                select_route(holding.host, maintenance, &headers),
                Route::Fallback
            );
        }
        for (host, path) in [
            (ACCOUNT_HOST, maintenance),
            (RETIRED_CONSOLE_HOST, maintenance),
            ("unknown.test", maintenance),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
        let plans = "/holdings/acme/services/assets/plans/p1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(
                select_route(holding.host, plans, &headers),
                Route::Fallback
            );
        }
        for (host, path) in [
            (ACCOUNT_HOST, plans),
            (RETIRED_CONSOLE_HOST, plans),
            ("unknown.test", plans),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[tokio::test]
    async fn cutover_dispatches_sales_order_pages_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let record = "/holdings/acme/customers-sales/sales/documents/sales/o1";
        let scoped = "/holdings/acme/branches/bkk/@record/customers-sales/sales/documents/sales/o1/overview";
        for path in [record, scoped] {
            let (status, body) = call_cutover(
                router.clone(),
                Method::GET,
                holding.host,
                path,
                Some("__Host-erpx-product=tok-1"),
            )
            .await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{path}");
        }
        let (status, body) =
            call_cutover(router.clone(), Method::GET, holding.host, record, None).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cutover_dispatches_assets_register_pages_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let record = "/holdings/acme/services/assets/register/ast-1";
        let list = "/holdings/acme/services/assets/register";
        let accounting = "/holdings/acme/services/assets/accounting/f1";
        let maintenance_list = "/holdings/acme/services/assets/maintenance";
        let maintenance = "/holdings/acme/services/assets/maintenance/w1";
        let plans_list = "/holdings/acme/services/assets/plans";
        let plans = "/holdings/acme/services/assets/plans/p1";
        let plans_branch =
            "/holdings/acme/branches/bkk/departments/ops/services/assets/plans/p1";
        for path in [
            list,
            record,
            "/holdings/acme/services/assets/register/ast-1/overview",
            accounting,
            maintenance_list,
            maintenance,
            plans_list,
            plans,
            plans_branch,
        ] {
            let (status, body) = call_cutover(
                router.clone(),
                Method::GET,
                holding.host,
                path,
                Some("__Host-erpx-product=tok-1"),
            )
            .await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{path}");
        }
        for path in [
            list,
            record,
            accounting,
            plans_branch,
            maintenance_list,
            maintenance,
            plans_list,
            plans,
        ] {
            let (status, body) =
                call_cutover(router.clone(), Method::GET, holding.host, path, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"), "{path}");
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 9);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 8);
    }


    #[tokio::test]
    async fn cutover_dispatches_apps_staff_task_pages_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let list = "/holdings/acme/staff-tasks";
        let record = "/holdings/acme/projects-routines/tasks/t1/overview";
        for path in [list, record] {
            let (status, body) = call_cutover(
                router.clone(),
                Method::GET,
                holding.host,
                path,
                Some("__Host-erpx-product=tok-1"),
            )
            .await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{path}");
        }
        let (status, body) =
            call_cutover(router.clone(), Method::GET, holding.host, list, None).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn cutover_selects_native_for_projects_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/projects-routines",
            "/holdings/acme/projects-routines/projects",
            "/holdings/acme/projects-routines/projects/p1",
            "/holdings/acme/projects-routines/projects/p1/tasks",
            "/holdings/acme/projects-routines/projects/p1/wbs",
            "/holdings/acme/projects-routines/projects/p1/milestones",
            "/holdings/acme/projects-routines/projects/p1/members",
            "/holdings/acme/projects-routines/projects/p1/graph",
            "/holdings/acme/projects-routines/projects/p1/tasks/new",
            "/holdings/acme/projects-routines/projects/p1?recordSection=actuals",
            "/holdings/acme/projects-routines/projects/settings",
            "/holdings/acme/projects-routines/projects/settings/workers?accountId=a1",
            "/holdings/acme/projects-routines/projects/settings/workers/person-9?personId=person-9",
            "/holdings/acme/@record/projects-routines/projects/p1/overview",
            "/holdings/acme/branches/bkk/projects-routines/projects/p1",
            "/holdings/acme/departments/ops/projects-routines/projects/p1/tasks",
            "/holdings/acme/branches/bkk/departments/ops/@record/projects-routines/projects/p1/structure",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/projects-routines/projects/p1",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        let record = "/holdings/acme/projects-routines/projects/p1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, record, &headers), Route::Fallback);
        }
        let overlong = format!(
            "/holdings/acme/projects-routines/projects/{}",
            "a".repeat(101)
        );
        for (host, path) in [
            (ACCOUNT_HOST, record),
            (RETIRED_CONSOLE_HOST, record),
            ("unknown.test", record),
            (
                holding.host,
                "/holdings/northstar/projects-routines/projects/p1",
            ),
            (
                holding.host,
                "/holdings/%61cme/projects-routines/projects/p1",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/projects/p1/history",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/projects/p1/",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/projects/settings/overview",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/projects/%2e%2e",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/projects/p%201",
            ),
            (
                holding.host,
                "/holdings/acme/projects-routines/other",
            ),
            (
                holding.host,
                "/holdings/acme/branches/BKK/projects-routines/projects/p1",
            ),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
        assert_eq!(
            select_route(holding.host, &overlong, &authed),
            Route::Fallback
        );
    }

    #[tokio::test]
    async fn cutover_dispatches_projects_pages_to_native_with_product_cookie() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let holding = HOLDINGS[0];
        let index = "/holdings/acme/projects-routines";
        let record = "/holdings/acme/projects-routines/projects/p1";
        let typed = "/holdings/acme/projects-routines/projects/p1/wbs";
        let worker = "/holdings/acme/projects-routines/projects/settings/workers/person-9";
        for path in [index, record, typed, worker] {
            let (status, body) = call_cutover(
                router.clone(),
                Method::GET,
                holding.host,
                path,
                Some("__Host-erpx-product=tok-1"),
            )
            .await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{path}");
        }
        for path in [index, record, worker] {
            let (status, body) =
                call_cutover(router.clone(), Method::GET, holding.host, path, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 4);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn cutover_selects_native_for_legal_record_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/services/legal/contract/c1/documents",
            "/holdings/acme/services/legal/contract/c1/activity",
            "/holdings/acme/services/legal/request/r1/documents?section=documents",
            "/legal/acme/contract/c1/documents",
            "/legal/acme/matter/m1/activity?recordSection=activity",
            "/holdings/acme/@record/services/legal/template/t1/documents",
            "/holdings/acme/branches/main/services/legal/rule/r1/activity",
            "/holdings/acme/departments/ops/services/legal/license/l1/documents",
            "/holdings/acme/branches/main/departments/ops/@record/services/legal/compliance/k1/documents",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        let page = "/holdings/acme/services/legal/contract/c1/documents";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, page, &headers), Route::Fallback);
        }
        for (host, path) in [
            (ACCOUNT_HOST, page),
            (RETIRED_CONSOLE_HOST, page),
            ("unknown.test", page),
            (
                holding.host,
                "/holdings/northstar/services/legal/contract/c1/documents",
            ),
            (
                holding.host,
                "/holdings/ACME/services/legal/contract/c1/documents",
            ),
            (
                holding.host,
                "/holdings/%61cme/services/legal/contract/c1/documents",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/contract/c1/overview",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/contract/c1/holds",
            ),
            (holding.host, "/holdings/acme/services/legal/contract/c1"),
            (
                holding.host,
                "/holdings/acme/services/legal/citations/c9/documents",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/bogus/c1/documents",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/contract/c1/documents/extra",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/contract/c1/documents/",
            ),
            (
                holding.host,
                "/holdings/acme/services/legal/contract/has%20space/documents",
            ),
            (
                holding.host,
                "/holdings/acme/bogus/services/legal/contract/c1/documents",
            ),
            (holding.host, "/legal/acme/contract/c1/overview"),
            (holding.host, "/legal/acme/contract/c1"),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[test]
    fn cutover_selects_native_for_customer_portal_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/customer-portal/acme",
            "/customer-portal/acme?order=binding-1",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/customer-portal/acme",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        let page = "/customer-portal/acme";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, page, &headers), Route::Fallback);
        }
        for (host, path) in [
            (ACCOUNT_HOST, page),
            (RETIRED_CONSOLE_HOST, page),
            ("unknown.test", page),
            (holding.host, "/customer-portal/northstar"),
            (holding.host, "/customer-portal/tickets"),
            (holding.host, "/customer-portal/enroll"),
            (holding.host, "/customer-portal/ACME"),
            (holding.host, "/customer-portal/%61cme"),
            (holding.host, "/customer-portal/acme/tickets"),
            (holding.host, "/customer-portal/acme/"),
            (holding.host, "/customer-portal/acme/.."),
            (holding.host, "/customer-portal/acme/%2e%2e"),
            (holding.host, "/customer-portal\\acme"),
            (holding.host, "//customer-portal/acme"),
            (holding.host, "/customer-portal"),
            (holding.host, "/customer-portal/"),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
        for slug in ["tickets", "enroll"] {
            let reserved = Holding {
                slug,
                ..*holding
            };
            assert!(!customer_portal_page_shape(
                &reserved,
                &format!("/customer-portal/{slug}")
            ));
        }
    }

    #[test]
    fn cutover_selects_native_for_apps_staff_task_pages_with_product_cookie() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        for path in [
            "/holdings/acme/staff-tasks",
            "/holdings/acme/staff-tasks/",
            "/holdings/acme/staff-tasks?queue=todo",
            "/holdings/acme/staff-tasks?queue=waiting&q=Dock+check&new=task",
            "/holdings/acme/staff-tasks?queue=completed&q=%44ock",
            "/holdings/acme/staff-tasks?new=",
            "/holdings/acme/staff-tasks?recordSection=overview",
            "/holdings/acme/staff-tasks?section=record",
            "/holdings/acme/projects-routines/tasks/t1",
            "/holdings/acme/projects-routines/tasks/t1/overview",
            "/holdings/acme/projects-routines/tasks/t1?recordSection=overview",
            "/holdings/acme/projects-routines/tasks/t1?section=record",
            "/holdings/acme/projects-routines/tasks/t1/overview?section=overview",
            "/holdings/acme/projects-routines/tasks/a%3Fb",
            "/holdings/acme/projects-routines/tasks/caf%C3%A9",
            "/holdings/acme/projects-routines/tasks/t%401",
        ] {
            assert_eq!(
                select_route(holding.host, path, &authed),
                Route::Native,
                "{path}"
            );
        }
        assert_eq!(
            select_route(
                "ACME.JESADAKORN.COM:443",
                "/holdings/acme/staff-tasks",
                &cookie_headers(&["__Host-erpx-product=tok-1"]),
            ),
            Route::Native
        );
        let page = "/holdings/acme/projects-routines/tasks/t1";
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(select_route(holding.host, page, &headers), Route::Fallback);
        }
        let overlong = format!(
            "/holdings/acme/projects-routines/tasks/{}",
            "x".repeat(181)
        );
        for (host, path) in [
            (ACCOUNT_HOST, page),
            (RETIRED_CONSOLE_HOST, page),
            ("unknown.test", page),
            (holding.host, "/holdings/northstar/staff-tasks"),
            (holding.host, "/holdings/ACME/staff-tasks"),
            (holding.host, "/holdings/%61cme/staff-tasks"),
            (holding.host, "/holdings/acme/staff-tasks/t1"),
            (holding.host, "/holdings/acme/staff-tasks//"),
            (holding.host, "/holdings/acme/staff-tasks/extra"),
            (holding.host, "/holdings/acme/projects-routines/tasks"),
            (holding.host, "/holdings/acme/projects-routines/tasks/new"),
            (holding.host, "/holdings/acme/projects-routines/tasks/%6eew"),
            (holding.host, "/holdings/acme/projects-routines/tasks/t1/"),
            (holding.host, "/holdings/acme/projects-routines/tasks/t1/history"),
            (holding.host, "/holdings/acme/projects-routines/tasks/t1/Overview"),
            (holding.host, "/holdings/acme/projects-routines/tasks/t1/overview/extra"),
            (holding.host, "/holdings/acme/projects-routines/tasks/a%2Fb"),
            (holding.host, "/holdings/acme/projects-routines/tasks/a%20b"),
            (holding.host, "/holdings/acme/projects-routines/tasks/a%25b"),
            (holding.host, "/holdings/acme/projects-routines/tasks/%zz"),
            (holding.host, "/holdings/acme/projects-routines/tasks/%2e%2e"),
            (holding.host, "/holdings/acme/@record/staff-tasks"),
            (holding.host, "/holdings/acme/branches/bkk/staff-tasks"),
            (
                holding.host,
                "/holdings/acme/branches/bkk/projects-routines/tasks/t1",
            ),
            (holding.host, overlong.as_str()),
        ] {
            assert_eq!(
                select_route(host, path, &authed),
                Route::Fallback,
                "{host} {path}"
            );
        }
    }

    #[tokio::test]
    async fn web_cutover_strips_cookies_and_authorization_from_bundle_requests() {
        let web_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = proxy_cutover_web(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(WebStub {
                status: StatusCode::OK,
                content_type: "application/octet-stream",
                calls: Arc::new(AtomicUsize::new(0)),
                paths: Arc::new(std::sync::Mutex::new(Vec::new())),
                seen: web_seen.clone(),
            }),
        );
        let request = HttpRequest::builder()
            .method(Method::GET)
            .uri("/blitz/wasm/erpx-launcher_bg.wasm")
            .header(header::HOST, HOLDINGS[0].host)
            .header(header::COOKIE, "__Host-erpx-product=tok-1; session=abc")
            .header(header::AUTHORIZATION, "Bearer secret-token")
            .header("x-erpx-context-proof", "proof-abc")
            .body(axum::body::Body::empty())
            .unwrap();
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let seen = web_seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        assert!(!response.headers().contains_key(header::SET_COOKIE));
        assert!(seen[0].0.is_none() && seen[0].1.is_none() && seen[0].2.is_none());
    }

    #[test]
    fn support_standalone_desk_detail_requires_cookie_for_get_head_only() {
        let holding = &HOLDINGS[0];
        let authed = cookie_headers(&["theme=dark; __Host-erpx-product=tok-1"]);
        let path = "/support/acme/desk/req-1";
        for candidate in [path, "/support/acme/desk/req-1?recordSection=overview"] {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    select_route_with_identity(holding.host, &method, candidate, &authed, false),
                    Route::Native,
                    "{method} {candidate}"
                );
            }
        }
        assert_eq!(select_route(holding.host, path, &authed), Route::Native);
        assert_eq!(
            select_route("ACME.JESADAKORN.COM:443", path, &authed),
            Route::Native
        );
        let boundary = format!("/support/acme/desk/{}", "r".repeat(200));
        assert_eq!(select_route(holding.host, &boundary, &authed), Route::Native);
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            assert_eq!(
                select_route_with_identity(holding.host, &method, path, &authed, false),
                Route::Fallback,
                "{method}"
            );
        }
        for headers in [
            cookie_headers(&[]),
            cookie_headers(&["theme=dark"]),
            cookie_headers(&["__Host-erpx-product="]),
            cookie_headers(&["__Host-erpx-product=tok-1; __Host-erpx-product=tok-2"]),
        ] {
            assert_eq!(
                select_route(holding.host, path, &headers),
                Route::Fallback
            );
        }
        for (host, candidate) in [
            (ACCOUNT_HOST, path),
            (RETIRED_CONSOLE_HOST, path),
            ("northstar.jesadakorn.com", path),
            (holding.host, "/support/northstar/desk/req-1"),
            (holding.host, "/support/ACME/desk/req-1"),
            (holding.host, "/support/%61cme/desk/req-1"),
            (holding.host, "/support/acme/%64esk/req-1"),
            (holding.host, "/support/acme/desk"),
            (holding.host, "/support/acme/desk/"),
            (holding.host, "/support/acme/desk/req-1/"),
            (holding.host, "/support/acme/desk/req-1/overview"),
            (holding.host, "/support/acme/desk/req-1/extra"),
            (holding.host, "/support/acme/case/case-1"),
            (holding.host, "/support/acme/ticket/t1"),
            (holding.host, "/support/acme/desk-new?kind=purchase"),
            (holding.host, "/holdings/acme/services/desk/req-1"),
            (
                holding.host,
                "/holdings/acme/@record/services/desk/req-1",
            ),
            (
                holding.host,
                "/holdings/acme/branches/bkk/services/desk/req-1",
            ),
            (holding.host, "/support/acme/desk/%2e%2e"),
            (holding.host, "/support/acme/desk/a%2f1"),
            (holding.host, "/support/acme/desk/a%20b"),
            (holding.host, "/support/acme/desk/req 1"),
            (holding.host, "/support/acme/desk/.."),
            (holding.host, "/support//desk/req-1"),
        ] {
            assert_eq!(
                select_route(host, candidate, &authed),
                Route::Fallback,
                "{host} {candidate}"
            );
        }
        let overlong = format!("/support/acme/desk/{}", "r".repeat(201));
        assert_eq!(
            select_route(holding.host, &overlong, &authed),
            Route::Fallback
        );
    }

    #[test]
    fn scrub_web_target_strips_token_and_error_names() {
        assert_eq!(
            scrub_web_target("/blitz/index.html?token=x&error=y&tab=1"),
            "/blitz/index.html?tab=1"
        );
        assert_eq!(
            scrub_web_target("/blitz/index.html?%74oken=x&TOKEN=y&Error=z"),
            "/blitz/index.html"
        );
        assert_eq!(
            scrub_web_target("/blitz/app.js?x=1&xtoken=2"),
            "/blitz/app.js?x=1&xtoken=2"
        );
        assert_eq!(scrub_web_target("/blitz/index.html"), "/blitz/index.html");
    }

    #[test]
    fn account_recovery_route_exact_account_host_only() {
        for path in ACCOUNT_RECOVERY_PATHS {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Page,
                "{path}"
            );
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, &format!("{path}?token=secret")),
                AccountRecoveryRoute::Page,
                "{path}"
            );
            for host in [HOLDINGS[0].host, RETIRED_CONSOLE_HOST, "unknown.test"] {
                assert_eq!(
                    select_account_recovery_route(host, path),
                    AccountRecoveryRoute::Legacy,
                    "{host} {path}"
                );
            }
        }
        assert_eq!(
            decide(ACCOUNT_HOST, Method::GET, "/forgot-password", None),
            Decision::ForwardAccount
        );
        assert_eq!(
            decide(HOLDINGS[0].host, Method::GET, "/forgot-password", None),
            Decision::ForwardHolding(&HOLDINGS[0])
        );
        for path in ["/api/auth/request-password-reset", "/sso/authorize"] {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Legacy,
                "{path}"
            );
        }
    }

    #[test]
    fn account_recovery_prefixed_paths_canonicalize_only_on_account_host() {
        assert_eq!(ACCOUNT_RECOVERY_BUNDLE, "/dom");
        assert!(WEB_BUNDLES.contains(&ACCOUNT_RECOVERY_BUNDLE));
        for bundle in WEB_BUNDLES {
            for path in ACCOUNT_RECOVERY_PATHS {
                let prefixed = format!("{bundle}{path}");
                assert_eq!(
                    select_account_recovery_route(ACCOUNT_HOST, &prefixed),
                    AccountRecoveryRoute::CanonicalRedirect,
                    "{prefixed}"
                );
                assert_eq!(
                    select_account_recovery_route(
                        ACCOUNT_HOST,
                        &format!("{prefixed}?token=secret")
                    ),
                    AccountRecoveryRoute::CanonicalRedirect,
                    "{prefixed}?token=secret"
                );
                assert_eq!(
                    account_recovery_canonical_location(&prefixed).as_deref(),
                    Some(format!("{ACCOUNT_ORIGIN}{path}").as_str()),
                    "{prefixed}"
                );
                assert_eq!(
                    account_recovery_canonical_location(&format!("{prefixed}?token=secret&x=1"))
                        .as_deref(),
                    Some(format!("{ACCOUNT_ORIGIN}{path}?token=secret&x=1").as_str()),
                    "{prefixed}?token=secret&x=1"
                );
                for host in [HOLDINGS[0].host, RETIRED_CONSOLE_HOST, "unknown.test", ""] {
                    assert_ne!(
                        select_account_recovery_route(host, &prefixed),
                        AccountRecoveryRoute::CanonicalRedirect,
                        "{host} {prefixed}"
                    );
                }
            }
        }
        for (path, expected) in [
            ("/dom/forgot-password/", AccountRecoveryRoute::Asset("/dom")),
            ("/dom/forgot-passwordx", AccountRecoveryRoute::Asset("/dom")),
            (
                "/blitz/reset-password/extra",
                AccountRecoveryRoute::Asset("/blitz"),
            ),
            ("/dom/%66orgot-password", AccountRecoveryRoute::Asset("/dom")),
            (
                "/blitz/%72eset-password",
                AccountRecoveryRoute::Asset("/blitz"),
            ),
            ("/%64om/forgot-password", AccountRecoveryRoute::Legacy),
            (
                "/dom/dom/forgot-password",
                AccountRecoveryRoute::Asset("/dom"),
            ),
            (
                "/dom/blitz/forgot-password",
                AccountRecoveryRoute::Asset("/dom"),
            ),
            ("/domx/forgot-password", AccountRecoveryRoute::Legacy),
        ] {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                expected,
                "{path}"
            );
            assert_eq!(account_recovery_canonical_location(path), None, "{path}");
        }
    }

    #[test]
    fn account_recovery_canonical_rejects_invalid_query_chars() {
        for path in [
            "/dom/login?next=a b",
            "/dom/login?next=a\rb",
            "/dom/login?next=a\nb",
            "/dom/login?next=a\tb",
            "/dom/login?next=a\u{7f}b",
            "/dom/login?next=caf\u{e9}",
            "/dom/login#frag",
            "/dom/login#frag?x=1",
            "/blitz/reset-password?token=a\u{1f}b",
        ] {
            assert_eq!(account_recovery_canonical_location(path), None, "{path:?}");
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Rejected,
                "{path:?}"
            );
        }
        assert_eq!(
            account_recovery_canonical_location("/dom/login?next=a%0d%0a").as_deref(),
            Some(format!("{ACCOUNT_ORIGIN}/login?next=a%0d%0a").as_str())
        );
        let refused = recovery_redirect_response("/login?next=a\r\nInjected: 1");
        assert_eq!(refused.status, StatusCode::NOT_FOUND);
        assert!(!refused.headers.contains_key(header::LOCATION));
    }

    #[test]
    fn account_recovery_route_rejects_near_miss_and_encoded() {
        for path in [
            "/forgot-password/",
            "/forgot-password/extra",
            "/forgot-passwordx",
            "/reset-password/",
            "/reset-password/extra",
            "/%66orgot-password",
            "/forgot%2dpassword",
            "/forgot-password%2fextra",
            "/reset-password/%2e%2e/secret",
            "/forgot-password%zz",
            "/%66orgot-password%zz",
            "/%66orgot-password%2",
            "/%66orgot-password%",
            "/forgot%2dpassword%zz",
            "/%72eset-password/%2ez%zz",
            "/%2566orgot-password%zz",
            "/forgot-password%5cextra%zz",
            "/login/",
            "/login/extra",
            "/loginx",
            "/%6cogin",
            "/login%zz",
        ] {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Rejected,
                "{path}"
            );
        }
        assert_eq!(
            select_account_recovery_route(ACCOUNT_HOST, "/blitz/wasm/erpx-launcher_bg.wasm"),
            AccountRecoveryRoute::Asset("/blitz")
        );
        assert_eq!(
            select_account_recovery_route(ACCOUNT_HOST, "/dom/index.html"),
            AccountRecoveryRoute::Asset("/dom")
        );
        assert_eq!(
            select_account_recovery_route(ACCOUNT_HOST, "/blitz/%2e%2e/secret"),
            AccountRecoveryRoute::Rejected
        );
        assert_eq!(
            select_account_recovery_route(ACCOUNT_HOST, "/%62litz/index.html"),
            AccountRecoveryRoute::Legacy
        );
        for path in [
            "/%zz",
            "/%66orgot%zz",
            "/forgot-pass%zzword",
            "/api/auth/%zz",
            "/unknown%zz",
            "/%62litz/%zz",
        ] {
            assert_eq!(
                select_account_recovery_route(ACCOUNT_HOST, path),
                AccountRecoveryRoute::Legacy,
                "{path}"
            );
        }
        assert_eq!(
            select_account_recovery_route(HOLDINGS[0].host, "/%66orgot-password%zz"),
            AccountRecoveryRoute::Legacy
        );
    }

    struct PageStub {
        calls: Arc<AtomicUsize>,
        paths: Arc<std::sync::Mutex<Vec<String>>>,
        referers: Arc<std::sync::Mutex<Vec<Option<String>>>>,
        cookies: Arc<std::sync::Mutex<Vec<bool>>>,
    }

    impl Exchange for PageStub {
        fn call<'a>(
            &'a self,
            request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                self.paths
                    .lock()
                    .unwrap()
                    .push(request.path_and_query.clone());
                self.referers.lock().unwrap().push(
                    request
                        .headers
                        .get(header::REFERER)
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_owned),
                );
                self.cookies
                    .lock()
                    .unwrap()
                    .push(request.headers.contains_key(header::COOKIE));
                let mut headers = HeaderMap::new();
                headers.insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/octet-stream"),
                );
                headers.insert(
                    header::SET_COOKIE,
                    HeaderValue::from_static("web=1; Path=/"),
                );
                Ok(UpstreamResponse {
                    status: StatusCode::OK,
                    headers,
                    body: axum::body::Body::from(b"web".to_vec()),
                })
            })
        }
    }

    #[tokio::test]
    async fn account_recovery_page_serves_bundle_with_token_safe_headers() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let web_paths = Arc::new(std::sync::Mutex::new(Vec::new()));
        let web_referers = Arc::new(std::sync::Mutex::new(Vec::new()));
        let web_cookies = Arc::new(std::sync::Mutex::new(Vec::new()));
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web_recovery(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(PageStub {
                calls: web_calls.clone(),
                paths: web_paths.clone(),
                referers: web_referers.clone(),
                cookies: web_cookies.clone(),
            }),
        );
        let request = HttpRequest::builder()
            .method(Method::GET)
            .uri("/reset-password?token=secret-token-1&error=x")
            .header(header::HOST, ACCOUNT_HOST)
            .header(header::COOKIE, "session=abc")
            .header(header::AUTHORIZATION, "Bearer secret-token-1")
            .header("x-erpx-context-proof", "proof-abc")
            .header(
                header::REFERER,
                "https://account-dev-erpx.jesadakorn.com/reset-password?token=secret-token-1",
            )
            .body(axum::body::Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers().clone();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        assert_eq!(bytes.as_ref(), b"web");
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "text/html; charset=utf-8"
        );
        assert_eq!(
            headers[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store"
        );
        assert_eq!(
            headers[header::REFERRER_POLICY].to_str().unwrap(),
            "no-referrer"
        );
        assert_eq!(
            headers[header::X_CONTENT_TYPE_OPTIONS].to_str().unwrap(),
            "nosniff"
        );
        assert!(!headers.contains_key(header::SET_COOKIE));
        for (_, value) in headers.iter() {
            assert!(!value.to_str().unwrap_or("").contains("secret-token-1"));
        }
        assert_eq!(
            web_paths.lock().unwrap().clone(),
            vec!["/dom/index.html".to_owned()]
        );
        assert_eq!(web_referers.lock().unwrap().clone(), vec![None]);
        assert_eq!(web_cookies.lock().unwrap().clone(), vec![false]);
        let (status, _, body) = call_web(
            router.clone(),
            Method::POST,
            ACCOUNT_HOST,
            "/reset-password",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        assert_eq!(web_calls.load(Ordering::SeqCst), 1);
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            HOLDINGS[0].host,
            "/forgot-password",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(web_calls.load(Ordering::SeqCst), 1);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
        let (status, headers, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/blitz/wasm/erpx-launcher_bg.wasm",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "web"));
        assert_eq!(
            headers[header::CONTENT_TYPE].to_str().unwrap(),
            "application/wasm"
        );
        assert_eq!(headers[header::CACHE_CONTROL].to_str().unwrap(), "no-cache");
        assert_eq!(web_calls.load(Ordering::SeqCst), 2);
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/forgot-password/",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        assert_eq!(web_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
        let (status, headers, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/%66orgot-password%zz?token=secret-token-1",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::NOT_FOUND, "Not Found\n")
        );
        assert_eq!(
            headers[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store"
        );
        assert_eq!(
            headers[header::REFERRER_POLICY].to_str().unwrap(),
            "no-referrer"
        );
        assert_eq!(
            headers[header::X_CONTENT_TYPE_OPTIONS].to_str().unwrap(),
            "nosniff"
        );
        assert!(
            headers[header::HeaderName::from_static("content-security-policy")]
                .to_str()
                .unwrap()
                .contains("default-src 'none'")
        );
        assert_eq!(web_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
        let (status, _, body) =
            call_web(router.clone(), Method::GET, ACCOUNT_HOST, "/login", None).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "web"));
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 3);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn account_recovery_prefixed_paths_redirect_to_canonical_url() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let web_paths = Arc::new(std::sync::Mutex::new(Vec::new()));
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web_recovery(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(PageStub {
                calls: web_calls.clone(),
                paths: web_paths.clone(),
                referers: Arc::new(std::sync::Mutex::new(Vec::new())),
                cookies: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        for (uri, location) in [
            (
                "/dom/reset-password?token=secret-token-3",
                format!("{ACCOUNT_ORIGIN}/reset-password?token=secret-token-3"),
            ),
            (
                "/blitz/forgot-password",
                format!("{ACCOUNT_ORIGIN}/forgot-password"),
            ),
            (
                "/dom/login?next=%2Fsecurity",
                format!("{ACCOUNT_ORIGIN}/login?next=%2Fsecurity"),
            ),
        ] {
            let (status, headers, _) =
                call_web(router.clone(), Method::GET, ACCOUNT_HOST, uri, None).await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{uri}");
            assert_eq!(
                headers[header::LOCATION].to_str().unwrap(),
                location,
                "{uri}"
            );
            assert_eq!(
                headers[header::CACHE_CONTROL].to_str().unwrap(),
                "private, no-store",
                "{uri}"
            );
            assert_eq!(
                headers[header::REFERRER_POLICY].to_str().unwrap(),
                "no-referrer",
                "{uri}"
            );
            let parsed = Url::parse(&location).unwrap();
            assert_eq!(parsed.host_str(), Some(ACCOUNT_HOST), "{uri}");
            assert!(
                parsed.username().is_empty() && parsed.password().is_none(),
                "{uri}"
            );
        }
        let (status, headers, body) = call_web(
            router.clone(),
            Method::HEAD,
            ACCOUNT_HOST,
            "/blitz/login",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::SEE_OTHER);
        assert_eq!(
            headers[header::LOCATION].to_str().unwrap(),
            format!("{ACCOUNT_ORIGIN}/login")
        );
        assert_eq!(
            headers[header::REFERRER_POLICY].to_str().unwrap(),
            "no-referrer"
        );
        assert_eq!(body, "");
        for method in [Method::POST, Method::PUT] {
            let (status, _, body) = call_web(
                router.clone(),
                method.clone(),
                ACCOUNT_HOST,
                "/dom/reset-password?token=secret-token-3",
                None,
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NOT_FOUND, "Not Found\n"),
                "{method}"
            );
        }
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let (status, headers, body) = call_web(
            router.clone(),
            Method::GET,
            HOLDINGS[0].host,
            "/dom/forgot-password",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "web"));
        assert!(!headers.contains_key(header::LOCATION));
        assert_eq!(web_calls.load(Ordering::SeqCst), 1);
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/forgot-password",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "web"));
        assert_eq!(web_calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            web_paths.lock().unwrap().clone(),
            vec![
                "/dom/index.html".to_owned(),
                "/dom/index.html".to_owned()
            ]
        );
        assert_eq!(native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn account_native_paths_reach_native_not_web_or_fallback() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web_recovery(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(PageStub {
                calls: web_calls.clone(),
                paths: Arc::new(std::sync::Mutex::new(Vec::new())),
                referers: Arc::new(std::sync::Mutex::new(Vec::new())),
                cookies: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        for uri in [
            "/account/device-return?app=finance&next=%2F",
            "/account/launch?next=%2Fsecurity",
        ] {
            let (status, _, body) =
                call_web(router.clone(), Method::GET, ACCOUNT_HOST, uri, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{uri}");
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        for method in [Method::POST, Method::PUT] {
            let (status, _, body) = call_web(
                router.clone(),
                method.clone(),
                ACCOUNT_HOST,
                "/account/launch?next=%2Fsecurity",
                None,
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n"),
                "{method}"
            );
        }
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            HOLDINGS[0].host,
            "/account/device-return?app=finance&next=%2F",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, "Not Found\n"));
        for uri in [
            "/account/device-return/",
            "/%61ccount/device-return?app=finance",
        ] {
            let (status, _, body) =
                call_web(router.clone(), Method::GET, ACCOUNT_HOST, uri, None).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NOT_FOUND, "Not Found\n"),
                "{uri}"
            );
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn account_native_binding_holds_without_web_recovery() {
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
        );
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/account/device-return?app=finance&next=%2F",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "native"));
        let (status, _, body) = call_web(
            router.clone(),
            Method::HEAD,
            ACCOUNT_HOST,
            "/account/launch?next=%2Fsecurity",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, ""));
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        let (status, _, body) = call_web(
            router.clone(),
            Method::POST,
            ACCOUNT_HOST,
            "/account/launch?next=%2Fsecurity",
            None,
        )
        .await;
        assert_eq!(
            (status, body.as_str()),
            (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n")
        );
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        for (host, uri) in [
            (ACCOUNT_HOST, "/%61ccount/device-return?app=finance"),
            (ACCOUNT_HOST, "/account/device-return/"),
            (ACCOUNT_HOST, "/account//device-return"),
            (ACCOUNT_HOST, "/account/launch/%2e%2e/secret"),
            (HOLDINGS[0].host, "/account/device-return?app=finance"),
            (HOLDINGS[0].host, "/%61ccount/device-return"),
            (HOLDINGS[0].host, "/account/launch/"),
        ] {
            let (status, _, body) =
                call_web(router.clone(), Method::GET, host, uri, None).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NOT_FOUND, "Not Found\n"),
                "{host} {uri}"
            );
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 2);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        let (status, _, body) =
            call_web(router.clone(), Method::GET, HOLDINGS[0].host, "/", None).await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn account_native_decide_and_selector_agree() {
        let unauthed = cookie_headers(&[]);
        for path in ACCOUNT_NATIVE_PATHS {
            for method in [Method::GET, Method::HEAD] {
                assert_eq!(
                    decide(ACCOUNT_HOST, method.clone(), path, None),
                    Decision::ForwardAccount,
                    "{method} {path}"
                );
                assert_eq!(
                    select_route_with_identity(ACCOUNT_HOST, &method, path, &unauthed, false),
                    Route::Native,
                    "{method} {path}"
                );
            }
            for method in [
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
                Method::TRACE,
            ] {
                assert_eq!(
                    decide(ACCOUNT_HOST, method.clone(), path, None),
                    Decision::MethodNotAllowed,
                    "{method} {path}"
                );
                assert_eq!(
                    select_route_with_identity(ACCOUNT_HOST, &method, path, &unauthed, false),
                    Route::Rejected,
                    "{method} {path}"
                );
            }
            for host in [HOLDINGS[0].host, RETIRED_CONSOLE_HOST, "unknown.test"] {
                for method in [Method::GET, Method::HEAD, Method::POST] {
                    assert_eq!(
                        decide(host, method.clone(), path, None),
                        Decision::GenericNotFound,
                        "{host} {method} {path}"
                    );
                    assert_eq!(
                        select_route_with_identity(host, &method, path, &unauthed, false),
                        Route::Rejected,
                        "{host} {method} {path}"
                    );
                }
            }
        }
        for path in [
            "/account/device-return/",
            "/account/device-return/extra",
            "/account/device-returnx",
            "/account/launch/",
            "/%61ccount/device-return",
            "/account/%64evice-return",
            "/account//device-return",
            "/account/launch/%2e%2e/secret",
            "/account/launch%zz",
        ] {
            for method in [Method::GET, Method::HEAD, Method::POST] {
                assert_eq!(
                    decide(ACCOUNT_HOST, method.clone(), path, None),
                    Decision::GenericNotFound,
                    "{method} {path}"
                );
                assert_eq!(
                    select_route_with_identity(ACCOUNT_HOST, &method, path, &unauthed, false),
                    Route::Rejected,
                    "{method} {path}"
                );
            }
        }
    }

    #[tokio::test]
    async fn account_native_head_no_body_writes_never_fall_back() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let native_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web_recovery(
            Arc::new(Marked {
                body: "native",
                calls: native_calls.clone(),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(PageStub {
                calls: web_calls.clone(),
                paths: Arc::new(std::sync::Mutex::new(Vec::new())),
                referers: Arc::new(std::sync::Mutex::new(Vec::new())),
                cookies: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        for path in ACCOUNT_NATIVE_PATHS {
            let (status, _, body) =
                call_web(router.clone(), Method::GET, ACCOUNT_HOST, path, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, "native"), "{path}");
            let (status, _, body) =
                call_web(router.clone(), Method::HEAD, ACCOUNT_HOST, path, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::OK, ""), "{path}");
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 4);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        for method in [
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ] {
            for path in ACCOUNT_NATIVE_PATHS {
                let (status, headers, body) =
                    call_web(router.clone(), method.clone(), ACCOUNT_HOST, path, None).await;
                assert_eq!(
                    (status, body.as_str()),
                    (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n"),
                    "{method} {path}"
                );
                assert_eq!(
                    headers[header::ALLOW].to_str().unwrap(),
                    "GET, HEAD",
                    "{method} {path}"
                );
            }
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 4);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        for host in [HOLDINGS[0].host, RETIRED_CONSOLE_HOST, "unknown.test"] {
            for path in ACCOUNT_NATIVE_PATHS {
                let (status, _, body) =
                    call_web(router.clone(), Method::GET, host, path, None).await;
                assert_eq!(
                    (status, body.as_str()),
                    (StatusCode::NOT_FOUND, "Not Found\n"),
                    "{host} {path}"
                );
                let (status, _, body) =
                    call_web(router.clone(), Method::HEAD, host, path, None).await;
                assert_eq!(
                    (status, body.as_str()),
                    (StatusCode::NOT_FOUND, ""),
                    "{host} {path}"
                );
            }
        }
        for uri in [
            "/account/device-return/",
            "/account/device-return/extra",
            "/account/device-returnx",
            "/account/launch/",
            "/%61ccount/device-return?app=finance",
            "/account/%64evice-return?app=finance",
            "/account//device-return?app=finance",
            "/account/launch/%2e%2e/secret?next=%2Fsecurity",
        ] {
            let (status, _, body) =
                call_web(router.clone(), Method::GET, ACCOUNT_HOST, uri, None).await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::NOT_FOUND, "Not Found\n"),
                "{uri}"
            );
            let (status, _, body) =
                call_web(router.clone(), Method::HEAD, ACCOUNT_HOST, uri, None).await;
            assert_eq!((status, body.as_str()), (StatusCode::NOT_FOUND, ""), "{uri}");
        }
        assert_eq!(native_calls.load(Ordering::SeqCst), 4);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn account_recovery_stays_legacy_without_opt_in() {
        let web_calls = Arc::new(AtomicUsize::new(0));
        let legacy_calls = Arc::new(AtomicUsize::new(0));
        let router = proxy_cutover_web(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(Marked {
                body: "legacy",
                calls: legacy_calls.clone(),
            }),
            Arc::new(PageStub {
                calls: web_calls.clone(),
                paths: Arc::new(std::sync::Mutex::new(Vec::new())),
                referers: Arc::new(std::sync::Mutex::new(Vec::new())),
                cookies: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        );
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/forgot-password?token=secret-token-2",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/blitz/wasm/erpx-launcher_bg.wasm",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 2);
        let (status, _, body) = call_web(
            router.clone(),
            Method::GET,
            ACCOUNT_HOST,
            "/%66orgot-password%zz?token=secret-token-2",
            None,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::OK, "legacy"));
        assert_eq!(web_calls.load(Ordering::SeqCst), 0);
        assert_eq!(legacy_calls.load(Ordering::SeqCst), 3);
    }

    struct Recording {
        seen: Arc<std::sync::Mutex<Vec<HeaderMap>>>,
    }

    impl Exchange for Recording {
        fn call<'a>(
            &'a self,
            request: UpstreamRequest,
        ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.headers);
                Ok(UpstreamResponse {
                    status: StatusCode::OK,
                    headers: HeaderMap::new(),
                    body: axum::body::Body::from(b"recorded".to_vec()),
                })
            })
        }
    }

    async fn recorded_headers(
        router: Router,
        seen: Arc<std::sync::Mutex<Vec<HeaderMap>>>,
        method: Method,
        uri: &str,
        peer: Option<SocketAddr>,
        headers: &[(&str, &str)],
    ) -> HeaderMap {
        recorded_headers_with_host(router, seen, method, uri, peer, headers, HOLDINGS[0].host).await
    }

    async fn recorded_headers_with_host(
        router: Router,
        seen: Arc<std::sync::Mutex<Vec<HeaderMap>>>,
        method: Method,
        uri: &str,
        peer: Option<SocketAddr>,
        headers: &[(&str, &str)],
        host: &str,
    ) -> HeaderMap {
        let mut builder = HttpRequest::builder()
            .method(method)
            .uri(uri)
            .header(header::HOST, host);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let mut request = builder.body(axum::body::Body::empty()).unwrap();
        if let Some(peer) = peer {
            request.extensions_mut().insert(ConnectInfo(peer));
        }
        let response = router.oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        seen.lock().unwrap().last().unwrap().clone()
    }

    fn recording_router(seen: Arc<std::sync::Mutex<Vec<HeaderMap>>>) -> Router {
        proxy_cutover(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(Recording { seen }),
        )
    }

    fn test_edge_key() -> EdgeKey {
        EdgeKey::from_hex(&"01".repeat(32)).expect("test edge key")
    }

    fn test_identity() -> EdgeIdentity {
        EdgeIdentity::new(test_edge_key(), true)
    }

    fn identity_recording_router(seen: Arc<std::sync::Mutex<Vec<HeaderMap>>>) -> Router {
        proxy_with_identity(Arc::new(Recording { seen }), Some(test_identity()))
    }

    const FORGED_IP_HEADERS: [&str; 6] = [
        "cf-connecting-ip",
        "x-forwarded-for",
        "x-real-ip",
        "x-erpx-public-ip",
        "true-client-ip",
        "forwarded",
    ];

    #[tokio::test]
    async fn forged_booking_ip_headers_from_untrusted_peer_never_reach_upstream() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/public/booking/acme/availability",
            Some("203.0.113.99:1234".parse().unwrap()),
            &[
                ("cf-connecting-ip", "198.51.100.7"),
                ("x-forwarded-for", "198.51.100.8"),
                ("x-real-ip", "198.51.100.9"),
                ("x-erpx-public-ip", "198.51.100.10"),
                ("true-client-ip", "198.51.100.11"),
                ("forwarded", "for=198.51.100.12"),
            ],
        )
        .await;
        for name in FORGED_IP_HEADERS {
            assert!(!headers.contains_key(name), "{name}");
        }
    }

    #[tokio::test]
    async fn forged_public_form_ip_without_peer_never_reaches_upstream() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            None,
            &[
                ("x-erpx-public-ip", "198.51.100.9"),
                ("cf-connecting-ip", "198.51.100.7"),
                ("x-forwarded-for", "198.51.100.8"),
            ],
        )
        .await;
        for name in FORGED_IP_HEADERS {
            assert!(!headers.contains_key(name), "{name}");
        }
    }

    #[tokio::test]
    async fn public_form_booking_default_asserts_peer_ip_only() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/public/booking/acme/availability",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-edge-proof", "forged"),
                ("x-forwarded-for", "198.51.100.8"),
                ("x-erpx-public-ip", "198.51.100.9"),
                ("x-real-ip", "198.51.100.10"),
            ],
        )
        .await;
        let values: Vec<&str> = headers
            .get_all("cf-connecting-ip")
            .iter()
            .map(|value| value.to_str().unwrap())
            .collect();
        assert_eq!(values, ["127.0.0.1"]);
        for name in [
            "x-erpx-edge-proof",
            "x-forwarded-for",
            "x-erpx-public-ip",
            "x-real-ip",
        ] {
            assert!(!headers.contains_key(name), "{name}");
        }
    }

    #[tokio::test]
    async fn public_form_booking_activated_asserts_cf_ip_and_signed_proof() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = proxy_cutover_with_identity(
            Arc::new(Recording { seen: seen.clone() }),
            Arc::new(Marked {
                body: "fallback",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Some(test_identity()),
        );
        let path = "/api/public/booking/acme/availability?x=1";
        let headers = recorded_headers(
            router,
            seen,
            Method::POST,
            path,
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-edge-proof", "forged"),
                ("x-forwarded-for", "198.51.100.8"),
            ],
        )
        .await;
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "203.0.113.7");
        assert!(!headers.contains_key("x-forwarded-for"));
        let proof = headers[EDGE_PROOF_HEADER].to_str().unwrap();
        assert_ne!(proof, "forged");
        assert!(test_edge_key().verify(
            "POST",
            HOLDINGS[0].host,
            path,
            "203.0.113.7".parse().unwrap(),
            now_secs(),
            proof,
        ));
    }

    #[tokio::test]
    async fn public_form_booking_cutover_signs_raw_host_incl_port() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = proxy_cutover_with_identity(
            Arc::new(Recording { seen: seen.clone() }),
            Arc::new(Marked {
                body: "fallback",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Some(test_identity()),
        );
        let path = "/api/public/booking/%61cme/availability?x=1";
        let raw_host = "ACME.JESADAKORN.COM:443";
        let headers = recorded_headers_with_host(
            router,
            seen,
            Method::POST,
            path,
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-edge-proof", "forged"),
            ],
            raw_host,
        )
        .await;
        assert_eq!(headers[header::HOST].to_str().unwrap(), raw_host);
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "203.0.113.7");
        let proof = headers[EDGE_PROOF_HEADER].to_str().unwrap();
        let ip: IpAddr = headers["cf-connecting-ip"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(test_edge_key().verify("POST", raw_host, path, ip, now_secs(), proof,));
        assert!(!test_edge_key().verify("POST", HOLDINGS[0].host, path, ip, now_secs(), proof,));
    }

    #[tokio::test]
    async fn public_form_submission_activated_asserts_ip_and_signed_proof() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let path = "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions?x=1";
        let headers = recorded_headers(
            identity_recording_router(seen.clone()),
            seen,
            Method::POST,
            path,
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-public-ip", "198.51.100.9"),
                ("x-erpx-edge-proof", "forged"),
                ("x-forwarded-for", "198.51.100.8"),
            ],
        )
        .await;
        assert_eq!(headers["x-erpx-public-ip"].to_str().unwrap(), "203.0.113.7");
        for name in ["cf-connecting-ip", "x-forwarded-for", "x-real-ip"] {
            assert!(!headers.contains_key(name), "{name}");
        }
        let proof = headers[EDGE_PROOF_HEADER].to_str().unwrap();
        assert_ne!(proof, "forged");
        assert!(test_edge_key().verify(
            "POST",
            HOLDINGS[0].host,
            path,
            "203.0.113.7".parse().unwrap(),
            now_secs(),
            proof,
        ));
    }

    #[tokio::test]
    async fn public_form_submission_without_trusted_cf_ip_asserts_nothing() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            identity_recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("x-erpx-public-ip", "198.51.100.9"),
                ("x-erpx-edge-proof", "forged"),
            ],
        )
        .await;
        assert!(!headers.contains_key("x-erpx-public-ip"));
        assert!(!headers.contains_key(EDGE_PROOF_HEADER));
    }

    #[tokio::test]
    async fn public_form_submission_default_asserts_nothing() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[("cf-connecting-ip", "203.0.113.7")],
        )
        .await;
        assert!(!headers.contains_key("x-erpx-public-ip"));
        assert!(!headers.contains_key(EDGE_PROOF_HEADER));
    }

    #[tokio::test]
    async fn forged_duplicate_or_chained_cf_falls_back_to_loopback_peer() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = recording_router(seen.clone());
        let peer = Some("127.0.0.1:4444".parse().unwrap());
        let headers = recorded_headers(
            router.clone(),
            seen.clone(),
            Method::POST,
            "/api/public/booking/acme/reservations",
            peer,
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("cf-connecting-ip", "198.51.100.2"),
            ],
        )
        .await;
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "127.0.0.1");
        let headers = recorded_headers(
            router,
            seen,
            Method::POST,
            "/api/public/booking/acme/reservations",
            peer,
            &[("cf-connecting-ip", "203.0.113.7, 198.51.100.2")],
        )
        .await;
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "127.0.0.1");
    }

    #[test]
    fn public_shape_matches_actual_native_routes() {
        let shape =
            |method: Method, path: &str| shape_of(&method, path).map(|(shape, _slug)| shape);
        assert_eq!(
            shape(Method::POST, "/api/public/booking/acme/availability"),
            Some(PublicShape::Booking)
        );
        assert_eq!(
            shape(Method::GET, "/api/public/booking/acme/catalog"),
            Some(PublicShape::Booking)
        );
        assert_eq!(
            shape(Method::POST, "/api/public/booking/%61cme/availability"),
            Some(PublicShape::Booking)
        );
        assert_eq!(
            shape(Method::POST, "/api/public/marketing/acme/form-1"),
            Some(PublicShape::MarketingPublic)
        );
        assert_eq!(
            shape(
                Method::POST,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions?x=1"
            ),
            Some(PublicShape::Submission)
        );
        assert_eq!(
            shape(
                Method::GET,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/presentation"
            ),
            Some(PublicShape::Presentation)
        );
        assert_eq!(
            shape(Method::POST, "/api/auth/sign-in/email"),
            Some(PublicShape::Auth)
        );
        assert_eq!(
            shape(Method::GET, "/api/auth/get-session"),
            Some(PublicShape::Auth)
        );
        for (method, path) in [
            (Method::POST, "/api/public/booking/bogus/availability"),
            (Method::POST, "/api/public/booking/acme/"),
            (Method::POST, "/api/public/booking/acme/catalog/extra"),
            (
                Method::GET,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            ),
            (
                Method::POST,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/presentation",
            ),
            (Method::POST, "/api/public/marketing/acme/"),
            (Method::POST, "/api/authentication"),
        ] {
            assert_eq!(shape(method, path), None, "{path}");
        }
    }

    #[test]
    fn identity_ip_resolution_requires_loopback_and_splits_fallback_by_shape() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.7"));
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        let remote: IpAddr = "203.0.113.99".parse().unwrap();
        assert_eq!(
            resolve_identity_ip(PublicShape::Booking, &headers, None, true),
            None
        );
        assert_eq!(
            resolve_identity_ip(PublicShape::Booking, &headers, Some(remote), true),
            None
        );
        assert_eq!(
            resolve_identity_ip(PublicShape::Booking, &headers, Some(loopback), false),
            Some(loopback)
        );
        assert_eq!(
            resolve_identity_ip(PublicShape::Booking, &headers, Some(loopback), true),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(
            resolve_identity_ip(
                PublicShape::Submission,
                &HeaderMap::new(),
                Some(loopback),
                true
            ),
            None
        );
        assert_eq!(
            resolve_identity_ip(PublicShape::Submission, &headers, Some(loopback), false),
            None
        );
        assert_eq!(
            resolve_identity_ip(PublicShape::Auth, &headers, Some(loopback), true),
            Some("203.0.113.7".parse().unwrap())
        );
        assert_eq!(
            resolve_identity_ip(
                PublicShape::Booking,
                &HeaderMap::new(),
                Some("::1".parse().unwrap()),
                false
            ),
            Some("::1".parse().unwrap())
        );
    }

    #[test]
    fn forged_ip_headers_are_stripped_from_non_public_requests() {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_static("203.0.113.7"));
        headers.insert("x-forwarded-for", HeaderValue::from_static("203.0.113.8"));
        headers.insert("x-erpx-public-ip", HeaderValue::from_static("203.0.113.9"));
        headers.insert(header::COOKIE, HeaderValue::from_static("session=abc"));
        let result = filtered(&headers);
        for name in FORGED_IP_HEADERS {
            assert!(!result.contains_key(name), "{name}");
        }
        assert_eq!(result[header::COOKIE].to_str().unwrap(), "session=abc");
    }

    #[test]
    fn forwarded_authority_headers_are_stripped_in_all_directions() {
        let stripped = [
            "forwarded",
            "x-forwarded-for",
            "x-forwarded-host",
            "x-forwarded-port",
            "x-forwarded-proto",
            "x-original-host",
            "x-real-ip",
            "cf-connecting-ip",
            "true-client-ip",
            "x-client-ip",
            "x-erpx-edge-proof",
            "x-erpx-public-ip",
        ];
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("acme.jesadakorn.com"),
        );
        headers.insert(header::COOKIE, HeaderValue::from_static("session=abc"));
        headers.insert("x-custom", HeaderValue::from_static("keep"));
        headers.insert(header::CONNECTION, HeaderValue::from_static("Upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        for name in stripped {
            headers.insert(name, HeaderValue::from_static("evil"));
        }
        for result in [
            filtered(&headers),
            filtered_upgrade_request(&headers),
            filtered_upgrade_response(&headers, None),
        ] {
            for name in stripped {
                assert!(!result.contains_key(name), "{name}");
            }
            assert_eq!(
                result[header::HOST].to_str().unwrap(),
                "acme.jesadakorn.com"
            );
            assert_eq!(result[header::COOKIE].to_str().unwrap(), "session=abc");
            assert_eq!(result["x-custom"].to_str().unwrap(), "keep");
        }
        assert_eq!(
            filtered_upgrade_request(&headers)[header::UPGRADE]
                .to_str()
                .unwrap(),
            "websocket"
        );
    }

    #[tokio::test]
    async fn forwarded_authority_headers_never_reach_upstream() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::GET,
            "/",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("x-forwarded-host", "evil.example.test"),
                ("x-forwarded-proto", "http"),
                ("x-forwarded-port", "8443"),
                ("x-original-host", "evil.example.test"),
                ("x-forwarded-for", "198.51.100.8"),
                ("forwarded", "for=198.51.100.9"),
                ("cookie", "session=abc"),
                ("x-custom", "keep"),
            ],
        )
        .await;
        for name in [
            "x-forwarded-host",
            "x-forwarded-proto",
            "x-forwarded-port",
            "x-original-host",
            "x-forwarded-for",
            "forwarded",
        ] {
            assert!(!headers.contains_key(name), "{name}");
        }
        assert_eq!(headers[header::HOST].to_str().unwrap(), HOLDINGS[0].host);
        assert_eq!(headers[header::COOKIE].to_str().unwrap(), "session=abc");
        assert_eq!(headers["x-custom"].to_str().unwrap(), "keep");
    }

    #[tokio::test]
    async fn auth_ip_is_asserted_without_proof_on_legacy_route() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            identity_recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/auth/sign-in/email",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-edge-proof", "forged"),
                ("x-forwarded-for", "198.51.100.8"),
            ],
        )
        .await;
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "203.0.113.7");
        assert!(!headers.contains_key(EDGE_PROOF_HEADER));
        assert!(!headers.contains_key("x-forwarded-for"));
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            recording_router(seen.clone()),
            seen,
            Method::POST,
            "/api/auth/sign-in/email",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[("cf-connecting-ip", "203.0.113.7")],
        )
        .await;
        assert_eq!(headers["cf-connecting-ip"].to_str().unwrap(), "127.0.0.1");
        assert!(!headers.contains_key(EDGE_PROOF_HEADER));
    }

    #[tokio::test]
    async fn forged_proof_is_stripped_from_non_public_requests() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let headers = recorded_headers(
            identity_recording_router(seen.clone()),
            seen,
            Method::GET,
            "/",
            Some("127.0.0.1:4444".parse().unwrap()),
            &[
                ("cf-connecting-ip", "203.0.113.7"),
                ("x-erpx-edge-proof", "forged"),
            ],
        )
        .await;
        assert!(!headers.contains_key("cf-connecting-ip"));
        assert!(!headers.contains_key(EDGE_PROOF_HEADER));
    }

    #[tokio::test]
    async fn anonymous_public_shapes_route_native_only_when_activated() {
        let activated = proxy_cutover_with_identity(
            Arc::new(Marked {
                body: "native",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Arc::new(Marked {
                body: "fallback",
                calls: Arc::new(AtomicUsize::new(0)),
            }),
            Some(test_identity()),
        );
        for (method, uri) in [
            (Method::POST, "/api/public/booking/acme/availability"),
            (Method::POST, "/api/public/booking/%61cme/availability"),
            (Method::GET, "/api/public/booking/acme/catalog"),
            (
                Method::POST,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            ),
            (
                Method::GET,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/presentation",
            ),
        ] {
            let (status, body) =
                call_cutover(activated.clone(), method, HOLDINGS[0].host, uri, None).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, "native", "{uri}");
        }
        for (method, uri) in [
            (
                Method::GET,
                "/api/v1/holdings/acme/marketing/public-forms/form-1/submissions",
            ),
            (Method::POST, "/api/public/booking/bogus/availability"),
            (Method::POST, "/api/public/booking/northstar/availability"),
            (Method::POST, "/api/public/marketing/acme/form-1"),
        ] {
            let (status, body) =
                call_cutover(activated.clone(), method, HOLDINGS[0].host, uri, None).await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body, "fallback", "{uri}");
        }
        let deactivated = recording_router(Arc::new(std::sync::Mutex::new(Vec::new())));
        let (status, body) = call_cutover(
            deactivated,
            Method::POST,
            HOLDINGS[0].host,
            "/api/public/booking/acme/availability",
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "recorded");
    }
}
