//! Native Finance visibility delegate for the Inbox destination port.
//!
//! This mirrors the retained per-row TypeScript read gates for the
//! notification-visible Finance sources:
//! - `invoice`: `getInvoice` in
//!   `modules/finance/server/src/adapters/finance-invoice-read.ts`
//!   (`requireFinanceDocumentHistory` for `invoice` plus the company-scoped
//!   invoice identity read, 404 `INVOICE_NOT_FOUND`).
//! - `journal`: `journalDetail` in
//!   `modules/finance/server/src/adapters/ledger.ts` (the ordinary,
//!   non-initial-stock path: `requireFinanceDocumentHistory` for `journal`
//!   plus the company-scoped journal identity read, 404 `JOURNAL_NOT_FOUND`).
//! - `refund`: `getRefund` in
//!   `modules/finance/server/src/adapters/refunds.ts`
//!   (`withRefundPurchasedRead` for an obligation — `requireFinanceDocumentHistory`
//!   for `refund` — plus the frame-scoped obligation read, 404
//!   `REFUND_NOT_FOUND`).
//!
//! Denials surface with the exact TypeScript codes so composition can drop
//!
//! Nothing here opens a pool, commits, or retries. It runs serializable-safe
//! SELECTs on the caller's connection.
//!
//! Faithful-mirror notes (documented, not silent):
//! - The command-side guards (`workContextGuards`, `iamMutationGuards`,
//!   assertion clearing) authorize commands, not reads, and are not part of
//!   this read-only port; the JWT-static `requirePermission` half is enforced
//!   database-current via `iam_role_allows` on the reader's assignment.
//! - Only the base-capability purchase proof is mirrored
//!   (`finance.accounting` for invoice/journal, `finance.banking` for
//!   refund). The included-foundation fallback with cross-owner commerce /
//!   inventory / POS / PMS / payroll proofs, the additional-capabilities
//!   check, and the standalone service-invoice receipt proof belong to other
//!   owners; where the oracle would grant through them, this delegate fails
//!   closed instead of duplicating divergent logic.
//! - Initial physical-count journals (service / POS / manufacturing / sales
//!   markers) take entirely different retained branches with their own
//!   capabilities and 404s; this delegate proves every journal on the
//!   ordinary path. A marked journal may resolve here while the oracle
//!   hides it (or the reverse when only a foundation is purchased).
//! - Invoice and journal identity reads are company-scoped only, exactly
//!   like the retained reads; the selected Work frame constrains the refund
//!   obligation and the assignment branch check, never the invoice/journal.
use crate::adapters::inbox_pg::{InboxTarget, InboxTargetFuture, InboxTargetPort};
use crate::adapters::inbox_targets::{
    encode_uri_component, retained_inbox_destination, source_record_label,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::json;
use sqlx::{PgConnection, Row};

/// Source types this delegate can prove against Finance rows.
pub fn is_finance_inbox_target(source_type: &str) -> bool {
    matches!(source_type, "invoice" | "journal" | "refund")
}

/// Retained destination address for one invoice, byte-identical to the
/// TypeScript `` `/finance/invoices/${encodeURIComponent(id)}` ``.
pub fn finance_invoice_href(source_id: &str) -> String {
    format!("/finance/invoices/{}", encode_uri_component(source_id))
}

/// Retained destination address for one journal, byte-identical to the
/// TypeScript `` `/finance/journals/${encodeURIComponent(id)}` ``.
pub fn finance_journal_href(source_id: &str) -> String {
    format!("/finance/journals/{}", encode_uri_component(source_id))
}

/// Retained destination address for one refund, byte-identical to the
/// TypeScript `` `/finance/refunds/${encodeURIComponent(id)}` ``.
pub fn finance_refund_href(source_id: &str) -> String {
    format!("/finance/refunds/{}", encode_uri_component(source_id))
}

/// Retained base capability per document kind: `finance.accounting` backs
/// invoices and journals, `finance.banking` backs refunds.
pub fn finance_document_capability(source_type: &str) -> Option<&'static str> {
    match source_type {
        "invoice" | "journal" => Some("finance.accounting"),
        "refund" => Some("finance.banking"),
        _ => None,
    }
}

