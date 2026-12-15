//! Native Collaboration social composition.
//!
//! Account session, current IAM authority and one serializable Holding unit are
//! resolved here. Record mentions resolve through the Records owner read; no
//! Records SQL is duplicated. Messaging/inbox mounts are separate because they
//! need the Files and Work-projection ports.
#[path = "collaboration_social_home.rs"]
mod social_home;

use crate::business_http::BusinessScopeSlugs;
use erpx_collaboration_server::public::messaging_file_discard::{
    MessagingFileDiscardPort, MessagingFileWithdrawRequest, discard_file,
};
use erpx_collaboration_server::public::messaging_http::{
    MessagingAttachmentKind, MessagingAttachmentReply, MessagingChannelsData, MessagingFileBinding,
    MessagingFileContent, MessagingFileDiscardReceipt, MessagingFileDiscardRequest,
    MessagingFilesBindRequest, MessagingFilesContentRequest, MessagingFilesPort,
    MessagingHistoryData, MessagingHttpAttachmentRequest, MessagingHttpBackend,
    MessagingHttpCommand, MessagingHttpCommandRequest, MessagingHttpFuture, MessagingHttpReadReply,
    MessagingHttpReadRequest, MessagingHttpReceipt, MessagingHttpTarget, MessagingMembersData,
    MessagingOverviewData, MessagingPeopleRequest, MessagingReadKind,
};
use erpx_collaboration_server::public::messaging_people::{
    PeopleService, PgMessagingPeopleRead, Person, fetch_active_people, project_people,
};
use erpx_collaboration_server::public::messaging_native::{
    Change as RoomChange, HistoryCursor, MessagingActor, PgMessagingUnit, Receipt as RoomReceipt,
    RoomView, execute as execute_room, lock_messaging_sources,
};
use erpx_collaboration_server::public::messaging_teams::{
    Change as TeamChange, PgMessagingTeamUnit, Receipt as TeamReceipt, execute as execute_team,
    lock_messaging_team_sources,
};
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatement, NotificationStatementInput, asset_activate_statement,
    asset_depreciation_insert_statement, asset_depreciation_update_statement,
    asset_disposal_decision_statement, asset_disposal_insert_statement,
    asset_disposal_retire_statement, asset_event_insert_statement, asset_insert_statement,
    asset_retire_statement, asset_update_statement, attachment_access_event_statement,
    attachment_event_statement, bank_csv_mapping_insert_statement,
    bank_import_file_insert_statement, bank_match_allocation_insert_statement,
    bank_match_group_decision_statement, bank_match_group_insert_statement,
    bank_match_target_delete_statement, bank_match_target_insert_statement,
    bank_txn_match_statement, bank_txn_unmatch_statement, beta_ai_draft_expire_statement,
    beta_ai_usage_expire_statement, beta_expire_upload_statement,
    billing_correction_insert_statement, billing_correction_post_statement,
    billing_correction_reject_statement, billing_invoice_created_by_statement,
    billing_invoice_paid_statement, billing_recognition_reverse_statement,
    billing_refund_obligation_statement, billing_run_approve_statement,
    books_account_mapping_statement, books_dimension_definition_statement,
    books_dimension_value_statement, books_opening_journal_lines_statement,
    books_opening_journal_statement, books_rule_decision_statement, books_rule_prepare_statement,
    calc_run_approve_statement, calc_run_insert_statement,
    collaboration_backfill_messaging_attachment_statement, collaboration_org_room_statement,
    collaboration_org_team_statement, company_acceptance_result_statement,
    company_acceptance_reviewer_statement, crm_lead_notification_statement,
    customer_portal_action_statement, customer_portal_notification_statement,
    plan_customer_portal_notification_statement, plan_customer_portal_action_statement, plan_attachment_access_event_statement, customer_receipt_statement, doc_attachment_record_statement, doc_derivative_statement,
    doc_storage_ledger_statement, expense_draft_write_statement,
    expense_revoke_attachment_statement, expense_withdraw_event_statement,
    expense_withdraw_link_statement, explicit_notification_statement,
    finance_accounting_profile_create_statement, finance_accounting_profile_decide_statement,
    finance_accrual_event_created_statement, finance_accrual_event_decision_statement,
    finance_accrual_event_run_statement, finance_accrual_journal_insert_statement,
    finance_accrual_journal_lines_insert_statement, finance_accrual_journal_post_statement,
    finance_accrual_run_insert_statement, finance_accrual_run_post_statement,
    finance_accrual_schedule_decision_statement, finance_accrual_schedule_insert_statement,
    finance_accrual_schedule_post_statement, finance_bank_ignore_statement,
    finance_book_adjustment_create_statement, finance_book_adjustment_decide_statement,
    finance_book_adjustment_reverse_statement, finance_calc_event_decide_statement,
    finance_calc_event_prepare_statement, finance_calc_run_decide_statement,
    finance_calc_run_prepare_statement, finance_close_check_statement,
    finance_collection_decide_statement, finance_collection_delivery_statement,
    finance_collection_prepare_statement, finance_collection_revise_statement,
    finance_collection_supersede_statement, finance_commerce_base_carry_statement,
    finance_company_tool_set_statement, finance_due_draft_block_statement,
    finance_due_draft_complete_statement, finance_due_draft_decide_statement,
    finance_due_draft_schedule_statement, finance_expansion_review_file_statement,
    finance_group_edition_decide_statement, finance_group_edition_prepare_statement,
    finance_group_edition_supersede_statement, finance_group_entity_statement,
    finance_hotel_account_statement, finance_intercompany_claim_statement,
    finance_intercompany_claims_clear_statement, finance_intercompany_event_statement,
    finance_intercompany_pair_create_statement, finance_intercompany_pair_decide_statement,
    finance_intercompany_status_statement, finance_intercompany_transaction_statement,
    finance_invoice_line_version_statement, finance_journal_create_statement,
    finance_journal_line_create_statement, finance_journal_reverse_statement,
    finance_payroll_batch_bank_match_statement, finance_payroll_batch_invoice_version_statement,
    finance_payroll_other_match_statement, finance_payroll_remittance_match_statement,
    finance_plan_edition_create_statement, finance_plan_edition_review_statement,
    finance_pms_party_statement, finance_pms_payment_statement, finance_pos_party_statement,
    finance_refund_notification_statement, finance_report_snapshot_statement,
    finance_reversal_journal_statement, finance_reversal_lines_statement,
    finance_sales_defaults_create_statement, finance_sales_defaults_decide_statement,
    finance_sales_defaults_supersede_statement, finance_starter_account_statement,
    finance_starter_chart_statement, finance_starter_dimension_statement,
    finance_starter_dimension_value_statement, finance_starter_period_statement,
    finance_statement_event_decision_statement, finance_statement_event_prepared_statement,
    finance_statement_package_decision_statement, finance_statement_package_insert_statement,
    finance_supplier_bill_draft_void_statement, finance_tax_identity_decide_statement,
    finance_tax_identity_supersede_statement, finance_tax_identity_upsert_statement,
    finance_year_closing_decision_statement, finance_year_closing_insert_statement,
    hospitality_tax_doc_decide_statement, hospitality_tax_doc_record_statement,
    inbox_delivery_insert_statement, inbox_delivery_state_statement, inbox_event_insert_statement,
    inbox_notice_insert_statement, inbox_notice_target_complete_statement,
    inbox_notice_target_insert_statement, inbox_staff_notification_read_statement,
    instrument_bank_match_statement, instrument_bank_match2_statement,
    instrument_bank_unmatch_statement, instrument_edition_activate_statement,
    instrument_edition_agree_statement, instrument_edition_decision_statement,
    instrument_edition_insert_statement, instrument_edition_supersede_statement,
    instrument_run_decision_statement, instrument_run_insert_statement,
    instrument_run_reverse_statement, inventory_transit_notification_statement,
    learning_assignment_notification_statement, legal_access_allowed_statement,
    legal_access_denied_statement, legal_access_event_statement, legal_advance_record_statement,
    legal_ai_document_statement, legal_ai_retire_statement, legal_applicability_approve_statement,
    legal_applicability_propose_statement, legal_approval_advance_statement,
    legal_approval_event_statement, legal_approval_lock_statement,
    legal_approval_notification_statement, legal_approval_record_statement,
    legal_approval_retain_route_statement, legal_authority_create_statement,
    legal_authority_decide_statement, legal_backfill_document_attachment_statement,
    legal_backfill_external_attachment_statement, legal_bind_event_statement,
    legal_bind_link_statement, legal_bind_set_statement, legal_canonical_document_insert_statement,
    legal_deadline_notice_statement, legal_derived_link_statement,
    legal_destruction_block_statement, legal_destruction_complete_statement,
    legal_destruction_count_attempt_statement, legal_destruction_require_review_statement,
    legal_destruction_retain_executing_statement, legal_destruction_start_statement,
    legal_disposal_retain_statement, legal_document_erase_statement,
    legal_document_inspection_statement, legal_draft_link_statement, legal_draft_set_statement,
    legal_envelope_expire_statement, legal_escalation_notice_statement,
    legal_executed_copy_retain_statement, legal_executed_copy_state_statement,
    legal_executed_review_statement, legal_feature_create_statement, legal_feature_event_statement,
    legal_feature_history_statement, legal_feature_notice_statement,
    legal_feature_update_statement, legal_file_preservation_statement,
    legal_hold_notification_statement, legal_hold_targets_expand_statement,
    legal_inspections_erase_statement, legal_intake_apply_statement,
    legal_intake_form_approve_statement, legal_intake_form_create_statement,
    legal_item_create_statement, legal_item_state_advance_statement, legal_item_update_statement,
    legal_job_health_failure_statement, legal_job_health_renew_statement,
    legal_job_health_start_statement, legal_job_health_success_statement,
    legal_law_revision_import_statement, legal_law_source_notification_statement,
    legal_law_source_register_statement, legal_link_upload_statement, legal_member_add_statement,
    legal_member_retain_statement, legal_native_reference_statement, legal_pending_scan_statement,
    legal_portal_accept_share_statement, legal_portal_access_event_statement,
    legal_portal_advance_upload_statement, legal_portal_counsel_entry_statement,
    legal_portal_counsel_history_statement, legal_portal_external_comment_statement,
    legal_portal_external_upload_statement, legal_portal_interaction_event_statement,
    legal_portal_receipt_statement, legal_portal_upload_event_statement,
    legal_processing_job_statement, legal_processing_retire_statement,
    legal_proposal_accept_statement, legal_quarantine_event_statement,
    legal_quarantined_source_statement, legal_requester_route_statement,
    legal_retention_assign_statement, legal_retention_authorization_statement,
    legal_retention_change_statement, legal_retention_destroyed_event_statement,
    legal_retention_policy_create_statement, legal_retention_policy_decide_statement,
    legal_retention_request_statement, legal_retention_started_event_statement,
    legal_retire_event_statement, legal_retire_ledger_statement, legal_retire_source_statement,
    legal_saved_view_statement, legal_settings_configure_statement, legal_shares_revoke_statement,
    legal_signer_view_statement, legal_sla_notice_statement, legal_source_check_bind_statement,
    legal_source_check_review_statement, legal_source_chunk_insert_statement,
    legal_stored_document_insert_statement, legal_stored_original_statement,
    legal_subtype_create_statement, legal_subtype_update_statement,
    legal_text_review_import_statement, legal_trust_addition_statement,
    legal_trust_decision_statement, legal_uploaded_intent_statement, notification_statement,
    org_node_room_rename_statement, org_node_room_statement, org_node_team_statement,
    organization_change_notification_statement, payroll_advance_notification_statement,
    payroll_advances_close_statement, payroll_correction_notification_statement,
    payroll_deduction_consumption_statement, payroll_final_pay_cancel_event_statement,
    payroll_final_pay_prep_cancel_statement, payroll_repayment_collect_statement,
    payroll_run_cancel_statement, payroll_statutory_profile_decide_statement,
    payroll_statutory_profile_insert_statement, people_assign_level_statement,
    people_attachment_owner_version_statement, people_beta_employee_statement,
    people_beta_engagement_statement, people_beta_person_statement,
    people_draft_employee_statement, people_draft_engagement_statement,
    people_draft_history_statement, people_expense_payment_cancel_statement,
    people_handoff_compensation_statement, people_handoff_engagement_statement,
    people_handoff_person_statement, people_issued_payslip_statement,
    people_leave_evidence_manifest_statement, people_legacy_leave_employee_statement,
    people_legacy_leave_request_statement, people_org_relocation_employee_statement,
    people_org_relocation_engagement_statement, people_prep_task_complete_statement,
    people_prep_task_reschedule_statement, people_self_service_employee_statement,
    people_statutory_remittance_statement, people_worker_placement_statement,
    people_worker_starter_statement, pms_finance_allocation_delete_statement,
    pms_finance_allocation_insert_statement, pms_finance_bank_match_statement,
    pms_finance_invoice_statement, pms_finance_invoice_update_statement,
    pms_finance_party_statement, pms_finance_payment_statement, refund_bank_match_statement,
    refund_instruction_confirm_statement, refund_instruction_export_statement,
    refund_instruction_insert_statement, refund_instruction_resolve_statement,
    refund_obligation_approve_statement, refund_obligation_bump_statement,
    refund_obligation_bump2_statement, refund_obligation_settle_statement,
    refund_payment_insert_statement, release_event_reviewed_statement,
    release_event_revoked_statement, release_event_submitted_statement, rfq_notification_statement,
    roster_coverage_notification_statement, social_agent_reply_statement,
    social_mention_notice_statement, social_mention_statement, social_task_origin_statement,
    social_topic_binding_statement, social_topic_statement, statutory_package_approve_statement,
    statutory_package_export_statement, statutory_package_file_statement,
    statutory_package_insert_statement, statutory_package_supersede_statement,
    supplier_bill_notification_statement, supplier_promise_notification_statement,
    tax_entry_correction_decision_statement, tax_entry_decision_statement,
    tax_entry_insert_statement, tax_package_event_statement, thai_doc_change_decision_statement,
    thai_doc_change_insert_statement, thai_doc_event_issued_statement,
    thai_doc_event_supersede_statement, thai_doc_issue_statement, thai_doc_sequence_bump_statement,
    thai_doc_sequence_seed_statement, vat_correction_decision_statement,
    vat_correction_insert_statement, wh_assessment_decision_statement,
    wh_assessment_insert_statement, wh_assessment_reversed_statement, wh_bank_match_statement,
    wh_bank_match2_statement, wh_income_line_insert_statement, wh_package_decision_statement,
    wh_package_insert_statement, wh_package_reverse_statement, wh_package_settle_statement,
    wh_payment_withholding_statement, wh_remittance_insert_statement,
    wh_remittance_item_insert_statement, wh_remittance_reverse_statement,
    wh_thai_document_cancel_statement, wh_withholding_consumed_statement,
    workflow_command_assertion_clear_many_statement, workflow_command_assertion_clear_statement,
    workflow_invoicing_notification_statement, workflow_notification_statement,
    plan_workflow_notification_statement,
};
use erpx_collaboration_server::public::notification_statement_http::{
    StatementBackend, StatementFuture, StatementRequest,
};
use erpx_collaboration_server::public::social::{
    PgSocialUnit, SocialRecordFuture, SocialRecordPort, SocialScope, SocialUploadFilesFuture,
    SocialUploadFilesPort, execute, lock_social_sources,
};
use erpx_collaboration_server::public::social_http::{
    SocialCommentsData, SocialFeedData, SocialHttpBackend, SocialHttpCommandRequest,
    SocialHttpCommentsRequest, SocialHttpFuture, SocialHttpPageRequest, SocialHttpSourceEntryRequest, SocialSourceEntryData, SocialHttpReadReply,
    SocialHttpReadRequest, SocialPageData,
    SocialHttpPostDetailRequest, SocialHttpRevisionsRequest, SocialHttpStoriesRequest, SocialHttpTarget, SocialReadKind,
    SocialThreadData,
};
use erpx_commercial_server::public::capability_decision::{
    PurchasedAccess, purchased_access,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchase_command_boundary::{
    PurchaseCommandBoundary, PurchaseCommandScope,
};
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, current_package_catalogue,
};
use erpx_files_server::public::attachment_command::{
    AttachmentWithdrawAuthority, WithdrawAttachmentRequest, WithdrawTarget, withdraw_attachment,
};
use erpx_files_server::public::messaging_files::{
    MessagingFilesActor, MessagingFilesAudience, MessagingFilesFuture,
};
use erpx_identity_access_server::public::selected_command_authority::require_selected_actor_current;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::{HoldingWorkContextInspector, HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_records_server::public::record_context::{
    PgRecordContext, RecordContextActor, record_context,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COLLABORATION_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_UNAVAILABLE",
        "The Collaboration service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct CollaborationSources;

impl HoldingWorkSourcePreparation for CollaborationSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
struct MessagingTeamCreateSources(bool);

impl HoldingWorkSourcePreparation for MessagingTeamCreateSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            if self.0 {
                crate::messaging_attachment_leases::lock_messaging_team_create_sources(
                    c, std::env::var("NODE_ENV").as_deref() == Ok("production"),
                ).await?;
            }
            Ok(())
        })
    }
}

#[derive(Clone, Copy)]
struct SocialCommandSources {
    draft: bool,
}

impl HoldingWorkSourcePreparation for SocialCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        let draft = self.draft;
        Box::pin(async move {
            if draft {
                drop(erpx_commercial_server::public::purchases::lock_purchase_read_sources(c).await?);
                erpx_operations_server::public::record_source::lock_record_sources(c).await?;
                lock_social_sources(c).await?;
                sqlx::query(
                    "LOCK TABLE social_post_drafts,social_post_sources,social_post_participants,
                     messaging_teams,messaging_team_members,staff_projects,staff_project_members
                     IN SHARE ROW EXCLUSIVE MODE NOWAIT",
                )
                .execute(&mut *c)
                .await
                .map_err(erpx_platform_runtime_server::public::postgres::PersistenceError::pre_snapshot_lock_conflict)?;
                erpx_pms_server::public::record_source::lock_record_sources(c).await?;
            }
            Ok(())
        })
    }
}

/// Write preparation: Collaboration rows plus every owner record-source table
/// are fenced before the first selected IAM snapshot.
#[derive(Clone, Copy)]
struct CollaborationWorkSources;

impl HoldingWorkSourcePreparation for CollaborationWorkSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_collaboration_server::public::collaboration_work::lock_collaboration_work_sources(
                c,
            )
            .await?;
            erpx_commerce_server::public::record_source::lock_record_sources(c).await?;
            erpx_support_server::public::record_source::lock_record_sources(c).await?;
            erpx_maintenance_server::public::record_source::lock_record_sources(c).await?;
            erpx_operations_server::public::record_source::lock_record_sources(c).await?;
            erpx_pos_server::public::record_source::lock_record_sources(c).await?;
            erpx_pms_server::public::record_source::lock_record_sources(c).await?;
            erpx_assets_server::public::record_source::lock_record_sources(c).await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
pub struct SocialConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl SocialConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

/// Records-backed mention resolver. It runs the owner contract read on the same
/// unit, so visibility and link admission stay in the Records owner.
struct SocialRecordsPort {
    actor: RecordContextActor,
    now: i64,
}

