//! PostgreSQL prepare checks for the native CRM lead-create and identity
//! intake commands.
//!
//! These are the owner-local halves of the retained TypeScript checks that
//! ran inside `withCRMPurchasedCommand`: lead-create Marketing/PMS
//! reference existence (`crmLeadCreateReferences`) and the purchase-source
//! scope probes for account, contact and guest-link targets (`source()` in
//! `adapters/purchases.ts`, planned as
//! `CRM_RD_PURCHASE_SOURCE_ACCOUNT` / `_CONTACT` / `_GUEST_LINK` in
//! `native_read_workspace_sql`). Failure codes and messages are the
//! retained wire contract. Current authority, purchase admission, PMS
//! guest-sharing witnesses beyond existence, recipient eligibility and the
//! Workflow ledger remain composition responsibilities; a passed check
//! here grants none of them.
use crate::domain::intake::require_selected_branch;
use crate::domain::leads_native::LeadCreatePlan;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

async fn serializable(connection: &mut PgConnection) -> Result<(), Error> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("CRM_INTAKE_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("CRM_INTAKE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

fn source_not_found() -> Error {
    not_found(
        "CRM_SOURCE_NOT_FOUND",
        "The original CRM source is unavailable in this workspace.",
    )
}

/// Lead-create reference and selected-scope preparation. Runs after the
/// plan is validated and before any owner row is written. The selected
/// department is composition-supplied; the lead row itself is stamped
/// with it by the apply step, as the retained writer stamps
/// `a.departmentId`.
pub async fn prepare_lead_create(
    connection: &mut PgConnection,
    company_id: &str,
    selected_branch_id: Option<&str>,
    selected_department_id: Option<&str>,
    plan: &LeadCreatePlan,
) -> Result<(), Error> {
    serializable(connection).await?;
    require_selected_branch(selected_branch_id, &plan.branch_id).map_err(Error::from)?;
    if let Some(campaign_id) = plan.campaign_id.as_deref() {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.marketing_campaigns WHERE id=$1 AND company_id=$2)",
        )
        .bind(campaign_id)
        .bind(company_id)
        .fetch_one(&mut *connection)
        .await?;
        if !exists {
            return Err(not_found(
                "CRM_CAMPAIGN_NOT_FOUND",
                "Campaign not found in this Company.",
            ));
        }
    }
    if plan.source_kind.as_deref() == Some("form") {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.marketing_lead_candidates candidate \
             JOIN public.marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version \
             JOIN public.marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active' \
             JOIN public.marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit' \
             WHERE candidate.id=$1 AND candidate.company_id=$2 AND candidate.branch_id=$3 AND ($4::text IS NULL OR candidate.department_id=$5) AND length(trim(candidate.consent_evidence))>=3)",
        )
        .bind(plan.source_id.as_deref().unwrap_or(""))
        .bind(company_id)
        .bind(&plan.branch_id)
        .bind(selected_department_id)
        .bind(selected_department_id)
        .fetch_one(&mut *connection)
        .await?;
        if !exists {
            return Err(not_found(
                "MARKETING_CANDIDATE_NOT_FOUND",
                "The actual form candidate is required.",
            ));
        }
    }
    if plan.source_kind.as_deref() == Some("pms") {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM public.pms_records reservation \
             JOIN public.pms_properties property ON property.id=reservation.property_id \
             WHERE reservation.id=$1 AND reservation.kind='reservation' AND property.company_id=$2 AND property.branch_id=$3)",
        )
        .bind(plan.source_id.as_deref().unwrap_or(""))
        .bind(company_id)
        .bind(&plan.branch_id)
        .fetch_one(&mut *connection)
        .await?;
        if !exists {
            return Err(not_found(
                "CRM_RESERVATION_NOT_FOUND",
                "The actual Hotel reservation is required.",
            ));
        }
    }
    Ok(())
}

