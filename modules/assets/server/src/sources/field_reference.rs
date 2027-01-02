//! Original minimal physical Asset reference for an existing Service source.
//! The caller's actual order/source scope and personal authority are separate.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, HoldingId, RecordId};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
#[derive(Clone, Eq, PartialEq)]
pub struct FieldServiceAssetFacts {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub asset_id: RecordId,
    pub branch_id: RecordId,
    pub department_id: Option<RecordId>,
    pub lifecycle_status: String,
    pub warranty_end: Option<String>,
    pub version: i64,
}
pub struct CurrentFieldServiceAssetReference {
    facts: FieldServiceAssetFacts,
    unit: Unit,
}
impl CurrentFieldServiceAssetReference {
    pub fn facts(&self) -> &FieldServiceAssetFacts {
        &self.facts
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || read(
                c,
                &self.facts.holding_id,
                &self.facts.company_id,
                &self.facts.asset_id,
            )
            .await?
            .as_ref()
                != Some(&self.facts)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn lock_field_service_asset_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(invalid());
    }
    sqlx::query("LOCK TABLE operational_assets IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}
pub async fn read_current_field_service_asset(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    id: &RecordId,
) -> Result<Option<CurrentFieldServiceAssetReference>, Error> {
    let unit = unit(c).await?;
    Ok(read(c, holding, company, id)
        .await?
        .map(|facts| CurrentFieldServiceAssetReference { facts, unit }))
}
const ASSET_REFERENCE_SQL: &str = "SELECT CASE WHEN char_length(branch_id)<=200 THEN branch_id END branch_id,CASE WHEN char_length(department_id)<=200 THEN department_id END department_id,char_length(department_id)::bigint department_chars,CASE WHEN char_length(lifecycle_status)<=32 THEN lifecycle_status END lifecycle_status,CASE WHEN char_length(warranty_end::text)<=200 THEN warranty_end::text END warranty_end,char_length(warranty_end::text)::bigint warranty_chars,version::bigint version FROM operational_assets WHERE id=$1 AND company_id=$2 FOR SHARE";
async fn read(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    id: &RecordId,
) -> Result<Option<FieldServiceAssetFacts>, Error> {
    // Existing source joins by Company/branch only. Department and lifecycle
    // are retained facts, not a newly added existing-parts eligibility filter.
    let row=sqlx::query(ASSET_REFERENCE_SQL)
        .bind(id.as_str()).bind(company.as_str()).fetch_optional(c).await?;
    let Some(row) = row else { return Ok(None) };
    for field in ["department_chars", "warranty_chars"] {
        if row
            .try_get::<Option<i64>, _>(field)?
            .is_some_and(|n| n > 200)
        {
            return Err(invalid());
        }
    }
    Ok(Some(FieldServiceAssetFacts {
        holding_id: holding.clone(),
        company_id: company.clone(),
        asset_id: id.clone(),
        branch_id: RecordId::new(
            row.try_get::<Option<String>, _>("branch_id")?
                .ok_or_else(invalid)?,
        )?,
        department_id: row
            .try_get::<Option<String>, _>("department_id")?
            .map(RecordId::new)
            .transpose()?,
        lifecycle_status: row
            .try_get::<Option<String>, _>("lifecycle_status")?
            .ok_or_else(invalid)?,
        warranty_end: row.try_get("warranty_end")?,
        version: row.try_get("version")?,
    }))
}
async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
    if !c.is_in_transaction() {
        return Err(invalid());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(invalid());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
fn invalid() -> Error {
    PersistenceError::new("ASSETS_FIELD_SERVICE_REFERENCE_INVALID").into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ASSETS_FIELD_SERVICE_REFERENCE_CHANGED",
        "The original Service physical Asset reference changed.",
    )
    .into()
}

/// The selected physical Asset ID is a public string, not a typed RecordId.
/// Other owner references retain their existing typed limits.
#[derive(Clone, Eq, PartialEq)]
pub struct FieldServicePhysicalAssetFacts {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub asset_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub lifecycle_status: String,
    pub warranty_end: Option<String>,
    pub version: i64,
}
pub struct CurrentFieldServicePhysicalAsset {
    facts: FieldServicePhysicalAssetFacts,
    unit: Unit,
}
impl CurrentFieldServicePhysicalAsset {
    pub fn facts(&self) -> &FieldServicePhysicalAssetFacts {
        &self.facts
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || read_physical(
                c,
                &self.facts.holding_id,
                &self.facts.company_id,
                &self.facts.asset_id,
            )
            .await?
            .as_ref()
                != Some(&self.facts)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn read_current_field_service_physical_asset(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    id: &str,
) -> Result<Option<CurrentFieldServicePhysicalAsset>, Error> {
    let unit = unit(c).await?;
    Ok(read_physical(c, holding, company, id)
        .await?
        .map(|facts| CurrentFieldServicePhysicalAsset { facts, unit }))
}
const PHYSICAL_ASSET_SQL: &str = "SELECT CASE WHEN char_length(branch_id)::bigint+coalesce(char_length(department_id),0)::bigint<=2097152 THEN branch_id END branch_id,CASE WHEN char_length(branch_id)::bigint+coalesce(char_length(department_id),0)::bigint<=2097152 THEN department_id END department_id,char_length(branch_id)::bigint+coalesce(char_length(department_id),0)::bigint scope_chars,CASE WHEN char_length(lifecycle_status)<=32 THEN lifecycle_status END lifecycle_status,CASE WHEN char_length(warranty_end::text)<=200 THEN warranty_end::text END warranty_end,char_length(warranty_end::text)::bigint warranty_chars,version::bigint version FROM operational_assets WHERE id=$1 AND company_id=$2 FOR SHARE";
async fn read_physical(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    id: &str,
) -> Result<Option<FieldServicePhysicalAssetFacts>, Error> {
    let row=sqlx::query(PHYSICAL_ASSET_SQL).bind(id).bind(company.as_str()).fetch_optional(c).await?;
    let Some(row) = row else { return Ok(None) };
    for (field, max) in [("scope_chars", 2097152), ("warranty_chars", 200)] {
        if row
            .try_get::<Option<i64>, _>(field)?
            .is_some_and(|n| n > max)
        {
            return Err(invalid());
        }
    }
    Ok(Some(FieldServicePhysicalAssetFacts {
        holding_id: holding.clone(),
        company_id: company.clone(),
        asset_id: id.into(),
        branch_id: row
            .try_get::<Option<String>, _>("branch_id")?
            .ok_or_else(invalid)?,
        department_id: row.try_get("department_id")?,
        lifecycle_status: row
            .try_get::<Option<String>, _>("lifecycle_status")?
            .ok_or_else(invalid)?,
        warranty_end: row.try_get("warranty_end")?,
        version: row.try_get("version")?,
    }))
}

/// Actual new-Agreement link predicate using physical row identities.
pub struct CurrentAgreementLinkAsset {
    company: CompanyId,
    id: String,
    branch: String,
    workspace_department: Option<String>,
    digest: String,
    unit: Unit,
}
impl CurrentAgreementLinkAsset {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || agreement_link_image(
                c,
                &self.company,
                &self.id,
                &self.branch,
                self.workspace_department.as_deref(),
            )
            .await?
            .as_ref()
                != Some(&self.digest)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn read_agreement_link_asset(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    branch: &str,
    workspace_department: Option<&str>,
) -> Result<Option<CurrentAgreementLinkAsset>, Error> {
    let unit = unit(c).await?;
    Ok(
        agreement_link_image(c, company, id, branch, workspace_department)
            .await?
            .map(|digest| CurrentAgreementLinkAsset {
                company: company.clone(),
                id: id.into(),
                branch: branch.into(),
                workspace_department: workspace_department.map(str::to_owned),
                digest,
                unit,
            }),
    )
}
async fn agreement_link_image(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    branch: &str,
    workspace_department: Option<&str>,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT encode(sha256(convert_to(to_jsonb(a)::text,'UTF8')),'hex') FROM operational_assets a WHERE a.id=$1 AND a.company_id=$2 AND a.branch_id=$3 AND a.lifecycle_status NOT IN ('retired','retirement_pending') AND ($4::text IS NULL OR a.department_id=$4) FOR SHARE OF a").bind(id).bind(company.as_str()).bind(branch).bind(workspace_department).fetch_optional(c).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_reference_sql_counts_text_in_scalars() {
        for fragment in [
            "char_length(branch_id)<=200",
            "char_length(department_id)<=200",
            "char_length(department_id)::bigint department_chars",
            "char_length(lifecycle_status)<=32",
            "char_length(warranty_end::text)<=200",
            "char_length(warranty_end::text)::bigint warranty_chars",
        ] {
            assert!(ASSET_REFERENCE_SQL.contains(fragment), "{fragment}");
        }
        assert!(!ASSET_REFERENCE_SQL.contains("octet_length"));
        assert!(!ASSET_REFERENCE_SQL.contains("_bytes"));
    }

    #[test]
    fn physical_asset_sql_counts_scope_text_in_scalars() {
        for fragment in [
            "char_length(branch_id)::bigint+coalesce(char_length(department_id),0)::bigint<=2097152",
            "char_length(branch_id)::bigint+coalesce(char_length(department_id),0)::bigint scope_chars",
            "char_length(lifecycle_status)<=32",
            "char_length(warranty_end::text)<=200",
            "char_length(warranty_end::text)::bigint warranty_chars",
        ] {
            assert!(PHYSICAL_ASSET_SQL.contains(fragment), "{fragment}");
        }
        assert!(!PHYSICAL_ASSET_SQL.contains("octet_length"));
        assert!(!PHYSICAL_ASSET_SQL.contains("_bytes"));
    }
}
