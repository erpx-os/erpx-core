//! Composition port for Marketing-campaign attachment authorization.
//!
//! Files owns the permission/module/operation/scope decisions in
//! `crate::domain::marketing_campaign_policy`; the Marketing owner
//! owns the fact read. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation, delegating
//! to the registered Marketing attachment-fact read
//! (`RD_ATTACHMENT_FACT_CAMPAIGN`, plan
//! `marketing-attachment-fact-campaign`:
//! `SELECT company_id,version FROM marketing_campaigns WHERE id=? AND company_id=?`,
//! binds `[target_id, company_id]` in that order via
//! `plan`/`read_statement` in
//! `erpx_marketing_server::public::native_read`) so no Marketing
//! statement is duplicated here; this module never depends on
//! composition or Marketing types.
use crate::domain::marketing_campaign_policy::{
    MarketingCampaignActor, MarketingCampaignFacts, MarketingCampaignScope, Operation,
    marketing_campaign_precheck, marketing_campaign_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Marketing-campaign fact read (TypeScript `readMarketingCampaign`).
/// The implementation binds `(target_id, company_id)` and returns
/// `None` when the campaign is not found in that Company; a
/// returned row is data, not a grant.
pub type MarketingCampaignFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait MarketingCampaignFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_marketing_campaign<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> MarketingCampaignFactsReadFuture<'a, Option<MarketingCampaignFacts>, E>;
}

/// Authorize one Marketing-campaign attachment target, mirroring
/// the Marketing branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `marketing_campaign` so the caller can fall through
/// to the next branch. The permission/module pre-check runs before
/// the owner read, exactly where the TypeScript branch checks it;
/// owner read errors propagate unchanged and domain denials keep
/// their exact codes/messages. `purpose_key` is not consulted: the
/// branch is purpose-independent (`creative` / `source` /
/// `consent`; the caller has already validated the registered
/// Files policy entry). The Marketing attachment purchase witness
/// stays composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_marketing_campaign_attachment_target<E, F>(
    facts: &mut F,
    actor: &MarketingCampaignActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<MarketingCampaignScope>, E>
where
    E: From<BusinessError>,
    F: MarketingCampaignFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    // Deny before touching the owner read, as in TypeScript.
    marketing_campaign_precheck(actor, operation)?;
    let row = facts
        .read_marketing_campaign(target_id, &actor.company_id)
        .await?;
    Ok(Some(marketing_campaign_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::marketing_campaign_policy::{MarketingCampaignFactsPort};
    use sqlx::PgConnection;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Stub port records every read so tests can prove routing and
    /// the permission-before-read order without a database.
    struct Stub {
        row: Option<MarketingCampaignFacts>,
        reads: AtomicUsize,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                row: Some(MarketingCampaignFacts {
                    company_id: "company".into(),
                    version: 3,
                }),
                reads: AtomicUsize::new(0),
            }
        }
    }

    impl MarketingCampaignFactsPort for Stub {
        fn read_marketing_campaign<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            target_id: &'a str,
            company_id: &'a str,
        ) -> PgWorkFuture<'a, Option<MarketingCampaignFacts>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                assert_eq!(target_id, "campaign-1");
                assert_eq!(company_id, "company");
                Ok(self.row.clone())
            })
        }
    }

    fn actor(permissions: &[&str], modules: &[&str]) -> MarketingCampaignActor {
        MarketingCampaignActor {
            user_id: "marketer-1".into(),
            company_id: "company".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            modules: modules.iter().map(|value| value.to_string()).collect(),
        }
    }

    // The stub port never touches the connection, so the authorize
    // routing/order proofs run on a leased fixture database handle
    // (skipped when no test admin URL is configured, like every
    // other DB-gated proof in this crate).
    use super::fixture;

    #[tokio::test]
    async fn authorize_routing_precheck_and_happy_paths_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let stub = Stub::new();

            // Outside the family: falls through without any read.
            let scope = authorize_marketing_campaign_attachment_target(&mut stub.bind_marketing_campaign_facts(&mut connection),
                &actor(&[], &[]),
                "marketing_asset",
                "creative",
                "campaign-1",
                Operation::Read,
                )
            .await
            .unwrap();
            assert_eq!(scope, None);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Permission denial never reaches the owner read.
            for denied in [
                actor(&["records.read"], &[]),
                actor(&[], &["marketing"]),
                actor(&["records.read"], &["marketing"]),
            ] {
                let operation = if denied
                    .permissions
                    .iter()
                    .any(|value| value == "records.read")
                    && denied.modules.is_empty()
                {
                    Operation::Read
                } else if denied.permissions.is_empty() {
                    Operation::Read
                } else {
                    // records.read does not satisfy a write bind.
                    Operation::Bind
                };
                let error = authorize_marketing_campaign_attachment_target(&mut stub.bind_marketing_campaign_facts(&mut connection),
                &denied,
                "marketing_campaign",
                "creative",
                "campaign-1",
                operation,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "ATTACHMENT_FORBIDDEN");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Happy paths bind the actor company into the stub read.
            let scope = authorize_marketing_campaign_attachment_target(&mut stub.bind_marketing_campaign_facts(&mut connection),
                &actor(&["records.read"], &["marketing"]),
                "marketing_campaign",
                "creative",
                "campaign-1",
                Operation::Read,
                )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.company_id, "company");
            assert_eq!(scope.branch_id, None);
            assert_eq!(scope.department_id, None);
            assert_eq!(scope.version, 3);
            assert!(!scope.editable);

            let scope = authorize_marketing_campaign_attachment_target(&mut stub.bind_marketing_campaign_facts(&mut connection),
                &actor(&["records.write"], &["marketing"]),
                "marketing_campaign",
                "consent",
                "campaign-1",
                Operation::Bind,
                )
            .await
            .unwrap()
            .unwrap();
            assert!(scope.editable);
            assert_eq!(stub.reads.load(Ordering::SeqCst), 2);

            // Missing campaign after a passing pre-check is 404.
            let missing = Stub {
                row: None,
                reads: AtomicUsize::new(0),
            };
            let error = authorize_marketing_campaign_attachment_target(&mut missing.bind_marketing_campaign_facts(&mut connection),
                &actor(&["records.read"], &["marketing"]),
                "marketing_campaign",
                "source",
                "campaign-1",
                Operation::Read,
                )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => {
                    panic!("business error must stay business")
                }
            }
            assert_eq!(missing.reads.load(Ordering::SeqCst), 1);
        })
        .await;
    }
}