/// Files owner port for canceled Social upload drafts. Files owns the
/// attachment revocation and upload-intent expiry on the caller's retained
/// serializable connection; Collaboration never writes those tables.
struct SocialUploadFilesPortImpl;

impl SocialUploadFilesPort for SocialUploadFilesPortImpl {
    fn revoke_draft_uploads<'a>(
        &'a mut self,
        connection: &'a mut sqlx::PgConnection,
        draft_id: &'a str,
        now: i64,
    ) -> SocialUploadFilesFuture<'a> {
        Box::pin(async move {
            erpx_files_server::public::social_draft_uploads::revoke_social_draft_uploads(
                connection,
                erpx_files_server::public::social_draft_uploads::SocialDraftUploadRevokeRequest {
                    draft_id,
                    now,
                },
            )
            .await
            .map_err(business)
        })
    }
}

impl SocialRecordPort for SocialRecordsPort {
    fn resolve_record<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        module: &'a str,
        id: &'a str,
    ) -> SocialRecordFuture<'a> {
        Box::pin(async move {
            let mut repository = PgRecordContext::new(connection);
            let mut guard = crate::records::RecordsContextGuardImpl::probe_less();
            let document = record_context(
                &mut repository,
                &mut guard,
                &self.actor,
                module,
                id,
                self.now,
            )
            .await
            .map_err(business)?;
            Ok(Some(
                document
                    .get("record")
                    .and_then(|record| record.get("title"))
                    .and_then(|title| title.as_str())
                    .unwrap_or(id)
                    .to_owned(),
            ))
        })
    }
}

async fn display_name(connection: &mut PgConnection, company: &CompanyId, user_id: &str) -> String {
    sqlx::query_scalar::<_, String>(
        "SELECT COALESCE(NULLIF(preferred_name,''),legal_name) FROM hr_people \
         WHERE company_id=$1 AND user_id=$2 AND status='active' AND merged_into_id IS NULL LIMIT 1",
    )
    .bind(company.as_str())
    .bind(user_id)
    .fetch_optional(&mut *connection)
    .await
    .ok()
    .flatten()
    .unwrap_or_else(|| user_id.to_owned())
}

fn social_scope(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    name: String,
    now: i64,
    use_assignment_scope: bool,
) -> Result<SocialScope, BusinessError> {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let (branch, department) = if use_assignment_scope {
        match assignment.scope_kind {
            WorkScopeKind::Holding => (None, None),
            WorkScopeKind::Branch => (
                assignment
                    .scope_node_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                None,
            ),
            WorkScopeKind::Department => {
                let department = assignment
                    .scope_node_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned());
                (
                    workspace
                        .branch_id
                        .as_ref()
                        .map(|id| id.as_str().to_owned()),
                    department,
                )
            }
        }
    } else {
        (
            workspace
                .branch_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            workspace
                .department_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
        )
    };
    let can_share_company = assignment.scope_kind == WorkScopeKind::Holding;
    let can_moderate = current.has_permission("records.review");
    let scope = SocialScope::new(
        company.as_str(),
        current.user_id().as_str(),
        assignment.id.as_str(),
        name,
        now,
    )?
    .branch(branch.as_deref())?
    .department(department.as_deref())?
    .assignment_version(assignment.version)
    .share_company(can_share_company)
    .moderate(can_moderate)
    .hide_posts(assignment.role == "holding_owner");
    Ok(scope)
}

pub struct SocialService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: SocialConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> SocialService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: SocialConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: SocialReadKind,
    ) -> Result<SocialHttpReadReply, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = crate::records::records_actor(current)?;
                        let scope = social_scope(current, &company, name, now, false)?;
                        let mut records = SocialRecordsPort { actor, now };
                        let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                        Ok(match kind {
                            SocialReadKind::Feed {
                                filter,
                                cursor,
                                limit,
                            } => {
                                let (items, has_more) =
                                    unit.feed_page(filter, cursor.as_ref(), limit).await?;
                                let next_cursor = if has_more {
                                    items.last().map(|post| {
                                        erpx_collaboration_server::public::social::FeedCursor {
                                            at: post.created_at,
                                            id: post.id.clone(),
                                        }
                                        .encode()
                                    })
                                } else {
                                    None
                                };
                                SocialHttpReadReply::Feed(Box::new(SocialFeedData {
                                    items,
                                    next_cursor,
                                    has_more,
                                }))
                            }
                            SocialReadKind::Thread { post_id } => {
                                let posts = unit.thread(&post_id).await?;
                                SocialHttpReadReply::Thread(Box::new(SocialThreadData { posts }))
                            }
                        })
                    })
                },
            )
            .await
    }

    pub async fn comments_page(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        post_id: String,
        cursor: Option<erpx_collaboration_server::public::social::FeedCursor>,
        limit: usize,
    ) -> Result<SocialCommentsData, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let post_id = post_id.clone();
                    let cursor = cursor.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = crate::records::records_actor(current)?;
                        let scope = social_scope(current, &company, name, now, false)?;
                        let mut records = SocialRecordsPort { actor, now };
                        let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                        let (items, next) = unit
                            .comments_page(&post_id, cursor.as_ref(), limit, 20)
                            .await?;
                        Ok(SocialCommentsData::new(items, next))
                    })
                },
            )
            .await
    }

    pub async fn revisions(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        post_id: String,
    ) -> Result<Vec<erpx_collaboration_server::public::social::RevisionRow>, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let post_id = post_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = crate::records::records_actor(current)?;
                        let scope = social_scope(current, &company, name, now, false)?;
                        let mut records = SocialRecordsPort { actor, now };
                        let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                        Ok(unit.revisions(&post_id).await?)
                    })
                },
            )
            .await
    }

    pub async fn stories(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<Vec<erpx_collaboration_server::public::social::StoryRow>, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = crate::records::records_actor(current)?;
                        let scope = social_scope(current, &company, name, now, false)?;
                        let mut records = SocialRecordsPort { actor, now };
                        let mut unit = PgSocialUnit::read_only(connection, scope, &mut records);
                        Ok(unit.stories().await?)
                    })
                },
            )
            .await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        change: erpx_collaboration_server::public::social::Change,
        key: erpx_platform_shared_server::public::CommandKey,
        ordered_input: Option<String>,
    ) -> Result<erpx_collaboration_server::public::social::Receipt, Error> {
        let holding = self.configuration.holding.clone();
        let company = selection.company_id.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.write".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                SocialCommandSources {
                    draft: matches!(&change,
                        erpx_collaboration_server::public::social::Change::SavePostDraft { .. }
                        | erpx_collaboration_server::public::social::Change::PublishDraft { .. }),
                },
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let change = change.clone();
                    let key = key.clone();
                    let ordered_input = ordered_input.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        lock_social_sources(connection).await?;
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = crate::records::records_actor(current)?;
                        let scope = social_scope(current, &company, name, now, true)?;
                        social_home::require_draft_purchase(connection, current, &scope, &change, &key).await?;
                        if let Some(receipt) = social_home::replay_legacy_draft_save(
                            connection, current, &change, &key, ordered_input.as_deref(),
                        ).await? {
                            return Ok(receipt);
                        }
                        if let Some(receipt) = social_home::replay_legacy_draft_publish(
                            connection, current, now, &change, &key,
                        ).await? {
                            return Ok(receipt);
                        }
                        let mut records = SocialRecordsPort { actor, now };
                        let mut uploads = SocialUploadFilesPortImpl;
                        let mut unit =
                            PgSocialUnit::new(connection, scope, key.clone(), &mut records)
                                .with_upload_files(&mut uploads);
                        let receipt = execute(&mut unit, &key, change).await?;
                        Ok(receipt)
                    })
                },
            )
            .await
    }
}

pub struct SocialBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<SocialService<C>>,
    entry_inspector: Option<Arc<HoldingWorkContextInspector>>,
}

impl<C: Clock + Send + Sync + 'static> SocialBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<SocialService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
            entry_inspector: None,
        }
    }

    pub fn with_entry_inspector(mut self, inspector: Arc<HoldingWorkContextInspector>) -> Self {
        self.entry_inspector = Some(inspector);
        self
    }

    fn context(
        &self,
        headers: &HeaderMap,
        mutation: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let context = CapturedHoldingMutation::capture(headers, branch, department);
        let selection = if mutation {
            context.resolve()?
        } else if headers.contains_key("x-erpx-context-company") {
            context.resolve_rendered_read()?
        } else {
            context.resolve_read(self.service.company().clone())?
        };
        Ok((inbound.into_proof(), selection))
    }
}

impl<C: Clock + Send + Sync + 'static> SocialHttpBackend for SocialBackend<C> {
    fn read<'a>(
        &'a self,
        request: SocialHttpReadRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .read(request.host, proof, selection, request.kind)
                .await
                .map_err(business)
        })
    }

    fn source_entry<'a>(
        &'a self,
        request: SocialHttpSourceEntryRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialSourceEntryData> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch_slug, department_slug) = self.scopes.slugs(request.headers)?;
            let inspector = self.entry_inspector.as_ref().ok_or_else(unavailable)?;
            let workspace = HoldingWorkspaceRequest {
                company_id: CompanyId::new(request.company_id)?,
                branch_slug,
                department_slug,
                expected: None,
                mutation: false,
            };
            let input = social_home::SourceEntryInput {
                post_id: erpx_platform_shared_server::public::RecordId::new(request.post_id)?,
                assignment: erpx_platform_shared_server::public::AssignmentId::new(request.assignment_id)?,
                version: request.assignment_version,
            };
            let eligible = self.service.source_entry(
                inspector, request.host, inbound.into_proof(), workspace, input,
            ).await.map_err(business)?;
            Ok(SocialSourceEntryData { eligible })
        })
    }

    fn page<'a>(
        &'a self,
        request: SocialHttpPageRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialPageData> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            // This opaque value only partitions browser presentation state.
            // Current work authority is independently attested above.
            let context = unique_request_header(request.headers, "x-erpx-social-page-context")?
                .filter(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
                .map(str::to_owned);
            self.service.page(request.host, proof, selection, social_home::PageInput {
                post_id: request.post_id.map(str::to_owned),
                tag: request.tag.map(str::to_owned),
                skip_milestones: request.skip_milestones,
                source_only: request.source_only,
                context,
            }).await.map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: SocialHttpCommandRequest<'a>,
    ) -> SocialHttpFuture<'a, erpx_collaboration_server::public::social::Receipt> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, true)?;
            self.service
                .command(
                    request.host,
                    proof,
                    selection,
                    request.change,
                    request.key,
                    request.ordered_input,
                )
                .await
                .map_err(business)
        })
    }

    fn comments_page<'a>(
        &'a self,
        request: SocialHttpCommentsRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialCommentsData> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .comments_page(
                    request.host,
                    proof,
                    selection,
                    request.post_id.to_owned(),
                    request.cursor,
                    request.limit,
                )
                .await
                .map_err(business)
        })
    }

    fn revisions<'a>(
        &'a self,
        request: SocialHttpRevisionsRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<erpx_collaboration_server::public::social::RevisionRow>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .revisions(request.host, proof, selection, request.post_id.to_owned())
                .await
                .map_err(business)
        })
    }

    fn stories<'a>(
        &'a self,
        request: SocialHttpStoriesRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<erpx_collaboration_server::public::social::StoryRow>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .stories(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }

    fn post_detail<'a>(
        &'a self,
        request: SocialHttpPostDetailRequest<'a>,
    ) -> SocialHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            // Direct-thread page read (records/pms/finance, module None):
            // SocialPageData.post is the single Thread-selection card.
            let page = self.service.page(request.host, proof, selection, social_home::PageInput {
                post_id: Some(request.post_id.to_owned()),
                tag: None,
                skip_milestones: true,
                source_only: false,
                context: None,
            }).await.map_err(business)?;
            page.post.ok_or_else(erpx_collaboration_server::public::social::post_not_found)
        })
    }
}

pub fn social_target(
    host: String,
    holding_slug: String,
    origin: String,
    backend: Arc<dyn SocialHttpBackend>,
) -> SocialHttpTarget {
    SocialHttpTarget {
        host,
        holding_slug,
        origin,
        backend,
    }
}

fn messaging_scope(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    name: String,
    now: i64,
) -> Result<erpx_collaboration_server::public::messaging_native::MessagingScope, BusinessError> {
    erpx_collaboration_server::public::messaging_native::MessagingScope::new(
        company.as_str(),
        current.user_id().as_str(),
        current.selection().assignment().id.as_str(),
        name,
        now,
    )
}

fn room_view(room: &erpx_collaboration_server::public::messaging_native::RoomSnapshot) -> RoomView {
    RoomView {
        organization_node_id: None,
        id: room.id.clone(),
        kind: room.kind.as_str().to_owned(),
        name: room.name.clone(),
        owner_id: room.owner_id.clone(),
        team_id: room.team_id.clone(),
        private: room.private,
        version: room.version,
        last_seq: room.last_seq,
        unread: 0,
        preview: None,
        members: room.members.clone(),
        last_message_at: None,
        updated_at: Some(room.created_at),
    }
}

async fn messaging_member_names(
    control: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    ids: &[String],
) -> Result<Vec<serde_json::Value>, BusinessError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let mut connection = control.raw().acquire().await.map_err(|_| unavailable())?;
    let rows = erpx_identity_access_server::public::messaging_people::control_account_names(
        &mut connection,
        ids,
    )
    .await
    .map_err(|_| unavailable())?;
    serde_json::to_value(rows)
        .map_err(|_| unavailable())?
        .as_array()
        .cloned()
        .ok_or_else(unavailable)
}

/// Direct rooms carry the other participant's display name, mirroring the
/// retained TypeScript overview (`people.find(...)?.name ?? "Former member"`).
/// Group/channel rows keep their stored names.
async fn decorate_direct_room_names(
    control: &erpx_platform_runtime_server::public::postgres::DatabasePool,
    user_id: &str,
    mut rooms: Vec<RoomView>,
) -> Result<Vec<RoomView>, BusinessError> {
    let ids: Vec<String> = rooms
        .iter()
        .filter(|room| room.kind == "direct")
        .filter_map(|room| {
            room.members
                .iter()
                .find(|member| member.as_str() != user_id)
                .cloned()
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(rooms);
    }
    let mut names = std::collections::HashMap::new();
    for value in messaging_member_names(control, &ids).await? {
        if let (Some(id), Some(name)) = (
            value.get("id").and_then(|id| id.as_str()),
            value.get("name").and_then(|name| name.as_str()),
        ) {
            names.insert(id.to_owned(), name.to_owned());
        }
    }
    for room in rooms.iter_mut().filter(|room| room.kind == "direct") {
        let other = room
            .members
            .iter()
            .find(|member| member.as_str() != user_id)
            .map(String::as_str);
        room.name = other
            .and_then(|id| names.get(id).cloned())
            .unwrap_or_else(|| "Former member".to_owned());
    }
    Ok(rooms)
}

async fn messaging_overview_teams(
    connection: &mut PgConnection,
    company: &CompanyId,
    user_id: &str,
) -> Result<Vec<erpx_collaboration_server::public::messaging_teams::TeamSnapshot>, Error> {
    let managed = erpx_organization_server::public::organization_nodes::messaging_team_organization_sql("t", "$2");
    let rows: Vec<(String, String, String, String, i64, Vec<String>, i64, bool)> =
        sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT t.id,t.company_id,t.name,t.owner_id,t.version,
                    ARRAY(SELECT m.user_id FROM messaging_team_members m WHERE m.team_id=t.id ORDER BY m.user_id),
                    t.created_at,t.organization_managed
             FROM messaging_teams t WHERE t.company_id=$1
               AND ((NOT t.organization_managed AND EXISTS(
                   SELECT 1 FROM messaging_team_members m WHERE m.team_id=t.id AND m.user_id=$2))
                    OR (t.organization_managed AND {managed}))
             ORDER BY t.name,t.id"
        )))
        .bind(company.as_str())
        .bind(user_id)
        .fetch_all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, company_id, name, owner_id, version, members, created_at, organization_managed)| {
            erpx_collaboration_server::public::messaging_teams::TeamSnapshot {
                id, company_id, name, owner_id, version, members, created_at, organization_managed,
            }
        })
        .collect())
}

/// Native mirror of the retained TypeScript `messagingPurchaseControls` read gate.
///
/// Returns `None` when package enforcement is disabled (the TypeScript path
/// omits `purchase` entirely in that mode). Otherwise reads the exact Company
/// grants/history through the commercial capability port for `work.messages`
/// and folds the Company release into the flags exactly like TypeScript:
/// unreleased companies see empty rooms with the draining paywall payload.
async fn messaging_purchase_access(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
) -> Result<Option<PurchasedAccess>, Error> {
    use crate::messaging_attachment_history::{
        messaging_attachment_package_mode, scheduled_pilot_module_released,
    };
    let mode = messaging_attachment_package_mode(&std::env::var("ERPX_ENVIRONMENT").unwrap_or_default())?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    require_selected_actor_current(connection, current, now).await?;
    let company = &current.selection().workspace().company_id;
    let catalogue = current_package_catalogue()?;
    let mut reader =
        PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue);
    let facts = reader.facts().await?;
    let mut access = purchased_access(
        &catalogue,
        &facts,
        company.as_str(),
        "work.messages",
        mode,
        TimestampMillis::new(now),
    )?;
    let released = std::env::var("NODE_ENV").as_deref() != Ok("production")
        || scheduled_pilot_module_released(
            connection, company, "collaboration", TimestampMillis::new(now),
        ).await?;
    if !released {
        access.new_work = false;
        access.settle_existing = false;
        access.history = false;
    }
    Ok(Some(access))
}

async fn require_messaging_read_history(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
) -> Result<(), Error> {
    require_messaging_capability(connection, current, now, CapabilityPurpose::History).await
}

