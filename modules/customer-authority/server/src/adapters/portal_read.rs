//! Bind a registered Customer Authority portal read plan on the caller's own
//! transaction. The adapter only maps caller scope facts onto the exact
//! registered SQL and its ordered bind positions. It never opens a connection,
//! commits, locks or changes a live TypeScript reader; authority stays with the
//! retained caller until G4 retires it. Dynamic fragments and the support
//! source lease are not bindable here.
use crate::public::portal_read::{self, BindField, ReadPlan, ScopeRequirement};
use erpx_platform_shared_server::public::BusinessError;

/// Scope facts the live caller already resolved from its session/context.
#[derive(Clone, Debug, Default)]
pub struct ReadScope<'a> {
    pub binding_id: Option<&'a str>,
    pub request_id: Option<&'a str>,
    /// A missing user id is a deliberate SQL NULL for staff threads.
    pub user_id: Option<&'a str>,
    pub email: Option<&'a str>,
    pub company_id: Option<&'a str>,
    /// Missing branch/department are deliberate SQL NULLs for work-scope predicates.
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
}

/// A plan ready for the caller to run on its existing SQL snapshot. `None` in
/// `binds` is a deliberate SQL NULL bind, never an omitted position.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundPlan {
    pub kind: &'static str,
    pub sql: &'static str,
    pub binds: Vec<Option<String>>,
}

fn scope_required(field: BindField) -> BusinessError {
    let message = match field {
        BindField::BindingId => "The portal read needs the customer binding id.",
        BindField::RequestId => "The portal read needs the support request id.",
        BindField::UserId => "The portal read needs the portal user id.",
        BindField::Email => "The portal read needs the verified customer email.",
        BindField::CompanyId => "The portal read needs the current Company.",
        BindField::BranchId => "The portal read needs the work-scope branch.",
        BindField::DepartmentId => "The portal read needs the work-scope department.",
    };
    BusinessError::invalid("CUSTOMER_AUTHORITY_READ_SCOPE_REQUIRED", message)
}

/// Whether a plan's declared scope requirement makes this field mandatory.
/// A nullable field (staff-thread user, work-scope branch/department) may
/// bind SQL NULL only on plans whose scope does not require it; on plans
/// that require it (the customer request-id and identity-exists reads) a
/// missing value is the scope error, never a silent NULL bind.
fn scope_requires(scope: ScopeRequirement, field: BindField) -> bool {
    match field {
        BindField::BindingId => scope.binding,
        BindField::RequestId => scope.request,
        BindField::UserId => scope.user,
        BindField::Email => scope.email,
        BindField::CompanyId => scope.company,
        BindField::BranchId => scope.branch,
        BindField::DepartmentId => scope.department,
    }
}

fn bind_value(field: BindField, scope: &ReadScope<'_>) -> Option<String> {
    match field {
        BindField::BindingId => scope.binding_id.map(str::to_owned),
        BindField::RequestId => scope.request_id.map(str::to_owned),
        BindField::UserId => scope.user_id.map(str::to_owned),
        BindField::Email => scope.email.map(str::to_owned),
        BindField::CompanyId => scope.company_id.map(str::to_owned),
        BindField::BranchId => scope.branch_id.map(str::to_owned),
        BindField::DepartmentId => scope.department_id.map(str::to_owned),
    }
}

/// Executable PostgreSQL form of a registered plan: each `?` bind position
/// becomes the next `$n`, in wire order, so a native adapter derives its
/// statement from the one registry instead of carrying a second literal.
/// Fragments, source leases and unknown kinds have no executable form.
pub fn pg_sql(kind: &str) -> Option<String> {
    let plan = portal_read::plan(kind)?;
    let mut sql = String::with_capacity(plan.sql.len() + plan.binds.len() * 2);
    let mut index = 0usize;
    for ch in plan.sql.chars() {
        if ch == '?' {
            index += 1;
            sql.push('$');
            sql.push_str(&index.to_string());
        } else {
            sql.push(ch);
        }
    }
    Some(sql)
}

