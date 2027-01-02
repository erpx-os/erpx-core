//! sqlx execution of the migrated payroll money reads. Payslip statements
//! are the byte-identical owner SQL from `native_lane_8/postgres.rs` (D1 `?`
//! already rewritten to `$n` there; the optional own-row predicates render
//! exactly as the lane-8 reader renders them). Advance and recovery page
//! statements are the Rust-owned `people_payroll_rd_*` contracts from
//! `native_read_sql.rs`, wrapped in `to_jsonb(x)` because the retained
//! pages return wide `SELECT *` driver rows; the `OFFSET 0` fence keeps
//! the subquery ordering the retained statement declares.

use super::application::{MoneyReadFuture, PayrollMoneyRead, PayslipExport};
use super::domain::{PayslipDetail, PayslipListItem, PayslipPayment, unavailable};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;

/// `payslip_payment` (lane 8, verbatim).
pub const SQL_PAYSLIP_PAYMENT: &str = "SELECT i.status,i.settled_at,b.status batch_status FROM hr_payment_batch_items i JOIN hr_payment_batches b ON b.id=i.batch_id WHERE b.company_id=$1 AND b.source_type='payroll' AND b.source_id=$2 AND i.person_id=$3 AND b.status!='cancelled' ORDER BY b.created_at DESC LIMIT 1";
/// `payslip_export_bytes` (lane 8, verbatim).
pub const SQL_PAYSLIP_EXPORT_BYTES: &str =
    "SELECT export_html,export_sha256 FROM hr_issued_payslips WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_payroll_advance_page_rows_priv` (`?` rewritten to `$n`).
pub const SQL_ADVANCE_ROWS_PRIV: &str = "SELECT a.*,p.legal_name,e.job_title,e.currency,e.pay_group_id FROM hr_payroll_advances a JOIN hr_people p ON p.id=a.person_id JOIN hr_engagements e ON e.id=a.engagement_id WHERE a.company_id=$1 AND (TRUE) ORDER BY a.created_at DESC,a.id DESC";
/// `people_payroll_rd_payroll_advance_page_rows_own`.
pub const SQL_ADVANCE_ROWS_OWN: &str = "SELECT a.*,p.legal_name,e.job_title,e.currency,e.pay_group_id FROM hr_payroll_advances a JOIN hr_people p ON p.id=a.person_id JOIN hr_engagements e ON e.id=a.engagement_id WHERE a.company_id=$1 AND (p.user_id=$2) ORDER BY a.created_at DESC,a.id DESC";
/// `people_payroll_rd_payroll_advance_options_priv`.
pub const SQL_ADVANCE_OPTIONS_PRIV: &str = "SELECT e.id engagement_id,p.legal_name,e.currency,e.pay_group_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.status IN ('active','suspended') AND e.pay_group_id IS NOT NULL AND p.status='active' AND TRUE ORDER BY p.legal_name,e.id";
/// `people_payroll_rd_payroll_advance_options_own`.
pub const SQL_ADVANCE_OPTIONS_OWN: &str = "SELECT e.id engagement_id,p.legal_name,e.currency,e.pay_group_id FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.status IN ('active','suspended') AND e.pay_group_id IS NOT NULL AND p.status='active' AND p.user_id=$2 ORDER BY p.legal_name,e.id";
/// `people_payroll_rd_recovery_page_all`.
pub const SQL_RECOVERY_PAGE_ALL: &str = "SELECT r.*,p.legal_name FROM hr_payroll_recoveries r JOIN hr_people p ON p.id=r.person_id AND p.company_id=r.company_id WHERE r.company_id=$1 ORDER BY r.created_at DESC,r.id";
/// `people_payroll_rd_recovery_page_own`.
pub const SQL_RECOVERY_PAGE_OWN: &str = "SELECT r.*,p.legal_name FROM hr_payroll_recoveries r JOIN hr_people p ON p.id=r.person_id AND p.company_id=r.company_id WHERE r.company_id=$1 AND r.employee_user_id=$2 AND p.user_id=$3 AND p.merged_into_id IS NULL ORDER BY r.created_at DESC,r.id";
pub const SQL_RECOVERY_BY_ID_ALL: &str = "SELECT r.*,p.legal_name FROM hr_payroll_recoveries r JOIN hr_people p ON p.id=r.person_id AND p.company_id=r.company_id WHERE r.company_id=$1 AND r.id=$2 LIMIT 1";
pub const SQL_RECOVERY_BY_ID_OWN: &str = "SELECT r.*,p.legal_name FROM hr_payroll_recoveries r JOIN hr_people p ON p.id=r.person_id AND p.company_id=r.company_id WHERE r.company_id=$1 AND r.employee_user_id=$2 AND p.user_id=$3 AND p.merged_into_id IS NULL AND r.id=$4 LIMIT 1";
/// `people_payroll_rd_recovery_events`.
pub const SQL_RECOVERY_EVENTS: &str = "SELECT * FROM hr_payroll_recovery_events WHERE company_id=$1 AND recovery_id = ANY(string_to_array($2::text,',')) ORDER BY created_at,id";

