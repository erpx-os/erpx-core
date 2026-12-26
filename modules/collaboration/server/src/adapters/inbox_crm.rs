//! Native CRM visibility delegate for the Inbox destination port.
//!
//! This mirrors the retained TypeScript `getCRMLead` read gate in
//! `modules/crm/server/src/adapters/leads.ts` (`requireCRMPurchasedRead`
//! plus the scoped `records` read) as invoked from the staff-notification
//! projection for `crm_lead` / `crm_activity`:
//! a `crm_lead` item is visible only when the workspace-scoped lead source
//! exists (lead row in the selected Work frame backed by its CRM account and
//! contact), the reader holds current `commerce.read` authority over the
//! lead's scope, and the `sales.crm` purchase history gate passes. A
//! `crm_activity` item first resolves its lead through the retained
//! `activityLead` read; a missing link stays invisible without an error,
//! exactly like the TypeScript `continue`.
//!
//! Error-code contract (the retained per-row catch in
//! `visibleNotifications` swallows 403/404 per item): the oracle's 404/403
//! denials surface here with the exact TypeScript codes
//! (`CRM_SOURCE_NOT_FOUND`, `CRM_LEAD_NOT_FOUND`, `CRM_ACCESS_CHANGED`,
//! `PACKAGE_REQUIRED`) so composition can drop those rows exactly like the
//! retained projection. Anything else fails the Inbox page.
//!
//! Nothing here opens a pool, commits, or retries. It runs serializable-safe
//! SELECTs on the caller's connection.
//!
//! command-side guards (`workContextGuards`, `iamMutationGuards`,
//! `nativeClearCommandAssertions`) authorize commands, not reads, and are not
//! part of this read-only port.
use crate::adapters::inbox_pg::{InboxTarget, InboxTargetFuture, InboxTargetPort};
use crate::adapters::inbox_targets::{
    encode_uri_component, retained_inbox_destination, source_record_label,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::json;
use sqlx::{PgConnection, Row};

/// Source types this delegate can prove against CRM rows.
pub fn is_crm_inbox_target(source_type: &str) -> bool {
    matches!(source_type, "crm_lead" | "crm_activity")
}

/// Retained destination address for one lead, byte-identical to the
/// TypeScript `` `/crm/${encodeURIComponent(id)}` ``.
pub fn crm_lead_href(source_id: &str) -> String {
    format!("/crm/{}", encode_uri_component(source_id))
}

/// Retained destination address for one activity, byte-identical to the
/// TypeScript `` `/crm/${encodeURIComponent(lead_id)}#crm-activities` ``.
pub fn crm_activity_href(lead_id: &str) -> String {
    format!("/crm/{}#crm-activities", encode_uri_component(lead_id))
}

/// Retained purchase-history gate: `access && !access.history` denies with
/// the exact TypeScript `PACKAGE_REQUIRED` refusal.
pub fn require_purchase_history(access: &PurchasedAccess) -> Result<(), BusinessError> {
    if !access.history {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Sales CRM or retained history is required.",
        ));
    }
    Ok(())
}

fn require_history_for_mode(
    mode: PackageEnforcementMode,
    access: &PurchasedAccess,
) -> Result<(), BusinessError> {
    if mode != PackageEnforcementMode::Enforced {
        return Ok(());
    }
    require_purchase_history(access)
}

fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_SOURCE_NOT_FOUND",
        "The original CRM source is unavailable in this workspace.",
    )
}

fn opportunity_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_SOURCE_NOT_FOUND",
        "The actual original opportunity source is unavailable.",
    )
}

fn lead_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_LEAD_NOT_FOUND",
        "Lead not found in this scope.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_ACCESS_CHANGED",
        "The original sales assignment is no longer current.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_SOURCE_UNSUPPORTED",
        "This Inbox source is not part of the retained projection.",
    )
}

fn owner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_PORT_UNAVAILABLE",
        "This Inbox destination requires its owning workspace.",
    )
}

