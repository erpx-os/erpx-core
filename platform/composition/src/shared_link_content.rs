use axum::{
    Json, Router,
    body::{Body, to_bytes},
    extract::{Path, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use std::fmt::Write;
use tower::ServiceExt;

const MISSING_CONTEXT: &str = "x-erpx-project-context-missing";
const SPECIALIZED_ORIGIN_OVER_LIMIT: &str = "x-erpx-specialized-origin-over-limit";
const CONTENT_OWNER: &str = "x-erpx-link-content-owner";
const SUPPLIER_BILL_LINK_DISABLED: &str = "x-erpx-supplier-bill-link-disabled";
const MESSAGING_LINK_DISABLED: &str = "x-erpx-messaging-link-disabled";
const TALENT_LINK_DISABLED: &str = "x-erpx-talent-link-disabled";
const INCIDENT_LINK_DISABLED: &str = "x-erpx-incident-link-disabled";
const BRAND_LINK_DISABLED: &str = "x-erpx-brand-link-disabled";
const BRAND_ATTACHMENT_ID: &str = "x-erpx-brand-attachment-id";
const TICKET_LINK_DISABLED: &str = "x-erpx-ticket-link-disabled";
const SUPPLIER_BILL_ATTACHMENT_ID: &str = "x-erpx-supplier-bill-attachment-id";
const MESSAGING_ATTACHMENT_ID: &str = "x-erpx-messaging-attachment-id";
const TALENT_ATTACHMENT_ID: &str = "x-erpx-talent-attachment-id";
const INCIDENT_ATTACHMENT_ID: &str = "x-erpx-incident-attachment-id";
const INVENTORY_LINK_DISABLED: &str = "x-erpx-inventory-link-disabled";
const INVENTORY_ATTACHMENT_ID: &str = "x-erpx-inventory-attachment-id";
const TICKET_ATTACHMENT_ID: &str = "x-erpx-ticket-attachment-id";
const OWNER_REPLY_LIMIT: usize = 2 * 1024 * 1024;
const SPECIALIZED_UNAVAILABLE: &str = "Field visit files are unavailable.";

#[derive(Clone)]
struct ContentRouters {
    core: Router,
    specialized: Router,
}

#[derive(Deserialize)]
struct OwnerReply {
    data: OwnerRoute,
}

#[derive(Deserialize)]
struct OwnerRoute {
    route: Owner,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Owner {
    Generic,
    Field,
    FinanceJournal,
    FinancePayment,
    #[serde(rename = "supplier-bill")]
    SupplierBill,
    Messaging,
    Talent,
    #[serde(rename = "support-incident")]
    SupportIncident,
    #[serde(rename = "support-ticket")]
    SupportTicket,
    Brand,
    Inventory,
}

impl Owner {
    fn specialized(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Generic | Self::SupplierBill | Self::Messaging | Self::Talent | Self::SupportIncident | Self::SupportTicket | Self::Brand | Self::Inventory => None,
            Self::Field => Some(("field-service", "field")),
            Self::FinanceJournal => Some(("finance/journal-files", "financeJournal")),
            Self::FinancePayment => Some(("finance/payment-files", "financePayment")),
        }
    }
}

pub(crate) fn shared_link_content_router(core: Router, specialized: Router) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{slug}/attachment-links/{id}/shared-link-content",
            get(content),
        )
        .with_state(ContentRouters { core, specialized })
}

