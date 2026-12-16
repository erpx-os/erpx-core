//! Records-owned employee-request work facts on the shared source port.
//! No transaction, storage or authority is here: the caller binds the
//! retained scoped source read to its serializable Holding unit, runs
//! `requestAccess` visibility there, and applies the pure presentation
//! mapper in `domain::employee_request_work`.
use crate::application::employee_request_source::{
    EmployeeRequestSourcePort, prepare_employee_request_source,
};
use crate::domain::employee_request_source::EmployeeRequestScope;
use crate::domain::employee_request_work::EmployeeRequestWorkFacts;

/// Read the retained work-projection facts for one employee request
/// through the caller's source port (validated id, selected-work scope
/// and row shape, exactly as the purchase-source witness). Missing,
/// foreign and out-of-selection rows fail as `REQUEST_NOT_FOUND`;
/// visibility (`requestAccess`) is not decided here.
pub async fn prepare_employee_request_work_facts<P: EmployeeRequestSourcePort>(
    port: &mut P,
    scope: &EmployeeRequestScope,
    id: &str,
) -> Result<EmployeeRequestWorkFacts, P::Error> {
    let prepared = prepare_employee_request_source(port, scope, id).await?;
    Ok(EmployeeRequestWorkFacts::from_row(&prepared.request))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::employee_request_source::{
        EmployeeRequestGuard, EmployeeRequestRow, guard_for,
    };
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};
    use std::future::Future;
    use std::pin::Pin;

    fn test_row() -> EmployeeRequestRow {
        EmployeeRequestRow {
            id: "request-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            kind: "service".into(),
            category: "it".into(),
            state: "queued".into(),
            version: 2,
            evidence_version: 1,
            items_json: "[]".into(),
            approval_json: "{\"decision\":\"approved\"}".into(),
            title: "Laptop help".into(),
            currency: "".into(),
            requester_user_id: "requester".into(),
            created_by: "creator".into(),
            team_id: Some("team-1".into()),
            assignee_user_id: Some("handler".into()),
            purchase_order_id: None,
            updated_at: 1234,
            needed_date: Some("2026-11-10".into()),
            blocked_reason: Some("No handler".into()),
        }
    }

    fn test_scope() -> EmployeeRequestScope {
        EmployeeRequestScope {
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
        }
    }

    struct FakePort {
        row: Option<EmployeeRequestRow>,
        read_calls: usize,
    }

    impl EmployeeRequestSourcePort for FakePort {
        type Error = BusinessError;
        type Witness = EmployeeRequestGuard;

        #[allow(refining_impl_trait)]
        fn read_request(
            &mut self,
            _scope: &EmployeeRequestScope,
            _id: &str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<(EmployeeRequestRow, Self::Witness), Self::Error>>
                    + Send
                    + '_,
            >,
        > {
            self.read_calls += 1;
            let row = self.row.clone();
            Box::pin(async move {
                row.map(|row| (row.clone(), guard_for(&row)))
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::NotFound,
                            "REQUEST_NOT_FOUND",
                            "Request not found.",
                        )
                    })
            })
        }

        #[allow(refining_impl_trait)]
        fn require_current(
            &mut self,
            _witness: &Self::Witness,
        ) -> Pin<Box<dyn Future<Output = Result<(), Self::Error>> + Send + '_>> {
            Box::pin(async move { Ok(()) })
        }
    }

    #[tokio::test]
    async fn prepare_returns_the_retained_work_facts() {
        let mut port = FakePort {
            row: Some(test_row()),
            read_calls: 0,
        };
        let facts = prepare_employee_request_work_facts(&mut port, &test_scope(), "request-1")
            .await
            .unwrap();
        assert_eq!(facts.id, "request-1");
        assert_eq!(facts.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(facts.department_id.as_deref(), Some("dept-1"));
        assert_eq!(facts.kind, "service");
        assert_eq!(facts.state, "queued");
        assert_eq!(facts.title, "Laptop help");
        assert_eq!(facts.needed_date.as_deref(), Some("2026-11-10"));
        assert_eq!(facts.blocked_reason.as_deref(), Some("No handler"));
        assert_eq!(facts.updated_at, 1234);
        assert_eq!(facts.team_id.as_deref(), Some("team-1"));
        assert_eq!(facts.assignee_user_id.as_deref(), Some("handler"));
        assert_eq!(port.read_calls, 1);
    }

    #[tokio::test]
    async fn prepare_denies_missing_foreign_and_invalid_without_trusting_the_port() {
        let mut missing = FakePort {
            row: None,
            read_calls: 0,
        };
        assert_eq!(
            prepare_employee_request_work_facts(&mut missing, &test_scope(), "request-1")
                .await
                .unwrap_err()
                .code,
            "REQUEST_NOT_FOUND"
        );

        let mut foreign_row = test_row();
        foreign_row.company_id = "foreign".into();
        let mut foreign = FakePort {
            row: Some(foreign_row),
            read_calls: 0,
        };
        assert_eq!(
            prepare_employee_request_work_facts(&mut foreign, &test_scope(), "request-1")
                .await
                .unwrap_err()
                .code,
            "REQUEST_NOT_FOUND"
        );

        let mut invalid = FakePort {
            row: Some(test_row()),
            read_calls: 0,
        };
        assert!(
            prepare_employee_request_work_facts(&mut invalid, &test_scope(), "")
                .await
                .is_err()
        );
        assert_eq!(invalid.read_calls, 0);
    }
}
