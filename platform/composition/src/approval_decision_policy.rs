use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_organization_server::public::sql_for as organization_sql_for;
use erpx_people_payroll_server::public::native_command::guard_statement as pp_guard;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::approval_decision_guards::{
    ApprovalDecisionGuardConditions, ApprovalDecisionGuardPort,
};
use serde_json::Value;
use sqlx::PgConnection;

pub(crate) struct OwnerPolicy;

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "APPROVAL_DECISION_GUARD_UNAVAILABLE",
        message,
    )
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn identity_condition(kind: &str, values: &[Value]) -> Result<String, BusinessError> {
    identity_plan(kind, values)
        .map(|planned| planned.sql.to_owned())
        .map_err(|_| unavailable("The approval decision guard conditions are unavailable."))
}

fn organization_condition(kind: &str) -> Result<String, BusinessError> {
    organization_sql_for(kind, &[])
        .ok_or_else(|| unavailable("The approval decision guard conditions are unavailable."))
}

fn pp_condition(kind: &str) -> Result<String, BusinessError> {
    pp_guard(kind)
        .map(|guard| guard.condition.to_owned())
        .ok_or_else(|| unavailable("The approval decision guard conditions are unavailable."))
}

fn conditions(company_id: &str) -> Result<ApprovalDecisionGuardConditions, BusinessError> {
    if company_id.trim().is_empty() || company_id.chars().count() > 200 {
        return Err(unavailable(
            "The approval decision guard conditions are unavailable.",
        ));
    }
    Ok(ApprovalDecisionGuardConditions {
        override_authority: identity_condition(
            "pc_approval_override_authority",
            &[
                text(company_id),
                text(company_id),
                text(company_id),
                Value::Null,
                Value::Null,
            ],
        )?,
        appointed_policy: organization_condition("org_guard_appointed_policy_person")?,
        appointed_hr: organization_condition("org_guard_appointed_policy_authority")?,
        active_role: identity_condition(
            "pc_active_decision_role_guard",
            &[text(company_id), text(company_id)],
        )?,
        reporting_chain: pp_condition("pp_guard_expense_approval_chain")?,
        expense_preparer: pp_condition("pp_guard_expense_preparer_separation")?,
        expense_separation: pp_condition("pp_guard_expense_separation")?,
        expense_role: identity_condition(
            "pc_assignment_workflow_approver",
            &[
                text(company_id),
                text(company_id),
                text(company_id),
                Value::Number(0.into()),
                Value::Number(0.into()),
                Value::Null,
                Value::Null,
            ],
        )?,
        organization_condition: organization_condition("org_guard_organization_graph")?,
    })
}

fn dollar_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0usize;
    let mut in_single = false;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().expect("escaped quote"));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

impl ApprovalDecisionGuardPort for OwnerPolicy {
    fn decision_conditions<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalDecisionGuardConditions, BusinessError> {
        Box::pin(async move { conditions(company_id).map_err(PgTransactionError::Business) })
    }

    fn organization_snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, String, BusinessError> {
        Box::pin(async move {
            if company_id.trim().is_empty() || company_id.chars().count() > 200 {
                return Err(unavailable("The organization snapshot is unavailable.").into());
            }
            let values = vec![text(company_id); 5];
            let statement = organization_sql_for("org_read_organization_graph", &values)
                .ok_or_else(|| unavailable("The organization snapshot is unavailable."))?;
            let sql = dollar_binds(&statement);
            let snapshot = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .bind(company_id)
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable("The organization snapshot is unavailable."))?;
            Ok(snapshot)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn binds(condition: &str) -> usize {
        condition.matches('?').count()
    }

    #[test]
    fn conditions_are_owner_predicates_with_retained_arities() {
        let found = conditions("company").expect("owner conditions");
        assert_eq!(binds(&found.override_authority), 5);
        assert_eq!(binds(&found.appointed_policy), 5);
        assert_eq!(binds(&found.appointed_hr), 3);
        assert_eq!(binds(&found.active_role), 2);
        assert_eq!(binds(&found.reporting_chain), 5);
        assert_eq!(binds(&found.expense_preparer), 4);
        assert_eq!(binds(&found.expense_separation), 6);
        assert_eq!(binds(&found.expense_role), 7);
        assert_eq!(binds(&found.organization_condition), 6);
        for condition in [
            &found.override_authority,
            &found.appointed_policy,
            &found.appointed_hr,
            &found.active_role,
            &found.reporting_chain,
            &found.expense_preparer,
            &found.expense_separation,
            &found.expense_role,
        ] {
            assert!(condition.contains("EXISTS"), "{condition}");
        }
        assert!(found.organization_condition.contains("jsonb_build_object"));
    }

    #[test]
    fn invalid_company_refuses_conditions() {
        let error = conditions("").expect_err("empty company must refuse");
        assert_eq!(error.code, "APPROVAL_DECISION_GUARD_UNAVAILABLE");
    }

    #[test]
    fn dollar_binds_number_placeholders_outside_literals() {
        assert_eq!(
            dollar_binds("SELECT '?' WHERE a=? AND b=?"),
            "SELECT '?' WHERE a=$1 AND b=$2"
        );
    }
}
