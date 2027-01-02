//! Composition session/purchase binds for the native Finance
//! posting-prerequisites router.
//!
//! The session adapter runs the retained Account inbound proof through
//! the Holding work authorizer and projects the authorized context onto
//! the finance-owned `PostingPrereqSession` shape (same actor mapping
//! the journal-detail backend uses). The purchase adapter reads the
//! Commercial owner facts on the caller's Holding connection for every
//! requested capability and purpose; it never defaults a verdict.
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, PgCompanyPurchaseReader, PurchaseRequest,
    current_package_catalogue,
};
use erpx_finance_server::public::document_history::{
    FinanceEnforcementMode, FinancePurchaseCodes, FinancePurchasedAccess,
};
use erpx_finance_server::public::native_r3_posting_prereq::{
    PostingPrereqHttpFuture, PostingPrereqPurchasePort, PostingPrereqSession,
    PostingPrereqSessionPort, data_unavailable,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    command_metadata::project_queued_command_iam,
    effective_authority::{
        HoldingWorkAuthorizer, WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, HoldingId, TimestampMillis};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn optional_slug(
    headers: &HeaderMap,
    name: &str,
) -> Result<Option<String>, BusinessError> {
    match header_str(headers, name) {
        None => Ok(None),
        Some(value)
            if !value.is_empty()
                && value.len() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                }) =>
        {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(data_unavailable()),
    }
}

/// Session proof for one Holding: inbound Account request -> device
/// proof -> selected-work authorization -> finance session projection.
pub(crate) struct PostingPrereqSessionAdapter {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
}

impl PostingPrereqSessionAdapter {
    pub(crate) fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        policy: Arc<AccountPolicy>,
    ) -> Self {
        Self { authorizer, policy }
    }
}

impl PostingPrereqSessionPort for PostingPrereqSessionAdapter {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PostingPrereqHttpFuture<'a, PostingPrereqSession> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(data_unavailable());
            }
            let company_id = CompanyId::new(
                header_str(headers, "x-erpx-context-company")
                    .ok_or_else(data_unavailable)?
                    .to_owned(),
            )?;
            let workspace = HoldingWorkspaceRequest {
                company_id,
                branch_slug: optional_slug(headers, "x-erpx-workspace-branch")?,
                department_slug: optional_slug(headers, "x-erpx-workspace-department")?,
                expected: None,
                mutation: false,
            };
            let authorizer = self.authorizer.clone();
            authorizer
                .execute(
                    host,
                    inbound.into_proof(),
                    workspace,
                    WorkAuthorizationRequest {
                        permission: WorkPermissionRequirement::SelectedAssignment,
                        module: Some("finance".to_owned()),
                        destination: "finance/posting-prerequisites".to_owned(),
                        api: true,
                    },
                    move |_connection, current| {
                        Box::pin(async move {
                            let actor = crate::finance_journal_detail::command_actor(current)?;
                            // `CommandIamProjection` serializes camelCase and
                            // carries no authority field; the queued variant
                            // appends the freshly authorized assignment
                            // version TS `requireQueuedCommandAuthority`
                            // re-resolves. Read the camelCase keys TS hashes.
                            let iam = serde_json::to_value(project_queued_command_iam(current)?)
                                .map_err(|_| data_unavailable())?;
                            let object = iam.as_object().ok_or_else(data_unavailable)?;
                            let strings = |key: &str| -> Vec<String> {
                                object
                                    .get(key)
                                    .and_then(|value| value.as_array())
                                    .map(|values| {
                                        values
                                            .iter()
                                            .filter_map(|value| value.as_str().map(str::to_owned))
                                            .collect()
                                    })
                                    .unwrap_or_default()
                            };
                            let integer = |key: &str| {
                                object.get(key).and_then(|value| value.as_i64())
                            };
                            Ok(PostingPrereqSession {
                                actor,
                                permissions: strings("permissions"),
                                holding_id: current.holding_id().as_str().to_owned(),
                                // TS `WorkContext.authority`
                                // (`native-account-context.ts`): session id,
                                // selection revision, assignment version.
                                authority: Some(serde_json::json!({
                                    "sessionId": current.session_id().as_str(),
                                    "revision": current.selection().revision(),
                                    "assignmentVersion": current.selection().assignment().version,
                                })),
                                queued_assignment_version: integer("queuedAssignmentVersion"),
                                identity_version: integer("identityVersion"),
                                role_revision: integer("roleRevision"),
                                hr_appointment_version: integer("hrAppointmentVersion"),
                                person_user_ids: strings("personUserIds"),
                            })
                        })
                    },
                )
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => data_unavailable(),
                })
        })
    }
}

