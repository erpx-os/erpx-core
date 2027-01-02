use erpx_identity_access_server::public::control_read_plan::plan as identity_plan;
use erpx_organization_server::public::sql_for as organization_sql_for;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::approval_open_guards::{
    ApprovalGuardConditions, ApprovalOpenGuardPort,
};
use serde_json::Value;
use sqlx::PgConnection;

pub(crate) struct OwnerPolicy;

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "APPROVAL_OPEN_GUARD_UNAVAILABLE",
        message,
    )
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn identity_condition(kind: &str, values: &[Value]) -> Result<String, BusinessError> {
    identity_plan(kind, values)
        .map(|planned| planned.sql.to_owned())
        .map_err(|_| unavailable("The approval open guard conditions are unavailable."))
}

fn organization_condition(kind: &str) -> Result<String, BusinessError> {
    organization_sql_for(kind, &[])
        .ok_or_else(|| unavailable("The approval open guard conditions are unavailable."))
}

fn conditions(company_id: &str) -> Result<ApprovalGuardConditions, BusinessError> {
    if company_id.trim().is_empty() || company_id.chars().count() > 200 {
        return Err(unavailable(
            "The approval open guard conditions are unavailable.",
        ));
    }
    Ok(ApprovalGuardConditions {
        staff: identity_condition(
            "pc_staff_person_assignment_guard",
            &[
                text(company_id),
                text(company_id),
                text(company_id),
                text(company_id),
                Value::Number(0.into()),
                Value::Number(0.into()),
            ],
        )?,
        role: identity_condition(
            "pc_approval_scoped_role",
            &[
                text(company_id),
                text(company_id),
                text(company_id),
                Value::Number(0.into()),
                Value::Number(0.into()),
                text(company_id),
                Value::Null,
                Value::Null,
            ],
        )?,
        appointed: Some(organization_condition("org_guard_appointed_hr_seat")?),
    })
}

impl ApprovalOpenGuardPort for OwnerPolicy {
    fn guard_conditions<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, ApprovalGuardConditions, BusinessError> {
        Box::pin(async move { conditions(company_id).map_err(PgTransactionError::Business) })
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
        assert_eq!(binds(&found.staff), 6);
        assert_eq!(binds(&found.role), 8);
        let appointed = found.appointed.expect("appointed condition");
        assert_eq!(binds(&appointed), 3);
        assert!(found.staff.contains("iam_same_person"), "{}", found.staff);
        assert!(found.staff.contains("hr_people"), "{}", found.staff);
        assert!(found.role.contains("iam_role_allows"), "{}", found.role);
        assert!(appointed.contains("authority_seats"), "{appointed}");
        assert!(appointed.contains("iam_same_person"), "{appointed}");
    }

    #[test]
    fn invalid_company_refuses_conditions() {
        for company in ["", "   "] {
            let error = conditions(company).expect_err("invalid company must refuse");
            assert_eq!(error.code, "APPROVAL_OPEN_GUARD_UNAVAILABLE");
        }
        let long = "c".repeat(201);
        let error = conditions(&long).expect_err("oversized company must refuse");
        assert_eq!(error.code, "APPROVAL_OPEN_GUARD_UNAVAILABLE");
    }
}
