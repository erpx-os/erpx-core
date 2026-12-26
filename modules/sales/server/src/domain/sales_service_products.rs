//! Native Sales service-product list facts.
//!
//! Read-only projection of the retained `salesServiceProducts` owner read:
//! service products (`item_type='service'`, `tracking_mode='none'`) for the
//! current Company. Create remains the retained Commerce writer until its
//! purchase-boundary slice exists; composition retains the normal
//! Account/Holding session, purchase admission and the Finance posting
//! source that build `contextKey`, `currency` and `canCreate`.
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use serde::Serialize;

pub(crate) fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SALES_SERVICE_PRODUCTS_SOURCE_INVALID",
        "The current Sales service-product source is invalid.",
    )
}

pub(crate) fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "SALES_SERVICE_PRODUCTS_REQUEST_INVALID",
        "Use one bounded Sales service-product list request.",
    )
}

#[derive(Clone, Debug)]
pub struct SalesServiceProductReadActor {
    pub user_id: String,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl SalesServiceProductReadActor {
    fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }

    /// Mirrors the retained read authority: `commerce.read` plus
    /// `commerce.sales` and the Sales module, on an unexpired work context.
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("commerce.read") || !self.has("commerce.sales") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "SALES_PERMISSION_REQUIRED",
                "Your selected role does not grant Sales read access.",
            ));
        }
        if !self.has_module("sales") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "SALES_MODULE_FORBIDDEN",
                "Your current role cannot access Sales.",
            ));
        }
        if now.get() >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }
}

/// One persisted service product, in the exact retained view field names.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SalesServiceProductRow {
    pub id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    #[serde(rename = "priceMinor")]
    pub price_minor: i64,
    #[serde(rename = "taxBps")]
    pub tax_bps: i64,
    pub status: String,
    pub version: i64,
}

fn valid_text(value: &str, limit: usize) -> bool {
    !value.is_empty() && value.chars().count() <= limit && !value.chars().any(char::is_control)
}

/// Bounds persisted source text against the retained row contract.
pub fn validate_row(row: &SalesServiceProductRow) -> Result<(), BusinessError> {
    if !valid_text(&row.id, 200)
        || !valid_text(&row.sku, 200)
        || !valid_text(&row.name, 1_024)
        || !valid_text(&row.unit, 200)
        || row.price_minor < 0
        || !(0..=10_000).contains(&row.tax_bps)
        || !matches!(row.status.as_str(), "active" | "archived")
        || row.version < 1
    {
        return Err(source_invalid());
    }
    Ok(())
}

pub fn validate_rows(rows: &[SalesServiceProductRow]) -> Result<(), BusinessError> {
    if rows.len() > 10_000 {
        return Err(source_invalid());
    }
    rows.iter().try_for_each(validate_row)
}
