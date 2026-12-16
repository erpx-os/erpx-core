use axum::{
    Router,
    extract::Request,
    http::{HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use url::Url;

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
}
