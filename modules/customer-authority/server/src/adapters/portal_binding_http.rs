//! Owner-local HTTP ingress for the verified-customer portal binding reads.
//!
//! The handler validates transport facts, delegates to the application port
//! behind [`PortalBindingBackend`] and validates the complete payload. It
//! never prepares SQL and never mints a session, actor, Company or purchase
//! mode: verified-customer resolution and the caller-owned unit belong to
//! composition, as on the support-thread router.
use crate::domain::portal_binding::{
    PortalAttachmentWithdrawProof, PortalBindingFacts, PortalBindingScope, TARGET_TYPE, invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Native route mounted by composition for the binding-scope read.
pub const CUSTOMER_PORTAL_BINDING_PATH: &str =
    "/api/v1/portals/{holding_slug}/customer-access/binding/{binding_id}";
/// Native route for the staff/external attachment binding facts; the sole
/// query selector is `external=true|false`.
pub const CUSTOMER_PORTAL_BINDING_FACTS_PATH: &str =
    "/api/v1/portals/{holding_slug}/customer-access/binding/{binding_id}/facts";
/// Native route for the Files withdraw proof; body is exactly `{linkId}`.
pub const CUSTOMER_PORTAL_WITHDRAW_PROOF_PATH: &str =
    "/api/v1/portals/{holding_slug}/customer-access/attachment-withdraw-proof";

const BODY_LIMIT: usize = 1024;

pub type PortalBindingHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PortalBindingCommand {
    BindingScope { binding_id: String },
    BindingFacts { binding_id: String, external: bool },
    WithdrawProof { link_id: String },
}

#[derive(Clone, Debug)]
pub enum PortalBindingReply {
    Scope(Option<PortalBindingScope>),
    Facts(Option<PortalBindingFacts>),
    WithdrawProof(PortalAttachmentWithdrawProof),
}

pub struct PortalBindingRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: PortalBindingCommand,
}

pub trait PortalBindingBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: PortalBindingRequest<'a>,
    ) -> PortalBindingHttpFuture<'a, PortalBindingReply>;
}

pub struct PortalBindingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PortalBindingBackend>,
}

struct PortalBindingState {
    targets: BTreeMap<(String, String), PortalBindingTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn origin_ok(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

fn unique<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn content_type_json(headers: &HeaderMap) -> Result<(), BusinessError> {
    if !unique(headers, "content-type")?
        .ok_or_else(invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .eq_ignore_ascii_case("application/json")
    {
        return Err(invalid());
    }
    Ok(())
}

fn target<'a>(
    targets: &'a BTreeMap<(String, String), PortalBindingTarget>,
    headers: &'a HeaderMap,
    slug: &str,
) -> Result<(&'a PortalBindingTarget, &'a str), BusinessError> {
    let host = unique(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let found = targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique(headers, "origin")?.is_some_and(|value| value != found.origin) {
        return Err(forbidden());
    }
    Ok((found, host))
}

fn valid_id(value: &str) -> Result<String, BusinessError> {
    Ok(RecordId::new(value)
        .map_err(|_| invalid())?
        .as_str()
        .to_owned())
}

fn nullable_id(value: &Value) -> bool {
    value.is_null()
        || value
            .as_str()
            .is_some_and(|value| !value.is_empty() && value.chars().count() <= 200)
}

fn valid_scope(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 5
            && ["id", "company_id", "branch_id", "department_id", "version"]
                .iter()
                .all(|key| object.contains_key(*key))
            && object["id"].as_str().is_some_and(|v| !v.is_empty())
            && object["company_id"].as_str().is_some_and(|v| !v.is_empty())
            && nullable_id(&object["branch_id"])
            && nullable_id(&object["department_id"])
            && object["version"].as_i64().is_some_and(|v| v >= 0)
    })
}

fn valid_facts(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 4
            && ["company_id", "branch_id", "department_id", "version"]
                .iter()
                .all(|key| object.contains_key(*key))
            && object["company_id"].as_str().is_some_and(|v| !v.is_empty())
            && nullable_id(&object["branch_id"])
            && nullable_id(&object["department_id"])
            && object["version"].as_i64().is_some_and(|v| v >= 0)
    })
}