/// Purchase purpose for a Messaging manage command. An exact replay
/// (a stored command receipt for this key, actor, record, and company)
/// is history and short-circuits the store-state test below, mirroring
/// the retired TypeScript wrapper probe. Otherwise settle-existing only
/// when the stored name is unchanged and every requested member is
/// already stored; a missing room/team classifies as new-work,
/// matching the TypeScript `original?.name` comparison. Operation keys
/// are the Rust ledger namespace: `messaging.manage` for rooms and
/// `messaging.team-manage` for teams.
async fn messaging_manage_purpose(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    key: &str,
    company: &CompanyId,
    id: &str,
    name: &str,
    members: &[String],
    is_team: bool,
) -> Result<CapabilityPurpose, Error> {
    let operation = if is_team {
        "messaging.team-manage"
    } else {
        "messaging.manage"
    };
    let replay: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(operation)
    .bind(current.user_id().as_str())
    .bind(id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    if replay.is_some() {
        return Ok(CapabilityPurpose::History);
    }
    let stored_name: Option<String> = if is_team {
        sqlx::query_scalar("SELECT name FROM messaging_teams WHERE id=$1 AND company_id=$2")
    } else {
        sqlx::query_scalar("SELECT name FROM messaging_rooms WHERE id=$1 AND company_id=$2")
    }
    .bind(id)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    let stored_members: Vec<String> = if is_team {
        sqlx::query_scalar("SELECT user_id FROM messaging_team_members WHERE team_id=$1")
    } else {
        sqlx::query_scalar("SELECT user_id FROM messaging_room_members WHERE room_id=$1")
    }
    .bind(id)
    .fetch_all(&mut *connection)
    .await?;
    Ok(if stored_name.as_deref() == Some(name)
        && members.iter().all(|user| stored_members.contains(user))
    {
        CapabilityPurpose::SettleExisting
    } else {
        CapabilityPurpose::NewWork
    })
}

async fn require_messaging_capability(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
    purpose: CapabilityPurpose,
) -> Result<(), Error> {
    let company = &current.selection().workspace().company_id;
    let mode = crate::messaging_attachment_history::messaging_attachment_package_mode(
        &std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
    )?;
    if mode != PackageEnforcementMode::Disabled {
        require_selected_actor_current(connection, current, now).await?;
        if std::env::var("NODE_ENV").as_deref() == Ok("production")
            && !crate::messaging_attachment_history::scheduled_pilot_module_released(
                connection, company, "collaboration", TimestampMillis::new(now),
            ).await?
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden, "FEATURE_COMING_SOON",
                "Messages is not released for this Company.",
            ).into());
        }
        let catalogue = current_package_catalogue()?;
        PgCapabilityDecisionReader::new(company.clone(), connection, &catalogue)
            .require("work.messages", purpose, mode, TimestampMillis::new(now))
            .await?;
    }
    Ok(())
}

fn is_messaging_team_create(command: &MessagingHttpCommand) -> bool {
    matches!(command, MessagingHttpCommand::Team(
        erpx_collaboration_server::public::messaging_teams::Change::CreateTeam { .. }
    ))
}

async fn create_messaging_team_owned(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    scope: erpx_collaboration_server::public::messaging_teams::MessagingScope,
    key: &erpx_platform_shared_server::public::CommandKey,
    name: &str,
    members: &[String],
    now: i64,
) -> Result<erpx_collaboration_server::public::messaging_teams::Receipt, Error> {
    use erpx_collaboration_server::public::messaging_teams::{Change, Receipt, team_name};
    use erpx_workflow_server::public::commands::{CommandJson, command_fingerprint};

    const OPERATION: &str = "messaging.team-create";
    let company = &current.selection().workspace().company_id;
    crate::messaging_attachment_leases::lock_messaging_attachment_company_grants(connection, company).await?;
    let team_id = format!("team-{}", key.as_str());
    let stored: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT request_hash, result_json, authority_json::jsonb->>'companyId'
         FROM command_receipts
         WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4
           AND EXISTS(SELECT 1 FROM messaging_teams WHERE id=$4 AND company_id=$5)
         FOR SHARE",
    )
    .bind(key.as_str()).bind(OPERATION).bind(current.user_id().as_str())
    .bind(&team_id).bind(company.as_str()).fetch_optional(&mut *connection).await?;
    let purpose = if stored.is_some() { CapabilityPurpose::History } else { CapabilityPurpose::NewWork };
    require_messaging_capability(connection, current, now, purpose).await?;

    if let Some((hash, data, historical_company)) = stored
        && historical_company.is_some()
    {
        #[derive(serde::Serialize)]
        struct LegacyTeamInput<'a> {
            name: &'a str,
            members: Vec<&'a str>,
        }
        let conflict = || BusinessError::new(
            FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", "This command key belongs to another request.",
        );
        let result: serde_json::Value = serde_json::from_str(data.as_deref().ok_or_else(conflict)?)
            .map_err(|_| conflict())?;
        let general_id = format!("general-{}", key.as_str());
        let name = team_name(name)?;
        if members.len() > 100 || members.iter().any(|id| !(1..=160).contains(&id.encode_utf16().count())) {
            return Err(conflict().into());
        }
        let mut members: Vec<_> = members.iter().map(String::as_str).collect();
        members.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        members.dedup();
        let input = serde_json::to_string(&LegacyTeamInput { name: &name, members })
            .map_err(|_| conflict())?;
        let input = CommandJson::parse(&input)?;
        if historical_company.as_deref() != Some(company.as_str())
            || result != serde_json::json!({"id":team_id, "roomId":general_id})
            || hash != command_fingerprint(
                &social_home::legacy_command_actor(current), OPERATION, &team_id, &input,
            )?
        {
            return Err(conflict().into());
        }
        return Ok(Receipt { id: team_id, version: 1, status: "created" });
    }

    let mut unit = PgMessagingTeamUnit::new(connection, scope, key.clone());
    let receipt = execute_team(&mut unit, key, Change::CreateTeam {
        name: name.to_owned(), members: members.to_vec(),
    }).await?;
    require_messaging_capability(connection, current, now, purpose).await?;
    Ok(receipt)
}

pub struct MessagingService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: SocialConfiguration,
    control: erpx_platform_runtime_server::public::postgres::DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> MessagingService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: SocialConfiguration,
        control: erpx_platform_runtime_server::public::postgres::DatabasePool,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            control,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: MessagingReadKind,
    ) -> Result<MessagingHttpReadReply, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let control = self.control.clone();
        let expected = company.clone();
        let page_read = matches!(
            &kind,
            MessagingReadKind::Overview
                | MessagingReadKind::History { .. }
                | MessagingReadKind::Members { .. }
        );
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if !page_read && request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: if page_read {
                        erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::SelectedAssignment
                    } else {
                        "records.read".into()
                    },
                    module: (!page_read).then(|| "collaboration".into()),
                    destination: "messaging".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let control = control.clone();
                    Box::pin(async move {
                        let selected_company = &current.selection().workspace().company_id;
                        if current.holding_id() != &holding || (!page_read && selected_company != &company) {
                            return Err(scope_error().into());
                        }
                        let company = selected_company.clone();
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let scope = messaging_scope(current, &company, name, now)?;
                        Ok(match kind {
                            MessagingReadKind::Overview => {
                                let purchase =
                                    messaging_purchase_access(connection, current, now).await?;
                                if purchase.as_ref().is_some_and(|access| !access.history) {
                                    return Ok(MessagingHttpReadReply::Overview(Box::new(
                                        MessagingOverviewData {
                                            teams: Vec::new(),
                                            rooms: Vec::new(),
                                            purchase,
                                        },
                                    )));
                                }
                                if purchase.as_ref().is_none_or(|access| access.new_work) {
                                    erpx_organization_server::public::organization_nodes::ensure_organization_channels(
                                        connection, &company, now,
                                    )
                                    .await?;
                                }
                                let mut rooms =
                                    PgMessagingUnit::read_only(connection, scope.clone());
                                let rooms = rooms.overview().await?;
                                let rooms = decorate_direct_room_names(
                                    &control,
                                    current.user_id().as_str(),
                                    rooms,
                                )
                                .await?;
                                let teams = messaging_overview_teams(connection, &company, current.user_id().as_str()).await?;
                                MessagingHttpReadReply::Overview(Box::new(MessagingOverviewData {
                                    teams,
                                    rooms,
                                    purchase,
                                }))
                            }
                            MessagingReadKind::History {
                                room_id,
                                before,
                                after,
                                limit,
                            } => {
                                require_messaging_read_history(connection, current, now).await?;
                                let mut unit = PgMessagingUnit::read_only(connection, scope);
                                let room = unit.room(&room_id).await?.map(|room| room_view(&room));
                                let following = after.is_some();
                                let mut messages = unit.history(&room_id, before, after, limit + 1).await?;
                                let has_more = messages.len() > limit;
                                if has_more {
                                    if following {
                                        messages.truncate(limit);
                                    } else {
                                        messages.remove(0);
                                    }
                                }
                                let ids: Vec<String> =
                                    messages.iter().map(|message| message.id.clone()).collect();
                                let files = unit.files_for_messages(&ids).await?;
                                let messages: Vec<serde_json::Value> = messages
                                    .iter()
                                    .map(|message| {
                                        let mut value = serde_json::to_value(message)
                                            .map_err(|_| unavailable())?;
                                        let row_files: Vec<serde_json::Value> = files
                                            .iter()
                                            .filter(|file| {
                                                file.get("message_id").and_then(|id| id.as_str())
                                                    == Some(message.id.as_str())
                                            })
                                            .cloned()
                                            .collect();
                                        if let Some(object) = value.as_object_mut() {
                                            object.insert(
                                                "files".into(),
                                                serde_json::Value::Array(row_files),
                                            );
                                        }
                                        Ok(value)
                                    })
                                    .collect::<Result<Vec<_>, BusinessError>>()
                                    .map_err(Error::Business)?;
                                let room = room.ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "NOT_FOUND",
                                        "Not found.",
                                    )
                                })?;
                                MessagingHttpReadReply::History(Box::new(MessagingHistoryData {
                                    room,
                                    messages,
                                    has_more,
                                }))
                            }
                            MessagingReadKind::Members { id, is_team } => {
                                require_messaging_read_history(connection, current, now).await?;
                                let visible = if is_team {
                                    PgMessagingTeamUnit::read_only(connection, scope)
                                        .visible_team_members(&id)
                                        .await?
                                } else {
                                    PgMessagingUnit::read_only(connection, scope)
                                        .visible_room_members(&id)
                                        .await?
                                };
                                let (detail, ids) = visible.ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "CHAT_NOT_FOUND",
                                        "This conversation is unavailable.",
                                    )
                                })?;
                                let members = messaging_member_names(&control, &ids).await?;
                                MessagingHttpReadReply::Members(Box::new(MessagingMembersData {
                                    id,
                                    is_team,
                                    members,
                                    detail,
                                }))
                            }
                            MessagingReadKind::TeamChannels { team_id } => {
                                let mut teams = PgMessagingTeamUnit::read_only(connection, scope);
                                let team = teams.team(&team_id).await?.ok_or_else(|| {
                                    BusinessError::new(
                                        FailureKind::NotFound,
                                        "NOT_FOUND",
                                        "Not found.",
                                    )
                                })?;
                                let channels = teams.channels(&team_id, 100).await?;
                                MessagingHttpReadReply::Channels(Box::new(MessagingChannelsData {
                                    team,
                                    channels,
                                }))
                            }
                        })
                    })
                },
            )
            .await
    }

    /// Native people picker. A team-filtered read keeps the retained Messages
    /// `history` purchase gate and the owner team-visibility rule before any
    /// row is returned. The Company, clock and viewer come from the
    /// authenticated Holding selection, never from the wire.
    pub async fn people(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        search: Option<String>,
        team_id: Option<String>,
    ) -> Result<Vec<Person>, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "messaging".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let search = search.clone();
                    let team_id = team_id.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        if team_id.is_some() {
                            let purchase =
                                messaging_purchase_access(connection, current, now).await?;
                            if let Some(access) = purchase {
                                if !access.history {
                                    return Err(BusinessError::new(
                                        FailureKind::Forbidden,
                                        access.codes.history.as_code(),
                                        "This package does not permit the requested work.",
                                    )
                                    .into());
                                }
                            }
                        }
                        let viewer = current.user_id().as_str().to_owned();
                        let rows = fetch_active_people(
                            connection,
                            company.as_str(),
                            now,
                            &viewer,
                            team_id.as_deref(),
                        )
                        .await?;
                        Ok(project_people(rows, search.as_deref(), team_id.as_deref())?)
                    })
                },
            )
            .await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        command: MessagingHttpCommand,
        key: erpx_platform_shared_server::public::CommandKey,
    ) -> Result<MessagingHttpReceipt, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let mark_read = matches!(
            command,
            MessagingHttpCommand::Room(
                erpx_collaboration_server::public::messaging_native::Change::MarkRead { .. }
            )
        );
        let create_team = is_messaging_team_create(&command);
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if !create_team && request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: if mark_read { "records.read" } else { "records.write" }.into(),
                    module: Some("collaboration".into()),
                    destination: "messaging".into(),
                    api: true,
                },
                MessagingTeamCreateSources(create_team),
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let command = command.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || (!create_team && current.selection().workspace().company_id != company)
                        {
                            return Err(scope_error().into());
                        }
                        let company = current.selection().workspace().company_id.clone();
                        let now = clock.now().get();
                        if mark_read {
                            require_messaging_read_history(connection, current, now).await?;
                        }
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let scope = messaging_scope(current, &company, name, now)?;
                        Ok(match command {
                            MessagingHttpCommand::Room(change) => {
                                lock_messaging_sources(connection).await?;
                                if let erpx_collaboration_server::public::messaging_native::Change::ManageRoom { room_id, name, members, .. } = &change {
                                    let purpose = messaging_manage_purpose(connection, current, key.as_str(), &company, room_id, name, members, false).await?;
                                    require_messaging_capability(connection, current, now, purpose).await?;
                                }
                                let mut unit = PgMessagingUnit::new(connection, scope, key.clone());
                                let receipt = execute_room(&mut unit, &key, change).await?;
                                MessagingHttpReceipt::Room { receipt }
                            }
                            MessagingHttpCommand::Team(
                                erpx_collaboration_server::public::messaging_teams::Change::CreateTeam { name, members }
                            ) => MessagingHttpReceipt::Team {
                                receipt: create_messaging_team_owned(connection, current, scope, &key, &name, &members, now).await?,
                            },
                            MessagingHttpCommand::Team(change) => {
                                lock_messaging_team_sources(connection).await?;
                                if let erpx_collaboration_server::public::messaging_teams::Change::ManageTeam { team_id, name, members, .. } = &change {
                                    let purpose = messaging_manage_purpose(connection, current, key.as_str(), &company, team_id, name, members, true).await?;
                                    require_messaging_capability(connection, current, now, purpose).await?;
                                }
                                let mut unit =
                                    PgMessagingTeamUnit::new(connection, scope, key.clone());
                                let receipt = execute_team(&mut unit, &key, change).await?;
                                MessagingHttpReceipt::Team { receipt }
                            }
                        })
                    })
                },
            )
            .await
    }

    pub async fn discard(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        file_id: String,
        reason: String,
        key: erpx_platform_shared_server::public::CommandKey,
    ) -> Result<MessagingFileDiscardReceipt, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected || !request.mutation {
                        return Err(scope_error());
                    }
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.write".into(),
                    module: Some("collaboration".into()),
                    destination: "messaging".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    let file_id = file_id.clone();
                    let reason = reason.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        current.require_permission("records.write")?;
                        current.require_permission("records.read")?;
                        let now = clock.now().get();
                        let name =
                            display_name(connection, &company, current.user_id().as_str()).await;
                        let actor = MessagingActor {
                            user_id: current.user_id().as_str().to_owned(),
                            display_name: name,
                            company_id: company.as_str().to_owned(),
                        };
                        // Retained order: Company package fence before the
                        // Messaging/owner source locks.
                        let mut purchase = begin_messaging_file_discard_purchase(
                            connection,
                            &holding,
                            &company,
                            key.as_str(),
                        )
                        .await?;
                        lock_messaging_sources(connection).await?;
                        sqlx::query("LOCK TABLE messaging_files IN SHARE ROW EXCLUSIVE MODE")
                            .execute(&mut *connection)
                            .await?;
                        let authority = MessageFileWithdrawAuthority {
                            company_id: company.clone(),
                            current,
                        };
                        let port = MessageFileDiscardFilesPort {
                            authority: &authority,
                        };
                        let receipt = discard_file(
                            connection,
                            &actor,
                            current.selection().assignment().id.as_str(),
                            key.as_str(),
                            &file_id,
                            &reason,
                            now,
                            &port,
                        )
                        .await?;
                        if let Some((mut boundary, catalogue)) = purchase.take() {
                            boundary.complete(connection, &holding, &catalogue).await?;
                        }
                        Ok(MessagingFileDiscardReceipt {
                            id: receipt.id,
                            state: receipt.state,
                        })
                    })
                },
            )
            .await
    }
}

pub struct MessagingBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<MessagingService<C>>,
}

impl<C: Clock + Send + Sync + 'static> MessagingBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<MessagingService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        page_read: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company = self.service.company().clone();
        let selected = if page_read {
            let captured = CapturedHoldingMutation::capture(headers, branch, department);
            if headers.contains_key("x-erpx-context-company") {
                captured.resolve_rendered_read()?
            } else {
                captured.resolve_read(company)?
            }
        } else {
            HoldingWorkspaceRequest {
                company_id: company,
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            }
        };
        Ok((inbound.into_proof(), selected))
    }

    fn mutation_context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let company =
            unique_request_header(headers, "x-erpx-context-company")?.ok_or_else(scope_error)?;
        if company != self.service.company().as_str() {
            return Err(scope_error());
        }
        let assignment =
            unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(scope_error)?;
        let revision: i64 = unique_request_header(headers, "x-erpx-context-revision")?
            .ok_or_else(scope_error)?
            .parse()
            .map_err(|_| scope_error())?;
        let assignment_version: i64 =
            unique_request_header(headers, "x-erpx-context-assignment-version")?
                .ok_or_else(scope_error)?
                .parse()
                .map_err(|_| scope_error())?;
        if !(1..=9_007_199_254_740_991).contains(&revision)
            || !(1..=9_007_199_254_740_991).contains(&assignment_version)
        {
            return Err(scope_error());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: Some(
                    erpx_identity_access_server::public::work_context::ExpectedWorkSelection {
                        revision,
                        assignment_id: erpx_platform_shared_server::public::AssignmentId::new(assignment)?,
                        assignment_version,
                    },
                ),
                mutation: true,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> MessagingHttpBackend for MessagingBackend<C> {
    fn read<'a>(
        &'a self,
        request: MessagingHttpReadRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingHttpReadReply> {
        Box::pin(async move {
            let page_read = matches!(
                &request.kind,
                MessagingReadKind::Overview
                    | MessagingReadKind::History { .. }
                    | MessagingReadKind::Members { .. }
            );
            let (proof, selection) = self.context(request.headers, page_read)?;
            self.service
                .read(request.host, proof, selection, request.kind)
                .await
                .map_err(business)
        })
    }

    fn people<'a>(
        &'a self,
        request: MessagingPeopleRequest<'a>,
    ) -> MessagingHttpFuture<'a, Vec<Person>> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .people(
                    request.host,
                    proof,
                    selection,
                    request.search.map(str::to_owned),
                    request.team_id.map(str::to_owned),
                )
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: MessagingHttpCommandRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingHttpReceipt> {
        Box::pin(async move {
            let mark_read = matches!(
                request.command,
                MessagingHttpCommand::Room(
                    erpx_collaboration_server::public::messaging_native::Change::MarkRead { .. }
                )
            );
            let (proof, selection) = self.context(request.headers, mark_read || is_messaging_team_create(&request.command))?;
            self.service
                .command(request.host, proof, selection, request.command, request.key)
                .await
                .map_err(business)
        })
    }

    fn attachment<'a>(
        &'a self,
        request: MessagingHttpAttachmentRequest<'a>,
        files: &'a dyn MessagingFilesPort,
    ) -> MessagingHttpFuture<'a, MessagingAttachmentReply> {
        Box::pin(async move {
            let MessagingHttpAttachmentRequest {
                host,
                holding_slug,
                headers,
                kind,
                ..
            } = request;
            Ok(match kind {
                MessagingAttachmentKind::Bind {
                    room_id,
                    attachment_set_ids,
                    message_id,
                } => MessagingAttachmentReply::Bound(
                    files
                        .bind(MessagingFilesBindRequest {
                            host,
                            holding_slug,
                            headers,
                            room_id,
                            attachment_set_ids,
                            message_id,
                        })
                        .await?,
                ),
                MessagingAttachmentKind::Content { file_id, variant } => {
                    MessagingAttachmentReply::Content(
                        files
                            .content(MessagingFilesContentRequest {
                                host,
                                holding_slug,
                                headers,
                                file_id,
                                variant,
                            })
                            .await?,
                    )
                }
            })
        })
    }

    fn discard<'a>(
        &'a self,
        request: MessagingFileDiscardRequest<'a>,
    ) -> MessagingHttpFuture<'a, MessagingFileDiscardReceipt> {
        Box::pin(async move {
            let (proof, selection) = self.mutation_context(request.headers)?;
            self.service
                .discard(
                    request.host,
                    proof,
                    selection,
                    request.file_id.to_owned(),
                    request.reason.to_owned(),
                    request.key,
                )
                .await
                .map_err(business)
        })
    }
}

