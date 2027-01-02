//! Pg binding for the runtime-mutation authority (TS
//! `adapters/runtime-mutation-authority.ts` `runtimeMutationRepository`):
//! `lock` is the native Legal lock plan `LEGAL_LOCK_FILES_ADVISORY` (TS
//! `runNativeLegalLock`), `pending_owner` is the Files owner's
//! `runtimePreservationFileSources(db).pendingOwner` (`RD_FILES_ORPHAN_PRESENT`
//! gate, then `RD_FILES_ORPHAN_PENDING`), and `held` is the native Legal read
//! `LEGAL_RD_RUNTIME_MUTATION_HELD` bound `[key, key, key, key, key]` (TS
//! `nativeLegalReadFirst`). No SQL is composed here: lock and held statements
//! resolve through the owner's JSON plans, orphan statements through the
//! Files owner's `files_wave1b::sql` registry.
//!
//! Every primitive executes on the caller's already-open unit, so the
//! advisory lock still covers the caller's transaction, exactly as the TS
//! bridge did. Sequencing (lock, pending-owner probes, hold probes) and the
//! refusal codes live in `application::assert_mutation`.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row, ValueRef};

use crate::adapters::native_lock_plan::{
    LEGAL_LOCK_FILES_ADVISORY, legal_lock_plan_bind_count, legal_lock_plan_sql,
};
use crate::adapters::native_read_plan::{LEGAL_RD_RUNTIME_MUTATION_HELD, plan_legal_read};
use crate::application::runtime_preservation_authority::{
    RuntimePreservationMutationFacts, assert_mutation,
};

type Error = PgTransactionError<BusinessError>;

/// Files orphan-preservation registry kinds (TS `nativeFilesRead` kinds in
/// `modules/files/.../runtime-preservation-sources.ts`); the statements
/// themselves stay owned by the Files registry behind `files_wave1b::sql`.
const ORPHAN_PRESENT_KIND: &str = "RD_FILES_ORPHAN_PRESENT";
const ORPHAN_PENDING_KIND: &str = "RD_FILES_ORPHAN_PENDING";

fn invalid() -> Error {
    BusinessError::invalid(
        "LEGAL_READ_PLAN_INVALID",
        "Use one bounded native Legal read plan.",
    )
    .into()
}

/// Renumber the owner plan's `?` placeholders to Postgres `$n` (same local
/// renumbering as `legal_item_attachment_read`).
fn positional(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Pg mutation-authority facts on the caller's connection (TS
/// `runtimeMutationRepository(db)`).
pub struct PgRuntimeMutationAuthority<'c> {
    c: &'c mut PgConnection,
}
impl<'c> PgRuntimeMutationAuthority<'c> {
    pub fn new(c: &'c mut PgConnection) -> Self {
        Self { c }
    }
}
impl RuntimePreservationMutationFacts for PgRuntimeMutationAuthority<'_> {
    type Error = Error;

    async fn lock(&mut self) -> Result<(), Error> {
        let sql = legal_lock_plan_sql(LEGAL_LOCK_FILES_ADVISORY).ok_or_else(invalid)?;
        if legal_lock_plan_bind_count(LEGAL_LOCK_FILES_ADVISORY) != Some(0) {
            return Err(invalid());
        }
        sqlx::query(sql).execute(&mut *self.c).await?;
        Ok(())
    }

    async fn pending_owner(&mut self, key: &str) -> Result<bool, Error> {
        let present_sql = erpx_files_server::public::files_wave1b::sql(ORPHAN_PRESENT_KIND)
            .ok_or_else(invalid)?;
        let row = sqlx::query(present_sql).fetch_one(&mut *self.c).await?;
        // TS: `if (!present?.present) return false` — a NULL `to_regclass`
        // means the orphan-preservation table is absent, so no owner can pend.
        if row.try_get_raw(0)?.is_null() {
            return Ok(false);
        }
        let pending_sql = erpx_files_server::public::files_wave1b::sql(ORPHAN_PENDING_KIND)
            .ok_or_else(invalid)?;
        let row = sqlx::query(pending_sql)
            .bind(key)
            .fetch_optional(&mut *self.c)
            .await?;
        Ok(row.is_some())
    }

    async fn held(&mut self, key: &str) -> Result<bool, Error> {
        let values = vec![json!(key); 5];
        let planned =
            plan_legal_read(LEGAL_RD_RUNTIME_MUTATION_HELD, &values).map_err(Error::Business)?;
        let sql = positional(&planned.sql);
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for value in &planned.values {
            query = match value {
                Value::String(text) => query.bind(text.as_str()),
                Value::Null => query.bind(Option::<String>::None),
                Value::Number(number) => query.bind(number.as_i64().unwrap_or_default()),
                _ => return Err(invalid()),
            };
        }
        let row = query.fetch_optional(&mut *self.c).await?;
        Ok(row.is_some())
    }
}

