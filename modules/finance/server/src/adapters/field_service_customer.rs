//! Exact original Service customer reference, not Finance management access.
//! Current source identity does not invent an active-status/new-work gate.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, RecordId};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
#[derive(Clone, Eq, PartialEq)]
pub struct FieldServiceCustomerFacts {
    pub company_id: CompanyId,
    pub id: RecordId,
    pub kind: String,
    pub status: String,
    pub currency: String,
}
pub struct CurrentFieldServiceCustomer {
    facts: FieldServiceCustomerFacts,
    unit: Unit,
}
impl CurrentFieldServiceCustomer {
    pub fn facts(&self) -> &FieldServiceCustomerFacts {
        &self.facts
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || read(c, &self.facts.company_id, &self.facts.id)
                .await?
                .as_ref()
                != Some(&self.facts)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn lock_field_service_customer_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(invalid());
    }
    sqlx::query("LOCK TABLE finance_parties IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// Fence the full Finance party image before the private attachment snapshot.
pub async fn lock_field_service_customer_attachment_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(invalid());
    }
    sqlx::query("LOCK TABLE finance_parties IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(c)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

/// The legacy attachment witness includes the complete party row. Hold the
/// attachment-specific lease across both reads and compare without exposing it.
#[derive(Eq, PartialEq)]
pub struct FieldServiceCustomerAttachmentSource(String);

pub async fn read_field_service_customer_attachment_source(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &RecordId,
) -> Result<Option<FieldServiceCustomerAttachmentSource>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT to_jsonb(source)::text FROM finance_parties source WHERE source.id=$1 AND source.company_id=$2",
    )
    .bind(id.as_str())
    .bind(company.as_str())
    .fetch_optional(c)
    .await
    .map(|row| row.map(FieldServiceCustomerAttachmentSource))
}
pub async fn read_current_field_service_customer(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &RecordId,
) -> Result<Option<CurrentFieldServiceCustomer>, Error> {
    let unit = unit(c).await?;
    Ok(read(c, company, id)
        .await?
        .map(|facts| CurrentFieldServiceCustomer { facts, unit }))
}
async fn read(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &RecordId,
) -> Result<Option<FieldServiceCustomerFacts>, Error> {
    let row=sqlx::query("SELECT CASE WHEN octet_length(kind)<=32 THEN kind END kind,CASE WHEN octet_length(status)<=32 THEN status END status,CASE WHEN octet_length(currency)<=16 THEN currency END currency FROM finance_parties WHERE id=$1 AND company_id=$2 AND kind='customer' FOR SHARE")
        .bind(id.as_str()).bind(company.as_str()).fetch_optional(c).await?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(FieldServiceCustomerFacts {
        company_id: company.clone(),
        id: id.clone(),
        kind: row
            .try_get::<Option<String>, _>("kind")?
            .ok_or_else(invalid)?,
        status: row
            .try_get::<Option<String>, _>("status")?
            .ok_or_else(invalid)?,
        currency: row
            .try_get::<Option<String>, _>("currency")?
            .ok_or_else(invalid)?,
    }))
}
pub(super) async fn unit(c: &mut PgConnection) -> Result<Unit, Error> {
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
    PersistenceError::new("FINANCE_FIELD_SERVICE_CUSTOMER_INVALID").into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FINANCE_FIELD_SERVICE_CUSTOMER_CHANGED",
        "The original Service customer reference changed.",
    )
    .into()
}

