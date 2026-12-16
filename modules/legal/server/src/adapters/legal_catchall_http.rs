//! Owner-local single ingress for the retained public Legal catch-all
//! action dispatch: `POST /api/v1/holdings/{holding_slug}/legal`.
//!
//! The retained Next handler selects exactly one owner unit per request by
//! the JSON `action` field. This router reproduces that selection over the
//! already-ported family HTTP services (records, records-write, operations,
//! features, governance, law-corpus, references, signing, trust, retention,
//! ai, sources), so the
//! public path needs one mount instead of one private `/…/commands` route
//! per family. Transport facts only: the body bound, JSON-object shape and
//! the action selection happen here; Origin, Idempotency-Key, session
//! resolution and every transaction stay with the selected family service.
//! A family the composition did not supply fails closed with
//! `LEGAL_UNAVAILABLE`; an unknown action is handed to the records service,
//! whose envelope/permission validation is the retained generic fallback.
use crate::adapters::{
    legal_http::LegalHttpService, legal_http_ai::LegalAiHttpService,
    legal_http_features::LegalFeaturesHttpService,
    legal_http_governance::LegalGovernanceHttpService,
    legal_http_lawcorpus::LegalLawCorpusHttpService,
    legal_http_operations::LegalOperationsHttpService,
    legal_http_records_write::LegalRecordsWriteHttpService,
    legal_http_references::LegalReferencesHttpService,
    legal_http_retention::LegalRetentionHttpService, legal_http_signing::LegalSigningHttpService,
    legal_http_sources::LegalSourcesHttpService, legal_trust_http::LegalTrustHttpService,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::sync::Arc;

/// The retained route bounds the decoded request text at 500,000 units; the
/// family services enforce their own byte bounds after selection. The read
/// bound here is the largest family bound (records/features family 512 KiB).
pub const CATCHALL_BODY_LIMIT: usize = 512 * 1024;

/// The public action families served by this dispatcher, selected in the
/// retained route's order. `RecordsWrite` carries the retained generic
/// record writes (`settings`/`create`/`update`); `Sources` carries
/// `source.attach` evidence preservation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegalCatchallFamily {
    Records,
    Operations,
    Features,
    Governance,
    LawCorpus,
    References,
    Signing,
    Trust,
    Retention,
    Ai,
    RecordsWrite,
    Sources,
}

/// The retained native-command selection (`nativeLegalCommandSelected`):
/// bounded document/hold/share/member/executed/approval/import/inspect
/// actions plus the finance handoff. `finance.prepare` is intercepted by
/// the composition records backend, exactly as on the private route.
pub const RECORDS_ACTIONS: [&str; 21] = [
    "document",
    "hold.create",
    "hold.request-release",
    "hold.release",
    "transition",
    "share",
    "share.revoke",
    "member",
    "executed.review",
    "approval.open",
    "approval.decide",
    "approval.reroute",
    "executed.import",
    "document.import",
    "document.inspect",
    "assign",
    "comment",
    "link",
    "hold.acknowledge",
    "approve",
    "finance.prepare",
];

