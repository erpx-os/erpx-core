//! PostgreSQL adapter for the Procurement work-queue reads.
//!
//! Executes the registered `RD_RFQ_WORK_ROWS` and
//! `RD_PROMISE_WORK_ROWS` owner plans ([`read_statement`]) on the
//! caller's already-open serializable Holding transaction through
//! [`PgNativeReadExecutor`] — the same statements (and the same
//! `[companyId, branchId, branchId, departmentId, departmentId]`
//! binds) the retained TypeScript `rfqWork`/`supplierPromiseWork`
//! ran through `nativeProcurementReadAll`. No SQL is duplicated
//! here: each plan is resolved from the owner registry by kind and
//! only executed; the executor's `to_jsonb` wrapping yields the
//! exact plan rows as JSON, which are then mapped onto the typed
//! work rows. The caller owns the transaction; this adapter never
//! commits. No purchase admission is inferred: composition
//! supplies the actor, the `supply.purchasing` facts and the
//! Holding transaction.

use crate::adapters::native_read_postgres::PgNativeReadExecutor;
use crate::adapters::native_read_sql::{RD_PROMISE_WORK_ROWS, RD_RFQ_WORK_ROWS, read_statement};
use crate::application::procurement_work::{
    ProcurementWorkFuture, RfqWorkRead, SupplierPromiseWorkRead,
};
use crate::domain::procurement_work::{
    ProcurementWorkActor, RfqWorkRow, SupplierPromiseWorkRow, source_invalid,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

/// The retained scope binds shared by both work reads:
/// `[companyId, branchId, branchId, departmentId, departmentId]`,
/// with `null` for an unscoped branch/department.
fn scoped_binds(actor: &ProcurementWorkActor) -> Vec<Value> {
    let branch = actor.branch_id.as_ref().map_or(Value::Null, |value| {
        Value::String(value.as_str().to_owned())
    });
    let department = actor.department_id.as_ref().map_or(Value::Null, |value| {
        Value::String(value.as_str().to_owned())
    });
    vec![
        Value::String(actor.company_id.as_str().to_owned()),
        branch.clone(),
        branch,
        department.clone(),
        department,
    ]
}

fn text(row: &Value, key: &str) -> Result<String, BusinessError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(source_invalid)
}

fn optional_text(row: &Value, key: &str) -> Result<Option<String>, BusinessError> {
    match row.get(key) {
        Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        _ => Err(source_invalid()),
    }
}

/// Integral JSON number within the safe-integer range. Counts and
/// `SUM`s arrive as JSON numbers; anything fractional, negative
/// beyond the validated fields, or beyond `2^53 - 1` fails closed.
fn integer(row: &Value, key: &str) -> Result<i64, BusinessError> {
    let number = row
        .get(key)
        .and_then(Value::as_number)
        .ok_or_else(source_invalid)?;
    if let Some(value) = number.as_i64() {
        return Ok(value);
    }
    if let Some(value) = number.as_u64() {
        return i64::try_from(value).map_err(|_| source_invalid());
    }
    let value = number.as_f64().ok_or_else(source_invalid)?;
    if !value.is_finite() || value.fract() != 0.0 || value.abs() > 9_007_199_254_740_991.0 {
        return Err(source_invalid());
    }
    Ok(value as i64)
}

