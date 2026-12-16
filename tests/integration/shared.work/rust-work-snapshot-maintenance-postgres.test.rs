//! Native Work Projection snapshot composition on real owner public reads.
//!
//! This proves the snapshot adapter composes the Maintenance and
//! Organization owner reads on the caller's retained serializable Holding
//! transaction. Sources without a native owner read remain explicitly
//! unavailable and are not replaced with empty results.
#![allow(dead_code)]
#[path = "../../support/rust-effective-authority.rs"]
mod auth;
#[path = "../../support/maintenance/parts-facts.rs"]
mod facts;
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use auth::*;
use erpx_finance_server::public::other_flow_work::{
    FinanceOtherFlowWorkActor, read_journal_other_flow_work_rows_pg,
};
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
};
use erpx_identity_access_server::public::work_context::HoldingWorkspaceRequest;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use erpx_work_projection_server::public::other_flow_work::{
    OtherFlowKind, OtherFlowResolved, OtherFlowWorkRow,
};
use erpx_work_projection_server::public::work_card_availability::WorkQueue;
use erpx_work_projection_server::public::work_snapshot_read::{
    DomainWorkProbe, WorkSnapshotOptions, read_native_work_snapshot,
    read_native_work_snapshot_with_domain_probe, read_native_work_snapshot_with_options,
};
use erpx_workflow_server::public::flow_work::{EnrichedFlowFact, EnrichedPrimary};
use sqlx::PgConnection;

#[derive(Clone, Copy)]
struct ReadSources;
impl HoldingWorkSourcePreparation for ReadSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

fn read_request() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "records.read".into(),
        module: Some("maintenance".into()),
        destination: "assets/maintenance".into(),
        api: false,
    }
}

fn input() -> HoldingWorkspaceRequest {
    let mut request = auth::input();
    request.mutation = false;
    request
}

async fn seed(pool: &DatabasePool) {
    facts::seed_work(pool).await;
    sqlx::raw_sql(
        "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
         VALUES('*','custom_native_authority',4,'[\"records.read\",\"records.write\",\"records.review\",\"module.maintenance.read\",\"module.organization.read\",\"module.support.read\",\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
         UPDATE iam_roles SET published_revision=4 WHERE id='custom_native_authority';\
         UPDATE assignments SET modules_json='[\"maintenance\",\"organization\"]',valid_from=0,valid_until=9999999999999 WHERE id='grant';\
         INSERT INTO organization_node_changes(id,company_id,action,node_kind,slug,display_name,state,version,requested_by,reason,created_at,updated_at) VALUES('change-1','company','create','branch','newbranch','New Branch','submitted',1,'other','Synthetic change',0,0);\
         INSERT INTO company_business_acceptance(company_id,status,version,requested_by,reviewed_by,requested_at,reviewed_at,reason,review_reason,updated_at) VALUES('company','submitted',2,'other',NULL,100,NULL,'Readiness reviewed',NULL,100);\
         INSERT INTO maintenance_work_events(id,work_order_id,version,action,actor_id,reason,status,owner_id,scheduled_at,downtime_started_at,downtime_ended_at,created_at) \
         VALUES('work-event-1','work',1,'create','user','Synthetic work opened','in_progress','user',NULL,NULL,NULL,0);\
         INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,department_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,lead_days,created_by,edited_by,created_at,updated_at) \
         VALUES('plan','company','branch',NULL,'asset','Synthetic preventive plan','normal','user',30,'Asia/Bangkok','2026-11-10T09:00','2026-11-10T09:00',1800000000000,7,'user','user',0,0);\
         INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at) \
         SELECT 'plan-event-1',id,version,'create','user','Synthetic plan created',to_jsonb(p),0 FROM maintenance_preventive_plans p WHERE id='plan'",
    )
    .execute(pool.raw())
    .await
    .unwrap();
}

