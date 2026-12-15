//! R3 axum ingress for Finance hospitality tax documents.
//!
//! Thin façade over the landed owner stack
//! (`hospitality_tax_documents_http` + Postgres repository): exact
//! registered `(Host, holding_slug)` targets, GET `invoiceId` query fact,
//! POST Origin/Idempotency-Key/body facts and `{data}` envelopes stay in
//! the owner router. This module only binds that router to the R3 route
//! path so composition can mount the deletion-ready surface; it never
//! mints an actor (composition resolves `requireWorkContext`).
use crate::adapters::hospitality_tax_documents_http::{
    HospitalityTaxDocumentsHttpBackend, HospitalityTaxDocumentsHttpTarget,
    HospitalityTaxDocumentsOriginPolicy, hospitality_tax_documents_router_with_origin_policy,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// One registered Holding target for the R3 surface.
pub struct HospitalityTaxDocumentsR3Target {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin, for example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn HospitalityTaxDocumentsHttpBackend>,
}

impl HospitalityTaxDocumentsR3Target {
    pub fn over_backend(
        host: String,
        holding_slug: String,
        origin: String,
        backend: Arc<dyn HospitalityTaxDocumentsHttpBackend>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            origin,
            backend,
        }
    }

    fn into_owner_target(self) -> HospitalityTaxDocumentsHttpTarget {
        HospitalityTaxDocumentsHttpTarget {
            host: self.host,
            holding_slug: self.holding_slug,
            origin: self.origin,
            backend: self.backend,
        }
    }
}

/// Owner-local R3 router on
/// `/api/v1/holdings/{holding_slug}/hospitality-tax-documents`
/// (Production origin policy). Duplicate/misorigined targets fail
/// router construction.
pub fn hospitality_tax_documents_router_r3(
    targets: Vec<HospitalityTaxDocumentsR3Target>,
) -> Result<Router, BusinessError> {
    hospitality_tax_documents_router_r3_with_origin_policy(
        targets,
        HospitalityTaxDocumentsOriginPolicy::Production,
    )
}

pub fn hospitality_tax_documents_router_r3_with_origin_policy(
    targets: Vec<HospitalityTaxDocumentsR3Target>,
    policy: HospitalityTaxDocumentsOriginPolicy,
) -> Result<Router, BusinessError> {
    hospitality_tax_documents_router_with_origin_policy(
        targets
            .into_iter()
            .map(HospitalityTaxDocumentsR3Target::into_owner_target)
            .collect(),
        policy,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::hospitality_tax_documents_http::{
        HospitalityTaxDocumentsHttpCommandRequest, HospitalityTaxDocumentsHttpFuture,
        HospitalityTaxDocumentsHttpState, HospitalityTaxDocumentsHttpViewRequest,
    };
    use crate::domain::hospitality_tax_documents::{
        Document, InvoiceSummary, TaxDocumentResult, TaxDocumentView,
    };
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, HeaderName, HeaderValue, StatusCode, to_bytes,
    };

    struct Backend;

    impl HospitalityTaxDocumentsHttpBackend for Backend {
        fn tax_document_view<'a>(
            &'a self,
            request: HospitalityTaxDocumentsHttpViewRequest<'a>,
        ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentView> {
            Box::pin(async move {
                Ok(TaxDocumentView {
                    invoice: InvoiceSummary {
                        id: request.invoice_id.clone(),
                        source_type: "pos".to_owned(),
                        currency: "THB".to_owned(),
                        total_minor: 10700,
                        tax_minor: 700,
                        status: "paid".to_owned(),
                    },
                    documents: Vec::<Document>::new(),
                    can_record: true,
                    can_review: false,
                    user_id: "cashier".to_owned(),
                })
            })
        }

        fn tax_document_command<'a>(
            &'a self,
            request: HospitalityTaxDocumentsHttpCommandRequest<'a>,
        ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentResult> {
            Box::pin(async move {
                Ok(TaxDocumentResult {
                    id: request.command.invoice_id().to_owned(),
                    state: "recorded".to_owned(),
                    version: 1,
                })
            })
        }
    }

    fn target() -> HospitalityTaxDocumentsR3Target {
        HospitalityTaxDocumentsR3Target::over_backend(
            "acme.jesadakorn.com".to_owned(),
            "acme".to_owned(),
            "https://acme.jesadakorn.com".to_owned(),
            Arc::new(Backend),
        )
    }

    fn owner_state() -> HospitalityTaxDocumentsHttpState {
        HospitalityTaxDocumentsHttpState::new(vec![target().into_owner_target()]).unwrap()
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    async fn body_text(
        response: erpx_platform_runtime_server::public::http_support::Response,
    ) -> String {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[test]
    fn router_builds_and_rejects_duplicate_targets() {
        assert!(hospitality_tax_documents_router_r3(vec![target()]).is_ok());
        let error = hospitality_tax_documents_router_r3(vec![target(), target()])
            .err()
            .expect("duplicate target rejected");
        assert_eq!(
            error.code,
            "FINANCE_HOSPITALITY_TAX_DOCUMENTS_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn get_view_and_bad_invoice_id_pin_ts_route() {
        let state = owner_state();
        let response = state
            .tax_document_view(
                &headers(&[]),
                "acme",
                Some("invoiceId=00000000-0000-4000-8000-000000000001"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            r#"{"data":{"canRecord":true,"canReview":false,"documents":[],"invoice":{"currency":"THB","id":"00000000-0000-4000-8000-000000000001","sourceType":"pos","status":"paid","taxMinor":700,"totalMinor":10700},"userId":"cashier"}}"#
        );

        let response = state
            .tax_document_view(&headers(&[]), "acme", Some("invoiceId=nope"))
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Use a valid document identifier."}}"#
        );
    }

    #[tokio::test]
    async fn post_origin_gate_and_success_pin_ts_command() {
        let state = owner_state();
        let body: Vec<u8> = serde_json::to_vec(&serde_json::json!({
            "action":"record",
            "invoiceId":"00000000-0000-4000-8000-000000000001",
            "issuer":"Issuer","externalReference":"TAX-1","issuedOn":"2026-09-01",
            "documentTotalMinor":10700,"documentTaxMinor":700,
            "reason":"Reviewed original paper"
        }))
        .unwrap();

        let response = state
            .tax_document_command(&headers(&[("idempotency-key", "abcd1234")]), "acme", &body)
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let response = state
            .tax_document_command(
                &headers(&[
                    ("origin", "https://acme.jesadakorn.com"),
                    ("idempotency-key", "abcd1234"),
                ]),
                "acme",
                &body,
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            r#"{"data":{"id":"00000000-0000-4000-8000-000000000001","state":"recorded","version":1}}"#
        );
    }
}
