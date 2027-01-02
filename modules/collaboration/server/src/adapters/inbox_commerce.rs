//! Native Commerce visibility delegate for the Inbox destination port.
//!
//! This mirrors the retained TypeScript `getOrder` read gate in
//! `modules/commerce/server/src/adapters/commerce-order-read.ts`
//! (`requireCommerceOrderRead` — scoped source, kind capability, current
//! authority — as invoked from the staff-notification projection for
//! `commerce_order`): a `commerce_order` item is visible only when the order
//! row exists in the selected Work frame, the `sales.quotes` / `sales.orders`
//! / `supply.purchasing` history gate for its kind passes, and the reader
//! holds current `commerce.read` authority over the order's scope. Missing or
//! out-of-frame orders fail with the exact TypeScript `ORDER_NOT_FOUND`
//! refusals; authority and purchase denials surface with the exact
//! TypeScript codes so composition can drop those rows exactly like the
//! retained per-row 403/404 catch.
//!
//! Nothing here opens a pool, commits, or retries. It runs serializable-safe
//! SELECTs on the caller's connection.
//!
//! Faithful-mirror notes (documented, not silent): the command-side guards
//! (`workContextGuards`, `iamMutationGuards`, `clearWorkflowCommandAssertions`)
//! authorize commands, not reads, and are not part of this read-only port;
//! the JWT-static `requirePermission` half of the application read is
//! subsumed by `iam_role_allows` on the reader's current assignment. The
//! read oracle has no ecommerce-specific capability branch — `capability()`
//! maps only the database-constrained `quote` / `sales` / `purchase` kinds,
//! and command-side ecommerce locks stay with Commerce composition.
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

/// Source types this delegate can prove against Commerce rows.
pub fn is_commerce_inbox_target(source_type: &str) -> bool {
    matches!(source_type, "commerce_order")
}

/// Retained destination address for one order, byte-identical to the
/// TypeScript `` `/commerce/orders/${encodeURIComponent(id)}` ``.
pub fn commerce_order_href(source_id: &str) -> String {
    format!("/commerce/orders/{}", encode_uri_component(source_id))
}

/// Retained kind-to-capability table from `purchase-boundary.ts`. `None` is
/// unreachable while the database constrains `kind` to the three retained
/// values; callers fail closed on it instead of guessing a capability.
pub fn commerce_order_capability(kind: &str) -> Option<&'static str> {
    match kind {
        "quote" => Some("sales.quotes"),
        "sales" => Some("sales.orders"),
        "purchase" => Some("supply.purchasing"),
        _ => None,
    }
}

fn order_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ORDER_NOT_FOUND",
        "Order not found.",
    )
}

fn order_not_found_in_workspace() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ORDER_NOT_FOUND",
        "Order not found in this workspace.",
    )
}

fn commerce_access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMMERCE_ACCESS_CHANGED",
        "Choose a current authorized Commerce work role.",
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

/// Native Commerce visibility delegate, composed via
/// `PgInboxTargets::with_delegate`. Commerce-only: every other source type
/// defers to the existing fail-closed behavior instead of inventing a link.
///
/// `branch_id`/`department_id` carry the selected Work frame used by the
/// retained order scope; without them the scope check is skipped exactly like
/// the TypeScript `actor.branchId && ...` arms.
pub struct CommerceInboxTargets {
    branch_id: Option<String>,
    department_id: Option<String>,
    assignment_id: Option<String>,
    role: Option<String>,
    enforcement: Option<PackageEnforcementMode>,
}

impl CommerceInboxTargets {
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
        self.role = role.filter(|value| !value.is_empty()).map(str::to_owned);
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

impl Default for CommerceInboxTargets {
    fn default() -> Self {
        Self::new(None, None)
    }
}

fn configuration_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PACKAGE_ENFORCEMENT_CONFIGURATION",
        "Package enforcement is unavailable.",
    )
}

fn mode_value(value: Result<String, std::env::VarError>) -> Result<String, BusinessError> {
    match value {
        Ok(mode) => Ok(mode),
        Err(std::env::VarError::NotPresent) => Ok("disabled".to_owned()),
        Err(std::env::VarError::NotUnicode(_)) => Err(configuration_error()),
    }
}

fn enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = mode_value(std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT"))?;
    let environment = std::env::var("ERPX_ENVIRONMENT").ok();
    enforcement_mode_for(&mode, environment.as_deref())
}