#[tokio::test]
async fn composes_real_owner_reads_and_reports_unavailable_sources() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            let now = clock.now();
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        Box::pin(async move {
                            let snapshot =
                                read_native_work_snapshot(connection, current, now).await?;
                            let maintenance = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "maintenance:work")
                                .expect("maintenance work item");
                            assert_eq!(maintenance.kind, "maintenance_work");
                            assert_eq!(maintenance.queue, WorkQueue::Todo);
                            assert_eq!(maintenance.can_act, Some(true));
                            assert_eq!(maintenance.relationships, vec!["assigned".to_owned()]);
                            assert_eq!(maintenance.href, "/maintenance/work");
                            assert!(
                                snapshot
                                    .items
                                    .iter()
                                    .any(|item| item.id == "maintenance_plan:plan")
                            );
                            let change = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "organization_change:change-1")
                                .expect("organization change item");
                            assert_eq!(change.kind, "organization_change");
                            assert_eq!(change.queue, WorkQueue::Todo);
                            assert_eq!(change.can_act, Some(true));
                            assert_eq!(change.relationships, vec!["approval".to_owned()]);
                            let acceptance = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "company_business_acceptance:company")
                                .expect("company business acceptance item");
                            assert_eq!(acceptance.kind, "company_business_acceptance");
                            assert_eq!(acceptance.queue, WorkQueue::Todo);
                            assert_eq!(acceptance.can_act, Some(true));
                            assert_eq!(acceptance.action_kind, None);
                            assert_eq!(acceptance.relationships, vec!["approval".to_owned()]);
                            assert_eq!(
                                acceptance.href,
                                "/settings/business-readiness#company-setup-acceptance"
                            );
                            let presentation = acceptance.presentation.as_ref().unwrap();
                            assert_eq!(presentation.title, "Company setup acceptance");
                            assert_eq!(
                                presentation.detail,
                                "Review the Company setup evidence and accept or return it."
                            );
                            assert_eq!(presentation.status, "submitted");
                            assert_eq!(presentation.responsible_queue, "Company administrator");
                            assert_eq!(presentation.next_action, "Accept or return Company setup");
                            assert_eq!(presentation.blocker, None);
                            assert_eq!(presentation.due_at, None);
                            assert!(
                                !snapshot
                                    .unavailable_sources
                                    .contains(&"companyBusinessAcceptanceWork")
                            );
                            assert!(snapshot.unavailable_sources.contains(&"supportWork"));
                            assert!(
                                !snapshot
                                    .unavailable_sources
                                    .contains(&"organizationChangeWork")
                            );
                            assert!(!snapshot.unavailable_sources.contains(&"maintenanceWork"));
                            assert!(!snapshot.unavailable_sources.contains(&"preventivePlanWork"));
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}

/// Every required `DomainWorkProbe` method defaults to the retained
/// unbound error; a binding overrides only the reads it serves.
macro_rules! unbound_probe_rows {
    ($name:ident, $ret:ty) => {
        fn $name<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _current: &'a AuthorizedWorkContext,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, $ret, BusinessError> {
            Box::pin(async {
                Err(PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "WORK_PROJECTION_SOURCE_UNBOUND",
                    "The Work Projection probe is not bound for this source.",
                )))
            })
        }
    };
}

#[derive(Clone)]
struct OtherFlowStub {
    bound: bool,
    decoration: Option<EnrichedFlowFact>,
}

impl DomainWorkProbe for OtherFlowStub {
    unbound_probe_rows!(
        expense_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::ExpenseWorkRow>
    );
    unbound_probe_rows!(
        stock_count_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StockCountWorkRow>
    );
    unbound_probe_rows!(
        transfer_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::TransferWorkRow>
    );
    unbound_probe_rows!(
        staff_task_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StaffTaskWorkRow>
    );
    unbound_probe_rows!(
        leave_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::LeaveWorkRow>
    );
    unbound_probe_rows!(
        support_ticket_rows,
        Vec<erpx_support_server::public::ticket::TicketWorkItem>
    );
    unbound_probe_rows!(
        support_incident_rows,
        Vec<erpx_support_server::public::incident::IncidentWorkItem>
    );
    unbound_probe_rows!(
        support_session_rows,
        Vec<erpx_support_server::public::session::SessionWorkItem>
    );
    unbound_probe_rows!(
        field_service_rows,
        Vec<erpx_field_service_server::public::work::FieldServiceWorkItem>
    );
    unbound_probe_rows!(
        learning_assignment_rows,
        Vec<erpx_learning_server::public::learning::AssignmentRow>
    );
    unbound_probe_rows!(
        benefit_rows,
        erpx_work_projection_server::public::work_snapshot_read::BenefitWorkRows
    );
    unbound_probe_rows!(
        marketing_candidate_rows,
        Vec<erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow>
    );
    unbound_probe_rows!(
        customer_duplicate_rows,
        Vec<erpx_customer_authority_server::public::duplicates::DuplicateReviewRow>
    );
    unbound_probe_rows!(
        quality_hold_rows,
        Vec<erpx_quality_server::public::quality_read::QualityHold>
    );
    unbound_probe_rows!(
        collaboration_action_rows,
        Vec<erpx_collaboration_server::public::collaboration_work::ActionWork>
    );
    unbound_probe_rows!(
        operations_exception_rows,
        Vec<erpx_operations_server::public::field_exceptions::ExceptionWork>
    );
    unbound_probe_rows!(
        customer_access_rows,
        erpx_work_projection_server::public::work_snapshot_read::CustomerAccessWorkRows
    );
    unbound_probe_rows!(
        customer_identity_rows,
        Vec<erpx_customer_authority_server::public::identity::IdentityChangeRow>
    );
    unbound_probe_rows!(
        quality_alert_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::QualityAlertWorkRow>
    );
    unbound_probe_rows!(
        legal_rows,
        erpx_work_projection_server::public::work_snapshot_read::LegalWorkRows
    );
    unbound_probe_rows!(
        support_alert_rows,
        erpx_work_projection_server::public::work_snapshot_read::SupportAlertWorkRows
    );
    unbound_probe_rows!(
        support_policy_rows,
        Vec<erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem>
    );