fn storage() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INBOX_TARGET_QUERY_FAILED",
        "The Inbox destination is unavailable.",
    )
}

fn pivot(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => storage(),
    }
}

/// Native CRM visibility delegate, composed via
/// `PgInboxTargets::with_delegate`. CRM-only: every other source type defers
/// to the existing fail-closed behavior instead of inventing a link.
///
/// `branch_id`/`department_id` carry the selected Work frame used by the
/// retained lead scope; without them the scope check is skipped exactly like
/// the TypeScript `(?::text IS NULL OR ...)` arms.
pub struct CrmInboxTargets {
    branch_id: Option<String>,
    department_id: Option<String>,
    assignment_id: Option<String>,
    role: Option<String>,
    enforcement: Option<PackageEnforcementMode>,
}

impl CrmInboxTargets {
    pub fn new(branch_id: Option<&str>, department_id: Option<&str>) -> Self {
        Self {
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            assignment_id: None,
            role: None,
            enforcement: None,
        }
    }

    /// Bind the exact selected assignment. Without it the unit resolves the
    /// highest active assignment for the current user and Company.
    pub fn assignment(mut self, assignment_id: Option<&str>) -> Self {
        self.assignment_id = assignment_id
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        self
    }

    pub fn role(mut self, role: Option<&str>) -> Self {
        self.role = role
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        self
    }

    /// Pin the package-enforcement mode. Without it the delegate mirrors the
    /// retained environment-driven mode exactly like composition. This seam
    /// exists so tests and composition can select a mode deterministically;
    /// it never changes what the mode means.
    pub fn enforcement_mode(mut self, mode: PackageEnforcementMode) -> Self {
        self.enforcement = Some(mode);
        self
    }
}

impl Default for CrmInboxTargets {
    fn default() -> Self {
        Self::new(None, None)
    }
}

/// Retained `commercePackageEnforcementMode`, mirrored from composition:
/// an unset value defaults to disabled, an unknown value fails closed with
/// `PACKAGE_ENFORCEMENT_CONFIGURATION`, and any non-disabled mode requires
/// the local environment (otherwise `PACKAGE_ENFORCEMENT_ENVIRONMENT`)
/// instead of bypassing the paywall.
fn enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    resolve_enforcement_mode(
        std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
            .ok()
            .as_deref(),
        std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
    )
}