fn map_rfq_row(row: &Value) -> Result<RfqWorkRow, BusinessError> {
    let source_ready = match integer(row, "source_ready")? {
        0 => false,
        1 => true,
        _ => return Err(source_invalid()),
    };
    let mapped = RfqWorkRow {
        id: text(row, "id")?,
        title: text(row, "title")?,
        demand_evidence: text(row, "demand_evidence")?,
        status: text(row, "status")?,
        updated_at: integer(row, "updated_at")?,
        needed_date: text(row, "needed_date")?,
        created_by: optional_text(row, "created_by")?,
        submitted_by: optional_text(row, "submitted_by")?,
        offer_recorder: optional_text(row, "offer_recorder")?,
        source_ready,
        eligible_count: integer(row, "eligible_count")?,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

fn map_promise_row(row: &Value) -> Result<SupplierPromiseWorkRow, BusinessError> {
    let mapped = SupplierPromiseWorkRow {
        id: text(row, "id")?,
        number: text(row, "number")?,
        updated_at: integer(row, "updated_at")?,
        due_date: text(row, "due_date")?,
        followup_date: text(row, "followup_date")?,
        outstanding_milli: integer(row, "outstanding")?,
        promised_milli: integer(row, "promised")?,
        candidates: integer(row, "candidates")?,
    };
    mapped.validate_source()?;
    Ok(mapped)
}

pub struct PgProcurementWork<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgProcurementWork<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn ready(&mut self) -> Result<(), Error> {
        if !self.connection.is_in_transaction() {
            return Err(PersistenceError::new("PROCUREMENT_WORK_TRANSACTION_REQUIRED").into());
        }
        if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *self.connection)
            .await?
            != "serializable"
        {
            return Err(PersistenceError::new("PROCUREMENT_WORK_SERIALIZABLE_REQUIRED").into());
        }
        Ok(())
    }

    /// Resolve the registered work plan by kind (never a caller
    /// statement) and execute it on this connection with the
    /// actor's scope binds.
    async fn fetch(
        &mut self,
        kind: &str,
        actor: &ProcurementWorkActor,
    ) -> Result<Vec<Value>, Error> {
        self.ready().await?;
        let statement = read_statement(kind).ok_or_else(source_invalid)?;
        if statement.bind_count != 5 {
            return Err(source_invalid().into());
        }
        PgNativeReadExecutor::new(&mut *self.connection)
            .execute(kind, scoped_binds(actor))
            .await
            .map_err(Error::from)
    }

    /// RFQ work rows in the plan's order (`needed_date`).
    pub async fn rfq_rows(
        &mut self,
        actor: &ProcurementWorkActor,
    ) -> Result<Vec<RfqWorkRow>, Error> {
        self.fetch(RD_RFQ_WORK_ROWS, actor)
            .await?
            .iter()
            .map(map_rfq_row)
            .collect::<Result<_, _>>()
            .map_err(Error::from)
    }

    /// Supplier-promise work rows in the plan's order
    /// (`due_date, id`).
    pub async fn promise_rows(
        &mut self,
        actor: &ProcurementWorkActor,
    ) -> Result<Vec<SupplierPromiseWorkRow>, Error> {
        self.fetch(RD_PROMISE_WORK_ROWS, actor)
            .await?
            .iter()
            .map(map_promise_row)
            .collect::<Result<_, _>>()
            .map_err(Error::from)
    }
}