    fn other_flow_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        Box::pin(async move {
            if !self.bound {
                // The trait default path: owner unavailability, which
                // the snapshot degrades by label (deduped vs the
                // retained static gap entry).
                return Err(PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "WORK_PROJECTION_SOURCE_UNBOUND",
                    "The Work Projection probe is not bound for this source.",
                )));
            }
            if kind != OtherFlowKind::Order {
                return Ok(Vec::new());
            }
            Ok(vec![OtherFlowWorkRow {
                kind: OtherFlowKind::Order,
                id: "order-1".into(),
                title: "SO-1".into(),
                updated_at: 7,
                archived_at: None,
                source_type: None,
                created_by: Some("user".into()),
            }])
        })
    }

    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        Box::pin(async move {
            Ok(refs
                .iter()
                .map(|_| OtherFlowResolved {
                    fact: EnrichedFlowFact {
                        can_act: true,
                        has_current: true,
                        current_action: Some("Approve order".into()),
                        current_team_name: Some("Sales".into()),
                        current_primary: Some(EnrichedPrimary {
                            user_id: "user".into(),
                            name: "Synthetic".into(),
                        }),
                        blocker: None,
                        step_primary_user_ids: vec!["user".into()],
                        history_actor_names: Vec::new(),
                        history_actor_user_ids: Vec::new(),
                        can_manage: false,
                        current_key: Some("submitted".into()),
                        state: Some("submitted".into()),
                        route_blocked_reason: None,
                    },
                })
                .collect())
        })
    }

    fn enriched_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(String, String)],
    ) -> PgWorkFuture<'a, Vec<Option<EnrichedFlowFact>>, BusinessError> {
        Box::pin(async move { Ok(vec![self.decoration.clone(); refs.len()]) })
    }
}

/// The `otherFlowWork` wiring: a bound stub probe flows one order
/// item into the snapshot; an unbound probe (all defaults) leaves
/// no item and reports `otherFlowWork` exactly once (static gap
/// entry retained until the composition binding checklist closes).
#[tokio::test]
async fn other_flow_stub_probe_flows_and_unbound_reports_once() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            let now = clock.now();

            let bound = OtherFlowStub {
                bound: true,
                decoration: None,
            };
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let bound = bound.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&bound),
                            )
                            .await?;
                            let item = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "order-1")
                                .expect("otherFlowWork order item");
                            assert_eq!(item.kind, "order");
                            assert_eq!(item.queue, WorkQueue::Todo);
                            assert_eq!(item.can_act, Some(true));
                            assert_eq!(item.action_kind.as_deref(), Some("approval"));
                            assert_eq!(item.href, "/commerce/orders/order-1");
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();

            let unbound = OtherFlowStub {
                bound: false,
                decoration: None,
            };
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let unbound = unbound.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&unbound),
                            )
                            .await?;
                            assert!(
                                !snapshot.items.iter().any(|item| item.id == "order-1"),
                                "unbound probe must not fabricate otherFlowWork items"
                            );
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}

/// Probe binding the REAL Finance journal rows read (registered
/// workflow-reference plan) behind `other_flow_rows`, with stub
/// enriched facts. Every other required probe method defaults to
/// the retained unbound error via the macro above.
#[derive(Clone)]
struct RealJournalProbe;

impl DomainWorkProbe for RealJournalProbe {
    unbound_probe_rows!(
        expense_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::ExpenseWorkRow>
    );
    unbound_probe_rows!(
        stock_count_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StockCountWorkRow>
    );
    unbound_probe_rows!(
        transfer_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::TransferWorkRow>
    );
    unbound_probe_rows!(
        staff_task_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StaffTaskWorkRow>
    );
    unbound_probe_rows!(
        leave_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::LeaveWorkRow>
    );
    unbound_probe_rows!(
        support_ticket_rows,
        Vec<erpx_support_server::public::ticket::TicketWorkItem>
    );
    unbound_probe_rows!(
        support_incident_rows,
        Vec<erpx_support_server::public::incident::IncidentWorkItem>
    );
    unbound_probe_rows!(
        support_session_rows,
        Vec<erpx_support_server::public::session::SessionWorkItem>
    );
    unbound_probe_rows!(
        field_service_rows,
        Vec<erpx_field_service_server::public::work::FieldServiceWorkItem>
    );
    unbound_probe_rows!(
        learning_assignment_rows,
        Vec<erpx_learning_server::public::learning::AssignmentRow>
    );
    unbound_probe_rows!(
        benefit_rows,
        erpx_work_projection_server::public::work_snapshot_read::BenefitWorkRows
    );
    unbound_probe_rows!(
        marketing_candidate_rows,
        Vec<erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow>
    );
    unbound_probe_rows!(
        customer_duplicate_rows,
        Vec<erpx_customer_authority_server::public::duplicates::DuplicateReviewRow>
    );
    unbound_probe_rows!(
        quality_hold_rows,
        Vec<erpx_quality_server::public::quality_read::QualityHold>
    );
    unbound_probe_rows!(
        collaboration_action_rows,
        Vec<erpx_collaboration_server::public::collaboration_work::ActionWork>
    );
    unbound_probe_rows!(
        operations_exception_rows,
        Vec<erpx_operations_server::public::field_exceptions::ExceptionWork>
    );
    unbound_probe_rows!(
        customer_access_rows,
        erpx_work_projection_server::public::work_snapshot_read::CustomerAccessWorkRows
    );
    unbound_probe_rows!(
        customer_identity_rows,
        Vec<erpx_customer_authority_server::public::identity::IdentityChangeRow>
    );
    unbound_probe_rows!(
        quality_alert_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::QualityAlertWorkRow>
    );
    unbound_probe_rows!(
        legal_rows,
        erpx_work_projection_server::public::work_snapshot_read::LegalWorkRows
    );
    unbound_probe_rows!(
        support_alert_rows,
        erpx_work_projection_server::public::work_snapshot_read::SupportAlertWorkRows
    );
    unbound_probe_rows!(
        support_policy_rows,
        Vec<erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem>
    );

