//! Owner-local HTTP ingress for the native Ecommerce listing draft/create/change
//! commands.
//!
//! Transport facts only: a registered Host/Holding target, exact browser origin,
//! Idempotency-Key, the bounded retained listing wire body and business-error
//! mapping. The normal Account session, current Company/branch authority, package
//! admission, Commerce/Finance producer ports and the serializable owner unit
//! remain composition responsibilities behind [`EcommerceListingHttpBackend`].
//! This bounded module keeps the frozen channel/review backend trait unchanged;
//! composition mounts both routers against the same registered Holding targets.
use crate::http::adapters::ecommerce_http::{
    EcommerceHttpFuture, EcommerceHttpResponse, bounded, error_response, unique_header,
    valid_command, valid_origin,
};
use crate::shared::domain::command::request_invalid;
use crate::listing::domain::listing::{ChangeListing, CreateListing};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, body::to_bytes, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub struct EcommerceListingCreateHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub channel_id: &'a str,
    pub product_id: &'a str,
    pub title: &'a str,
    pub currency: &'a str,
    pub price: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct EcommerceListingChangeHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub id: &'a str,
    pub expected_version: i64,
    pub title: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct EcommerceListingAuthHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, authority, Commerce/Finance source and
/// owner-unit adapter. The router never mints a session, actor, Company,
/// permission, product, currency or Money snapshot.
pub trait EcommerceListingHttpBackend: Send + Sync {
    fn create_listing<'a>(
        &'a self,
        request: EcommerceListingCreateHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse>;

    fn change_listing<'a>(
        &'a self,
        request: EcommerceListingChangeHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse>;

    fn authenticate<'a>(
        &'a self,
        _request: EcommerceListingAuthHttpRequest<'a>,
    ) -> EcommerceHttpFuture<'a, ()> {
        Box::pin(async move { Err(unauthenticated()) })
    }
}

pub struct EcommerceListingHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn EcommerceListingHttpBackend>,
}

pub struct EcommerceListingHttpState {
    targets: BTreeMap<(String, String, String), EcommerceListingHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a EcommerceListingHttpTarget,
    host: &'a str,
    selection: Result<(), BusinessError>,
}

impl ParsedTarget<'_> {
    async fn require_selection(&self, headers: &HeaderMap) -> Result<(), BusinessError> {
        let Err(selection) = &self.selection else {
            return Ok(());
        };
        let selection = selection.clone();
        self.target
            .backend
            .authenticate(EcommerceListingAuthHttpRequest {
                host: self.host,
                holding_slug: &self.target.holding_slug,
                headers,
            })
            .await?;
        Err(selection)
    }
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in required.",
    )
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your work role changed. Reload and review before submitting.",
    )
}

fn company_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_COMPANY_REQUIRED",
        "Select the Company before reading this Holding workspace.",
    )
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

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ECOMMERCE_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn receipt_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_SOURCE_INVALID",
        "The Ecommerce listing receipt could not be read back.",
    )
}

impl EcommerceListingHttpState {
    pub fn new(targets: Vec<EcommerceListingHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || target.company_id.is_empty()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let mut candidates = self
            .targets
            .iter()
            .filter(|((h, slug, _), _)| h == host && slug == holding_slug);
        let Some((_, fallback)) = candidates.next() else {
            return Err(missing());
        };
        let ambiguous = candidates.next().is_some();
        let (target, selection) = match requested {
            Some(company) => match self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            )) {
                Some(target) => (target, Ok(())),
                None => (fallback, Err(context_changed())),
            },
            None if ambiguous => (fallback, Err(company_required())),
            None => (fallback, Ok(())),
        };
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget {
            target,
            host,
            selection,
        })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    /// Exact POST handler for a listing draft used by the Router and tests.
    pub async fn create_listing(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .create_listing_inner(headers, holding_slug, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn create_listing_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let listing = parse_create(body, key)?;
        let validated = listing.validate()?;
        target.require_selection(headers).await?;
        let response = target
            .target
            .backend
            .create_listing(EcommerceListingCreateHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                key: listing.key.as_str(),
                channel_id: &validated.channel_id,
                product_id: &validated.product_id,
                title: &validated.title,
                currency: &validated.currency,
                price: &listing.price,
                headers,
            })
            .await?;
        if !valid_command(&response.data) || !response.context.is_object() {
            return Err(receipt_invalid());
        }
        Ok(response.value())
    }

    /// Exact POST handler for a draft listing retitle used by the Router and tests.
    pub async fn change_listing(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        listing_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .change_listing_inner(headers, holding_slug, listing_id, query, body)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn change_listing_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        listing_id: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Value, BusinessError> {
        if query.is_some_and(|value| !value.is_empty()) {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let listing_id = RecordId::new(listing_id).map_err(|_| request_invalid())?;
        let change = parse_change(body, key, listing_id)?;
        let validated = change.validate()?;
        target.require_selection(headers).await?;
        let response = target
            .target
            .backend
            .change_listing(EcommerceListingChangeHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                key: change.key.as_str(),
                id: &validated.id,
                expected_version: validated.expected_version,
                title: &validated.title,
                headers,
            })
            .await?;
        if !valid_command(&response.data) || !response.context.is_object() {
            return Err(receipt_invalid());
        }
        Ok(response.value())
    }
}

