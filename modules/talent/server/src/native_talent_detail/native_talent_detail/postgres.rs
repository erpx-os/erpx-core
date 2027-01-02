//! sqlx/Postgres execution of the native Talent detail read.
//!
//! This is the only layer in the slice that opens a unit of work and executes
//! SQL. The application handler never sees a connection or a row, and no
//! TypeScript prepares or executes these statements. The owner SELECTs are
//! fixed in the domain; only validated wire facts are bound.

use crate::native_talent_detail::application_native_talent_detail::{
    TalentDetailPurchases, TalentDetailQuery, TalentDetailRead, TalentDetailReadFuture,
};
use crate::native_talent_detail::domain_native_talent_detail::{
    DETAIL_APPLICATION_SQL, DETAIL_HANDOFF_SQL, DETAIL_HISTORY_SQL, DETAIL_OFFER_RECEIPT_SQL,
    DETAIL_OFFER_SQL, DETAIL_OWNERS_SQL, DETAIL_PROPOSAL_SQL, TalentDetail, application_not_found,
    redact_erased_application, unavailable,
};
use crate::talent_purchase::domain_talent_purchase::{TalentCapability, TalentPurchaseControl};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

fn unavailable_error() -> Error {
    unavailable().into()
}

fn parse_row(text: Option<String>) -> Result<Value, Error> {
    let text = text.ok_or_else(unavailable_error)?;
    serde_json::from_str(&text).map_err(|_| unavailable_error())
}

fn parse_rows(text: Option<String>) -> Result<Vec<Value>, Error> {
    let value = parse_row(text)?;
    match value {
        Value::Array(rows) => Ok(rows),
        _ => Err(unavailable_error()),
    }
}

fn purchases_wire(controls: &[TalentPurchaseControl]) -> Result<Value, Error> {
    if controls.len() != TalentCapability::ALL.len() {
        return Err(unavailable_error());
    }
    let mut map = serde_json::Map::new();
    for (capability, control) in TalentCapability::ALL.iter().zip(controls) {
        map.insert(
            capability.as_str().to_owned(),
            serde_json::json!({
                "newWork": control.new_work,
                "settleExisting": control.settle_existing,
                "history": control.history,
                "revision": control.revision,
            }),
        );
    }
    Ok(Value::Object(map))
}

/// Postgres-backed owner reader. All owner SELECTs (application, history,
/// proposal, offer, handoff, owners, offer receipt) execute inside one
/// serializable read unit, so the returned projection is a single consistent
/// snapshot. One `now_ms` snapshot feeds both recruiter binds.
pub struct PgTalentDetailRead {
    pool: DatabasePool,
    purchases: Option<Arc<dyn TalentDetailPurchases>>,
}

impl PgTalentDetailRead {
    /// Resolver-free reader: purchases stay wire null. LEAD BINDING STUB —
    /// composition binds the purchase resolver via [`Self::with_purchases`]
    /// at the detail mount; until then the payload carries null purchases.
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            purchases: None,
        }
    }

    pub fn with_purchases(pool: DatabasePool, purchases: Arc<dyn TalentDetailPurchases>) -> Self {
        Self {
            pool,
            purchases: Some(purchases),
        }
    }
}

impl TalentDetailRead for PgTalentDetailRead {
    fn detail<'a>(
        &'a self,
        query: &'a TalentDetailQuery,
    ) -> TalentDetailReadFuture<'a, Option<TalentDetail>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let id = query.id.clone();
        let company_id = query.company_id.clone();
        let branch_id = query.branch_id.clone();
        let department_id = query.department_id.clone();
        let actor_id = query.actor_id.clone();
        let can_manage_documents = query.can_manage_documents;
        let can_write = query.can_write;
        let purchases = self.purchases.clone();
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis() as i64)
            .unwrap_or(0);
        Box::pin(async move {
            let detail = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let id = id.clone();
                    let company_id = company_id.clone();
                    let branch_id = branch_id.clone();
                    let department_id = department_id.clone();
                    let actor_id = actor_id.clone();
                    let purchases = purchases.clone();
                    Box::pin(async move {
                        let application_text =
                            sqlx::query_scalar::<_, Option<String>>(DETAIL_APPLICATION_SQL)
                                .bind(id.as_str())
                                .bind(company_id.as_str())
                                .bind(branch_id.as_deref())
                                .bind(department_id.as_deref())
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable_error())?;
                        let mut application = parse_row(application_text)?;
                        if application.is_null() {
                            return Err(application_not_found().into());
                        }
                        redact_erased_application(&mut application)
                            .map_err(|_| unavailable_error())?;

                        let history_text =
                            sqlx::query_scalar::<_, Option<String>>(DETAIL_HISTORY_SQL)
                                .bind(id.as_str())
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable_error())?;
                        let history = parse_rows(history_text)?;

                        let proposal_text =
                            sqlx::query_scalar::<_, Option<String>>(DETAIL_PROPOSAL_SQL)
                                .bind(id.as_str())
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable_error())?;
                        let proposal = parse_row(proposal_text)?;

                        let offer_text = sqlx::query_scalar::<_, Option<String>>(DETAIL_OFFER_SQL)
                            .bind(id.as_str())
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| unavailable_error())?;
                        let offer = parse_row(offer_text)?;

                        let handoff = if offer.is_null() {
                            Value::Null
                        } else {
                            let offer_id = offer
                                .get("id")
                                .and_then(Value::as_str)
                                .ok_or_else(unavailable_error)?;
                            let handoff_text =
                                sqlx::query_scalar::<_, Option<String>>(DETAIL_HANDOFF_SQL)
                                    .bind(offer_id)
                                    .fetch_one(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable_error())?;
                            parse_row(handoff_text)?
                        };

                        let owners_text =
                            sqlx::query_scalar::<_, Option<String>>(DETAIL_OWNERS_SQL)
                                .bind(company_id.as_str())
                                .bind(now_ms)
                                .bind(now_ms)
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable_error())?;
                        let owners = parse_rows(owners_text)?;

                        let purchases = match &purchases {
                            None => None,
                            Some(resolver) => {
                                let controls = resolver
                                    .purchases(company_id.as_str(), now_ms, &mut *connection)
                                    .await
                                    .map_err(Error::from)?;
                                match controls {
                                    None => None,
                                    Some(controls) => Some(purchases_wire(&controls)?),
                                }
                            }
                        };

                        let offer_documents_editable = if offer.is_null()
                            || offer.get("status").and_then(Value::as_str) != Some("accepted")
                            || handoff.is_null()
                        {
                            true
                        } else {
                            let handoff_id = handoff
                                .get("id")
                                .and_then(Value::as_str)
                                .ok_or_else(unavailable_error)?;
                            sqlx::query_scalar::<_, bool>(DETAIL_OFFER_RECEIPT_SQL)
                                .bind(handoff_id)
                                .bind(company_id.as_str())
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| unavailable_error())?
                        };

                        Ok::<_, Error>(TalentDetail {
                            application,
                            history,
                            proposal,
                            offer,
                            handoff,
                            actor_id,
                            can_review: true,
                            can_manage_documents,
                            offer_documents_editable,
                            owners,
                            can_write,
                            purchases,
                        })
                    })
                })
                .await;
            match detail {
                Ok(value) => Ok(Some(value)),
                Err(PgTransactionError::Business(error)) => {
                    if error.code == application_not_found().code {
                        Ok(None)
                    } else {
                        Err(error)
                    }
                }
                Err(PgTransactionError::Persistence(_)) => Err(unavailable()),
            }
        })
    }
}