    fn other_flow_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        Box::pin(async move {
            if kind != OtherFlowKind::Journal {
                return Ok(Vec::new());
            }
            let actor = FinanceOtherFlowWorkActor {
                company_id: current
                    .selection()
                    .workspace()
                    .company_id
                    .as_str()
                    .to_owned(),
                has_finance_read: true,
            };
            let rows = read_journal_other_flow_work_rows_pg(connection, &actor, None).await?;
            Ok(rows
                .into_iter()
                .map(|row| OtherFlowWorkRow {
                    kind: OtherFlowKind::Journal,
                    id: row.id,
                    title: row.title,
                    updated_at: row.updated_at,
                    archived_at: row.archived_at,
                    source_type: row.source_type,
                    created_by: row.created_by,
                })
                .collect())
        })
    }

    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        Box::pin(async move {
            Ok(refs
                .iter()
                .map(|_| OtherFlowResolved {
                    fact: EnrichedFlowFact {
                        can_act: true,
                        has_current: true,
                        current_action: Some("Review journal".into()),
                        current_team_name: Some("Finance".into()),
                        current_primary: Some(EnrichedPrimary {
                            user_id: "user".into(),
                            name: "Synthetic".into(),
                        }),
                        blocker: None,
                        step_primary_user_ids: vec!["user".into()],
                        history_actor_names: Vec::new(),
                        history_actor_user_ids: Vec::new(),
                        can_manage: false,
                        current_key: Some("in_review".into()),
                        state: Some("in_review".into()),
                        route_blocked_reason: None,
                    },
                })
                .collect())
        })
    }
}

/// Real finance journal rows flow through the bound probe into the
/// snapshot with the retained mapping (title = journal_number,
/// updated = created_at, href per kind), while the static
/// `otherFlowWork` gap label remains single-reported until the
/// composition binding checklist closes.
#[tokio::test]
async fn other_flow_real_journal_rows_flow_into_snapshot() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            sqlx::raw_sql(
                "INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
                 ('chart','company','Chart','THB','user',0,0);\
                 INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
                 ('period','company','2026-11','2026-11-01','2026-11-30',0);\
                 INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,created_by,created_at,updated_at) VALUES \
                 ('jrn-1','company','chart','period','JV-1','2026-11-01','THB','manual','user',4,8);",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let now = clock.now();
            let probe = RealJournalProbe;
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let probe = probe.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&probe),
                            )
                            .await?;
                            let item = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "jrn-1")
                                .expect("otherFlowWork journal item from real finance rows");
                            assert_eq!(item.kind, "journal");
                            assert_eq!(item.queue, WorkQueue::Todo);
                            assert_eq!(item.can_act, Some(true));
                            assert_eq!(item.action_kind.as_deref(), Some("work"));
                            assert_eq!(item.href, "/finance/journals/jrn-1");
                            assert_eq!(item.updated_at, 4);
                            let presentation = item.presentation.as_ref().unwrap();
                            assert_eq!(presentation.title, "JV-1");
                            assert_eq!(presentation.detail, "Review journal");
                            assert_eq!(presentation.status, "in_review");
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}

