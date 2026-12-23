//! DRAFT r19 (not merged): composition backend for `finance_bank_match_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_bank_match_command.rs`, declare
//! the module, and wire PDA per `PDA_SNIPPETS.md` in this lane.
//! Shape mirrors the surviving command backends
//! (`finance_instrument_command.rs` / `finance_book_rule_command.rs`,
//! with the `finance_due_draft_schedule_command.rs` fresh-actor check
//! and the `finance_workspace_reads.rs` purchase-witness pattern):
//! Account session + Holding audience from the inbound request
//! headers (the trait requests carry no token field; `headers` is the
//! token carrier, parsed by `parse_inbound_account_request` into a
//! proof), Company from the `x-erpx-context-company` gateway header,
//! permission + fresh-actor recheck + purchase witness
//! (`inspect(...).require_allowed()?.clone()`, revalidated after the
//! owner command) inside the serializable Holding unit, owner lock
//! sources prepared before the unit and re-acquired inside it, then
//! the owner command on that unit.
//!
//! Idempotency-Key: the owner router already validated the unique
//! `idempotency-key` header into `request.key: &CommandKey`
//! (`CommandKey::new`, 8..=180 chars) before calling this trait; the
//! backend clones the validated key and never re-reads the header.
//! Replay/fingerprint handling stays in the owner command.
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseRequest, PurchaseWitness, lock_commercial_authority_sources,
};
use erpx_finance_server::public::finance_bank_match_command::{
    DecideBankMatchGroupParams, FinanceBankMatchCommandActor, FinanceBankMatchCommandFacts,
    create_bank_csv_mapping, decide_bank_match_group, import_mapped_bank_csv,
    lock_finance_bank_match_command_sources, propose_bank_match_group,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest},
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment.",
    )
}

fn business_bank_match(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_BANK_MATCH_COMMAND_UNAVAILABLE",
            "The bank match command is unavailable.",
        ),
    }
}

fn expected(headers: &HeaderMap) -> Result<ExpectedWorkSelection, BusinessError> {
    let revision = unique_request_header(headers, "x-erpx-context-revision")?
        .ok_or_else(not_found)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current work revision.")
        })?;
    let assignment_version = unique_request_header(headers, "x-erpx-context-assignment-version")?
        .ok_or_else(not_found)?
        .parse()
        .map_err(|_| {
            BusinessError::invalid("VALIDATION_FAILED", "Use the current assignment version.")
        })?;
    let assignment_id = AssignmentId::new(
        unique_request_header(headers, "x-erpx-context-assignment")?.ok_or_else(not_found)?,
    )?;
    Ok(ExpectedWorkSelection {
        revision,
        assignment_id,
        assignment_version,
    })
}

#[derive(Clone, Copy)]
struct BankMatchCommandSources;

impl HoldingWorkSourcePreparation for BankMatchCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_bank_match_command_sources(c).await?;
            lock_commercial_authority_sources(c).await
        })
    }
}

/// Organization-id actor for the owner fingerprint. The TS
/// authority/iam facts stay unset: no synchronous composition
/// accessor exposes the TS WorkContext projections, so Rust-written
/// receipts are self-consistent while a TS-minted key replayed here
/// fails closed as an idempotency conflict (instrument precedent;
/// lead probe decides whether byte parity is required before
/// pinning). Linked person user ids come from the command IAM
/// metadata where the owner actor carries them.
fn bank_match_actor(current: &AuthorizedWorkContext) -> FinanceBankMatchCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    FinanceBankMatchCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

struct InspectAllowed<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    capability: &'a str,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
}

async fn inspect_allowed(
    c: &mut PgConnection,
    inspect: InspectAllowed<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let InspectAllowed {
        holding,
        company,
        catalogue,
        mode,
        capability,
        purpose,
        now,
    } = inspect;
    if mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    let inspection =
        PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability.to_owned()],
                    purpose,
                    mode,
                },
                now,
            )
            .await?;
    let witness = inspection.require_allowed()?.clone();
    let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
    Ok((purchased, Some(witness)))
}

async fn revalidate_allowed(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    witness: &PurchaseWitness,
    now: TimestampMillis,
) -> Result<(), Error> {
    PgCompanyPurchaseReader::new(holding.clone(), company.clone(), &mut *c, catalogue)
        .revalidate(witness, now)
        .await?
        .require_allowed()?;
    Ok(())
}

pub struct FinanceBankMatchCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,
}

impl FinanceBankMatchCommandBackend {
    fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, Option<String>, Option<String>, CompanyId), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        let company = unique_request_header(headers, "x-erpx-context-company")?
            .filter(|value| !value.is_empty() && value.len() <= 200)
            .ok_or_else(scope)?;
        Ok((
            inbound.into_proof(),
            branch,
            department,
            CompanyId::new(company)?,
        ))
    }
}

