//! Native-owned Ecommerce read-tail r33 statement contract.
//!
//! The purchase-boundary scope fragments that remained as TypeScript
//! composition now live in this owner JSON contract, bound into Rust with
//! `include_str!` and imported by the TypeScript plan adapter. A kind is a
//! closed owner discriminator; no caller-supplied SQL or relation name is
//! accepted. Cross-owner fragments that stay runtime-owned by their owners
//! (the PMS scheduled-feature predicate, the identity-access assignment
//! read, and the commerce/finance settlement projections) enter only as
//! named fills substituted into the frozen templates; every other byte is
//! the exact retired statement. The TypeScript bridge executes the planned
//! statement on the caller's open unit so binds, lock order and transaction
//! scope stay unchanged.
use serde::Deserialize;
use std::sync::OnceLock;

/// Native-owned r33 statement contract.
pub const ECOMMERCE_READ_TAIL_R33_SOURCES_JSON: &str =
    include_str!("ecommerce-read-tail-r33-sources.json");

#[derive(Clone, Debug, Deserialize)]
pub struct EcommerceReadTailR33Sources {
    #[serde(rename = "ecommerceFileAllowedRead")]
    pub ecommerce_file_allowed_read: String,
    #[serde(rename = "ecommerceFileReviewerRead")]
    pub ecommerce_file_reviewer_read: String,
    #[serde(rename = "ecommercePurchaseReleaseRead")]
    pub ecommerce_purchase_release_read: String,
    #[serde(rename = "ecommercePurchaseModuleAssignmentRead")]
    pub ecommerce_purchase_module_assignment_read: String,
    #[serde(rename = "ecommercePurchaseReceiptRead")]
    pub ecommerce_purchase_receipt_read: String,
    #[serde(rename = "ecommercePackageObligationsRead")]
    pub ecommerce_package_obligations_read: String,
    #[serde(rename = "ecommerceFileAuthorityGuard")]
    pub ecommerce_file_authority_guard: String,
    #[serde(rename = "ecommerceFileReviewGuard")]
    pub ecommerce_file_review_guard: String,
    #[serde(rename = "ecommerceFileModuleGuard")]
    pub ecommerce_file_module_guard: String,
}

static SOURCES: OnceLock<EcommerceReadTailR33Sources> = OnceLock::new();

pub fn ecommerce_read_tail_r33_sources() -> &'static EcommerceReadTailR33Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(ECOMMERCE_READ_TAIL_R33_SOURCES_JSON)
            .expect("ecommerce read-tail r33 SQL contract must be valid JSON")
    })
}

/// Runtime-owned fragment slots substituted by the TypeScript bridge.
pub const TOKEN_FEATURE_PREDICATE: &str = "{featurePredicate}";
pub const TOKEN_ASSIGNMENT_RECORDS_REVIEW: &str = "{assignmentRecordsReview}";
pub const TOKEN_ASSIGNMENT_COMMERCE_APPROVE: &str = "{assignmentCommerceApprove}";
pub const TOKEN_ASSIGNMENT_COMMERCE_SALES: &str = "{assignmentCommerceSales}";
pub const TOKEN_COMMERCE_PRODUCTS: &str = "{commerceProducts}";
pub const TOKEN_FINANCE_PARTIES: &str = "{financeParties}";
pub const TOKEN_COMMERCE_WAREHOUSES: &str = "{commerceWarehouses}";
pub const TOKEN_COMMERCE_ORDERS: &str = "{commerceOrders}";
pub const TOKEN_COMMERCE_DELIVERIES: &str = "{commerceDeliveries}";
pub const TOKEN_COMMERCE_RETURNS: &str = "{commerceReturns}";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanCategory {
    Read,
    Guard,
}

/// A planned owner statement. `sql` is the frozen template; `bind_count` is
/// the positional argument count after owner-fragment fills; `tokens` are
/// the runtime-owned fills the bridge must substitute.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePlanStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub category: PlanCategory,
    pub tokens: &'static [&'static str],
}

pub const RD_FILE_ALLOWED: &str = "ecommerce_rd_file_allowed";
pub const RD_FILE_REVIEWER: &str = "ecommerce_rd_file_reviewer";
pub const RD_PURCHASE_RELEASE: &str = "ecommerce_rd_purchase_release";
pub const RD_PURCHASE_MODULE_ASSIGNMENT: &str = "ecommerce_rd_purchase_module_assignment";
pub const RD_PURCHASE_RECEIPT: &str = "ecommerce_rd_purchase_receipt";
pub const RD_PACKAGE_OBLIGATIONS: &str = "ecommerce_rd_package_obligations";
pub const GD_FILE_AUTHORITY: &str = "ecommerce_guard_file_authority";
pub const GD_FILE_REVIEW: &str = "ecommerce_guard_file_review";
pub const GD_FILE_MODULE: &str = "ecommerce_guard_file_module";

