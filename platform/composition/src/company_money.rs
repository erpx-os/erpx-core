//! Native Company Money read composition.
//!
//! Company-keyed reads carry no browser WorkContext, so composition resolves
//! the owner pool and delegates to the Finance owner's exported readers. The
//! SQL stays in the owner crate; this module only owns the pool choice.
use erpx_finance_server::public::company_money_http::{
    CompanyMoneyHttpBackend, CompanyMoneyRatesFuture, CompanyMoneyScaleFuture,
    company_money_read_router, read_company_currency_scale, read_company_fx_rates,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMPANY_MONEY_READ_UNAVAILABLE",
        "The Company Money read is unavailable.",
    )
}

pub struct CompanyMoneyBackend {
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
    search: Vec<DatabasePool>,
}

impl CompanyMoneyBackend {
    pub fn new(holding: DatabasePool) -> Self {
        Self {
            holding,
            companies: BTreeMap::new(),
            search: Vec::new(),
        }
    }

    /// Company-keyed native callers fall back to the owning Holding pool when
    /// the Company is not in the configured owner map.
    pub fn with_companies(mut self, companies: BTreeMap<String, DatabasePool>) -> Self {
        self.companies = companies;
        self
    }

    /// Test-profile only: Holding write pools probed for a Company that is
    /// not in the configured owner map (ephemeral fixture Companies live in
    /// exactly one Holding database; the first-Holding fallback would read
    /// the wrong database and return an empty rate list).
    pub fn with_search_pools(mut self, search: Vec<DatabasePool>) -> Self {
        self.search = search;
        self
    }

    async fn pool_for(&self, company: &str) -> DatabasePool {
        if let Some(pool) = self.companies.get(company) {
            return pool.clone();
        }
        for pool in &self.search {
            let Ok(mut connection) = pool.raw().acquire().await else {
                continue;
            };
            let owned = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND kind='company')",
            )
            .bind(company)
            .fetch_one(&mut *connection)
            .await
            .unwrap_or(false);
            if owned {
                return pool.clone();
            }
        }
        self.holding.clone()
    }
}

impl CompanyMoneyHttpBackend for CompanyMoneyBackend {
    fn rates<'a>(&'a self, company_id: &'a str) -> CompanyMoneyRatesFuture<'a> {
        Box::pin(async move {
            let pool = self.pool_for(company_id).await;
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            read_company_fx_rates(&mut connection, company_id).await
        })
    }

    fn scale<'a>(
        &'a self,
        company_id: &'a str,
        currency: &'a str,
    ) -> CompanyMoneyScaleFuture<'a> {
        Box::pin(async move {
            let pool = self.pool_for(company_id).await;
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            read_company_currency_scale(&mut connection, company_id, currency).await
        })
    }
}

pub fn company_money_reads(
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
) -> Result<Router, BusinessError> {
    company_money_reads_with_search(holding, companies, Vec::new())
}

pub fn company_money_reads_with_search(
    holding: DatabasePool,
    companies: BTreeMap<String, DatabasePool>,
    search: Vec<DatabasePool>,
) -> Result<Router, BusinessError> {
    Ok(company_money_read_router(Arc::new(
        CompanyMoneyBackend::new(holding)
            .with_companies(companies)
            .with_search_pools(search),
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_finance_server::public::ManualRate;
    use erpx_platform_runtime_server::public::http_support::{body, Body, Request, StatusCode};
    use tower::ServiceExt;

    struct Fake;

    impl CompanyMoneyHttpBackend for Fake {
        fn rates<'a>(&'a self, _company_id: &'a str) -> CompanyMoneyRatesFuture<'a> {
            Box::pin(async move { Ok(Vec::<ManualRate>::new()) })
        }
        fn scale<'a>(
            &'a self,
            _company_id: &'a str,
            _currency: &'a str,
        ) -> CompanyMoneyScaleFuture<'a> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[tokio::test]
    async fn company_money_route_matches() {
        let router = erpx_platform_runtime_server::public::foundation_router()
            .merge(company_money_read_router(Arc::new(Fake)));
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/companies/co-1/finance/company-money/rates")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}