fn invoice_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INVOICE_NOT_FOUND",
        "Invoice not found in this company.",
    )
}

fn journal_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "JOURNAL_NOT_FOUND",
        "Journal not found.",
    )
}

fn refund_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REFUND_NOT_FOUND",
        "Refund obligation not found.",
    )
}

fn finance_access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_ACCESS_CHANGED",
        "Choose a current Finance assignment.",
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

/// Native Finance visibility delegate, composed via
/// `PgInboxTargets::with_delegate`. Finance-only: every other source type
/// defers to the existing fail-closed behavior instead of inventing a link.
///
/// `branch_id`/`department_id` carry the selected Work frame used by the
/// retained refund scope and the assignment branch check; invoice and journal
/// identity reads stay company-scoped exactly like the retained reads.
pub struct FinanceInboxTargets {
    branch_id: Option<String>,
    department_id: Option<String>,
    assignment_id: Option<String>,
    enforcement: Option<PackageEnforcementMode>,
}

impl FinanceInboxTargets {
    pub fn new(branch_id: Option<&str>, department_id: Option<&str>) -> Self {
        Self {
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            assignment_id: None,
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

    /// Pin the package-enforcement mode. Without it the delegate mirrors the
    /// retained finance environment-driven mode exactly. This seam exists so
    /// tests and composition can select a mode deterministically; it never
    /// changes what the mode means.
    pub fn enforcement_mode(mut self, mode: PackageEnforcementMode) -> Self {
        self.enforcement = Some(mode);
        self
    }
}

impl Default for FinanceInboxTargets {
    fn default() -> Self {
        Self::new(None, None)
    }
}

/// Retained `financePackageEnforcementMode`, mirrored from the TypeScript
/// oracle (`developmentPackageEnforcementMode`): disabled opens the read,
/// every other known mode requires the local environment, and an unknown
/// value fails closed with the configuration code.
fn enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode =
        std::env::var("ERPX_FINANCE_PACKAGE_ENFORCEMENT").unwrap_or_else(|_| "disabled".to_owned());
    let environment = std::env::var("ERPX_ENVIRONMENT").ok();
    enforcement_mode_for(&mode, environment.as_deref())
}

/// Environment-free core of [`enforcement_mode`], kept separate so the
/// retained table can be pinned without mutating the process environment.
fn authority_required(_source_type: &str, _mode: PackageEnforcementMode) -> bool {
    true
}

fn enforcement_mode_for(
    mode: &str,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let require_local = || -> Result<(), BusinessError> {
        if environment != Some("local") {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_ENVIRONMENT",
                "Package enforcement is unavailable in this environment.",
            ));
        }
        Ok(())
    };
    match mode {
        "disabled" => Ok(PackageEnforcementMode::Disabled),
        "shadow" => {
            require_local()?;
            Ok(PackageEnforcementMode::Shadow)
        }
        "enforced" => {
            require_local()?;
            Ok(PackageEnforcementMode::Enforced)
        }
        _ => Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_CONFIGURATION",
            "Package enforcement is unavailable.",
        )),
    }
}

const AUTHORITY_SQL: &str = "SELECT g.id FROM assignments g \
     WHERE g.company_id=$1 AND g.user_id=$2 AND ($3::text IS NULL OR g.id=$3) \
     AND g.valid_from<=$4 AND g.valid_until>$4 AND g.revoked_at IS NULL \
     AND ($5::text IS NULL OR g.branch_id IS NULL OR g.branch_id=$5) \
     AND iam_assignment_active(g.id,$4) \
     AND iam_principal_active(g.user_id,g.company_id,$4) \
     AND iam_role_allows(g.role,g.company_id,'finance.read') \
     ORDER BY g.version DESC LIMIT 1";

