//! Read-only owner source facts, fenced to the caller's serializable unit.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::record_source_contract::SourceRecord;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, RecordId, UserId,
};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "SOURCE_RECORD_CHANGED",
        "The owning source changed.",
    )
    .into()
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("RECORD_SOURCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
async fn capture(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<Option<(SourceRecord, String)>, Error> {
    let row = sqlx::query(SQL)
        .bind(id)
        .bind(company.as_str())
        .fetch_optional(c)
        .await?;
    let Some(row) = row else { return Ok(None) };
    let raw: Option<String> = row.try_get("payload")?;
    let source = serde_json::from_str(&raw.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "RECORD_SOURCE_LIMIT",
            "The source exceeds its bounded read.",
        )
    })?)
    .map_err(|_| changed())?;
    Ok(Some((source, row.try_get("digest")?)))
}
pub struct CurrentRecordSource {
    company: CompanyId,
    id: String,
    unit: Unit,
    image: (SourceRecord, String),
}
impl CurrentRecordSource {
    pub fn data(&self) -> &SourceRecord {
        &self.image.0
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || capture(c, &self.company, &self.id).await?.as_ref() != Some(&self.image)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn read_record_source(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<Option<CurrentRecordSource>, Error> {
    let unit = unit(c).await?;
    Ok(capture(c, company, id)
        .await?
        .map(|image| CurrentRecordSource {
            company: company.clone(),
            id: id.into(),
            unit,
            image,
        }))
}
pub async fn lock_record_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("RECORD_SOURCE_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE pos_sales IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// Selected Records authority for a POS sale, whose department is always NULL.
pub struct PosSaleReadScope<'a> {
    pub company_id: &'a CompanyId,
    pub branch_id: Option<&'a RecordId>,
    pub department_id: Option<&'a RecordId>,
    pub assignment_id: &'a AssignmentId,
    pub user_id: &'a UserId,
    pub role: &'a str,
}

/// Check the exact current selected assignment alongside the sale on the
/// caller's prepared transaction. The caller owns package admission and the
/// mapping from an invisible origin to the enclosing record's public response.
pub async fn pos_sale_visible_for_assignment(
    connection: &mut PgConnection,
    sale_id: &RecordId,
    scope: PosSaleReadScope<'_>,
) -> Result<bool, Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("RECORD_SOURCE_TRANSACTION_REQUIRED").into());
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT 1 FROM pos_sales s
            WHERE s.id=$1 AND s.company_id=$2
              AND ($3::text IS NULL OR s.branch_id=$3)
              AND $4::text IS NULL
              AND EXISTS(
                SELECT 1 FROM assignments g
                WHERE g.id=$5 AND g.user_id=$6 AND g.role=$7 AND g.company_id=s.company_id
                  AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
                  AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
                  AND iam_role_allows(g.role,g.company_id,'pos.read')
                  AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id)
              )
        )",
    )
    .bind(sale_id.as_str())
    .bind(scope.company_id.as_str())
    .bind(scope.branch_id.map(RecordId::as_str))
    .bind(scope.department_id.map(RecordId::as_str))
    .bind(scope.assignment_id.as_str())
    .bind(scope.user_id.as_str())
    .bind(scope.role)
    .fetch_one(connection)
    .await?)
}

const SQL: &str = "WITH s AS MATERIALIZED(SELECT * FROM pos_sales WHERE id=$1 AND company_id=$2 FOR SHARE),payload AS(SELECT jsonb_build_object('kind','pos_sale','id',s.id,'company_id',s.company_id,'branch_id',s.branch_id,'department_id',NULL::text,'version',s.version,'title',s.number,'status',s.state)::text value,to_jsonb(s)::text image FROM s) SELECT CASE WHEN octet_length(value)<=2097152 AND octet_length(image)<=2097152 THEN value END payload,encode(sha256(convert_to(image,'UTF8')),'hex') digest FROM payload";
