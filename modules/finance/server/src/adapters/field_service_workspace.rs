//! Scoped Service customer display and picker; this supplies no Finance grant.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
const MAX_IDS: usize = 10000;
const MAX_ID_BYTES: usize = 2097152;
const WORKSPACE_CUSTOMERS_SQL: &str = "WITH source AS MATERIALIZED (SELECT p.*, p.id=ANY($2::text[]) AS display, ($3 AND p.kind='customer' AND p.status='active') AS picker FROM finance_parties p WHERE p.company_id=$1 AND (p.id=ANY($2::text[]) OR ($3 AND p.kind='customer' AND p.status='active'))), measured AS (SELECT *,sum(octet_length(to_jsonb(source)::text)) OVER () bytes,count(*) OVER () count,row_number() OVER () ordinal FROM source) SELECT CASE WHEN bytes<=2097152 AND count<=10000 THEN id END id,CASE WHEN bytes<=2097152 AND count<=10000 THEN name END name,CASE WHEN bytes<=2097152 AND count<=10000 THEN kind END kind,CASE WHEN bytes<=2097152 AND count<=10000 THEN currency END currency,display,picker,encode(sha256(convert_to((to_jsonb(measured)-'bytes'-'count'-'ordinal')::text,'UTF8')),'hex') digest FROM measured WHERE (bytes<=2097152 AND count<=10000) OR ordinal=1 ORDER BY name,id";
const SETTLEMENT_CUSTOMERS_SQL: &str = "WITH source AS MATERIALIZED(SELECT * FROM finance_parties WHERE company_id=$1 AND id=ANY($2::text[])),snapshot AS(SELECT coalesce(jsonb_agg(jsonb_build_object('id',s.id,'kind',s.kind,'status',s.status,'currency',s.currency) ORDER BY s.id),'[]'::jsonb) value,encode(sha256(convert_to(coalesce(string_agg(encode(sha256(convert_to(to_jsonb(s)::text,'UTF8')),'hex'),'' ORDER BY s.id),''),'UTF8')),'hex') digest FROM source s)SELECT CASE WHEN octet_length(value::text)<=2097152 THEN value::text END payload,digest FROM snapshot";
const LOCK_CUSTOMERS_SQL: &str = "LOCK TABLE finance_parties IN SHARE MODE";
const HELD_CUSTOMERS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND relation='finance_parties'::regclass AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock'))";
const UNIT_SQL: &str = "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceCustomerDisplay {
    pub id: String,
    pub name: String,
    pub kind: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceCustomerReference {
    pub id: String,
    pub name: String,
    pub currency: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceWorkspaceCustomers {
    pub display: Vec<ServiceCustomerDisplay>,
    pub picker: Vec<ServiceCustomerReference>,
}
#[derive(Clone, PartialEq, Eq)]
struct Image {
    data: ServiceWorkspaceCustomers,
    digests: Vec<String>,
}
pub struct CurrentServiceWorkspaceCustomers {
    company: CompanyId,
    include_picker: bool,
    ids: Vec<String>,
    unit: Unit,
    image: Image,
}
impl CurrentServiceWorkspaceCustomers {
    pub fn data(&self) -> &ServiceWorkspaceCustomers {
        &self.image.data
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || capture(c, &self.company, self.include_picker, &self.ids).await? != self.image
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn lock_service_workspace_customers(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(LOCK_CUSTOMERS_SQL).execute(c).await?;
    Ok(())
}
pub async fn read_service_workspace_customers(
    c: &mut PgConnection,
    company: &CompanyId,
    include_picker: bool,
    ids: &[String],
) -> Result<CurrentServiceWorkspaceCustomers, Error> {
    let unit = unit(c).await?;
    let image = capture(c, company, include_picker, ids).await?;
    Ok(CurrentServiceWorkspaceCustomers {
        company: company.clone(),
        include_picker,
        ids: ids.to_vec(),
        unit,
        image,
    })
}
fn ids_within_bound(ids: &[String]) -> bool {
    ids.len() <= MAX_IDS
        && matches!(
            ids.iter()
                .try_fold(0usize, |n, id| n.checked_add(id.len())),
            Some(n) if n <= MAX_ID_BYTES
        )
}
async fn capture(
    c: &mut PgConnection,
    company: &CompanyId,
    include_picker: bool,
    ids: &[String],
) -> Result<Image, Error> {
    if !ids_within_bound(ids) {
        return Err(limited());
    }
    // Measure before transferring any physical identifiers or row values.
    let rows = sqlx::query(WORKSPACE_CUSTOMERS_SQL)
        .bind(company.as_str())
        .bind(ids)
        .bind(include_picker)
        .fetch_all(c)
        .await?;
    let mut display = Vec::new();
    let mut picker = Vec::new();
    let mut digests = Vec::new();
    for r in rows {
        let id: String = r.try_get::<Option<String>, _>("id")?.ok_or_else(limited)?;
        let name: String = r
            .try_get::<Option<String>, _>("name")?
            .ok_or_else(limited)?;
        let currency: String = r
            .try_get::<Option<String>, _>("currency")?
            .ok_or_else(limited)?;
        if r.try_get("display")? {
            display.push(ServiceCustomerDisplay {
                id: id.clone(),
                name: name.clone(),
                kind: r
                    .try_get::<Option<String>, _>("kind")?
                    .ok_or_else(limited)?,
            });
        }
        if r.try_get("picker")? {
            picker.push(ServiceCustomerReference { id, name, currency });
        }
        digests.push(r.try_get("digest")?);
    }
    Ok(Image {
        data: ServiceWorkspaceCustomers { display, picker },
        digests,
    })
}
fn require_serializable(isolation: Option<&str>) -> Result<(), Error> {
    match isolation {
        Some("serializable") => Ok(()),
        _ => Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into()),
    }
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    // Outside a transaction the caller never queries the isolation level,
    // so None refuses exactly like a non-serializable value.
    let isolation = if c.is_in_transaction() {
        Some(
            sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *c)
                .await?,
        )
    } else {
        None
    };
    require_serializable(isolation.as_deref())?;
    // A savepoint rollback can release the utility fence without changing the
    // transaction identity or snapshot. Both workspace and settlement sources
    // must retain the Finance-owned table lock until their enclosing unit ends.
    require_service_workspace_customers_held(&mut *c).await?;
    Ok(sqlx::query_as(UNIT_SQL).fetch_one(c).await?)
}
fn require_held_flag(held: bool) -> Result<(), Error> {
    if !held {
        return Err(PersistenceError::new("FIELD_SERVICE_CUSTOMERS_LOCK_REQUIRED").into());
    }
    Ok(())
}
/// Require the already acquired Finance customer fence on this connection;
/// this does not acquire a lock or prove actor authority or snapshot timing.
pub async fn require_service_workspace_customers_held(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_TRANSACTION_REQUIRED").into());
    }
    let held: bool = sqlx::query_scalar(HELD_CUSTOMERS_SQL).fetch_one(c).await?;
    require_held_flag(held)
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_SERVICE_CUSTOMERS_CHANGED",
        "The Service customer source changed.",
    )
    .into()
}
fn limited() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_SERVICE_CUSTOMERS_LIMIT",
        "The Service customer workspace exceeds its bounded read.",
    )
    .into()
}