impl
    erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchCommandHttpBackend
    for FinanceBankMatchCommandBackend
{
    fn create_mapping<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_bank_match_command_http::FinanceBankCsvMappingCreateRequest<'a>,
    ) -> erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchCommandHttpFuture<'a, erpx_finance_server::public::finance_bank_match_command::CreatedBankCsvMappingResult>{
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let expected_selection = expected(request.headers)?;
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: Some(expected_selection),
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/bank-csv-mappings".into(),
                        api: true,
                    },
                    BankMatchCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                InspectAllowed {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::NewWork,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            lock_finance_bank_match_command_sources(c).await?;
                            let actor = bank_match_actor(current);
                            let facts = FinanceBankMatchCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = create_bank_csv_mapping(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_bank_match)
        })
    }

    fn import_csv<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_bank_match_command_http::FinanceBankCsvImportCreateRequest<'a>,
    ) -> erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchCommandHttpFuture<'a, erpx_finance_server::public::finance_bank_match_command::ImportedBankCsvResult>{
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let expected_selection = expected(request.headers)?;
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: Some(expected_selection),
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/bank-csv-imports".into(),
                        api: true,
                    },
                    BankMatchCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                InspectAllowed {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            lock_finance_bank_match_command_sources(c).await?;
                            let actor = bank_match_actor(current);
                            let facts = FinanceBankMatchCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = import_mapped_bank_csv(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_bank_match)
        })
    }

    fn propose<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchGroupProposeRequest<'a>,
    ) -> erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchCommandHttpFuture<'a, erpx_finance_server::public::finance_bank_match_command::ProposedBankMatchResult>{
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let expected_selection = expected(request.headers)?;
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: Some(expected_selection),
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/bank-match-groups".into(),
                        api: true,
                    },
                    BankMatchCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                InspectAllowed {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            lock_finance_bank_match_command_sources(c).await?;
                            let actor = bank_match_actor(current);
                            let facts = FinanceBankMatchCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = propose_bank_match_group(
                                c,
                                &actor,
                                &facts,
                                &command_key,
                                &input,
                                clock.now().get(),
                            )
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_bank_match)
        })
    }

    fn decide<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchGroupDecideRequest<'a>,
    ) -> erpx_finance_server::public::finance_bank_match_command_http::FinanceBankMatchCommandHttpFuture<'a, erpx_finance_server::public::finance_bank_match_command::DecidedBankMatchResult>{
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
            let expected_selection = expected(request.headers)?;
            let headers = request.headers.clone();
            let input_company = company.clone();
            let input_branch = branch.clone();
            let input_department = department.clone();
            let holding = self.holding.clone();
            let catalogue = self.catalogue.clone();
            let clock = self.clock.clone();
            let mode = self.purchase_mode;
            let command_key = request.key.clone();
            let input = request.input.clone();
            let group_id = request.group_id.to_owned();
            let action = request.action;
            self.authorizer
                .execute_with_sources_deferred(
                    request.host,
                    proof,
                    move || {
                        if unique_request_header(&headers, "x-erpx-context-company")?
                            .is_some_and(|value| value != input_company.as_str())
                        {
                            return Err(scope());
                        }
                        Ok(HoldingWorkspaceRequest {
                            company_id: input_company.clone(),
                            branch_slug: input_branch.clone(),
                            department_slug: input_department.clone(),
                            expected: Some(expected_selection),
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: ("finance.approve").into(),
                        module: Some("finance".into()),
                        destination: "finance/bank-match-groups".into(),
                        api: true,
                    },
                    BankMatchCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let group_id = group_id.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.approve")?;
                            let (purchased, witness) = inspect_allowed(
                                c,
                                InspectAllowed {
                                    holding: &holding,
                                    company: &company,
                                    catalogue: &catalogue,
                                    mode,
                                    capability: "finance.banking",
                                    purpose: CapabilityPurpose::SettleExisting,
                                    now: clock.now(),
                                },
                            )
                            .await?;
                            lock_finance_bank_match_command_sources(c).await?;
                            let actor = bank_match_actor(current);
                            let facts = FinanceBankMatchCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                has_approve_permission: current.has_permission("finance.approve"),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = decide_bank_match_group(DecideBankMatchGroupParams {
                                c,
                                actor: &actor,
                                facts: &facts,
                                command: &command_key,
                                group_id: &group_id,
                                action,
                                input: &input,
                                now: clock.now().get(),
                            })
                            .await?;
                            if let Some(witness) = &witness {
                                revalidate_allowed(
                                    c,
                                    &holding,
                                    &company,
                                    &catalogue,
                                    witness,
                                    clock.now(),
                                )
                                .await?;
                            }
                            Ok(result)
                        })
                    },
                )
                .await
                .map_err(business_bank_match)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::expected;
    use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderValue};

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    fn stamped() -> HeaderMap {
        headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ])
    }

    #[test]
    fn expected_reads_current_stamps() {
        let selected = expected(&stamped()).unwrap();
        assert_eq!(selected.revision, 7);
        assert_eq!(selected.assignment_version, 3);
        assert_eq!(selected.assignment_id.as_str(), "assignment-1");
    }

    #[test]
    fn expected_rejects_missing_revision() {
        let error = expected(&headers(&[
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn expected_rejects_non_numeric_revision() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "seven"),
            ("x-erpx-context-assignment-version", "3"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
    }

    #[test]
    fn expected_rejects_missing_assignment() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment-version", "3"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }

    #[test]
    fn expected_rejects_missing_assignment_version() {
        let error = expected(&headers(&[
            ("x-erpx-context-revision", "7"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]))
        .unwrap_err();
        assert_eq!(error.code, "NOT_FOUND");
    }
}
