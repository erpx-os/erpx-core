//! PostgreSQL adapter for the Records employee-request purchase source.
//!
//! SQL is Records-owned: only `employee_requests` is selected, with
//! `FOR SHARE` so the retained row is fenced against concurrent writers
//! for the caller's unit. The exact retained selection (department
//! before branch before holding) is applied in SQL, in the same shape
//! as the Records context/registry reads. No authority is checked
//! here: `commerce.purchase` permission, workspace membership and the
//! Procurement-owned allocation/order-link facts remain caller duties.
//! The caller's serializable Holding transaction is required and no
//! commit is performed.
use crate::application::employee_request_attachment::prepare_employee_request_attachment_read;
use crate::application::employee_request_source::EmployeeRequestSourcePort;
use crate::domain::employee_request_attachment::EmployeeRequestAttachmentFacts;
use crate::domain::employee_request_source::{
    EmployeeRequestGuard, EmployeeRequestRow, EmployeeRequestScope, guard_for, require_current,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

const SCOPED_SELECT: &str = "SELECT id,company_id,branch_id,department_id,kind,category,state,version,\
 evidence_version,items_json,approval_json,title,currency,requester_user_id,created_by,\
 team_id,assignee_user_id,purchase_order_id,updated_at,needed_date,blocked_reason \
 FROM employee_requests \
 WHERE company_id=$1 AND id=$2 \
 AND (($4::text IS NOT NULL AND department_id=$4::text) \
   OR ($4::text IS NULL AND $3::text IS NOT NULL AND branch_id=$3::text) \
   OR ($3::text IS NULL AND $4::text IS NULL)) FOR SHARE";

/// Acquire the Records source locks before the first selected snapshot.
/// The union order against other owners is the composition root's duty;
/// this matches the retained TS lock sets
/// (`commerceOwnerRequestSourceReadLocks` and the Records/legal
/// employee-request lock pair).
pub async fn lock_employee_request_sources(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(
            PersistenceError::new("RECORDS_REQUEST_SOURCE_TRANSACTION_REQUIRED").into(),
        );
    }
    sqlx::query(
        "LOCK TABLE employee_requests, employee_request_events IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(connection)
    .await?;
    Ok(())
}

fn map_request(row: &sqlx::postgres::PgRow) -> Result<EmployeeRequestRow, sqlx::Error> {
    Ok(EmployeeRequestRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        department_id: row.try_get("department_id")?,
        kind: row.try_get("kind")?,
        category: row.try_get("category")?,
        state: row.try_get("state")?,
        version: row.try_get("version")?,
        evidence_version: row.try_get("evidence_version")?,
        items_json: row.try_get("items_json")?,
        approval_json: row.try_get("approval_json")?,
        title: row.try_get("title")?,
        currency: row.try_get("currency")?,
        requester_user_id: row.try_get("requester_user_id")?,
        created_by: row.try_get("created_by")?,
        team_id: row.try_get("team_id")?,
        assignee_user_id: row.try_get("assignee_user_id")?,
        purchase_order_id: row.try_get("purchase_order_id")?,
        updated_at: row.try_get("updated_at")?,
        needed_date: row.try_get("needed_date")?,
        blocked_reason: row.try_get("blocked_reason")?,
    })
}

pub struct PgEmployeeRequestSource<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgEmployeeRequestSource<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(
                PersistenceError::new("RECORDS_REQUEST_SOURCE_TRANSACTION_REQUIRED").into(),
            );
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(
                PersistenceError::new("RECORDS_REQUEST_SOURCE_SERIALIZABLE_REQUIRED").into(),
            );
        }
        Ok(())
    }

    async fn scoped_row(
        &mut self,
        scope: &EmployeeRequestScope,
        id: &str,
    ) -> Result<Option<EmployeeRequestRow>, Error> {
        let row = sqlx::query(SCOPED_SELECT)
            .bind(&scope.company_id)
            .bind(id)
            .bind(scope.branch_id.as_deref())
            .bind(scope.department_id.as_deref())
            .fetch_optional(&mut *self.connection)
            .await?;
        row.as_ref()
            .map(map_request)
            .transpose()
            .map_err(Into::into)
    }
}