/// Resolve one allow-listed plan. Unknown or caller-shaped kinds stay
/// unsupported; the contract carries no dynamic SQL beyond named fills.
pub fn plan(kind: &str) -> Option<NativePlanStatement> {
    let sources = ecommerce_read_tail_r33_sources();
    Some(match kind {
        RD_FILE_ALLOWED => NativePlanStatement {
            kind: RD_FILE_ALLOWED,
            sql: &sources.ecommerce_file_allowed_read,
            bind_count: 3,
            category: PlanCategory::Read,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        RD_FILE_REVIEWER => NativePlanStatement {
            kind: RD_FILE_REVIEWER,
            sql: &sources.ecommerce_file_reviewer_read,
            bind_count: 9,
            category: PlanCategory::Read,
            tokens: &[
                TOKEN_ASSIGNMENT_RECORDS_REVIEW,
                TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
            ],
        },
        RD_PURCHASE_RELEASE => NativePlanStatement {
            kind: RD_PURCHASE_RELEASE,
            sql: &sources.ecommerce_purchase_release_read,
            bind_count: 1,
            category: PlanCategory::Read,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        RD_PURCHASE_MODULE_ASSIGNMENT => NativePlanStatement {
            kind: RD_PURCHASE_MODULE_ASSIGNMENT,
            sql: &sources.ecommerce_purchase_module_assignment_read,
            bind_count: 2,
            category: PlanCategory::Read,
            tokens: &[],
        },
        RD_PURCHASE_RECEIPT => NativePlanStatement {
            kind: RD_PURCHASE_RECEIPT,
            sql: &sources.ecommerce_purchase_receipt_read,
            bind_count: 5,
            category: PlanCategory::Read,
            tokens: &[],
        },
        RD_PACKAGE_OBLIGATIONS => NativePlanStatement {
            kind: RD_PACKAGE_OBLIGATIONS,
            sql: &sources.ecommerce_package_obligations_read,
            bind_count: 1,
            category: PlanCategory::Read,
            tokens: &[
                TOKEN_COMMERCE_PRODUCTS,
                TOKEN_FINANCE_PARTIES,
                TOKEN_COMMERCE_WAREHOUSES,
                TOKEN_COMMERCE_ORDERS,
                TOKEN_COMMERCE_DELIVERIES,
                TOKEN_COMMERCE_RETURNS,
            ],
        },
        GD_FILE_AUTHORITY => NativePlanStatement {
            kind: GD_FILE_AUTHORITY,
            sql: &sources.ecommerce_file_authority_guard,
            bind_count: 6,
            category: PlanCategory::Guard,
            tokens: &[TOKEN_ASSIGNMENT_COMMERCE_SALES],
        },
        GD_FILE_REVIEW => NativePlanStatement {
            kind: GD_FILE_REVIEW,
            sql: &sources.ecommerce_file_review_guard,
            bind_count: 9,
            category: PlanCategory::Guard,
            tokens: &[
                TOKEN_ASSIGNMENT_RECORDS_REVIEW,
                TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
            ],
        },
        GD_FILE_MODULE => NativePlanStatement {
            kind: GD_FILE_MODULE,
            sql: &sources.ecommerce_file_module_guard,
            bind_count: 3,
            category: PlanCategory::Guard,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        _ => return None,
    })
}

pub fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        RD_FILE_ALLOWED
            | RD_FILE_REVIEWER
            | RD_PURCHASE_RELEASE
            | RD_PURCHASE_MODULE_ASSIGNMENT
            | RD_PURCHASE_RECEIPT
            | RD_PACKAGE_OBLIGATIONS
    )
}

pub fn is_guard(kind: &str) -> bool {
    matches!(kind, GD_FILE_AUTHORITY | GD_FILE_REVIEW | GD_FILE_MODULE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(kind: &str) -> NativePlanStatement {
        plan(kind).unwrap_or_else(|| panic!("closed kind {kind}"))
    }

    fn fixed(kind: &str) -> &'static str {
        planned(kind).sql
    }

    #[test]
    fn retired_templates_are_byte_identical_and_bound_once() {
        assert_eq!(
            fixed(RD_FILE_ALLOWED),
            "SELECT EXISTS(SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)) AND {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_file"
        );
        assert_eq!(
            fixed(RD_FILE_REVIEWER),
            "SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review"
        );
        assert_eq!(
            fixed(RD_PURCHASE_RELEASE),
            "SELECT {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_release"
        );
        assert_eq!(
            fixed(RD_PURCHASE_MODULE_ASSIGNMENT),
            "SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)"
        );
        assert_eq!(
            fixed(RD_PURCHASE_RECEIPT),
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            fixed(GD_FILE_AUTHORITY),
            "(SELECT {assignmentCommerceSales} FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)"
        );
        assert_eq!(
            fixed(GD_FILE_REVIEW),
            "(SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review)"
        );
        assert_eq!(
            fixed(GD_FILE_MODULE),
            "EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)) AND (SELECT {featurePredicate} FROM (SELECT ?::text company_id) ecommerce_file_release)"
        );
        let obligations = fixed(RD_PACKAGE_OBLIGATIONS);
        assert_eq!(obligations.len(), 7414);
        assert!(obligations.starts_with(
            "WITH scope AS(SELECT ?::text company_id),carts AS MATERIALIZED(SELECT cart.* FROM ecommerce_carts cart,scope WHERE cart.company_id=scope.company_id)"
        ));
        assert!(obligations.ends_with(
            "id=link.commerce_return_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id ORDER BY kind,id"
        ));
        for (kind, template_binds) in [
            (RD_FILE_ALLOWED, 3),
            (RD_FILE_REVIEWER, 3),
            (RD_PURCHASE_RELEASE, 1),
            (RD_PURCHASE_MODULE_ASSIGNMENT, 2),
            (RD_PURCHASE_RECEIPT, 5),
            (RD_PACKAGE_OBLIGATIONS, 1),
            (GD_FILE_AUTHORITY, 3),
            (GD_FILE_REVIEW, 3),
            (GD_FILE_MODULE, 3),
        ] {
            let statement = planned(kind);
            assert_eq!(statement.sql.matches('?').count(), template_binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
        }
    }

    #[test]
    fn fill_tokens_and_filled_bind_counts_match_the_retained_callers() {
        for (kind, binds, category) in [
            (RD_FILE_ALLOWED, 3, PlanCategory::Read),
            (RD_FILE_REVIEWER, 9, PlanCategory::Read),
            (RD_PURCHASE_RELEASE, 1, PlanCategory::Read),
            (RD_PURCHASE_MODULE_ASSIGNMENT, 2, PlanCategory::Read),
            (RD_PURCHASE_RECEIPT, 5, PlanCategory::Read),
            (RD_PACKAGE_OBLIGATIONS, 1, PlanCategory::Read),
            (GD_FILE_AUTHORITY, 6, PlanCategory::Guard),
            (GD_FILE_REVIEW, 9, PlanCategory::Guard),
            (GD_FILE_MODULE, 3, PlanCategory::Guard),
        ] {
            let statement = planned(kind);
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.category, category, "{kind}");
            for token in statement.tokens {
                assert!(statement.sql.contains(token), "{kind} {token}");
            }
        }
        let obligations = planned(RD_PACKAGE_OBLIGATIONS);
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_PRODUCTS).count(), 1);
        assert_eq!(obligations.sql.matches(TOKEN_FINANCE_PARTIES).count(), 1);
        assert_eq!(
            obligations.sql.matches(TOKEN_COMMERCE_WAREHOUSES).count(),
            1
        );
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_ORDERS).count(), 2);
        assert_eq!(
            obligations.sql.matches(TOKEN_COMMERCE_DELIVERIES).count(),
            3
        );
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_RETURNS).count(), 1);
        for kind in [RD_FILE_ALLOWED, RD_PURCHASE_RELEASE, GD_FILE_MODULE] {
            assert_eq!(
                planned(kind).sql.matches(TOKEN_FEATURE_PREDICATE).count(),
                1,
                "{kind}"
            );
        }
    }

    #[test]
    fn kind_discriminator_is_closed_and_never_accepts_caller_sql() {
        for bad in [
            "",
            "ecommerce_rd_file_alloweds",
            "ecommerce_guard_file_authority FOR UPDATE",
            "SELECT * FROM ecommerce_carts",
            "ecommerceCartRead",
        ] {
            assert!(plan(bad).is_none(), "{bad}");
            assert!(!is_read(bad));
            assert!(!is_guard(bad));
        }
        for kind in [
            RD_FILE_ALLOWED,
            RD_FILE_REVIEWER,
            RD_PURCHASE_RELEASE,
            RD_PURCHASE_MODULE_ASSIGNMENT,
            RD_PURCHASE_RECEIPT,
            RD_PACKAGE_OBLIGATIONS,
            GD_FILE_AUTHORITY,
            GD_FILE_REVIEW,
            GD_FILE_MODULE,
        ] {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_read(kind) != is_guard(kind), "{kind}");
        }
        for key in [
            "ecommerceFileAllowedRead",
            "ecommerceFileReviewerRead",
            "ecommercePurchaseReleaseRead",
            "ecommercePurchaseModuleAssignmentRead",
            "ecommercePurchaseReceiptRead",
            "ecommercePackageObligationsRead",
            "ecommerceFileAuthorityGuard",
            "ecommerceFileReviewGuard",
            "ecommerceFileModuleGuard",
        ] {
            assert_eq!(
                ECOMMERCE_READ_TAIL_R33_SOURCES_JSON
                    .matches(&format!("\"{key}\""))
                    .count(),
                1,
                "{key}"
            );
        }
    }
}
