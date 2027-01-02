//! Finance-owned status and narrow original Service invoice-link facts.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde::Deserialize;
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
type Unit = (String, i32, String, String);
/// Mirrors the `2097152` octet bound in the SQL images below.
const DETAIL_LIMIT_BYTES: usize = 2_097_152;
fn invoice_id_for_key(key: &str) -> String {
    format!("field-invoice-{key}")
}
fn billing_id_for_key(key: &str) -> String {
    format!("field-billing-{key}")
}
fn decode_journals(raw: Option<String>) -> Result<Vec<ServiceJournalStatus>, Error> {
    let raw = raw.ok_or_else(unavailable)?;
    if raw.chars().count() > DETAIL_LIMIT_BYTES {
        return Err(unavailable());
    }
    serde_json::from_str(&raw).map_err(|_| unavailable())
}
fn bounded_id(id: Option<String>) -> Result<String, Error> {
    let id = id.ok_or_else(unavailable)?;
    if id.chars().count() > DETAIL_LIMIT_BYTES {
        return Err(unavailable());
    }
    Ok(id)
}
fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_SERVICE_DETAIL_LIMIT",
        "The Service detail exceeds this bounded read or its source changed.",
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
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
pub async fn lock_service_detail_finance(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_TRANSACTION_REQUIRED").into());
    }
    sqlx::query(
        "LOCK TABLE finance_journals,money_transaction_snapshots,finance_invoices IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}
#[derive(Clone, PartialEq, Deserialize)]
pub struct ServiceJournalStatus {
    pub id: String,
    pub status: String,
}
pub struct CurrentServiceDetailJournals {
    company: CompanyId,
    ids: Vec<String>,
    unit: Unit,
    data: Vec<ServiceJournalStatus>,
    digest: String,
}
async fn journal_image(
    c: &mut PgConnection,
    company: &CompanyId,
    ids: &[String],
) -> Result<(Vec<ServiceJournalStatus>, String), Error> {
    let row=sqlx::query("WITH selected AS MATERIALIZED (SELECT j.* FROM finance_journals j WHERE j.company_id=$1 AND j.id=ANY($2::text[])), payload AS(SELECT coalesce(jsonb_agg(jsonb_build_object('id',id,'status',status) ORDER BY id),'[]'::jsonb) value,coalesce(jsonb_agg(to_jsonb(selected) ORDER BY id),'[]'::jsonb) full_rows FROM selected), measured AS (SELECT value::text payload,encode(sha256(convert_to(full_rows::text,'UTF8')),'hex') digest FROM payload) SELECT CASE WHEN octet_length(payload)<=2097152 THEN payload END payload,digest FROM measured").bind(company.as_str()).bind(ids).fetch_one(c).await?;
    let raw: Option<String> = row.try_get("payload")?;
    Ok((decode_journals(raw)?, row.try_get("digest")?))
}
pub async fn read_service_detail_journals(
    c: &mut PgConnection,
    company: &CompanyId,
    ids: Vec<String>,
) -> Result<CurrentServiceDetailJournals, Error> {
    let unit = unit(c).await?;
    let (data, digest) = journal_image(c, company, &ids).await?;
    Ok(CurrentServiceDetailJournals {
        company: company.clone(),
        ids,
        unit,
        data,
        digest,
    })
}
impl CurrentServiceDetailJournals {
    pub fn data(&self) -> &[ServiceJournalStatus] {
        &self.data
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || journal_image(c, &self.company, &self.ids).await?.1 != self.digest
        {
            return Err(unavailable());
        }
        Ok(())
    }
}
#[derive(Clone)]
pub struct ServiceInvoiceLinkRequest {
    pub company: CompanyId,
    pub key: String,
    pub order: String,
    pub customer: String,
    pub currency: String,
    pub amount: i64,
    pub pricing_date: String,
}
pub struct CurrentServiceDetailInvoiceLink {
    request: ServiceInvoiceLinkRequest,
    unit: Unit,
    image: Option<(String, String)>,
}
async fn invoice_image(
    c: &mut PgConnection,
    r: &ServiceInvoiceLinkRequest,
) -> Result<Option<(String, String)>, Error> {
    let row:Option<(Option<String>,String)>=sqlx::query_as("SELECT CASE WHEN octet_length(i.id)<=2097152 THEN i.id END,encode(sha256(convert_to(jsonb_build_array(to_jsonb(i),to_jsonb(m))::text,'UTF8')),'hex') FROM finance_invoices i JOIN money_transaction_snapshots m ON m.company_id=i.company_id AND m.source_type='field_service_billing_release' AND m.source_id=$3 AND m.amount_kind='invoice_total' AND m.currency=$6 AND m.amount_units=$7::bigint WHERE i.id=$2 AND i.company_id=$1 AND i.kind='receivable' AND i.source_type='field_service' AND i.source_id=$4 AND i.party_id=$5 AND i.currency=$6 AND i.total_minor=$7 AND i.invoice_date=$8 FOR SHARE OF i,m").bind(r.company.as_str()).bind(invoice_id_for_key(&r.key)).bind(billing_id_for_key(&r.key)).bind(&r.order).bind(&r.customer).bind(&r.currency).bind(r.amount).bind(&r.pricing_date).fetch_optional(c).await?;
    row.map(|(id, digest)| bounded_id(id).map(|id| (id, digest)))
        .transpose()
}
pub async fn read_service_detail_invoice_link(
    c: &mut PgConnection,
    request: ServiceInvoiceLinkRequest,
) -> Result<CurrentServiceDetailInvoiceLink, Error> {
    let unit = unit(c).await?;
    let image = invoice_image(c, &request).await?;
    Ok(CurrentServiceDetailInvoiceLink {
        request,
        unit,
        image,
    })
}
impl CurrentServiceDetailInvoiceLink {
    pub fn invoice_id(&self) -> Option<&str> {
        self.image.as_ref().map(|x| x.0.as_str())
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit || invoice_image(c, &self.request).await? != self.image {
            return Err(unavailable());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_unavailable(error: Error) {
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FIELD_SERVICE_DETAIL_LIMIT");
        assert_eq!(
            error.message,
            "The Service detail exceeds this bounded read or its source changed."
        );
    }

    #[test]
    fn field_service_detail_unavailable_pins_limit_code() {
        assert_unavailable(unavailable());
    }

    #[test]
    fn field_service_detail_derived_ids_prefix_the_key_verbatim() {
        assert_eq!(invoice_id_for_key("cmd-1"), "field-invoice-cmd-1");
        assert_eq!(billing_id_for_key("cmd-1"), "field-billing-cmd-1");
        assert_eq!(invoice_id_for_key(""), "field-invoice-");
        assert_eq!(billing_id_for_key(""), "field-billing-");
        // No stripping: an already-prefixed key gains a second prefix.
        assert_eq!(
            invoice_id_for_key("field-invoice-x"),
            "field-invoice-field-invoice-x"
        );
        assert_eq!(invoice_id_for_key("k\u{e9}y"), "field-invoice-k\u{e9}y");
    }

    #[test]
    fn field_service_detail_decode_journals_pins_narrow_payload() {
        // The SQL `CASE` yields NULL payload past the bound; absent rows in
        // the requested id set simply never appear in the array.
        assert_unavailable(decode_journals(None).err().unwrap());
        let data = decode_journals(Some(
            r#"[{"id":"j2","status":"posted"},{"id":"j1","status":"draft"}]"#.into(),
        ))
        .unwrap();
        assert_eq!(data.len(), 2);
        assert!(
            data[0]
                == ServiceJournalStatus {
                    id: "j2".into(),
                    status: "posted".into()
                }
        );
        assert!(
            data[1]
                == ServiceJournalStatus {
                    id: "j1".into(),
                    status: "draft".into()
                }
        );
        assert!(decode_journals(Some("[]".into())).unwrap().is_empty());
        // Extra source fields are ignored; the narrow shape is id+status.
        let extra =
            decode_journals(Some(r#"[{"id":"j1","status":"posted","total":5}]"#.into())).unwrap();
        assert!(
            extra[0]
                == ServiceJournalStatus {
                    id: "j1".into(),
                    status: "posted".into()
                }
        );
        // Malformed or misshapen payloads collapse to the same refusal.
        for raw in [
            "not json",
            r#"{"id":"j1","status":"posted"}"#,
            r#"[{"id":"j1"}]"#,
            r#"[{"status":"posted"}]"#,
            r#"[{"id":"j1","status":3}]"#,
            r#"[{"id":null,"status":"posted"}]"#,
        ] {
            assert_unavailable(decode_journals(Some(raw.into())).err().unwrap());
        }
    }

    #[test]
    fn field_service_detail_decode_journals_limit_is_inclusive_bytes() {
        let template = |pad: usize| format!(r#"[{{"id":"j1","status":"{}"}}]"#, "s".repeat(pad));
        let overhead = template(0).len();
        let at_limit = template(DETAIL_LIMIT_BYTES - overhead);
        assert_eq!(at_limit.len(), DETAIL_LIMIT_BYTES);
        assert!(decode_journals(Some(at_limit)).is_ok());
        let over = template(DETAIL_LIMIT_BYTES - overhead + 1);
        assert_eq!(over.len(), DETAIL_LIMIT_BYTES + 1);
        assert_unavailable(decode_journals(Some(over)).err().unwrap());
    }

    #[test]
    fn field_service_detail_bounded_id_limit_is_inclusive_bytes() {
        assert_unavailable(bounded_id(None).unwrap_err());
        assert_eq!(
            bounded_id(Some("field-invoice-k".into())).unwrap(),
            "field-invoice-k"
        );
        let at_limit = "x".repeat(DETAIL_LIMIT_BYTES);
        assert_eq!(bounded_id(Some(at_limit.clone())).unwrap(), at_limit);
        assert_unavailable(bounded_id(Some("x".repeat(DETAIL_LIMIT_BYTES + 1))).unwrap_err());
    }

    #[test]
    fn field_service_detail_accessors_expose_captured_journals_and_link() {
        let journals = CurrentServiceDetailJournals {
            company: CompanyId::new("company").unwrap(),
            ids: vec!["j1".into()],
            unit: ("db".into(), 1, "10".into(), "start".into()),
            data: vec![ServiceJournalStatus {
                id: "j1".into(),
                status: "posted".into(),
            }],
            digest: "d".into(),
        };
        assert_eq!(journals.data().len(), 1);
        assert!(
            journals.data()[0]
                == ServiceJournalStatus {
                    id: "j1".into(),
                    status: "posted".into()
                }
        );
        assert_eq!(journals.digest, "d");

        let request = ServiceInvoiceLinkRequest {
            company: CompanyId::new("company").unwrap(),
            key: "cmd-1".into(),
            order: "order-1".into(),
            customer: "customer-1".into(),
            currency: "USD".into(),
            amount: 500,
            pricing_date: "2026-01-01".into(),
        };
        let absent = CurrentServiceDetailInvoiceLink {
            request: request.clone(),
            unit: ("db".into(), 1, "10".into(), "start".into()),
            image: None,
        };
        assert_eq!(absent.invoice_id(), None);
        let present = CurrentServiceDetailInvoiceLink {
            request,
            unit: ("db".into(), 1, "10".into(), "start".into()),
            image: Some(("field-invoice-cmd-1".into(), "digest".into())),
        };
        assert_eq!(present.invoice_id(), Some("field-invoice-cmd-1"));
    }
}