fn enforcement_mode_for(
    mode: &str,
    environment: Option<&str>,
) -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match mode {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => return Err(configuration_error()),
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

/// Retained `source()` row for `type: "order"`: identity, scope and kind.
/// `branch_id` is nullable since migration 1033 dropped its NOT NULL, so it
/// reads as `Option` exactly like the retained `string | null` source row.
struct OrderRecord {
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    kind: String,
}

async fn order_record(
    c: &mut PgConnection,
    source_id: &str,
) -> Result<Option<OrderRecord>, BusinessError> {
    sqlx::query("SELECT company_id,branch_id,department_id,kind FROM commerce_orders WHERE id=$1")
    .bind(source_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?
    .map(|row| {
        let company_id: String = row.try_get("company_id").map_err(|_| storage())?;
        let branch_id: Option<String> = row.try_get("branch_id").map_err(|_| storage())?;
        let department_id: Option<String> =
            row.try_get("department_id").map_err(|_| storage())?;
        let kind: String = row.try_get("kind").map_err(|_| storage())?;
        Ok(OrderRecord {
            company_id,
            branch_id,
            department_id,
            kind,
        })
    })
    .transpose()
}

/// Retained `scoped()` frame check, evaluated in Rust exactly like the
/// TypeScript guard: the record must sit in the reader's Company and selected
/// Work frame.
fn scoped(
    record: &OrderRecord,
    company_id: &str,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> Result<(), BusinessError> {
    if record.company_id != company_id
        || branch_id.is_some_and(|frame| record.branch_id.as_deref() != Some(frame))
        || department_id.is_some_and(|frame| record.department_id.as_deref() != Some(frame))
    {
        return Err(order_not_found_in_workspace());
    }
    Ok(())
}

/// Retained `requireCurrent` for `commerce.read`: the reader's current
/// assignment must allow the permission over the order's own scope. This is
/// the database-current half of the oracle; the static JWT `requirePermission`
/// check is subsumed by `iam_role_allows` on that assignment.
const AUTHORITY_SQL: &str = "SELECT g.id FROM assignments g \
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
    record: &OrderRecord,
) -> Result<(), BusinessError> {
    if role_missing(assignment_id, signed_role) {
        return Err(commerce_access_changed());
    }
    let authorized: Option<String> = sqlx::query_scalar(AUTHORITY_SQL)
    .bind(company_id)
    .bind(user_id)
    .bind(assignment_id)
    .bind(now)
    .bind(record.branch_id.as_deref())
    .bind(record.department_id.as_deref())
    .bind(signed_role)
    .fetch_optional(&mut *c)
    .await
    .map_err(|_| storage())?;
    if authorized.is_none() {
        return Err(commerce_access_changed());
    }
    Ok(())
}

/// Retained `checkPurchasedCapability` history gate for the order kind through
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

fn deferral(source_type: &str, source_id: &str) -> Option<BusinessError> {
    if is_commerce_inbox_target(source_type) {
        return None;
    }
    if retained_inbox_destination(source_type, source_id).is_some() {
        Some(owner_unavailable())
    } else {
        Some(unsupported())
    }
}

impl InboxTargetPort for CommerceInboxTargets {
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
                "commerce_order" => {
                    let Some(record) = order_record(connection, source_id).await? else {
                        return Err(order_not_found());
                    };
                    scoped(
                        &record,
                        company.as_str(),
                        self.branch_id.as_deref(),
                        self.department_id.as_deref(),
                    )?;
                    let Some(capability) = commerce_order_capability(&record.kind) else {
                        return Err(order_not_found());
                    };
                    purchase_history(connection, &company, capability, mode, now).await?;
                    current_authority(
                        connection,
                        company.as_str(),
                        user_id,
                        self.assignment_id.as_deref(),
                        self.role.as_deref(),
                        now,
                        &record,
                    )
                    .await?;
                    // The retained projection sets no version on Commerce sources.
                    let href = commerce_order_href(source_id);
                    Ok(Some(InboxTarget {
                        href: Some(href.clone()),
                        source: Some(json!({
                            "kind": "commerce_order",
                            "id": source_id,
                            "href": href,
                            "label": source_record_label("commerce_order"),
                        })),
                    }))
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
    fn routing_covers_only_the_commerce_slice() {
        assert!(is_commerce_inbox_target("commerce_order"));
        for other in [
            "notice",
            "collaboration_action",
            "calendar_appointment",
            "crm_lead",
            "crm_activity",
            "support_ticket",
            "commerce",
            "future_source",
            "",
        ] {
            assert!(!is_commerce_inbox_target(other), "{other}");
        }
    }

    #[test]
    fn href_encodes_exactly_like_the_typescript_projection() {
        assert_eq!(commerce_order_href("ord-1"), "/commerce/orders/ord-1");
        assert_eq!(commerce_order_href("seg/one two"), "/commerce/orders/seg%2Fone%20two");
        assert_eq!(commerce_order_href("😀"), "/commerce/orders/%F0%9F%98%80");
    }

    #[test]
    fn kind_capability_table_matches_the_typescript_oracle() {
        assert_eq!(commerce_order_capability("quote"), Some("sales.quotes"));
        assert_eq!(commerce_order_capability("sales"), Some("sales.orders"));
        assert_eq!(
            commerce_order_capability("purchase"),
            Some("supply.purchasing")
        );
        // Unreachable while the database constrains kind; the delegate fails
        // closed on it instead of guessing a capability.
        assert_eq!(commerce_order_capability("ecommerce"), None);
        assert_eq!(commerce_order_capability(""), None);
    }

    #[test]
    fn commerce_kinds_keep_their_retained_labels() {
        assert_eq!(source_record_label("commerce_order"), "Commerce order");
    }

    #[test]
    fn null_branch_orders_follow_the_retained_scoped_guard() {
        // `branch_id` is nullable (migration 1033): the retained guard
        // `actor.branchId && row.branch_id !== actor.branchId` passes with no
        // selected branch and denies in-workspace with one selected.
        let record = OrderRecord {
            company_id: "co".to_owned(),
            branch_id: None,
            department_id: None,
            kind: "sales".to_owned(),
        };
        assert!(scoped(&record, "co", None, None).is_ok());
        assert!(scoped(&record, "co", None, Some("dept")).is_err());
        let denied = scoped(&record, "co", Some("br"), None).unwrap_err();
        assert_eq!(denied.code, "ORDER_NOT_FOUND");
        assert_eq!(denied.message, "Order not found in this workspace.");
        let framed = OrderRecord {
            branch_id: Some("br".to_owned()),
            ..OrderRecord {
                company_id: "co".to_owned(),
                branch_id: None,
                department_id: Some("dept".to_owned()),
                kind: "sales".to_owned(),
            }
        };
        assert!(scoped(&framed, "co", Some("br"), Some("dept")).is_ok());
        assert!(scoped(&framed, "co", Some("br"), None).is_ok());
    }

    #[test]
    fn oracle_denials_keep_their_exact_codes_kinds_and_messages() {
        let missing = order_not_found();
        assert_eq!(missing.kind, FailureKind::NotFound);
        assert_eq!(missing.code, "ORDER_NOT_FOUND");
        assert_eq!(missing.message, "Order not found.");
        let scoped = order_not_found_in_workspace();
        assert_eq!(scoped.kind, FailureKind::NotFound);
        assert_eq!(scoped.code, "ORDER_NOT_FOUND");
        assert_eq!(scoped.message, "Order not found in this workspace.");
        let changed = commerce_access_changed();
        assert_eq!(changed.kind, FailureKind::Forbidden);
        assert_eq!(changed.code, "COMMERCE_ACCESS_CHANGED");
        assert_eq!(
            changed.message,
            "Choose a current authorized Commerce work role."
        );
    }

    #[test]
    fn role_builder_binds_the_signed_role_and_clears_on_empty() {
        assert_eq!(CommerceInboxTargets::default().role, None);
        let bound = CommerceInboxTargets::new(None, None).role(Some("commerce_reader"));
        assert_eq!(bound.role.as_deref(), Some("commerce_reader"));
        let cleared = CommerceInboxTargets::new(None, None)
            .role(Some("commerce_reader"))
            .role(Some(""));
        assert_eq!(cleared.role, None);
        assert_eq!(CommerceInboxTargets::new(None, None).role(None).role, None);
    }

    #[test]
    fn authority_sql_pins_company_assignment_and_signed_role() {
        assert!(AUTHORITY_SQL.contains("WHERE g.company_id=$1 AND g.user_id=$2"));
        assert!(AUTHORITY_SQL.contains("($3::text IS NULL OR g.id=$3)"));
        assert!(AUTHORITY_SQL.contains("g.revoked_at IS NULL"));
        assert!(AUTHORITY_SQL.contains("($7::text IS NULL OR g.role=$7)"));
        assert!(AUTHORITY_SQL
            .contains("iam_role_allows(g.role,g.company_id,'commerce.read')"));
        for placeholder in ["$1", "$2", "$3", "$4", "$5", "$6", "$7"] {
            assert!(
                AUTHORITY_SQL.contains(placeholder),
                "authority SQL must bind {placeholder}"
            );
        }
    }

    #[test]
    fn pinned_assignment_without_signed_role_fails_closed() {
        assert!(role_missing(Some("grant-1"), None));
        assert!(!role_missing(Some("grant-1"), Some("commerce_reader")));
        assert!(!role_missing(None, None));
        assert!(!role_missing(None, Some("commerce_reader")));
    }

    #[test]
    fn deferral_decides_non_commerce_sources_before_any_gate() {
        assert!(deferral("commerce_order", "ord-1").is_none());
        let owned = deferral("support_ticket", "t-1").expect("retained owner source must defer");
        assert_eq!(owned.code, "INBOX_TARGET_PORT_UNAVAILABLE");
        let unknown = deferral("future_source", "x").expect("unknown source must defer");
        assert_eq!(unknown.code, "INBOX_TARGET_SOURCE_UNSUPPORTED");
    }

    #[test]
    fn enforcement_mode_table_matches_the_retained_oracle() {
        for environment in [None, Some("local"), Some("production")] {
            assert_eq!(
                enforcement_mode_for("disabled", environment).unwrap(),
                PackageEnforcementMode::Disabled
            );
        }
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
    fn non_unicode_enforcement_value_fails_closed() {
        assert_eq!(
            mode_value(Err(std::env::VarError::NotPresent)).unwrap(),
            "disabled"
        );
        assert_eq!(
            mode_value(Ok("enforced".to_owned())).unwrap(),
            "enforced"
        );
        let error = mode_value(Err(std::env::VarError::NotUnicode(
            std::ffi::OsString::from("invalid"),
        )))
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PACKAGE_ENFORCEMENT_CONFIGURATION");
        assert_eq!(error.message, "Package enforcement is unavailable.");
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