/// Retained `requireFinanceCurrentAuthority` database half: the reader's
/// assignment must be current over the selected frame, with the JWT-static
/// `finance.read` permission enforced database-current via `iam_role_allows`.
async fn current_authority(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    assignment_id: Option<&str>,
    branch_id: Option<&str>,
    now: i64,
) -> Result<(), BusinessError> {
    let authorized: Option<String> = sqlx::query_scalar(AUTHORITY_SQL)
    .bind(company_id)
    .bind(user_id)
    .bind(assignment_id)
    .bind(now)
    .bind(branch_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    if authorized.is_none() {
        return Err(finance_access_changed());
    }
    Ok(())
}

/// Retained purchase-history gate for the document base capability through
/// the native Commercial capability port. The refusal carries the exact
/// decision code and message from the TypeScript throw.
async fn purchase_history(
    c: &mut PgConnection,
    company_id: &CompanyId,
    capability: &str,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<(), BusinessError> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(());
    }
    let catalogue = current_package_catalogue()?;
    let mut reader = PgCapabilityDecisionReader::new(company_id.clone(), c, &catalogue);
    reader
        .require(
            capability,
            CapabilityPurpose::History,
            mode,
            TimestampMillis::new(now),
        )
        .await
        .map_err(pivot)?;
    Ok(())
}

/// Retained invoice identity read SQL, mirroring
/// `finance_rd_invoice2_invoice_snapshot`: the party join binds by id only
/// (no company equality, exactly like the oracle SQL); the invoice row
/// itself is company-scoped, plus the numeric version the projection
/// surfaces.
const INVOICE_IDENTITY_SQL: &str = "SELECT i.id,i.version FROM finance_invoices i \
     JOIN finance_parties p ON p.id=i.party_id \
     WHERE i.id=$1 AND i.company_id=$2";

