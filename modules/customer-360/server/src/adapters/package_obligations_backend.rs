use crate::adapters::package_obligations::{
    PortalPackageObligationFact, portal_package_obligations,
};
use crate::adapters::package_obligations_http::{
    PortalPackageObligationsBackend, PortalPackageObligationsFuture,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgPool;

fn company_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_COMPANY_INVALID",
        "Use the registered Holding Company.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn check_company(company_id: &str) -> Result<(), BusinessError> {
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(configuration_invalid());
    }
    Ok(())
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_UNAVAILABLE",
        "The portal package obligations are temporarily unavailable.",
    )
}

#[derive(Clone, Debug)]
pub struct PgPortalPackageObligationsBackend {
    pool: PgPool,
    company_id: String,
}

impl PgPortalPackageObligationsBackend {
    pub fn new(pool: PgPool, company_id: &str) -> Result<Self, BusinessError> {
        check_company(company_id)?;
        Ok(Self {
            pool,
            company_id: company_id.to_owned(),
        })
    }

    pub fn from_database_pool(
        pool: &DatabasePool,
        company_id: &str,
    ) -> Result<Self, BusinessError> {
        check_company(company_id)?;
        Self::new(pool.raw().clone(), company_id)
    }
}

impl PortalPackageObligationsBackend for PgPortalPackageObligationsBackend {
    fn facts<'a>(
        &'a self,
        company_id: &'a str,
    ) -> PortalPackageObligationsFuture<'a, Vec<PortalPackageObligationFact>> {
        Box::pin(async move {
            if company_id != self.company_id {
                return Err(company_invalid());
            }
            let mut connection = self.pool.acquire().await.map_err(|_| unavailable())?;
            portal_package_obligations(&mut connection, company_id)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::postgres::PgPoolOptions;

    fn lazy_pool() -> PgPool {
        PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx_unused")
            .expect("lazy pool")
    }

    fn backend() -> PgPortalPackageObligationsBackend {
        PgPortalPackageObligationsBackend::new(lazy_pool(), "company-a").expect("backend")
    }

    #[test]
    fn constructor_rejects_empty_or_oversized_company() {
        for company_id in ["", &"x".repeat(201)] {
            let error = check_company(company_id).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(
                error.code,
                "CUSTOMER_360_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID"
            );
        }
        assert!(check_company("company-a").is_ok());
        assert!(check_company(&"é".repeat(200)).is_ok());
    }

    #[tokio::test]
    async fn constructor_rejects_invalid_company_with_pool() {
        for company_id in ["", &"x".repeat(201)] {
            let error =
                PgPortalPackageObligationsBackend::new(lazy_pool(), company_id).unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(
                error.code,
                "CUSTOMER_360_PACKAGE_OBLIGATIONS_CONFIGURATION_INVALID"
            );
        }
    }

    #[tokio::test]
    async fn foreign_company_fails_forbidden_without_touching_the_pool() {
        let error = backend().facts("company-b").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(
            error.code,
            "CUSTOMER_360_PACKAGE_OBLIGATIONS_COMPANY_INVALID"
        );
    }

    #[tokio::test]
    async fn registered_company_on_an_unreachable_pool_fails_unavailable() {
        let error = backend().facts("company-a").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "CUSTOMER_360_PACKAGE_OBLIGATIONS_UNAVAILABLE");
    }
}