async fn content(
    State(routers): State<ContentRouters>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    if parts.headers.contains_key("x-erpx-api-transport") {
        return error(StatusCode::NOT_FOUND, "NOT_FOUND", "Not found.");
    }
    if parts.method != Method::GET {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let variant = match parts.uri.query() {
        None | Some("") | Some("variant=original") => "original",
        Some("variant=preview") => "preview",
        _ => return malformed(),
    };
    let mut missing_values = parts.headers.get_all(MISSING_CONTEXT).iter();
    let context_missing = match (missing_values.next(), missing_values.next()) {
        (None, None) => false,
        (Some(value), None) if value == "1" => true,
        _ => return malformed(),
    };
    if id.is_empty() || id.contains('\0') {
        return error(
            StatusCode::NOT_FOUND,
            "ATTACHMENT_NOT_FOUND",
            "File evidence not found.",
        );
    }
    if to_bytes(body, 0).await.is_err() {
        return malformed();
    }

    let holding = format!("/api/v1/holdings/{}", encode_segment(&slug));
    let id = encode_segment(&id);
    let link = format!("{holding}/attachment-links/{id}");
    let selection = dispatch(
        routers.core.clone(),
        &parts.headers,
        format!("{link}/content-owner"),
    )
    .await;
    if !selection.status().is_success() {
        return selection;
    }
    let Some(owner) = read_owner(selection).await else {
        return owner_unavailable();
    };
    match owner.specialized() {
        Some((namespace, label)) => {
            let mut origin_limits = parts.headers.get_all(SPECIALIZED_ORIGIN_OVER_LIMIT).iter();
            let mut response = if context_missing {
                error(
                    StatusCode::CONFLICT,
                    "WORK_CONTEXT_CHANGED",
                    SPECIALIZED_UNAVAILABLE,
                )
            } else if let Some(value) = origin_limits.next() {
                if value == "1" && origin_limits.next().is_none() {
                    error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        "NATIVE_ATTACHMENT_HEADER_LIMIT",
                        SPECIALIZED_UNAVAILABLE,
                    )
                } else {
                    malformed()
                }
            } else {
                let response = dispatch(
                    routers.specialized,
                    &parts.headers,
                    format!(
                        "{holding}/{namespace}/attachment-links/{id}/content?variant={variant}"
                    ),
                )
                .await;
                if response.status() == StatusCode::NOT_FOUND
                    && !response.headers().contains_key(header::CONTENT_TYPE)
                {
                    let code = match owner {
                        Owner::Field => "NATIVE_FIELD_FILES_NOT_CONFIGURED",
                        _ => "NATIVE_FINANCE_FILES_NOT_CONFIGURED",
                    };
                    error(
                        StatusCode::SERVICE_UNAVAILABLE,
                        code,
                        SPECIALIZED_UNAVAILABLE,
                    )
                } else {
                    response
                }
            };
            response
                .headers_mut()
                .insert(CONTENT_OWNER, HeaderValue::from_static(label));
            response
        }
        None if matches!(owner, Owner::SupplierBill | Owner::Messaging | Owner::Talent | Owner::SupportIncident | Owner::SupportTicket | Owner::Brand | Owner::Inventory) => {
            let (label, path, disabled_header, changed_code, changed_message) = match owner {
                Owner::Messaging => (
                    "messaging", "shared-messaging-content", MESSAGING_LINK_DISABLED,
                    "MESSAGING_FILE_READ_CHANGED",
                    "The original private conversation file route changed.",
                ),
                Owner::Talent => (
                    "talent", "shared-talent-content", TALENT_LINK_DISABLED,
                    "TALENT_FILE_READ_CHANGED",
                    "The original Recruitment evidence, candidate privacy or accepted hire source or current account changed during its private read.",
                ),
                Owner::SupportIncident => (
                    "support-incident", "shared-incident-content", INCIDENT_LINK_DISABLED,
                    "SUPPORT_INCIDENT_FILE_READ_CHANGED",
                    "The original incident, eligible owner/reviewer, linked source or current account changed during its private read.",
                ),
                Owner::Brand => (
                    "brand", "shared-brand-content", BRAND_LINK_DISABLED,
                    "BRAND_FILE_READ_CHANGED",
                    "The original Brand evidence, organization source or current account changed during its private read.",
                ),
                Owner::Inventory => (
                    "inventory", "shared-inventory-content", INVENTORY_LINK_DISABLED,
                    "INVENTORY_FILE_READ_CHANGED",
                    "The original Inventory source or current account changed during its private read.",
                ),
                Owner::SupportTicket => (
                    "support-ticket", "shared-ticket-content", TICKET_LINK_DISABLED,
                    "SUPPORT_FILE_READ_CHANGED",
                    "The original Helpdesk case, linked source, evidence or selected authority changed during its private read.",
                ),
                _ => (
                    "supplier-bill", "shared-supplier-bill-content", SUPPLIER_BILL_LINK_DISABLED,
                    "SUPPLIER_BILL_FILE_READ_CHANGED",
                    "The actual payable invoice identity, original supplier or receipt, private evidence or selected authority changed during its read.",
                ),
            };
            let mut disabled = parts.headers.get_all(disabled_header).iter();
            let mut response = match (disabled.next(), disabled.next()) {
                (None, None) => {
                    let mut headers = parts.headers.clone();
                    headers.remove(SUPPLIER_BILL_ATTACHMENT_ID);
                    headers.remove(MESSAGING_ATTACHMENT_ID);
                    headers.remove(TALENT_ATTACHMENT_ID);
                    headers.remove(INCIDENT_ATTACHMENT_ID);
                    headers.remove(TICKET_ATTACHMENT_ID);
                    headers.remove(BRAND_ATTACHMENT_ID);
                    headers.remove(INVENTORY_ATTACHMENT_ID);
                    dispatch(
                        routers.core,
                        &headers,
                        format!("{link}/{path}?variant={variant}"),
                    )
                    .await
                }
                (Some(value), None) if value == "1" => error(
                    StatusCode::NOT_FOUND,
                    "ATTACHMENTS_DISABLED",
                    "The attachment platform is not enabled for this release.",
                ),
                _ => malformed(),
            };
            if response.status() == StatusCode::NO_CONTENT {
                response = error(
                    StatusCode::CONFLICT,
                    changed_code,
                    changed_message,
                );
            }
            response
                .headers_mut()
                .insert(CONTENT_OWNER, HeaderValue::from_static(label));
            response
        }
        None => {
            let mut response = dispatch(
                routers.core,
                &parts.headers,
                format!("{link}/shared-project-content?variant={variant}"),
            )
            .await;
            if response.status() != StatusCode::NO_CONTENT {
                response
                    .headers_mut()
                    .insert(CONTENT_OWNER, HeaderValue::from_static("project"));
            }
            response
        }
    }
}