fn resolve_enforcement_mode(
    raw_mode: Option<&str>,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match raw_mode.unwrap_or("disabled") {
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
    if mode != PackageEnforcementMode::Disabled && environment != Some("local") {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

/// Retained `activityLead` read: the lead behind one activity, if any.
async fn activity_lead(
    c: &mut PgConnection,
    company_id: &str,
    source_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar("SELECT lead_id FROM crm_lead_activities WHERE id=$1 AND company_id=$2")
        .bind(source_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| storage())
}

/// Retained `source()` lead scope: the lead row in the selected Work frame
/// backed by its CRM account and contact. Missing rows fail with the exact
/// TypeScript `CRM_SOURCE_NOT_FOUND` refusal.
async fn scoped_lead(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    lead_id: &str,
) -> Result<(String, String, Option<String>), BusinessError> {
    sqlx::query(
        "SELECT l.id,l.branch_id,l.department_id FROM crm_leads l \
          JOIN crm_accounts a ON a.id=l.account_id AND a.company_id=l.company_id \
          JOIN crm_contacts ct ON ct.id=l.contact_id AND ct.account_id=a.id \
          AND ct.company_id=l.company_id \
          LEFT JOIN finance_parties customer ON customer.id=a.finance_party_id \
          AND customer.company_id=l.company_id AND customer.kind='customer' \
          WHERE l.id=$1 AND l.company_id=$2 \
          AND ($3::text IS NULL OR l.branch_id=$3) \
          AND ($4::text IS NULL OR l.department_id=$4) \
          AND (a.finance_party_id IS NULL OR customer.id IS NOT NULL)",
    )
    .bind(lead_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(department_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?
    .map(|row| {
        let id: String = row.try_get("id").map_err(|_| storage())?;
        let branch: String = row.try_get("branch_id").map_err(|_| storage())?;
        let department: Option<String> =
            row.try_get("department_id").map_err(|_| storage())?;
        Ok((id, branch, department))
    })
    .transpose()?
    .ok_or_else(source_not_found)
}

const OPPORTUNITY_SQL: &str = "SELECT EXISTS(SELECT 1 FROM crm_leads l \
          JOIN crm_accounts a ON a.id=l.account_id AND a.company_id=l.company_id \
          JOIN crm_opportunities o ON o.lead_id=l.id \
          JOIN finance_parties customer ON customer.id=o.customer_id \
          AND customer.company_id=l.company_id AND customer.kind='customer' \
          AND a.finance_party_id=customer.id \
          LEFT JOIN commerce_orders quote ON quote.id=o.quote_id \
          AND quote.company_id=l.company_id AND quote.branch_id=l.branch_id \
          AND quote.department_id IS NOT DISTINCT FROM l.department_id \
          AND quote.party_id=customer.id AND quote.currency=o.currency \
          AND quote.kind='quote' \
          LEFT JOIN commerce_orders sale ON sale.id=o.sales_id \
          AND sale.company_id=l.company_id AND sale.branch_id=l.branch_id \
          AND sale.department_id IS NOT DISTINCT FROM l.department_id \
          AND sale.party_id=customer.id AND sale.currency=o.currency \
          AND sale.kind='sales' AND sale.source_id=quote.id \
          LEFT JOIN (SELECT r.id,p.company_id,p.branch_id,p.id property_id, \
          r.data_json::jsonb->>'guestId' guest_id FROM pms_records r \
          JOIN pms_properties p ON p.id=r.property_id \
          WHERE r.kind='reservation') reservation ON reservation.id=o.reservation_id \
          AND reservation.company_id=l.company_id AND reservation.branch_id=l.branch_id \
          AND EXISTS(SELECT 1 FROM crm_guest_links gl \
          WHERE gl.contact_id=l.contact_id AND gl.company_id=l.company_id \
          AND gl.guest_id=reservation.guest_id AND gl.property_id=reservation.property_id) \
          WHERE l.id=$1 AND l.company_id=$2 AND a.reviewed_by IS NOT NULL \
          AND (o.quote_id IS NULL OR quote.id IS NOT NULL) \
          AND (o.sales_id IS NULL OR sale.id IS NOT NULL) \
          AND (o.reservation_id IS NULL OR reservation.id IS NOT NULL))";
async fn opportunity_available(
    c: &mut PgConnection,
    company_id: &str,
    lead_id: &str,
) -> Result<(), BusinessError> {
    let has_opportunity: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM crm_opportunities o WHERE o.lead_id=$1)",
    )
    .bind(lead_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| storage())?;
    if !has_opportunity {
        return Ok(());
    }
    let linked: bool = sqlx::query_scalar(OPPORTUNITY_SQL)
    .bind(lead_id)
    .bind(company_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| storage())?;
    if !linked {
        return Err(opportunity_not_found());
    }
    Ok(())
}

/// Retained `requireCRMCurrentAuthority` for `commerce.read`: the reader's
const CURRENT_AUTHORITY_SQL: &str = "SELECT g.id FROM assignments g \
          WHERE g.company_id=$1 AND g.user_id=$2 AND ($3::text IS NULL OR g.id=$3) \
          AND g.revoked_at IS NULL \
          AND g.valid_from<=$4 AND g.valid_until>$4 \
          AND iam_assignment_active(g.id,$4) \
          AND iam_principal_active(g.user_id,g.company_id,$4) \
          AND iam_role_allows(g.role,g.company_id,'commerce.read') \
          AND (g.scope_kind='holding' \
            OR (g.scope_kind='branch' AND g.scope_node_id=$5) \
            OR (g.scope_kind='department' AND g.scope_node_id=$6)) \
          AND ($7::text IS NULL OR g.role=$7) \
          ORDER BY g.version DESC LIMIT 1";

fn role_missing(assignment_id: Option<&str>, signed_role: Option<&str>) -> bool {
    assignment_id.is_some() && signed_role.is_none()
}

async fn current_authority(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: Option<&str>,
    signed_role: Option<&str>,
    now: i64,
    record_branch_id: &str,
    record_department_id: Option<&str>,
) -> Result<(), BusinessError> {
    if role_missing(assignment_id, signed_role) {
        return Err(access_changed());
    }
    let authorized: Option<String> = sqlx::query_scalar(CURRENT_AUTHORITY_SQL)
    .bind(company_id)
    .bind(user_id)
    .bind(assignment_id)
    .bind(now)
    .bind(record_branch_id)
    .bind(record_department_id)
    .bind(signed_role)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    if authorized.is_none() {
        return Err(access_changed());
    }
    Ok(())
}

/// Retained `requireCRMPurchasedRead` history gate through the native
/// Commercial capability port. Disabled enforcement opens the read.
async fn purchase_history(
    c: &mut PgConnection,
    company_id: &CompanyId,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<(), BusinessError> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let catalogue = current_package_catalogue()?;
    let mut reader = PgCapabilityDecisionReader::new(company_id.clone(), c, &catalogue);
    let access = reader
        .access("sales.crm", mode, TimestampMillis::new(now))
        .await
        .map_err(pivot)?;
    require_history_for_mode(mode, &access)
}

/// Full retained `getCRMLead` proof for one lead: scoped source, opportunity
/// rule, current authority, purchase history, then the final identity read.
struct LeadProof<'a> {
    company: &'a CompanyId,
    user_id: &'a str,
    assignment_id: Option<&'a str>,
    role: Option<&'a str>,
    branch_id: Option<&'a str>,
    department_id: Option<&'a str>,
    mode: PackageEnforcementMode,
    now: i64,
    lead_id: &'a str,
}

async fn prove_lead(
    c: &mut PgConnection,
    proof: LeadProof<'_>,
) -> Result<(), BusinessError> {
    let LeadProof {
        company,
        user_id,
        assignment_id,
        role,
        branch_id,
        department_id,
        mode,
        now,
        lead_id,
    } = proof;
    let (_, record_branch, record_department) = scoped_lead(
        c,
        company.as_str(),
        branch_id,
        department_id,
        lead_id,
    )
    .await?;
    opportunity_available(c, company.as_str(), lead_id).await?;
    current_authority(
        c,
        company.as_str(),
        user_id,
        assignment_id,
        role,
        now,
        &record_branch,
        record_department.as_deref(),
    )
    .await?;
    purchase_history(c, company, mode, now).await?;
    // Retained `getLead` tail: the proven identity must still exist.
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM crm_leads WHERE id=$1 AND company_id=$2)",
    )
    .bind(lead_id)
    .bind(company.as_str())
    .fetch_one(&mut *c)
    .await
    .map_err(|_| storage())?;
    if !exists {
        return Err(lead_not_found());
    }
    Ok(())
}

