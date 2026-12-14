//! Postgres execution for the retained beta settings/feedback paths.
//!
//! `policy`/`usage` reuse the `beta_settings` owner reader, `invites` and
//! `feedback` reuse the `native_lane_34` owner readers, and the feedback
//! insert is the byte-identical statement the owner-write adapter already
//! executes for `me_beta_feedback_insert`. Cross-owner facts delegate to
//! composition ports; a missing port fails closed with its own
//! `*_PORT_UNAVAILABLE` code instead of inventing facts.
use crate::adapters::beta_catchall::application::{
    BetaBillingPort, BetaCatchallBackend, BetaCatchallFuture, BetaFilesPort, BetaReportsPort,
};
use crate::adapters::beta_catchall::domain::{
    assemble_settings, billing_port_unavailable, files_port_unavailable, reports_port_unavailable,
    unavailable,
};
use crate::adapters::beta_settings::postgres::PgBetaSettingsQuery;
use crate::adapters::native_lane_34::application::{load_invitations, load as load_feedback};
use crate::adapters::native_lane_34::postgres::{PgBetaFeedbackQuery, PgBetaInvitationQuery};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

const FEEDBACK_INSERT_SQL: &str =
    "INSERT INTO beta_feedback(id,company_id,actor_id,body,created_at) VALUES($1,$2,$3,$4,$5)";

#[derive(Clone)]
pub struct PgBetaCatchallBackend {
    pool: DatabasePool,
    files: Option<Arc<dyn BetaFilesPort>>,
    reports: Option<Arc<dyn BetaReportsPort>>,
    billing: Option<Arc<dyn BetaBillingPort>>,
}

impl PgBetaCatchallBackend {
    /// Manage-erpx facts only: settings fails closed on the first absent
    /// cross-owner port, feedback insert works standalone.
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            files: None,
            reports: None,
            billing: None,
        }
    }

    /// Full settings assembly with every cross-owner port bound by
    /// composition from its owner crate.
    pub fn with_ports(
        pool: DatabasePool,
        files: Arc<dyn BetaFilesPort>,
        reports: Arc<dyn BetaReportsPort>,
        billing: Arc<dyn BetaBillingPort>,
    ) -> Self {
        Self {
            pool,
            files: Some(files),
            reports: Some(reports),
            billing: Some(billing),
        }
    }
}

impl BetaCatchallBackend for PgBetaCatchallBackend {
    fn settings<'a>(
        &'a self,
        company: &'a str,
        _user: &'a str,
        holding_id: &'a str,
        month: &'a str,
    ) -> BetaCatchallFuture<'a, Value> {
        Box::pin(async move {
            let facts =
                crate::adapters::beta_settings::application::load(
                    &PgBetaSettingsQuery::new(self.pool.clone()),
                    company,
                    month,
                )
                .await?;
            let invites =
                load_invitations(&PgBetaInvitationQuery::new(self.pool.clone()), company)
                    .await?;
            let feedback_page =
                load_feedback(&PgBetaFeedbackQuery::new(self.pool.clone()), company).await?;
            let files = match &self.files {
                Some(port) => port.storage(company).await?,
                None => return Err(files_port_unavailable()),
            };
            let reports = match &self.reports {
                Some(port) => port.reports(company).await?,
                None => return Err(reports_port_unavailable()),
            };
            let billing = match &self.billing {
                Some(port) => port.billing_status(holding_id).await?,
                None => return Err(billing_port_unavailable()),
            };
            assemble_settings(
                facts,
                files,
                invites.items,
                feedback_page.items,
                reports,
                billing,
            )
        })
    }

    fn insert_feedback<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        body: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, String> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let user = user.to_owned();
        let key = key.to_owned();
        let body = body.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let user = user.clone();
                let key = key.clone();
                let body = body.clone();
                Box::pin(async move {
                    sqlx::query(FEEDBACK_INSERT_SQL)
                        .bind(key.as_str())
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(body.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    Ok(key)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}