impl EmployeeRequestSourcePort for PgEmployeeRequestSource<'_> {
    type Error = Error;
    type Witness = EmployeeRequestGuard;

    fn read_request(
        &mut self,
        scope: &EmployeeRequestScope,
        id: &str,
    ) -> impl Future<Output = Result<(EmployeeRequestRow, Self::Witness), Self::Error>> + Send {
        Box::pin(async move {
            self.ready().await?;
            let row = self.scoped_row(scope, id).await?.ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "REQUEST_NOT_FOUND",
                    "Request not found.",
                )
            })?;
            Ok((row.clone(), guard_for(&row)))
        })
    }

    fn require_current(
        &mut self,
        witness: &Self::Witness,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send {
        Box::pin(async move {
            self.ready().await?;
            let scope = EmployeeRequestScope {
                company_id: witness.company_id.clone(),
                branch_id: witness.branch_id.clone(),
                department_id: witness.department_id.clone(),
            };
            let row = self.scoped_row(&scope, &witness.id).await?.ok_or_else(|| {
                BusinessError::new(
                    erpx_platform_shared_server::public::FailureKind::NotFound,
                    "REQUEST_NOT_FOUND",
                    "Request not found.",
                )
            })?;
            require_current(witness, &row, &scope)?;
            Ok(())
        })
    }
}

/// Read the Records-owned facts a Files attachment-content authority needs
/// for one `employee_request` target, on the caller's already-open
/// connection. Reuses the retained scoped `FOR SHARE` source read and its
/// row validation; no SQL is duplicated here.
///
/// The caller connection must be in a SERIALIZABLE transaction (the scoped
/// read's `ready` fence), as in the retained source witness. `scope` is the
/// caller's selected-work scope (department before branch before holding);
/// a holding scope reads any row in the company. Missing, foreign and
/// out-of-selection rows fail with Business `REQUEST_NOT_FOUND` (NotFound);
/// a malformed retained row fails with Business `REQUEST_SOURCE_INVALID`;
/// a missing/non-serializable transaction fails with Persistence
/// `RECORDS_REQUEST_SOURCE_TRANSACTION_REQUIRED` /
/// `RECORDS_REQUEST_SOURCE_SERIALIZABLE_REQUIRED`.
///
/// Returned facts prove only the retained row shape and selected scope.
/// They do **not** prove request visibility (`requestAccess`: workspace/
/// service membership, team membership, approval pool, prior review),
/// approver eligibility, or same-person ownership; the composition
/// authority must apply those on this same connection before granting a
/// content read, and must feed the resulting `own`/`assigned` facts to the
/// pure upload-purpose decision. `facts.guard` is the evidence guard tuple
/// for revalidation via [`require_employee_request_attachment_current`].
pub async fn read_employee_request_attachment_facts(
    connection: &mut PgConnection,
    scope: &EmployeeRequestScope,
    id: &str,
) -> Result<EmployeeRequestAttachmentFacts, Error> {
    let mut port = PgEmployeeRequestSource::new(connection);
    let prepared = prepare_employee_request_attachment_read(&mut port, scope, id).await?;
    Ok(prepared.facts)
}

/// Revalidate `facts.guard` on the caller's connection after deferred
/// effects, before commit: the retained row must still match the exact
/// `(id, company, branch, department, version, state, evidence_version,
/// items_json)` tuple the facts were read under. Any drift (including an
/// evidence-version-only change) fails with Business `VERSION_CONFLICT`;
/// a row that left the guard's scope fails with `REQUEST_NOT_FOUND`.
pub async fn require_employee_request_attachment_current(
    connection: &mut PgConnection,
    facts: &EmployeeRequestAttachmentFacts,
) -> Result<(), Error> {
    let mut port = PgEmployeeRequestSource::new(connection);
    port.require_current(&facts.guard).await
}
