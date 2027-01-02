//! Application layer for the Finance POS-startup prerequisites read.
//!
//! Mirrors the retained TS owner `adapters/pos-startup-prerequisites.ts`:
//! the cross-owner `postingState` reduction (`configured`, `history`,
//! `unsupportedExistingMapping`), the TS `authorityImage` comparison
//! string and the `contextKey` SHA-256 image live here. Session proof,
//! queued authority, purchased reads, locks, the cross-owner state
//! images themselves (`mappingImage`/`documentImage`/`stockImage`/
//! `productionImage`/`financialImage` and the combined `image`) and the
//! finance reference rows stay with composition / the Pg reader; this
//! module never opens a pool. The pure view builder is
//! [`crate::domain::pos_startup_prerequisites::pos_startup_prerequisites_view`].
use crate::domain::pos_startup_prerequisites::{
    AccountRef, ChartRef, PeriodRef, PosStartupPrerequisitesFacts, PosStartupPrerequisitesView,
    RateRef, pos_startup_prerequisites_view,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Retained chart/account/period/rate projection under the POS facts.
pub fn build_view(
    facts: &PosStartupPrerequisitesFacts,
    charts: &[ChartRef],
    accounts: &[AccountRef],
    periods: &[PeriodRef],
    rates: &[RateRef],
) -> Result<PosStartupPrerequisitesView, BusinessError> {
    pos_startup_prerequisites_view(facts, charts, accounts, periods, rates)
}

/// The stored Commerce posting mapping facts TS `postingState` reads
/// (`posStartupMappingState` configuration): only the fields the
/// reduction touches.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigurationFacts {
    pub chart_id: String,
    pub currency: String,
    pub inventory_account_id: String,
}

/// Full TS `postingState` object (TS return key order preserved in
/// [`PosStartupStateFacts::state_json`]). The `*Image` fields and
/// `image` are the exact `JSON.stringify` strings the TS owners
/// produce; composition renders them from its cross-owner rows and
/// passes them through verbatim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStartupStateFacts {
    pub configured: bool,
    pub history: bool,
    pub chart_id: Option<String>,
    pub inventory_account_id: Option<String>,
    pub mapping_image: String,
    pub financial_image: String,
    pub document_image: String,
    pub stock_image: String,
    pub production_image: String,
    pub unsupported_existing_mapping: bool,
    pub image: String,
}

impl PosStartupStateFacts {
    /// Exact TS `JSON.stringify(state)` rendering, insertion order.
    pub fn state_json(&self) -> String {
        format!(
            "{{\"configured\":{},\"history\":{},\"chartId\":{},\"inventoryAccountId\":{},\"mappingImage\":{},\"financialImage\":{},\"documentImage\":{},\"stockImage\":{},\"productionImage\":{},\"unsupportedExistingMapping\":{},\"image\":{}}}",
            json_bool(self.configured),
            json_bool(self.history),
            json_opt_str(&self.chart_id),
            json_opt_str(&self.inventory_account_id),
            json_str(&self.mapping_image),
            json_str(&self.financial_image),
            json_str(&self.document_image),
            json_str(&self.stock_image),
            json_str(&self.production_image),
            json_bool(self.unsupported_existing_mapping),
            json_str(&self.image),
        )
    }
}

/// TS `history`: documents goods OR production economics OR stock
/// economics OR finance history-invalid.
pub fn posting_history(
    documents_goods: bool,
    production_economics: bool,
    stock_economics: bool,
    finance_history_invalid: bool,
) -> bool {
    documents_goods || production_economics || stock_economics || finance_history_invalid
}

/// TS `unsupportedExistingMapping`: a configuration exists and its
/// chart is missing from the finance references or its base currency
/// differs from the configuration currency.
pub fn unsupported_existing_mapping(
    charts: &[ChartRef],
    configuration: Option<&ConfigurationFacts>,
) -> bool {
    let Some(configuration) = configuration else {
        return false;
    };
    charts
        .iter()
        .find(|row| row.id == configuration.chart_id)
        .map(|row| row.base_currency.clone())
        != Some(configuration.currency.clone())
}