/// Counting probe for the beta gate: every other-flow read bumps a
/// shared counter so the test can prove the source never touched
/// the probe for a beta context.
#[derive(Clone)]
struct CountingOtherFlowProbe {
    rows_calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    facts_calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl DomainWorkProbe for CountingOtherFlowProbe {
    unbound_probe_rows!(
        expense_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::ExpenseWorkRow>
    );
    unbound_probe_rows!(
        stock_count_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StockCountWorkRow>
    );
    unbound_probe_rows!(
        transfer_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::TransferWorkRow>
    );
    unbound_probe_rows!(
        staff_task_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StaffTaskWorkRow>
    );
    unbound_probe_rows!(
        leave_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::LeaveWorkRow>
    );
    unbound_probe_rows!(
        support_ticket_rows,
        Vec<erpx_support_server::public::ticket::TicketWorkItem>
    );
    unbound_probe_rows!(
        support_incident_rows,
        Vec<erpx_support_server::public::incident::IncidentWorkItem>
    );
    unbound_probe_rows!(
        support_session_rows,
        Vec<erpx_support_server::public::session::SessionWorkItem>
    );
    unbound_probe_rows!(
        field_service_rows,
        Vec<erpx_field_service_server::public::work::FieldServiceWorkItem>
    );
    unbound_probe_rows!(
        learning_assignment_rows,
        Vec<erpx_learning_server::public::learning::AssignmentRow>
    );
    unbound_probe_rows!(
        benefit_rows,
        erpx_work_projection_server::public::work_snapshot_read::BenefitWorkRows
    );
    unbound_probe_rows!(
        marketing_candidate_rows,
        Vec<erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow>
    );
    unbound_probe_rows!(
        customer_duplicate_rows,
        Vec<erpx_customer_authority_server::public::duplicates::DuplicateReviewRow>
    );
    unbound_probe_rows!(
        quality_hold_rows,
        Vec<erpx_quality_server::public::quality_read::QualityHold>
    );
    unbound_probe_rows!(
        collaboration_action_rows,
        Vec<erpx_collaboration_server::public::collaboration_work::ActionWork>
    );
    unbound_probe_rows!(
        operations_exception_rows,
        Vec<erpx_operations_server::public::field_exceptions::ExceptionWork>
    );
    unbound_probe_rows!(
        customer_access_rows,
        erpx_work_projection_server::public::work_snapshot_read::CustomerAccessWorkRows
    );
    unbound_probe_rows!(
        customer_identity_rows,
        Vec<erpx_customer_authority_server::public::identity::IdentityChangeRow>
    );
    unbound_probe_rows!(
        quality_alert_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::QualityAlertWorkRow>
    );
    unbound_probe_rows!(
        legal_rows,
        erpx_work_projection_server::public::work_snapshot_read::LegalWorkRows
    );
    unbound_probe_rows!(
        support_alert_rows,
        erpx_work_projection_server::public::work_snapshot_read::SupportAlertWorkRows
    );
    unbound_probe_rows!(
        support_policy_rows,
        Vec<erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem>
    );

    fn other_flow_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        Box::pin(async move {
            self.rows_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if kind != OtherFlowKind::Order {
                return Ok(Vec::new());
            }
            Ok(vec![OtherFlowWorkRow {
                kind: OtherFlowKind::Order,
                id: "order-1".into(),
                title: "SO-1".into(),
                updated_at: 7,
                archived_at: None,
                source_type: None,
                created_by: Some("user".into()),
            }])
        })
    }

    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        Box::pin(async move {
            self.facts_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(refs
                .iter()
                .map(|_| OtherFlowResolved {
                    fact: EnrichedFlowFact {
                        can_act: true,
                        has_current: true,
                        current_action: Some("Approve order".into()),
                        current_team_name: Some("Sales".into()),
                        current_primary: Some(EnrichedPrimary {
                            user_id: "user".into(),
                            name: "Synthetic".into(),
                        }),
                        blocker: None,
                        step_primary_user_ids: vec!["user".into()],
                        history_actor_names: Vec::new(),
                        history_actor_user_ids: Vec::new(),
                        can_manage: false,
                        current_key: Some("submitted".into()),
                        state: Some("submitted".into()),
                        route_blocked_reason: None,
                    },
                })
                .collect())
        })
    }
}

/// Beta derivation is `EXISTS(beta_policy company row)` read by the
/// authorizer into the sealed context. With that row seeded and a
/// beta-allowed destination (`work`), the snapshot's otherFlowWork
/// source returns nothing before touching the probe, while the
/// retained static gap label still reports exactly once.
#[tokio::test]
async fn other_flow_beta_context_reads_nothing() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            sqlx::raw_sql(
                "INSERT INTO beta_policy(company_id,member_limit,branch_limit,ai_monthly_limit,storage_bytes,created_at) VALUES \
                 ('company',1,1,1,1,0);",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let now = clock.now();
            let probe = CountingOtherFlowProbe {
                rows_calls: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                facts_calls: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            };
            let rows_calls = probe.rows_calls.clone();
            let facts_calls = probe.facts_calls.clone();
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    WorkAuthorizationRequest {
                        permission: "records.read".into(),
                        // Beta effective modules are empty, so any
                        // module-scoped request is unavailable; the
                        // snapshot gates its own sources internally.
                        module: None,
                        destination: "work".into(),
                        api: false,
                    },
                    ReadSources,
                    move |connection, current| {
                        let probe = probe.clone();
                        Box::pin(async move {
                            assert!(current.beta(), "fixture company must derive beta");
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&probe),
                            )
                            .await?;
                            assert!(
                                !snapshot.items.iter().any(|item| item.id == "order-1"),
                                "beta actors read no otherFlowWork items"
                            );
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                rows_calls.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "beta must return before any other-flow rows read"
            );
            assert_eq!(
                facts_calls.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "beta must return before any flow resolution"
            );
        })
        .await;
    })
    .await;
}

