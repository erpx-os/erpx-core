//! Pure domain facts for the native CRM workspace/detail reads: the exact
//! successors of the retained TypeScript `crmWorkspace` / `crmDetail`
//! (`adapters/leads.ts:81-82`, application `application/leads.ts:20-25`).
//!
//! The actor, scope, purchase-fact and row-field rules here mirror those two
//! functions and their `requireCRMPurchasedRead` / `crmReferenceHistory`
//! guards (`adapters/purchases.ts:139-156`): `commerce.read` is required,
//! enforced reads require a current assignment and `sales.crm` history, and
//! reference reads (`sales.marketing`, `pms.reservations`) additionally need
//! their mapped permission (and the Marketing module). Composition supplies
//! the actor, the current purchase accesses and the serializable unit; this
//! module mints none of them.
use crate::domain::pipeline::{CrmForecastTotal, CrmPurchaseControls};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::Value;
use std::collections::BTreeMap;

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn module_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_MODULE_FORBIDDEN",
        "Your current role cannot access the CRM pipeline.",
    )
}

pub fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

pub fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CRM_ACCESS_CHANGED",
        "The original sales assignment is no longer current.",
    )
}

pub fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Sales CRM or retained history is required.",
    )
}

pub fn source_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_SOURCE_NOT_FOUND",
        "The original CRM source is unavailable in this workspace.",
    )
}

pub fn lead_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CRM_LEAD_NOT_FOUND",
        "Lead not found in this scope.",
    )
}

pub fn entitlement_unproven() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_WORKSPACE_ENTITLEMENT_UNPROVEN",
        "The CRM workspace entitlement is unavailable.",
    )
}

pub fn source_invalid(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_WORKSPACE_SOURCE_INVALID",
        message,
    )
}

/// Current selected work context of the workspace/detail reader.
#[derive(Clone, Debug)]
pub struct CrmWorkspaceDetailActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub expires_at: i64,
}

impl CrmWorkspaceDetailActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }

    pub fn can_sales(&self) -> bool {
        self.has("commerce.sales")
    }

    pub fn can_approve(&self) -> bool {
        self.has("commerce.approve")
    }

    pub fn can_pms(&self) -> bool {
        self.has("pms.read")
    }

    pub fn scope(&self) -> CrmWorkspaceScope {
        CrmWorkspaceScope {
            company_id: self.company_id.as_str().to_owned(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
        }
    }

    /// The retained TypeScript `authorize("commerce.read")` gate, plus the
    /// native module/expiry guards every other owner read enforces.
    pub fn require_read(&self, now: TimestampMillis) -> Result<(), BusinessError> {
        if !self.has("commerce.read") {
            return Err(permission_required());
        }
        if !self.has_module("crm") {
            return Err(module_forbidden());
        }
        if now.get() >= self.expires_at {
            return Err(context_changed());
        }
        Ok(())
    }
}

/// Company/branch/department scope for one current-authority check. For a
/// detail read this is the purchase-source row's scope, as in the retained
/// `requireCRMCurrentAuthority(..., record)`; for the workspace it is the
/// actor's selected scope.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CrmWorkspaceScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl CrmWorkspaceScope {
    pub fn from_source(row: &Value) -> Self {
        Self {
            company_id: text_field(row, "company_id").unwrap_or_default(),
            branch_id: text_field(row, "branch_id"),
            department_id: text_field(row, "department_id"),
        }
    }
}

/// Cross-owner reference whose history gates an option list, exactly the
/// `crmReferenceHistory` capabilities of the retained reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrmReferenceCapability {
    Marketing,
    Hotel,
}

impl CrmReferenceCapability {
    pub fn permission(&self) -> &'static str {
        match self {
            Self::Marketing => "records.read",
            Self::Hotel => "pms.read",
        }
    }
}

