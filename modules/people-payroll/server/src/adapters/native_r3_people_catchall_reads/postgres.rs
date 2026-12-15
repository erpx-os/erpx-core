//! sqlx execution for the catch-all queue/templates reads.
//!
//! Queue statement: the Rust-owned talent plan
//! `talent_rd_hire_handoff_queue` (`modules/talent/server/src/adapters/
//! native_talent_read_sql.rs`), `?` renumbered to `$1`, executed on the
//! holding pool like the retained `nativeTalentPlan` call. Templates
//! statement: the Rust-owned `people_payroll_rd_holding_templates_adopted`
//! plan (`native_read_sql.rs`), explicit columns + `definition::text` as
//! in the landed hr-settings `PgTemplates` port.

use super::application::{CatchallFuture, HireQueueRead, TemplatesRead};
use super::domain::{
    CatchallActor, QueueRow, TemplateRow, TemplatesData, unavailable, valid_id,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;

/// `talent_rd_hire_handoff_queue` with the Company bind renumbered.
pub const SQL_QUEUE: &str = "SELECT h.*,o.application_id,o.currency,o.base_amount_minor,o.start_date,o.version offer_version,c.legal_name,c.version candidate_version,c.status candidate_status,r.job_title,x.id receipt_id,x.person_id,x.engagement_id FROM talent_hire_handoffs h JOIN talent_offers o ON o.id=h.offer_id JOIN talent_candidates c ON c.id=h.candidate_id JOIN talent_applications a ON a.id=o.application_id JOIN talent_requisitions r ON r.id=a.requisition_id LEFT JOIN talent_hire_consumption_receipts x ON x.handoff_id=h.id WHERE h.company_id=$1 ORDER BY h.created_at,h.id";

/// `people_payroll_rd_holding_templates_adopted`, explicit columns.
pub const SQL_TEMPLATES: &str = "SELECT t.id,t.name,t.version,t.definition::text definition_text,a.template_version adopted_version FROM people_holding_templates t LEFT JOIN people_template_adoptions a ON a.template_id=t.id AND a.company_id=$1 WHERE t.holding_id=$2 ORDER BY t.name";

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column).map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn queue_row(row: &sqlx::postgres::PgRow) -> Result<QueueRow, BusinessError> {
    Ok(QueueRow {
        id: text(row, "id")?,
        offer_id: text(row, "offer_id")?,
        company_id: text(row, "company_id")?,
        branch_id: text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        candidate_id: text(row, "candidate_id")?,
        source_offer_version: integer(row, "source_offer_version")?,
        status: text(row, "status")?,
        created_at: integer(row, "created_at")?,
        application_id: text(row, "application_id")?,
        currency: text(row, "currency")?,
        base_amount_minor: integer(row, "base_amount_minor")?,
        start_date: text(row, "start_date")?,
        offer_version: integer(row, "offer_version")?,
        legal_name: text(row, "legal_name")?,
        candidate_version: integer(row, "candidate_version")?,
        candidate_status: text(row, "candidate_status")?,
        job_title: text(row, "job_title")?,
        receipt_id: optional_text(row, "receipt_id")?,
        person_id: optional_text(row, "person_id")?,
        engagement_id: optional_text(row, "engagement_id")?,
    })
}

fn parse_definition(row: &sqlx::postgres::PgRow) -> Result<serde_json::Value, BusinessError> {
    let raw: Option<String> = row.try_get("definition_text").map_err(|_| unavailable())?;
    match raw {
        None => Ok(serde_json::Value::Null),
        Some(text) => serde_json::from_str(&text).map_err(|_| unavailable()),
    }
}

/// One Pg reader implementing both catch-all read ports on one pool.
pub struct PgCatchallReads {
    pool: DatabasePool,
}

impl PgCatchallReads {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl HireQueueRead for PgCatchallReads {
    fn queue<'a>(&'a self, actor: &'a CatchallActor) -> CatchallFuture<'a, Vec<QueueRow>> {
        let company = actor.company_id.clone();
        Box::pin(async move {
            if !valid_id(&company) {
                return Err(super::domain::invalid());
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_QUEUE))
                .bind(&company)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(queue_row).collect()
        })
    }
}

impl TemplatesRead for PgCatchallReads {
    fn templates<'a>(
        &'a self,
        actor: &'a CatchallActor,
        holding_id: &'a str,
    ) -> CatchallFuture<'a, TemplatesData> {
        let company = actor.company_id.clone();
        let holding = holding_id.to_owned();
        let can_publish = actor.has("iam.roles.manage");
        let can_adopt = actor.has("organization.manage");
        Box::pin(async move {
            if !valid_id(&company) || !valid_id(&holding) {
                return Err(super::domain::invalid());
            }
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_TEMPLATES))
                .bind(&company)
                .bind(&holding)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut templates = Vec::with_capacity(rows.len());
            for row in &rows {
                templates.push(TemplateRow {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                    version: integer(row, "version")?,
                    definition: parse_definition(row)?,
                    adopted_version: row
                        .try_get::<Option<i64>, _>("adopted_version")
                        .map_err(|_| unavailable())?,
                });
            }
            Ok(TemplatesData {
                templates,
                can_publish,
                can_adopt,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_QUEUE.contains("FROM talent_hire_handoffs h"));
        assert!(SQL_QUEUE.contains("LEFT JOIN talent_hire_consumption_receipts x"));
        assert!(SQL_QUEUE.ends_with("WHERE h.company_id=$1 ORDER BY h.created_at,h.id"));
        assert!(SQL_TEMPLATES.contains("FROM people_holding_templates t"));
        assert!(SQL_TEMPLATES.ends_with("WHERE t.holding_id=$2 ORDER BY t.name"));
    }

    #[test]
    fn statement_digests_are_pinned() {
        let digest = |sql: &str| {
            sha2::Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(
            digest(SQL_QUEUE),
            "6a5ac1b8c912e0c358dea4df9fea5fb3b08357dd3cebfff560c9c0b72d742adc"
        );
        assert_eq!(
            digest(SQL_TEMPLATES),
            "bfc01c54d719b0ea4badcd46822a7ff4a9fdb379b72340063bd0d35345d7ae73"
        );
    }
}
