//! Pure query vocabulary for the native CRM/marketing report ingress.
//!
//! The wire shape mirrors the retired shared Next route: one `kind` discriminator
//! plus the same bounded filter set as the native `sales-crm` report. This module
//! carries no transport, session or SQL; it only normalises and validates the
//! read request before the owner port resolves it.
use super::sales_report::{
    SalesReportQuery, SalesReportScope, request_invalid as sales_report_invalid,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;

/// The retired route's `kind` discriminator. Both branches are owner reads;
/// composition decides which owner query executes for each branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CrmMarketingReportKind {
    Crm,
    Marketing,
}

/// Exact, deny-unknown query accepted by `GET /reports/crm-marketing`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CrmMarketingReportQuery {
    #[serde(default)]
    pub kind: Option<CrmMarketingReportKind>,
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
    #[serde(default)]
    pub branch_id: Option<String>,
    #[serde(default)]
    pub property_id: Option<String>,
    #[serde(default)]
    pub campaign_id: Option<String>,
    #[serde(default)]
    pub owner_id: Option<String>,
}

impl CrmMarketingReportQuery {
    /// `kind` defaults to the CRM report, matching the retired route.
    pub fn kind(&self) -> CrmMarketingReportKind {
        self.kind.unwrap_or(CrmMarketingReportKind::Crm)
    }

    /// Reuse the already-native `sales-crm` validation for every filter: dates
    /// must be ISO `YYYY-MM-DD` and identifiers must be bounded/control-free.
    pub fn validate(&self) -> Result<(), BusinessError> {
        self.sales_report_query().validate()
    }

    /// Drop the discriminator; the owner report port consumes the exact filter
    /// contract shared with the native `sales-crm` route.
    pub fn sales_report_query(&self) -> SalesReportQuery {
        SalesReportQuery {
            from: self.from.clone(),
            to: self.to.clone(),
            branch_id: self.branch_id.clone(),
            property_id: self.property_id.clone(),
            campaign_id: self.campaign_id.clone(),
            owner_id: self.owner_id.clone(),
        }
    }
}

/// Composition-resolved actor, scope and purchased-history facts for one
/// report read. Mirrors the retired TypeScript `WorkContext` plus
/// `crmAnalyticsAccess` facts the owner read plans select on: `present` is
/// false only on the legacy unscoped path (purchase mode `disabled`), and
/// `enforced` is true only in enforced purchase mode, which is exactly the
/// retired empty-vs-scoped bind-frame distinction.
#[derive(Clone, Debug)]
pub struct CrmMarketingReportScope {
    pub sales: SalesReportScope,
    pub present: bool,
    pub enforced: bool,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub pms_read: bool,
    pub records_read: bool,
    pub marketing_module: bool,
}

impl CrmMarketingReportScope {
    fn triple(&self) -> Vec<Option<String>> {
        vec![
            Some(self.assignment_id.clone()),
            Some(self.user_id.clone()),
            Some(self.role.clone()),
        ]
    }

    /// CRM projection-scope binds (`crmLeadProjectionScope` args): empty
    /// outside enforced mode.
    pub fn crm_args(&self) -> Vec<Option<String>> {
        if self.enforced {
            self.triple()
        } else {
            Vec::new()
        }
    }

    /// Marketing source binds (`marketingAnalyticsSource` args): empty
    /// outside enforced mode; the `touch` kind carries the extra
    /// assignment triple ahead of the record-scope and module binds.
    pub fn marketing_args(&self, touch: bool) -> Vec<Option<String>> {
        if !self.enforced {
            return Vec::new();
        }
        let scope = &self.sales;
        let mut args = vec![
            Some(scope.company_id.clone()),
            scope.branch_id.clone(),
            scope.branch_id.clone(),
            scope.department_id.clone(),
            scope.department_id.clone(),
        ];
        if touch {
            args.extend(self.triple());
        }
        args.extend([
            scope.branch_id.clone(),
            scope.department_id.clone(),
            Some(self.assignment_id.clone()),
            Some(self.user_id.clone()),
            Some(self.role.clone()),
            Some(self.assignment_id.clone()),
        ]);
        args
    }

    /// Sales-history binds (`salesHistory`): the assignment triple only for
    /// a present actor with CRM history, and for revenue reads only with
    /// posted Sales revenue history.
    pub fn sales_history_args(&self, revenue: bool) -> Vec<Option<String>> {
        if self.present
            && self.sales.access.crm
            && (!revenue || self.sales.access.sales_revenue)
        {
            self.triple()
        } else {
            Vec::new()
        }
    }

    /// Hotel-history binds (`hotelHistory`): the assignment triple only for
    /// a present actor with hotel history, and on non-private reads only
    /// with posted hotel revenue history.
    pub fn hotel_history_args(&self, private_history: bool) -> Vec<Option<String>> {
        if self.present
            && self.sales.access.hotel
            && (private_history || self.sales.access.hotel_revenue)
        {
            self.triple()
        } else {
            Vec::new()
        }
    }
}

pub fn request_invalid() -> BusinessError {
    sales_report_invalid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_kind_defaults_to_crm() {
        let query = CrmMarketingReportQuery::default();
        assert_eq!(query.kind(), CrmMarketingReportKind::Crm);
    }

    #[test]
    fn filters_are_validated_with_the_native_sales_report_rules() {
        let mut query = CrmMarketingReportQuery::default();
        query.from = Some("2026-11-01".to_owned());
        query.to = Some("2026-11-28".to_owned());
        query.owner_id = Some("owner-1".to_owned());
        assert!(query.validate().is_ok());

        query.from = Some("28/11/2026".to_owned());
        assert_eq!(query.validate().unwrap_err().code, "CRM_SALES_REPORT_REQUEST_INVALID");
    }

    #[test]
    fn discriminator_is_dropped_from_the_owner_report_query() {
        let query = CrmMarketingReportQuery {
            kind: Some(CrmMarketingReportKind::Marketing),
            campaign_id: Some("campaign-1".to_owned()),
            ..CrmMarketingReportQuery::default()
        };
        let owner = query.sales_report_query();
        assert_eq!(owner.campaign_id.as_deref(), Some("campaign-1"));
        assert_eq!(owner.from, None);
    }
}