/// Current purchase accesses for the workspace/detail reads. `enforced` is
/// the explicit composition fact for "enforcement is not disabled"
/// (the retained `commercePackageEnforcementMode() !== 'disabled'`): when
/// false the reads are unfiltered and carry no purchase fields at all. When
/// true every access must be present; a missing one fails closed with
/// [`entitlement_unproven`] instead of inventing a revision.
#[derive(Clone, Debug)]
pub struct CrmWorkspacePurchases {
    pub enforced: bool,
    pub crm: Option<CrmPurchaseControls>,
    pub marketing: Option<CrmPurchaseControls>,
    pub hotel: Option<CrmPurchaseControls>,
}

impl CrmWorkspacePurchases {
    pub fn crm(&self) -> Result<&CrmPurchaseControls, BusinessError> {
        self.crm.as_ref().ok_or_else(entitlement_unproven)
    }

    pub fn reference(
        &self,
        capability: CrmReferenceCapability,
    ) -> Result<&CrmPurchaseControls, BusinessError> {
        match capability {
            CrmReferenceCapability::Marketing => {
                self.marketing.as_ref().ok_or_else(entitlement_unproven)
            }
            CrmReferenceCapability::Hotel => self.hotel.as_ref().ok_or_else(entitlement_unproven),
        }
    }

    pub fn billing_disabled() -> Self {
        Self {
            enforced: false,
            crm: None,
            marketing: None,
            hotel: None,
        }
    }
}

/// Exact successor of the retained TypeScript `crmForecast`
/// (`domain/crm-forecast.ts`): per-opportunity half-up weighting summed
/// exactly and never across currencies. Lost opportunities are skipped,
/// `won` contributes only to `wonMinor`, and discovery/proposal/negotiation
/// weight at 25/50/75 percent. Negative estimates and unknown stages are
/// source errors; totals serialize as decimal strings.
pub fn crm_forecast(rows: &[Value]) -> Result<BTreeMap<String, CrmForecastTotal>, BusinessError> {
    let mut totals: BTreeMap<String, (i128, i128, i128)> = BTreeMap::new();
    for row in rows {
        if text_field(row, "opportunity_id").is_none_or(|value| value.is_empty()) {
            continue;
        }
        let stage = text_field(row, "stage");
        if stage.as_deref() == Some("lost") {
            continue;
        }
        let value = integer_field(row, "expected_minor")
            .ok_or_else(|| source_invalid("CRM estimates must be nonnegative."))?;
        if value < 0 {
            return Err(source_invalid("CRM estimates must be nonnegative."));
        }
        let currency = text_field(row, "currency")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| source_invalid("CRM forecast currency is missing."))?;
        let total = totals.entry(currency).or_insert((0, 0, 0));
        match stage.as_deref() {
            Some("won") => total.2 += value,
            Some("discovery") | Some("proposal") | Some("negotiation") => {
                let weight: i128 = match stage.as_deref() {
                    Some("discovery") => 25,
                    Some("proposal") => 50,
                    _ => 75,
                };
                total.0 += value;
                total.1 += (value * weight + 50) / 100;
            }
            _ => return Err(source_invalid("Unknown CRM forecast stage.")),
        }
    }
    Ok(totals
        .into_iter()
        .map(|(currency, (unweighted, weighted, won))| {
            (
                currency,
                CrmForecastTotal {
                    unweighted_minor: unweighted.to_string(),
                    weighted_minor: weighted.to_string(),
                    won_minor: won.to_string(),
                },
            )
        })
        .collect())
}

/// A non-null text cell, as the retained reads see string columns.
pub fn text_field(row: &Value, name: &str) -> Option<String> {
    match row.get(name) {
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(Value::String(_)) => None,
        _ => None,
    }
}

