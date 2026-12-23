//! sqlx execution of the four People-owned Learning worker-startup
//! statements verbatim with `$n` binds (retired `?` renumbered): the
//! schema witness (`people_payroll_rd_project_worker_schema`), the
//! own-receipt history read (`people_payroll_rd_worker_startup_receipt`)
//! and the starter/placement proof inserts (the fixed
//! `people_learning_worker_starters` / `people_learning_worker_placements`
//! tables behind the collaboration native `people_worker_starter` /
//! `people_worker_placement` statements; server-chosen table, never a
//! caller value). Each executor runs on its own owner unit of work;
//! composition's engine port owns the surrounding authority, purchase,
//! replay/commit transaction and source-witness guards.

use super::application::{LearningWorkerStartupFuture, LearningWorkerStartupStorePort};
use super::domain::{invalid, unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

/// Schema witness, binds `[starterTable, placementTable]` (fixed
/// `people_learning_worker_starters`,
/// `people_learning_worker_placements` for the learn consumer).
pub const SQL_WORKER_STARTUP_SCHEMA: &str =
    "SELECT to_regclass($1) IS NOT NULL AND to_regclass($2) IS NOT NULL ready";
/// Own-receipt history read, binds `[key, operation, actorId, companyId]`.
pub const SQL_WORKER_STARTUP_RECEIPT: &str = "SELECT record_id,result_json,request_hash FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";
/// Starter proof insert, binds `[personId, companyId, accountId,
/// engagementId, key, proofJson, key, operation, personId]`.
pub const SQL_WORKER_STARTER_INSERT: &str = "INSERT INTO people_learning_worker_starters(person_id,company_id,account_id,engagement_id,command_id,request_hash,proof_json) SELECT $1,$2,$3,$4,$5,request_hash,$6::jsonb FROM command_receipts WHERE command_id=$7 AND operation=$8 AND record_id=$9 AND authority_json::jsonb->>'companyId'=$2 ON CONFLICT DO NOTHING";
/// Placement proof insert, binds `[caseId, companyId, personId,
/// engagementId, starterCommandId, key, proofJson, key, caseId]`.
pub const SQL_WORKER_PLACEMENT_INSERT: &str = "INSERT INTO people_learning_worker_placements(case_id,company_id,person_id,engagement_id,starter_command_id,command_id,request_hash,proof_json) SELECT $1,$2,$3,$4,$5,$6,request_hash,$7::jsonb FROM command_receipts WHERE command_id=$8 AND operation='people.lifecycle.submit' AND record_id=$9 AND authority_json::jsonb->>'companyId'=$2 ON CONFLICT DO NOTHING";

pub const ALL_STATEMENTS: [&str; 4] = [
    SQL_WORKER_STARTUP_SCHEMA,
    SQL_WORKER_STARTUP_RECEIPT,
    SQL_WORKER_STARTER_INSERT,
    SQL_WORKER_PLACEMENT_INSERT,
];

/// SHA-256 of each executed statement, pinned in the owner contract test.
pub const SQL_ORACLE_SHA256: [&str; 4] = [
    "0195174ef9b15317cd62bc716dc62e5904aae921c25ec422f7ea1def505938b8",
    "0173182213adc52ff5ea9213d0d942bb2b57220a4bd01b3cf5c57f9cbb1ea90a",
    "cc360d4fffca932eff8a47d5dd120764e4c5a0b77e6f25162a03b296babb8ad4",
    "80e4fc285cb8496d2a2e73279b17c4dab6f885a0189bd5cd2ab9157f1c687386",
];

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn bind_count(sql: &str) -> usize {
    let mut max = 0usize;
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i + 1 < bytes.len() {
        if bytes[i] == b'$' && bytes[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            let mut n = 0usize;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                n = n * 10 + usize::from(bytes[j] - b'0');
                j += 1;
            }
            max = max.max(n);
            i = j;
        } else {
            i += 1;
        }
    }
    max
}

fn text_at(binds: &[Value], index: usize) -> Option<String> {
    match binds.get(index) {
        Some(Value::String(value)) => Some(value.clone()),
        Some(Value::Number(number)) => number.as_i64().map(|v| v.to_string()),
        _ => None,
    }
}

pub struct PgLearningWorkerStartupStore {
    pool: DatabasePool,
}

impl PgLearningWorkerStartupStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LearningWorkerStartupStorePort for PgLearningWorkerStartupStore {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [Value],
    ) -> LearningWorkerStartupFuture<'a, u64> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let kind = ALL_STATEMENTS
            .iter()
            .position(|candidate| candidate == &statement)
            .filter(|_position| binds.len() == bind_count(statement))
            .map(|position| position + 1);
        let binds = binds.to_vec();
        Box::pin(async move {
            let Some(kind) = kind else {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Unknown worker-startup statement.",
                ));
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let binds = binds.clone();
                Box::pin(async move {
                    macro_rules! need {
                        ($value:expr) => {
                            $value.ok_or_else(|| {
                                PgTransactionError::Business(invalid(
                                    "VALIDATION_FAILED",
                                    "Invalid worker-startup bind.",
                                ))
                            })
                        };
                    }
                    let result: Result<u64, sqlx::Error> = match kind {
                        1 => sqlx::query_scalar::<_, bool>(SQL_WORKER_STARTUP_SCHEMA)
                            .bind(need!(text_at(&binds, 0))?)
                            .bind(need!(text_at(&binds, 1))?)
                            .fetch_one(&mut *connection)
                            .await
                            .map(u64::from),
                        2 => sqlx::query(SQL_WORKER_STARTUP_RECEIPT)
                            .bind(need!(text_at(&binds, 0))?)
                            .bind(need!(text_at(&binds, 1))?)
                            .bind(need!(text_at(&binds, 2))?)
                            .bind(need!(text_at(&binds, 3))?)
                            .fetch_optional(&mut *connection)
                            .await
                            .map(|row| u64::from(row.is_some())),
                        3 => sqlx::query(SQL_WORKER_STARTER_INSERT)
                            .bind(need!(text_at(&binds, 0))?)
                            .bind(need!(text_at(&binds, 1))?)
                            .bind(need!(text_at(&binds, 2))?)
                            .bind(need!(text_at(&binds, 3))?)
                            .bind(need!(text_at(&binds, 4))?)
                            .bind(need!(text_at(&binds, 5))?)
                            .bind(need!(text_at(&binds, 6))?)
                            .bind(need!(text_at(&binds, 7))?)
                            .bind(need!(text_at(&binds, 8))?)
                            .execute(&mut *connection)
                            .await
                            .map(|done| done.rows_affected()),
                        _ => sqlx::query(SQL_WORKER_PLACEMENT_INSERT)
                            .bind(need!(text_at(&binds, 0))?)
                            .bind(need!(text_at(&binds, 1))?)
                            .bind(need!(text_at(&binds, 2))?)
                            .bind(need!(text_at(&binds, 3))?)
                            .bind(need!(text_at(&binds, 4))?)
                            .bind(need!(text_at(&binds, 5))?)
                            .bind(need!(text_at(&binds, 6))?)
                            .bind(need!(text_at(&binds, 7))?)
                            .bind(need!(text_at(&binds, 8))?)
                            .execute(&mut *connection)
                            .await
                            .map(|done| done.rows_affected()),
                    };
                    result.map_err(|_| PgTransactionError::Business(unavailable()))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn statements_keep_owner_scope_and_shape() {
        assert!(
            SQL_WORKER_STARTUP_SCHEMA
                .contains("to_regclass($1) IS NOT NULL AND to_regclass($2) IS NOT NULL ready")
        );
        assert!(
            SQL_WORKER_STARTUP_RECEIPT.contains("command_id=$1 AND operation=$2 AND actor_id=$3")
        );
        assert!(SQL_WORKER_STARTUP_RECEIPT.contains("authority_json::jsonb->>'companyId'=$4"));
        assert!(SQL_WORKER_STARTER_INSERT.contains("INSERT INTO people_learning_worker_starters(person_id,company_id,account_id,engagement_id,command_id,request_hash,proof_json) SELECT $1,$2,$3,$4,$5,request_hash,$6::jsonb FROM command_receipts WHERE command_id=$7 AND operation=$8 AND record_id=$9 AND authority_json::jsonb->>'companyId'=$2 ON CONFLICT DO NOTHING"));
        assert!(SQL_WORKER_PLACEMENT_INSERT.contains("INSERT INTO people_learning_worker_placements(case_id,company_id,person_id,engagement_id,starter_command_id,command_id,request_hash,proof_json) SELECT $1,$2,$3,$4,$5,$6,request_hash,$7::jsonb FROM command_receipts WHERE command_id=$8 AND operation='people.lifecycle.submit' AND record_id=$9 AND authority_json::jsonb->>'companyId'=$2 ON CONFLICT DO NOTHING"));
        for sql in ALL_STATEMENTS {
            assert!(!sql.contains('?'));
        }
        assert_eq!(bind_count(SQL_WORKER_STARTUP_SCHEMA), 2);
        assert_eq!(bind_count(SQL_WORKER_STARTUP_RECEIPT), 4);
        assert_eq!(bind_count(SQL_WORKER_STARTER_INSERT), 9);
        assert_eq!(bind_count(SQL_WORKER_PLACEMENT_INSERT), 9);
    }

    #[test]
    fn proof_inserts_claim_once_per_tenant_receipt() {
        for sql in [SQL_WORKER_STARTER_INSERT, SQL_WORKER_PLACEMENT_INSERT] {
            assert!(sql.contains("authority_json::jsonb->>'companyId'=$2"), "{sql}");
            assert!(sql.ends_with("ON CONFLICT DO NOTHING"), "{sql}");
            assert_eq!(bind_count(sql), 9, "{sql}");
        }
        assert_eq!(u64::from(true), 1);
        assert_eq!(u64::from(false), 0);
    }

    #[test]
    fn sql_oracle_matches_the_owner_constants() {
        for (index, sql) in ALL_STATEMENTS.iter().enumerate() {
            let hex = sha2::Sha256::digest(sql.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            assert_eq!(hex, SQL_ORACLE_SHA256[index], "statement {index}");
        }
    }
}