/// Reduce the cross-owner inputs to the full TS `postingState` facts.
#[allow(clippy::too_many_arguments)]
pub fn posting_state_facts(
    configuration: Option<&ConfigurationFacts>,
    documents_goods: bool,
    production_economics: bool,
    stock_economics: bool,
    finance_history_invalid: bool,
    charts: &[ChartRef],
    mapping_image: String,
    financial_image: String,
    document_image: String,
    stock_image: String,
    production_image: String,
    image: String,
) -> PosStartupStateFacts {
    PosStartupStateFacts {
        configured: configuration.is_some(),
        history: posting_history(
            documents_goods,
            production_economics,
            stock_economics,
            finance_history_invalid,
        ),
        chart_id: configuration.map(|row| row.chart_id.clone()),
        inventory_account_id: configuration.map(|row| row.inventory_account_id.clone()),
        mapping_image,
        financial_image,
        document_image,
        stock_image,
        production_image,
        unsupported_existing_mapping: unsupported_existing_mapping(charts, configuration),
        image,
    }
}

/// WorkContext authority facts the TS `contextKey` / `authorityImage`
/// hashes (TS `actor` fields). `authority` is the exact JSON value
/// (`actor.authority ?? null`); the queued/identity versions are the
/// `actor.iam?.*` values (`undefined` renders `null` in a JSON array).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosStartupContextKeyActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub authority: Option<Value>,
    pub queued_assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

fn json_bool(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

fn json_opt_i64(value: Option<i64>) -> String {
    match value {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    }
}

/// TS `actor.authority` rendered in TS insertion order
/// `{sessionId,revision,assignmentVersion}` (`native-account-context.ts`).
/// `serde_json::Map` sorts keys alphabetically without `preserve_order`,
/// so the object is rendered field by field, never via `to_string`.
fn json_authority(value: &Option<Value>) -> String {
    match value {
        Some(Value::Object(fields)) => {
            let session = match fields.get("sessionId") {
                Some(Value::String(session)) => json_str(session),
                _ => "null".to_owned(),
            };
            let number = |key: &str| match fields.get(key) {
                Some(Value::Number(number)) => number.to_string(),
                _ => "null".to_owned(),
            };
            format!(
                "{{\"sessionId\":{},\"revision\":{},\"assignmentVersion\":{}}}",
                session,
                number("revision"),
                number("assignmentVersion")
            )
        }
        Some(value) => serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned()),
        None => "null".to_owned(),
    }
}

/// TS `authorityImage(actor)`: `[userId, assignmentId, role, companyId,
/// branchId, departmentId, authority??null, queuedAssignmentVersion,
/// identityVersion, roleRevision, hrAppointmentVersion]`.
pub fn authority_image(actor: &PosStartupContextKeyActor) -> String {
    format!(
        "[{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_authority(&actor.authority),
        json_opt_i64(actor.queued_assignment_version),
        json_opt_i64(actor.identity_version),
        json_opt_i64(actor.role_revision),
        json_opt_i64(actor.hr_appointment_version),
    )
}