pub(crate) fn parse_create(body: &[u8], key: CommandKey) -> Result<CreateListing, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if object.len() != 5
        || !object.contains_key("channelId")
        || !object.contains_key("productId")
        || !object.contains_key("title")
        || !object.contains_key("currency")
        || !object.contains_key("price")
    {
        return Err(request_invalid());
    }
    let text = |name: &str| -> Result<&str, BusinessError> {
        object
            .get(name)
            .and_then(Value::as_str)
            .ok_or_else(request_invalid)
    };
    Ok(CreateListing {
        key,
        channel_id: RecordId::new(text("channelId")?).map_err(|_| request_invalid())?,
        product_id: RecordId::new(text("productId")?).map_err(|_| request_invalid())?,
        title: text("title")?.to_owned(),
        currency: text("currency")?.to_owned(),
        price: text("price")?.to_owned(),
    })
}

pub(crate) fn parse_change(
    body: &[u8],
    key: CommandKey,
    id: RecordId,
) -> Result<ChangeListing, BusinessError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| request_invalid())?;
    let Some(object) = value.as_object() else {
        return Err(request_invalid());
    };
    if object.len() != 2 || !object.contains_key("expectedVersion") || !object.contains_key("title")
    {
        return Err(request_invalid());
    }
    let expected_version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .ok_or_else(request_invalid)?;
    let title = object
        .get("title")
        .and_then(Value::as_str)
        .ok_or_else(request_invalid)?;
    Ok(ChangeListing {
        key,
        id,
        expected_version,
        title: title.to_owned(),
    })
}

pub fn ecommerce_listing_router(
    targets: Vec<EcommerceListingHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/listings",
            post(create_listing_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/ecommerce/listings/{listing_id}/changes",
            post(change_listing_handler),
        )
        .with_state(Arc::new(EcommerceListingHttpState::new(targets)?)))
}

async fn create_listing_handler(
    State(state): State<Arc<EcommerceListingHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .create_listing(&parts.headers, &slug, parts.uri.query(), &body)
        .await
}

