//! Native Sales service-product list use case.
//!
//! Repository SQL stays on the caller's retained serializable Holding
//! transaction. The application enforces the current actor policy and
//! validates every bounded owner row before presentation.
use crate::domain::sales_service_products::{
    SalesServiceProductReadActor, SalesServiceProductRow, validate_rows,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use std::future::Future;

pub type SalesServiceProductReadFuture<'a, T, E> =
    std::pin::Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait SalesServiceProductReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn list<'a>(
        &'a mut self,
        company: &'a CompanyId,
    ) -> SalesServiceProductReadFuture<'a, Vec<SalesServiceProductRow>, Self::Error>;
}

pub async fn sales_service_products<R: SalesServiceProductReadRepository>(
    actor: &SalesServiceProductReadActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<SalesServiceProductRow>, R::Error> {
    actor.require_read(now)?;
    let rows = repository.list(&actor.company_id).await?;
    validate_rows(&rows)?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str], modules: &[&str], expires_at: i64) -> SalesServiceProductReadActor {
        SalesServiceProductReadActor {
            user_id: "user-1".into(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
            modules: modules.iter().map(|v| (*v).to_owned()).collect(),
            expires_at,
        }
    }

    fn allowed() -> SalesServiceProductReadActor {
        actor(&["commerce.read", "commerce.sales"], &["sales"], NOW.get() + 1_000)
    }

    struct CountingRepo {
        calls: usize,
        rows: Vec<SalesServiceProductRow>,
    }

    impl SalesServiceProductReadRepository for CountingRepo {
        type Error = BusinessError;

        fn list<'a>(
            &'a mut self,
            _company: &'a CompanyId,
        ) -> SalesServiceProductReadFuture<'a, Vec<SalesServiceProductRow>, Self::Error> {
            Box::pin(async move {
                self.calls += 1;
                Ok(self.rows.clone())
            })
        }
    }

    fn row() -> SalesServiceProductRow {
        SalesServiceProductRow {
            id: "products-1".into(),
            sku: "SVC-1".into(),
            name: "Consulting".into(),
            unit: "hour".into(),
            price_minor: 12_500,
            tax_bps: 700,
            status: "active".into(),
            version: 1,
        }
    }

    #[tokio::test]
    async fn allowed_actor_reads_validated_rows() {
        let mut repo = CountingRepo { calls: 0, rows: vec![row()] };
        let rows = sales_service_products(&allowed(), &mut repo, NOW).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].price_minor, 12_500);
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn denied_actor_never_reaches_repository() {
        for (permissions, modules) in [
            (&["commerce.read"][..], &["sales"][..]),
            (&["commerce.sales"][..], &["sales"][..]),
            (&["commerce.read", "commerce.sales"][..], &["finance"][..]),
        ] {
            let denied = actor(permissions, modules, NOW.get() + 1_000);
            let mut repo = CountingRepo { calls: 0, rows: vec![row()] };
            let error = sales_service_products(&denied, &mut repo, NOW).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(repo.calls, 0);
        }
        let expired = actor(
            &["commerce.read", "commerce.sales"],
            &["sales"],
            NOW.get(),
        );
        let mut repo = CountingRepo { calls: 0, rows: vec![] };
        let error = sales_service_products(&expired, &mut repo, NOW).await.unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(repo.calls, 0);
    }

    #[tokio::test]
    async fn invalid_source_row_fails_closed() {
        let mut bad = row();
        bad.status = "deleted".into();
        let mut repo = CountingRepo { calls: 0, rows: vec![bad] };
        let error = sales_service_products(&allowed(), &mut repo, NOW).await.unwrap_err();
        assert_eq!(error.code, "SALES_SERVICE_PRODUCTS_SOURCE_INVALID");
    }
}