/// Composition-owned Messaging attachment audience. It re-resolves the exact
/// current Account/Holding session through the same authorizer as Messaging
/// reads, then rechecks current conversation membership on the caller's
/// existing Holding unit. It never commits that unit.
pub struct CompositionMessagingFilesAudience {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    holding: HoldingId,
    company: CompanyId,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl CompositionMessagingFilesAudience {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        authorizer: Arc<HoldingWorkAuthorizer>,
        holding: HoldingId,
        company: CompanyId,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            policy,
            scopes,
            authorizer,
            holding,
            company,
            clock,
        }
    }
    fn resolve_actor<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        verify_rendered_selection: bool,
    ) -> MessagingFilesFuture<'a, MessagingFilesActor> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let (branch_slug, department_slug) = self.scopes.slugs(headers)?;
            let expected = self.company.clone();
            let company = self.company.clone();
            let holding = self.holding.clone();
            let rendered = verify_rendered_selection.then(|| {
                CapturedHoldingMutation::capture(headers, branch_slug.clone(), department_slug.clone())
            });
            let clock = self.clock.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    host,
                    inbound.into_proof(),
                    move || {
                        if let Some(rendered) = rendered {
                            return rendered.resolve_read(expected);
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: expected,
                            branch_slug,
                            department_slug,
                            expected: None,
                            mutation: false,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: "records.read".into(),
                        module: Some("collaboration".into()),
                        destination: "messaging".into(),
                        api: true,
                    },
                    CollaborationSources,
                    move |connection, current| {
                        let company = company.clone();
                        let holding = holding.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope_error().into());
                            }
                            if verify_rendered_selection {
                                require_messaging_read_history(connection, current, clock.now().get()).await?;
                            }
                            Ok(MessagingFilesActor {
                                company_id: company,
                                user_id: current.user_id().as_str().to_owned(),
                            })
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

impl MessagingFilesAudience for CompositionMessagingFilesAudience {
    fn current<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MessagingFilesFuture<'a, MessagingFilesActor> {
        self.resolve_actor(host, headers, false)
    }

    fn current_read<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> MessagingFilesFuture<'a, MessagingFilesActor> {
        self.resolve_actor(host, headers, true)
    }

    fn require_read_room<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
    ) -> MessagingFilesFuture<'a, ()> {
        use erpx_collaboration_server::public::messaging_attachment_source::may_read_messaging_attachment_room;
        use erpx_platform_shared_server::public::{RecordId, UserId};

        Box::pin(async move {
            let room = RecordId::new(room_id)?;
            let user = UserId::new(&actor.user_id)?;
            if !may_read_messaging_attachment_room(connection, &actor.company_id, &room, &user)
                .await
                .map_err(|_| unavailable())?
            {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "CHAT_NOT_FOUND",
                    "This conversation is unavailable.",
                ));
            }
            Ok(())
        })
    }

    fn require_room<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a MessagingFilesActor,
        room_id: &'a str,
    ) -> MessagingFilesFuture<'a, ()> {
        Box::pin(async move {
            let member: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM messaging_room_members m \
                 JOIN messaging_rooms r ON r.id=m.room_id AND r.company_id=$3 \
                 WHERE m.room_id=$1 AND m.user_id=$2)",
            )
            .bind(room_id)
            .bind(&actor.user_id)
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
            if !member {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "MESSAGING_ROOM_FORBIDDEN",
                    "Choose a conversation you belong to.",
                ));
            }
            Ok(())
        })
    }
}

/// Files owner authority for a Messaging unsent-file discard. The current
/// Account/Holding/Company scope and the `collaboration` module are required,
/// and the exact `messaging_room` target must stay in this Company. Room
/// membership is rechecked by the Messaging unit before and after the Files
/// write; this port never mints a Customer, Account or File permission.
struct MessageFileWithdrawAuthority<'a> {
    company_id: CompanyId,
    current: &'a AuthorizedWorkContext,
}

impl MessageFileWithdrawAuthority<'_> {
    fn require(&self, target: &WithdrawTarget<'_>) -> Result<(), BusinessError> {
        if target.company_id != self.company_id.as_str() || target.target_type != "messaging_room" {
            return Err(scope_error());
        }
        self.current
            .require_permission("records.write")
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Forbidden,
                    "ATTACHMENT_FORBIDDEN",
                    "Your current assignment cannot discard this file.",
                )
            })?;
        self.current
            .require_permission("records.read")
            .map_err(|_| {
                BusinessError::new(
                    FailureKind::Forbidden,
                    "ATTACHMENT_FORBIDDEN",
                    "Your current assignment cannot discard this file.",
                )
            })?;
        if !self
            .current
            .modules()
            .iter()
            .any(|value| value == "collaboration")
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ATTACHMENT_FORBIDDEN",
                "Your current assignment cannot discard this file.",
            ));
        }
        Ok(())
    }
}

impl AttachmentWithdrawAuthority for MessageFileWithdrawAuthority<'_> {
    fn authorize_withdraw<'c>(
        &'c self,
        _connection: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.require(target)?;
            Ok(())
        })
    }

    fn revalidate_withdraw<'c>(
        &'c self,
        connection: &'c mut PgConnection,
        target: &'c WithdrawTarget<'c>,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.require(target).map_err(Error::Business)?;
            let now = self.current.expires_at();
            let sampled = sqlx::query_scalar::<_, i64>(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            )
            .fetch_one(&mut *connection)
            .await?;
            if sampled >= now {
                return Err(Error::Business(BusinessError::new(
                    FailureKind::Conflict,
                    "ATTACHMENT_WITHDRAW_AUTHORITY_CHANGED",
                    "The selected role or file record changed. Reload and retry.",
                )));
            }
            require_selected_actor_current(connection, self.current, sampled).await?;
            Ok(())
        })
    }
}

/// In-process Files owner port for the Messaging unit. It calls the Files
/// generic remove command on the caller's connection; both owners commit or
/// roll back together.
struct MessageFileDiscardFilesPort<'a> {
    authority: &'a MessageFileWithdrawAuthority<'a>,
}

impl MessagingFileDiscardPort for MessageFileDiscardFilesPort<'_> {
    fn withdraw<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        request: MessagingFileWithdrawRequest<'a>,
    ) -> erpx_collaboration_server::public::messaging_file_discard::MessagingFileDiscardFuture<'a, ()>
    {
        Box::pin(async move {
            withdraw_attachment(
                connection,
                self.authority,
                WithdrawAttachmentRequest {
                    actor_id: request.actor_id,
                    company_id: request.company_id,
                    link_id: request.link_id,
                    reason: request.reason,
                    command_key: request.command_key,
                    now: request.now,
                },
            )
            .await
            .map(|_| ())
            .map_err(business)
        })
    }
}

fn messaging_file_discard_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let raw =
        std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").unwrap_or_else(|_| "disabled".to_owned());
    let mode = match raw.as_str() {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").as_deref() != Ok("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Settle the existing Messages purchase obligation for an unsent file
/// discard. The boundary attaches to the Messaging serializable unit before the
/// owner write and re-evaluates `work.messages`/`settle-existing` afterwards.
async fn begin_messaging_file_discard_purchase(
    connection: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    key: &str,
) -> Result<Option<(PurchaseCommandBoundary, CommercialCatalogue)>, Error> {
    let mode = messaging_file_discard_mode().map_err(Error::Business)?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok(None);
    }
    let catalogue = current_package_catalogue().map_err(Error::Business)?;
    let purchase_key = format!("{key}:file-discard");
    let Some(mut boundary) = PurchaseCommandBoundary::new(
        mode,
        purchase_key,
        PurchaseCommandScope {
            company_id: company.clone(),
            capability: "work.messages".into(),
            purpose: CapabilityPurpose::SettleExisting,
        },
    )
    .map_err(Error::Business)?
    else {
        return Ok(None);
    };
    boundary.begin(connection, holding, &catalogue).await?;
    Ok(Some((boundary, catalogue)))
}

fn inbox_scope(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    now: i64,
) -> Result<erpx_collaboration_server::public::inbox::InboxScope, BusinessError> {
    erpx_collaboration_server::public::inbox::InboxScope::new(
        company.as_str(),
        current.user_id().as_str(),
        current.selection().assignment().id.as_str(),
        now,
    )
    .map(|scope| scope.assignment_version(current.selection().assignment().version))
}

pub struct InboxService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: SocialConfiguration,
    clock: Arc<C>,
    field_sources: Option<crate::field_inbox_read::InboxSources>,
}

#[derive(Clone)]
struct CanonicalInboxSources(Option<crate::field_inbox_read::InboxSources>);

impl HoldingWorkSourcePreparation for CanonicalInboxSources {
    fn prepare<'c>(&'c self, connection: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        if let Some(field) = &self.0 {
            field.prepare(connection)
        } else {
            Box::pin(async { Ok(()) })
        }
    }
}

impl<C: Clock + Send + Sync + 'static> InboxService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: SocialConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
            field_sources: None,
        }
    }

    pub(crate) fn with_field_candidates(mut self, initial_count_enabled: bool) -> Self {
        self.field_sources = Some(crate::field_inbox_read::InboxSources {
            initial_count: initial_count_enabled.then(|| {
                crate::service_initial_physical_stock::ServiceInitialPhysicalStockEnvironment::new(
                    erpx_pms_server::public::initial_count_modules::InitialCountModuleMode::Development,
                    "private-development-initial-count".into(),
                    None,
                )
            }),
        });
        self
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    pub async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: erpx_collaboration_server::public::inbox::InboxReadKind,
    ) -> Result<erpx_collaboration_server::public::inbox::InboxHttpReadReply, Error> {
        use erpx_collaboration_server::public::inbox::{
            CalendarInboxTargets, ChainedInboxTargets, CommerceInboxTargets, CrmInboxTargets,
            CustomerInboxTargets, FinanceInboxTargets, GovernanceInboxTargets, InboxHttpReadReply, InboxNotificationQuery, InboxReadKind,
            InventoryInboxTargets, LearningInboxTargets, OperationsInboxTargets, PayrollInboxTargets,
            PeopleInboxTargets, PgInboxTargets, PgInboxUnit, ProcurementInboxTargets, QualityInboxTargets,
            RecordsInboxTargets, SupportInboxTargets, TalentInboxTargets, WorkflowInboxTargets,
        };
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        let notifications = matches!(&kind, InboxReadKind::Notifications { .. });
        let selected_only = notifications
            || matches!(&kind, InboxReadKind::Notices | InboxReadKind::Notice { .. });
        let field_sources = self
            .field_sources
            .as_ref()
            .filter(|_| matches!(&kind, InboxReadKind::Summary | InboxReadKind::Notifications { .. }))
            .cloned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: if selected_only {
                        erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::SelectedAssignment
                    } else {
                        "records.read".into()
                    },
                    module: (!selected_only).then(|| "collaboration".into()),
                    destination: "inbox".into(),
                    api: true,
                },
                CanonicalInboxSources(field_sources.clone()),
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let field_sources = field_sources.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let scope = inbox_scope(current, &workspace.company_id, now)?;
                        // Personal delivery authority comes from the signed selected
                        // recipient and the notice or Calendar owner, independently of Records.
                        if let InboxReadKind::Notifications { view, category, search, cursor, limit } = &kind
                            && !(current.has_permission("records.read")
                                && current.modules().iter().any(|module| module == "collaboration"))
                        {
                            let mut targets = CalendarInboxTargets::new();
                            let page = PgInboxUnit::new(connection, scope, &mut targets)
                                .for_personal_deliveries()
                                .notifications(InboxNotificationQuery {
                                    view: view.clone(),
                                    category: category.clone(),
                                    search: search.clone(),
                                    cursor: cursor.clone(),
                                    limit: *limit,
                                })
                                .await?;
                            return Ok(InboxHttpReadReply::Page(Box::new(page)));
                        }
                        let social_posts = Arc::new(social_home::InboxSocialPosts::new(current, now)?);
                        let mut targets = PgInboxTargets::with_delegate(
                            workspace.branch_id.as_ref().map(|id| id.as_str()),
                            workspace.department_id.as_ref().map(|id| id.as_str()),
                            ChainedInboxTargets::chain(vec![
                                Box::new(CalendarInboxTargets::new()),
                                Box::new(
                                    CrmInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    CommerceInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    FinanceInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    PayrollInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    PeopleInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    SupportInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    ProcurementInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    InventoryInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    QualityInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    TalentInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    LearningInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                Box::new(
                                    OperationsInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str()))
                                    .selected_post_policy(now, social_posts.clone()),
                                ),
                                // Records settles last: the people delegate earlier in the
                                // chain keeps settling leave/expense as today, while the
                                // records delegate adds request plus the oracle-faithful
                                // purchase-gated leave/expense arms (proven in isolation,
                                // available for cutover reorder).
                                Box::new(
                                    RecordsInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                // Governance settles invisible rows to None (like people,
                                // not Err like the purchase delegates), so placement is
                                // order-free; last keeps the diff minimal.
                                Box::new(
                                    GovernanceInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                // Customer oracles throw on denied rows (no drop arms),
                                // so this delegate settles last like the other
                                // Err-style purchase delegates.
                                Box::new(
                                    CustomerInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str())),
                                ),
                                // Workflow closes the delegate families. Its
                                // collaboration_action arm was cut: PgInboxTargets
                                // retains a dedicated read for that type and
                                // intercepts it before any delegate.
                                Box::new(
                                    WorkflowInboxTargets::new(
                                        workspace.branch_id.as_ref().map(|id| id.as_str()),
                                        workspace.department_id.as_ref().map(|id| id.as_str()),
                                    )
                                    .assignment(Some(selected.assignment().id.as_str()))
                                    .selected_post_policy(now, social_posts)
                                    .selected_handbook_access(
                                        current.has_permission("module.collaboration.read")
                                            && current.modules().iter().any(|module| module == "collaboration"),
                                        selected.assignment().role == "holding_owner",
                                    ),
                                ),
                            ]),
                        )
                        .assignment(Some(selected.assignment().id.as_str()))
                        .selected_at(now);
                        let field_purchase = if field_sources.is_some() {
                            Some(erpx_commercial_server::public::purchases::bind_purchase_read_sources(connection).await?)
                        } else {
                            None
                        };
                        let mut field_targets = match (&field_sources, &field_purchase) {
                            (Some(sources), Some(purchase)) => Some(
                                crate::field_inbox_read::CanonicalFieldInboxTargets::new(
                                    current,
                                    crate::field_collaboration_command::FieldCollaborationTarget {
                                        holding,
                                        company: workspace.company_id.clone(),
                                        clock: clock.clone(),
                                        catalogue: Arc::new(current_package_catalogue()?),
                                    },
                                    purchase,
                                    sources,
                                ),
                            ),
                            _ => None,
                        };
                        let mut unit = PgInboxUnit::new(connection, scope, &mut targets);
                        if let Some(field) = field_targets.as_mut() {
                            unit = unit.with_field_targets(field);
                        }
                        Ok(match kind {
                            InboxReadKind::Summary => {
                                InboxHttpReadReply::Summary(Box::new(unit.summary().await?))
                            }
                            InboxReadKind::Notifications {
                                view,
                                category,
                                search,
                                cursor,
                                limit,
                            } => InboxHttpReadReply::Page(Box::new(
                                unit.notifications(InboxNotificationQuery {
                                    view,
                                    category,
                                    search,
                                    cursor,
                                    limit,
                                })
                                .await?,
                            )),
                            InboxReadKind::People { query } => InboxHttpReadReply::People(
                                serde_json::to_value(unit.people(&query).await?)
                                    .map_err(|_| unavailable())?,
                            ),
                            InboxReadKind::Notices => InboxHttpReadReply::Notices(
                                serde_json::to_value(unit.notices().await?)
                                    .map_err(|_| unavailable())?,
                            ),
                            InboxReadKind::Notice { id } => InboxHttpReadReply::Notice(
                                serde_json::to_value(unit.notice(&id).await?)
                                    .map_err(|_| unavailable())?,
                            ),
                        })
                    })
                },
            )
            .await
    }

    pub async fn write(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: erpx_collaboration_server::public::inbox_post_http::InboxWriteKind,
        key: String,
    ) -> Result<erpx_collaboration_server::public::inbox_post_http::InboxWriteReply, Error> {
        let holding = self.configuration.holding.clone();
        let clock = self.clock.clone();
        // State changes resolve staff sources and may delegate to the Field
        // owner, so they prepare the same source locks as the read unit;
        // notice sends need none.
        let field_sources = self
            .field_sources
            .clone()
            .filter(|_| matches!(kind, erpx_collaboration_server::public::inbox_post_http::InboxWriteKind::ChangeState { .. }));
        let initial_count = field_sources
            .as_ref()
            .and_then(|sources| sources.initial_count.clone());
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: erpx_identity_access_server::public::effective_authority::WorkPermissionRequirement::SelectedAssignment,
                    module: None,
                    destination: "inbox".into(),
                    api: true,
                },
                CanonicalInboxSources(field_sources.clone()),
                move |connection, current| {
                    let holding = holding.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    let key = key.clone();
                    let initial_count = initial_count.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope_error().into());
                        }
                        let workspace = current.selection().workspace();
                        let assignment = current.selection().assignment();
                        let actor =
                            erpx_collaboration_server::public::inbox_post_http::InboxActor {
                                company_id: workspace.company_id.as_str().to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                role: assignment.role.clone(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                can_broadcast: current.has_permission("inbox.notice.broadcast"),
                                assignment_id: assignment.id.as_str().to_owned(),
                            };
                        let now = clock.now().get();
                        let mut repository =
                            erpx_collaboration_server::public::inbox_post_http::PgInboxWriteRepository::new(
                                Arc::new(InboxAudience),
                            );
                        Ok(match kind {
                            erpx_collaboration_server::public::inbox_post_http::InboxWriteKind::SendNotice(input) => {
                                erpx_collaboration_server::public::inbox_post_http::InboxWriteReply::Notice(
                                    erpx_collaboration_server::public::inbox_post_http::send_notice_for_actor(
                                        Some(connection),
                                        &mut repository,
                                        &actor,
                                        &input,
                                        &key,
                                        now,
                                    )
                                    .await?,
                                )
                            }
                            erpx_collaboration_server::public::inbox_post_http::InboxWriteKind::ChangeState { id, state } => {
                                let mut visibility =
                                    InboxStaffVisibility::new(current, &actor, now)?;
                                let mut field = InboxFieldState {
                                    current,
                                    target: crate::field_collaboration_command::FieldCollaborationTarget {
                                        holding: holding.clone(),
                                        company: workspace.company_id.clone(),
                                        clock: clock.clone(),
                                        catalogue: Arc::new(current_package_catalogue()?),
                                    },
                                    initial_count: initial_count.clone(),
                                };
                                erpx_collaboration_server::public::inbox_post_http::InboxWriteReply::State(
                                    erpx_collaboration_server::public::inbox_post_http::change_inbox_state(
                                        Some(connection),
                                        &mut repository,
                                        &mut visibility,
                                        &mut field,
                                        &actor,
                                        &id,
                                        state,
                                        &key,
                                        now,
                                    )
                                    .await?,
                                )
                            }
                        })
                    })
                },
            )
            .await
    }
}