fn valid_proof(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 11
            && [
                "kind",
                "userId",
                "email",
                "holdingId",
                "companyId",
                "assignmentId",
                "bindingId",
                "linkId",
                "setId",
                "targetType",
                "targetId",
            ]
            .iter()
            .all(|key| object.contains_key(*key))
            && object["kind"] == "customer-portal"
            && object["targetType"] == TARGET_TYPE
            && object["targetId"] == object["bindingId"]
            && object["bindingId"].as_str().is_some_and(|binding| {
                object["assignmentId"].as_str()
                    == Some(format!("customer-portal:{binding}").as_str())
            })
            && [
                "userId",
                "email",
                "holdingId",
                "companyId",
                "assignmentId",
                "bindingId",
                "linkId",
                "setId",
            ]
            .iter()
            .all(|key| {
                object[*key]
                    .as_str()
                    .is_some_and(|v| !v.is_empty() && v.chars().count() <= 500)
            })
    })
}

fn code(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn err(error: BusinessError) -> Response {
    (
        code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: Value) -> Response {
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

fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    if request.uri().query().is_some_and(|q| !q.is_empty()) {
        return Err(invalid());
    }
    Ok(())
}

fn external_selector(request: &Request) -> Result<bool, BusinessError> {
    let query = request.uri().query().ok_or_else(invalid)?;
    match query {
        "external=true" => Ok(true),
        "external=false" => Ok(false),
        _ => Err(invalid()),
    }
}

async fn run(
    state: &PortalBindingState,
    headers: &HeaderMap,
    slug: &str,
    command: PortalBindingCommand,
) -> Result<Value, BusinessError> {
    let (found, host) = target(&state.targets, headers, slug)?;
    let reply = found
        .backend
        .execute(PortalBindingRequest {
            host,
            holding_slug: slug,
            headers,
            command,
        })
        .await?;
    match reply {
        PortalBindingReply::Scope(None) => Ok(serde_json::json!({"data": Value::Null})),
        PortalBindingReply::Scope(Some(row)) => {
            let wire = row.wire();
            if !valid_scope(&wire) {
                return Err(invalid());
            }
            Ok(serde_json::json!({"data": wire}))
        }
        PortalBindingReply::Facts(None) => Ok(serde_json::json!({"data": Value::Null})),
        PortalBindingReply::Facts(Some(row)) => {
            let wire = row.wire();
            if !valid_facts(&wire) {
                return Err(invalid());
            }
            Ok(serde_json::json!({"data": wire}))
        }
        PortalBindingReply::WithdrawProof(proof) => {
            let wire = proof.wire();
            if !valid_proof(&wire) {
                return Err(invalid());
            }
            Ok(serde_json::json!({"data": wire}))
        }
    }
}

async fn scope_handler(
    State(state): State<Arc<PortalBindingState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(error) = target(&state.targets, request.headers(), &slug) {
        return err(error);
    }
    let parsed = ensure_no_query(&request).and_then(|()| valid_id(&binding_id));
    let command = match parsed {
        Ok(binding_id) => PortalBindingCommand::BindingScope { binding_id },
        Err(error) => return err(error),
    };
    match run(&state, request.headers(), &slug, command).await {
        Ok(value) => bounded(value),
        Err(error) => err(error),
    }
}

async fn facts_handler(
    State(state): State<Arc<PortalBindingState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if let Err(error) = target(&state.targets, request.headers(), &slug) {
        return err(error);
    }
    let parsed = external_selector(&request)
        .and_then(|external| valid_id(&binding_id).map(|binding_id| (binding_id, external)));
    let command = match parsed {
        Ok((binding_id, external)) => PortalBindingCommand::BindingFacts {
            binding_id,
            external,
        },
        Err(error) => return err(error),
    };
    match run(&state, request.headers(), &slug, command).await {
        Ok(value) => bounded(value),
        Err(error) => err(error),
    }
}

async fn proof_handler(
    State(state): State<Arc<PortalBindingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let (found, _) = target(&state.targets, &headers, &slug)?;
        ensure_no_query(&request)?;
        if unique(&headers, "origin")? != Some(found.origin.as_str()) {
            return Err(forbidden());
        }
        content_type_json(&headers)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let object = body.as_object().ok_or_else(invalid)?;
        if object.len() != 1 {
            return Err(invalid());
        }
        let link_id = valid_id(
            object
                .get("linkId")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?,
        )?;
        run(
            &state,
            &headers,
            &slug,
            PortalBindingCommand::WithdrawProof { link_id },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => err(error),
    }
}

/// Build the portal binding router from exact registered targets.
pub fn portal_binding_router(targets: Vec<PortalBindingTarget>) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.chars().count() > 128
            || !target.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            })
            || !origin_ok(&target.origin)
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "CUSTOMER_PORTAL_BINDING_HTTP_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(CUSTOMER_PORTAL_BINDING_PATH, get(scope_handler))
        .route(CUSTOMER_PORTAL_BINDING_FACTS_PATH, get(facts_handler))
        .route(CUSTOMER_PORTAL_WITHDRAW_PROOF_PATH, post(proof_handler))
        .with_state(Arc::new(PortalBindingState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::portal_binding::PortalAttachmentWithdrawProof;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: bool,
        bad_assignment: bool,
    }

    impl PortalBindingBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: PortalBindingRequest<'a>,
        ) -> PortalBindingHttpFuture<'a, PortalBindingReply> {
            let label = match &request.command {
                PortalBindingCommand::BindingScope { binding_id } => {
                    format!("scope:{}|{}", request.holding_slug, binding_id)
                }
                PortalBindingCommand::BindingFacts {
                    binding_id,
                    external,
                } => format!("facts:{external}:{binding_id}"),
                PortalBindingCommand::WithdrawProof { link_id } => {
                    format!("proof:{link_id}")
                }
            };
            self.seen.lock().unwrap().push(label);
            if self.fail {
                return Box::pin(
                    async move { Err(crate::domain::portal_binding::link_not_found()) },
                );
            }
            let reply = match &request.command {
                PortalBindingCommand::BindingScope { .. } => {
                    PortalBindingReply::Scope(Some(PortalBindingScope {
                        id: "binding-1".into(),
                        company_id: "company-1".into(),
                        branch_id: None,
                        department_id: None,
                        version: 3,
                    }))
                }
                PortalBindingCommand::BindingFacts { .. } => {
                    PortalBindingReply::Facts(Some(PortalBindingFacts {
                        company_id: "company-1".into(),
                        branch_id: Some("branch-1".into()),
                        department_id: None,
                        version: 3,
                    }))
                }
                PortalBindingCommand::WithdrawProof { link_id } => {
                    PortalBindingReply::WithdrawProof(PortalAttachmentWithdrawProof {
                        user_id: "customer-1".into(),
                        email: "customer@example.invalid".into(),
                        holding_id: "holding-1".into(),
                        company_id: "company-1".into(),
                        assignment_id: if self.bad_assignment {
                            "customer-portal:other".into()
                        } else {
                            "customer-portal:binding-1".into()
                        },
                        binding_id: "binding-1".into(),
                        link_id: link_id.clone(),
                        set_id: "set-1".into(),
                        target_type: TARGET_TYPE.into(),
                        target_id: "binding-1".into(),
                    })
                }
            };
            Box::pin(async move { Ok(reply) })
        }
    }

    fn router_with(fail: bool, bad_assignment: bool) -> (Router, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let target = PortalBindingTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                fail,
                bad_assignment,
            }),
        };
        (portal_binding_router(vec![target]).unwrap(), seen)
    }

    fn router() -> (Router, Arc<Mutex<Vec<String>>>) {
        router_with(false, false)
    }

    #[test]
    fn router_rejects_duplicate_or_bad_targets() {
        let make = || PortalBindingTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                fail: false,
                bad_assignment: false,
            }) as Arc<dyn PortalBindingBackend>,
        };
        assert!(portal_binding_router(vec![make(), make()]).is_err());
        let mut bad = make();
        bad.origin = "http://acme.example.test".into();
        assert!(portal_binding_router(vec![bad]).is_err());
    }

    async fn raw_request(
        method: &str,
        path: &str,
        body: Option<&str>,
        origin: bool,
    ) -> (u16, String) {
        let (router, _) = router();
        raw_with(router, method, path, body, origin, "application/json").await
    }

    async fn raw_with(
        router: Router,
        method: &str,
        path: &str,
        body: Option<&str>,
        origin: bool,
        content_type: &str,
    ) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        let mut request =
            format!("{method} {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n");
        if origin {
            request.push_str("Origin: https://acme.example.test\r\n");
        }
        if let Some(body) = body {
            request.push_str(&format!(
                "Content-Type: {content_type}\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        request.push_str("\r\n");
        if let Some(body) = body {
            request.push_str(body);
        }
        socket.write_all(request.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, text)
    }

    fn body_of(text: &str) -> Value {
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        serde_json::from_str(body).unwrap()
    }

    #[tokio::test]
    async fn serves_scope_and_facts_payloads() {
        let (status, text) = raw_request(
            "GET",
            "/api/v1/portals/acme/customer-access/binding/binding-1",
            None,
            false,
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let value = body_of(&text);
        assert_eq!(
            value,
            serde_json::json!({"data":{"id":"binding-1","company_id":"company-1","branch_id":null,"department_id":null,"version":3}})
        );
        assert!(text.contains("cache-control: private, no-store"));
        assert!(text.contains("referrer-policy: no-referrer"));
        assert!(text.contains("x-content-type-options: nosniff"));

        let (status, text) = raw_request(
            "GET",
            "/api/v1/portals/acme/customer-access/binding/binding-1/facts?external=true",
            None,
            false,
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let value = body_of(&text);
        assert_eq!(
            value,
            serde_json::json!({"data":{"company_id":"company-1","branch_id":"branch-1","department_id":null,"version":3}})
        );

        let (status, text) = raw_request(
            "GET",
            "/api/v1/portals/acme/customer-access/binding/binding-1/facts?external=yes",
            None,
            false,
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"CUSTOMER_PORTAL_BINDING_INVALID","message":"Review the portal binding scope."}})
        );

        let (status, text) = raw_request(
            "GET",
            "/api/v1/portals/acme/customer-access/binding/binding-1?x=1",
            None,
            false,
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"CUSTOMER_PORTAL_BINDING_INVALID","message":"Review the portal binding scope."}})
        );

        let (status, text) = raw_request(
            "GET",
            "/api/v1/portals/nope/customer-access/binding/binding-1?x=1",
            None,
            false,
        )
        .await;
        assert_eq!(status, 404, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"NOT_FOUND","message":"Not found."}})
        );
    }

    #[tokio::test]
    async fn serves_withdraw_proof_only_for_app_origin_and_exact_body() {
        let (status, text) = raw_request(
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1"}"#),
            true,
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let value = body_of(&text);
        assert_eq!(
            value,
            serde_json::json!({"data":{"kind":"customer-portal","userId":"customer-1","email":"customer@example.invalid","holdingId":"holding-1","companyId":"company-1","assignmentId":"customer-portal:binding-1","bindingId":"binding-1","linkId":"link-1","setId":"set-1","targetType":"customer_access_binding","targetId":"binding-1"}})
        );

        let (status, text) = raw_request(
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1","extra":1}"#),
            true,
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"CUSTOMER_PORTAL_BINDING_INVALID","message":"Review the portal binding scope."}})
        );

        let (status, text) = raw_request(
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1"}"#),
            false,
        )
        .await;
        assert_eq!(status, 403, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}})
        );

        let (router, _) = router();
        let (status, text) = raw_with(
            router,
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1"}"#),
            true,
            "text/plain",
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"CUSTOMER_PORTAL_BINDING_INVALID","message":"Review the portal binding scope."}})
        );

        let (router, _) = router_with(true, false);
        let (status, text) = raw_with(
            router,
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1"}"#),
            true,
            "application/json",
        )
        .await;
        assert_eq!(status, 404, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"ATTACHMENT_LINK_NOT_FOUND","message":"File link not found."}})
        );

        let (router, _) = router_with(false, true);
        let (status, text) = raw_with(
            router,
            "POST",
            "/api/v1/portals/acme/customer-access/attachment-withdraw-proof",
            Some(r#"{"linkId":"link-1"}"#),
            true,
            "application/json",
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert_eq!(
            body_of(&text),
            serde_json::json!({"error":{"code":"CUSTOMER_PORTAL_BINDING_INVALID","message":"Review the portal binding scope."}})
        );
    }
}