/// Raw physical Customer identity for the existing Agreement-create schema.
/// The exact source row remains on the caller's serializable transaction.
pub struct CurrentAgreementCustomer {
    company: CompanyId,
    id: String,
    currency: String,
    digest: String,
    unit: Unit,
}
impl CurrentAgreementCustomer {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || agreement_customer_image(c, &self.company, &self.id, &self.currency)
                .await?
                .as_ref()
                != Some(&self.digest)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn read_agreement_customer(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    currency: &str,
) -> Result<Option<CurrentAgreementCustomer>, Error> {
    let unit = unit(c).await?;
    Ok(agreement_customer_image(c, company, id, currency)
        .await?
        .map(|digest| CurrentAgreementCustomer {
            company: company.clone(),
            id: id.into(),
            currency: currency.into(),
            digest,
            unit,
        }))
}
async fn agreement_customer_image(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    currency: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT encode(sha256(convert_to(to_jsonb(p)::text,'UTF8')),'hex') FROM finance_parties p WHERE p.id=$1 AND p.company_id=$2 AND p.kind='customer' AND p.status='active' AND p.currency=$3 FOR SHARE OF p").bind(id).bind(company.as_str()).bind(currency).fetch_optional(c).await?)
}

/// Existing Service Customer reference under its physical foreign identity;
/// current status and currency are facts, not new-work gates.
pub struct CurrentFieldServicePhysicalCustomer {
    company: CompanyId,
    id: String,
    image: String,
    unit: Unit,
}
impl CurrentFieldServicePhysicalCustomer {
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || physical_customer_image(c, &self.company, &self.id)
                .await?
                .as_ref()
                != Some(&self.image)
        {
            return Err(changed());
        }
        Ok(())
    }
}
pub async fn read_current_field_service_physical_customer(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<Option<CurrentFieldServicePhysicalCustomer>, Error> {
    let unit = unit(c).await?;
    Ok(physical_customer_image(c, company, id).await?.map(|image| {
        CurrentFieldServicePhysicalCustomer {
            company: company.clone(),
            id: id.into(),
            image,
            unit,
        }
    }))
}
async fn physical_customer_image(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<Option<String>, Error> {
    Ok(sqlx::query_scalar("SELECT encode(sha256(convert_to(jsonb_build_array(p.id,p.company_id,p.kind,p.status,p.currency)::text,'UTF8')),'hex') FROM finance_parties p WHERE p.id=$1 AND p.company_id=$2 AND p.kind='customer' FOR SHARE OF p").bind(id).bind(company.as_str()).fetch_optional(c).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Retained TS `fieldServiceCustomerSourceRows` is exactly
    // `SELECT id,company_id,kind,status,currency FROM finance_parties`;
    // `require_current` re-reads those five facts and compares the whole
    // struct, so equality must discriminate every field and nothing else.
    fn facts() -> FieldServiceCustomerFacts {
        FieldServiceCustomerFacts {
            company_id: CompanyId::new("company-1").expect("company id"),
            id: RecordId::new("customer-1").expect("record id"),
            kind: "customer".into(),
            status: "active".into(),
            currency: "THB".into(),
        }
    }

    #[test]
    fn field_service_customer_facts_equality_covers_every_retained_column() {
        let base = facts();
        assert!(base == base.clone());
        let mut other = base.clone();
        other.company_id = CompanyId::new("company-2").expect("company id");
        assert!(base != other);
        let mut other = base.clone();
        other.id = RecordId::new("customer-2").expect("record id");
        assert!(base != other);
        let mut other = base.clone();
        other.kind = "supplier".into();
        assert!(base != other);
        let mut other = base.clone();
        other.status = "inactive".into();
        assert!(base != other);
        let mut other = base.clone();
        other.currency = "USD".into();
        assert!(base != other);
    }

    // `invalid()` is the fence/oversize gate (no transaction, non-serializable
    // unit, or kind/status/currency over the octet caps in `read`): a plain
    // persistence envelope with no SQL state, hence never retryable.
    #[test]
    fn field_service_customer_invalid_error_is_exact() {
        match invalid() {
            Error::Persistence(error) => {
                assert_eq!(error.code, "FINANCE_FIELD_SERVICE_CUSTOMER_INVALID");
                assert_eq!(error.sql_state(), None);
                assert!(!error.retryable());
                assert_eq!(error.to_string(), "FINANCE_FIELD_SERVICE_CUSTOMER_INVALID");
            }
            Error::Business(_) => panic!("invalid must be a persistence error"),
        }
    }

    // `changed()` is the `require_current` mismatch outcome for all three
    // current-customer witnesses (plain, agreement, physical).
    #[test]
    fn field_service_customer_changed_error_is_exact() {
        match changed() {
            Error::Business(error) => {
                assert_eq!(error.kind, FailureKind::Conflict);
                assert_eq!(error.code, "FINANCE_FIELD_SERVICE_CUSTOMER_CHANGED");
                assert_eq!(
                    error.message,
                    "The original Service customer reference changed."
                );
            }
            Error::Persistence(_) => panic!("changed must be a business error"),
        }
    }

    // Retained TS attachment image (`imageByTailSql('source',
    // 'finance_parties', 'source.id=? AND source.company_id=?')`) has no
    // kind/status filter; the Rust witness is the complete row text and
    // composition compares it by exact string equality.
    #[test]
    fn field_service_customer_attachment_source_equality_is_exact_image() {
        let image = FieldServiceCustomerAttachmentSource("{\"id\":\"c1\"}".into());
        assert!(image == FieldServiceCustomerAttachmentSource("{\"id\":\"c1\"}".into()));
        assert!(image != FieldServiceCustomerAttachmentSource("{\"id\":\"c2\"}".into()));
        assert!(image != FieldServiceCustomerAttachmentSource(String::new()));
    }
}
