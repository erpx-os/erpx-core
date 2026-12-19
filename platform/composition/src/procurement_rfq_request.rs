//! Source-bound RFQ request comparison. This does not authorize a command.
#[cfg(test)]
use erpx_procurement_server::public::rfq_request_status::{ApprovalJsonError, rfq_source_blocked};
#[cfg(test)]
use erpx_records_server::public::rfq_request_source::CurrentRfqRequest;
#[cfg(test)]
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
#[cfg(test)]
use erpx_platform_shared_server::public::{BusinessError, CompanyId};
#[cfg(test)]
use sqlx::PgConnection;

/// Intermediate enabled-mode observation only; it carries no request access or
/// command authority. Raw SQL and JS-number signals must be translated by the
/// unfinished command boundary, not mapped to a public response here.
#[cfg(test)]
#[derive(Debug)]
pub(crate) enum RfqSourceAfterDetail {
    DetailNumberOutOfRange,
    SourceNumberOutOfRange,
    NumericMaterializationPending,
    Sql(sqlx::Error),
    SourceFence(PgTransactionError<BusinessError>),
    Blocked(Result<bool, ApprovalJsonError>),
}

/// The caller has already completed original purchase admission, replay and
/// RFQ row materialization. The four detail reads precede sourceState, whose
/// adapter number decoding precedes sourceBlocked. This is not a full payload.
#[cfg(test)]
pub(crate) struct RfqSourceAfterDetailInput<'a> {
    pub company: &'a CompanyId,
    pub rfq_id: &'a str,
    pub request_id: Option<&'a str>,
    pub status: &'a str,
    pub evidence_version: Option<i64>,
    pub items: Option<&'a str>,
    pub source: Option<&'a CurrentRfqRequest>,
}

#[cfg(test)]
pub(crate) async fn rfq_source_after_enabled_detail(
    c: &mut PgConnection,
    input: &RfqSourceAfterDetailInput<'_>,
) -> RfqSourceAfterDetail {
    use crate::procurement_rfq_materialization::{
        RfqDetailAndSourceProbe as Probe, RfqMaterialization, rfq_enabled_detail_then_source_state,
    };
    match rfq_enabled_detail_then_source_state(
        &mut *c,
        input.rfq_id,
        input.request_id,
        input.company.as_str(),
    )
    .await
    {
        Probe::DetailNumberOutOfRange => return RfqSourceAfterDetail::DetailNumberOutOfRange,
        Probe::NumericMaterializationPending => {
            return RfqSourceAfterDetail::NumericMaterializationPending;
        }
        Probe::Sql(error) => return RfqSourceAfterDetail::Sql(error),
        Probe::Source(Some(RfqMaterialization::NumberOutOfRange)) => {
            return RfqSourceAfterDetail::SourceNumberOutOfRange;
        }
        Probe::Source(Some(RfqMaterialization::UnsupportedNumeric)) => {
            return RfqSourceAfterDetail::NumericMaterializationPending;
        }
        Probe::Source(_) => {}
    }
    match checked_rfq_source_status(
        c,
        input.company,
        input.request_id,
        input.status,
        input.evidence_version,
        input.items,
        input.source,
    )
    .await
    {
        Ok(value) => RfqSourceAfterDetail::Blocked(value),
        Err(error) => RfqSourceAfterDetail::SourceFence(error),
    }
}

/// `request_id` and saved values must come from the current protected RFQ row.
/// The caller retains and revalidates the witness after all deferred effects.
#[cfg(test)]
pub(crate) async fn checked_rfq_source_status(
    c: &mut PgConnection,
    company: &CompanyId,
    request_id: Option<&str>,
    status: &str,
    evidence_version: Option<i64>,
    items: Option<&str>,
    source: Option<&CurrentRfqRequest>,
) -> Result<Result<bool, ApprovalJsonError>, PgTransactionError<BusinessError>> {
    let expected = request_id.filter(|id| !id.is_empty());
    let facts = if let Some(id) = expected {
        let source = source.ok_or_else(|| PersistenceError::new("RFQ_REQUEST_WITNESS_REQUIRED"))?;
        if source.company() != company || source.id() != id {
            return Err(PersistenceError::new("RFQ_REQUEST_WITNESS_MISMATCH").into());
        }
        source.require_current(c).await?;
        source.facts()
    } else {
        None
    };
    Ok(rfq_source_blocked(
        request_id,
        status,
        evidence_version,
        items,
        facts,
    ))
}