async fn read_owner(response: Response) -> Option<Owner> {
    if response.status() != StatusCode::OK {
        return None;
    }
    let bytes = to_bytes(response.into_body(), OWNER_REPLY_LIMIT)
        .await
        .ok()?;
    let reply: OwnerReply = serde_json::from_slice(&bytes).ok()?;
    Some(reply.data.route)
}

async fn dispatch(router: Router, headers: &HeaderMap, path: String) -> Response {
    let Ok(uri) = path.parse::<Uri>() else {
        return malformed();
    };
    let mut request = Request::new(Body::empty());
    *request.uri_mut() = uri;
    *request.headers_mut() = headers.clone();
    match router.oneshot(request).await {
        Ok(response) => response,
        Err(never) => match never {},
    }
}

fn encode_segment(segment: &str) -> String {
    let mut encoded = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'~') {
            encoded.push(char::from(byte));
        } else {
            write!(encoded, "%{byte:02X}").expect("writing to a String cannot fail");
        }
    }
    encoded
}

fn malformed() -> Response {
    error(
        StatusCode::UNPROCESSABLE_ENTITY,
        "ATTACHMENT_REQUEST_INVALID",
        "Review the file request.",
    )
}

fn owner_unavailable() -> Response {
    error(
        StatusCode::SERVICE_UNAVAILABLE,
        "ATTACHMENT_OWNER_UNAVAILABLE",
        "File evidence ownership is unavailable.",
    )
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (
        status,
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(serde_json::json!({ "error": { "code": code, "message": message } })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: &str) -> Request {
        axum::http::Request::get(format!(
            "/api/v1/holdings/acme/attachment-links/{id}/shared-link-content?variant=preview"
        ))
        .header(header::HOST, "acme.example")
        .header(header::COOKIE, "account=proof")
        .header(header::ORIGIN, "https://acme.example")
        .header("x-erpx-context-assignment", "assignment")
        .header("x-erpx-workspace-branch", "branch")
        .body(Body::empty())
        .unwrap()
    }

    fn core() -> Router {
        Router::new()
            .route(
                "/api/v1/holdings/{slug}/attachment-links/{id}/content-owner",
                get(|Path((_, id)): Path<(String, String)>| async move {
                    let route = match id.as_str() {
                        "generic" => "generic",
                        "missing-finance" => "financePayment",
                        "supplier-bill" | "supplier-bill-retargeted" => "supplier-bill",
                        _ => "field",
                    };
                    Json(serde_json::json!({ "data": { "route": route } }))
                }),
            )
            .route(
                "/api/v1/holdings/{slug}/attachment-links/{id}/shared-project-content",
                get(|| async { StatusCode::NO_CONTENT }),
            )
            .route(
                "/api/v1/holdings/{slug}/attachment-links/{id}/shared-supplier-bill-content",
                get(
                    |Path((_, id)): Path<(String, String)>, request: Request| async move {
                        assert!(!request.headers().contains_key(SUPPLIER_BILL_ATTACHMENT_ID));
                        if id == "supplier-bill" {
                            StatusCode::LOCKED
                        } else {
                            StatusCode::NO_CONTENT
                        }
                    },
                ),
            )
    }

    #[tokio::test]
    async fn preserves_signed_headers_opaque_path_and_specialized_response() {
        let specialized = Router::new().route(
            "/api/v1/holdings/{slug}/field-service/attachment-links/{id}/content",
            get(
                |Path((slug, id)): Path<(String, String)>, request: Request| async move {
                    assert_eq!(slug, "acme");
                    assert_eq!(id, "../source?#");
                    assert_eq!(request.uri().query(), Some("variant=preview"));
                    assert_eq!(request.headers()[header::HOST], "acme.example");
                    assert_eq!(request.headers()[header::COOKIE], "account=proof");
                    assert_eq!(request.headers()[header::ORIGIN], "https://acme.example");
                    assert_eq!(request.headers()["x-erpx-context-assignment"], "assignment");
                    assert_eq!(request.headers()["x-erpx-workspace-branch"], "branch");
                    (
                        StatusCode::NOT_FOUND,
                        [("x-erpx-checksum-sha256", "fixture")],
                        Json(serde_json::json!({"error":{"code":"OWNER_NOT_FOUND"}})),
                    )
                },
            ),
        );
        let response = shared_link_content_router(core(), specialized)
            .oneshot(request("..%2Fsource%3F%23"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(response.headers()[CONTENT_OWNER], "field");
        assert_eq!(response.headers()["x-erpx-checksum-sha256"], "fixture");
    }

    #[tokio::test]
    async fn handles_unmounted_private_and_context_fences_without_generic_fallback() {
        let router = shared_link_content_router(core(), Router::new());
        let response = router.clone().oneshot(request("generic")).await.unwrap();
        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        assert!(!response.headers().contains_key(CONTENT_OWNER));

        let response = router
            .clone()
            .oneshot(request("missing-finance"))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(response.headers()[CONTENT_OWNER], "financePayment");

        for (name, value, status, marker) in [
            (MISSING_CONTEXT, "1", StatusCode::CONFLICT, Some("field")),
            (
                SPECIALIZED_ORIGIN_OVER_LIMIT,
                "1",
                StatusCode::SERVICE_UNAVAILABLE,
                Some("field"),
            ),
            (
                "x-erpx-api-transport",
                "private",
                StatusCode::NOT_FOUND,
                None,
            ),
        ] {
            let mut request = request("field");
            request
                .headers_mut()
                .insert(name, HeaderValue::from_static(value));
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(
                response
                    .headers()
                    .get(CONTENT_OWNER)
                    .and_then(|value| value.to_str().ok()),
                marker,
            );
        }
    }

    #[tokio::test]
    async fn supplier_bill_denial_and_retargeting_never_fall_through_to_generic() {
        let router = shared_link_content_router(core(), Router::new());
        for (id, status) in [
            ("supplier-bill", StatusCode::LOCKED),
            ("supplier-bill-retargeted", StatusCode::CONFLICT),
        ] {
            let mut request = request(id);
            request.headers_mut().insert(
                SUPPLIER_BILL_ATTACHMENT_ID,
                HeaderValue::from_static("foreign-attachment"),
            );
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(response.headers()[CONTENT_OWNER], "supplier-bill");
        }

        for (id, status, owner) in [
            (
                "supplier-bill",
                StatusCode::NOT_FOUND,
                Some("supplier-bill"),
            ),
            ("generic", StatusCode::NO_CONTENT, None),
        ] {
            let mut request = request(id);
            request
                .headers_mut()
                .insert(SUPPLIER_BILL_LINK_DISABLED, HeaderValue::from_static("1"));
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status);
            assert_eq!(
                response
                    .headers()
                    .get(CONTENT_OWNER)
                    .and_then(|value| value.to_str().ok()),
                owner,
            );
        }
    }
}