/// TS `contextKey(current, rows, state)`: SHA-256 hex of
/// `JSON.stringify([holdingId, companyId, userId, assignmentId, role,
/// authority??null, queuedAssignmentVersion, identityVersion,
/// roleRevision, hrAppointmentVersion, image(rows), state])` where
/// `image(rows)` is the finance references image string and `state` is
/// the full `postingState` object serialized above.
pub fn pos_startup_context_key(
    actor: &PosStartupContextKeyActor,
    refs_image: &str,
    state: &PosStartupStateFacts,
) -> String {
    let preimage = format!(
        "[{},{},{},{},{},{},{},{},{},{},{},{}]",
        json_str(&actor.holding_id),
        json_str(&actor.company_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_authority(&actor.authority),
        json_opt_i64(actor.queued_assignment_version),
        json_opt_i64(actor.identity_version),
        json_opt_i64(actor.role_revision),
        json_opt_i64(actor.hr_appointment_version),
        json_str(refs_image),
        state.state_json(),
    );
    let mut hasher = Sha256::new();
    hasher.update(preimage.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pos_startup_prerequisites::PosStartupUnavailable;

    fn actor() -> PosStartupContextKeyActor {
        PosStartupContextKeyActor {
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "assign-1".to_owned(),
            role: "finance".to_owned(),
            identity_version: Some(2),
            role_revision: Some(3),
            ..Default::default()
        }
    }

    fn state() -> PosStartupStateFacts {
        PosStartupStateFacts {
            configured: false,
            history: false,
            chart_id: None,
            inventory_account_id: None,
            mapping_image: "null".to_owned(),
            financial_image: "[]".to_owned(),
            document_image: "doc-image".to_owned(),
            stock_image: "stock-image".to_owned(),
            production_image: "prod-image".to_owned(),
            unsupported_existing_mapping: false,
            image: "state-image".to_owned(),
        }
    }

    #[test]
    fn state_json_matches_ts_key_order() {
        assert_eq!(
            state().state_json(),
            "{\"configured\":false,\"history\":false,\"chartId\":null,\"inventoryAccountId\":null,\"mappingImage\":\"null\",\"financialImage\":\"[]\",\"documentImage\":\"doc-image\",\"stockImage\":\"stock-image\",\"productionImage\":\"prod-image\",\"unsupportedExistingMapping\":false,\"image\":\"state-image\"}"
        );
    }

    #[test]
    fn context_key_matches_ts_pin() {
        // Pin computed from the TS preimage:
        // JSON.stringify(["holding-1","company-1","user-1","assign-1",
        // "finance",null,null,2,3,null,"[[],[],[],[],[]]",state])
        assert_eq!(
            pos_startup_context_key(&actor(), "[[],[],[],[],[]]", &state()),
            "3fc7f54cb85c709090bd72a6d1e9827145dbb41e778dc2510213f35e8d4925d1"
        );
    }

    #[test]
    fn context_key_changes_with_state_and_refs() {
        let base = pos_startup_context_key(&actor(), "[[],[],[],[],[]]", &state());
        let mut changed = state();
        changed.history = true;
        assert_ne!(
            pos_startup_context_key(&actor(), "[[],[],[],[],[]]", &changed),
            base
        );
        assert_ne!(pos_startup_context_key(&actor(), "[[]]", &state()), base);
    }

    #[test]
    fn authority_image_matches_ts_shape() {
        assert_eq!(
            authority_image(&actor()),
            "[\"user-1\",\"assign-1\",\"finance\",\"company-1\",null,null,null,null,2,3,null]"
        );
    }

    #[test]
    fn history_is_the_four_way_or() {
        assert!(!posting_history(false, false, false, false));
        assert!(posting_history(true, false, false, false));
        assert!(posting_history(false, true, false, false));
        assert!(posting_history(false, false, true, false));
        assert!(posting_history(false, false, false, true));
    }

    fn chart(id: &str, currency: &str) -> ChartRef {
        ChartRef {
            id: id.to_owned(),
            name: "Main".to_owned(),
            base_currency: currency.to_owned(),
            status: "active".to_owned(),
        }
    }

    #[test]
    fn unsupported_mapping_rules() {
        let charts = vec![chart("chart-1", "THB")];
        let config = ConfigurationFacts {
            chart_id: "chart-1".to_owned(),
            currency: "THB".to_owned(),
            inventory_account_id: "acc-9".to_owned(),
        };
        assert!(!unsupported_existing_mapping(&charts, None));
        assert!(!unsupported_existing_mapping(&charts, Some(&config)));
        let mut mismatch = config.clone();
        mismatch.currency = "USD".to_owned();
        assert!(unsupported_existing_mapping(&charts, Some(&mismatch)));
        let mut missing = config;
        missing.chart_id = "chart-x".to_owned();
        assert!(unsupported_existing_mapping(&charts, Some(&missing)));
    }

    #[test]
    fn reduce_builds_state_facts() {
        let charts = vec![chart("chart-1", "THB")];
        let config = ConfigurationFacts {
            chart_id: "chart-1".to_owned(),
            currency: "USD".to_owned(),
            inventory_account_id: "acc-9".to_owned(),
        };
        let reduced = posting_state_facts(
            Some(&config),
            false,
            false,
            true,
            false,
            &charts,
            "map".to_owned(),
            "fin".to_owned(),
            "doc".to_owned(),
            "stock".to_owned(),
            "prod".to_owned(),
            "img".to_owned(),
        );
        assert!(reduced.configured && reduced.history);
        assert_eq!(reduced.chart_id.as_deref(), Some("chart-1"));
        assert_eq!(reduced.inventory_account_id.as_deref(), Some("acc-9"));
        assert!(reduced.unsupported_existing_mapping);
    }

    #[test]
    fn build_view_delegates_to_domain() {
        let facts = PosStartupPrerequisitesFacts {
            company_id: "company-1".to_owned(),
            authority_ready: false,
            purchase_history: true,
            purchase_new_work: true,
            can_write: true,
            can_approve: true,
            configured: false,
            history: false,
            unsupported_existing_mapping: false,
            context_key: "a".repeat(64),
        };
        let view = build_view(&facts, &[], &[], &[], &[]).unwrap();
        assert_eq!(
            view.unavailable_reason,
            Some(PosStartupUnavailable::AuthorityRequired)
        );
    }
}
