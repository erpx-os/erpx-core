//! PostgreSQL adapter for the native Support SLA breach-alert work read.
//!
//! The entry point resolves the already-registered `RD_SLA_ALERTS` owner
//! statement and executes it with real bound SQL on the caller's
//! already-open Holding unit. No SQL is duplicated here: the registry owns
//! the alert predicate, the `can_ack` eligibility flag and the recipient
//! count. The adapter never opens or commits a transaction and never shapes
//! an HTTP response.
use crate::adapters::native_support_read_sql::{read_statement, RD_SLA_ALERTS};
use crate::application::sla_alert_work::{
    read_sla_alert_work, SlaAlertWorkFuture, SlaAlertWorkPorts,
};
use crate::domain::sla_alert_work::{SlaAlertWorkRow, SlaAlertWorkRows, SlaAlertWorkScope};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "SUPPORT_SLA_ALERT_UNAVAILABLE",
            "The Support SLA alert reader is unavailable.",
        ),
    }
}

/// Translate the owner-registered `?` bind markers to PostgreSQL `$n` markers.
/// The registry is authoritative for the bind count; an unexpected shape fails
/// closed instead of executing a diluted alert predicate.
fn postgres_statement(kind: &str, bind_count: usize) -> Result<String, Error> {
    let statement = read_statement(kind).ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "SUPPORT_SLA_ALERT_UNAVAILABLE",
            "The registered Support SLA alert read is unavailable.",
        )
    })?;
    let mut index = 0usize;
    let mut translated = String::with_capacity(statement.sql.len());
    for character in statement.sql.chars() {
        if character == '?' {
            index += 1;
            translated.push('$');
            translated.push_str(&index.to_string());
        } else {
            translated.push(character);
        }
    }
    if index != bind_count || statement.bind_count != bind_count {
        return Err(BusinessError::invalid(
            "SUPPORT_SLA_ALERT_BINDS_INVALID",
            "The registered Support SLA alert bind set does not match.",
        )
        .into());
    }
    Ok(translated)
}

fn map_row(row: &sqlx::postgres::PgRow) -> Result<SlaAlertWorkRow, Error> {
    Ok(SlaAlertWorkRow {
        id: row.try_get("id")?,
        ticket_id: row.try_get("ticket_id")?,
        title: row.try_get("title")?,
        source_version: row.try_get("source_version")?,
        breached_at: row.try_get("breached_at")?,
        detected_at: row.try_get("detected_at")?,
        version: row.try_get("version")?,
        acknowledged_by: row.try_get("acknowledged_by")?,
        acknowledged_at: row.try_get("acknowledged_at")?,
        reason: row.try_get("reason")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        // The registry projects `can_ack` as int4 and `recipients` as int8.
        can_ack: row.try_get::<i32, _>("can_ack")? as i64,
        recipients: row.try_get("recipients")?,
    })
}

/// One bounded alert read unit bound to the caller's connection and scope.
pub struct PgSlaAlertWork<'c> {
    connection: &'c mut PgConnection,
    scope: SlaAlertWorkScope,
}

impl<'c> PgSlaAlertWork<'c> {
    pub fn new(connection: &'c mut PgConnection, scope: SlaAlertWorkScope) -> Self {
        Self { connection, scope }
    }

    pub fn scope(&self) -> &SlaAlertWorkScope {
        &self.scope
    }
}

impl SlaAlertWorkPorts for PgSlaAlertWork<'_> {
    /// Executes the registered `RD_SLA_ALERTS` statement with the retained
    /// binds `(user_id, company_id, branch_id, branch_id, department_id,
    /// department_id)`. Row order (`breached_at, id`) is fixed owner SQL.
    fn alert_rows<'a>(&'a mut self) -> SlaAlertWorkFuture<'a, Vec<SlaAlertWorkRow>> {
        let scope = self.scope.clone();
        Box::pin(async move {
            let result: Result<Vec<SlaAlertWorkRow>, Error> = async {
                let sql = postgres_statement(RD_SLA_ALERTS, 6)?;
                let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(scope.user_id.as_str())
                    .bind(scope.company_id.as_str())
                    .bind(scope.branch_id.as_deref())
                    .bind(scope.branch_id.as_deref())
                    .bind(scope.department_id.as_deref())
                    .bind(scope.department_id.as_deref())
                    .fetch_all(&mut *self.connection)
                    .await?;
                rows.iter().map(map_row).collect()
            }
            .await;
            result.map_err(business)
        })
    }
}

/// Composition entry point on the caller's connection: real registered SQL,
/// typed rows, raw `can_ack` counts and the purchase settle-existing fact
/// passed through from the scope. No transaction is opened here.
pub async fn load_sla_alert_work(
    connection: &mut PgConnection,
    scope: SlaAlertWorkScope,
) -> Result<SlaAlertWorkRows, BusinessError> {
    let mut ports = PgSlaAlertWork::new(connection, scope);
    let selected = ports.scope().clone();
    read_sla_alert_work(&mut ports, &selected).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_alert_statement_binds_six_postgres_parameters() {
        let statement = read_statement(RD_SLA_ALERTS).expect("SLA alerts read");
        assert_eq!(statement.bind_count, 6);
        let sql = postgres_statement(RD_SLA_ALERTS, 6).unwrap();
        assert!(!sql.contains('?'));
        assert!(sql.contains("m.user_id=$1"));
        assert!(sql.contains("t.company_id=$2"));
        assert!(sql.contains("($3::text IS NULL OR t.branch_id=$4)"));
        assert!(sql.contains("($5::text IS NULL OR t.department_id=$6)"));
        assert!(sql.contains("FROM support_sla_alerts s JOIN support_tickets t ON t.id=s.ticket_id"));
        assert!(sql.contains("ORDER BY s.breached_at,s.id"));
        assert!(postgres_statement(RD_SLA_ALERTS, 5).is_err());
        assert!(postgres_statement("support_rd_unregistered", 6).is_err());
    }
}
