use super::native_read_http::{
    MarketingPlanExecuteFuture, MarketingPlanExecutePort, MarketingPlanExecuteRequest,
    NativeReadPlanBackend, NativeReadPlanRequest,
};
use super::native_read_postgres::PgMarketingReadBackend;
use crate::public::native_read::{invalid, is_owner_read};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub struct PgMarketingPlanExecutor {
    backend: PgMarketingReadBackend,
}

impl PgMarketingPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            backend: PgMarketingReadBackend::new(pool),
        }
    }

    pub fn resolves(kind: &str) -> bool {
        is_owner_read(kind)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_PLAN_UNAVAILABLE",
        "The Marketing plan execution is unavailable.",
    )
}

impl MarketingPlanExecutePort for PgMarketingPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: MarketingPlanExecuteRequest<'a>,
    ) -> MarketingPlanExecuteFuture<'a> {
        Box::pin(async move {
            if !is_owner_read(request.kind) {
                return Err(invalid());
            }
            let value = self
                .backend
                .execute(NativeReadPlanRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    kind: request.kind,
                    scope: request.scope,
                })
                .await?;
            value.get("rows").cloned().ok_or_else(unavailable)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_guard;
    use crate::public::native_read as kinds;

    #[test]
    fn only_owner_read_kinds_resolve_for_execution() {
        for kind in kinds::kinds() {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in kinds::lock_kinds() {
            assert!(!PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in [
            native_guard::GUARD_ATTACHMENT_ASSET_VERSION,
            native_guard::GUARD_ATTACHMENT_CAMPAIGN_VERSION,
            native_guard::GUARD_FORM_CONTENT_EXISTS,
            native_guard::GUARD_MODULE_MEMBER_EXISTS,
            native_guard::GUARD_ATTACHMENT_REVIEWER,
            native_guard::GUARD_FILE_AUTHORITY,
            native_guard::STATEMENT_ATTACHMENT_ASSET_VERSION_STEP,
            native_guard::STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP,
            "marketing_campaigns_read",
            "marketing_stmt_6",
            "bogus.read",
        ] {
            assert!(!PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
    }
}
