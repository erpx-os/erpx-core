use crate::application::commands::{PosFuture, PosHospitalityPort};
use crate::domain::commands::{PosPmsPropertyFacts, PosPmsSourceFacts, source_invalid};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

pub const HOTEL_DAY_SQL: &str = "SELECT state,business_date FROM pms_properties WHERE id=$1 AND company_id=$2 AND branch_id=$3 FOR SHARE";
pub const ROOM_CHARGE_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM pms_sources ps JOIN pms_properties p ON p.id=ps.property_id WHERE ps.source_key=$1 AND p.company_id=$2)";
pub const PMS_PROPERTY_SQL: &str = "SELECT branch_id,business_date,version,state FROM pms_properties WHERE id=$1 AND company_id=$2";
pub const PMS_SOURCE_PROPERTY_SQL: &str = "SELECT ps.property_id FROM pms_sources ps JOIN pms_properties p ON p.id=ps.property_id WHERE ps.source_key=$1 AND p.company_id=$2 AND p.branch_id=$3";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_HOSPITALITY_UNAVAILABLE",
        "The POS hospitality source is unavailable.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200
}

fn require_company(prepared: &CompanyId, given: &CompanyId) -> Result<(), BusinessError> {
    if prepared == given {
        Ok(())
    } else {
        Err(source_invalid())
    }
}

fn source_key(sale_id: &str) -> String {
    format!("pos:{sale_id}:{sale_id}")
}

pub struct PgPosHospitality<'c> {
    connection: &'c mut PgConnection,
    company: CompanyId,
}

impl<'c> PgPosHospitality<'c> {
    pub fn new(connection: &'c mut PgConnection, company: CompanyId) -> Self {
        Self { connection, company }
    }

    async fn ready(&mut self) -> Result<(), BusinessError> {
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                != "serializable"
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_HOSPITALITY_SERIALIZABLE_REQUIRED",
                "The POS hospitality source requires a serializable transaction.",
            ));
        }
        Ok(())
    }
}

impl PosHospitalityPort for PgPosHospitality<'_> {
    fn hotel_day_open<'a>(
        &'a mut self,
        company: &'a CompanyId,
        property_id: &'a str,
        branch_id: &'a str,
        date: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(property_id) || !valid_id(branch_id) || !valid_id(date) {
                return Err(source_invalid());
            }
            let row = sqlx::query(HOTEL_DAY_SQL)
                .bind(property_id)
                .bind(company.as_str())
                .bind(branch_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(match row {
                Some(row) => {
                    let state: String = row.try_get("state").map_err(|_| unavailable())?;
                    let business_date: String =
                        row.try_get("business_date").map_err(|_| unavailable())?;
                    state == "open" && business_date == date
                }
                None => false,
            })
        })
    }

    fn room_charge_exists<'a>(&'a mut self, sale_id: &'a str) -> PosFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            if !valid_id(sale_id) {
                return Err(source_invalid());
            }
            sqlx::query_scalar(ROOM_CHARGE_EXISTS_SQL)
                .bind(source_key(sale_id))
                .bind(self.company.as_str())
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn pms_property<'a>(
        &'a mut self,
        company: &'a CompanyId,
        property_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsPropertyFacts>> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(property_id) {
                return Err(source_invalid());
            }
            let row = sqlx::query(PMS_PROPERTY_SQL)
                .bind(property_id)
                .bind(company.as_str())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, sqlx::Error>(PosPmsPropertyFacts {
                    branch_id: row.try_get("branch_id")?,
                    business_date: row.try_get("business_date")?,
                    version: row.try_get("version")?,
                    state: row.try_get("state")?,
                })
            })
            .transpose()
            .map_err(|_| unavailable())
        })
    }

    fn pms_source_property<'a>(
        &'a mut self,
        company: &'a CompanyId,
        source_key: &'a str,
        branch_id: &'a str,
    ) -> PosFuture<'a, Option<PosPmsSourceFacts>> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(branch_id) {
                return Err(source_invalid());
            }
            let row = sqlx::query_scalar(PMS_SOURCE_PROPERTY_SQL)
                .bind(source_key)
                .bind(company.as_str())
                .bind(branch_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.map(|property_id| PosPmsSourceFacts { property_id }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &[(&str, &str, usize)] = &[
        (
            HOTEL_DAY_SQL,
            "SELECT state,business_date FROM pms_properties WHERE id=$1 AND company_id=$2 AND branch_id=$3 FOR SHARE",
            3,
        ),
        (
            ROOM_CHARGE_EXISTS_SQL,
            "SELECT EXISTS(SELECT 1 FROM pms_sources ps JOIN pms_properties p ON p.id=ps.property_id WHERE ps.source_key=$1 AND p.company_id=$2)",
            2,
        ),
        (
            PMS_PROPERTY_SQL,
            "SELECT branch_id,business_date,version,state FROM pms_properties WHERE id=$1 AND company_id=$2",
            2,
        ),
        (
            PMS_SOURCE_PROPERTY_SQL,
            "SELECT ps.property_id FROM pms_sources ps JOIN pms_properties p ON p.id=ps.property_id WHERE ps.source_key=$1 AND p.company_id=$2 AND p.branch_id=$3",
            3,
        ),
    ];

    #[test]
    fn hospitality_sql_matches_pms_shapes_with_bind_counts() {
        for (sql, expected, binds) in EXPECTED {
            assert_eq!(*sql, *expected);
            assert_eq!(sql.matches('$').count(), *binds, "bind count drifted");
        }
    }

    #[test]
    fn every_hospitality_statement_is_tenant_scoped() {
        for sql in [
            HOTEL_DAY_SQL,
            ROOM_CHARGE_EXISTS_SQL,
            PMS_PROPERTY_SQL,
            PMS_SOURCE_PROPERTY_SQL,
        ] {
            assert!(sql.contains("company_id=$"), "missing tenant predicate: {sql}");
        }
    }

    #[test]
    fn reads_are_select_only_and_hotel_day_locks_share() {
        for sql in [
            HOTEL_DAY_SQL,
            ROOM_CHARGE_EXISTS_SQL,
            PMS_PROPERTY_SQL,
            PMS_SOURCE_PROPERTY_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert!(!sql.contains("INSERT"), "{sql}");
            assert!(!sql.contains("UPDATE "), "{sql}");
            assert!(!sql.contains("DELETE"), "{sql}");
        }
        assert!(HOTEL_DAY_SQL.ends_with("FOR SHARE"));
        assert!(!PMS_PROPERTY_SQL.contains("FOR UPDATE"));
        assert!(!PMS_SOURCE_PROPERTY_SQL.contains("FOR UPDATE"));
    }

    #[test]
    fn valid_id_bounds() {
        assert!(!valid_id(""));
        assert!(valid_id("sale-1"));
        assert!(valid_id(&"x".repeat(200)));
        assert!(!valid_id(&"x".repeat(201)));
        assert!(valid_id(&"é".repeat(200)));
        assert!(!valid_id(&"é".repeat(201)));
    }

    #[test]
    fn room_charge_source_key_shape() {
        assert_eq!(source_key("sale-1"), "pos:sale-1:sale-1");
    }

    #[test]
    fn require_company_rejects_cross_tenant() {
        let prepared = CompanyId::new("company-1").unwrap();
        let same = CompanyId::new("company-1").unwrap();
        let other = CompanyId::new("company-2").unwrap();
        assert!(require_company(&prepared, &same).is_ok());
        let error = require_company(&prepared, &other).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }
}