/// Raw retained Company identities for Service package settlement. Inactive
/// references remain visible here: a picker must not redefine a historical
/// settlement duty. The outer consumer supplies Commercial/IAM authority.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct ServiceSettlementCustomer {
    pub id: String,
    pub kind: String,
    pub status: String,
    pub currency: String,
}
pub struct CurrentServiceSettlementCustomers {
    company: CompanyId,
    ids: Vec<String>,
    unit: Unit,
    data: Vec<ServiceSettlementCustomer>,
    digest: String,
}
impl CurrentServiceSettlementCustomers {
    pub fn data(&self) -> &[ServiceSettlementCustomer] {
        &self.data
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit {
            return Err(changed());
        }
        let (data, digest) =
            capture_service_settlement_customers(c, &self.company, &self.ids).await?;
        if data != self.data || digest != self.digest {
            return Err(changed());
        }
        Ok(())
    }
}
fn settlement_data(payload: Option<String>) -> Result<Vec<ServiceSettlementCustomer>, Error> {
    let payload = payload.ok_or_else(limited)?;
    Ok(serde_json::from_str(&payload).map_err(|_| limited())?)
}
async fn capture_service_settlement_customers(
    c: &mut PgConnection,
    company: &CompanyId,
    ids: &[String],
) -> Result<(Vec<ServiceSettlementCustomer>, String), Error> {
    let row = sqlx::query(SETTLEMENT_CUSTOMERS_SQL)
        .bind(company.as_str())
        .bind(ids)
        .fetch_one(c)
        .await?;
    let data = settlement_data(row.try_get("payload")?)?;
    Ok((data, row.try_get("digest")?))
}
pub async fn read_service_settlement_customers(
    c: &mut PgConnection,
    company: &CompanyId,
    ids: &[String],
) -> Result<CurrentServiceSettlementCustomers, Error> {
    let unit = unit(c).await?;
    let (data, digest) = capture_service_settlement_customers(c, company, ids).await?;
    Ok(CurrentServiceSettlementCustomers {
        company: company.clone(),
        ids: ids.to_vec(),
        unit,
        data,
        digest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn persistence_code(error: &Error) -> &'static str {
        match error {
            PgTransactionError::Persistence(error) => error.code,
            other => panic!("expected a persistence refusal, got {other:?}"),
        }
    }
    fn business_error(error: &Error) -> (FailureKind, &'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code, error.message),
            other => panic!("expected a business refusal, got {other:?}"),
        }
    }
    fn changed_error() -> (FailureKind, &'static str, &'static str) {
        (
            FailureKind::Conflict,
            "FIELD_SERVICE_CUSTOMERS_CHANGED",
            "The Service customer source changed.",
        )
    }
    fn limited_error() -> (FailureKind, &'static str, &'static str) {
        (
            FailureKind::Unavailable,
            "FIELD_SERVICE_CUSTOMERS_LIMIT",
            "The Service customer workspace exceeds its bounded read.",
        )
    }
    fn settlement_customer() -> ServiceSettlementCustomer {
        ServiceSettlementCustomer {
            id: "customer-1".into(),
            kind: "customer".into(),
            status: "active".into(),
            currency: "THB".into(),
        }
    }
    fn workspace_image() -> Image {
        Image {
            data: ServiceWorkspaceCustomers {
                display: vec![ServiceCustomerDisplay {
                    id: "customer-1".into(),
                    name: "Acme".into(),
                    kind: "customer".into(),
                }],
                picker: vec![ServiceCustomerReference {
                    id: "customer-1".into(),
                    name: "Acme".into(),
                    currency: "THB".into(),
                }],
            },
            digests: vec!["digest-1".into()],
        }
    }

    #[test]
    fn changed_and_limited_errors_are_exact() {
        assert_eq!(business_error(&changed()), changed_error());
        assert_eq!(business_error(&limited()), limited_error());
    }

    #[test]
    fn serializable_gate_requires_an_in_transaction_serializable_unit() {
        // Outside a transaction the caller never queries the isolation
        // level, so None refuses exactly like a non-serializable value.
        assert_eq!(
            persistence_code(&require_serializable(None).unwrap_err()),
            "FINANCE_SERIALIZABLE_REQUIRED"
        );
        for isolation in ["read committed", "repeatable read", "SERIALIZABLE", ""] {
            assert_eq!(
                persistence_code(&require_serializable(Some(isolation)).unwrap_err()),
                "FINANCE_SERIALIZABLE_REQUIRED",
                "{isolation:?}"
            );
        }
        assert!(require_serializable(Some("serializable")).is_ok());
        match require_serializable(None).unwrap_err() {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.sql_state(), None);
                assert!(!error.retryable());
            }
            other => panic!("expected a persistence refusal, got {other:?}"),
        }
    }

    #[test]
    fn held_flag_gates_on_the_granted_fence() {
        assert!(require_held_flag(true).is_ok());
        assert_eq!(
            persistence_code(&require_held_flag(false).unwrap_err()),
            "FIELD_SERVICE_CUSTOMERS_LOCK_REQUIRED"
        );
        match require_held_flag(false).unwrap_err() {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.sql_state(), None);
                assert!(!error.retryable());
            }
            other => panic!("expected a persistence refusal, got {other:?}"),
        }
    }

    #[test]
    fn ids_bound_pins_count_and_total_bytes() {
        assert!(ids_within_bound(&[]));
        assert!(ids_within_bound(&vec!["x".to_owned(); MAX_IDS]));
        assert!(!ids_within_bound(&vec!["x".to_owned(); MAX_IDS + 1]));
        assert!(ids_within_bound(&["x".repeat(MAX_ID_BYTES)]));
        assert!(!ids_within_bound(&["x".repeat(MAX_ID_BYTES + 1)]));
        assert!(ids_within_bound(&[
            "x".repeat(MAX_ID_BYTES - 1),
            "y".to_owned(),
        ]));
        assert!(!ids_within_bound(&[
            "x".repeat(MAX_ID_BYTES - 1),
            "yy".to_owned(),
        ]));
        assert!(ids_within_bound(&vec![String::new(); MAX_IDS]));
    }

    #[test]
    fn settlement_data_maps_missing_or_malformed_payload_to_limited() {
        assert_eq!(
            business_error(&settlement_data(None).unwrap_err()),
            limited_error()
        );
        for payload in ["not json", "{}", "[{\"id\":\"c1\"}]"] {
            assert_eq!(
                business_error(&settlement_data(Some(payload.into())).unwrap_err()),
                limited_error(),
                "{payload:?}"
            );
        }
        assert!(settlement_data(Some("[]".into())).unwrap().is_empty());
        assert_eq!(
            settlement_data(Some(
                "[{\"id\":\"customer-1\",\"kind\":\"customer\",\"status\":\"active\",\"currency\":\"THB\"}]"
                    .into()
            ))
            .unwrap(),
            vec![settlement_customer()]
        );
    }

    #[test]
    fn settlement_customer_equality_covers_every_payload_field() {
        let base = settlement_customer();
        assert!(base == base.clone());
        let mut other = base.clone();
        other.id = "customer-2".into();
        assert!(base != other);
        let mut other = base.clone();
        other.kind = "supplier".into();
        assert!(base != other);
        let mut other = base.clone();
        other.status = "blocked".into();
        assert!(base != other);
        let mut other = base.clone();
        other.currency = "USD".into();
        assert!(base != other);
    }

    #[test]
    fn workspace_image_equality_covers_data_and_per_row_digests() {
        let base = workspace_image();
        assert!(base == base.clone());
        let mut other = base.clone();
        other.digests = vec!["digest-2".into()];
        assert!(base != other);
        let mut other = base.clone();
        other.digests.clear();
        assert!(base != other);
        let mut other = base.clone();
        other.data.display[0].name = "Other".into();
        assert!(base != other);
        let mut other = base.clone();
        other.data.display[0].kind = "supplier".into();
        assert!(base != other);
        let mut other = base.clone();
        other.data.picker[0].currency = "USD".into();
        assert!(base != other);
        let mut other = base.clone();
        other.data.picker.clear();
        assert!(base != other);
    }

    #[test]
    fn lock_and_unit_sql_are_exact() {
        assert_eq!(
            LOCK_CUSTOMERS_SQL,
            "LOCK TABLE finance_parties IN SHARE MODE"
        );
        assert_eq!(
            UNIT_SQL,
            "SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text"
        );
        assert_eq!(
            HELD_CUSTOMERS_SQL,
            "SELECT EXISTS(SELECT 1 FROM pg_locks WHERE pid=pg_backend_pid() AND locktype='relation' AND relation='finance_parties'::regclass AND granted AND mode IN ('ShareLock','ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock'))"
        );
    }

    #[test]
    fn workspace_sql_pins_display_picker_and_bounded_measure() {
        // Display follows the bound ids unconditionally; the picker adds
        // only active customers and only when the caller asks for it.
        assert!(WORKSPACE_CUSTOMERS_SQL.contains("p.id=ANY($2::text[]) AS display"));
        assert!(
            WORKSPACE_CUSTOMERS_SQL
                .contains("($3 AND p.kind='customer' AND p.status='active') AS picker")
        );
        assert!(WORKSPACE_CUSTOMERS_SQL.contains("FROM finance_parties p WHERE p.company_id=$1"));
        assert!(WORKSPACE_CUSTOMERS_SQL.contains("bytes<=2097152 AND count<=10000"));
        assert!(WORKSPACE_CUSTOMERS_SQL.contains("OR ordinal=1 ORDER BY name,id"));
        assert!(WORKSPACE_CUSTOMERS_SQL.contains("(to_jsonb(measured)-'bytes'-'count'-'ordinal')"));
    }

    #[test]
    fn settlement_sql_pins_raw_projection_and_full_row_digest() {
        // Settlement retains every bound party, inactive ones included;
        // the caller, not this read, decides kind and currency validity.
        assert!(
            SETTLEMENT_CUSTOMERS_SQL.contains(
                "SELECT * FROM finance_parties WHERE company_id=$1 AND id=ANY($2::text[])"
            )
        );
        assert!(SETTLEMENT_CUSTOMERS_SQL.contains(
            "jsonb_build_object('id',s.id,'kind',s.kind,'status',s.status,'currency',s.currency) ORDER BY s.id"
        ));
        assert!(
            SETTLEMENT_CUSTOMERS_SQL
                .contains("octet_length(value::text)<=2097152 THEN value::text END payload")
        );
        assert!(SETTLEMENT_CUSTOMERS_SQL.contains(
            "string_agg(encode(sha256(convert_to(to_jsonb(s)::text,'UTF8')),'hex'),'' ORDER BY s.id)"
        ));
    }
}