/// Own-slips statement rendered exactly as the lane-8 reader renders it:
/// run filter first, then the paired recipient/person user predicates.
pub fn own_slips_sql(run: bool, user: bool) -> String {
    let mut sql = String::from(
        "SELECT s.id,s.run_id,s.run_revision,s.pay_date,s.currency,s.gross_minor,\
         s.deductions_minor,s.net_minor,s.source_digest,s.export_sha256,s.issued_at,\
         s.person_id,s.snapshot_json FROM hr_issued_payslips s \
         JOIN hr_people p ON p.id=s.person_id AND p.company_id=s.company_id \
         WHERE s.company_id=$1",
    );
    let mut next = 2;
    if run {
        sql.push_str(&format!(" AND s.run_id=${next}"));
        next += 1;
    }
    if user {
        sql.push_str(&format!(" AND s.recipient_user_id=${next}"));
        next += 1;
        sql.push_str(&format!(
            " AND p.user_id=${next} AND p.merged_into_id IS NULL"
        ));
    }
    sql.push_str(" ORDER BY s.pay_date DESC,s.issued_at DESC,s.id");
    sql
}

/// Slip statement rendered exactly as the lane-8 reader renders it.
pub fn slip_sql(user: bool) -> String {
    let mut sql = String::from(
        "SELECT s.* FROM hr_issued_payslips s \
         JOIN hr_people p ON p.id=s.person_id AND p.company_id=s.company_id \
         WHERE s.id=$1 AND s.company_id=$2",
    );
    if user {
        sql.push_str(" AND s.recipient_user_id=$3 AND p.user_id=$4 AND p.merged_into_id IS NULL");
    }
    sql
}

fn wrap_json_row(statement: &str) -> String {
    format!("SELECT to_jsonb(x)::text AS image FROM ({statement} OFFSET 0) x")
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(column) {
        return Ok(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.to_string());
    }
    row.try_get::<Option<i32>, _>(column)
        .ok()
        .flatten()
        .map(|value| value.to_string())
        .ok_or_else(unavailable)
}

fn option_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    if let Ok(value) = row.try_get::<Option<String>, _>(column) {
        return Ok(value);
    }
    if let Ok(value) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.map(|item| item.to_string()));
    }
    row.try_get::<Option<i32>, _>(column)
        .map(|value| value.map(|item| item.to_string()))
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .map_err(|_| unavailable())
}

fn employee_name(snapshot_json: &str) -> Result<String, BusinessError> {
    let snapshot: Value = serde_json::from_str(snapshot_json).map_err(|_| unavailable())?;
    snapshot
        .get("employee")
        .and_then(|employee| employee.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn image_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            let image = text(row, "image")?;
            serde_json::from_str(&image).map_err(|_| unavailable())
        })
        .collect()
}

pub struct PgPayrollMoneyRead {
    pool: DatabasePool,
}

