use crate::{
    adapters::account_http::{failure, one_header, presented},
    application::account_sso::AccountSso,
    domain::{account_auth::RequestAudience, account_sso::*},
    public::account_contracts::*,
};
use axum::{
    Router,
    extract::{Query, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::de::DeserializeOwned;
use std::sync::Arc;
use url::Url;
const BROWSER_COOKIE: &str = "__Host-erpx-sso";
pub fn account_sso_router(service: Arc<AccountSso>) -> Router {
    Router::new()
        .route("/sso/start", get(start))
        .route("/sso/authorize", get(authorize))
        .route("/sso/callback", get(callback))
        .layer(axum::middleware::map_response(private_response))
        .with_state(service)
}
async fn private_response(mut response: Response) -> Response {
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
fn authority(service: &AccountSso, headers: &HeaderMap) -> Result<RequestAudience, BusinessError> {
    let host = one_header(headers, "host")?.ok_or_else(not_found)?;
    service
        .policy
        .account()
        .audience(host)
        .ok_or_else(not_found)
}
fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn query<T: DeserializeOwned>(uri: &axum::http::Uri) -> Result<T, BusinessError> {
    if uri.query().is_some_and(|value| value.chars().count() > 8192) {
        return Err(rejected_sso());
    }
    Query::<T>::try_from_uri(uri)
        .map(|Query(input)| input)
        .map_err(|_| rejected_sso())
}
fn browser_cookie(headers: &HeaderMap) -> Result<SsoBrowserCookie, BusinessError> {
    let mut found = None;
    let mut size = 0;
    for header in headers.get_all(header::COOKIE) {
        let text = header.to_str().map_err(|_| rejected_sso())?;
        size += text.len();
        if size > 8192 {
            return Err(rejected_sso());
        }
        for part in text.split(';').map(str::trim) {
            if let Some(value) = part.strip_prefix(&format!("{BROWSER_COOKIE}=")) {
                if found.is_some() {
                    return Err(rejected_sso());
                }
                found = Some(SsoBrowserCookie::parse(&percent_decode(value)?)?);
            }
        }
    }
    found.ok_or_else(rejected_sso)
}
// Retained TS cookie() percent-decodes the value before parsing; a malformed
// escape rejects like an absent cookie.
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut result = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let part = bytes.get(index + 1..index + 3).ok_or_else(rejected_sso)?;
            let part = std::str::from_utf8(part).map_err(|_| rejected_sso())?;
            result.push(u8::from_str_radix(part, 16).map_err(|_| rejected_sso())?);
            index += 3;
        } else {
            result.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(result).map_err(|_| rejected_sso())
}
fn redirect(url: Url) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    response.headers_mut().insert(
        header::LOCATION,
        HeaderValue::from_str(url.as_str()).expect("validated URL is a valid Location header"),
    );
    response
}
fn clear_browser(response: &mut Response) {
    response.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_static(
            "__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0",
        ),
    );
}
fn finish(
    result: Result<Response, BusinessError>,
    service: &AccountSso,
    audience: &RequestAudience,
) -> Response {
    match result {
        Ok(response) => response,
        Err(error) if error.code == "INVALID_SSO_TRANSACTION" => {
            let mut url = Url::parse(&service.policy.account().account_origin)
                .expect("validated Account origin");
            url.set_path("/login");
            url.query_pairs_mut().append_pair("reason", "sso_expired");
            if let RequestAudience::Holding { audience } = audience {
                url.query_pairs_mut().append_pair("app", audience);
            }
            let mut response = redirect(url);
            clear_browser(&mut response);
            response
        }
        Err(error) => failure(error),
    }
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/sso/start",params(("next"=Option<String>,Query,description="Holding-relative destination; credentials and fragments are removed")),responses((status=303,description="Exact Account authorization redirect and host-only browser/PKCE cookie"),(status=404),(status=503,body=AccountAuthErrorResponse))))]
async fn start(State(service): State<Arc<AccountSso>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let audience = match authority(&service, &parts.headers) {
        Ok(value @ RequestAudience::Holding { .. }) => value,
        _ => return failure(not_found()),
    };
    let result = async {
        let input: AccountSsoStartInput = query(&parts.uri)?;
        let RequestAudience::Holding { audience: target } = &audience else {
            return Err(not_found());
        };
        let transaction = service.start(target, input.next.as_deref()).await?;
        let mut url =
            Url::parse(&service.policy.account().account_origin).expect("validated Account origin");
        url.set_path("/sso/authorize");
        url.query_pairs_mut()
            .append_pair("transaction", transaction.transaction_id.as_str())
            .append_pair("state", transaction.state.expose())
            .append_pair("challenge", transaction.challenge.as_str());
        let mut response = redirect(url);
        response.headers_mut().append(
            header::SET_COOKIE,
            HeaderValue::from_str(&format!(
                "{BROWSER_COOKIE}={}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=300",
                transaction.browser_cookie.cookie_value()
            ))
            .expect("generated browser proof uses safe ASCII"),
        );
        Ok(response)
    }
    .await;
    finish(result, &service, &audience)
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/sso/authorize",params(("transaction"=String,Query),("state"=String,Query),("challenge"=String,Query)),responses((status=303,description="Current Account session grants an exact Holding callback; anonymous users continue through Account login"),(status=404),(status=503,body=AccountAuthErrorResponse))))]
async fn authorize(State(service): State<Arc<AccountSso>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let audience = match authority(&service, &parts.headers) {
        Ok(RequestAudience::Account) => RequestAudience::Account,
        _ => return failure(not_found()),
    };
    let result = async {
        let input: AccountSsoAuthorizeInput = query(&parts.uri)?;
        let id = SsoTransactionId::new(input.transaction)?;
        let state = SsoSecret::new(input.state)?;
        let challenge = SsoDigest::new(input.challenge)?;
        let proof = presented(&parts.headers, &RequestAudience::Account)?;
        match service
            .authorize(id.clone(), &state, challenge.clone(), &proof)
            .await?
        {
            Some(grant) => {
                let mut url =
                    Url::parse(&grant.callback).expect("repository validated exact callback");
                url.query_pairs_mut()
                    .append_pair("code", grant.code.expose())
                    .append_pair("state", state.expose());
                Ok(redirect(url))
            }
            None => {
                let mut url = Url::parse(&service.policy.account().account_origin)
                    .expect("validated Account origin");
                url.set_path("/login");
                url.query_pairs_mut()
                    .append_pair("sso", id.as_str())
                    .append_pair("state", state.expose())
                    .append_pair("challenge", challenge.as_str());
                Ok(redirect(url))
            }
        }
    }
    .await;
    finish(result, &service, &audience)
}
#[cfg_attr(feature="contracts",utoipa::path(get,path="/sso/callback",params(("code"=String,Query),("state"=String,Query)),responses((status=303,description="One atomic grant consumption, host-only Holding session cookie, and clean Holding-relative redirect"),(status=404),(status=503,body=AccountAuthErrorResponse))))]
async fn callback(State(service): State<Arc<AccountSso>>, request: Request) -> Response {
    let (parts, _) = request.into_parts();
    let audience = match authority(&service, &parts.headers) {
        Ok(value @ RequestAudience::Holding { .. }) => value,
        _ => return failure(not_found()),
    };
    let result = async {
        let input: AccountSsoCallbackInput = query(&parts.uri)?;
        let code = SsoSecret::new(input.code)?;
        let state = SsoSecret::new(input.state)?;
        let browser = browser_cookie(&parts.headers)?;
        let RequestAudience::Holding { audience: target } = &audience else {
            return Err(not_found());
        };
        let issued = service.consume(target, &code, &state, browser).await?;
        let origin = service.policy.origin(target)?;
        let url = Url::parse(origin)
            .expect("validated Holding origin")
            .join(issued.result.return_path.as_str())
            .expect("canonical relative return");
        let expires = time::OffsetDateTime::from_unix_timestamp_nanos(
            i128::from(issued.result.expires_at) * 1_000_000,
        )
        .map_err(|_| rejected_sso())?
        .format(time::macros::format_description!(
            "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
        ))
        .map_err(|_| rejected_sso())?;
        let mut response = redirect(url);
        response.headers_mut().append(
            header::SET_COOKIE,
            HeaderValue::from_str(&format!(
                "__Host-erpx-product={}; Path=/; Secure; HttpOnly; SameSite=Lax; Expires={expires}",
                issued.token.expose()
            ))
            .expect("generated Holding secret uses safe ASCII"),
        );
        clear_browser(&mut response);
        Ok(response)
    }
    .await;
    finish(result, &service, &audience)
}
#[cfg(feature = "contracts")]
pub fn sso_openapi() -> utoipa::openapi::OpenApi {
    use utoipa::OpenApi;
    #[derive(OpenApi)]
    #[openapi(
        paths(start, authorize, callback),
        components(schemas(
            AccountSsoStartInput,
            AccountSsoAuthorizeInput,
            AccountSsoCallbackInput
        ))
    )]
    struct SsoApi;
    SsoApi::openapi()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::{
            account_ports::{AccountFuture, AuthenticationSecrets},
            account_sso::{
                AccountSsoRepository, AuthorizeSso, ConsumeSso, SsoConsumption, SsoCryptography,
            },
        },
        domain::account_auth::{
            AccountPolicy, HoldingOrigin, OpaqueSecret, ProductOrigin, SecretDigest, SecretPurpose,
        },
    };
    use axum::body::{Body, to_bytes};
    use erpx_platform_shared_server::public::{Clock, HoldingId, TimestampMillis};
    use std::{collections::VecDeque, sync::Mutex};
    use tower::ServiceExt;

    const TXN: &str = "12345678-1234-4234-8234-1234567890ab";
    const TOKEN: &str = "0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd0123abcd";
    const EXPIRES_MS: i64 = 1_796_407_200_000; // Fri, 04 Dec 2026 18:00:00 GMT
    const CLEAR: &str = "__Host-erpx-sso=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0";

    fn s43(c: char) -> String {
        c.to_string().repeat(43)
    }
    struct FakeCrypto {
        issued: Mutex<VecDeque<String>>,
    }
    impl SsoCryptography for FakeCrypto {
        fn issue(&self) -> Result<SsoSecret, BusinessError> {
            SsoSecret::new(self.issued.lock().unwrap().pop_front().unwrap())
        }
        fn digest(&self, value: &str) -> SsoDigest {
            let mut out: String = value
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        'x'
                    }
                })
                .take(43)
                .collect();
            while out.len() < 43 {
                out.push('x');
            }
            SsoDigest::new(out).unwrap()
        }
        fn transaction_id(&self) -> Result<SsoTransactionId, BusinessError> {
            SsoTransactionId::new(TXN.into())
        }
    }
    struct FakeRepo {
        callback: Option<String>,
        authorize_error: bool,
        consume_error: bool,
    }
    impl AccountSsoRepository for FakeRepo {
        fn start(&self, _input: BrowserSsoTransaction) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn authorize(&self, _input: AuthorizeSso) -> AccountFuture<'_, Option<String>> {
            Box::pin(async move {
                if self.authorize_error {
                    Err(rejected_sso())
                } else {
                    Ok(self.callback.clone())
                }
            })
        }
        fn consume(&self, _input: ConsumeSso) -> AccountFuture<'_, SsoConsumption> {
            Box::pin(async move {
                if self.consume_error {
                    Err(rejected_sso())
                } else {
                    Ok(SsoConsumption {
                        session_id: "child-session-id".into(),
                        expires_at: EXPIRES_MS,
                        return_path: SsoReturnPath::stored(
                            "/holdings/acme/finance/documents?status=paid".into(),
                        )
                        .unwrap(),
                    })
                }
            })
        }
    }
    struct FakeSessions;
    impl AuthenticationSecrets for FakeSessions {
        fn issue(&self) -> Result<OpaqueSecret, BusinessError> {
            OpaqueSecret::new(TOKEN.into())
        }
        fn digest(&self, _purpose: SecretPurpose, _secret: &OpaqueSecret) -> SecretDigest {
            SecretDigest::new("e".repeat(64)).unwrap()
        }
        fn identifier(&self) -> Result<String, BusinessError> {
            Ok(TXN.into())
        }
    }
    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }
    fn router(
        callback: Option<String>,
        authorize_error: bool,
        consume_error: bool,
        issued: Vec<String>,
    ) -> Router {
        let policy = SsoPolicy::new(AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![ProductOrigin {
                origin: "https://finance.example.test".into(),
                host: "finance.example.test".into(),
                audience: "finance".into(),
                holding_id: HoldingId::new("h001").unwrap(),
            }],
        })
        .unwrap();
        account_sso_router(Arc::new(AccountSso::new(
            policy,
            Arc::new(FakeRepo {
                callback,
                authorize_error,
                consume_error,
            }),
            Arc::new(FakeCrypto {
                issued: Mutex::new(issued.into()),
            }),
            Arc::new(FakeSessions),
            Arc::new(FixedClock),
        )))
    }
    fn plain() -> Router {
        router(None, false, false, vec![])
    }
    async fn send(
        router: Router,
        method: &str,
        host: &str,
        uri: &str,
        cookie: Option<String>,
    ) -> Response {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("host", host);
        if let Some(cookie) = cookie {
            request = request.header("cookie", cookie);
        }
        router
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }
    fn assert_private(response: &Response) {
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }
    fn cookies(response: &Response) -> Vec<String> {
        response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }
    fn location(response: &Response) -> String {
        response.headers()["location"].to_str().unwrap().to_owned()
    }
    async fn body(response: Response) -> Vec<u8> {
        to_bytes(response.into_body(), 8192).await.unwrap().to_vec()
    }

    #[tokio::test]
    async fn account_sso_start_redirects_exactly_to_account_authorize_with_browser_cookie() {
        let (b, v, s) = (s43('b'), s43('v'), s43('s'));
        let response = send(
            router(None, false, false, vec![b.clone(), v.clone(), s.clone()]),
            "GET",
            "acme.example.test",
            "/sso/start?next=%2Fholdings%2Facme%2Ffinance%2Fdocuments%3Fstatus%3Dpaid",
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            format!(
                "https://account.example.test/sso/authorize?transaction={TXN}&state={s}&challenge={v}"
            )
        );
        assert_eq!(
            cookies(&response),
            [format!(
                "__Host-erpx-sso={TXN}.{b}.{v}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=300"
            )]
        );
        assert_private(&response);
        assert!(body(response).await.is_empty());
    }

    #[tokio::test]
    async fn account_sso_wrong_audience_hosts_are_exact_404_and_post_is_405() {
        for (host, uri) in [
            ("account.example.test", "/sso/start"),
            ("unknown.example.test", "/sso/start"),
            (
                "acme.example.test",
                &format!(
                    "/sso/authorize?transaction={TXN}&state={}&challenge={}",
                    s43('s'),
                    s43('d')
                ),
            ),
            (
                "account.example.test",
                &format!("/sso/callback?code={}&state={}", s43('c'), s43('s')),
            ),
        ] {
            let response = send(plain(), "GET", host, uri, None).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{host} {uri}");
            assert!(!response.headers().contains_key(header::SET_COOKIE));
            assert_private(&response);
            assert_eq!(body(response).await, b"Not found.");
        }
        let response = send(plain(), "POST", "acme.example.test", "/sso/callback", None).await;
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[tokio::test]
    async fn account_sso_authorize_anonymous_continues_through_login_with_exact_continuation() {
        let (s, d) = (s43('s'), s43('d'));
        let response = send(
            router(None, false, false, vec![s43('c')]),
            "GET",
            "account.example.test",
            &format!("/sso/authorize?transaction={TXN}&state={s}&challenge={d}"),
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            format!("https://account.example.test/login?sso={TXN}&state={s}&challenge={d}")
        );
        assert!(cookies(&response).is_empty());
        assert_private(&response);
        assert!(body(response).await.is_empty());
    }

    #[tokio::test]
    async fn account_sso_authorize_grants_exact_callback_code_and_state() {
        let (s, d, c) = (s43('s'), s43('d'), s43('c'));
        let response = send(
            router(
                Some("https://finance.example.test/sso/callback".into()),
                false,
                false,
                vec![c.clone()],
            ),
            "GET",
            "account.example.test",
            &format!("/sso/authorize?transaction={TXN}&state={s}&challenge={d}"),
            Some(format!("__Secure-erpx-account.session_token={TOKEN}")),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            format!("https://finance.example.test/sso/callback?code={c}&state={s}")
        );
        assert!(cookies(&response).is_empty());
        assert_private(&response);
    }

    #[tokio::test]
    async fn account_sso_authorize_expired_recovers_cleanly_without_continuation_leak() {
        let (s, d) = (s43('s'), s43('d'));
        let response = send(
            router(None, true, false, vec![s43('c')]),
            "GET",
            "account.example.test",
            &format!("/sso/authorize?transaction={TXN}&state={s}&challenge={d}"),
            Some(format!("__Secure-erpx-account.session_token={TOKEN}")),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            "https://account.example.test/login?reason=sso_expired"
        );
        assert_eq!(cookies(&response), [CLEAR]);
        assert_private(&response);
    }

    #[tokio::test]
    async fn account_sso_callback_sets_product_cookie_clears_browser_and_redirects_clean() {
        let cookie = format!("__Host-erpx-sso={TXN}.{}.{}", s43('b'), s43('v'));
        let response = send(
            plain(),
            "GET",
            "finance.example.test",
            &format!("/sso/callback?code={}&state={}", s43('c'), s43('s')),
            Some(cookie),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            "https://finance.example.test/holdings/acme/finance/documents?status=paid"
        );
        assert_eq!(
            cookies(&response),
            [
                format!(
                    "__Host-erpx-product={TOKEN}; Path=/; Secure; HttpOnly; SameSite=Lax; Expires=Fri, 04 Dec 2026 18:00:00 GMT"
                ),
                CLEAR.to_owned(),
            ]
        );
        assert_private(&response);
        assert!(body(response).await.is_empty());
    }

    #[tokio::test]
    async fn account_sso_callback_replay_and_missing_browser_cookie_recover_with_app() {
        let uri = format!("/sso/callback?code={}&state={}", s43('c'), s43('s'));
        let expected = "https://account.example.test/login?reason=sso_expired&app=finance";
        let cookie = format!("__Host-erpx-sso={TXN}.{}.{}", s43('b'), s43('v'));
        for (consume_error, cookie) in [(true, Some(cookie)), (false, None)] {
            let response = send(
                router(None, false, consume_error, vec![]),
                "GET",
                "finance.example.test",
                &uri,
                cookie,
            )
            .await;
            assert_eq!(response.status(), StatusCode::SEE_OTHER);
            assert_eq!(location(&response), expected);
            assert_eq!(cookies(&response), [CLEAR]);
            assert_private(&response);
        }
    }

    #[tokio::test]
    async fn account_sso_callback_percent_decodes_browser_cookie_like_retained_ts() {
        let cookie = format!(
            "__Host-erpx-sso={TXN}%2E%62{}%2e{}",
            "b".repeat(42),
            s43('v')
        );
        let response = send(
            plain(),
            "GET",
            "finance.example.test",
            &format!("/sso/callback?code={}&state={}", s43('c'), s43('s')),
            Some(cookie),
        )
        .await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        assert_eq!(
            location(&response),
            "https://finance.example.test/holdings/acme/finance/documents?status=paid"
        );
        assert_eq!(
            cookies(&response),
            [
                format!(
                    "__Host-erpx-product={TOKEN}; Path=/; Secure; HttpOnly; SameSite=Lax; Expires=Fri, 04 Dec 2026 18:00:00 GMT"
                ),
                CLEAR.to_owned(),
            ]
        );
        assert_private(&response);
        assert!(body(response).await.is_empty());
    }

    #[tokio::test]
    async fn account_sso_callback_malformed_or_duplicate_browser_cookie_recovers_without_product_cookie()
     {
        let valid = format!("__Host-erpx-sso={TXN}.{}.{}", s43('b'), s43('v'));
        for cookie in [
            format!("__Host-erpx-sso={TXN}.%ZZ.{}", s43('v')),
            format!("__Host-erpx-sso={TXN}.%FF.{}", s43('v')),
            format!("{valid}%"),
            format!("{valid}; {valid}"),
        ] {
            let response = send(
                plain(),
                "GET",
                "finance.example.test",
                &format!("/sso/callback?code={}&state={}", s43('c'), s43('s')),
                Some(cookie.clone()),
            )
            .await;
            assert_eq!(response.status(), StatusCode::SEE_OTHER, "{cookie}");
            assert_eq!(
                location(&response),
                "https://account.example.test/login?reason=sso_expired&app=finance",
                "{cookie}"
            );
            assert_eq!(cookies(&response), [CLEAR], "{cookie}");
            assert_private(&response);
        }
    }
}