impl InboxTargetPort for CrmInboxTargets {
    fn target<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        source_type: &'a str,
        source_id: &'a str,
        _source_version: i64,
    ) -> InboxTargetFuture<'a> {
        Box::pin(async move {
            if let Some(error) = deferral(source_type, source_id) {
                return Err(error);
            }
            let company = CompanyId::new(company_id).map_err(|_| storage())?;
            let mode = match self.enforcement {
                Some(mode) => mode,
                None => enforcement_mode()?,
            };
            let now: i64 = sqlx::query_scalar(
                "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint",
            )
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| storage())?;
            match source_type {
                "crm_lead" => {
                    prove_lead(
                        connection,
                        LeadProof {
                            company: &company,
                            user_id,
                            assignment_id: self.assignment_id.as_deref(),
                            role: self.role.as_deref(),
                            branch_id: self.branch_id.as_deref(),
                            department_id: self.department_id.as_deref(),
                            mode,
                            now,
                            lead_id: source_id,
                        },
                    )
                    .await?;
                    // The retained projection sets no version on CRM sources.
                    let href = crm_lead_href(source_id);
                    Ok(Some(InboxTarget {
                        href: Some(href.clone()),
                        source: Some(json!({
                            "kind": "crm_lead",
                            "id": source_id,
                            "href": href,
                            "label": source_record_label("crm_lead"),
                        })),
                    }))
                }
                "crm_activity" => {
                    let Some(lead_id) =
                        activity_lead(connection, company.as_str(), source_id).await?
                    else {
                        return Ok(None);
                    };
                    prove_lead(
                        connection,
                        LeadProof {
                            company: &company,
                            user_id,
                            assignment_id: self.assignment_id.as_deref(),
                            role: self.role.as_deref(),
                            branch_id: self.branch_id.as_deref(),
                            department_id: self.department_id.as_deref(),
                            mode,
                            now,
                            lead_id: &lead_id,
                        },
                    )
                    .await?;
                    let href = crm_activity_href(&lead_id);
                    Ok(Some(InboxTarget {
                        href: Some(href.clone()),
                        source: Some(json!({
                            "kind": "crm_activity",
                            "id": source_id,
                            "href": href,
                            "label": source_record_label("crm_activity"),
                        })),
                    }))
                }
                _ => Err(unsupported()),
            }
        })
    }
}