pub struct InboxBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<InboxService<C>>,
}

impl<C: Clock + Send + Sync + 'static> InboxBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<InboxService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        let selected = if headers.contains_key("x-erpx-context-company") {
            captured.resolve_rendered_read()?
        } else {
            captured.resolve_read(self.service.company().clone())?
        };
        Ok((inbound.into_proof(), selected))
    }
}

impl<C: Clock + Send + Sync + 'static> erpx_collaboration_server::public::inbox::InboxHttpBackend
    for InboxBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_collaboration_server::public::inbox::InboxHttpReadRequest<'a>,
    ) -> erpx_collaboration_server::public::inbox::InboxHttpFuture<
        'a,
        erpx_collaboration_server::public::inbox::InboxHttpReadReply,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .read(request.host, proof, selection, request.kind)
                .await
                .map_err(business)
        })
    }
}

/// Identity `pc_role_allows_query` (`SQL_ROLE_ALLOWS_QUERY`), `?` renumbered.
const INBOX_SQL_ROLE_ALLOWS: &str = "SELECT 1 WHERE iam_role_allows($1,$2,$3)";
/// Organization `AUDIENCE_NODE_SQL` (native_lane_23 postgres), `?` renumbered.
const INBOX_SQL_AUDIENCE_NODE: &str =
    "SELECT id,kind,branch_id FROM organization_nodes WHERE id=$1 AND company_id=$2 AND status='active'";
/// Identity `pc_inbox_audience_recipients` (`SQL_INBOX_AUDIENCE_RECIPIENTS`), `?`
/// renumbered in bind order: company, now, now, kind, kind, id, id, kind, id, id.
const INBOX_SQL_AUDIENCE_RECIPIENTS: &str = r#"SELECT DISTINCT a.user_id FROM assignments a
        LEFT JOIN hr_people p ON p.company_id=a.company_id AND p.user_id=a.user_id AND p.merged_into_id IS NULL
 LEFT JOIN hr_engagements h ON h.company_id=p.company_id AND h.person_id=p.id AND h.status='active'
        WHERE a.company_id=$1 AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$2)
        AND iam_principal_active(a.user_id,a.company_id,$3)
        AND ($4='company' OR ($5='branch' AND (a.scope_node_id=$6 OR h.branch_id=$7))
             OR ($8='department' AND (a.scope_node_id=$9 OR h.department_id=$10)))
        ORDER BY a.user_id LIMIT 10001"#;
/// Identity `pc_active_recipients_json` (`SQL_ACTIVE_RECIPIENTS_JSON`), `?` renumbered.
const INBOX_SQL_ACTIVE_RECIPIENTS: &str =
    "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND user_id IN (SELECT jsonb_array_elements_text($2::jsonb))\n      AND revoked_at IS NULL AND iam_assignment_active(id,$3) AND iam_principal_active(user_id,company_id,$4)";

fn inbox_write_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_WRITE_UNAVAILABLE",
        "The native Inbox write is unavailable.",
    )
    .into()
}

/// Application-port future (`application::inbox_write::InboxWriteFuture`); the
/// public `InboxWriteFuture` name is the HTTP-layer alias over `BusinessError`.
type InboxAppFuture<'a, T> = std::pin::Pin<Box<dyn std::future::Future<Output = erpx_collaboration_server::public::inbox_post_http::InboxWriteResult<T>> + Send + 'a>>;

/// Composition audience delegate over the Holding unit, mirroring the retained
/// TS `collaboration-inbox-sources` adapters (identity owner1, organization
/// owner2) statement for statement on the caller's connection.
struct InboxAudience;

impl erpx_collaboration_server::public::inbox_post_http::InboxAudienceDelegate for InboxAudience {
    fn broadcast_permission<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
    ) -> InboxAppFuture<'a, bool> {
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            let found: Option<i32> = sqlx::query_scalar(INBOX_SQL_ROLE_ALLOWS)
                .bind(&actor.role)
                .bind(&actor.company_id)
                .bind("inbox.notice.broadcast")
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| inbox_write_unavailable())?;
            Ok(found.is_some())
        })
    }

    fn audience_node<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
        id: &'a str,
    ) -> InboxAppFuture<'a, Option<erpx_collaboration_server::public::inbox_post_http::AudienceNode>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            let row = sqlx::query_as::<_, (String, String, Option<String>)>(INBOX_SQL_AUDIENCE_NODE)
                .bind(id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| inbox_write_unavailable())?;
            Ok(row.map(|(_node_id, kind, branch_id)| {
                erpx_collaboration_server::public::inbox_post_http::AudienceNode {
                    kind,
                    branch_id,
                }
            }))
        })
    }

    fn audience_recipients<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
        kind: &'static str,
        id: &'a str,
        now: i64,
    ) -> InboxAppFuture<'a, Vec<String>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            sqlx::query_scalar::<_, String>(INBOX_SQL_AUDIENCE_RECIPIENTS)
                .bind(&actor.company_id)
                .bind(now)
                .bind(now)
                .bind(kind)
                .bind(kind)
                .bind(id)
                .bind(id)
                .bind(kind)
                .bind(id)
                .bind(id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| inbox_write_unavailable())
        })
    }

    fn active_recipients<'a>(
        &'a self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
        ids: &'a [String],
        now: i64,
    ) -> InboxAppFuture<'a, Vec<String>> {
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            let ids_json = serde_json::to_string(ids).map_err(|_| inbox_write_unavailable())?;
            sqlx::query_scalar::<_, String>(INBOX_SQL_ACTIVE_RECIPIENTS)
                .bind(&actor.company_id)
                .bind(ids_json)
                .bind(now)
                .bind(now)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| inbox_write_unavailable())
        })
    }
}

/// Retained visibility mapping shared by the staff port: a proved target
/// is visible, an owner denial (403/404), an absent target and an
/// unsupported source are not — exactly the read unit's per-row drop —
/// while storage and port failures still fail the command.
fn inbox_staff_visible(
    result: Result<
        Option<erpx_collaboration_server::public::inbox::InboxTarget>,
        BusinessError,
    >,
) -> Result<bool, Error> {
    match result {
        Ok(Some(_)) => Ok(true),
        Ok(None) => Ok(false),
        Err(error)
            if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
                || error.code == "INBOX_TARGET_SOURCE_UNSUPPORTED" =>
        {
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

/// Staff-source visibility port: the same owner-delegate chain the read
/// unit binds (`InboxService::read`), answering only visibility for the
/// retained `visibleNotifications` resolvers. Delegates ignore the
/// source version, so the candidate's absent version passes as 0.
struct InboxStaffVisibility {
    targets: erpx_collaboration_server::public::inbox::PgInboxTargets,
}

impl InboxStaffVisibility {
    fn new(
        current: &erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
        actor: &erpx_collaboration_server::public::inbox_post_http::InboxActor,
        now: i64,
    ) -> Result<Self, Error> {
        use erpx_collaboration_server::public::inbox::{
            CalendarInboxTargets, ChainedInboxTargets, CommerceInboxTargets, CrmInboxTargets,
            CustomerInboxTargets, FinanceInboxTargets, GovernanceInboxTargets,
            InventoryInboxTargets, LearningInboxTargets, OperationsInboxTargets,
            PayrollInboxTargets, PeopleInboxTargets, PgInboxTargets, ProcurementInboxTargets,
            QualityInboxTargets, RecordsInboxTargets, SupportInboxTargets, TalentInboxTargets,
            WorkflowInboxTargets,
        };
        let branch_id = actor.branch_id.as_deref();
        let department_id = actor.department_id.as_deref();
        let assignment_id = actor.assignment_id.as_str();
        let social_posts = Arc::new(social_home::InboxSocialPosts::new(current, now)?);
        Ok(Self {
            targets: PgInboxTargets::with_delegate(
                branch_id,
                department_id,
                ChainedInboxTargets::chain(vec![
                    Box::new(CalendarInboxTargets::new()),
                    Box::new(
                        CrmInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        CommerceInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        FinanceInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        PayrollInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        PeopleInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        SupportInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        ProcurementInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        InventoryInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        QualityInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        TalentInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        LearningInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        OperationsInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id))
                            .selected_post_policy(now, social_posts.clone()),
                    ),
                    // Records settles last among its pair: people keeps
                    // settling leave/expense as today, records adds request.
                    Box::new(
                        RecordsInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        GovernanceInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        CustomerInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id)),
                    ),
                    Box::new(
                        WorkflowInboxTargets::new(branch_id, department_id)
                            .assignment(Some(assignment_id))
                            .selected_post_policy(now, social_posts)
                            .selected_handbook_access(
                                current.has_permission("module.collaboration.read")
                                    && current
                                        .modules()
                                        .iter()
                                        .any(|module| module == "collaboration"),
                                actor.role == "holding_owner",
                            ),
                    ),
                ]),
            )
            .assignment(Some(assignment_id))
            .selected_at(now),
        })
    }
}

impl erpx_collaboration_server::public::inbox_post_http::InboxVisibilityPort
    for InboxStaffVisibility
{
    fn staff_visible<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
        candidate: &'a erpx_collaboration_server::public::inbox_post_http::CandidateFacts,
    ) -> InboxAppFuture<'a, bool> {
        use erpx_collaboration_server::public::inbox::InboxTargetPort as _;
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            let result = self
                .targets
                .target(
                    connection,
                    &actor.company_id,
                    &actor.user_id,
                    &candidate.source_type,
                    &candidate.source_id,
                    0,
                )
                .await;
            inbox_staff_visible(result)
        })
    }
}

/// Retained state body for the Field command: only the keys the caller
/// sent (`JSON.stringify(state)` in the retained client).
fn inbox_field_state_value(
    state: erpx_collaboration_server::public::inbox_post_http::InboxStateInput,
) -> serde_json::Value {
    let mut object = serde_json::Map::new();
    if let Some(read) = state.read {
        object.insert("read".into(), serde_json::Value::Bool(read));
    }
    if let Some(archived) = state.archived {
        object.insert("archived".into(), serde_json::Value::Bool(archived));
    }
    serde_json::Value::Object(object)
}

fn inbox_field_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "INBOX_SOURCE_CHANGED",
        "Refresh the Inbox and retry.",
    )
    .into()
}

/// The Field command's `{data}` receipt as the write port's receipt.
fn inbox_field_receipt(
    id: &str,
    value: &serde_json::Value,
) -> Result<erpx_collaboration_server::public::inbox_post_http::InboxStateReceipt, Error> {
    let data = value.get("data").ok_or_else(inbox_field_changed)?;
    if data.get("id").and_then(serde_json::Value::as_str) != Some(id) {
        return Err(inbox_field_changed());
    }
    let stamp = |key: &str| -> Result<Option<i64>, Error> {
        match data.get(key) {
            None | Some(serde_json::Value::Null) => Ok(None),
            Some(stamp) => stamp.as_i64().map(Some).ok_or_else(inbox_field_changed),
        }
    };
    Ok(erpx_collaboration_server::public::inbox_post_http::InboxStateReceipt {
        id: id.to_owned(),
        read_at: stamp("readAt")?,
        archived_at: stamp("archivedAt")?,
    })
}

/// Field-owned state port: delegates on the caller's connection to the
/// same selected-unit Field command the retained
/// `nativeFieldInboxState` client reached over HTTP (current Records
/// authority, delivery state and Workflow receipt in one unit).
struct InboxFieldState<'a, C> {
    current: &'a erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext,
    target: crate::field_collaboration_command::FieldCollaborationTarget<C>,
    initial_count:
        Option<crate::service_initial_physical_stock::ServiceInitialPhysicalStockEnvironment>,
}

impl<C: Clock + Send + Sync + 'static> erpx_collaboration_server::public::inbox_post_http::InboxFieldStatePort
    for InboxFieldState<'_, C>
{
    fn change_field_state<'a>(
        &'a mut self,
        connection: Option<&'a mut PgConnection>,
        _actor: &'a erpx_collaboration_server::public::inbox_post_http::InboxActor,
        id: &'a str,
        state: erpx_collaboration_server::public::inbox_post_http::InboxStateInput,
        key: &'a str,
    ) -> InboxAppFuture<'a, erpx_collaboration_server::public::inbox_post_http::InboxStateReceipt> {
        Box::pin(async move {
            let connection = connection.ok_or_else(inbox_write_unavailable)?;
            let value = crate::field_inbox_command::execute(
                connection,
                self.current,
                &self.target,
                id,
                key,
                inbox_field_state_value(state),
                self.initial_count.as_ref(),
            )
            .await?;
            inbox_field_receipt(id, &value)
        })
    }
}

#[cfg(test)]
mod inbox_write_port_tests {
    use super::*;
    use erpx_collaboration_server::public::inbox::InboxTarget;
    use erpx_collaboration_server::public::inbox_post_http::{
        InboxStateInput, InboxStateReceipt,
    };

    #[test]
    fn field_state_value_keeps_only_sent_keys() {
        assert_eq!(
            inbox_field_state_value(InboxStateInput {
                read: Some(true),
                archived: None,
            }),
            serde_json::json!({"read": true})
        );
        assert_eq!(
            inbox_field_state_value(InboxStateInput {
                read: None,
                archived: Some(false),
            }),
            serde_json::json!({"archived": false})
        );
        assert_eq!(
            inbox_field_state_value(InboxStateInput {
                read: Some(false),
                archived: Some(true),
            }),
            serde_json::json!({"read": false, "archived": true})
        );
    }

    #[test]
    fn field_receipt_reads_the_data_envelope() {
        let value = serde_json::json!({
            "data": {"id": "d-1", "readAt": 7, "archivedAt": null},
            "context": {"revision": 3},
        });
        assert_eq!(
            inbox_field_receipt("d-1", &value).unwrap(),
            InboxStateReceipt {
                id: "d-1".into(),
                read_at: Some(7),
                archived_at: None,
            }
        );
        let wrong = inbox_field_receipt("d-2", &value).unwrap_err();
        match wrong {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "INBOX_SOURCE_CHANGED");
                assert_eq!(error.kind, FailureKind::Conflict);
            }
            other => panic!("expected business error, got {other:?}"),
        }
        assert!(inbox_field_receipt("d-1", &serde_json::json!({})).is_err());
    }

    #[test]
    fn staff_visible_drops_denials_and_propagates_failures() {
        assert_eq!(
            inbox_staff_visible(Ok(Some(InboxTarget {
                href: Some("/x".into()),
                source: None,
            })))
            .unwrap(),
            true
        );
        assert_eq!(inbox_staff_visible(Ok(None)).unwrap(), false);
        for error in [
            BusinessError::new(FailureKind::Forbidden, "PACKAGE_REQUIRED", "Denied."),
            BusinessError::new(FailureKind::NotFound, "SOURCE_MISSING", "Missing."),
            BusinessError::new(
                FailureKind::Unavailable,
                "INBOX_TARGET_SOURCE_UNSUPPORTED",
                "Unsupported.",
            ),
        ] {
            assert_eq!(inbox_staff_visible(Err(error)).unwrap(), false);
        }
        let failure = inbox_staff_visible(Err(BusinessError::new(
            FailureKind::Unavailable,
            "INBOX_TARGET_QUERY_FAILED",
            "Unavailable.",
        )))
        .unwrap_err();
        match failure {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "INBOX_TARGET_QUERY_FAILED");
            }
            other => panic!("expected business error, got {other:?}"),
        }
    }
}

pub struct InboxWriteBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<InboxService<C>>,
}

impl<C: Clock + Send + Sync + 'static> InboxWriteBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<InboxService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((inbound.into_proof(), captured.resolve()?))
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_collaboration_server::public::inbox_post_http::InboxWriteBackend
    for InboxWriteBackend<C>
{
    fn write<'a>(
        &'a self,
        request: erpx_collaboration_server::public::inbox_post_http::InboxWriteRequest<'a>,
    ) -> erpx_collaboration_server::public::inbox_post_http::InboxWriteFuture<
        'a,
        erpx_collaboration_server::public::inbox_post_http::InboxWriteReply,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .write(request.host, proof, selection, request.kind, request.key)
                .await
                .map_err(business)
        })
    }
}

fn collaboration_invalid_source() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SOURCE_RECORD_NOT_FOUND",
        "Source record is unavailable in this work scope.",
    )
}

fn source_href(
    kind: erpx_platform_shared_server::public::record_source_contract::SourceKind,
    id: &str,
) -> Option<String> {
    use erpx_platform_shared_server::public::record_source_contract::SourceKind;
    let encoded = erpx_collaboration_server::public::inbox::encode_uri_component(id);
    let prefix = match kind {
        SourceKind::CommerceOrder => "/commerce/orders/",
        SourceKind::SupportTicket => "/support/",
        SourceKind::FieldServiceOrder => "/field-service/",
        SourceKind::PosSale => "/pos?sale=",
        SourceKind::Asset => "/assets/",
        SourceKind::MaintenancePlan => "/maintenance/plans/",
        SourceKind::MaintenanceWork => "/maintenance/",
        SourceKind::StaffTask => "/staff-tasks/",
        SourceKind::PmsRecord => return None,
    };
    Some(format!("{prefix}{encoded}"))
}

enum CollaborationSourceWitness {
    Pos(erpx_pos_server::public::record_source::CurrentRecordSource),
    Pms(erpx_pms_server::public::record_source::CurrentRecordSource),
    Assets(erpx_assets_server::public::record_source::CurrentRecordSource),
    Commerce(erpx_commerce_server::public::record_source::CurrentRecordSource),
    Support(erpx_support_server::public::record_source::CurrentRecordSource),
    Maintenance(erpx_maintenance_server::public::record_source::CurrentRecordSource),
    Operations(erpx_operations_server::public::record_source::CurrentRecordSource),
}

/// Composition-owned source resolver over the retained serializable unit.
struct CollaborationSourceResolver {
    company: CompanyId,
}

