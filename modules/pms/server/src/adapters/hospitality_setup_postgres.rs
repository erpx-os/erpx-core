//! Postgres execution for the PMS-owned `hospitalitySetup` facts.
//!
//! `properties` reuses the exact `pms_rd_hospitality_setup_properties`
//! literal (wave-1 `native_r3_hospitality_setup_properties` SQL, untouched).
//! `hotel` is the bounded `loadPms` snapshot: the property point read scoped
//! to the actor Company, its workspace scope check, and the
//! room/room_type/rate records (`pms_rd_all_records` projection + kind
//! filter, which is all the TS application and readiness consume).
//!
//! Cross-owner facts are not executed here: their native SQL kinds live in
//! the Organization/Commerce/POS/Identity/Finance crates. `UnavailableSetupFacts`
//! fails closed until composition binds each owner reader.
use crate::application::hospitality_setup::{HospitalitySetupFacts, PmsSetupRead, SetupFuture};
use crate::domain::hospitality_setup::{
    HotelProperty, HotelSnapshot, Row, SetupActor, SetupProperty, SetupRecord, canonical_config,
    configuration_unavailable, hotel_missing, hotel_outside_workspace, setup_facts_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row as _;

pub const SETUP_PROPERTIES_SQL: &str = "SELECT id,name,state,business_date FROM pms_properties WHERE company_id=$1 AND branch_id=$2 ORDER BY name";
pub const SETUP_HOTEL_PROPERTY_SQL: &str = "SELECT id,company_id,branch_id,name,business_date,state,version,config_json FROM pms_properties WHERE id=$1 AND company_id=$2";
pub const SETUP_HOTEL_RECORDS_SQL: &str = "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=$1 AND kind IN ('room_type','room','rate') ORDER BY updated_at,id";

pub struct PgPmsSetupRead {
    pool: DatabasePool,
}

impl PgPmsSetupRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column)
        .map_err(|_| configuration_unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column)
        .map_err(|_| configuration_unavailable())
}

impl PmsSetupRead for PgPmsSetupRead {
    fn properties<'a>(
        &'a self,
        company: &'a str,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<SetupProperty>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let branch = branch.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                Box::pin(async move {
                    let rows = sqlx::query(SETUP_PROPERTIES_SQL)
                        .bind(company.as_str())
                        .bind(branch.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| configuration_unavailable())?;
                    rows.iter()
                        .map(|row| {
                            Ok(SetupProperty {
                                id: text(row, "id")?,
                                name: text(row, "name")?,
                                state: text(row, "state")?,
                                business_date: text(row, "business_date")?,
                            })
                        })
                        .collect()
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => configuration_unavailable(),
            })
        })
    }

    fn hotel<'a>(&'a self, actor: &'a SetupActor, id: &'a str) -> SetupFuture<'a, HotelSnapshot> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = actor.company_id.clone();
        let actor_branch = actor.branch_id.clone();
        let outside = actor.beta || actor.department_id.is_some();
        let id = id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let actor_branch = actor_branch.clone();
                let id = id.clone();
                Box::pin(async move {
                    let row = sqlx::query(SETUP_HOTEL_PROPERTY_SQL)
                        .bind(id.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| configuration_unavailable())?
                        .ok_or_else(hotel_missing)?;
                    let property = HotelProperty {
                        id: text(&row, "id")?,
                        company_id: text(&row, "company_id")?,
                        branch_id: text(&row, "branch_id")?,
                        name: text(&row, "name")?,
                        business_date: text(&row, "business_date")?,
                        state: text(&row, "state")?,
                        version: integer(&row, "version")?,
                        config: canonical_config(
                            serde_json::from_str(&text(&row, "config_json")?)
                                .map_err(|_| configuration_unavailable())?,
                        )?,
                    };
                    if outside
                        || actor_branch
                            .as_deref()
                            .is_some_and(|b| b != property.branch_id)
                    {
                        return Err(PgTransactionError::Business(hotel_outside_workspace()));
                    }
                    let rows = sqlx::query(SETUP_HOTEL_RECORDS_SQL)
                        .bind(property.id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| configuration_unavailable())?;
                    let mut records = Vec::with_capacity(rows.len());
                    for row in &rows {
                        let data: serde_json::Value =
                            serde_json::from_str(&text(row, "data_json")?)
                                .map_err(|_| configuration_unavailable())?;
                        records.push(SetupRecord {
                            id: text(row, "id")?,
                            kind: text(row, "kind")?,
                            version: integer(row, "version")?,
                            updated_at: integer(row, "updated_at")?,
                            data,
                        });
                    }
                    Ok(HotelSnapshot { property, records })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => configuration_unavailable(),
            })
        })
    }
}

/// Fail-closed cross-owner facts until composition binds the Organization,
/// Commerce, POS, Identity Access and Finance native readers.
pub struct UnavailableSetupFacts;

fn unavailable<T>() -> SetupFuture<'static, T> {
    Box::pin(async move { Err(setup_facts_unavailable()) })
}

impl HospitalitySetupFacts for UnavailableSetupFacts {
    fn branches<'a>(
        &'a self,
        _company: &'a str,
        _branch: Option<&'a str>,
        _branch2: Option<&'a str>,
    ) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn commerce<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Option<Row>> {
        unavailable()
    }
    fn settings<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Option<Row>> {
        unavailable()
    }
    fn warehouses<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn registers<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn charts<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn accounts<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn products<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn tables<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Vec<Row>> {
        unavailable()
    }
    fn stock<'a>(&'a self, _company: &'a str, _branch: &'a str) -> SetupFuture<'a, Option<Row>> {
        unavailable()
    }
    fn company_name<'a>(&'a self, _company: &'a str) -> SetupFuture<'a, Option<Row>> {
        unavailable()
    }

    fn roles<'a>(
        &'a self,
        _company: &'a str,
        _now1: i64,
        _now2: i64,
        _branch: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }

    fn periods<'a>(
        &'a self,
        _company: &'a str,
        _date: &'a str,
        _date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>> {
        Box::pin(async move { Err(setup_facts_unavailable()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_literals_match_retained_kinds() {
        assert_eq!(
            SETUP_PROPERTIES_SQL,
            "SELECT id,name,state,business_date FROM pms_properties WHERE company_id=$1 AND branch_id=$2 ORDER BY name"
        );
        assert_eq!(
            SETUP_HOTEL_PROPERTY_SQL,
            "SELECT id,company_id,branch_id,name,business_date,state,version,config_json FROM pms_properties WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(
            SETUP_HOTEL_RECORDS_SQL,
            "SELECT id,kind,data_json,version,updated_at FROM pms_records WHERE property_id=$1 AND kind IN ('room_type','room','rate') ORDER BY updated_at,id"
        );
    }

    #[tokio::test]
    async fn unavailable_facts_fail_closed() {
        let facts = UnavailableSetupFacts;
        let err = facts.commerce("company-1").await.unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_FACTS_UNAVAILABLE");
        let err = facts
            .roles("company-1", 1, 2, "branch-1")
            .await
            .unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_FACTS_UNAVAILABLE");
    }
}