/// An integer cell from a JSON number or a decimal string (the retained
/// `BigInt(String(row.expected_minor))` accepted both driver shapes).
pub fn integer_field(row: &Value, name: &str) -> Option<i128> {
    match row.get(name) {
        Some(Value::Number(value)) => value
            .as_i64()
            .map(i128::from)
            .or_else(|| value.as_u64().map(i128::from)),
        Some(Value::String(value)) => value.trim().parse::<i128>().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> CrmWorkspaceDetailActor {
        CrmWorkspaceDetailActor {
            user_id: "user-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            role: "sales".to_owned(),
            company_id: CompanyId::new("company").expect("company"),
            branch_id: Some("branch-1".to_owned()),
            department_id: None,
            permissions: vec!["commerce.read".to_owned(), "commerce.sales".to_owned()],
            modules: vec!["crm".to_owned()],
            expires_at: 200,
        }
    }

    #[test]
    fn require_read_enforces_permission_module_and_expiry() {
        let now = TimestampMillis::new(100);
        assert!(actor().require_read(now).is_ok());

        let mut denied = actor();
        denied.permissions.retain(|value| value != "commerce.read");
        assert_eq!(
            denied.require_read(now).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );

        let mut module = actor();
        module.modules = vec!["marketing".to_owned()];
        assert_eq!(
            module.require_read(now).unwrap_err().code,
            "CRM_MODULE_FORBIDDEN"
        );

        assert_eq!(
            actor()
                .require_read(TimestampMillis::new(200))
                .unwrap_err()
                .code,
            "WORK_CONTEXT_CHANGED"
        );
    }

    #[test]
    fn forecast_weights_half_up_skips_lost_and_never_mixes_currencies() {
        let rows = vec![
            serde_json::json!({"opportunity_id":"o1","stage":"discovery","currency":"THB","expected_minor":1000}),
            serde_json::json!({"opportunity_id":"o2","stage":"proposal","currency":"THB","expected_minor":333}),
            serde_json::json!({"opportunity_id":"o3","stage":"negotiation","currency":"USD","expected_minor":"200"}),
            serde_json::json!({"opportunity_id":"o4","stage":"won","currency":"THB","expected_minor":500}),
            serde_json::json!({"opportunity_id":"o5","stage":"lost","currency":"THB","expected_minor":999}),
            serde_json::json!({"opportunity_id":null,"stage":"discovery","currency":"THB","expected_minor":999}),
        ];
        let totals = crm_forecast(&rows).expect("forecast");
        assert_eq!(totals["THB"].unweighted_minor, "1333");
        // discovery: (1000*25+50)/100 = 250; proposal: (333*50+50)/100 = 167.
        assert_eq!(totals["THB"].weighted_minor, "417");
        assert_eq!(totals["THB"].won_minor, "500");
        assert_eq!(totals["USD"].weighted_minor, "150");
        assert_eq!(totals["USD"].won_minor, "0");
    }

    #[test]
    fn forecast_rejects_negative_unknown_stage_and_missing_amount() {
        let negative = vec![
            serde_json::json!({"opportunity_id":"o1","stage":"won","currency":"THB","expected_minor":-1}),
        ];
        assert_eq!(
            crm_forecast(&negative).unwrap_err().message,
            "CRM estimates must be nonnegative."
        );
        let unknown = vec![
            serde_json::json!({"opportunity_id":"o1","stage":"closed","currency":"THB","expected_minor":1}),
        ];
        assert_eq!(
            crm_forecast(&unknown).unwrap_err().message,
            "Unknown CRM forecast stage."
        );
        let missing =
            vec![serde_json::json!({"opportunity_id":"o1","stage":"won","currency":"THB"})];
        assert!(crm_forecast(&missing).is_err());
        assert!(crm_forecast(&[]).expect("empty").is_empty());
    }

    #[test]
    fn enforced_purchases_fail_closed_when_an_access_is_missing() {
        let purchases = CrmWorkspacePurchases {
            enforced: true,
            crm: None,
            marketing: None,
            hotel: None,
        };
        assert_eq!(
            purchases.crm().unwrap_err().code,
            "CRM_WORKSPACE_ENTITLEMENT_UNPROVEN"
        );
        assert!(!CrmWorkspacePurchases::billing_disabled().enforced);
    }
}