fn blocking_decoration_fact() -> EnrichedFlowFact {
    EnrichedFlowFact {
        can_act: false,
        has_current: false,
        current_action: None,
        current_team_name: None,
        current_primary: None,
        blocker: Some("Finance period is closed".into()),
        step_primary_user_ids: Vec::new(),
        history_actor_names: Vec::new(),
        history_actor_user_ids: Vec::new(),
        can_manage: false,
        current_key: None,
        state: Some("blocked".into()),
        route_blocked_reason: None,
    }
}

/// Decoration at snapshot assembly: a bound probe whose enriched
/// facts carry a blocker decorates the non-exempt order item
/// (`category=setup`, setupReason, assigned stripped, queue kept,
/// JSON gains the additive fields); the same probe with `None`
/// facts leaves the item byte-identical undecorated.
#[tokio::test]
async fn other_flow_decoration_setup_category_and_none_passthrough() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            let now = clock.now();

            let decorated = OtherFlowStub {
                bound: true,
                decoration: Some(blocking_decoration_fact()),
            };
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let decorated = decorated.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&decorated),
                            )
                            .await?;
                            let item = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "order-1")
                                .expect("decorated order item");
                            assert_eq!(item.category.as_deref(), Some("setup"));
                            assert_eq!(
                                item.setup_reason.as_deref(),
                                Some("Finance period is closed")
                            );
                            assert_eq!(item.queue, WorkQueue::Todo);
                            assert_eq!(item.can_act, Some(true));
                            assert_eq!(item.relationships, vec!["requested".to_owned()]);
                            let presentation = item.presentation.as_ref().unwrap();
                            assert_eq!(
                                presentation.blocker.as_deref(),
                                Some("Finance period is closed")
                            );
                            let json =
                                erpx_work_projection_server::public::work_snapshot_http::native_work_snapshot_json(
                                    &snapshot,
                                );
                            let json_item = json["items"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .find(|value| value["id"] == "order-1")
                                .unwrap();
                            assert_eq!(json_item["category"], "setup");
                            assert_eq!(json_item["setupReason"], "Finance period is closed");
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();

            let undecorated = OtherFlowStub {
                bound: true,
                decoration: None,
            };
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let undecorated = undecorated.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&undecorated),
                            )
                            .await?;
                            let item = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "order-1")
                                .expect("undecorated order item");
                            assert_eq!(item.category, None);
                            assert_eq!(item.setup_reason, None);
                            assert_eq!(item.queue, WorkQueue::Todo);
                            assert_eq!(item.can_act, Some(true));
                            assert_eq!(
                                item.relationships,
                                vec!["requested".to_owned(), "assigned".to_owned()]
                            );
                            assert_eq!(
                                item.presentation.as_ref().unwrap().blocker,
                                None
                            );
                            let json =
                                erpx_work_projection_server::public::work_snapshot_http::native_work_snapshot_json(
                                    &snapshot,
                                );
                            let json_item = json["items"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .find(|value| value["id"] == "order-1")
                                .unwrap();
                            assert!(json_item.get("category").is_none());
                            assert!(json_item.get("setupReason").is_none());
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}

/// Combined-leg probe: one domain expense row, stub other-flow
/// order+journal rows, source facts for both, and a blocking
/// decoration fact for the order item only. Every other required
/// probe method defaults to the retained unbound error.
#[derive(Clone)]
struct CombinedProbe;

impl DomainWorkProbe for CombinedProbe {
    unbound_probe_rows!(
        stock_count_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StockCountWorkRow>
    );
    unbound_probe_rows!(
        transfer_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::TransferWorkRow>
    );
    unbound_probe_rows!(
        staff_task_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::StaffTaskWorkRow>
    );
    unbound_probe_rows!(
        leave_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::LeaveWorkRow>
    );
    unbound_probe_rows!(
        support_ticket_rows,
        Vec<erpx_support_server::public::ticket::TicketWorkItem>
    );
    unbound_probe_rows!(
        support_incident_rows,
        Vec<erpx_support_server::public::incident::IncidentWorkItem>
    );
    unbound_probe_rows!(
        support_session_rows,
        Vec<erpx_support_server::public::session::SessionWorkItem>
    );
    unbound_probe_rows!(
        field_service_rows,
        Vec<erpx_field_service_server::public::work::FieldServiceWorkItem>
    );
    unbound_probe_rows!(
        learning_assignment_rows,
        Vec<erpx_learning_server::public::learning::AssignmentRow>
    );
    unbound_probe_rows!(
        benefit_rows,
        erpx_work_projection_server::public::work_snapshot_read::BenefitWorkRows
    );
    unbound_probe_rows!(
        marketing_candidate_rows,
        Vec<erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow>
    );
    unbound_probe_rows!(
        customer_duplicate_rows,
        Vec<erpx_customer_authority_server::public::duplicates::DuplicateReviewRow>
    );
    unbound_probe_rows!(
        quality_hold_rows,
        Vec<erpx_quality_server::public::quality_read::QualityHold>
    );
    unbound_probe_rows!(
        collaboration_action_rows,
        Vec<erpx_collaboration_server::public::collaboration_work::ActionWork>
    );
    unbound_probe_rows!(
        operations_exception_rows,
        Vec<erpx_operations_server::public::field_exceptions::ExceptionWork>
    );
    unbound_probe_rows!(
        customer_access_rows,
        erpx_work_projection_server::public::work_snapshot_read::CustomerAccessWorkRows
    );
    unbound_probe_rows!(
        customer_identity_rows,
        Vec<erpx_customer_authority_server::public::identity::IdentityChangeRow>
    );
    unbound_probe_rows!(
        quality_alert_rows,
        Vec<erpx_work_projection_server::public::work_snapshot_read::QualityAlertWorkRow>
    );
    unbound_probe_rows!(
        legal_rows,
        erpx_work_projection_server::public::work_snapshot_read::LegalWorkRows
    );
    unbound_probe_rows!(
        support_alert_rows,
        erpx_work_projection_server::public::work_snapshot_read::SupportAlertWorkRows
    );
    unbound_probe_rows!(
        support_policy_rows,
        Vec<erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem>
    );

