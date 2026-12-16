//! Collaboration-owned monthly AI usage predicate used by the guided-intake
//! `assistant-quota` guard. The count text is the retained `social_ai_usage`
//! monthly projection; no other owner's allowance or usage is authored here.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;

pub type GuidedIntakeQuotaError = PgTransactionError<BusinessError>;

/// Exact retained predicate fragment: company/month-bound `count(*)`.
pub const ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL: &str =
    "(SELECT count(*) FROM social_ai_usage WHERE company_id=$1 AND month=$2)";

/// DB-backed count of one Company's Social AI usage for one UTC month.
pub const SOCIAL_MONTHLY_USAGE_COUNT_SQL: &str =
    "SELECT count(*)::bigint FROM social_ai_usage WHERE company_id=$1 AND month=$2";

/// One owner-authored assertion effect. `sql` is the boolean predicate and
/// `values` are its positional binds, in the order used by the retained guard.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct CollaborationMonthlyQuotaStatement {
    pub key: String,
    pub label: &'static str,
    pub sql: String,
    pub values: Vec<Value>,
}

impl CollaborationMonthlyQuotaStatement {
    /// Values for a `wf_native_command_assertions_3` write: command id, step,
    /// binds, then the owner-authored condition as the final value.
    pub fn into_assertion_values(self) -> Vec<Value> {
        let mut values = vec![json!(self.key), json!(self.label)];
        values.extend(self.values);
        values.push(json!(self.sql));
        values
    }
}

/// Render the Collaboration share of the `assistant-quota` guard. The caller
/// combines it with the other owners' predicates inside the same command unit.
pub fn collaboration_monthly_quota_guard(
    key: &str,
    company_id: &str,
    month: &str,
) -> CollaborationMonthlyQuotaStatement {
    CollaborationMonthlyQuotaStatement {
        key: key.to_owned(),
        label: "assistant-quota",
        sql: ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL.to_owned(),
        values: vec![json!(company_id), json!(month)],
    }
}

/// Evaluate the same monthly count directly on the caller's connection.
pub async fn collaboration_monthly_usage_count(
    connection: &mut PgConnection,
    company_id: &str,
    month: &str,
) -> Result<i64, GuidedIntakeQuotaError> {
    Ok(sqlx::query_scalar(SOCIAL_MONTHLY_USAGE_COUNT_SQL)
        .bind(company_id)
        .bind(month)
        .fetch_one(&mut *connection)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guard_keeps_retained_predicate_and_bind_order() {
        let statement = collaboration_monthly_quota_guard("key:guard", "company", "2026-11");
        assert_eq!(statement.label, "assistant-quota");
        assert_eq!(statement.sql, ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL);
        assert_eq!(statement.values, vec![json!("company"), json!("2026-11")]);
        assert_eq!(
            statement.clone().into_assertion_values(),
            vec![
                json!("key:guard"),
                json!("assistant-quota"),
                json!("company"),
                json!("2026-11"),
                json!(ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL),
            ]
        );
    }

    #[test]
    fn count_sql_is_month_bound() {
        assert_eq!(
            SOCIAL_MONTHLY_USAGE_COUNT_SQL,
            "SELECT count(*)::bigint FROM social_ai_usage WHERE company_id=$1 AND month=$2"
        );
    }

    #[test]
    fn predicate_fragment_matches_the_retained_registry_arm() {
        // The retained TS `guard4` delegate staged the native
        // `ag_guard_guided_intake_quota` registry SQL; its Social arm is
        // this fragment with `?` binds at positions 3-4 of the 9-bind
        // guard. Standalone, the same arm renumbers to `$1`/`$2`.
        const REGISTRY: &str =
            include_str!("../../../../agent/server/src/adapters/native_read_sql.rs");
        let retained_arm = "(SELECT count(*) FROM social_ai_usage WHERE company_id=? AND month=?)";
        assert!(REGISTRY.contains(retained_arm));
        assert_eq!(
            ASSISTANT_QUOTA_MONTHLY_PREDICATE_SQL,
            retained_arm
                .replace("company_id=?", "company_id=$1")
                .replace("month=?", "month=$2")
        );
    }

    #[test]
    fn wire_shape_and_verbatim_binds_are_pinned() {
        let statement = collaboration_monthly_quota_guard("key:guard", "company ", "2026-11");
        assert_eq!(
            serde_json::to_string(&statement).unwrap(),
            r#"{"key":"key:guard","label":"assistant-quota","sql":"(SELECT count(*) FROM social_ai_usage WHERE company_id=$1 AND month=$2)","values":["company ","2026-11"]}"#
        );
        // Binds pass through verbatim, as the retained `guard4` delegate
        // forwarded company/month unchanged.
        assert_eq!(statement.values, vec![json!("company "), json!("2026-11")]);
    }
}
