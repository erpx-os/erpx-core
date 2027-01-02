//! Application query and owner port for the native Talent detail read.
//!
//! SQL, connections and row mapping stay in the Postgres adapter; this layer
//! owns validation and the read-only query boundary. There is no command key
//! and no write ledger: the read is one snapshot over the owner tables.

use crate::native_talent_detail::domain_native_talent_detail::{
    TalentDetail, invalid, validate_id, validate_optional_scope,
};
use crate::talent_purchase::domain_talent_purchase::TalentPurchaseControl;
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin, sync::Arc};

pub type TalentDetailReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner port injected by composition. The reader executes the owner-authored
/// SELECTs and returns the complete `TalentDetail` projection; there is no
/// TypeScript preparation or execution behind this port.
pub trait TalentDetailRead: Send + Sync {
    fn detail<'a>(
        &'a self,
        query: &'a TalentDetailQuery,
    ) -> TalentDetailReadFuture<'a, Option<TalentDetail>>;
}

/// Purchase resolver seam for the detail payload (LEAD BINDING STUB: the
/// talent crate carries no Commercial dependency, so composition binds this
/// port at the detail mount over the Pg unit connection, reusing the
/// `TalentPurchaseAdapter` behind `TalentPurchaseRead`). Implementations
/// return one control per `TalentCapability::ALL` entry in order, or `None`
/// in disabled enforcement mode (wire null). A resolver-free reader also
/// yields wire null; the binding must land before this payload is relied on
/// for purchases.
pub trait TalentDetailPurchases: Send + Sync {
    fn purchases<'a>(
        &'a self,
        company_id: &'a str,
        now_ms: i64,
        connection: &'a mut sqlx::PgConnection,
    ) -> TalentDetailReadFuture<'a, Option<Vec<TalentPurchaseControl>>>;
}

/// Read-only query carrying only validated wire facts. `can_manage_documents`
/// and `can_write` are the caller's already-resolved IAM permissions; the
/// owner does not mint them, it only snapshots them into the returned
/// payload for parity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TalentDetailQuery {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub can_manage_documents: bool,
    pub can_write: bool,
}

impl TalentDetailQuery {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: &str,
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
        actor_id: &str,
        can_manage_documents: bool,
        can_write: bool,
    ) -> Result<Self, BusinessError> {
        validate_id(id)?;
        validate_optional_scope(Some(company_id))?;
        validate_optional_scope(branch_id)?;
        validate_optional_scope(department_id)?;
        validate_id(actor_id)?;
        if company_id.is_empty() || actor_id.is_empty() {
            return Err(invalid());
        }
        Ok(Self {
            id: id.to_owned(),
            company_id: company_id.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            actor_id: actor_id.to_owned(),
            can_manage_documents,
            can_write,
        })
    }
}

#[derive(Clone)]
pub struct TalentDetailHandler {
    reader: Arc<dyn TalentDetailRead>,
}

impl TalentDetailHandler {
    pub fn new(reader: Arc<dyn TalentDetailRead>) -> Self {
        Self { reader }
    }

    pub fn handle<'a>(
        &'a self,
        query: TalentDetailQuery,
    ) -> TalentDetailReadFuture<'a, Option<TalentDetail>> {
        let reader = self.reader.clone();
        Box::pin(async move { reader.detail(&query).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Probe;

    impl TalentDetailRead for Probe {
        fn detail<'a>(
            &'a self,
            query: &'a TalentDetailQuery,
        ) -> TalentDetailReadFuture<'a, Option<TalentDetail>> {
            let id = query.id.clone();
            let write = query.can_write;
            Box::pin(async move {
                Ok(Some(TalentDetail {
                    application: serde_json::json!({"id": id, "status": "applied", "version": 1}),
                    history: vec![serde_json::json!({"version": 1, "action": "create"})],
                    proposal: serde_json::Value::Null,
                    offer: serde_json::Value::Null,
                    handoff: serde_json::Value::Null,
                    actor_id: "user-1".into(),
                    can_review: true,
                    can_manage_documents: false,
                    offer_documents_editable: true,
                    owners: vec![serde_json::json!({"id": "user-2", "name": "Recruiter"})],
                    can_write: write,
                    purchases: None,
                }))
            })
        }
    }

    #[test]
    fn query_validates_every_wire_fact_before_reaching_the_owner() {
        assert!(
            TalentDetailQuery::new("app-1", "company-1", None, None, "user-1", false, false)
                .is_ok()
        );
        assert!(
            TalentDetailQuery::new("bad id!", "company-1", None, None, "user-1", false, false)
                .is_err()
        );
        assert!(TalentDetailQuery::new("app-1", "", None, None, "user-1", false, false).is_err());
        assert!(
            TalentDetailQuery::new(
                "app-1",
                "company-1",
                Some("bad branch!"),
                None,
                "user-1",
                false,
                false
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn handler_returns_the_complete_owner_projection() {
        let handler = TalentDetailHandler::new(Arc::new(Probe));
        let query =
            TalentDetailQuery::new("app-1", "company-1", None, None, "user-1", true, true).unwrap();
        let detail = handler.handle(query).await.unwrap().expect("detail");
        assert_eq!(detail.application["id"], "app-1");
        assert_eq!(detail.history.len(), 1);
        assert!(detail.proposal.is_null());
        assert!(detail.offer.is_null());
        assert!(detail.handoff.is_null());
        assert_eq!(detail.actor_id, "user-1");
        assert!(detail.can_review);
        assert!(detail.offer_documents_editable);
        assert_eq!(detail.owners.len(), 1);
        assert!(detail.can_write);
        assert!(detail.purchases.is_none());
    }
}
