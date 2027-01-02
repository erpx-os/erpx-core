//! Single attachment-authorization dispatcher assembly.
//!
//! Composition implements [`AttachmentDispatcherPorts`] once
//! (each accessor delegating to the owning crate's registered
//! descriptor/facts read on the caller's Holding connection) and
//! calls [`authorize_attachment_target`] at the one dispatch site.
//! Post-scope purchase witnesses stay composition duties after a
//! scope returns (see the application module docs).

pub use crate::adapters::attachment_dispatcher::{
    AttachmentDispatcherPorts, authorize_attachment_target,
};
pub use crate::application::attachment_dispatcher::{
    AttachmentDispatchActor, DispatchedAttachmentScope,
};

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::portal_attachment_authority::UnavailableFacts;
    use crate::public::current_attachment_actor::CurrentAssignmentFactsPort;
    use crate::application::portal_collaboration_policy::{
        PortalBindingQuery,
    };
use crate::public::portal_collaboration_policy::{PortalBindingFactsPort};
    use crate::domain::current_attachment_actor::{
        AttachmentActorView, CurrentAssignmentFacts, effective_attachment_actor,
    };
    use crate::domain::quality_hold_policy::Operation;
    use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
    use erpx_platform_shared_server::public::{BusinessError, FailureKind};
    use sqlx::PgConnection;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct FakeCurrent {
        row: Option<CurrentAssignmentFacts>,
        calls: Arc<Mutex<usize>>,
    }

    impl CurrentAssignmentFactsPort for FakeCurrent {
        fn read_current_assignment<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _actor: &'a AttachmentActorView,
            _now: i64,
        ) -> PgWorkFuture<'a, Option<CurrentAssignmentFacts>, BusinessError> {
            *self.calls.lock().unwrap() += 1;
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    struct FakeBinding;

    impl PortalBindingFactsPort for FakeBinding {
        fn read_portal_binding<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _query: &'a PortalBindingQuery,
        ) -> PgWorkFuture<
            'a,
            Option<crate::domain::portal_collaboration_policy::PortalBindingFacts>,
            BusinessError,
        > {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakePorts {
        current: FakeCurrent,
        binding: FakeBinding,
        support: crate::public::support_ticket_policy::UnresolvedSupportTicketFacts,
        unavailable: UnavailableFacts,
    }

    macro_rules! unavailable_port {
        ($assoc:ident, $name:ident) => {
            type $assoc = UnavailableFacts;
            fn $name(&self) -> &Self::$assoc {
                &self.unavailable
            }
        };
    }

    impl AttachmentDispatcherPorts for FakePorts {
        type CurrentAssignment = FakeCurrent;
        type PortalBinding = FakeBinding;
        fn current_assignment(&self) -> &Self::CurrentAssignment {
            &self.current
        }
        fn portal_binding(&self) -> &Self::PortalBinding {
            &self.binding
        }
        unavailable_port!(PortalSocial, portal_social);
        unavailable_port!(PortalIncident, portal_incident);
        unavailable_port!(SensitivePeoplePayroll, sensitive_people_payroll);
        unavailable_port!(SensitiveTalent, sensitive_talent);
        unavailable_port!(SensitiveLearning, sensitive_learning);
        unavailable_port!(SensitiveBenefits, sensitive_benefits);
        unavailable_port!(SensitiveEvaluation, sensitive_evaluation);
        unavailable_port!(Finance, finance);
        unavailable_port!(FinancePos, finance_pos);
        unavailable_port!(FinancePms, finance_pms);
        unavailable_port!(FinanceOvertime, finance_overtime);
        unavailable_port!(FinanceTimeEntry, finance_time_entry);
        unavailable_port!(FinanceOrganization, finance_organization);
        unavailable_port!(FinanceIam, finance_iam);
        unavailable_port!(FinanceRelease, finance_release);
        unavailable_port!(FinanceProvision, finance_provision);
        unavailable_port!(FinanceProvisioning, finance_provisioning);
        unavailable_port!(RemainingTransfer, remaining_transfer);
        unavailable_port!(RemainingModuleScoped, remaining_module_scoped);
        unavailable_port!(RemainingCommerce, remaining_commerce);
        unavailable_port!(RemainingBillMatch, remaining_bill_match);
        unavailable_port!(RemainingQualitySpec, remaining_quality_spec);
        unavailable_port!(RemainingEcommerce, remaining_ecommerce);
        unavailable_port!(RemainingMarketing, remaining_marketing);
        unavailable_port!(RemainingManufacturing, remaining_manufacturing);
        unavailable_port!(Messaging, messaging);
        unavailable_port!(Legal, legal);
        unavailable_port!(Leave, leave);
        unavailable_port!(PosProduct, pos_product);
        unavailable_port!(Delivery, delivery);
        unavailable_port!(PurchaseReceipt, purchase_receipt);
        unavailable_port!(Fulfillment, fulfillment);
        unavailable_port!(PurchaseOrderReceipt, purchase_order_receipt);
        unavailable_port!(Quality, quality);
        unavailable_port!(Transit, transit);
        unavailable_port!(Product, product);
        unavailable_port!(Project, project);
        unavailable_port!(CrmAccount, crm_account);
        unavailable_port!(CrmOpportunity, crm_opportunity);
        unavailable_port!(Marketing, marketing);
        type Support = crate::public::support_ticket_policy::UnresolvedSupportTicketFacts;
        fn support(&self) -> &Self::Support {
            &self.support
        }
        unavailable_port!(Employee, employee);
        unavailable_port!(ExpenseClaim, expense_claim);
        unavailable_port!(ExpensePayment, expense_payment);
        unavailable_port!(InvoicePayment, invoice_payment);
        unavailable_port!(StaffTask, staff_task);
        unavailable_port!(Social, social);
        unavailable_port!(Brand, brand);
        unavailable_port!(Asset, asset);
        unavailable_port!(Records, records);
        unavailable_port!(Generic, generic);
    }

    fn fake_ports(row: Option<CurrentAssignmentFacts>) -> (FakePorts, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0));
        (
            FakePorts {
                current: FakeCurrent {
                    row,
                    calls: Arc::clone(&calls),
                },
                binding: FakeBinding,
                support: crate::public::support_ticket_policy::UnresolvedSupportTicketFacts,
                unavailable: UnavailableFacts,
            },
            calls,
        )
    }

    fn actor() -> AttachmentDispatchActor {
        AttachmentDispatchActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            assignment_id: "a1".into(),
            role: "employee".into(),
            email: "user@example.com".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            permissions: vec!["records.read".into(), "quality.read".into()],
            modules: vec!["finance".into()],
            holding_id: "holding".into(),
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: vec!["user-1".into()],
            session_id: "session-1".into(),
            branch_slug: None,
            department_slug: None,
            expires_at: 9_999_999_999_999,
        }
    }

    fn current() -> CurrentAssignmentFacts {
        CurrentAssignmentFacts {
            permissions: vec!["records.read".into()],
            assigned_modules: vec!["finance".into()],
            role_permissions: Vec::new(),
        }
    }

    #[test]
    fn public_dispatch_contract_keeps_application_types_and_intersects_actor() {
        let public_actor = actor();
        let application_actor: crate::application::attachment_dispatcher::AttachmentDispatchActor =
            public_actor.clone();
        assert_eq!(application_actor.permissions, public_actor.permissions);
        assert_eq!(application_actor.modules, public_actor.modules);
        let public_scope = DispatchedAttachmentScope {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            version: 1,
            editable: false,
        };
        let application_scope: crate::application::attachment_dispatcher::DispatchedAttachmentScope =
            public_scope;
        assert_eq!(application_scope.version, 1);
        let view = AttachmentActorView {
            user_id: public_actor.user_id.clone(),
            company_id: public_actor.company_id.clone(),
            assignment_id: public_actor.assignment_id.clone(),
            role: public_actor.role.clone(),
            branch_id: public_actor.branch_id.clone(),
            department_id: public_actor.department_id.clone(),
            permissions: public_actor.permissions.clone(),
            modules: public_actor.modules.clone(),
        };
        let effective = effective_attachment_actor(
            &view,
            "asset",
            "asset-1",
            Some(&current()),
            &["records.read", "commerce.read", "quality.read"],
            &["commerce".to_owned(), "inventory".to_owned()],
        )
        .unwrap();
        assert_eq!(effective.permissions, ["records.read"]);
        assert!(effective.modules.is_empty());
        let mut synthetic = view.clone();
        synthetic.role = "external_customer".into();
        synthetic.assignment_id = "customer-portal:other".into();
        let error = effective_attachment_actor(
            &synthetic,
            "customer_access_binding",
            "binding-1",
            None,
            &[],
            &[],
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
    }

    #[tokio::test]
    async fn public_dispatch_refuses_invalid_targets_before_family_ports_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let catalogue = &["records.read", "quality.read", "commerce.read"];
            let role_modules = &["finance".to_owned()];
            let (ports, calls) = fake_ports(None);
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor(),
                "field_service_visit",
                "site_photo",
                "visit-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FIELD_FILES_NATIVE_REQUIRED");
                    assert_eq!(error.kind, FailureKind::Unavailable);
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert_eq!(*calls.lock().unwrap(), 0);
            for target_type in ["field_service_visit ", "FIELD_SERVICE_VISIT"] {
                let error = authorize_attachment_target(
                    &mut connection,
                    &ports,
                    &actor(),
                    target_type,
                    "site_photo",
                    "visit-1",
                    Operation::Read,
                    1,
                    catalogue,
                    role_modules,
                )
                .await
                .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                    }
                    PgTransactionError::Persistence(_) => panic!("business refusal expected"),
                }
            }
            assert_eq!(*calls.lock().unwrap(), 2);
            let (ports, calls) = fake_ports(Some(current()));
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor(),
                "unknown_kind",
                "purpose",
                "x-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_UNSUPPORTED");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert_eq!(*calls.lock().unwrap(), 1);
            let (ports, calls) = fake_ports(None);
            let error = authorize_attachment_target(
                &mut connection,
                &ports,
                &actor(),
                "asset",
                "manual",
                "asset-1",
                Operation::Read,
                1,
                catalogue,
                role_modules,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "ATTACHMENT_TARGET_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business refusal expected"),
            }
            assert_eq!(*calls.lock().unwrap(), 1);
        })
        .await;
    }
}
