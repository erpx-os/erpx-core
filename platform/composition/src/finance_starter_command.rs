//! DRAFT r19 (not merged): composition backend for `finance_starter_command_http`.
//!
//! Lead integration: copy to `platform/composition/src/finance_starter_command.rs`, declare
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
use erpx_finance_server::public::finance_starter_command::{
    StarterCommandActor, StarterCommandFacts, StarterOrganizationNode, StarterOrganizationPort,
    create_finance_starter, lock_finance_starter_command_sources,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    selected_command_authority::require_selected_actor_current,
    work_context::{HoldingWorkspaceRequest, WorkScopeKind},
};
use erpx_organization_server::public::organization_owner_write::{lock_statement, owner_statement};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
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

fn business_starter(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "FINANCE_STARTER_COMMAND_UNAVAILABLE",
            "The starter command is unavailable.",
        ),
    }
}

/// Retained TypeScript `financeReferenceCapabilities()`
/// (purchase-boundary): accounting first, then every `finance.*`
/// capability included by any catalogue definition, in catalogue
/// order, deduplicated. Copied from
/// `finance_dimension_command.rs`.
fn finance_reference_capabilities(catalogue: &CommercialCatalogue) -> Vec<String> {
    let mut capabilities = vec!["finance.accounting".to_owned()];
    for definition in catalogue.definitions() {
        for capability in &definition.included_capabilities {
            if capability.starts_with("finance.") && !capabilities.contains(capability) {
                capabilities.push(capability.clone());
            }
        }
    }
    capabilities
}

#[derive(Clone, Copy)]
struct StarterCommandSources;

impl HoldingWorkSourcePreparation for StarterCommandSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_finance_starter_command_sources(c).await?;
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
fn starter_actor(current: &AuthorizedWorkContext) -> StarterCommandActor {
    let selection = current.selection();
    let workspace = selection.workspace();
    let assignment = selection.assignment();
    StarterCommandActor {
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: None,
        iam: None,
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
    }
}

fn holding_scope(current: &AuthorizedWorkContext) -> bool {
    let workspace = current.selection().workspace();
    workspace.branch_id.is_none()
        && workspace.department_id.is_none()
        && matches!(
            current.selection().assignment().scope_kind,
            WorkScopeKind::Holding
        )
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

/// Shared-configuration / alternative-capability selection,
/// generalized from `finance_dimension_command.rs`: in Enforced
/// mode the selected capability is the first candidate GRANTED at
/// `purpose`, else the first GRANTED for history, else the first
/// candidate; its denial at `purpose` then surfaces. Disabled
/// returns no purchase; other modes report purchased with no
/// witness (dimension precedent for Shadow).
struct InspectCandidates<'a> {
    holding: &'a HoldingId,
    company: &'a CompanyId,
    catalogue: &'a CommercialCatalogue,
    mode: PackageEnforcementMode,
    candidates: &'a [String],
    purpose: CapabilityPurpose,
    now: TimestampMillis,
}

async fn inspect_candidates(
    c: &mut PgConnection,
    args: &InspectCandidates<'_>,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    if args.mode == PackageEnforcementMode::Disabled {
        return Ok((false, None));
    }
    if args.mode != PackageEnforcementMode::Enforced {
        return Ok((true, None));
    }
    let mut selected: Option<String> = None;
    for check_purpose in [args.purpose, CapabilityPurpose::History] {
        for capability in args.candidates {
            let inspection = PgCompanyPurchaseReader::new(
                args.holding.clone(),
                args.company.clone(),
                &mut *c,
                args.catalogue,
            )
            .inspect(
                &PurchaseRequest {
                    capabilities: vec![capability.clone()],
                    purpose: check_purpose,
                    mode: PackageEnforcementMode::Enforced,
                },
                args.now,
            )
            .await?;
            if inspection
                .access
                .iter()
                .any(|access| access.decision.allowed)
            {
                selected = Some(capability.clone());
                break;
            }
        }
        if selected.is_some() || check_purpose == CapabilityPurpose::History {
            break;
        }
    }
    let capability = selected.unwrap_or_else(|| args.candidates[0].clone());
    let inspection = PgCompanyPurchaseReader::new(
        args.holding.clone(),
        args.company.clone(),
        &mut *c,
        args.catalogue,
    )
    .inspect(
        &PurchaseRequest {
            capabilities: vec![capability],
            purpose: args.purpose,
            mode: PackageEnforcementMode::Enforced,
        },
        args.now,
    )
    .await?;
    let witness = inspection.require_allowed()?.clone();
    let purchased = inspection.access.iter().all(|a| a.allowed_by_mode);
    Ok((purchased, Some(witness)))
}

async fn inspect_reference(
    c: &mut PgConnection,
    holding: &HoldingId,
    company: &CompanyId,
    catalogue: &CommercialCatalogue,
    mode: PackageEnforcementMode,
    purpose: CapabilityPurpose,
    now: TimestampMillis,
) -> Result<(bool, Option<PurchaseWitness>), Error> {
    let candidates = finance_reference_capabilities(catalogue);
    inspect_candidates(
        c,
        &InspectCandidates {
            holding,
            company,
            catalogue,
            mode,
            candidates: &candidates,
            purpose,
            now,
        },
    )
    .await
}

pub struct FinanceStarterCommandBackend {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<dyn Clock + Send + Sync>,
    pub purchase_mode: PackageEnforcementMode,

    pub organization: Arc<dyn StarterOrganizationPort>,
}

