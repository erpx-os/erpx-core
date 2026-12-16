//! Fail-closed default for the Assets accounting command backend.
//!
//! The router in [`super::asset_accounting_http`] owns transport only;
//! the nine POST command kinds are Finance-owned writes. The real owner
//! backend lives in the Finance crate
//! (`FinanceAssetAccountingBackend` over `PgAssetAccountingPorts`, serializable
//! owner unit with the `command_receipts` idempotency ledger, re-exported at
//! `erpx_finance_server::public::asset_accounting`); this crate cannot
//! depend on it without a cycle, so composition mounts it on
//! [`super::asset_accounting_http::AssetAccountingTarget`]. Until then this
//! backend returns `503` for every command and never touches a pool, a
//! body, or caller-supplied SQL.
use super::asset_accounting_http::{
    AssetAccountingBackend, AssetAccountingCommandRequest, AssetAccountingFuture,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Stable error code returned for every accounting command.
pub const ASSETS_ACCOUNTING_UNAVAILABLE_CODE: &str = "ASSETS_ACCOUNTING_UNAVAILABLE";
/// Fixed blocker message; it never echoes request data.
pub const ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE: &str =
    "The Assets accounting command backend is unavailable.";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        ASSETS_ACCOUNTING_UNAVAILABLE_CODE,
        ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE,
    )
}

/// Default backend for composition targets that have no Finance owner
/// unit mounted. Construction is infallible and opens no connection.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableAssetAccountingBackend;

impl AssetAccountingBackend for UnavailableAssetAccountingBackend {
    fn command<'a>(
        &'a self,
        _request: AssetAccountingCommandRequest<'a>,
    ) -> AssetAccountingFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(unavailable()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::asset_accounting_http::{
        AccountingCommand, AssetAccountingTarget, DisposalDecision, asset_accounting_router,
    };
    use erpx_platform_runtime_server::public::http_support::{
        HeaderMap, HeaderValue, StatusCode, body::Body, header,
    };
    use erpx_platform_shared_server::public::CommandKey;
    use std::sync::Arc;
    use tower::ServiceExt;

    fn all_commands() -> Vec<AccountingCommand> {
        vec![
            AccountingCommand::Create,
            AccountingCommand::CreateChart,
            AccountingCommand::CreateAccount,
            AccountingCommand::CreatePeriod,
            AccountingCommand::ConfirmRate,
            AccountingCommand::Edit("asset-1".to_owned()),
            AccountingCommand::Cancel("asset-1".to_owned()),
            AccountingCommand::Recognize("asset-1".to_owned()),
            AccountingCommand::PrepareDisposal("asset-1".to_owned()),
            AccountingCommand::DecideDisposal {
                disposal_id: "d-1".to_owned(),
                decision: DisposalDecision::Post,
            },
            AccountingCommand::DecideDisposal {
                disposal_id: "d-1".to_owned(),
                decision: DisposalDecision::Cancel,
            },
        ]
    }

    #[tokio::test]
    async fn every_command_kind_fails_closed_unavailable() {
        let backend = UnavailableAssetAccountingBackend;
        let headers = HeaderMap::new();
        let key = CommandKey::new("command-key-1").unwrap();
        for command in all_commands() {
            for body in [&b"{}"[..], &b"{not-json"[..], &b""[..]] {
                let error = backend
                    .command(AssetAccountingCommandRequest {
                        host: "acme.example.test",
                        holding_slug: "acme",
                        company: "acme:co",
                        headers: &headers,
                        command: &command,
                        body,
                        key: &key,
                    })
                    .await
                    .expect_err("fail-closed backend must not succeed");
                assert_eq!(error.kind, FailureKind::Unavailable, "command: {command:?}");
                assert_eq!(error.code, ASSETS_ACCOUNTING_UNAVAILABLE_CODE);
                assert_eq!(error.message, ASSETS_ACCOUNTING_UNAVAILABLE_MESSAGE);
            }
        }
    }

    #[tokio::test]
    async fn router_returns_503_and_transport_errors_still_win() {
        let router = asset_accounting_router(vec![AssetAccountingTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme:co".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(UnavailableAssetAccountingBackend),
        }])
        .unwrap();
        let root = "/api/v1/holdings/acme/assets/financial-assets";
        let mut ok = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri(root)
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://acme.example.test")
            .header("idempotency-key", "command-key-1")
            .body(Body::from("{}"))
            .unwrap();
        ok.headers_mut()
            .insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        let response = router.clone().oneshot(ok).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed["error"]["code"], ASSETS_ACCOUNTING_UNAVAILABLE_CODE);
        // Wrong Origin is rejected by transport before the backend runs.
        let forbidden = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri(root)
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://other.example.test")
            .header("idempotency-key", "command-key-1")
            .body(Body::from("{}"))
            .unwrap();
        let response = router.clone().oneshot(forbidden).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
}
