use crate::native::adapters::native_read_http::{
    MarketingPlanExecuteFuture, MarketingPlanExecutePort, MarketingPlanExecuteRequest,
    NativeReadPlanBackend, NativeReadPlanRequest,
};
use crate::native::adapters::native_guard;
use crate::native::adapters::native_read_postgres::PgMarketingReadBackend;
use crate::native::adapters::native_read_impl::{invalid, is_owner_lock, is_owner_read};
use erpx_platform_runtime_server::public::postgres::DatabasePool;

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
            || is_owner_lock(kind)
            || native_guard::is_guard(kind)
            || native_guard::is_statement(kind)
    }
}

impl MarketingPlanExecutePort for PgMarketingPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: MarketingPlanExecuteRequest<'a>,
    ) -> MarketingPlanExecuteFuture<'a> {
        Box::pin(async move {
            if !Self::resolves(request.kind) {
                return Err(invalid());
            }
            self.backend
                .execute(NativeReadPlanRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    kind: request.kind,
                    scope: request.scope,
                })
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::adapters::native_guard;
    use crate::native::adapters::native_read_impl as kinds;

    #[test]
    fn reads_locks_guards_and_statements_resolve_for_execution() {
        for kind in kinds::kinds() {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in kinds::lock_kinds() {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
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
        ] {
            assert!(PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
        for kind in ["marketing_campaigns_read", "marketing_stmt_6", "bogus.read", ""] {
            assert!(!PgMarketingPlanExecutor::resolves(kind), "{kind}");
        }
    }
}