impl FinanceStarterCommandBackend {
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

impl erpx_finance_server::public::finance_starter_command_http::FinanceStarterCommandHttpBackend
    for FinanceStarterCommandBackend
{
    fn create<'a>(
        &'a self,
        request: erpx_finance_server::public::finance_starter_command_http::FinanceStarterCreateRequest<'a>,
    ) -> erpx_finance_server::public::finance_starter_command_http::FinanceStarterCommandHttpFuture<'a>{
        Box::pin(async move {
            let (proof, branch, department, company) = self.session(request.headers)?;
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
            let organization = self.organization.clone();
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
                            expected: None,
                            mutation: true,
                        })
                    },
                    WorkAuthorizationRequest {
                        permission: ("finance.write").into(),
                        module: Some("finance".into()),
                        destination: "finance/setup/starter".into(),
                        api: true,
                    },
                    StarterCommandSources,
                    move |c, current| {
                        let holding = holding.clone();
                        let company = company.clone();
                        let catalogue = catalogue.clone();
                        let clock = clock.clone();
                        let command_key = command_key.clone();
                        let input = input.clone();
                        let organization = organization.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding
                                || current.selection().workspace().company_id != company
                            {
                                return Err(scope().into());
                            }
                            require_selected_actor_current(c, current, clock.now().get()).await?;
                            current.require_permission("finance.write")?;
                            let (purchased, witness) = inspect_reference(
                                c,
                                &holding,
                                &company,
                                &catalogue,
                                mode,
                                CapabilityPurpose::NewWork,
                                clock.now(),
                            )
                            .await?;
                            lock_finance_starter_command_sources(c).await?;
                            let actor = starter_actor(current);
                            let facts = StarterCommandFacts {
                                has_write_permission: current.has_permission("finance.write"),
                                company_scoped: holding_scope(current),
                                purchased,
                                enforcement_disabled: mode == PackageEnforcementMode::Disabled,
                            };
                            let result = create_finance_starter(
                                c,
                                &actor,
                                &facts,
                                organization.as_ref(),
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
                .map_err(business_starter)
        })
    }
}

const STARTER_COMPANY_LOCK: &str = "org_lock_finance_starter_company";

const STARTER_ORGANIZATION_NODES: &str = "finance_starter_organization_nodes";

fn organization_unavailable() -> Error {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_STARTER_ORGANIZATION_UNAVAILABLE",
        "The Finance starter organization port is unavailable.",
    ))
}

fn renumbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    for character in sql.chars() {
        if character == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(character);
        }
    }
    out
}

pub struct PgStarterOrganization;

impl StarterOrganizationPort for PgStarterOrganization {
    fn lock_company<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<bool, Error>> + Send + 'a>> {
        Box::pin(async move {
            let lock = lock_statement(STARTER_COMPANY_LOCK).ok_or_else(organization_unavailable)?;
            if lock.bind_count != 1 {
                return Err(organization_unavailable());
            }
            let sql = renumbered(lock.sql);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await?;
            Ok(row.is_some())
        })
    }

    fn organization_nodes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StarterOrganizationNode>, Error>> + Send + 'a>>
    {
        Box::pin(async move {
            use sqlx::Row as _;
            let (plan_sql, values) = owner_statement(
                STARTER_ORGANIZATION_NODES,
                &[Value::String(company_id.to_owned())],
            )
            .map_err(|_| organization_unavailable())?;
            let mut binds = Vec::with_capacity(values.len());
            for value in &values {
                binds.push(
                    value
                        .as_str()
                        .ok_or_else(organization_unavailable)?
                        .to_owned(),
                );
            }
            let mut query = sqlx::query(sqlx::AssertSqlSafe(renumbered(&plan_sql)));
            for bind in &binds {
                query = query.bind(bind.as_str());
            }
            let rows = query.fetch_all(&mut *connection).await?;
            let mut nodes = Vec::with_capacity(rows.len());
            for row in &rows {
                nodes.push(StarterOrganizationNode {
                    id: row
                        .try_get::<String, _>("id")
                        .map_err(|_| organization_unavailable())?,
                    kind: row
                        .try_get::<String, _>("kind")
                        .map_err(|_| organization_unavailable())?,
                    display_name: row
                        .try_get::<String, _>("display_name")
                        .map_err(|_| organization_unavailable())?,
                });
            }
            Ok(nodes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn renumbered_uses_positional_binds() {
        assert_eq!(
            renumbered("SELECT id FROM t WHERE id=? AND company_id=?"),
            "SELECT id FROM t WHERE id=$1 AND company_id=$2"
        );
        assert_eq!(renumbered("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn starter_company_lock_plan_is_bound_for_update() {
        let lock = lock_statement(STARTER_COMPANY_LOCK).expect("registered lock plan");
        assert_eq!(lock.bind_count, 1);
        assert!(lock.sql.contains("FOR UPDATE"));
        let sql = renumbered(lock.sql);
        assert!(sql.contains("id=$1"));
        assert!(!sql.contains('?'));
    }

    #[test]
    fn starter_nodes_plan_binds_company_once() {
        let (sql, values) = owner_statement(STARTER_ORGANIZATION_NODES, &[json!("company")])
            .expect("registered nodes plan");
        assert_eq!(values, vec![json!("company")]);
        let sql = renumbered(&sql);
        assert!(sql.contains("company_id=$1"));
        assert!(!sql.contains('?'));
        assert!(owner_statement(STARTER_ORGANIZATION_NODES, &[]).is_err());
    }

    #[test]
    fn starter_kinds_are_the_registry_literals() {
        assert_eq!(STARTER_COMPANY_LOCK, "org_lock_finance_starter_company");
        assert_eq!(
            STARTER_ORGANIZATION_NODES,
            "finance_starter_organization_nodes"
        );
    }
}
