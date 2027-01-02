use super::content::{verified_generic_content_response, verified_link_content_response};
use super::{
    AttachmentContentHttpByLinkRequest, AttachmentReadHttpState, ensure_empty_body, error_response,
    malformed, missing, target,
};
use erpx_platform_runtime_server::public::http_support::{
    IntoResponse, Json, Path, Request, Response, State, StatusCode, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_projects_server::public::project_attachment_read_http::project_attachment_file_response;
use std::sync::Arc;

pub(super) async fn shared_project_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        if headers.contains_key("x-erpx-api-transport") {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let target = target(&state, &headers, &slug)?;
        let variant = match request.uri().query() {
            None | Some("") | Some("variant=original") => "original",
            Some("variant=preview") => "preview",
            _ => return Err(malformed()),
        };
        if link_id.is_empty() || link_id.contains('\0') {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_LINK_NOT_FOUND",
                "File link not found.",
            ));
        }
        ensure_empty_body(request).await?;
        target
            .backend
            .shared_project_content(AttachmentContentHttpByLinkRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                link_id: &link_id,
                variant,
                page: None,
            })
            .await
    }
    .await;
    match result {
        Ok(Some(content)) => project_attachment_file_response(content),
        Ok(None) => (
            StatusCode::NO_CONTENT,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}

pub(super) async fn shared_supplier_bill_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(
        state,
        slug,
        link_id,
        request,
        PrivateContentOwner::SupplierBill,
    )
    .await
}

pub(super) async fn shared_messaging_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(
        state,
        slug,
        link_id,
        request,
        PrivateContentOwner::Messaging,
    )
    .await
}

pub(super) async fn shared_talent_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Talent).await
}

pub(super) async fn shared_incident_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Incident).await
}

pub(super) async fn shared_ticket_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Ticket).await
}

pub(super) async fn shared_brand_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Brand).await
}

pub(super) async fn shared_inventory_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Inventory).await
}

pub(super) async fn shared_generic_content(
    State(state): State<Arc<AttachmentReadHttpState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    shared_private_content(state, slug, link_id, request, PrivateContentOwner::Generic).await
}

enum PrivateContentOwner {
    SupplierBill,
    Messaging,
    Talent,
    Incident,
    Ticket,
    Brand,
    Inventory,
    Generic,
}

async fn shared_private_content(
    state: Arc<AttachmentReadHttpState>,
    slug: String,
    link_id: String,
    request: Request,
    owner: PrivateContentOwner,
) -> Response {
    if request.headers().contains_key("x-erpx-api-transport") {
        return error_response(missing());
    }
    if request.method().as_str() != "GET" {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let variant = match request.uri().query() {
            None | Some("") | Some("variant=original") => "original",
            Some("variant=preview") => "preview",
            _ => return Err(malformed()),
        };
        if link_id.is_empty() || link_id.contains('\0') {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "ATTACHMENT_NOT_FOUND",
                "File evidence not found.",
            ));
        }
        ensure_empty_body(request).await?;
        let request = AttachmentContentHttpByLinkRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            link_id: &link_id,
            variant,
            page: None,
        };
        let generic = matches!(owner, PrivateContentOwner::Generic);
        let reply = match owner {
            PrivateContentOwner::SupplierBill => {
                target.backend.shared_supplier_bill_content(request).await
            }
            PrivateContentOwner::Messaging => {
                target.backend.shared_messaging_content(request).await
            }
            PrivateContentOwner::Talent => target.backend.shared_talent_content(request).await,
            PrivateContentOwner::Incident => target.backend.shared_incident_content(request).await,
            PrivateContentOwner::Ticket => target.backend.shared_ticket_content(request).await,
            PrivateContentOwner::Brand => target.backend.shared_brand_content(request).await,
            PrivateContentOwner::Inventory => {
                target.backend.shared_inventory_content(request).await
            }
            PrivateContentOwner::Generic => target.backend.shared_generic_content(request).await,
        };
        reply?
            .map(|reply| {
                if generic {
                    verified_generic_content_response(reply, variant)
                } else {
                    verified_link_content_response(reply, variant)
                }
            })
            .transpose()
    }
    .await;
    match result {
        Ok(Some(response)) => response,
        Ok(None) => (
            StatusCode::NO_CONTENT,
            [(header::CACHE_CONTROL, "private, no-store")],
        )
            .into_response(),
        Err(error) if error.code == "ATTACHMENT_NOT_AVAILABLE" => (
            StatusCode::LOCKED,
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
        Err(error) => error_response(error),
    }
}