/// Assert ordinary storage mutation for `keys` on the caller's unit: the Pg
/// entry for TS `runtimeMutationAuthority(db).assertMutation(keys)`
/// (`adapters/runtime-mutation-authority.ts`,
/// `public/runtime-mutation-authority.ts`).
pub async fn assert_runtime_mutation(c: &mut PgConnection, keys: &[String]) -> Result<(), Error> {
    assert_mutation(&mut PgRuntimeMutationAuthority::new(c), keys).await
}

/// Dispatch kind for the composition `legal-destruction-dispatch` entry
/// (`dispatch_once_file`): the runtime-mutation assertion, sibling to the
/// `legal_rd_runtime_preservation` validate dispatch. TS storage callers
/// (local filesystem protection, messaging-upload rollback) reach it through
/// the fail-closed native client; there is no TypeScript assertion fallback.
pub const LEGAL_RD_RUNTIME_MUTATION: &str = "legal_rd_runtime_mutation";

/// Dispatch handler for `LEGAL_RD_RUNTIME_MUTATION`: assert ordinary storage
/// mutation for `keys` on the caller's already-open unit. Composition opens
/// the serializable unit and commits or rolls back around this call, exactly
/// as `dispatch_legal_destruction_validate` does for `assert_destruction`;
/// the advisory lock therefore still covers the dispatch unit.
pub async fn dispatch_legal_runtime_mutation(
    c: &mut PgConnection,
    keys: &[String],
) -> Result<(), Error> {
    assert_runtime_mutation(c, keys).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::legal_read_plan_sql;

    #[test]
    fn lock_primitive_is_the_files_advisory_plan() {
        assert_eq!(
            legal_lock_plan_sql(LEGAL_LOCK_FILES_ADVISORY),
            Some("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
        );
        assert_eq!(
            legal_lock_plan_bind_count(LEGAL_LOCK_FILES_ADVISORY),
            Some(0)
        );
    }

    #[test]
    fn held_primitive_plans_five_key_binds() {
        let values = vec![json!("legal/co1/item1/original"); 5];
        let planned = plan_legal_read(LEGAL_RD_RUNTIME_MUTATION_HELD, &values).expect("held plan");
        assert_eq!(
            planned.sql,
            legal_read_plan_sql(LEGAL_RD_RUNTIME_MUTATION_HELD).unwrap()
        );
        assert_eq!(planned.values.len(), 5);
        let sql = positional(&planned.sql);
        assert!(!sql.contains('?'));
        assert!(sql.contains("$1") && sql.contains("$5"));
    }

    #[test]
    fn pending_owner_primitives_are_the_files_orphan_registry() {
        assert_eq!(
            erpx_files_server::public::files_wave1b::sql(ORPHAN_PRESENT_KIND),
            Some("SELECT to_regclass('attachment_orphan_preservations')::text present")
        );
        let pending =
            erpx_files_server::public::files_wave1b::sql(ORPHAN_PENDING_KIND).expect("pending");
        assert!(pending.contains("p.object_key=$1"));
    }
}