/// Account purchase-source scope for `create-contact`: the account must be
/// visible in the selected branch/department (created by the actor, or
/// reached through a lead in scope) and its Finance link, when present,
/// must still resolve to a customer in this Company.
pub async fn require_account_source(
    connection: &mut PgConnection,
    company_id: &str,
    actor_user_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    account_id: &str,
) -> Result<(), Error> {
    serializable(connection).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.crm_accounts a \
         LEFT JOIN public.finance_parties f ON f.id=a.finance_party_id AND f.company_id=a.company_id AND f.kind='customer' \
         WHERE a.id=$1 AND a.company_id=$2 AND (a.finance_party_id IS NULL OR f.id IS NOT NULL) \
         AND ($3::text IS NULL OR a.created_by=$4 OR EXISTS(SELECT 1 FROM public.crm_leads l WHERE l.account_id=a.id AND l.company_id=a.company_id AND l.branch_id=$5 AND ($6::text IS NULL OR l.department_id=$7))))",
    )
    .bind(account_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor_user_id)
    .bind(branch_id)
    .bind(department_id)
    .bind(department_id)
    .fetch_one(&mut *connection)
    .await?;
    if !exists {
        return Err(source_not_found());
    }
    Ok(())
}

/// Contact purchase-source scope for `link-guest` (the retained target):
/// same account-visibility rule, reached through the contact's account or
/// a lead carrying the contact in the selected scope.
pub async fn require_contact_source(
    connection: &mut PgConnection,
    company_id: &str,
    actor_user_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    contact_id: &str,
) -> Result<(), Error> {
    serializable(connection).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM public.crm_contacts c \
         JOIN public.crm_accounts a ON a.id=c.account_id AND a.company_id=c.company_id \
         LEFT JOIN public.finance_parties f ON f.id=a.finance_party_id AND f.company_id=a.company_id AND f.kind='customer' \
         WHERE c.id=$1 AND c.company_id=$2 AND (a.finance_party_id IS NULL OR f.id IS NOT NULL) \
         AND ($3::text IS NULL OR a.created_by=$4 OR EXISTS(SELECT 1 FROM public.crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=$5 AND ($6::text IS NULL OR l.department_id=$7))))",
    )
    .bind(contact_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor_user_id)
    .bind(branch_id)
    .bind(department_id)
    .bind(department_id)
    .fetch_one(&mut *connection)
    .await?;
    if !exists {
        return Err(source_not_found());
    }
    Ok(())
}

/// Guest-link purchase-source scope for `guest-sharing`: the link's PMS
/// guest must still exist at the linked property in this Company, the
/// account must be visible in scope, and the property branch must equal
/// the selected branch when one is selected.
pub async fn require_guest_link_source(
    connection: &mut PgConnection,
    company_id: &str,
    actor_user_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    link_id: &str,
) -> Result<(), Error> {
    serializable(connection).await?;
    let property_branch: Option<String> = sqlx::query_scalar(
        "SELECT p.branch_id FROM public.crm_guest_links g \
         JOIN public.crm_contacts c ON c.id=g.contact_id AND c.company_id=g.company_id \
         JOIN public.crm_accounts a ON a.id=c.account_id AND a.company_id=c.company_id \
         JOIN public.pms_records guest ON guest.id=g.guest_id AND guest.kind='guest' \
         JOIN public.pms_properties p ON p.id=guest.property_id AND p.id=g.property_id AND p.company_id=g.company_id \
         LEFT JOIN public.finance_parties f ON f.id=a.finance_party_id AND f.company_id=a.company_id AND f.kind='customer' \
         WHERE g.id=$1 AND g.company_id=$2 AND (a.finance_party_id IS NULL OR f.id IS NOT NULL) \
         AND ($3::text IS NULL OR a.created_by=$4 OR EXISTS(SELECT 1 FROM public.crm_leads l WHERE l.contact_id=c.id AND l.company_id=c.company_id AND l.branch_id=$5 AND ($6::text IS NULL OR l.department_id=$7)))",
    )
    .bind(link_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(actor_user_id)
    .bind(branch_id)
    .bind(department_id)
    .bind(department_id)
    .fetch_optional(&mut *connection)
    .await?;
    match property_branch {
        Some(branch) if branch_id.is_none_or(|selected| selected == branch) => Ok(()),
        _ => Err(source_not_found()),
    }
}
