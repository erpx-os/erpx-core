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

pub struct PosPmsPropertyFactsInput {
    pub company_id: CompanyId,
    pub property_id: String,
    pub facts: PosPmsPropertyFacts,
}

pub struct PosPmsSourceFactsInput {
    pub company_id: CompanyId,
    pub source_key: String,
    pub branch_id: String,
    pub facts: Option<PosPmsSourceFacts>,
}

fn valid_facts(facts: &PosPmsPropertyFacts) -> bool {
    valid_id(&facts.branch_id)
        && valid_id(&facts.business_date)
        && valid_id(&facts.state)
        && facts.version >= 1
}

fn property_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_ROOM_CHARGE_SOURCE_REQUIRED",
        "The hotel property facts need native PMS validation.",
    )
}

fn source_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_ROOM_CHARGE_SOURCE_REQUIRED",
        "The linked hotel charge needs native PMS validation.",
    )
}

fn hospitality_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_HOSPITALITY_PORT_REQUIRED",
        "The PMS hospitality port is not mounted.",
    )
}

fn validate_property_inputs(
    prepared: &CompanyId,
    supplied: &[PosPmsPropertyFactsInput],
) -> Result<(), BusinessError> {
    let mut seen: Vec<&str> = Vec::new();
    for entry in supplied {
        if entry.company_id != *prepared
            || !valid_id(&entry.property_id)
            || !valid_facts(&entry.facts)
            || seen.contains(&entry.property_id.as_str())
        {
            return Err(source_invalid());
        }
        seen.push(&entry.property_id);
    }
    Ok(())
}

fn validate_source_inputs(
    prepared: &CompanyId,
    supplied: &[PosPmsSourceFactsInput],
) -> Result<(), BusinessError> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for entry in supplied {
        if entry.company_id != *prepared
            || !valid_id(&entry.source_key)
            || !valid_id(&entry.branch_id)
            || entry
                .facts
                .as_ref()
                .is_some_and(|facts| !valid_id(&facts.property_id))
            || seen.contains(&(entry.source_key.as_str(), entry.branch_id.as_str()))
        {
            return Err(source_invalid());
        }
        seen.push((&entry.source_key, &entry.branch_id));
    }
    Ok(())
}

fn resolve_property_facts(
    prepared: &CompanyId,
    given: &CompanyId,
    property_id: &str,
    supplied: &[PosPmsPropertyFactsInput],
) -> Result<PosPmsPropertyFacts, BusinessError> {
    require_company(prepared, given)?;
    if !valid_id(property_id) {
        return Err(source_invalid());
    }
    validate_property_inputs(prepared, supplied)?;
    supplied
        .iter()
        .find(|entry| entry.property_id == property_id)
        .map(|entry| entry.facts.clone())
        .ok_or_else(property_missing)
}

fn resolve_source_facts(
    prepared: &CompanyId,
    given: &CompanyId,
    source_key: &str,
    branch_id: &str,
    supplied: &[PosPmsSourceFactsInput],
) -> Result<Option<PosPmsSourceFacts>, BusinessError> {
    require_company(prepared, given)?;
    if !valid_id(source_key) || !valid_id(branch_id) {
        return Err(source_invalid());
    }
    validate_source_inputs(prepared, supplied)?;
    match supplied
        .iter()
        .find(|entry| entry.source_key == source_key && entry.branch_id == branch_id)
    {
        Some(entry) => Ok(entry.facts.clone()),
        None => Err(source_missing()),
    }
}

fn resolve_room_charge_exists(
    prepared: &CompanyId,
    given: &CompanyId,
    sale_id: &str,
    supplied: &[PosPmsSourceFactsInput],
) -> Result<bool, BusinessError> {
    require_company(prepared, given)?;
    if !valid_id(sale_id) {
        return Err(source_invalid());
    }
    validate_source_inputs(prepared, supplied)?;
    let key = source_key(sale_id);
    let mut found: Option<bool> = None;
    for entry in supplied.iter().filter(|entry| entry.source_key == key) {
        let exists = entry.facts.is_some();
        if found.is_some_and(|value| value != exists) {
            return Err(source_invalid());
        }
        found = Some(exists);
    }
    found.ok_or_else(hospitality_missing)
}

pub struct PgPosHospitality<'c> {
    connection: &'c mut PgConnection,
    company: CompanyId,
    property_facts: Option<Vec<PosPmsPropertyFactsInput>>,
    source_facts: Option<Vec<PosPmsSourceFactsInput>>,
}

