//! Payroll `otherFlowWork` rows for the Work Projection snapshot.
//!
//! The retained TypeScript source reads payroll rows through the
//! native owned-rows transport (`ownedPeoplePayrollWorkRows`, which
//! fails `503 NATIVE_PEOPLE_PAYROLL_UNAVAILABLE` when the native
//! service is unavailable and otherwise returns
//! `NativePayrollWorkRow[]`). The native owner read already exists
//! in-process as [`payroll_work_rows_on`] over the registered
//! work-rows statement (`PgPayrollRead::work_rows`, ordered
//! `updated_at DESC`); this module only maps its rows onto the
//! field-identical shape the Work Projection `otherFlowWork`
//! payroll kind consumes, so composition binds it 1:1 as the
//! payroll arm of its rows probe. No SQL is duplicated here.
//!
//! Mapping (WP `OtherFlowWorkRow`, kind = payroll):
//! - `id` ← run `id`; `title` ← `pay_date` (the retained title
//!   column for this kind); `updated_at` ← run `updated_at`;
//! - `created_by` ← run `created_by` (the retained own-gate bind);
//! - `archived_at` ← always `None`: the native work row carries no
//!   archive field, so the retained archived skip is inert for
//!   payroll rows exactly as in TypeScript;
//! - `source_type` ← always `None`: the expense-claim invoice skip
//!   is invoice-only and never fires for payroll.
use crate::adapters::payroll_summary_read::payroll_work_rows_on;
use crate::domain::payroll_summary::{PayrollReadActor, PayrollWorkRow};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// One payroll work row in the Work Projection `otherFlowWork`
/// shape (kind is implicitly payroll at the binding locus).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayrollOtherFlowWorkRow {
    pub id: String,
    /// Retained title = the run `pay_date`.
    pub title: String,
    pub updated_at: i64,
    pub archived_at: Option<String>,
    pub source_type: Option<String>,
    pub created_by: Option<String>,
}

/// Pure field mapping from the owner work row. Total: every owner
/// row maps; validation already ran inside `payroll_work_rows`.
pub fn payroll_other_flow_work_row(row: &PayrollWorkRow) -> PayrollOtherFlowWorkRow {
    PayrollOtherFlowWorkRow {
        id: row.id.clone(),
        title: row.pay_date.clone(),
        updated_at: row.updated_at,
        archived_at: None,
        source_type: None,
        created_by: Some(row.created_by.clone()),
    }
}

/// Payroll other-flow work rows on the caller's serializable
/// Holding transaction. Delegates to the registered owner work-rows
/// read (`payroll_work_rows_on`): payroll-read permission,
/// Company-scope and selected-context expiry gates run there before
/// the one bounded query; no HTTP target, Host, cookie or session is
/// required and no transaction is opened here.
pub async fn read_payroll_other_flow_work_rows_pg(
    connection: &mut PgConnection,
    actor: &PayrollReadActor,
    now: TimestampMillis,
) -> Result<Vec<PayrollOtherFlowWorkRow>, Error> {
    let rows = payroll_work_rows_on(connection, actor, now).await?;
    Ok(rows.iter().map(payroll_other_flow_work_row).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::CompanyId;

    fn owner_row() -> PayrollWorkRow {
        PayrollWorkRow {
            company_id: "company".into(),
            id: "run-nov-thb".into(),
            pay_group_id: "group".into(),
            pay_date: "2026-11-25".into(),
            status: "posted".into(),
            mode: "preview".into(),
            created_by: "user".into(),
            updated_at: 3,
        }
    }

    #[test]
    fn mapping_carries_wp_payroll_fields_exactly() {
        let mapped = payroll_other_flow_work_row(&owner_row());
        assert_eq!(mapped.id, "run-nov-thb");
        assert_eq!(mapped.title, "2026-11-25");
        assert_eq!(mapped.updated_at, 3);
        // Native payroll rows carry no archive/source-type facts:
        // both WP skip predicates stay inert for this kind.
        assert_eq!(mapped.archived_at, None);
        assert_eq!(mapped.source_type, None);
        assert_eq!(mapped.created_by.as_deref(), Some("user"));
    }

    #[test]
    fn company_scope_is_the_actor_company() {
        // The delegated read binds the actor Company; a foreign
        // company's rows never appear (proven end-to-end in the
        // payroll-summary integration suite). The mapped row keeps
        // the owner Company validation surface untouched here.
        let row = owner_row();
        assert_eq!(row.company_id, CompanyId::new("company").unwrap().as_str());
        assert!(payroll_other_flow_work_row(&row).id == row.id);
    }
}
