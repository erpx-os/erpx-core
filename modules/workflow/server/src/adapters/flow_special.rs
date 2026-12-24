//! Special-branch source probes for the flow HTTP ingress
//! (`FlowSpecialPort` in `flow_http_postgres`).
//!
//! Routing hints only, mirroring the retained owner predicates:
//! a journal is field-special iff its persisted `source_type` is
//! `field_service_parts` (Finance `field_service_parts_journal_label`,
//! bounded to 64 octets), an invoice iff `source_type` is
//! `field_service` (Finance `service_invoice_flow_excluded` row).
//! A positive probe grants nothing: composition still serves the
//! view/assign through the native owner endpoints (field journal
//! flow, service invoice flow) with current authority rechecked
//! there. `false` means not special-owned — the generic resolver
//! serves the record, exactly the unbound-special fall-through.
//!
//! Both readbacks run on the caller's connection or transaction
//! (`FOR SHARE`, company-scoped); no transaction is opened here, so
//! the resolve path (bare connection) and the assign path (open
//! transaction) share the probes.

use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

pub const FIELD_JOURNAL_SOURCE: &str = "field_service_parts";
pub const FIELD_INVOICE_SOURCE: &str = "field_service";

fn unsupported() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_JOURNAL_SOURCE_UNSUPPORTED",
        "The actual direct FieldService parts source is unavailable.",
    )
    .into()
}

/// Classify one bounded journal `source_type` read: absent row is
/// not field-special; NULL (only from the >64-octet bound —
/// `finance_journals.source_type` is `NOT NULL`) fails closed with
/// the retained Finance unsupported error; otherwise exact match.
pub fn is_field_journal_source(label: Option<Option<String>>) -> Result<bool, Error> {
    match label {
        None => Ok(false),
        Some(None) => Err(unsupported()),
        Some(Some(source)) => {
            if source.len() > 64 {
                Err(unsupported())
            } else {
                Ok(source == FIELD_JOURNAL_SOURCE)
            }
        }
    }
}

/// Classify one bounded invoice `source_type` read: absent row or
/// NULL source (legal for manual invoices) is not field-special;
/// otherwise exact match on `field_service`.
pub fn is_field_invoice_source(label: Option<Option<String>>) -> Result<bool, Error> {
    match label {
        None => Ok(false),
        Some(None) => Ok(false),
        Some(Some(source)) => Ok(source == FIELD_INVOICE_SOURCE),
    }
}

/// Bounded company-scoped journal source read: outer `None` is no
/// row in this company, inner `None` is NULL or >64 octets.
pub async fn read_journal_source_pg(
    c: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> Result<Option<Option<String>>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN octet_length(source_type)<=64 THEN source_type END FROM finance_journals WHERE company_id=$1 AND id=$2 FOR SHARE",
    )
    .bind(company_id)
    .bind(id)
    .fetch_optional(c)
    .await?)
}

/// Bounded company-scoped invoice source read (same shape as the
/// journal readback).
pub async fn read_invoice_source_pg(
    c: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> Result<Option<Option<String>>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN char_length(source_type)<=64 THEN source_type END FROM finance_invoices WHERE company_id=$1 AND id=$2 FOR SHARE",
    )
    .bind(company_id)
    .bind(id)
    .fetch_optional(c)
    .await?)
}

/// `true` iff journal `id` in `company_id` is field-parts-origin.
pub async fn journal_is_field_pg(
    c: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> Result<bool, Error> {
    is_field_journal_source(read_journal_source_pg(c, company_id, id).await?)
}

/// `true` iff invoice `id` in `company_id` is field-service-origin.
pub async fn invoice_is_field_pg(
    c: &mut PgConnection,
    company_id: &str,
    id: &str,
) -> Result<bool, Error> {
    is_field_invoice_source(read_invoice_source_pg(c, company_id, id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn business(error: Error) -> BusinessError {
        match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => panic!("expected business error"),
        }
    }

    #[test]
    fn journal_source_classify_matches_finance_label() {
        assert!(!is_field_journal_source(None).unwrap());
        assert!(is_field_journal_source(Some(Some(FIELD_JOURNAL_SOURCE.into()))).unwrap());
        assert!(!is_field_journal_source(Some(Some("manual".into()))).unwrap());
        let error = business(is_field_journal_source(Some(None)).unwrap_err());
        assert_eq!(error.code, "FINANCE_JOURNAL_SOURCE_UNSUPPORTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[test]
    fn journal_overlong_source_fails_closed_not_generic_fallback() {
        for source in ["é".repeat(33), "a".repeat(65)] {
            let error = business(is_field_journal_source(Some(Some(source))).unwrap_err());
            assert_eq!(error.code, "FINANCE_JOURNAL_SOURCE_UNSUPPORTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        assert!(!is_field_journal_source(Some(Some("a".repeat(64)))).unwrap());
    }

    #[test]
    fn invoice_source_classify_matches_field_service_row() {
        assert!(!is_field_invoice_source(None).unwrap());
        assert!(!is_field_invoice_source(Some(None)).unwrap());
        assert!(is_field_invoice_source(Some(Some(FIELD_INVOICE_SOURCE.into()))).unwrap());
        assert!(!is_field_invoice_source(Some(Some("standalone".into()))).unwrap());
    }
}