    fn expense_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<
        'a,
        Vec<erpx_work_projection_server::public::work_snapshot_read::ExpenseWorkRow>,
        BusinessError,
    > {
        Box::pin(async move {
            Ok(vec![
                erpx_work_projection_server::public::work_snapshot_read::ExpenseWorkRow {
                    id: "expense-1".into(),
                    legal_name: "Fixture person".into(),
                    merchant: None,
                    currency: Some("THB".into()),
                    amount_minor: Some(1000),
                    tax_minor: 0,
                    outstanding_minor: Some(1000),
                    status: "draft".into(),
                    workflow_version: 1,
                    workflow_stage: None,
                    created_by: "user".into(),
                    prepared_by: None,
                    claimant_user_id: None,
                    approved_by: None,
                    cancelled_at: None,
                    current_approver_id: None,
                    can_decide: 0,
                    can_post: 0,
                    can_pay: 0,
                    approval_blocked_reason: None,
                    expense_purchase_new_work: None,
                    expense_purchase_settle_existing: None,
                    updated_at: 11,
                },
            ])
        })
    }

    fn other_flow_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        Box::pin(async move {
            let row = match kind {
                OtherFlowKind::Order => Some(OtherFlowWorkRow {
                    kind: OtherFlowKind::Order,
                    id: "order-1".into(),
                    title: "SO-1".into(),
                    updated_at: 7,
                    archived_at: None,
                    source_type: None,
                    created_by: Some("user".into()),
                }),
                OtherFlowKind::Journal => Some(OtherFlowWorkRow {
                    kind: OtherFlowKind::Journal,
                    id: "jrn-1".into(),
                    title: "JV-1".into(),
                    updated_at: 4,
                    archived_at: None,
                    source_type: Some("manual".into()),
                    created_by: Some("user".into()),
                }),
                _ => None,
            };
            Ok(row.into_iter().collect())
        })
    }

    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        Box::pin(async move {
            Ok(refs
                .iter()
                .map(|(kind, _)| OtherFlowResolved {
                    fact: EnrichedFlowFact {
                        can_act: *kind == OtherFlowKind::Order,
                        has_current: true,
                        current_action: Some(
                            match kind {
                                OtherFlowKind::Order => "Approve order",
                                _ => "Review journal",
                            }
                            .into(),
                        ),
                        current_team_name: Some("Finance".into()),
                        current_primary: Some(EnrichedPrimary {
                            user_id: "user".into(),
                            name: "Synthetic".into(),
                        }),
                        blocker: None,
                        step_primary_user_ids: vec!["user".into()],
                        history_actor_names: Vec::new(),
                        history_actor_user_ids: Vec::new(),
                        can_manage: false,
                        current_key: Some(
                            match kind {
                                OtherFlowKind::Order => "submitted",
                                _ => "in_review",
                            }
                            .into(),
                        ),
                        state: Some(
                            match kind {
                                OtherFlowKind::Order => "submitted",
                                _ => "in_review",
                            }
                            .into(),
                        ),
                        route_blocked_reason: None,
                    },
                })
                .collect())
        })
    }

    fn enriched_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(String, String)],
    ) -> PgWorkFuture<'a, Vec<Option<EnrichedFlowFact>>, BusinessError> {
        Box::pin(async move {
            Ok(refs
                .iter()
                .map(|(kind, _)| {
                    if kind == "order" {
                        Some(blocking_decoration_fact())
                    } else {
                        None
                    }
                })
                .collect())
        })
    }
}