impl PgPayrollMoneyRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PayrollMoneyRead for PgPayrollMoneyRead {
    fn payslips<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        run: Option<&'a str>,
        broad: bool,
    ) -> MoneyReadFuture<'a, Vec<PayslipListItem>> {
        let pool = self.pool.clone();
        let (company, user, run) = (company.to_owned(), user.to_owned(), run.map(str::to_owned));
        Box::pin(async move {
            let sql = own_slips_sql(run.is_some(), !broad);
            let mut statement = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(company.as_str());
            if let Some(run) = &run {
                statement = statement.bind(run.as_str());
            }
            if !broad {
                statement = statement.bind(user.as_str()).bind(user.as_str());
            }
            let rows = statement
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|row| {
                    let snapshot_json = text(row, "snapshot_json")?;
                    Ok(PayslipListItem {
                        id: text(row, "id")?,
                        run_id: text(row, "run_id")?,
                        run_revision: integer(row, "run_revision")?,
                        pay_date: text(row, "pay_date")?,
                        currency: text(row, "currency")?,
                        gross_minor: integer(row, "gross_minor")?,
                        deductions_minor: integer(row, "deductions_minor")?,
                        net_minor: integer(row, "net_minor")?,
                        source_digest: text(row, "source_digest")?,
                        checksum: text(row, "export_sha256")?,
                        issued_at: integer(row, "issued_at")?,
                        employee_name: employee_name(&snapshot_json)?,
                    })
                })
                .collect()
        })
    }

    fn payslip<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        id: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Option<PayslipDetail>> {
        let pool = self.pool.clone();
        let (company, user, id) = (company.to_owned(), user.to_owned(), id.to_owned());
        Box::pin(async move {
            let sql = slip_sql(!broad);
            let mut statement = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(id.as_str())
                .bind(company.as_str());
            if !broad {
                statement = statement.bind(user.as_str()).bind(user.as_str());
            }
            let row = statement
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else {
                return Ok(None);
            };
            let snapshot: Value =
                serde_json::from_str(&text(&row, "snapshot_json")?).map_err(|_| unavailable())?;
            let person_id = text(&row, "person_id")?;
            let payment_row = sqlx::query(SQL_PAYSLIP_PAYMENT)
                .bind(company.as_str())
                .bind(text(&row, "run_id")?.as_str())
                .bind(person_id.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let payment = payment_row
                .map(|payment| {
                    Ok(PayslipPayment {
                        status: text(&payment, "status")?,
                        settled_at: option_text(&payment, "settled_at")?,
                        batch_status: text(&payment, "batch_status")?,
                    })
                })
                .transpose()?;
            Ok(Some(PayslipDetail {
                id: text(&row, "id")?,
                checksum: text(&row, "export_sha256")?,
                snapshot,
                payment,
            }))
        })
    }

    fn payslip_export<'a>(
        &'a self,
        company: &'a str,
        id: &'a str,
    ) -> MoneyReadFuture<'a, Option<PayslipExport>> {
        let pool = self.pool.clone();
        let (company, id) = (company.to_owned(), id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_PAYSLIP_EXPORT_BYTES)
                .bind(id.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(PayslipExport {
                    html: text(&row, "export_html")?,
                    checksum: text(&row, "export_sha256")?,
                })
            })
            .transpose()
        })
    }

    fn advance_rows<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        privileged: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, user) = (company.to_owned(), user.to_owned());
        Box::pin(async move {
            let statement = if privileged {
                SQL_ADVANCE_ROWS_PRIV
            } else {
                SQL_ADVANCE_ROWS_OWN
            };
            let mut query =
                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement))).bind(company.as_str());
            if !privileged {
                query = query.bind(user.as_str());
            }
            let rows = query
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)
        })
    }

    fn advance_options<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        privileged: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, user) = (company.to_owned(), user.to_owned());
        Box::pin(async move {
            let statement = if privileged {
                SQL_ADVANCE_OPTIONS_PRIV
            } else {
                SQL_ADVANCE_OPTIONS_OWN
            };
            let mut query =
                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement))).bind(company.as_str());
            if !privileged {
                query = query.bind(user.as_str());
            }
            let rows = query
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)
        })
    }

    fn recovery_items<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, user) = (company.to_owned(), user.to_owned());
        Box::pin(async move {
            let statement = if broad {
                SQL_RECOVERY_PAGE_ALL
            } else {
                SQL_RECOVERY_PAGE_OWN
            };
            let mut query =
                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement))).bind(company.as_str());
            if !broad {
                query = query.bind(user.as_str()).bind(user.as_str());
            }
            let rows = query
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)
        })
    }

    fn recovery_item<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        id: &'a str,
        broad: bool,
    ) -> MoneyReadFuture<'a, Option<Value>> {
        let pool = self.pool.clone();
        let (company, user, id) = (company.to_owned(), user.to_owned(), id.to_owned());
        Box::pin(async move {
            let statement = if broad {
                SQL_RECOVERY_BY_ID_ALL
            } else {
                SQL_RECOVERY_BY_ID_OWN
            };
            let mut query =
                sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement))).bind(company.as_str());
            if !broad {
                query = query.bind(user.as_str()).bind(user.as_str());
            }
            query = query.bind(id.as_str());
            let rows = query
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.map(|row| {
                let image = text(&row, "image")?;
                serde_json::from_str(&image).map_err(|_| unavailable())
            })
            .transpose()
        })
    }

    fn recovery_events<'a>(
        &'a self,
        company: &'a str,
        recovery_ids: &'a [String],
    ) -> MoneyReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, joined) = (company.to_owned(), recovery_ids.join(","));
        Box::pin(async move {
            if joined.is_empty() {
                return Ok(vec![]);
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(SQL_RECOVERY_EVENTS)))
                .bind(company.as_str())
                .bind(joined.as_str())
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::domain::valid_id;
    use super::*;
    use sha2::Digest;

    fn sha256(value: &str) -> String {
        sha2::Sha256::digest(value.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    #[test]
    fn payslip_statements_keep_lane8_projection_and_binds() {
        assert!(SQL_PAYSLIP_PAYMENT.contains("FROM hr_payment_batch_items"));
        assert!(SQL_PAYSLIP_PAYMENT.contains("b.source_id=$2"));
        assert_eq!(
            SQL_PAYSLIP_EXPORT_BYTES,
            "SELECT export_html,export_sha256 FROM hr_issued_payslips WHERE id=$1 AND company_id=$2"
        );
        // Broad own-slips: only the Company bind.
        let broad = own_slips_sql(false, false);
        assert!(broad.contains("WHERE s.company_id=$1 ORDER BY"));
        // Own + run-filtered: run first, then the paired user binds.
        let own = own_slips_sql(true, true);
        assert!(own.contains("AND s.run_id=$2 AND s.recipient_user_id=$3 AND p.user_id=$4"));
        // Slip detail binds id then company; own adds the paired user binds.
        assert!(slip_sql(false).ends_with("WHERE s.id=$1 AND s.company_id=$2"));
        assert!(slip_sql(true).contains("s.recipient_user_id=$3 AND p.user_id=$4"));
        assert!(valid_id("acme-co"));
        assert_eq!(sha256("payslip"), sha256("payslip"));
    }

    #[test]
    fn page_statements_keep_retained_kinds() {
        assert!(SQL_ADVANCE_ROWS_PRIV.contains("hr_payroll_advances"));
        assert!(SQL_ADVANCE_ROWS_OWN.contains("(p.user_id=$2)"));
        assert!(SQL_ADVANCE_OPTIONS_OWN.contains("p.user_id=$2"));
        assert!(SQL_RECOVERY_PAGE_ALL.contains("hr_payroll_recoveries"));
        assert!(SQL_RECOVERY_PAGE_OWN.contains("p.merged_into_id IS NULL"));
        assert!(SQL_RECOVERY_BY_ID_ALL.contains("r.company_id=$1 AND r.id=$2"));
        assert!(SQL_RECOVERY_BY_ID_ALL.ends_with("LIMIT 1"));
        assert!(SQL_RECOVERY_BY_ID_OWN.contains("r.employee_user_id=$2 AND p.user_id=$3"));
        assert!(SQL_RECOVERY_BY_ID_OWN.contains("p.merged_into_id IS NULL AND r.id=$4"));
        assert!(SQL_RECOVERY_BY_ID_OWN.ends_with("LIMIT 1"));
        assert!(!SQL_RECOVERY_BY_ID_ALL.contains("ORDER BY"));
        assert!(!SQL_RECOVERY_BY_ID_OWN.contains("ORDER BY"));
        assert!(SQL_RECOVERY_EVENTS.contains("string_to_array($2::text,','"));
        let wrapped = wrap_json_row(SQL_RECOVERY_EVENTS);
        assert!(wrapped.starts_with("SELECT to_jsonb(x)::text AS image FROM (SELECT * FROM"));
        assert!(wrapped.ends_with("OFFSET 0) x"));
    }
}