async fn invoice_identity(
    c: &mut PgConnection,
    company_id: &str,
    source_id: &str,
) -> Result<Option<(String, i64)>, BusinessError> {
    sqlx::query(INVOICE_IDENTITY_SQL)
    .bind(source_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?
    .map(|row| {
        let id: String = row.try_get("id").map_err(|_| storage())?;
        let version: i64 = row.try_get("version").map_err(|_| storage())?;
        Ok((id, version))
    })
    .transpose()
}

const JOURNAL_IDENTITY_SQL: &str =
    "SELECT id,version FROM finance_journals WHERE id=$1 AND company_id=$2";

/// Retained journal identity read: company-scoped, plus the numeric version
/// the projection surfaces.
async fn journal_identity(
    c: &mut PgConnection,
    company_id: &str,
    source_id: &str,
) -> Result<Option<(String, i64)>, BusinessError> {
    sqlx::query(JOURNAL_IDENTITY_SQL)
        .bind(source_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| storage())?
        .map(|row| {
            let id: String = row.try_get("id").map_err(|_| storage())?;
            let version: i64 = row.try_get("version").map_err(|_| storage())?;
            Ok((id, version))
        })
        .transpose()
}

/// Retained refund obligation identity read SQL, mirroring
/// `finance_rd_refund_obligation_point_obligation`: the party join binds
/// by id only (no company equality, exactly like the oracle SQL); the
/// obligation row itself is company- plus Work-frame-scoped.
const REFUND_IDENTITY_SQL: &str = "SELECT o.id FROM finance_refund_obligations o \
     JOIN finance_parties p ON p.id=o.party_id \
     WHERE o.id=$1 AND o.company_id=$2 \
     AND ($3::text IS NULL OR o.branch_id=$3) \
     AND ($4::text IS NULL OR o.department_id=$4)";

async fn refund_identity(
    c: &mut PgConnection,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
    source_id: &str,
) -> Result<Option<String>, BusinessError> {
    sqlx::query_scalar(REFUND_IDENTITY_SQL)
    .bind(source_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(department_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())
}

impl InboxTargetPort for FinanceInboxTargets {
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
            // Deferral is decided on the source type alone, before every
            // Finance gate: a non-Finance source must never surface this
            // delegate's enforcement or storage failures, because the
            // composition chain only continues past the deferral codes.
            match source_type {
                "invoice" | "journal" | "refund" => {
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
                    // The retained document-history gate runs authority before
                    // purchase, then the identity read proves the row.
                    if authority_required(source_type, mode) {
                        current_authority(
                            connection,
                            company.as_str(),
                            user_id,
                            self.assignment_id.as_deref(),
                            self.branch_id.as_deref(),
                            now,
                        )
                        .await?;
                    }
                    match source_type {
                        "invoice" => {
                            purchase_history(
                                connection,
                                &company,
                                "finance.accounting",
                                mode,
                                now,
                            )
                            .await?;
                            let Some((id, version)) =
                                invoice_identity(connection, company.as_str(), source_id).await?
                            else {
                                return Err(invoice_not_found());
                            };
                            let href = finance_invoice_href(source_id);
                            Ok(Some(InboxTarget {
                                href: Some(href.clone()),
                                source: Some(json!({
                                    "kind": "invoice",
                                    "id": id,
                                    "version": version,
                                    "href": href,
                                    "label": source_record_label("invoice"),
                                })),
                            }))
                        }
                        "journal" => {
                            purchase_history(
                                connection,
                                &company,
                                "finance.accounting",
                                mode,
                                now,
                            )
                            .await?;
                            let Some((id, version)) =
                                journal_identity(connection, company.as_str(), source_id).await?
                            else {
                                return Err(journal_not_found());
                            };
                            let href = finance_journal_href(source_id);
                            Ok(Some(InboxTarget {
                                href: Some(href.clone()),
                                source: Some(json!({
                                    "kind": "journal",
                                    "id": id,
                                    "version": version,
                                    "href": href,
                                    "label": source_record_label("journal"),
                                })),
                            }))
                        }
                        _ => {
                            purchase_history(
                                connection,
                                &company,
                                "finance.banking",
                                mode,
                                now,
                            )
                            .await?;
                            let id = refund_identity(
                                connection,
                                company.as_str(),
                                self.branch_id.as_deref(),
                                self.department_id.as_deref(),
                                source_id,
                            )
                            .await?
                            .ok_or_else(refund_not_found)?;
                            let href = finance_refund_href(source_id);
                            Ok(Some(InboxTarget {
                                href: Some(href.clone()),
                                source: Some(json!({
                                    "kind": "refund",
                                    "id": id,
                                    "href": href,
                                    "label": source_record_label("refund"),
                                })),
                            }))
                        }
                    }
                }
                _ if retained_inbox_destination(source_type, source_id).is_some() => {
                    Err(owner_unavailable())
                }
                _ => Err(unsupported()),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_commercial_server::public::purchases::{PackageDecision, PackageDecisionCode};

    #[test]
    fn routing_covers_only_the_finance_slice() {
        assert!(is_finance_inbox_target("invoice"));
        assert!(is_finance_inbox_target("journal"));
        assert!(is_finance_inbox_target("refund"));
        for other in [
            "notice",
            "collaboration_action",
            "calendar_appointment",
            "crm_lead",
            "crm_activity",
            "commerce_order",
            "supplier_batch",
            "support_ticket",
            "finance",
            "future_source",
            "",
        ] {
            assert!(!is_finance_inbox_target(other), "{other}");
        }
    }

    #[test]
    fn hrefs_encode_exactly_like_the_typescript_projection() {
        assert_eq!(finance_invoice_href("inv-1"), "/finance/invoices/inv-1");
        assert_eq!(
            finance_invoice_href("seg/one two"),
            "/finance/invoices/seg%2Fone%20two"
        );
        assert_eq!(finance_journal_href("jou-1"), "/finance/journals/jou-1");
        assert_eq!(
            finance_journal_href("seg/one two"),
            "/finance/journals/seg%2Fone%20two"
        );
        assert_eq!(finance_refund_href("ref-1"), "/finance/refunds/ref-1");
        assert_eq!(
            finance_refund_href("seg/one two"),
            "/finance/refunds/seg%2Fone%20two"
        );
        assert_eq!(finance_journal_href("😀"), "/finance/journals/%F0%9F%98%80");
    }

    #[test]
    fn document_capability_table_matches_the_retained_bases() {
        assert_eq!(
            finance_document_capability("invoice"),
            Some("finance.accounting")
        );
        assert_eq!(
            finance_document_capability("journal"),
            Some("finance.accounting")
        );
        assert_eq!(
            finance_document_capability("refund"),
            Some("finance.banking")
        );
        assert_eq!(finance_document_capability("supplier_batch"), None);
        assert_eq!(finance_document_capability("payment"), None);
        assert_eq!(finance_document_capability(""), None);
    }

    #[test]
    fn finance_kinds_keep_their_retained_labels() {
        assert_eq!(source_record_label("invoice"), "Invoice");
        assert_eq!(source_record_label("journal"), "Journal");
        assert_eq!(source_record_label("refund"), "Refund");
    }

    #[test]
    fn oracle_denials_keep_their_exact_codes_kinds_and_messages() {
        let missing = invoice_not_found();
        assert_eq!(missing.kind, FailureKind::NotFound);
        assert_eq!(missing.code, "INVOICE_NOT_FOUND");
        assert_eq!(missing.message, "Invoice not found in this company.");
        let journal = journal_not_found();
        assert_eq!(journal.kind, FailureKind::NotFound);
        assert_eq!(journal.code, "JOURNAL_NOT_FOUND");
        assert_eq!(journal.message, "Journal not found.");
        let refund = refund_not_found();
        assert_eq!(refund.kind, FailureKind::NotFound);
        assert_eq!(refund.code, "REFUND_NOT_FOUND");
        assert_eq!(refund.message, "Refund obligation not found.");
        let changed = finance_access_changed();
        assert_eq!(changed.kind, FailureKind::Forbidden);
        assert_eq!(changed.code, "FINANCE_ACCESS_CHANGED");
        assert_eq!(changed.message, "Choose a current Finance assignment.");
    }

    #[test]
    fn enforcement_mode_table_matches_the_retained_oracle() {
        // Disabled opens the read in every environment.
        for environment in [None, Some("local"), Some("production")] {
            assert_eq!(
                enforcement_mode_for("disabled", environment).unwrap(),
                PackageEnforcementMode::Disabled
            );
        }
        // Shadow and enforced both require the local environment; the
        // retained oracle rejects either mode anywhere else.
        assert_eq!(
            enforcement_mode_for("shadow", Some("local")).unwrap(),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            enforcement_mode_for("enforced", Some("local")).unwrap(),
            PackageEnforcementMode::Enforced
        );
        for mode in ["shadow", "enforced"] {
            for environment in [None, Some("production"), Some("staging")] {
                let error = enforcement_mode_for(mode, environment).unwrap_err();
                assert_eq!(error.kind, FailureKind::Unavailable, "{mode}");
                assert_eq!(error.code, "PACKAGE_ENFORCEMENT_ENVIRONMENT", "{mode}");
                assert_eq!(
                    error.message, "Package enforcement is unavailable in this environment.",
                    "{mode}"
                );
            }
        }
        // Unknown values fail closed with the configuration code, checked
        // before the environment, exactly like the retained oracle.
        for mode in ["", "bogus", "ENFORCED", "Shadow", " shadow"] {
            for environment in [None, Some("local"), Some("production")] {
                let error = enforcement_mode_for(mode, environment).unwrap_err();
                assert_eq!(error.kind, FailureKind::Unavailable, "{mode}");
                assert_eq!(error.code, "PACKAGE_ENFORCEMENT_CONFIGURATION", "{mode}");
                assert_eq!(
                    error.message, "Package enforcement is unavailable.",
                    "{mode}"
                );
            }
        }
    }

    #[test]
    fn fail_closed_deferrals_keep_their_exact_codes_kinds_and_messages() {
        // These two codes are the composition chain's deferral signal, so
        // their spelling is load-bearing outside this delegate.
        let unsupported = unsupported();
        assert_eq!(unsupported.kind, FailureKind::Unavailable);
        assert_eq!(unsupported.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
        assert_eq!(
            unsupported.message,
            "This Inbox source is not part of the retained projection."
        );
        let owner = owner_unavailable();
        assert_eq!(owner.kind, FailureKind::Unavailable);
        assert_eq!(owner.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        assert_eq!(
            owner.message,
            "This Inbox destination requires its owning workspace."
        );
        let storage = storage();
        assert_eq!(storage.kind, FailureKind::Unavailable);
        assert_eq!(storage.code, "INBOX_TARGET_QUERY_FAILED");
        assert_eq!(storage.message, "The Inbox destination is unavailable.");
    }

    #[test]
    fn routing_and_capability_are_exact_case_sensitive_and_in_agreement() {
        for kind in ["invoice", "journal", "refund"] {
            assert!(is_finance_inbox_target(kind), "{kind}");
            assert!(finance_document_capability(kind).is_some(), "{kind}");
        }
        for other in [
            "Invoice", "INVOICE", "invoices", "invoice ", " invoice", "Journal", "JOURNAL",
            "Refund", "REFUND", "refunds", " refund",
        ] {
            assert!(!is_finance_inbox_target(other), "{other}");
            assert_eq!(finance_document_capability(other), None, "{other}");
        }
    }

    #[test]
    fn hrefs_preserve_encode_uri_component_unreserved_marks() {
        // JavaScript `encodeURIComponent` leaves these bytes untouched.
        assert_eq!(
            finance_invoice_href("a!'~*()b-c_d.e09AZ"),
            "/finance/invoices/a!'~*()b-c_d.e09AZ"
        );
        assert_eq!(finance_invoice_href(""), "/finance/invoices/");
        assert_eq!(finance_journal_href(""), "/finance/journals/");
        assert_eq!(finance_refund_href(""), "/finance/refunds/");
        // Reserved bytes are percent-encoded with uppercase hex.
        assert_eq!(
            finance_refund_href("a?b#c&d=e%f+g"),
            "/finance/refunds/a%3Fb%23c%26d%3De%25f%2Bg"
        );
        assert_eq!(finance_journal_href("a/b?c"), "/finance/journals/a%2Fb%3Fc");
    }

    #[test]
    fn builders_pin_frame_assignment_and_enforcement_selection() {
        let default = FinanceInboxTargets::default();
        assert_eq!(default.branch_id, None);
        assert_eq!(default.department_id, None);
        assert_eq!(default.assignment_id, None);
        assert_eq!(default.enforcement, None);

        let framed = FinanceInboxTargets::new(Some("branch"), Some("department"));
        assert_eq!(framed.branch_id.as_deref(), Some("branch"));
        assert_eq!(framed.department_id.as_deref(), Some("department"));
        assert_eq!(framed.assignment_id, None);
        assert_eq!(framed.enforcement, None);

        // An empty assignment pin binds nothing, like an absent one; the
        // unit then resolves the highest current assignment itself.
        assert_eq!(
            FinanceInboxTargets::new(Some("branch"), Some("department"))
                .assignment(Some("grant"))
                .assignment_id
                .as_deref(),
            Some("grant")
        );
        assert_eq!(
            FinanceInboxTargets::new(Some("branch"), Some("department"))
                .assignment(Some(""))
                .assignment_id,
            None
        );
        assert_eq!(
            FinanceInboxTargets::new(Some("branch"), Some("department"))
                .assignment(None)
                .assignment_id,
            None
        );
        // Re-pinning replaces the previous assignment, including clearing it.
        assert_eq!(
            FinanceInboxTargets::new(None, None)
                .assignment(Some("grant"))
                .assignment(Some(""))
                .assignment_id,
            None
        );

        let enforced =
            FinanceInboxTargets::new(None, None).enforcement_mode(PackageEnforcementMode::Shadow);
        assert_eq!(enforced.enforcement, Some(PackageEnforcementMode::Shadow));
    }

    #[test]
    fn identity_reads_join_the_party_by_id_only_like_the_oracle() {
        // The retained snapshots join the party by id only
        // (`finance_rd_invoice2_invoice_snapshot`,
        // `finance_rd_refund_obligation_point_obligation`); the document
        // row itself stays company-scoped.
        assert!(INVOICE_IDENTITY_SQL.contains("JOIN finance_parties p ON p.id=i.party_id"));
        assert!(!INVOICE_IDENTITY_SQL.contains("p.company_id=i.company_id"));
        assert!(INVOICE_IDENTITY_SQL.contains("WHERE i.id=$1 AND i.company_id=$2"));
        assert!(REFUND_IDENTITY_SQL.contains("JOIN finance_parties p ON p.id=o.party_id"));
        assert!(!REFUND_IDENTITY_SQL.contains("p.company_id=o.company_id"));
        assert!(REFUND_IDENTITY_SQL.contains("WHERE o.id=$1 AND o.company_id=$2"));
        assert!(REFUND_IDENTITY_SQL.contains("($3::text IS NULL OR o.branch_id=$3)"));
        assert!(REFUND_IDENTITY_SQL.contains("($4::text IS NULL OR o.department_id=$4)"));
    }

    #[test]
    fn authority_and_journal_reads_pin_revocation_and_company_scope() {
        assert!(AUTHORITY_SQL.contains("WHERE g.company_id=$1 AND g.user_id=$2"));
        assert!(AUTHORITY_SQL.contains("($3::text IS NULL OR g.id=$3)"));
        assert!(AUTHORITY_SQL.contains("g.valid_from<=$4 AND g.valid_until>$4"));
        assert!(AUTHORITY_SQL.contains("g.revoked_at IS NULL"));
        assert!(AUTHORITY_SQL.contains("($5::text IS NULL OR g.branch_id IS NULL OR g.branch_id=$5)"));
        assert!(AUTHORITY_SQL.contains("iam_assignment_active(g.id,$4)"));
        assert!(AUTHORITY_SQL.contains("iam_principal_active(g.user_id,g.company_id,$4)"));
        assert!(AUTHORITY_SQL.contains("iam_role_allows(g.role,g.company_id,'finance.read')"));
        assert_eq!(
            JOURNAL_IDENTITY_SQL,
            "SELECT id,version FROM finance_journals WHERE id=$1 AND company_id=$2"
        );
    }

    #[test]
    fn authority_runs_in_every_mode_for_every_finance_kind() {
        for kind in ["invoice", "journal", "refund"] {
            for mode in [
                PackageEnforcementMode::Disabled,
                PackageEnforcementMode::Shadow,
                PackageEnforcementMode::Enforced,
            ] {
                assert!(authority_required(kind, mode), "{kind} {mode:?}");
            }
        }
    }

    #[test]
    fn journal_proves_on_the_ordinary_path_without_an_initial_stock_gate() {
        assert_eq!(
            JOURNAL_IDENTITY_SQL,
            "SELECT id,version FROM finance_journals WHERE id=$1 AND company_id=$2"
        );
        assert!(!JOURNAL_IDENTITY_SQL.contains("inventory_counts"));
        assert!(!JOURNAL_IDENTITY_SQL.contains("command_receipts"));
        assert!(!JOURNAL_IDENTITY_SQL.contains("finance_book_postings"));
    }

    #[test]
    fn purchase_gate_permits_shadow_denial_and_protects_enforced_denial() {
        let denied = PackageDecision {
            allowed: false,
            code: PackageDecisionCode::PackageRequired,
        };
        let granted = PackageDecision {
            allowed: true,
            code: PackageDecisionCode::Granted,
        };
        assert!(PackageEnforcementMode::Disabled.permits(denied));
        assert!(PackageEnforcementMode::Shadow.permits(denied));
        assert!(!PackageEnforcementMode::Enforced.permits(denied));
        assert!(PackageEnforcementMode::Enforced.permits(granted));
    }
}