/// Commercial purchased-access reads for one Holding, on the caller's
/// connection, for every requested capability and purpose.
pub(crate) struct PostingPrereqPurchaseAdapter {
    holding: HoldingId,
}

impl PostingPrereqPurchaseAdapter {
    pub(crate) fn new(holding: HoldingId) -> Self {
        Self { holding }
    }
}

impl PostingPrereqPurchasePort for PostingPrereqPurchaseAdapter {
    fn read_purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capabilities: &'a [&'static str],
    ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
        let now = TimestampMillis::new(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
                .unwrap_or(0),
        );
        self.read_at(connection, mode, company_id, capabilities, now)
    }
}

impl PostingPrereqPurchaseAdapter {
    pub(crate) fn read_at<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        mode: FinanceEnforcementMode,
        company_id: &'a str,
        capabilities: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, FinancePurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let catalogue = current_package_catalogue()?;
            let company = CompanyId::new(company_id.to_owned())?;
            let package_mode = match mode {
                FinanceEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
                FinanceEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                FinanceEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
            };
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company,
                connection,
                &catalogue,
            );
            let wanted: Vec<String> = capabilities.iter().map(|c| (*c).to_owned()).collect();
            let mut allowed: BTreeMap<(String, &'static str), bool> = BTreeMap::new();
            let mut codes: BTreeMap<(String, &'static str), String> = BTreeMap::new();
            let mut revision = String::new();
            for (purpose, axis) in [
                (CapabilityPurpose::History, "history"),
                (CapabilityPurpose::NewWork, "new_work"),
                (CapabilityPurpose::SettleExisting, "settle_existing"),
            ] {
                let inspection = reader
                    .inspect(
                        &PurchaseRequest {
                            capabilities: wanted.clone(),
                            purpose,
                            mode: package_mode,
                        },
                        now,
                    )
                    .await?;
                if revision.is_empty() {
                    revision = inspection.revision.clone();
                }
                for access in &inspection.access {
                    allowed.insert(
                        (access.capability.clone(), axis),
                        access.allowed_by_mode,
                    );
                    codes.insert(
                        (access.capability.clone(), axis),
                        access.decision.code.as_code().to_owned(),
                    );
                }
            }
            let mut map = BTreeMap::new();
            for capability in capabilities {
                let get = |axis: &str| {
                    allowed
                        .get(&((*capability).to_owned(), axis))
                        .copied()
                        .ok_or_else(data_unavailable)
                };
                let code = |axis: &str| {
                    codes
                        .get(&((*capability).to_owned(), axis))
                        .cloned()
                        .ok_or_else(data_unavailable)
                };
                map.insert(
                    (*capability).to_owned(),
                    FinancePurchasedAccess {
                        new_work: get("new_work")?,
                        settle_existing: get("settle_existing")?,
                        history: get("history")?,
                        revision: revision.clone(),
                        codes: FinancePurchaseCodes {
                            new_work: code("new_work")?,
                            settle_existing: code("settle_existing")?,
                            history: code("history")?,
                        },
                    },
                );
            }
            Ok(map)
        })
    }
}