impl RfqWorkRead for PgProcurementWork<'_> {
    fn rfq_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<RfqWorkRow>> {
        Box::pin(async move {
            match self.rfq_rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}

impl SupplierPromiseWorkRead for PgProcurementWork<'_> {
    fn promise_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<SupplierPromiseWorkRow>> {
        Box::pin(async move {
            match self.promise_rows(actor).await {
                Ok(rows) => Ok(rows),
                Err(PgTransactionError::Business(error)) => Err(error),
                Err(PgTransactionError::Persistence(_)) => Err(source_invalid()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::procurement_work::source_invalid as invalid;
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use serde_json::json;

    fn actor(branch: Option<&str>, department: Option<&str>) -> ProcurementWorkActor {
        ProcurementWorkActor {
            user_id: "manager".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: branch.map(|value| RecordId::new(value).unwrap()),
            department_id: department.map(|value| RecordId::new(value).unwrap()),
            permissions: vec!["commerce.read".into()],
            modules: vec!["procurement".into()],
            same_person_ids: Vec::new(),
            expires_at: i64::MAX,
        }
    }

    #[test]
    fn registry_pins_both_work_plans_verbatim() {
        let rfq = read_statement(RD_RFQ_WORK_ROWS).expect("rfq work plan");
        assert_eq!(rfq.kind, RD_RFQ_WORK_ROWS);
        assert_eq!(rfq.bind_count, 5);
        assert_eq!(rfq.scope, "holding");
        assert_eq!(rfq.sql.matches('?').count(), 5);
        assert!(rfq.sql.contains("o.recorded_by offer_recorder"));
        assert!(rfq.sql.contains("source_ready"));
        assert!(rfq.sql.contains("eligible_count"));
        assert!(rfq.sql.contains("r.status NOT IN ('ordered','cancelled')"));
        assert!(rfq.sql.contains("ORDER BY r.needed_date"));
        assert!(
            rfq.sql.contains(
                "iam_role_allows(candidate.role,candidate.company_id,'commerce.purchase')"
            )
        );

        let promise = read_statement(RD_PROMISE_WORK_ROWS).expect("promise work plan");
        assert_eq!(promise.kind, RD_PROMISE_WORK_ROWS);
        assert_eq!(promise.bind_count, 5);
        assert_eq!(promise.scope, "holding");
        assert_eq!(promise.sql.matches('?').count(), 5);
        assert!(promise.sql.contains("followup_date"));
        assert!(
            promise
                .sql
                .contains("o.state IN ('confirmed','partially_fulfilled')")
        );
        assert!(promise.sql.contains("ORDER BY o.due_date,o.id"));

        for statement in [rfq, promise] {
            for forbidden in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "RETURNING",
                ";",
                "FOR UPDATE",
            ] {
                assert!(
                    !statement.sql.contains(forbidden),
                    "work read must not mutate: {forbidden} in {}",
                    statement.kind
                );
            }
        }
    }

    #[test]
    fn scoped_binds_match_the_retained_scope_args() {
        assert_eq!(
            scoped_binds(&actor(Some("branch-1"), Some("dept-1"))),
            vec![
                Value::String("company".into()),
                Value::String("branch-1".into()),
                Value::String("branch-1".into()),
                Value::String("dept-1".into()),
                Value::String("dept-1".into()),
            ]
        );
        assert_eq!(
            scoped_binds(&actor(None, None)),
            vec![
                Value::String("company".into()),
                Value::Null,
                Value::Null,
                Value::Null,
                Value::Null,
            ]
        );
    }

    fn rfq_json() -> Value {
        json!({
            "id": "rfq-1",
            "title": "Steel brackets",
            "demand_evidence": "Production needs brackets",
            "status": "review",
            "updated_at": 100,
            "needed_date": "2026-09-06",
            "created_by": "owner",
            "submitted_by": "buyer",
            "offer_recorder": "recorder",
            "source_ready": 1,
            "eligible_count": 2
        })
    }

    #[test]
    fn rfq_rows_map_from_plan_json_and_fail_closed() {
        let row = map_rfq_row(&rfq_json()).unwrap();
        assert_eq!(row.id, "rfq-1");
        assert_eq!(row.status, "review");
        assert!(row.source_ready);
        assert_eq!(row.eligible_count, 2);
        assert_eq!(row.offer_recorder.as_deref(), Some("recorder"));

        let mut unready = rfq_json();
        unready["source_ready"] = json!(0);
        unready["submitted_by"] = Value::Null;
        unready["offer_recorder"] = Value::Null;
        let row = map_rfq_row(&unready).unwrap();
        assert!(!row.source_ready);
        assert_eq!(row.submitted_by, None);
        assert_eq!(row.offer_recorder, None);

        for mutation in [
            |row: &mut Value| row["source_ready"] = json!(2),
            |row: &mut Value| row["status"] = json!("ordered"),
            |row: &mut Value| row["eligible_count"] = json!(-1),
            |row: &mut Value| row["eligible_count"] = json!(1.5),
            |row: &mut Value| row["needed_date"] = json!("2026-02-30"),
        ] {
            let mut bad = rfq_json();
            mutation(&mut bad);
            assert_eq!(map_rfq_row(&bad), Err(invalid()));
        }
        let mut missing = rfq_json();
        missing.as_object_mut().unwrap().remove("title");
        assert_eq!(map_rfq_row(&missing), Err(invalid()));
    }

    fn promise_json() -> Value {
        json!({
            "id": "order-1",
            "number": "PO-100",
            "updated_at": 200,
            "due_date": "2026-09-05",
            "followup_date": "2026-09-08",
            "outstanding": 6000,
            "promised": 4000,
            "candidates": 3
        })
    }

    #[test]
    fn promise_rows_map_from_plan_json_and_fail_closed() {
        let row = map_promise_row(&promise_json()).unwrap();
        assert_eq!(row.outstanding_milli, 6_000);
        assert_eq!(row.promised_milli, 4_000);
        assert_eq!(row.candidates, 3);

        // SUM() numerics may serialize through JSON as floats.
        let mut numeric = promise_json();
        numeric["outstanding"] = json!(6000.0);
        assert_eq!(map_promise_row(&numeric).unwrap().outstanding_milli, 6_000);

        for mutation in [
            |row: &mut Value| row["promised"] = json!(-5),
            |row: &mut Value| row["candidates"] = json!("3"),
            |row: &mut Value| row["followup_date"] = json!("08/09/2026"),
            |row: &mut Value| row["updated_at"] = json!(9_007_199_254_740_992_u64),
        ] {
            let mut bad = promise_json();
            mutation(&mut bad);
            assert_eq!(map_promise_row(&bad), Err(invalid()));
        }
    }
}