impl erpx_collaboration_server::public::collaboration_work::CollaborationSourcePort
    for CollaborationSourceResolver
{
    type Error = Error;
    type Witness = CollaborationSourceWitness;

    fn prepare(
        &mut self,
        _source: &erpx_platform_shared_server::public::record_source_contract::SourceReference,
    ) -> impl std::future::Future<
        Output = Result<
            (
                erpx_platform_shared_server::public::record_source_contract::SourceRecord,
                Self::Witness,
            ),
            Self::Error,
        >,
    > + Send {
        Box::pin(async { Err(collaboration_invalid_source().into()) })
    }

    fn prepare_with<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        source: &'a erpx_platform_shared_server::public::record_source_contract::SourceReference,
    ) -> impl std::future::Future<
        Output = Result<
            (
                erpx_platform_shared_server::public::record_source_contract::SourceRecord,
                Self::Witness,
            ),
            Self::Error,
        >,
    > + Send {
        use erpx_platform_shared_server::public::record_source_contract::SourceKind;
        Box::pin(async move {
            let company = self.company.clone();
            let _ = connection;
            match source.kind {
                SourceKind::PosSale => {
                    let current = erpx_pos_server::public::record_source::read_record_source(
                        connection, &company, &source.id,
                    )
                    .await?
                    .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Pos(current)))
                }
                SourceKind::PmsRecord => {
                    let current = erpx_pms_server::public::record_source::read_record_source(
                        connection, &company, &source.id,
                    )
                    .await?
                    .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Pms(current)))
                }
                SourceKind::Asset => {
                    let current = erpx_assets_server::public::record_source::read_record_source(
                        connection, &company, &source.id,
                    )
                    .await?
                    .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Assets(current)))
                }
                SourceKind::CommerceOrder => {
                    let current = erpx_commerce_server::public::record_source::read_record_source(
                        connection, &company, &source.id,
                    )
                    .await?
                    .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Commerce(current)))
                }
                SourceKind::SupportTicket => {
                    let current = erpx_support_server::public::record_source::read_record_source(
                        connection, &company, &source.id,
                    )
                    .await?
                    .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Support(current)))
                }
                SourceKind::MaintenancePlan | SourceKind::MaintenanceWork => {
                    let current =
                        erpx_maintenance_server::public::record_source::read_record_source(
                            connection,
                            &company,
                            source.kind,
                            &source.id,
                        )
                        .await?
                        .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Maintenance(current)))
                }
                SourceKind::StaffTask => {
                    let current =
                        erpx_operations_server::public::record_source::read_record_source(
                            connection, &company, &source.id,
                        )
                        .await?
                        .ok_or_else(collaboration_invalid_source)?;
                    let record = current.data().clone();
                    Ok((record, CollaborationSourceWitness::Operations(current)))
                }
                SourceKind::FieldServiceOrder => Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_FIELD_INBOX_REQUIRED",
                    "Field sources use the native Field workspace.",
                )
                .into()),
            }
        })
    }

    fn require_current(
        &mut self,
        _witness: &Self::Witness,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        Box::pin(async { Ok(()) })
    }

    fn require_current_with<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        witness: &'a Self::Witness,
    ) -> impl std::future::Future<Output = Result<(), Self::Error>> + Send {
        Box::pin(async move {
            match witness {
                CollaborationSourceWitness::Pos(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Pms(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Assets(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Commerce(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Support(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Maintenance(current) => {
                    current.require_current(connection).await?
                }
                CollaborationSourceWitness::Operations(current) => {
                    current.require_current(connection).await?
                }
            }
            Ok(())
        })
    }

    fn present(
        &mut self,
        source: &erpx_platform_shared_server::public::record_source_contract::SourceReference,
    ) -> impl std::future::Future<
        Output = Result<
            erpx_collaboration_server::public::collaboration_work::SourcePresentation,
            Self::Error,
        >,
    > + Send {
        use erpx_collaboration_server::public::collaboration_work::SourcePresentation;
        Box::pin(async move {
            Ok(SourcePresentation {
                title: None,
                href: source_href(source.kind, &source.id),
            })
        })
    }
}

pub struct CollaborationWorkService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: SocialConfiguration,
    clock: Arc<C>,
}

fn collaboration_scope(
    current: &AuthorizedWorkContext,
    company: &CompanyId,
    now: i64,
) -> Result<erpx_collaboration_server::public::collaboration_work::CollaborationScope, BusinessError>
{
    let selected = current.selection();
    let workspace = selected.workspace();
    Ok(
        erpx_collaboration_server::public::collaboration_work::CollaborationScope::new(
            company.as_str(),
            current.user_id().as_str(),
            selected.assignment().id.as_str(),
            now,
        )?
        .assignment_version(selected.assignment().version)
        .branch(workspace.branch_id.as_ref().map(|id| id.as_str()))
        .department(workspace.department_id.as_ref().map(|id| id.as_str())),
    )
}

impl<C: Clock + Send + Sync + 'static> CollaborationWorkService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: SocialConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    /// Authoritative notification statement on the caller-authorized Holding unit.
    pub async fn notification_statement(
        &self,
        host: &str,
        proof: DeviceProof,
        mut selection: HoldingWorkspaceRequest,
        input: NotificationStatementInput,
    ) -> Result<NotificationStatement, Error> {
        let expected = self.configuration.company.clone();
        let company = self.configuration.company.clone();
        selection.mutation = false;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    if selection.company_id != expected {
                        return Err(scope_error());
                    }
                    Ok(selection)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "feed".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let company = company.clone();
                    let input = input.clone();
                    Box::pin(async move {
                        current.require_permission("records.read")?;
                        let company_id = CompanyId::new(company.as_str())?;
                        if input.kind.as_deref() == Some("legal_portal_access_event") {
                            legal_portal_access_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_accept_share") {
                            legal_portal_accept_share_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_external_comment") {
                            legal_portal_external_comment_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_counsel_entry") {
                            legal_portal_counsel_entry_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_counsel_history") {
                            legal_portal_counsel_history_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_interaction_event") {
                            legal_portal_interaction_event_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_receipt") {
                            legal_portal_receipt_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_external_upload") {
                            legal_portal_external_upload_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_advance_upload") {
                            legal_portal_advance_upload_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_portal_upload_event") {
                            legal_portal_upload_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_destruction_block") {
                            legal_destruction_block_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_destruction_start") {
                            legal_destruction_start_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_started_event") {
                            legal_retention_started_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_destruction_count_attempt") {
                            legal_destruction_count_attempt_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("legal_destruction_retain_executing")
                        {
                            legal_destruction_retain_executing_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_disposal_retain") {
                            legal_disposal_retain_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_document_erase") {
                            legal_document_erase_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_processing_retire") {
                            legal_processing_retire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_inspections_erase") {
                            legal_inspections_erase_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_ai_retire") {
                            legal_ai_retire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_shares_revoke") {
                            legal_shares_revoke_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_destruction_complete") {
                            legal_destruction_complete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_destroyed_event") {
                            legal_retention_destroyed_event_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_destruction_require_review")
                        {
                            legal_destruction_require_review_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_plan_edition_create") {
                            finance_plan_edition_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_plan_edition_review") {
                            finance_plan_edition_review_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_report_snapshot") {
                            finance_report_snapshot_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("workflow_command_assertion_clear_many")
                        {
                            workflow_command_assertion_clear_many_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("legal_backfill_document_attachment")
                        {
                            legal_backfill_document_attachment_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("legal_backfill_external_attachment")
                        {
                            legal_backfill_external_attachment_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("tax_entry_insert") {
                            tax_entry_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("tax_package_event") {
                            tax_package_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("tax_entry_decision") {
                            tax_entry_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("vat_correction_insert") {
                            vat_correction_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("tax_entry_correction_decision") {
                            tax_entry_correction_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("vat_correction_decision") {
                            vat_correction_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("calc_run_insert") {
                            calc_run_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("statutory_package_insert") {
                            statutory_package_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("statutory_package_approve") {
                            statutory_package_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("calc_run_approve") {
                            calc_run_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("statutory_package_export") {
                            statutory_package_export_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("statutory_package_file") {
                            statutory_package_file_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("statutory_package_supersede") {
                            statutory_package_supersede_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_csv_mapping_insert") {
                            bank_csv_mapping_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_import_file_insert") {
                            bank_import_file_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_match_group_insert") {
                            bank_match_group_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_match_allocation_insert") {
                            bank_match_allocation_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_txn_match") {
                            bank_txn_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_match_target_insert") {
                            bank_match_target_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_txn_unmatch") {
                            bank_txn_unmatch_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_match_target_delete") {
                            bank_match_target_delete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("bank_match_group_decision") {
                            bank_match_group_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_package_insert") {
                            wh_package_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_package_decision") {
                            wh_package_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_remittance_insert") {
                            wh_remittance_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_remittance_item_insert") {
                            wh_remittance_item_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_bank_match") {
                            wh_bank_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_package_settle") {
                            wh_package_settle_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_remittance_reverse") {
                            wh_remittance_reverse_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_package_reverse") {
                            wh_package_reverse_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_bank_match2") {
                            wh_bank_match2_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_obligation_approve") {
                            refund_obligation_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_instruction_insert") {
                            refund_instruction_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_obligation_bump") {
                            refund_obligation_bump_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_instruction_export") {
                            refund_instruction_export_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_instruction_resolve") {
                            refund_instruction_resolve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_obligation_bump2") {
                            refund_obligation_bump2_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_payment_insert") {
                            refund_payment_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_bank_match") {
                            refund_bank_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_instruction_confirm") {
                            refund_instruction_confirm_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("refund_obligation_settle") {
                            refund_obligation_settle_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_edition_insert") {
                            instrument_edition_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_edition_supersede") {
                            instrument_edition_supersede_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_bank_match") {
                            instrument_bank_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_edition_decision") {
                            instrument_edition_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_run_insert") {
                            instrument_run_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_bank_match2") {
                            instrument_bank_match2_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_edition_agree") {
                            instrument_edition_agree_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_run_decision") {
                            instrument_run_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_bank_unmatch") {
                            instrument_bank_unmatch_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_run_reverse") {
                            instrument_run_reverse_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("instrument_edition_activate") {
                            instrument_edition_activate_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_event_insert") {
                            asset_event_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_insert") {
                            asset_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_update") {
                            asset_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_retire") {
                            asset_retire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_activate") {
                            asset_activate_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_depreciation_insert") {
                            asset_depreciation_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_depreciation_update") {
                            asset_depreciation_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_disposal_insert") {
                            asset_disposal_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_disposal_retire") {
                            asset_disposal_retire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("asset_disposal_decision") {
                            asset_disposal_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_correction_insert") {
                            billing_correction_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_correction_reject") {
                            billing_correction_reject_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_recognition_reverse") {
                            billing_recognition_reverse_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_invoice_paid") {
                            billing_invoice_paid_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_correction_post") {
                            billing_correction_post_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_refund_obligation") {
                            billing_refund_obligation_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_invoice_created_by") {
                            billing_invoice_created_by_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("billing_run_approve") {
                            billing_run_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_sequence_seed") {
                            thai_doc_sequence_seed_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_sequence_bump") {
                            thai_doc_sequence_bump_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_issue") {
                            thai_doc_issue_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_event_issued") {
                            thai_doc_event_issued_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_change_insert") {
                            thai_doc_change_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_event_supersede") {
                            thai_doc_event_supersede_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("thai_doc_change_decision") {
                            thai_doc_change_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_withholding_consumed") {
                            wh_withholding_consumed_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_assessment_reversed") {
                            wh_assessment_reversed_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_thai_document_cancel") {
                            wh_thai_document_cancel_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_assessment_insert") {
                            wh_assessment_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_income_line_insert") {
                            wh_income_line_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_payment_withholding") {
                            wh_payment_withholding_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("wh_assessment_decision") {
                            wh_assessment_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_opening_journal") {
                            books_opening_journal_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_opening_journal_lines") {
                            books_opening_journal_lines_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_rule_decision") {
                            books_rule_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_dimension_definition") {
                            books_dimension_definition_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_dimension_value") {
                            books_dimension_value_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_rule_prepare") {
                            books_rule_prepare_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("books_account_mapping") {
                            books_account_mapping_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_party") {
                            pms_finance_party_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_invoice") {
                            pms_finance_invoice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_payment") {
                            pms_finance_payment_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_allocation_delete") {
                            pms_finance_allocation_delete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_invoice_update") {
                            pms_finance_invoice_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_allocation_insert") {
                            pms_finance_allocation_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pms_finance_bank_match") {
                            pms_finance_bank_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_schedule_insert") {
                            finance_accrual_schedule_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_event_created") {
                            finance_accrual_event_created_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_schedule_decision")
                        {
                            finance_accrual_schedule_decision_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_event_decision") {
                            finance_accrual_event_decision_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_journal_insert") {
                            finance_accrual_journal_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("finance_accrual_journal_lines_insert")
                        {
                            finance_accrual_journal_lines_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_run_insert") {
                            finance_accrual_run_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_event_run") {
                            finance_accrual_event_run_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_journal_post") {
                            finance_accrual_journal_post_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_run_post") {
                            finance_accrual_run_post_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accrual_schedule_post") {
                            finance_accrual_schedule_post_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_event_insert") {
                            inbox_event_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_delivery_insert") {
                            inbox_delivery_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_delivery_state") {
                            inbox_delivery_state_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_staff_notification_read") {
                            inbox_staff_notification_read_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_notice_insert") {
                            inbox_notice_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_notice_target_insert") {
                            inbox_notice_target_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inbox_notice_target_complete") {
                            inbox_notice_target_complete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_statement_package_insert")
                        {
                            finance_statement_package_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_statement_event_prepared")
                        {
                            finance_statement_event_prepared_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("finance_statement_package_decision")
                        {
                            finance_statement_package_decision_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_statement_event_decision")
                        {
                            finance_statement_event_decision_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_year_closing_insert") {
                            finance_year_closing_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_year_closing_decision") {
                            finance_year_closing_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_draft_engagement") {
                            people_draft_engagement_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_draft_employee") {
                            people_draft_employee_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_draft_history") {
                            people_draft_history_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_starter_chart") {
                            finance_starter_chart_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_starter_account") {
                            finance_starter_account_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_starter_period") {
                            finance_starter_period_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_starter_dimension") {
                            finance_starter_dimension_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_starter_dimension_value") {
                            finance_starter_dimension_value_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_group_entity") {
                            finance_group_entity_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_transaction")
                        {
                            finance_intercompany_transaction_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_event") {
                            finance_intercompany_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_status") {
                            finance_intercompany_status_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_calc_run_prepare") {
                            finance_calc_run_prepare_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_calc_event_prepare") {
                            finance_calc_event_prepare_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_calc_run_decide") {
                            finance_calc_run_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_calc_event_decide") {
                            finance_calc_event_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_close_check") {
                            finance_close_check_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_collection_prepare") {
                            finance_collection_prepare_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_collection_supersede") {
                            finance_collection_supersede_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_collection_revise") {
                            finance_collection_revise_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_collection_delivery") {
                            finance_collection_delivery_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_collection_decide") {
                            finance_collection_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_job_health_renew") {
                            legal_job_health_renew_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_job_health_start") {
                            legal_job_health_start_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_job_health_success") {
                            legal_job_health_success_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_job_health_failure") {
                            legal_job_health_failure_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("collaboration_backfill_messaging_attachment")
                        {
                            collaboration_backfill_messaging_attachment_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("org_node_team") {
                            org_node_team_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("org_node_room") {
                            org_node_room_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("org_node_room_rename") {
                            org_node_room_rename_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_handoff_person") {
                            people_handoff_person_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_handoff_engagement") {
                            people_handoff_engagement_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_handoff_compensation") {
                            people_handoff_compensation_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_org_relocation_engagement")
                        {
                            people_org_relocation_engagement_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_org_relocation_employee") {
                            people_org_relocation_employee_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_beta_person") {
                            people_beta_person_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_beta_employee") {
                            people_beta_employee_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_beta_engagement") {
                            people_beta_engagement_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_worker_starter") {
                            people_worker_starter_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_worker_placement") {
                            people_worker_placement_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_legacy_leave_employee") {
                            people_legacy_leave_employee_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_legacy_leave_request") {
                            people_legacy_leave_request_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("beta_ai_usage_expire") {
                            beta_ai_usage_expire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("beta_ai_draft_expire") {
                            beta_ai_draft_expire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_org_team") {
                            collaboration_org_team_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_org_room") {
                            collaboration_org_room_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("workflow_command_assertion_clear")
                        {
                            workflow_command_assertion_clear_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_statutory_remittance") {
                            people_statutory_remittance_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_assign_level") {
                            people_assign_level_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_attachment_owner_version") {
                            people_attachment_owner_version_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_leave_evidence_manifest") {
                            people_leave_evidence_manifest_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_prep_task_reschedule") {
                            people_prep_task_reschedule_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_prep_task_complete") {
                            people_prep_task_complete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_self_service_employee") {
                            people_self_service_employee_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_issued_payslip") {
                            people_issued_payslip_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("people_expense_payment_cancel") {
                            people_expense_payment_cancel_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_supplier_bill_draft_void")
                        {
                            finance_supplier_bill_draft_void_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_due_draft_complete") {
                            finance_due_draft_complete_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_due_draft_block") {
                            finance_due_draft_block_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref()
                            == Some("finance_payroll_batch_invoice_version")
                        {
                            finance_payroll_batch_invoice_version_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_payroll_batch_bank_match")
                        {
                            finance_payroll_batch_bank_match_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_company_tool_set") {
                            finance_company_tool_set_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_group_edition_prepare") {
                            finance_group_edition_prepare_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_group_edition_supersede") {
                            finance_group_edition_supersede_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_group_edition_decide") {
                            finance_group_edition_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_payroll_other_match") {
                            finance_payroll_other_match_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_pos_party") {
                            finance_pos_party_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_payroll_remittance_match")
                        {
                            finance_payroll_remittance_match_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_commerce_base_carry") {
                            finance_commerce_base_carry_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_expansion_review_file") {
                            finance_expansion_review_file_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_invoice_line_version") {
                            finance_invoice_line_version_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_journal_create") {
                            finance_journal_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_journal_line_create") {
                            finance_journal_line_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_pms_party") {
                            finance_pms_party_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_pms_payment") {
                            finance_pms_payment_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("hospitality_tax_doc_record") {
                            hospitality_tax_doc_record_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("hospitality_tax_doc_decide") {
                            hospitality_tax_doc_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accounting_profile_create")
                        {
                            finance_accounting_profile_create_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_accounting_profile_decide")
                        {
                            finance_accounting_profile_decide_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_statutory_profile_insert")
                        {
                            payroll_statutory_profile_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_statutory_profile_decide")
                        {
                            payroll_statutory_profile_decide_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_sales_defaults_create") {
                            finance_sales_defaults_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_sales_defaults_supersede")
                        {
                            finance_sales_defaults_supersede_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_sales_defaults_decide") {
                            finance_sales_defaults_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("expense_draft_write") {
                            expense_draft_write_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_final_pay_cancel_event") {
                            payroll_final_pay_cancel_event_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_run_cancel") {
                            payroll_run_cancel_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_final_pay_prep_cancel") {
                            payroll_final_pay_prep_cancel_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_deduction_consumption") {
                            payroll_deduction_consumption_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_repayment_collect") {
                            payroll_repayment_collect_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_advances_close") {
                            payroll_advances_close_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_pair_create")
                        {
                            finance_intercompany_pair_create_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_claim") {
                            finance_intercompany_claim_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_pair_decide")
                        {
                            finance_intercompany_pair_decide_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_intercompany_claims_clear")
                        {
                            finance_intercompany_claims_clear_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_due_draft_schedule") {
                            finance_due_draft_schedule_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_due_draft_decide") {
                            finance_due_draft_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_tax_identity_upsert") {
                            finance_tax_identity_upsert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_tax_identity_supersede") {
                            finance_tax_identity_supersede_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_tax_identity_decide") {
                            finance_tax_identity_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_reversal_journal") {
                            finance_reversal_journal_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_reversal_lines") {
                            finance_reversal_lines_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_journal_reverse") {
                            finance_journal_reverse_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_book_adjustment_create") {
                            finance_book_adjustment_create_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_book_adjustment_decide") {
                            finance_book_adjustment_decide_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_book_adjustment_reverse") {
                            finance_book_adjustment_reverse_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_envelope_expire") {
                            legal_envelope_expire_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_item_update") {
                            legal_item_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_subtype_update") {
                            legal_subtype_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_settings_configure") {
                            legal_settings_configure_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_item_create") {
                            legal_item_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_subtype_create") {
                            legal_subtype_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_member_add") {
                            legal_member_add_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_requester_route") {
                            legal_requester_route_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_member_retain") {
                            legal_member_retain_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_hold_targets_expand") {
                            legal_hold_targets_expand_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_source_chunk_insert") {
                            legal_source_chunk_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_law_source_register") {
                            legal_law_source_register_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_law_revision_import") {
                            legal_law_revision_import_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_source_check_bind") {
                            legal_source_check_bind_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_text_review_import") {
                            legal_text_review_import_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_applicability_propose") {
                            legal_applicability_propose_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_applicability_approve") {
                            legal_applicability_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_source_check_review") {
                            legal_source_check_review_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_document_inspection") {
                            legal_document_inspection_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_executed_copy_retain") {
                            legal_executed_copy_retain_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_canonical_document_insert") {
                            legal_canonical_document_insert_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_stored_document_insert") {
                            legal_stored_document_insert_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_saved_view") {
                            legal_saved_view_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_derived_link") {
                            legal_derived_link_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_ai_document") {
                            legal_ai_document_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_proposal_accept") {
                            legal_proposal_accept_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_policy_create") {
                            legal_retention_policy_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_policy_decide") {
                            legal_retention_policy_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_assign") {
                            legal_retention_assign_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_request") {
                            legal_retention_request_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_change") {
                            legal_retention_change_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_intake_form_create") {
                            legal_intake_form_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_intake_form_approve") {
                            legal_intake_form_approve_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_intake_apply") {
                            legal_intake_apply_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_authority_create") {
                            legal_authority_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_authority_decide") {
                            legal_authority_decide_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_access_event") {
                            legal_access_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_trust_addition") {
                            legal_trust_addition_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_trust_decision") {
                            legal_trust_decision_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_processing_job") {
                            legal_processing_job_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_signer_view") {
                            legal_signer_view_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_item_state_advance") {
                            legal_item_state_advance_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_native_reference") {
                            legal_native_reference_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_executed_review") {
                            legal_executed_review_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_executed_copy_state") {
                            legal_executed_copy_state_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval_lock") {
                            legal_approval_lock_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval_retain_route") {
                            legal_approval_retain_route_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval_record") {
                            legal_approval_record_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval_advance") {
                            legal_approval_advance_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval_event") {
                            legal_approval_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_feature_create") {
                            legal_feature_create_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_feature_update") {
                            legal_feature_update_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_feature_history") {
                            legal_feature_history_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_advance_record") {
                            legal_advance_record_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_feature_event") {
                            legal_feature_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_bank_ignore") {
                            finance_bank_ignore_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_hotel_account") {
                            finance_hotel_account_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retention_authorization") {
                            legal_retention_authorization_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_file_preservation") {
                            legal_file_preservation_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_draft_set") {
                            legal_draft_set_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_draft_link") {
                            legal_draft_link_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_uploaded_intent") {
                            legal_uploaded_intent_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_quarantined_source") {
                            legal_quarantined_source_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("customer_receipt") {
                            customer_receipt_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("release_event_submitted") {
                            release_event_submitted_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("release_event_reviewed") {
                            release_event_reviewed_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("release_event_revoked") {
                            release_event_revoked_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("customer_portal_action") {
                            customer_portal_action_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_link_upload") {
                            legal_link_upload_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_pending_scan") {
                            legal_pending_scan_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_stored_original") {
                            legal_stored_original_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_quarantine_event") {
                            legal_quarantine_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_access_allowed") {
                            legal_access_allowed_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_access_denied") {
                            legal_access_denied_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("beta_expire_upload") {
                            beta_expire_upload_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("doc_attachment_record") {
                            doc_attachment_record_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("doc_derivative") {
                            doc_derivative_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("doc_storage_ledger") {
                            doc_storage_ledger_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("expense_withdraw_link") {
                            expense_withdraw_link_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("expense_withdraw_event") {
                            expense_withdraw_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("expense_revoke_attachment") {
                            expense_revoke_attachment_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_bind_link") {
                            legal_bind_link_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_bind_set") {
                            legal_bind_set_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_bind_event") {
                            legal_bind_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retire_source") {
                            legal_retire_source_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retire_ledger") {
                            legal_retire_ledger_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_retire_event") {
                            legal_retire_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("attachment_event") {
                            attachment_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("attachment_access_event") {
                            attachment_access_event_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_mention") {
                            social_mention_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_mention_notice") {
                            social_mention_notice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_agent_reply") {
                            social_agent_reply_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_topic") {
                            social_topic_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_topic_binding") {
                            social_topic_binding_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_feature") {
                            legal_feature_notice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_sla") {
                            legal_sla_notice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_escalation") {
                            legal_escalation_notice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_deadline") {
                            legal_deadline_notice_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("roster_coverage") {
                            roster_coverage_notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("workflow_notification") {
                            workflow_notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("workflow_invoicing") {
                            workflow_invoicing_notification_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("social_task_origin") {
                            social_task_origin_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("inventory_transit") {
                            inventory_transit_notification_statement(
                                connection,
                                &company_id,
                                &input,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_law_source") {
                            legal_law_source_notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("company_acceptance_reviewer") {
                            company_acceptance_reviewer_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("company_acceptance_result") {
                            company_acceptance_result_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("customer_portal") {
                            customer_portal_notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("explicit") {
                            explicit_notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_advance") {
                            payroll_advance_notification_statement(
                                connection,
                                &company_id,
                                input.record_id.as_str(),
                                input.timestamp.unwrap_or_default(),
                                input.user_id.as_str(),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("payroll_correction") {
                            payroll_correction_notification_statement(
                                connection,
                                &company_id,
                                input.record_id.as_str(),
                                input.timestamp.unwrap_or_default(),
                                input.user_id.as_str(),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_hold") {
                            legal_hold_notification_statement(
                                connection,
                                &company_id,
                                input.timestamp.unwrap_or_default(),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("learning_assignment") {
                            learning_assignment_notification_statement(
                                connection,
                                &company_id,
                                &input.idempotency_key,
                                input.record_id.as_str(),
                                input.change.as_deref().unwrap_or("changed"),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("supplier_promise") {
                            supplier_promise_notification_statement(
                                connection,
                                &company_id,
                                input.order_id.as_deref().unwrap_or_default(),
                                &input.idempotency_key,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("organization_change") {
                            organization_change_notification_statement(
                                connection,
                                &company_id,
                                input.record_id.as_str(),
                                &input.idempotency_key,
                                input.event.as_deref().unwrap_or("submitted"),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("finance_refund") {
                            finance_refund_notification_statement(
                                connection,
                                &company_id,
                                input.record_id.as_str(),
                                &input.idempotency_key,
                                &input.message,
                                &input.user_id,
                                input.audience.as_deref().unwrap_or("approval"),
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("procurement_rfq") {
                            rfq_notification_statement(
                                connection,
                                &company_id,
                                input.rfq_id.as_deref().unwrap_or_default(),
                                &input.idempotency_key,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("supplier_bill") {
                            supplier_bill_notification_statement(
                                connection,
                                &company_id,
                                input.bill_id.as_deref().unwrap_or_default(),
                                &input.idempotency_key,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("legal_approval") {
                            legal_approval_notification_statement(
                                connection,
                                &company_id,
                                input.identifier.as_deref().unwrap_or_default(),
                                input.approver_user_id.as_deref().unwrap_or_default(),
                                input.item_id.as_deref().unwrap_or_default(),
                                input.record_version,
                                input.now,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("crm_lead") {
                            let lead_id = input.lead_id.as_deref().unwrap_or_default();
                            crate::collaboration::crm_lead_notification_statement(
                                connection,
                                &company_id,
                                lead_id,
                                &input.idempotency_key,
                            )
                            .await
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_card_history") {
                            let workspace = current.selection().workspace();
                            erpx_collaboration_server::public::collaboration_work::card_history_statement(
                                company_id.as_str(),
                                workspace.branch_id.as_ref().map(|id| id.as_str()),
                                workspace.department_id.as_ref().map(|id| id.as_str()),
                                input.record_id.as_str(),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_record_relations") {
                            erpx_collaboration_server::public::collaboration_work::record_relations_statement(
                                company_id.as_str(),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_eligible_people") {
                            erpx_collaboration_server::public::notification_statement::eligible_people_statement(
                                company_id.as_str(),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("collaboration_action_cards") {
                            let workspace = current.selection().workspace();
                            erpx_collaboration_server::public::collaboration_work::action_cards_statement(
                                company_id.as_str(),
                                workspace.branch_id.as_ref().map(|id| id.as_str()),
                                workspace.department_id.as_ref().map(|id| id.as_str()),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pos_registers") {
                            let workspace = current.selection().workspace();
                            erpx_collaboration_server::public::notification_statement::pos_registers_statement(
                                company_id.as_str(),
                                workspace.branch_id.as_ref().map(|id| id.as_str()),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pos_sale") {
                            erpx_collaboration_server::public::notification_statement::pos_sale_statement(
                                input.record_id.as_str(),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pos_registers_front") {
                            let workspace = current.selection().workspace();
                            erpx_collaboration_server::public::notification_statement::pos_registers_front_statement(
                                company_id.as_str(),
                                workspace.branch_id.as_ref().map(|id| id.as_str()),
                            )
                            .map_err(Into::into)
                        } else if input.kind.as_deref() == Some("pos_settings") {
                            erpx_collaboration_server::public::notification_statement::pos_settings_statement(
                                company_id.as_str(),
                            )
                            .map_err(Into::into)
                        } else {
                            notification_statement(connection, &company_id, &input)
                                .await
                                .map_err(Into::into)
                        }
                    })
                },
            )
            .await
    }

    pub async fn read(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        kind: erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkReadKind,
    ) -> Result<
        erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpReadReply,
        Error,
    > {
        use erpx_collaboration_server::public::collaboration_work::{
            read_scope_card, read_scope_card_history, read_scope_relation, read_scope_workspace,
        };
        use erpx_collaboration_server::public::collaboration_work_http::{
            CollaborationCardData, CollaborationRelationData, CollaborationWorkHttpReadReply,
            CollaborationWorkReadKind, CollaborationWorkspaceData,
        };
        use erpx_collaboration_server::public::notification_statement::{
            NotificationStatement, NotificationStatementInput, asset_activate_statement,
            asset_depreciation_insert_statement, asset_depreciation_update_statement,
            asset_disposal_decision_statement, asset_disposal_insert_statement,
            asset_disposal_retire_statement, asset_event_insert_statement, asset_insert_statement,
            asset_retire_statement, asset_update_statement, attachment_access_event_statement,
            attachment_event_statement, bank_csv_mapping_insert_statement,
            bank_import_file_insert_statement, bank_match_allocation_insert_statement,
            bank_match_group_decision_statement, bank_match_group_insert_statement,
            bank_match_target_delete_statement, bank_match_target_insert_statement,
            bank_txn_match_statement, bank_txn_unmatch_statement, beta_ai_draft_expire_statement,
            beta_ai_usage_expire_statement, beta_expire_upload_statement,
            billing_correction_insert_statement, billing_correction_post_statement,
            billing_correction_reject_statement, billing_invoice_created_by_statement,
            billing_invoice_paid_statement, billing_recognition_reverse_statement,
            billing_refund_obligation_statement, billing_run_approve_statement,
            books_account_mapping_statement, books_dimension_definition_statement,
            books_dimension_value_statement, books_opening_journal_lines_statement,
            books_opening_journal_statement, books_rule_decision_statement,
            books_rule_prepare_statement, calc_run_approve_statement, calc_run_insert_statement,
            collaboration_backfill_messaging_attachment_statement,
            collaboration_org_room_statement, collaboration_org_team_statement,
            company_acceptance_result_statement, company_acceptance_reviewer_statement,
            crm_lead_notification_statement, customer_portal_action_statement,
            customer_portal_notification_statement, customer_receipt_statement,
            doc_attachment_record_statement, doc_derivative_statement,
            doc_storage_ledger_statement, expense_draft_write_statement,
            expense_revoke_attachment_statement, expense_withdraw_event_statement,
            expense_withdraw_link_statement, explicit_notification_statement,
            finance_accounting_profile_create_statement,
            finance_accounting_profile_decide_statement, finance_accrual_event_created_statement,
            finance_accrual_event_decision_statement, finance_accrual_event_run_statement,
            finance_accrual_journal_insert_statement,
            finance_accrual_journal_lines_insert_statement, finance_accrual_journal_post_statement,
            finance_accrual_run_insert_statement, finance_accrual_run_post_statement,
            finance_accrual_schedule_decision_statement, finance_accrual_schedule_insert_statement,
            finance_accrual_schedule_post_statement, finance_bank_ignore_statement,
            finance_book_adjustment_create_statement, finance_book_adjustment_decide_statement,
            finance_book_adjustment_reverse_statement, finance_calc_event_decide_statement,
            finance_calc_event_prepare_statement, finance_calc_run_decide_statement,
            finance_calc_run_prepare_statement, finance_close_check_statement,
            finance_collection_decide_statement, finance_collection_delivery_statement,
            finance_collection_prepare_statement, finance_collection_revise_statement,
            finance_collection_supersede_statement, finance_commerce_base_carry_statement,
            finance_company_tool_set_statement, finance_due_draft_block_statement,
            finance_due_draft_complete_statement, finance_due_draft_decide_statement,
            finance_due_draft_schedule_statement, finance_expansion_review_file_statement,
            finance_group_edition_decide_statement, finance_group_edition_prepare_statement,
            finance_group_edition_supersede_statement, finance_group_entity_statement,
            finance_hotel_account_statement, finance_intercompany_claim_statement,
            finance_intercompany_claims_clear_statement, finance_intercompany_event_statement,
            finance_intercompany_pair_create_statement, finance_intercompany_pair_decide_statement,
            finance_intercompany_status_statement, finance_intercompany_transaction_statement,
            finance_invoice_line_version_statement, finance_journal_create_statement,
            finance_journal_line_create_statement, finance_journal_reverse_statement,
            finance_payroll_batch_bank_match_statement,
            finance_payroll_batch_invoice_version_statement, finance_payroll_other_match_statement,
            finance_payroll_remittance_match_statement, finance_plan_edition_create_statement,
            finance_plan_edition_review_statement, finance_pms_party_statement,
            finance_pms_payment_statement, finance_pos_party_statement,
            finance_refund_notification_statement, finance_report_snapshot_statement,
            finance_reversal_journal_statement, finance_reversal_lines_statement,
            finance_sales_defaults_create_statement, finance_sales_defaults_decide_statement,
            finance_sales_defaults_supersede_statement, finance_starter_account_statement,
            finance_starter_chart_statement, finance_starter_dimension_statement,
            finance_starter_dimension_value_statement, finance_starter_period_statement,
            finance_statement_event_decision_statement, finance_statement_event_prepared_statement,
            finance_statement_package_decision_statement,
            finance_statement_package_insert_statement, finance_supplier_bill_draft_void_statement,
            finance_tax_identity_decide_statement, finance_tax_identity_supersede_statement,
            finance_tax_identity_upsert_statement, finance_year_closing_decision_statement,
            finance_year_closing_insert_statement, hospitality_tax_doc_decide_statement,
            hospitality_tax_doc_record_statement, inbox_delivery_insert_statement,
            inbox_delivery_state_statement, inbox_event_insert_statement,
            inbox_notice_insert_statement, inbox_notice_target_complete_statement,
            inbox_notice_target_insert_statement, inbox_staff_notification_read_statement,
            instrument_bank_match_statement, instrument_bank_match2_statement,
            instrument_bank_unmatch_statement, instrument_edition_activate_statement,
            instrument_edition_agree_statement, instrument_edition_decision_statement,
            instrument_edition_insert_statement, instrument_edition_supersede_statement,
            instrument_run_decision_statement, instrument_run_insert_statement,
            instrument_run_reverse_statement, inventory_transit_notification_statement,
            learning_assignment_notification_statement, legal_access_allowed_statement,
            legal_access_denied_statement, legal_access_event_statement,
            legal_advance_record_statement, legal_ai_document_statement, legal_ai_retire_statement,
            legal_applicability_approve_statement, legal_applicability_propose_statement,
            legal_approval_advance_statement, legal_approval_event_statement,
            legal_approval_lock_statement, legal_approval_notification_statement,
            legal_approval_record_statement, legal_approval_retain_route_statement,
            legal_authority_create_statement, legal_authority_decide_statement,
            legal_backfill_document_attachment_statement,
            legal_backfill_external_attachment_statement, legal_bind_event_statement,
            legal_bind_link_statement, legal_bind_set_statement,
            legal_canonical_document_insert_statement, legal_deadline_notice_statement,
            legal_derived_link_statement, legal_destruction_block_statement,
            legal_destruction_complete_statement, legal_destruction_count_attempt_statement,
            legal_destruction_require_review_statement,
            legal_destruction_retain_executing_statement, legal_destruction_start_statement,
            legal_disposal_retain_statement, legal_document_erase_statement,
            legal_document_inspection_statement, legal_draft_link_statement,
            legal_draft_set_statement, legal_envelope_expire_statement,
            legal_escalation_notice_statement, legal_executed_copy_retain_statement,
            legal_executed_copy_state_statement, legal_executed_review_statement,
            legal_feature_create_statement, legal_feature_event_statement,
            legal_feature_history_statement, legal_feature_notice_statement,
            legal_feature_update_statement, legal_file_preservation_statement,
            legal_hold_notification_statement, legal_hold_targets_expand_statement,
            legal_inspections_erase_statement, legal_intake_apply_statement,
            legal_intake_form_approve_statement, legal_intake_form_create_statement,
            legal_item_create_statement, legal_item_state_advance_statement,
            legal_item_update_statement, legal_job_health_failure_statement,
            legal_job_health_renew_statement, legal_job_health_start_statement,
            legal_job_health_success_statement, legal_law_revision_import_statement,
            legal_law_source_notification_statement, legal_law_source_register_statement,
            legal_link_upload_statement, legal_member_add_statement, legal_member_retain_statement,
            legal_native_reference_statement, legal_pending_scan_statement,
            legal_portal_accept_share_statement, legal_portal_access_event_statement,
            legal_portal_advance_upload_statement, legal_portal_counsel_entry_statement,
            legal_portal_counsel_history_statement, legal_portal_external_comment_statement,
            legal_portal_external_upload_statement, legal_portal_interaction_event_statement,
            legal_portal_receipt_statement, legal_portal_upload_event_statement,
            legal_processing_job_statement, legal_processing_retire_statement,
            legal_proposal_accept_statement, legal_quarantine_event_statement,
            legal_quarantined_source_statement, legal_requester_route_statement,
            legal_retention_assign_statement, legal_retention_authorization_statement,
            legal_retention_change_statement, legal_retention_destroyed_event_statement,
            legal_retention_policy_create_statement, legal_retention_policy_decide_statement,
            legal_retention_request_statement, legal_retention_started_event_statement,
            legal_retire_event_statement, legal_retire_ledger_statement,
            legal_retire_source_statement, legal_saved_view_statement,
            legal_settings_configure_statement, legal_shares_revoke_statement,
            legal_signer_view_statement, legal_sla_notice_statement,
            legal_source_check_bind_statement, legal_source_check_review_statement,
            legal_source_chunk_insert_statement, legal_stored_document_insert_statement,
            legal_stored_original_statement, legal_subtype_create_statement,
            legal_subtype_update_statement, legal_text_review_import_statement,
            legal_trust_addition_statement, legal_trust_decision_statement,
            legal_uploaded_intent_statement, notification_statement,
            org_node_room_rename_statement, org_node_room_statement, org_node_team_statement,
            organization_change_notification_statement, payroll_advance_notification_statement,
            payroll_advances_close_statement, payroll_correction_notification_statement,
            payroll_deduction_consumption_statement, payroll_final_pay_cancel_event_statement,
            payroll_final_pay_prep_cancel_statement, payroll_repayment_collect_statement,
            payroll_run_cancel_statement, payroll_statutory_profile_decide_statement,
            payroll_statutory_profile_insert_statement, people_assign_level_statement,
            people_attachment_owner_version_statement, people_beta_employee_statement,
            people_beta_engagement_statement, people_beta_person_statement,
            people_draft_employee_statement, people_draft_engagement_statement,
            people_draft_history_statement, people_expense_payment_cancel_statement,
            people_handoff_compensation_statement, people_handoff_engagement_statement,
            people_handoff_person_statement, people_issued_payslip_statement,
            people_leave_evidence_manifest_statement, people_legacy_leave_employee_statement,
            people_legacy_leave_request_statement, people_org_relocation_employee_statement,
            people_org_relocation_engagement_statement, people_prep_task_complete_statement,
            people_prep_task_reschedule_statement, people_self_service_employee_statement,
            people_statutory_remittance_statement, people_worker_placement_statement,
            people_worker_starter_statement, pms_finance_allocation_delete_statement,
            pms_finance_allocation_insert_statement, pms_finance_bank_match_statement,
            pms_finance_invoice_statement, pms_finance_invoice_update_statement,
            pms_finance_party_statement, pms_finance_payment_statement,
            refund_bank_match_statement, refund_instruction_confirm_statement,
            refund_instruction_export_statement, refund_instruction_insert_statement,
            refund_instruction_resolve_statement, refund_obligation_approve_statement,
            refund_obligation_bump_statement, refund_obligation_bump2_statement,
            refund_obligation_settle_statement, refund_payment_insert_statement,
            release_event_reviewed_statement, release_event_revoked_statement,
            release_event_submitted_statement, rfq_notification_statement,
            roster_coverage_notification_statement, social_agent_reply_statement,
            social_mention_notice_statement, social_mention_statement,
            social_task_origin_statement, social_topic_binding_statement, social_topic_statement,
            statutory_package_approve_statement, statutory_package_export_statement,
            statutory_package_file_statement, statutory_package_insert_statement,
            statutory_package_supersede_statement, supplier_bill_notification_statement,
            supplier_promise_notification_statement, tax_entry_correction_decision_statement,
            tax_entry_decision_statement, tax_entry_insert_statement, tax_package_event_statement,
            thai_doc_change_decision_statement, thai_doc_change_insert_statement,
            thai_doc_event_issued_statement, thai_doc_event_supersede_statement,
            thai_doc_issue_statement, thai_doc_sequence_bump_statement,
            thai_doc_sequence_seed_statement, vat_correction_decision_statement,
            vat_correction_insert_statement, wh_assessment_decision_statement,
            wh_assessment_insert_statement, wh_assessment_reversed_statement,
            wh_bank_match_statement, wh_bank_match2_statement, wh_income_line_insert_statement,
            wh_package_decision_statement, wh_package_insert_statement,
            wh_package_reverse_statement, wh_package_settle_statement,
            wh_payment_withholding_statement, wh_remittance_insert_statement,
            wh_remittance_item_insert_statement, wh_remittance_reverse_statement,
            wh_thai_document_cancel_statement, wh_withholding_consumed_statement,
            workflow_command_assertion_clear_many_statement,
            workflow_command_assertion_clear_statement, workflow_invoicing_notification_statement,
            workflow_notification_statement,
        };
        use erpx_collaboration_server::public::notification_statement_http::{
            StatementBackend, StatementFuture, StatementRequest,
        };
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "collaboration".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let scope = collaboration_scope(current, &company, now)?;
                        let mut sources = CollaborationSourceResolver {
                            company: company.clone(),
                        };
                        let can_write = current.has_permission("records.write");
                        let can_review = current.has_permission("records.review");
                        Ok(match kind {
                            CollaborationWorkReadKind::Workspace => {
                                let workspace =
                                    read_scope_workspace(connection, scope, &mut sources).await?;
                                CollaborationWorkHttpReadReply::Workspace(Box::new(
                                    CollaborationWorkspaceData {
                                        access: serde_json::json!({
                                            "canWrite": can_write,
                                            "canReview": can_review,
                                        }),
                                        relations: workspace.relations,
                                        cards: workspace.cards,
                                        people: workspace.people,
                                        source_types: workspace
                                            .source_types
                                            .into_iter()
                                            .map(str::to_owned)
                                            .collect(),
                                    },
                                ))
                            }
                            CollaborationWorkReadKind::Card { id } => {
                                let card = read_scope_card(
                                    connection,
                                    scope.clone(),
                                    &mut sources,
                                    &id,
                                )
                                .await?;
                                let history = read_scope_card_history(
                                    connection,
                                    scope,
                                    &mut sources,
                                    &id,
                                )
                                .await?;
                                CollaborationWorkHttpReadReply::Card(Box::new(
                                    CollaborationCardData {
                                        access: serde_json::json!({
                                            "canWrite": can_write,
                                            "canReview": can_review,
                                        }),
                                        card: serde_json::json!({
                                            "id": card.id,
                                            "version": card.version,
                                            "open": card.open,
                                            "status": if card.open { "open" } else { "closed" },
                                            "owner_id": card.owner_id,
                                            "due_at": card.due_at,
                                            "owner_eligible": if card.owner_eligible { 1 } else { 0 },
                                            "source_type": card.source.kind.as_str(),
                                            "source_id": card.source.id,
                                            "history": history,
                                        }),
                                    },
                                ))
                            }
                            CollaborationWorkReadKind::Relation { id } => {
                                let relation =
                                    read_scope_relation(connection, scope, &mut sources, &id)
                                        .await?;
                                CollaborationWorkHttpReadReply::Relation(Box::new(
                                    CollaborationRelationData {
                                        access: serde_json::json!({
                                            "canWrite": can_write,
                                            "canReview": can_review,
                                        }),
                                        relation: serde_json::json!({
                                            "id": relation.id,
                                            "version": relation.version,
                                            "status": if relation.active { "active" } else { "removed" },
                                            "source_type": relation.left.kind.as_str(),
                                            "source_id": relation.left.id,
                                            "target_type": relation.right.kind.as_str(),
                                            "target_id": relation.right.id,
                                        }),
                                    },
                                ))
                            }
                        })
                    })
                },
            )
            .await
    }

    pub async fn command(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
        change: erpx_collaboration_server::public::collaboration_work::Change,
        key: erpx_platform_shared_server::public::CommandKey,
    ) -> Result<erpx_collaboration_server::public::collaboration_work::Receipt, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = true;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.write".into(),
                    module: Some("collaboration".into()),
                    destination: "collaboration".into(),
                    api: true,
                },
                CollaborationWorkSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let change = change.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let scope = collaboration_scope(current, &company, now)?;
                        let mut sources = CollaborationSourceResolver {
                            company: company.clone(),
                        };
                        erpx_collaboration_server::public::collaboration_work::execute_scope(
                            connection,
                            scope,
                            key,
                            &mut sources,
                            change,
                        )
                        .await
                    })
                },
            )
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> CollaborationWorkService<C> {
    /// Native `GET /collaboration?format=csv` export: mints the retained
    /// `collaboration-export-<uuid>` key, renders only the actor-visible
    /// workspace and commits one `collaboration.export` receipt.
    pub async fn export(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<
        erpx_collaboration_server::public::collaboration_work::CollaborationExportData,
        Error,
    > {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let expected = company.clone();
        let key = erpx_platform_shared_server::public::CommandKey::new(format!(
            "collaboration-export-{}",
            uuid::Uuid::new_v4()
        ))?;
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "collaboration".into(),
                    api: true,
                },
                CollaborationSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        let now = clock.now().get();
                        let scope = collaboration_scope(current, &company, now)?;
                        let mut sources = CollaborationSourceResolver {
                            company: company.clone(),
                        };
                        erpx_collaboration_server::public::collaboration_work::export_scope_workspace(
                            connection,
                            scope,
                            &mut sources,
                            &key,
                        )
                        .await
                    })
                },
            )
            .await
    }
    /// `field_service` module fact for the collaboration work HTTP ingress:
    /// the retained route's `modules.includes('field_service')`, resolved
    /// inside the same authorized transaction shape as `export` (the module
    /// list exists only on `AuthorizedWorkContext`). Non-field actors answer
    /// `false`; the `collaboration` module gate stays on the request so a
    /// missing field module is a fact, not an authorization denial.
    pub async fn field_presence(
        &self,
        host: &str,
        proof: DeviceProof,
        selection: HoldingWorkspaceRequest,
    ) -> Result<bool, Error> {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let expected = company.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || {
                    let mut request = selection;
                    if request.company_id != expected {
                        return Err(scope_error());
                    }
                    request.mutation = false;
                    Ok(request)
                },
                WorkAuthorizationRequest {
                    permission: "records.read".into(),
                    module: Some("collaboration".into()),
                    destination: "collaboration".into(),
                    api: true,
                },
                CollaborationSources,
                move |_connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope_error().into());
                        }
                        Ok(current
                            .modules()
                            .iter()
                            .any(|module| module == "field_service"))
                    })
                },
            )
            .await
    }
}

pub struct CollaborationWorkBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<CollaborationWorkService<C>>,
}

impl<C: Clock + Send + Sync + 'static> CollaborationWorkBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<CollaborationWorkService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static>
    erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpBackend
    for CollaborationWorkBackend<C>
{
    fn read<'a>(
        &'a self,
        request: erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpReadRequest<'a>,
    ) -> erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpFuture<
        'a,
        erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpReadReply,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .read(request.host, proof, selection, request.kind)
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpCommandRequest<'a>,
    ) -> erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpFuture<
        'a,
        erpx_collaboration_server::public::collaboration_work::Receipt,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .command(request.host, proof, selection, request.change, request.key)
                .await
                .map_err(business)
        })
    }

    fn export<'a>(
        &'a self,
        request: erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpExportRequest<'a>,
    ) -> erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpFuture<
        'a,
        erpx_collaboration_server::public::collaboration_work::CollaborationExportData,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .export(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }
    fn field_presence<'a>(
        &'a self,
        request: erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpFieldReadRequest<'a>,
    ) -> erpx_collaboration_server::public::collaboration_work_http::CollaborationWorkHttpFuture<
        'a,
        bool,
    > {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .field_presence(request.host, proof, selection)
                .await
                .map_err(business)
        })
    }
}

/// Holding-keyed system statements that need owner rows before planning. The
/// legal reminder and beta-cleanup planners query the Holding unit, so the
/// backend owns one bounded transaction; every other kind delegates to the
/// DB-free system planner.
pub struct HoldingSystemNotificationBackend {
    pool: DatabasePool,
    company: Option<CompanyId>,
}

impl HoldingSystemNotificationBackend {
    /// Company is resolved from each system request. The route is loopback-only
    /// and every owner statement binds the supplied Company on the Holding unit.
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool, company: None }
    }

    pub fn for_company(pool: DatabasePool, company: CompanyId) -> Self {
        Self { pool, company: Some(company) }
    }
}

impl StatementBackend for HoldingSystemNotificationBackend {
    fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a> {
        Box::pin(async move {
            let kind = request.input.kind.as_deref().unwrap_or_default();
            if !matches!(
                kind,
                "legal_feature"
                    | "legal_sla"
                    | "legal_escalation"
                    | "legal_deadline"
                    | "legal_envelope_expire"
                    | "beta_expire_upload"
            ) {
                return SystemNotificationBackend::new(self.pool.clone())
                    .statement(request)
                    .await;
            }
            let input = request.input.clone();
            let company = match &self.company {
                Some(company) => company.clone(),
                None => CompanyId::new(if input.company_id.is_empty() {
                    "system"
                } else {
                    &input.company_id
                })
                .map_err(|_| {
                    BusinessError::invalid(
                        "NOTIFICATION_STATEMENT_INVALID",
                        "Use one notification statement request.",
                    )
                })?,
            };
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let company = company.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            match input.kind.as_deref() {
                                Some("legal_feature") => {
                                    legal_feature_notice_statement(connection, &company, &input)
                                        .await
                                }
                                Some("legal_sla") => {
                                    legal_sla_notice_statement(connection, &company, &input)
                                        .await
                                }
                                Some("legal_escalation") => {
                                    legal_escalation_notice_statement(connection, &company, &input)
                                        .await
                                }
                                Some("legal_deadline") => {
                                    legal_deadline_notice_statement(connection, &company, &input)
                                        .await
                                }
                                Some("legal_envelope_expire") => {
                                    legal_envelope_expire_statement(connection, &company, &input)
                                        .await
                                }
                                Some("beta_expire_upload") => {
                                    beta_expire_upload_statement(connection, &company, &input)
                                        .await
                                }
                                _ => Err(PgTransactionError::Business(
                                    BusinessError::invalid(
                                        "NOTIFICATION_STATEMENT_INVALID",
                                        "Use one notification statement request.",
                                    ),
                                )),
                            }
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}

/// System-context statement backend: resolves the Company from the request
/// payload and plans the notification INSERT without a browser DeviceProof.
/// Kinds whose retained planner needs the caller's unit (organization channel
/// provisioning, organization-change notices, expense draft writes) run on
/// one bounded transaction of the constructed Company pool, exactly as the
/// CollaborationWorkService dispatch does; every other kind stays DB-free.
pub struct SystemNotificationBackend {
    pool: DatabasePool,
}

impl SystemNotificationBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl StatementBackend for SystemNotificationBackend {
    fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a> {
        Box::pin(async move {
            if request.input.kind.as_deref() == Some("workflow_command_assertion_clear") {
                let values: Vec<serde_json::Value> = serde_json::from_str(
                    request.input.values_json.as_deref().unwrap_or("[]"),
                )
                .map_err(|_| {
                    BusinessError::invalid(
                        "NOTIFICATION_STATEMENT_INVALID",
                        "Use one notification statement request.",
                    )
                })?;
                return Ok(
                    erpx_collaboration_server::public::notification_statement::NotificationStatement {
                        sql: erpx_collaboration_server::public::notification_statement::WORKFLOW_ASSERTION_CLEAR_SQL
                            .to_owned(),
                        values,
                    },
                );
            }
            let company = erpx_platform_shared_server::public::CompanyId::new(
                if request.input.company_id.is_empty() {
                    "system"
                } else {
                    &request.input.company_id
                },
            )
                .map_err(|_| {
                    BusinessError::invalid(
                        "NOTIFICATION_STATEMENT_INVALID",
                        "Use one notification statement request.",
                    )
                })?;
            if request.input.kind.as_deref() == Some("roster_coverage") {
                return erpx_collaboration_server::public::notification_statement::plan_roster_coverage_statement(
                    &company,
                    &request.input,
                );
            }
            if request.input.kind.as_deref() == Some("customer_portal") {
                return plan_customer_portal_notification_statement(&company, &request.input);
            }
            if request.input.kind.as_deref() == Some("attachment_access_event") {
                return plan_attachment_access_event_statement(&company, &request.input);
            }
            if request.input.kind.as_deref() == Some("customer_portal_action") {
                return Ok(plan_customer_portal_action_statement(&company, &request.input));
            }
            if request.input.kind.as_deref() == Some("workflow_notification") {
                return plan_workflow_notification_statement(&company, &request.input);
            }
            if matches!(
                request.input.kind.as_deref(),
                Some(
                    "collaboration_org_team"
                        | "collaboration_org_room"
                        | "expense_draft_write"
                        | "organization_change"
                )
            ) {
                let input = request.input.clone();
                let company_id = company.clone();
                return PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let company_id = company_id.clone();
                            let input = input.clone();
                            Box::pin(async move {
                                match input.kind.as_deref() {
                                    Some("collaboration_org_team") => {
                                        collaboration_org_team_statement(
                                            connection,
                                            &company_id,
                                            &input,
                                        )
                                        .await
                                        .map_err(Into::into)
                                    }
                                    Some("collaboration_org_room") => {
                                        collaboration_org_room_statement(
                                            connection,
                                            &company_id,
                                            &input,
                                        )
                                        .await
                                        .map_err(Into::into)
                                    }
                                    Some("expense_draft_write") => {
                                        expense_draft_write_statement(
                                            connection,
                                            &company_id,
                                            &input,
                                        )
                                        .await
                                        .map_err(Into::into)
                                    }
                                    _ => organization_change_notification_statement(
                                        connection,
                                        &company_id,
                                        input.record_id.as_str(),
                                        &input.idempotency_key,
                                        input.event.as_deref().unwrap_or("submitted"),
                                    )
                                    .await
                                    .map_err(Into::into),
                                }
                            })
                        },
                    )
                    .await
                    .map_err(business);
            }
            if let Some(planned) =
                erpx_collaboration_server::public::notification_statement::plan_values_statement(
                    request.input.kind.as_deref().unwrap_or_default(),
                    &request.input,
                )
            {
                return planned;
            }
            erpx_collaboration_server::public::notification_statement::plan_notification_statement(
                &company,
                &request.input,
            )
        })
    }
}

impl<C: Clock + Send + Sync + 'static> StatementBackend for CollaborationWorkBackend<C> {
    fn statement<'a>(&'a self, request: StatementRequest<'a>) -> StatementFuture<'a> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .notification_statement(request.host, proof, selection, request.input.clone())
                .await
                .map_err(business)
        })
    }
}
