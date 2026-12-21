use crate::domain::bom::BomActor;
use crate::domain::production_order_command::order_not_found;
use crate::domain::production_order_read::{
    MAX_ORDERS, ProductionOrderRow, limit_exceeded, validate_order_id,
};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

pub type ProductionOrderReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait ProductionOrderReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn orders<'a>(
        &'a mut self,
        actor: &'a BomActor,
    ) -> ProductionOrderReadFuture<'a, Vec<ProductionOrderRow>, Self::Error>;

    fn order<'a>(
        &'a mut self,
        actor: &'a BomActor,
        id: &'a str,
    ) -> ProductionOrderReadFuture<'a, Option<ProductionOrderRow>, Self::Error>;
}

pub async fn production_orders<R: ProductionOrderReadRepository>(
    actor: &BomActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Vec<ProductionOrderRow>, R::Error> {
    actor.require_read(now).map_err(R::Error::from)?;
    let rows = repository.orders(actor).await?;
    if rows.len() > MAX_ORDERS {
        return Err(limit_exceeded().into());
    }
    for row in &rows {
        row.validate_source().map_err(R::Error::from)?;
    }
    Ok(rows)
}

pub async fn production_order<R: ProductionOrderReadRepository>(
    actor: &BomActor,
    repository: &mut R,
    order_id: &str,
    now: TimestampMillis,
) -> Result<ProductionOrderRow, R::Error> {
    actor.require_read(now).map_err(R::Error::from)?;
    validate_order_id(order_id).map_err(R::Error::from)?;
    let row = repository
        .order(actor, order_id)
        .await?
        .ok_or_else(|| R::Error::from(order_not_found()))?;
    row.validate_source().map_err(R::Error::from)?;
    Ok(row)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::production_order_read::source_invalid;
    use erpx_platform_shared_server::public::{CompanyId, FailureKind, RecordId};
    use std::sync::Mutex;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str], modules: &[&str], branch: Option<&str>) -> BomActor {
        BomActor {
            user_id: "operator".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: None,
            permissions: permissions
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            modules: modules.iter().map(|value| (*value).to_owned()).collect(),
            expires_at: NOW.get() + 60_000,
        }
    }

    fn allowed() -> BomActor {
        actor(&["records.read"], &["manufacturing"], Some("branch-1"))
    }

    fn row() -> ProductionOrderRow {
        ProductionOrderRow {
            id: "order-1".into(),
            specification_id: "spec-1".into(),
            specification_version: 1,
            specification_name: "Bounded assembly".into(),
            planned_quantity_milli: 10_000,
            status: "planned".into(),
            version: 1,
            warehouse_id: "warehouse-1".into(),
            updated_at: 100,
        }
    }

    struct Fake {
        rows: Vec<ProductionOrderRow>,
        calls: Mutex<usize>,
    }

    impl Fake {
        fn new(rows: Vec<ProductionOrderRow>) -> Self {
            Self {
                rows,
                calls: Mutex::new(0),
            }
        }
    }

    impl ProductionOrderReadRepository for Fake {
        type Error = BusinessError;

        fn orders<'a>(
            &'a mut self,
            _actor: &'a BomActor,
        ) -> ProductionOrderReadFuture<'a, Vec<ProductionOrderRow>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let rows = self.rows.clone();
            Box::pin(async move { Ok(rows) })
        }

        fn order<'a>(
            &'a mut self,
            _actor: &'a BomActor,
            id: &'a str,
        ) -> ProductionOrderReadFuture<'a, Option<ProductionOrderRow>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let found = self.rows.iter().find(|row| row.id == id).cloned();
            Box::pin(async move { Ok(found) })
        }
    }

    #[tokio::test]
    async fn authorized_actor_lists_and_reads_scoped_rows() {
        let mut fake = Fake::new(vec![row()]);
        assert_eq!(
            production_orders(&allowed(), &mut fake, NOW).await.unwrap(),
            vec![row()]
        );
        assert_eq!(
            production_order(&allowed(), &mut fake, "order-1", NOW)
                .await
                .unwrap(),
            row()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 2);
    }

    #[tokio::test]
    async fn permission_module_and_stale_contexts_fail_without_reading() {
        for who in [
            actor(&[], &["manufacturing"], None),
            actor(&["records.read"], &["planning"], None),
            actor(&["records.write"], &["manufacturing"], None),
        ] {
            let mut fake = Fake::new(vec![row()]);
            let error = production_orders(&who, &mut fake, NOW).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert_eq!(*fake.calls.lock().unwrap(), 0);
        }
        let mut stale = allowed();
        stale.expires_at = NOW.get();
        let mut fake = Fake::new(vec![row()]);
        let error = production_orders(&stale, &mut fake, NOW).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn absent_order_and_malformed_rows_fail_closed() {
        let mut fake = Fake::new(vec![row()]);
        assert_eq!(
            production_order(&allowed(), &mut fake, "order-2", NOW).await,
            Err(order_not_found())
        );
        let mut bad = row();
        bad.status = "released".into();
        let mut fake = Fake::new(vec![bad]);
        assert_eq!(
            production_orders(&allowed(), &mut fake, NOW).await,
            Err(source_invalid())
        );
    }

    #[tokio::test]
    async fn over_limit_and_invalid_id_fail_closed() {
        let rows = (0..=MAX_ORDERS).map(|_| row()).collect();
        let mut fake = Fake::new(rows);
        assert_eq!(
            production_orders(&allowed(), &mut fake, NOW).await,
            Err(limit_exceeded())
        );
        let mut fake = Fake::new(vec![row()]);
        assert!(
            production_order(&allowed(), &mut fake, "", NOW)
                .await
                .is_err()
        );
        assert_eq!(*fake.calls.lock().unwrap(), 0);
    }
}