/// Combined leg: domain expense + other-flow order/journal items
/// coexist in one snapshot in merge order; only the order item is
/// decorated (setup category from its blocking fact), expense (no
/// decoration fact) and journal (no decoration fact) stay
/// undecorated, and the static `otherFlowWork` label remains
/// single-reported while bound.
#[tokio::test]
async fn other_flow_combined_domain_and_decorated_items_coexist() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            // Custom-role effective modules derive from module grants:
            // publish revision 5 adding people_payroll so the expense
            // domain source flows (revisions are immutable-evidence).
            sqlx::raw_sql(
                "INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',5,'[\"records.read\",\"records.write\",\"records.review\",\"module.maintenance.read\",\"module.organization.read\",\"module.support.read\",\"module.people_payroll.read\",\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
                 UPDATE iam_roles SET published_revision=5 WHERE id='custom_native_authority';",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let now = clock.now();
            let probe = CombinedProbe;
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    read_request(),
                    ReadSources,
                    move |connection, current| {
                        let probe = probe.clone();
                        Box::pin(async move {
                            let snapshot = read_native_work_snapshot_with_domain_probe(
                                connection,
                                current,
                                now,
                                Some(&probe),
                            )
                            .await?;
                            let combined: Vec<&str> = snapshot
                                .items
                                .iter()
                                .map(|item| item.id.as_str())
                                .filter(|id| {
                                    matches!(*id, "expense:expense-1" | "order-1" | "jrn-1")
                                })
                                .collect();
                            assert_eq!(combined, ["expense:expense-1", "jrn-1", "order-1"]);

                            let expense = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "expense:expense-1")
                                .unwrap();
                            assert_eq!(expense.kind, "expense");
                            assert_eq!(expense.category, None);
                            assert_eq!(expense.setup_reason, None);
                            assert_eq!(expense.relationships, vec!["requested".to_owned()]);

                            let journal = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "jrn-1")
                                .unwrap();
                            assert_eq!(journal.kind, "journal");
                            assert_eq!(journal.category, None);
                            assert_eq!(journal.queue, WorkQueue::Waiting);

                            let order = snapshot
                                .items
                                .iter()
                                .find(|item| item.id == "order-1")
                                .unwrap();
                            assert_eq!(order.category.as_deref(), Some("setup"));
                            assert_eq!(
                                order.setup_reason.as_deref(),
                                Some("Finance period is closed")
                            );
                            assert_eq!(order.relationships, vec!["requested".to_owned()]);

                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}

/// Tenant-enabled plumbing: a beta context whose tenant enables
/// finance loads the field-financial job (degraded by its exact
/// label against the unbound probe default), while otherFlowWork
/// still returns before any probe read and its static gap label
/// remains single-reported.
#[tokio::test]
async fn other_flow_beta_tenant_finance_loads_field_financial() {
    fixture::with_database(2, |control| async move {
        fixture::with_database(2, move |holding| async move {
            let (authorizer, clock) = setup(&control, &holding).await;
            seed(&holding).await;
            sqlx::raw_sql(
                "INSERT INTO beta_policy(company_id,member_limit,branch_limit,ai_monthly_limit,storage_bytes,created_at) VALUES \
                 ('company',1,1,1,1,0);\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_native_authority',5,'[\"records.read\",\"records.write\",\"records.review\",\"module.maintenance.read\",\"module.organization.read\",\"module.support.read\",\"finance.read\",\"module.finance.read\",\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
                 UPDATE iam_roles SET published_revision=5 WHERE id='custom_native_authority';",
            )
            .execute(holding.raw())
            .await
            .unwrap();
            let now = clock.now();
            let probe = CountingOtherFlowProbe {
                rows_calls: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
                facts_calls: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            };
            let rows_calls = probe.rows_calls.clone();
            let facts_calls = probe.facts_calls.clone();
            let tenant = vec!["finance".to_string()];
            authorizer
                .execute_with_sources(
                    "acme.example.test",
                    proof(),
                    input(),
                    WorkAuthorizationRequest {
                        permission: "records.read".into(),
                        module: None,
                        destination: "work".into(),
                        api: false,
                    },
                    ReadSources,
                    move |connection, current| {
                        let probe = probe.clone();
                        let tenant = tenant.clone();
                        Box::pin(async move {
                            assert!(current.beta(), "fixture company must derive beta");
                            let snapshot = read_native_work_snapshot_with_options(
                                connection,
                                current,
                                now,
                                Some(&probe),
                                WorkSnapshotOptions {
                                    tenant_enabled_modules: Some(&tenant),
                                },
                            )
                            .await?;
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "fieldFinancialWork")
                                    .count(),
                                1,
                                "tenant finance must load the field-financial job (degraded once)"
                            );
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .last()
                                    .copied(),
                                Some("fieldFinancialWork"),
                                "field-financial is last in retained job order"
                            );
                            assert_eq!(
                                snapshot
                                    .unavailable_sources
                                    .iter()
                                    .filter(|label| **label == "otherFlowWork")
                                    .count(),
                                1
                            );
                            Ok(())
                        })
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                rows_calls.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "beta must return before any other-flow rows read"
            );
            assert_eq!(
                facts_calls.load(std::sync::atomic::Ordering::SeqCst),
                0,
                "beta must return before any flow resolution"
            );
        })
        .await;
    })
    .await;
}