/// Select the owner family for one public action, mirroring the retained
/// route's dispatch chain.
pub fn select_family(action: &str) -> LegalCatchallFamily {
    if RECORDS_ACTIONS.contains(&action) {
        return LegalCatchallFamily::Records;
    }
    if matches!(action, "settings" | "create" | "update") {
        return LegalCatchallFamily::RecordsWrite;
    }
    if action == "source.attach" {
        return LegalCatchallFamily::Sources;
    }
    if action.starts_with("feature.") {
        return LegalCatchallFamily::Features;
    }
    if action.starts_with("form.")
        || action.starts_with("intake.")
        || action.starts_with("authority.")
    {
        return LegalCatchallFamily::Governance;
    }
    if action.starts_with("law.") || action.starts_with("knowledge.document.") {
        return LegalCatchallFamily::LawCorpus;
    }
    if action == "reference.add" {
        return LegalCatchallFamily::References;
    }
    if action.starts_with("trust.") {
        return LegalCatchallFamily::Trust;
    }
    if action.starts_with("retention.") {
        return LegalCatchallFamily::Retention;
    }
    if action.starts_with("signing.") {
        return LegalCatchallFamily::Signing;
    }
    if matches!(action, "ai.apply" | "ai.generate") {
        return LegalCatchallFamily::Ai;
    }
    // view.save / import.preview / import.commit / template.apply /
    // request.convert / revision.create, and every unlisted action keeps
    // the records envelope fallback via Operations' NOT_FOUND parity:
    // unlisted actions fail closed in the operations parser with the same
    // `NOT_FOUND` "Unknown Legal action." the retained route returns.
    LegalCatchallFamily::Operations
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_UNAVAILABLE",
        "The Legal service is unavailable.",
    )
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn private_json(value: &Value) -> Response {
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

/// The public catch-all service: one optional family service per selected
/// family. Composition constructs each family service from its registered
/// Holding targets exactly as for its private `/…/commands` route.
pub struct LegalCatchallHttpService {
    records: Option<Arc<LegalHttpService>>,
    operations: Option<Arc<LegalOperationsHttpService>>,
    features: Option<Arc<LegalFeaturesHttpService>>,
    governance: Option<Arc<LegalGovernanceHttpService>>,
    lawcorpus: Option<Arc<LegalLawCorpusHttpService>>,
    references: Option<Arc<LegalReferencesHttpService>>,
    signing: Option<Arc<LegalSigningHttpService>>,
    trust: Option<Arc<LegalTrustHttpService>>,
    retention: Option<Arc<LegalRetentionHttpService>>,
    ai: Option<Arc<LegalAiHttpService>>,
    records_write: Option<Arc<LegalRecordsWriteHttpService>>,
    sources: Option<Arc<LegalSourcesHttpService>>,
}

impl LegalCatchallHttpService {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        records: Option<Arc<LegalHttpService>>,
        operations: Option<Arc<LegalOperationsHttpService>>,
        features: Option<Arc<LegalFeaturesHttpService>>,
        governance: Option<Arc<LegalGovernanceHttpService>>,
        lawcorpus: Option<Arc<LegalLawCorpusHttpService>>,
        references: Option<Arc<LegalReferencesHttpService>>,
        signing: Option<Arc<LegalSigningHttpService>>,
        trust: Option<Arc<LegalTrustHttpService>>,
        retention: Option<Arc<LegalRetentionHttpService>>,
        ai: Option<Arc<LegalAiHttpService>>,
        records_write: Option<Arc<LegalRecordsWriteHttpService>>,
        sources: Option<Arc<LegalSourcesHttpService>>,
    ) -> Self {
        Self {
            records,
            operations,
            features,
            governance,
            lawcorpus,
            references,
            signing,
            trust,
            retention,
            ai,
            records_write,
            sources,
        }
    }

    /// Dispatch one bounded JSON-object body to its owner family. The
    /// selected service re-validates Origin, Idempotency-Key and its own
    /// body bound before any session work, so a wrong-origin or keyless
    /// request fails identically whichever family it selects.
    pub async fn command(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        body: &[u8],
    ) -> Response {
        let raw: Value = match serde_json::from_slice(body) {
            Ok(value @ Value::Object(_)) => value,
            _ => {
                return error_response(BusinessError::new(
                    FailureKind::InvalidInput,
                    "INVALID_JSON",
                    "Use a JSON object body.",
                ));
            }
        };
        let Some(action) = raw.get("action").and_then(Value::as_str) else {
            return error_response(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Unknown Legal action.",
            ));
        };
        match select_family(action) {
            LegalCatchallFamily::Records => match &self.records {
                Some(service) => {
                    let response = service.command(host, holding_slug, headers, body).await;
                    strip_records_context(response).await
                }
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Operations => match &self.operations {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Features => match &self.features {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Governance => match &self.governance {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::LawCorpus => match &self.lawcorpus {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::References => match &self.references {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Signing => match &self.signing {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Trust => match &self.trust {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Retention => match &self.retention {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Ai => match &self.ai {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::RecordsWrite => match &self.records_write {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
            LegalCatchallFamily::Sources => match &self.sources {
                Some(service) => service.command(host, holding_slug, headers, body).await,
                None => error_response(unavailable()),
            },
        }
    }
}

/// The private records route answers `{data, context}` for the TS native
/// client; the public catch-all answer is `{data}` only (the retained
/// route unwraps the native reply before shaping). Errors pass through
/// byte-identical.
async fn strip_records_context(response: Response) -> Response {
    let (parts, body) = response.into_parts();
    if parts.status != StatusCode::OK {
        return Response::from_parts(parts, body);
    }
    let bytes = match to_bytes(body, 2 * 1024 * 1024).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(unavailable()),
    };
    let mut value: Value = match serde_json::from_slice(&bytes) {
        Ok(value) => value,
        Err(_) => return error_response(unavailable()),
    };
    if let Value::Object(map) = &mut value {
        map.remove("context");
    }
    private_json(&value)
}

struct LegalCatchallHttpState {
    service: Arc<LegalCatchallHttpService>,
}

async fn command(
    State(state): State<Arc<LegalCatchallHttpState>>,
    Path(holding_slug): Path<String>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    let body = match to_bytes(request.into_body(), CATCHALL_BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(BusinessError::new(
                FailureKind::InvalidInput,
                "BODY_TOO_LARGE",
                "Use a smaller Legal request.",
            ));
        }
    };
    state
        .service
        .command(&host, &holding_slug, &headers, &body)
        .await
}

/// Mount point for composition: the exact retained public catch-all POST
/// path. Supply every family service whose private route is already built;
/// a missing family fails closed with `LEGAL_UNAVAILABLE`.
pub fn legal_catchall_router(service: Arc<LegalCatchallHttpService>) -> Router {
    Router::new()
        .route("/api/v1/holdings/{holding_slug}/legal", post(command))
        .with_state(Arc::new(LegalCatchallHttpState { service }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_every_retained_family_in_route_order() {
        for action in RECORDS_ACTIONS {
            assert_eq!(
                select_family(action),
                LegalCatchallFamily::Records,
                "{action}"
            );
        }
        for action in ["settings", "create", "update"] {
            assert_eq!(
                select_family(action),
                LegalCatchallFamily::RecordsWrite,
                "{action}"
            );
        }
        assert_eq!(select_family("source.attach"), LegalCatchallFamily::Sources);
        assert_eq!(
            select_family("feature.create"),
            LegalCatchallFamily::Features
        );
        for action in ["form.create", "intake.apply", "authority.revoke"] {
            assert_eq!(
                select_family(action),
                LegalCatchallFamily::Governance,
                "{action}"
            );
        }
        for action in ["law.source.register", "knowledge.document.import"] {
            assert_eq!(
                select_family(action),
                LegalCatchallFamily::LawCorpus,
                "{action}"
            );
        }
        assert_eq!(
            select_family("reference.add"),
            LegalCatchallFamily::References
        );
        assert_eq!(select_family("trust.request"), LegalCatchallFamily::Trust);
        assert_eq!(
            select_family("retention.assign"),
            LegalCatchallFamily::Retention
        );
        assert_eq!(select_family("signing.send"), LegalCatchallFamily::Signing);
        for action in ["ai.apply", "ai.generate"] {
            assert_eq!(select_family(action), LegalCatchallFamily::Ai, "{action}");
        }
        for action in [
            "view.save",
            "import.preview",
            "import.commit",
            "template.apply",
            "request.convert",
            "revision.create",
            "unknown.action",
        ] {
            assert_eq!(
                select_family(action),
                LegalCatchallFamily::Operations,
                "{action}"
            );
        }
    }

    fn empty_service() -> LegalCatchallHttpService {
        LegalCatchallHttpService::new(
            None, None, None, None, None, None, None, None, None, None, None, None,
        )
    }

    #[tokio::test]
    async fn unmounted_families_and_unknown_shapes_fail_closed() {
        let service = empty_service();
        let headers = HeaderMap::new();
        let response = service
            .command(
                "acme.example",
                "acme",
                &headers,
                br#"{"action":"view.save"}"#,
            )
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let response = service
            .command("acme.example", "acme", &headers, br#"["not-object"]"#)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = service
            .command("acme.example", "acme", &headers, br#"{}"#)
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn records_context_is_stripped_from_success_replies() {
        let reply = (
            StatusCode::OK,
            Json(serde_json::json!({"data":{"id":"item-1"},"context":{"userId":"u-1"}})),
        )
            .into_response();
        let response = strip_records_context(reply).await;
        let (parts, body) = response.into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(
            parts.headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let bytes = to_bytes(body, 4096).await.unwrap();
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value, serde_json::json!({"data":{"id":"item-1"}}));
    }
}