/// `kind` must be an owner data-read plan; fragments and source leases are
/// rejected. A nullable field with no scope value is bound as SQL NULL,
/// unless the plan's scope requirement makes that field mandatory, in
/// which case the missing value is a scope error.
pub fn bind(kind: &str, scope: &ReadScope<'_>) -> Result<BoundPlan, BusinessError> {
    let plan: &'static ReadPlan = portal_read::plan(kind).ok_or_else(portal_read::invalid)?;
    let mut binds = Vec::with_capacity(plan.binds.len());
    for &field in plan.binds {
        match bind_value(field, scope) {
            Some(value) => binds.push(Some(value)),
            None if field.nullable() && !scope_requires(plan.scope, field) => binds.push(None),
            None => return Err(scope_required(field)),
        }
    }
    Ok(BoundPlan {
        kind: plan.kind,
        sql: plan.sql,
        binds,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::portal_read as kinds;

    fn full_scope<'a>() -> ReadScope<'a> {
        ReadScope {
            binding_id: Some("binding-1"),
            request_id: Some("request-1"),
            user_id: Some("customer"),
            email: Some("customer@example.invalid"),
            company_id: Some("company"),
            branch_id: Some("branch"),
            department_id: Some("department"),
        }
    }

    #[test]
    fn every_registered_kind_binds_without_losing_its_plan() {
        for kind in kinds::kinds() {
            let bound = bind(kind, &full_scope()).expect("bindable plan");
            let plan = kinds::plan(kind).unwrap();
            assert_eq!(bound.kind, kind);
            assert_eq!(bound.sql, plan.sql);
            assert_eq!(bound.binds.len(), bound.sql.matches('?').count(), "{kind}");
        }
    }

    #[test]
    fn ordered_binds_match_the_retained_call_sites() {
        let response = bind(kinds::RD_SUPPORT_LATEST_RESPONSE, &full_scope()).unwrap();
        assert_eq!(response.binds, vec![Some("request-1".to_owned())]);
        let threads = bind(kinds::RD_SUPPORT_THREADS, &full_scope()).unwrap();
        assert_eq!(
            threads.binds,
            vec![
                Some("binding-1".to_owned()),
                Some("customer".to_owned()),
                Some("customer".to_owned()),
            ]
        );
        let staff = bind(kinds::RD_SUPPORT_STAFF_BINDING, &full_scope()).unwrap();
        assert_eq!(
            staff.binds,
            vec![
                Some("binding-1".to_owned()),
                Some("company".to_owned()),
                Some("branch".to_owned()),
                Some("branch".to_owned()),
                Some("department".to_owned()),
                Some("department".to_owned()),
            ]
        );
        let lock = bind(kinds::RD_BINDING_LOCK, &full_scope()).unwrap();
        assert_eq!(
            lock.binds,
            vec![
                Some("binding-1".to_owned()),
                Some("customer@example.invalid".to_owned()),
            ]
        );
    }

    #[test]
    fn staff_threads_bind_null_user_and_null_work_scope() {
        let threads = bind(
            kinds::RD_SUPPORT_THREADS,
            &ReadScope {
                binding_id: Some("binding-1"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(
            threads.binds,
            vec![Some("binding-1".to_owned()), None, None],
            "staff threads bind the fixed binding id and SQL NULL for the user filter"
        );
        let staff = bind(
            kinds::RD_SUPPORT_STAFF_BINDING,
            &ReadScope {
                binding_id: Some("binding-1"),
                company_id: Some("company"),
                ..ReadScope::default()
            },
        )
        .unwrap();
        assert_eq!(
            staff.binds,
            vec![
                Some("binding-1".to_owned()),
                Some("company".to_owned()),
                None,
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn required_scope_and_unknown_kind_are_validation_errors() {
        assert_eq!(
            bind("bogus.read", &full_scope()).unwrap_err().code,
            "CUSTOMER_AUTHORITY_READ_PLAN_INVALID"
        );
        assert_eq!(
            bind(kinds::RD_SUPPORT_LATEST_RESPONSE, &ReadScope::default())
                .unwrap_err()
                .code,
            "CUSTOMER_AUTHORITY_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            bind(kinds::RD_BINDING_LOCK, &ReadScope::default())
                .unwrap_err()
                .code,
            "CUSTOMER_AUTHORITY_READ_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn mandatory_user_is_a_scope_error_where_staff_threads_allow_null() {
        // The customer request-id and identity-exists plans declare a
        // mandatory user in their scope, so a missing user must error
        // rather than bind SQL NULL -- unlike staff threads above, whose
        // scope does not require the user and which bind NULL.
        let binding_only = ReadScope {
            binding_id: Some("binding-1"),
            ..ReadScope::default()
        };
        assert_eq!(
            bind(kinds::RD_SUPPORT_REQUEST_ID, &binding_only)
                .unwrap_err()
                .code,
            "CUSTOMER_AUTHORITY_READ_SCOPE_REQUIRED",
            "request-id plan requires the verified portal user"
        );
        let binding_email = ReadScope {
            email: Some("customer@example.invalid"),
            ..binding_only
        };
        assert_eq!(
            bind(kinds::RD_BINDING_IDENTITY_EXISTS, &binding_email)
                .unwrap_err()
                .code,
            "CUSTOMER_AUTHORITY_READ_SCOPE_REQUIRED",
            "identity-exists plan requires the verified portal user"
        );
        // With the mandatory user present both plans bind in wire order.
        let with_user = ReadScope {
            user_id: Some("customer"),
            ..binding_email
        };
        assert_eq!(
            bind(kinds::RD_SUPPORT_REQUEST_ID, &with_user)
                .unwrap()
                .binds,
            vec![Some("binding-1".to_owned()), Some("customer".to_owned())]
        );
        assert_eq!(
            bind(kinds::RD_BINDING_IDENTITY_EXISTS, &with_user)
                .unwrap()
                .binds,
            vec![
                Some("binding-1".to_owned()),
                Some("customer".to_owned()),
                Some("customer@example.invalid".to_owned()),
            ]
        );
    }

    #[test]
    fn pg_form_numbers_every_bind_in_wire_order() {
        for kind in kinds::kinds() {
            let plan = kinds::plan(kind).unwrap();
            let sql = pg_sql(kind).unwrap_or_else(|| panic!("{kind}"));
            assert!(!sql.contains('?'), "{kind}");
            for index in 1..=plan.binds.len() {
                assert_eq!(
                    sql.matches(&format!("${index}")).count(),
                    1,
                    "{kind} ${index}"
                );
            }
            assert_eq!(sql.matches('$').count(), plan.binds.len(), "{kind}");
        }
        let threads = pg_sql(kinds::RD_SUPPORT_THREADS).unwrap();
        assert!(
            threads.contains("($2::text IS NULL OR request.user_id=$3)"),
            "{threads}"
        );
        assert_eq!(
            pg_sql(kinds::RD_BINDING_IDENTITY_EXISTS).unwrap(),
            "SELECT 1 FROM customer_access_identities WHERE binding_id=$1 AND user_id=$2 AND email=$3"
        );
        assert!(pg_sql("bogus.read").is_none());
        for name in kinds::fragments() {
            assert!(pg_sql(name).is_none(), "{name}");
        }
        for entry in kinds::LOCKS {
            assert!(pg_sql(entry.name).is_none(), "{}", entry.name);
        }
    }

    #[test]
    fn fragments_and_source_leases_are_not_bindable_read_plans() {
        for name in kinds::fragments() {
            assert_eq!(
                bind(name, &full_scope()).unwrap_err().code,
                "CUSTOMER_AUTHORITY_READ_PLAN_INVALID"
            );
        }
        for entry in kinds::LOCKS {
            assert_eq!(
                bind(entry.name, &full_scope()).unwrap_err().code,
                "CUSTOMER_AUTHORITY_READ_PLAN_INVALID"
            );
        }
    }
}