async fn change_listing_handler(
    State(state): State<Arc<EcommerceListingHttpState>>,
    Path((slug, listing_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .change_listing(&parts.headers, &slug, &listing_id, parts.uri.query(), &body)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{HeaderValue, StatusCode};
    use std::sync::Mutex;

    #[derive(Default)]
    struct GateProbe {
        company: &'static str,
        calls: Arc<Mutex<Vec<String>>>,
        actions: Arc<Mutex<Vec<String>>>,
    }

    impl GateProbe {
        fn gate(&self, headers: &HeaderMap) -> Result<(), BusinessError> {
            self.calls.lock().unwrap().push(self.company.into());
            let cookie = headers
                .get("cookie")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            let Some(session) = cookie.strip_prefix("__Host-erpx-product=session") else {
                return Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in required.",
                ));
            };
            if let Some(selected) = session.strip_prefix(':') {
                if selected != self.company {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "WORK_SCOPE_MISMATCH",
                        "Session company does not match this target.",
                    ));
                }
            }
            Ok(())
        }
    }

    impl EcommerceListingHttpBackend for GateProbe {
        fn create_listing<'a>(
            &'a self,
            request: EcommerceListingCreateHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async move {
                self.gate(request.headers)?;
                self.actions.lock().unwrap().push(self.company.into());
                Ok(EcommerceHttpResponse {
                    data: serde_json::json!({"id":"listing-1","status":"draft","version":1}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }

        fn change_listing<'a>(
            &'a self,
            request: EcommerceListingChangeHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, EcommerceHttpResponse> {
            Box::pin(async move {
                self.gate(request.headers)?;
                self.actions.lock().unwrap().push(self.company.into());
                Ok(EcommerceHttpResponse {
                    data: serde_json::json!({"id":"listing-1","status":"draft","version":2}),
                    context: serde_json::json!({"userId":"user"}),
                })
            })
        }

        fn authenticate<'a>(
            &'a self,
            request: EcommerceListingAuthHttpRequest<'a>,
        ) -> EcommerceHttpFuture<'a, ()> {
            Box::pin(async move {
                self.gate(request.headers)?;
                Ok(())
            })
        }
    }

    fn probe(company: &'static str) -> Arc<GateProbe> {
        Arc::new(GateProbe {
            company,
            ..Default::default()
        })
    }

    fn target(company: &str, backend: Arc<GateProbe>) -> EcommerceListingHttpTarget {
        EcommerceListingHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company.into(),
            backend,
        }
    }

    fn multi() -> (EcommerceListingHttpState, Arc<GateProbe>, Arc<GateProbe>) {
        let a = probe("company-a");
        let b = probe("company-b");
        let state = EcommerceListingHttpState::new(vec![
            target("company-a", a.clone()),
            target("company-b", b.clone()),
        ])
        .unwrap();
        (state, a, b)
    }

    fn headers(company: Option<&str>, session: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("host", "acme.example.test"),
            ("content-type", "application/json"),
            ("idempotency-key", "ecommerce-command-0001"),
            ("origin", "https://acme.example.test"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        if let Some(company) = company {
            headers.insert(
                "x-erpx-context-company",
                HeaderValue::from_str(company).unwrap(),
            );
        }
        if let Some(session) = session {
            let cookie = format!("__Host-erpx-product=session:{session}");
            headers.insert("cookie", HeaderValue::from_str(&cookie).unwrap());
        }
        headers
    }

    async fn code(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        (
            status,
            value["error"]["code"].as_str().unwrap_or_default().into(),
        )
    }

    fn seen(probe: &GateProbe) -> Vec<String> {
        probe.actions.lock().unwrap().clone()
    }

    fn calls(probe: &GateProbe) -> Vec<String> {
        probe.calls.lock().unwrap().clone()
    }

    #[test]
    fn company_hint_errors_defer_until_authentication() {
        sqlx::test_block_on(async {
            let body = br#"{"channelId":"channel-1","productId":"product-1","title":"Online product","currency":"THB","price":"12.5"}"#;

            let (state, a, b) = multi();
            let (status, error) = code(
                state
                    .create_listing(
                        &headers(Some("company-unknown"), None),
                        "acme",
                        None,
                        body,
                    )
                    .await,
            )
            .await;
            assert_eq!(error, "UNAUTHENTICATED");
            assert_ne!(error, "WORK_CONTEXT_CHANGED");
            assert_eq!(calls(&a), ["company-a"]);
            assert!(calls(&b).is_empty());
            assert!(seen(&a).is_empty() && seen(&b).is_empty());
            assert_eq!(status, StatusCode::UNAUTHORIZED);

            let (state, a, b) = multi();
            let (_, error) = code(
                state
                    .create_listing(&headers(None, None), "acme", None, body)
                    .await,
            )
            .await;
            assert_eq!(error, "UNAUTHENTICATED");
            assert!(seen(&a).is_empty() && seen(&b).is_empty());

            for (company, expected) in [
                (None, "WORK_COMPANY_REQUIRED"),
                (Some("company-unknown"), "WORK_CONTEXT_CHANGED"),
                (Some(""), "WORK_CONTEXT_CHANGED"),
            ] {
                let (state, a, b) = multi();
                let (status, error) = code(
                    state
                        .create_listing(
                            &headers(company, Some("company-a")),
                            "acme",
                            None,
                            body,
                        )
                        .await,
                )
                .await;
                assert_eq!(status, StatusCode::CONFLICT);
                assert_eq!(error, expected);
                assert!(seen(&a).is_empty() && seen(&b).is_empty());
            }

            let (state, a, b) = multi();
            let mut duplicate = headers(Some("company-a"), Some("company-a"));
            duplicate.insert(
                "x-erpx-context-company",
                HeaderValue::from_static("company-b"),
            );
            duplicate.append(
                "x-erpx-context-company",
                HeaderValue::from_static("company-a"),
            );
            let (status, _) = code(
                state
                    .create_listing(&duplicate, "acme", None, body)
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
            assert!(calls(&a).is_empty() && calls(&b).is_empty());

            let (state, a, b) = multi();
            let response = state
                .create_listing(
                    &headers(Some("company-b"), Some("company-a")),
                    "acme",
                    None,
                    body,
                )
                .await;
            let (_, error) = code(response).await;
            assert_eq!(error, "WORK_SCOPE_MISMATCH");
            assert!(seen(&a).is_empty() && seen(&b).is_empty());

            let (state, a, b) = multi();
            let response = state
                .create_listing(&headers(Some("company-b"), Some("company-b")), "acme", None, body)
                .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert!(seen(&a).is_empty());
            assert_eq!(seen(&b), ["company-b"]);

            let single = EcommerceListingHttpState::new(vec![target("company-a", probe("company-a"))])
                .unwrap();
            let response = single
                .create_listing(&headers(None, Some("company-a")), "acme", None, body)
                .await;
            assert_eq!(response.status(), StatusCode::OK);

            let (state, a, b) = multi();
            let (_, error) = code(
                state
                    .change_listing(
                        &headers(Some("company-unknown"), Some("company-a")),
                        "acme",
                        "listing-1",
                        None,
                        br#"{"expectedVersion":1,"title":"Revised online product"}"#,
                    )
                    .await,
            )
            .await;
            assert_eq!(error, "WORK_CONTEXT_CHANGED");
            assert!(seen(&a).is_empty() && seen(&b).is_empty());
        });
    }
}