impl<'c> PgPosHospitality<'c> {
    pub fn new(connection: &'c mut PgConnection, company: CompanyId) -> Self {
        Self {
            connection,
            company,
            property_facts: None,
            source_facts: None,
        }
    }

    pub fn with_property_facts(
        connection: &'c mut PgConnection,
        company: CompanyId,
        property_facts: Vec<PosPmsPropertyFactsInput>,
    ) -> Self {
        Self {
            connection,
            company,
            property_facts: Some(property_facts),
            source_facts: Some(Vec::new()),
        }
    }

    pub fn with_supplied_facts(
        connection: &'c mut PgConnection,
        company: CompanyId,
        property_facts: Vec<PosPmsPropertyFactsInput>,
        source_facts: Vec<PosPmsSourceFactsInput>,
    ) -> Self {
        Self {
            connection,
            company,
            property_facts: Some(property_facts),
            source_facts: Some(source_facts),
        }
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
            if let Some(supplied) = &self.property_facts {
                if !valid_id(property_id) || !valid_id(branch_id) || !valid_id(date) {
                    return Err(source_invalid());
                }
                let facts = resolve_property_facts(&self.company, company, property_id, supplied)
                    .map_err(|error| {
                        if error.code == "POS_ROOM_CHARGE_SOURCE_REQUIRED" {
                            hospitality_missing()
                        } else {
                            error
                        }
                    })?;
                return Ok(
                    facts.branch_id == branch_id && facts.state == "open" && facts.business_date == date,
                );
            }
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
            if self.property_facts.is_some() {
                return resolve_room_charge_exists(
                    &self.company,
                    &self.company,
                    sale_id,
                    self.source_facts.as_deref().unwrap_or_default(),
                );
            }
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
            if let Some(supplied) = &self.property_facts {
                return Ok(Some(resolve_property_facts(
                    &self.company,
                    company,
                    property_id,
                    supplied,
                )?));
            }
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
            if self.property_facts.is_some() {
                return resolve_source_facts(
                    &self.company,
                    company,
                    source_key,
                    branch_id,
                    self.source_facts.as_deref().unwrap_or_default(),
                );
            }
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(source_key) || !valid_id(branch_id) {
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

    fn supplied(company: &str, property_id: &str) -> PosPmsPropertyFactsInput {
        PosPmsPropertyFactsInput {
            company_id: CompanyId::new(company).unwrap(),
            property_id: property_id.to_owned(),
            facts: PosPmsPropertyFacts {
                branch_id: "branch-1".to_owned(),
                business_date: "2026-12-21".to_owned(),
                version: 3,
                state: "open".to_owned(),
            },
        }
    }

    #[test]
    fn supplied_facts_resolve_exact_scope() {
        let prepared = CompanyId::new("company-1").unwrap();
        let given = CompanyId::new("company-1").unwrap();
        let entries = [supplied("company-1", "property-1")];
        let resolved = resolve_property_facts(&prepared, &given, "property-1", &entries).unwrap();
        assert_eq!(resolved, entries[0].facts.clone());
        let error = resolve_property_facts(&prepared, &given, "property-2", &entries).unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
    }

    #[test]
    fn supplied_facts_company_mismatch_is_denied() {
        let prepared = CompanyId::new("company-1").unwrap();
        let given = CompanyId::new("company-1").unwrap();
        let entries = [supplied("company-2", "property-1")];
        let error = resolve_property_facts(&prepared, &given, "property-1", &entries).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
        let other = CompanyId::new("company-2").unwrap();
        let error = resolve_property_facts(&prepared, &other, "property-1", &entries).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }

    #[test]
    fn supplied_facts_stale_or_duplicate_are_denied() {
        let prepared = CompanyId::new("company-1").unwrap();
        let given = CompanyId::new("company-1").unwrap();
        let mut stale = supplied("company-1", "property-1");
        stale.facts.version = 0;
        assert!(resolve_property_facts(&prepared, &given, "property-1", &[stale])
            .is_err());
        let mut blank = supplied("company-1", "property-1");
        blank.facts.state = String::new();
        assert!(resolve_property_facts(&prepared, &given, "property-1", &[blank]).is_err());
        let duplicate = [
            supplied("company-1", "property-1"),
            supplied("company-1", "property-1"),
        ];
        assert!(resolve_property_facts(&prepared, &given, "property-1", &duplicate).is_err());
    }

    #[test]
    fn supplied_facts_other_property_poison_is_denied() {
        let prepared = CompanyId::new("company-1").unwrap();
        let given = CompanyId::new("company-1").unwrap();
        let wrong_tenant = [
            supplied("company-1", "property-1"),
            supplied("company-2", "property-2"),
        ];
        let error =
            resolve_property_facts(&prepared, &given, "property-1", &wrong_tenant).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
        let mut stale_other = supplied("company-1", "property-2");
        stale_other.facts.version = 0;
        let stale = [supplied("company-1", "property-1"), stale_other];
        assert!(resolve_property_facts(&prepared, &given, "property-1", &stale).is_err());
    }

    #[test]
    fn supplied_facts_empty_supplied_is_fail_closed() {
        let company = CompanyId::new("company-1").unwrap();
        let property_error = resolve_property_facts(&company, &company, "property-1", &[]).unwrap_err();
        assert_eq!(property_error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
        let source_error =
            resolve_source_facts(&company, &company, "pos:sale-1:sale-1", "branch-1", &[])
                .unwrap_err();
        assert_eq!(source_error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
        let room_error = resolve_room_charge_exists(&company, &company, "sale-1", &[]).unwrap_err();
        assert_eq!(room_error.code, "POS_HOSPITALITY_PORT_REQUIRED");
    }

    fn source_supplied(company: &str, branch_id: &str, linked: bool) -> PosPmsSourceFactsInput {
        PosPmsSourceFactsInput {
            company_id: CompanyId::new(company).unwrap(),
            source_key: source_key("sale-1"),
            branch_id: branch_id.to_owned(),
            facts: linked.then(|| PosPmsSourceFacts {
                property_id: "property-1".to_owned(),
            }),
        }
    }

    #[test]
    fn supplied_facts_source_resolves_exact_scope() {
        let company = CompanyId::new("company-1").unwrap();
        let linked = [source_supplied("company-1", "branch-1", true)];
        let resolved =
            resolve_source_facts(&company, &company, "pos:sale-1:sale-1", "branch-1", &linked)
                .unwrap();
        assert_eq!(
            resolved,
            Some(PosPmsSourceFacts {
                property_id: "property-1".to_owned()
            })
        );
        let unlinked = [source_supplied("company-1", "branch-1", false)];
        assert_eq!(
            resolve_source_facts(&company, &company, "pos:sale-1:sale-1", "branch-1", &unlinked)
                .unwrap(),
            None
        );
        let error =
            resolve_source_facts(&company, &company, "pos:sale-1:sale-1", "branch-2", &linked)
                .unwrap_err();
        assert_eq!(error.code, "POS_ROOM_CHARGE_SOURCE_REQUIRED");
        let error = resolve_source_facts(&company, &company, "", "branch-1", &linked).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }

    #[test]
    fn supplied_facts_source_poison_is_denied() {
        let company = CompanyId::new("company-1").unwrap();
        let wrong_tenant = [
            source_supplied("company-1", "branch-1", true),
            source_supplied("company-2", "branch-2", true),
        ];
        let error = resolve_source_facts(
            &company,
            &company,
            "pos:sale-1:sale-1",
            "branch-1",
            &wrong_tenant,
        )
        .unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
        let duplicate = [
            source_supplied("company-1", "branch-1", true),
            source_supplied("company-1", "branch-1", true),
        ];
        assert!(resolve_source_facts(
            &company,
            &company,
            "pos:sale-1:sale-1",
            "branch-1",
            &duplicate,
        )
        .is_err());
        let mut blank = source_supplied("company-1", "branch-1", true);
        blank.facts = Some(PosPmsSourceFacts {
            property_id: String::new(),
        });
        assert!(resolve_source_facts(
            &company,
            &company,
            "pos:sale-1:sale-1",
            "branch-1",
            &[blank],
        )
        .is_err());
    }

    #[test]
    fn supplied_facts_room_charge_derivation() {
        let company = CompanyId::new("company-1").unwrap();
        let linked = [source_supplied("company-1", "branch-1", true)];
        assert_eq!(
            resolve_room_charge_exists(&company, &company, "sale-1", &linked).unwrap(),
            true
        );
        let unlinked = [source_supplied("company-1", "branch-1", false)];
        assert_eq!(
            resolve_room_charge_exists(&company, &company, "sale-1", &unlinked).unwrap(),
            false
        );
        let error = resolve_room_charge_exists(&company, &company, "sale-2", &linked).unwrap_err();
        assert_eq!(error.code, "POS_HOSPITALITY_PORT_REQUIRED");
        let conflicting = [
            source_supplied("company-1", "branch-1", true),
            source_supplied("company-1", "branch-2", false),
        ];
        let error =
            resolve_room_charge_exists(&company, &company, "sale-1", &conflicting).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }
}
