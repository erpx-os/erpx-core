use axum::{
    Router,
    body::HttpBody,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use std::{future::Future, io, pin::Pin, sync::Arc};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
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
pub const RETIRED_CONSOLE_HOST: &str = "console-dev-erpx.jesadakorn.com";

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
        return match path {
            "/sso/authorize" if method == Method::GET => Decision::ForwardAccount,
            "/sso/authorize" | "/sso/start" | "/sso/callback" => Decision::GenericNotFound,
            _ => Decision::ForwardAccount,
        };
    }
    let Some(holding) = holding_for(&host) else {
        return Decision::GenericNotFound;
    };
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
            if method == Method::GET {
                Decision::ForwardSsoStart {
                    holding,
                    next: sanitize_return(next),
                }
            } else {
                Decision::ForwardHolding(holding)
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

fn method_not_allowed() -> Response {
    let mut response = (StatusCode::METHOD_NOT_ALLOWED, "Method not allowed\n").into_response();
    refusal_headers(&mut response);
    response
}

fn redirect(location: &str) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(location).expect("validated SSO redirect location"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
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
    match decide(&host, method.clone(), &path, next_value.as_deref()) {
        Decision::GenericNotFound => not_found(&method),
        Decision::MethodNotAllowed => method_not_allowed(),
        Decision::SsoLoginRedirect { location } => redirect(&location),
        Decision::ForwardSsoStart { holding, next } => {
            let location = sso_start_location(holding, &next);
            let uri = Url::parse(&location)
                .expect("validated SSO start location")
                .as_str()
                .parse()
                .expect("validated SSO start URI");
            *request.uri_mut() = uri;
            downstream.run(request).await
        }
        Decision::ForwardHolding(_) | Decision::ForwardAccount | Decision::ConsoleHealth => {
            downstream.run(request).await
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
    pub body: Vec<u8>,
}

pub trait Exchange: Send + Sync {
    fn call<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>>;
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
        if hop(name.as_str()) || tokens.iter().any(|token| token == name.as_str()) {
            continue;
        }
        result.append(name.clone(), value.clone());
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

async fn read_head(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> io::Result<(StatusCode, HeaderMap)> {
    loop {
        let mut line: Vec<u8> = Vec::new();
        let mut total = 0usize;
        reader.read_until(b'\n', &mut line).await?;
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
            let mut raw: Vec<u8> = Vec::new();
            let count = reader.read_until(b'\n', &mut raw).await?;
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

async fn read_chunked(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
) -> io::Result<Vec<u8>> {
    let mut body: Vec<u8> = Vec::new();
    loop {
        let mut line: Vec<u8> = Vec::new();
        reader.read_until(b'\n', &mut line).await?;
        let text = String::from_utf8_lossy(&line);
        let size_text = text.trim().split(';').next().unwrap_or("");
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
        if size == 0 {
            loop {
                let mut trailer: Vec<u8> = Vec::new();
                let count = reader.read_until(b'\n', &mut trailer).await?;
                if count == 0 || trailer == b"\r\n" || trailer == b"\n" {
                    break;
                }
            }
            return Ok(body);
        }
        let mut remaining = size;
        while remaining > 0 {
            let take = remaining.min(16384);
            let mut chunk = vec![0u8; take];
            reader.read_exact(&mut chunk).await?;
            body.extend_from_slice(&chunk);
            remaining -= take;
        }
        let mut crlf = [0u8; 2];
        reader.read_exact(&mut crlf).await?;
    }
}

impl Exchange for TcpUpstream {
    fn call<'a>(
        &'a self,
        request: UpstreamRequest,
    ) -> Pin<Box<dyn Future<Output = io::Result<UpstreamResponse>> + Send + 'a>> {
        Box::pin(async move {
            let stream = tokio::net::TcpStream::connect((self.host.as_str(), self.port)).await?;
            let (read_half, mut write_half) = stream.into_split();
            let chunked = !request.headers.contains_key(header::CONTENT_LENGTH);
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
            head.extend_from_slice(b"connection: close\r\n\r\n");
            write_half.write_all(&head).await?;
            let mut body = request.body;
            write_body(&mut write_half, &mut body, chunked).await?;
            let mut reader = BufReader::new(read_half);
            let (status, headers) = read_head(&mut reader).await?;
            if status == StatusCode::SWITCHING_PROTOCOLS {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "upstream upgrade unsupported",
                ));
            }
            let no_body = request.method == Method::HEAD
                || matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_MODIFIED);
            let body = if no_body {
                Vec::new()
            } else if headers
                .get_all(header::TRANSFER_ENCODING)
                .iter()
                .any(|value| {
                    value
                        .to_str()
                        .is_ok_and(|value| value.to_ascii_lowercase().contains("chunked"))
                })
            {
                read_chunked(&mut reader).await?
            } else if let Some(length) = headers.get(header::CONTENT_LENGTH) {
                let length: usize = length
                    .to_str()
                    .ok()
                    .and_then(|value| value.trim().parse().ok())
                    .ok_or_else(|| {
                        io::Error::new(io::ErrorKind::InvalidData, "bad content-length")
                    })?;
                let mut body = vec![0u8; length];
                reader.read_exact(&mut body).await?;
                body
            } else {
                let mut body: Vec<u8> = Vec::new();
                reader.read_to_end(&mut body).await?;
                body
            };
            drop(write_half);
            Ok(UpstreamResponse {
                status,
                headers,
                body,
            })
        })
    }
}

async fn forward(State(exchange): State<Arc<dyn Exchange>>, request: Request) -> Response {
    let method = request.method().clone();
    let path_and_query = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str().to_owned())
        .unwrap_or_else(|| "*".to_owned());
    let headers = filtered(request.headers());
    let exchange_request = UpstreamRequest {
        method,
        path_and_query,
        headers,
        body: request.into_body(),
    };
    match exchange.call(exchange_request).await {
        Ok(upstream) => {
            let mut builder = axum::http::Response::builder().status(upstream.status);
            let response_headers = filtered(&upstream.headers);
            for (name, value) in response_headers.iter() {
                builder = builder.header(name.clone(), value.clone());
            }
            match builder.body(axum::body::Body::from(upstream.body)) {
                Ok(response) => response,
                Err(_) => bad_gateway(),
            }
        }
        Err(_) => bad_gateway(),
    }
}

fn bad_gateway() -> Response {
    let mut response = (StatusCode::BAD_GATEWAY, "Bad Gateway\n").into_response();
    refusal_headers(&mut response);
    response
}

pub fn proxy(exchange: Arc<dyn Exchange>) -> Router {
    Router::new()
        .fallback(forward)
        .with_state(exchange)
        .layer(middleware::from_fn(gate))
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
                    body: bytes.to_vec(),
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
}