fn deferral(source_type: &str, source_id: &str) -> Option<BusinessError> {
    if is_crm_inbox_target(source_type) {
        return None;
    }
    if retained_inbox_destination(source_type, source_id).is_some() {
        Some(owner_unavailable())
    } else {
        Some(unsupported())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history_access(history: bool) -> PurchasedAccess {
        PurchasedAccess {
            new_work: false,
            settle_existing: false,
            history,
            revision: String::new(),
            codes: erpx_commercial_server::public::capability_decision::PurchasedAccessCodes {
                new_work:
                    erpx_commercial_server::public::purchases::PackageDecisionCode::PackageRequired,
                settle_existing:
                    erpx_commercial_server::public::purchases::PackageDecisionCode::PackageRequired,
                history:
                    erpx_commercial_server::public::purchases::PackageDecisionCode::PackageRequired,
            },
        }
    }

    #[test]
    fn routing_covers_only_the_crm_slice() {
        assert!(is_crm_inbox_target("crm_lead"));
        assert!(is_crm_inbox_target("crm_activity"));
        for other in [
            "notice",
            "collaboration_action",
            "calendar_appointment",
            "support_ticket",
            "crm",
            "future_source",
            "",
        ] {
            assert!(!is_crm_inbox_target(other), "{other}");
        }
    }

    #[test]
    fn hrefs_encode_exactly_like_the_typescript_projection() {
        assert_eq!(crm_lead_href("lead-1"), "/crm/lead-1");
        assert_eq!(crm_lead_href("seg/one two"), "/crm/seg%2Fone%20two");
        assert_eq!(crm_activity_href("lead-1"), "/crm/lead-1#crm-activities");
        assert_eq!(
            crm_activity_href("seg/one two"),
            "/crm/seg%2Fone%20two#crm-activities"
        );
        assert_eq!(crm_activity_href("😀"), "/crm/%F0%9F%98%80#crm-activities");
    }

    #[test]
    fn crm_kinds_keep_their_retained_labels() {
        assert_eq!(source_record_label("crm_lead"), "Crm lead");
        assert_eq!(source_record_label("crm_activity"), "Crm activity");
    }

    #[test]
    fn missing_purchase_history_denies_with_the_retained_code() {
        let denied = require_purchase_history(&history_access(false)).unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PACKAGE_REQUIRED");
        assert_eq!(
            denied.message,
            "Sales CRM or retained history is required."
        );
        assert!(require_purchase_history(&history_access(true)).is_ok());
    }

    #[test]
    fn shadow_admits_unpurchased_history_and_enforced_denies_it() {
        use erpx_commercial_server::public::capability_decision::purchased_access;
        use erpx_commercial_server::public::purchases::CompanyPurchaseFacts;
        use erpx_platform_shared_server::public::TimestampMillis;
        let catalogue = current_package_catalogue().unwrap();
        let facts = CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        };
        let shadow = purchased_access(
            &catalogue,
            &facts,
            "company",
            "sales.crm",
            PackageEnforcementMode::Shadow,
            TimestampMillis::new(1000),
        )
        .unwrap();
        assert!(shadow.history);
        assert!(
            require_history_for_mode(PackageEnforcementMode::Shadow, &history_access(false))
                .is_ok()
        );
        assert!(require_history_for_mode(PackageEnforcementMode::Shadow, &shadow).is_ok());
        assert!(
            require_history_for_mode(PackageEnforcementMode::Disabled, &history_access(false))
                .is_ok()
        );
        let enforced = purchased_access(
            &catalogue,
            &facts,
            "company",
            "sales.crm",
            PackageEnforcementMode::Enforced,
            TimestampMillis::new(1000),
        )
        .unwrap();
        assert!(!enforced.history);
        let denied =
            require_history_for_mode(PackageEnforcementMode::Enforced, &enforced).unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PACKAGE_REQUIRED");
        assert!(
            require_history_for_mode(PackageEnforcementMode::Enforced, &history_access(true))
                .is_ok()
        );
    }

    #[test]
    fn oracle_denials_keep_their_exact_codes_kinds_and_messages() {
        let not_found = source_not_found();
        assert_eq!(not_found.kind, FailureKind::NotFound);
        assert_eq!(not_found.code, "CRM_SOURCE_NOT_FOUND");
        assert_eq!(
            not_found.message,
            "The original CRM source is unavailable in this workspace."
        );
        let opportunity_gone = opportunity_not_found();
        assert_eq!(opportunity_gone.kind, FailureKind::NotFound);
        assert_eq!(opportunity_gone.code, "CRM_SOURCE_NOT_FOUND");
        assert_eq!(
            opportunity_gone.message,
            "The actual original opportunity source is unavailable."
        );
        let gone = lead_not_found();
        assert_eq!(gone.kind, FailureKind::NotFound);
        assert_eq!(gone.code, "CRM_LEAD_NOT_FOUND");
        assert_eq!(gone.message, "Lead not found in this scope.");
        let changed = access_changed();
        assert_eq!(changed.kind, FailureKind::Forbidden);
        assert_eq!(changed.code, "CRM_ACCESS_CHANGED");
        assert_eq!(
            changed.message,
            "The original sales assignment is no longer current."
        );
    }

    #[test]
    fn delegate_failures_keep_their_exact_bodies() {
        let deferred = owner_unavailable();
        assert_eq!(deferred.kind, FailureKind::Unavailable);
        assert_eq!(deferred.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        assert_eq!(
            deferred.message,
            "This Inbox destination requires its owning workspace."
        );
        let unsupported_source = unsupported();
        assert_eq!(unsupported_source.kind, FailureKind::Unavailable);
        assert_eq!(unsupported_source.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
        assert_eq!(
            unsupported_source.message,
            "This Inbox source is not part of the retained projection."
        );
        let unavailable = storage();
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "INBOX_TARGET_QUERY_FAILED");
        assert_eq!(unavailable.message, "The Inbox destination is unavailable.");
    }

    #[test]
    fn enforcement_mode_requires_local_for_every_non_disabled_mode() {
        // Unset defaults to disabled in any environment.
        assert_eq!(
            resolve_enforcement_mode(None, None).unwrap(),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            resolve_enforcement_mode(Some("disabled"), Some("production")).unwrap(),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            resolve_enforcement_mode(Some("shadow"), Some("local")).unwrap(),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            resolve_enforcement_mode(Some("enforced"), Some("local")).unwrap(),
            PackageEnforcementMode::Enforced
        );
        // Shadow and enforced alike fail closed outside local, with the
        // retained environment code (never the configuration code).
        for raw in ["shadow", "enforced"] {
            for environment in [None, Some("production"), Some("development")] {
                let denied = resolve_enforcement_mode(Some(raw), environment).unwrap_err();
                assert_eq!(denied.kind, FailureKind::Unavailable, "{raw}");
                assert_eq!(denied.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "{raw}");
                assert_eq!(
                    denied.message,
                    "Package enforcement is unavailable in this environment.",
                    "{raw}"
                );
            }
        }
        let misconfigured = resolve_enforcement_mode(Some("bogus"), Some("local")).unwrap_err();
        assert_eq!(misconfigured.kind, FailureKind::Unavailable);
        assert_eq!(misconfigured.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        assert_eq!(
            misconfigured.message,
            "Package enforcement is unavailable."
        );
    }

    #[test]
    fn role_builder_binds_the_signed_role_and_clears_on_empty() {
        assert_eq!(CrmInboxTargets::default().role, None);
        let bound = CrmInboxTargets::new(None, None).role(Some("crm_reader"));
        assert_eq!(bound.role.as_deref(), Some("crm_reader"));
        let cleared =
            CrmInboxTargets::new(None, None).role(Some("crm_reader")).role(Some(""));
        assert_eq!(cleared.role, None);
        assert_eq!(CrmInboxTargets::new(None, None).role(None).role, None);
    }

    #[test]
    fn authority_sql_pins_the_signed_role_like_the_owner_read() {
        assert!(
            CURRENT_AUTHORITY_SQL.contains("($7::text IS NULL OR g.role=$7)"),
            "authority SQL must pin g.role to the signed role: {CURRENT_AUTHORITY_SQL}"
        );
        for placeholder in ["$1", "$2", "$3", "$4", "$5", "$6", "$7"] {
            assert!(
                CURRENT_AUTHORITY_SQL.contains(placeholder),
                "authority SQL must bind {placeholder}: {CURRENT_AUTHORITY_SQL}"
            );
        }
        assert!(CURRENT_AUTHORITY_SQL
            .contains("iam_role_allows(g.role,g.company_id,'commerce.read')"));
    }

    #[test]
    fn pinned_assignment_without_signed_role_fails_closed() {
        assert!(role_missing(Some("grant-1"), None));
        assert!(!role_missing(Some("grant-1"), Some("crm_reader")));
        assert!(!role_missing(None, None));
        assert!(!role_missing(None, Some("crm_reader")));
        let denied = access_changed();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "CRM_ACCESS_CHANGED");
    }

    #[test]
    fn non_crm_sources_defer_before_crm_resolution() {
        let deferred = deferral("commerce_order", "o-1").expect("retained owner source");
        assert_eq!(deferred.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        let unknown = deferral("future_source", "x").expect("unknown source");
        assert_eq!(unknown.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
        assert!(deferral("crm_lead", "lead-1").is_none());
        assert!(deferral("crm_activity", "act-1").is_none());
    }

    #[test]
    fn opportunity_sql_requires_every_linked_owner_row() {
        for required in [
            "(o.quote_id IS NULL OR quote.id IS NOT NULL)",
            "(o.sales_id IS NULL OR sale.id IS NOT NULL)",
            "(o.reservation_id IS NULL OR reservation.id IS NOT NULL)",
            "sale.source_id=quote.id",
            "quote.department_id IS NOT DISTINCT FROM l.department_id",
            "crm_guest_links gl",
            "gl.contact_id=l.contact_id",
            "a.reviewed_by IS NOT NULL",
        ] {
            assert!(OPPORTUNITY_SQL.contains(required), "{required}");
        }
    }
}
