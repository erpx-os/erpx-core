//! Pure parity facts for the exact-path
//! `GET|POST /api/v1/holdings/{holdingSlug}/marketing` route
//! (`modules/sales/ui/.../marketing/route.ts`).
//!
//! The retained handler answers every branch with
//! `Response.json(canonicalDestinationLinks({ data }), { headers })`
//! (`Cache-Control: private, no-store`): native-attempt branches return
//! the native command receipt, retained fallback branches return the
//! TypeScript application result. This module owns the browser envelope
//! and the per-branch purchase scopes the retained owner adapters pass
//! to `withMarketingPurchasedCommand` / `crmMarketingCandidateTransaction`,
//! so the Rust backend replays the same admission facts. No transport,
//! session or SQL lives here. Destination-link canonicalisation of
//! `href`-like fields stays composition-owned (work-projection
//! `canonical_envelope`); the validated marketing payloads of this
//! route carry no destination fields.
use crate::lead_candidates::domain::lead_candidate::{MarketingCommandReceipt, source_invalid};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::{Map, Value};

/// `canonicalDestinationLinks({ data })` browser envelope for one branch.
pub fn browser_envelope(data: Value) -> Value {
    Value::Object(Map::from_iter([("data".to_owned(), data)]))
}

/// Strip the private-transport `{data, context}` reply to the browser
/// `{data}` envelope. An already-bare `{data}` passes through; any other
/// shape is an invalid owner source, never forwarded wide.
pub fn strip_transport_context(value: Value) -> Result<Value, BusinessError> {
    let keys: Vec<&str> = value
        .as_object()
        .map(|object| object.keys().map(String::as_str).collect())
        .unwrap_or_default();
    match keys.as_slice() {
        ["data"] => Ok(value),
        ["context", "data"] | ["data", "context"] => {
            let data = value
                .as_object()
                .and_then(|object| object.get("data"))
                .cloned()
                .ok_or_else(source_invalid)?;
            Ok(browser_envelope(data))
        }
        _ => Err(source_invalid()),
    }
}

/// Native command receipt as the retained route returns it for the
/// native-attempt branches: `{data: {id,status,version,crmLeadId,code,name}}`.
pub fn receipt_envelope(receipt: &MarketingCommandReceipt) -> Result<Value, BusinessError> {
    let data = serde_json::to_value(receipt).map_err(|_| source_invalid())?;
    Ok(browser_envelope(data))
}

/// Campaign link-cost result as the retained route returns it:
/// `{data: {id, version}}` with exactly those keys.
pub fn link_cost_envelope(result: Value) -> Result<Value, BusinessError> {
    let valid = result.as_object().is_some_and(|object| {
        object.len() == 2
            && object
                .get("id")
                .is_some_and(|value| value.as_str().is_some_and(|id| !id.is_empty()))
            && object.get("version").and_then(Value::as_i64) == Some(1)
    });
    if valid {
        Ok(browser_envelope(result))
    } else {
        Err(source_invalid())
    }
}

/// Purchase purpose for one branch, mirroring the retained
/// `withMarketingPurchasedCommand` call sites. On a command replay
/// (a prior receipt exists for the key/operation/target) the retained
/// wrapper selects `History` instead of the fresh purpose; see
/// [`purchase_admission`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum NativeR3PurchasePurpose {
    NewWork,
    SettleExisting,
    History,
}

/// One branch's same-unit purchase admission facts (capabilities,
/// purpose, existing-source witness and extra source witnesses).
/// `operation`/`target_*` identify the receipt the port replays
/// against; `finance_history` adds the history-only
/// `finance.accounting` scope the retained link-cost wrapper checks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeR3PurchaseScope {
    pub operation: &'static str,
    pub target_kind: &'static str,
    pub target_id: String,
    pub purpose: NativeR3PurchasePurpose,
    pub capabilities: &'static [&'static str],
    pub finance_history: bool,
    pub existing_witness: bool,
    pub sources: Vec<(&'static str, String)>,
}

fn scope(
    operation: &'static str,
    target_kind: &'static str,
    target_id: String,
    purpose: NativeR3PurchasePurpose,
    existing_witness: bool,
) -> NativeR3PurchaseScope {
    NativeR3PurchaseScope {
        operation,
        target_kind,
        target_id,
        purpose,
        capabilities: &["sales.marketing"],
        finance_history: false,
        existing_witness,
        sources: Vec::new(),
    }
}

/// `changeMarketingCampaign` create: `campaign-{key}`, new-work.
pub fn campaign_create_scope(key: &str) -> NativeR3PurchaseScope {
    scope(
        "marketing.campaign.create",
        "campaign",
        format!("campaign-{key}"),
        NativeR3PurchasePurpose::NewWork,
        false,
    )
}

/// `changeMarketingCampaign` link-cost: `campaign-cost-{key}`,
/// settle-existing, campaign source witness, finance history scope.
pub fn link_cost_scope(key: &str, campaign_id: &str) -> NativeR3PurchaseScope {
    let mut scope = scope(
        "marketing.campaign.link-cost",
        "campaign-cost",
        format!("campaign-cost-{key}"),
        NativeR3PurchasePurpose::SettleExisting,
        false,
    );
    scope.finance_history = true;
    scope.sources.push(("campaign", campaign_id.to_owned()));
    scope
}

/// `createMarketingCandidate`: `marketing-candidate-{key}`, new-work,
/// the source form as an asset witness.
pub fn candidate_create_scope(key: &str, form_id: &str) -> NativeR3PurchaseScope {
    let mut scope = scope(
        "marketing.candidate.create",
        "candidate",
        format!("marketing-candidate-{key}"),
        NativeR3PurchasePurpose::NewWork,
        false,
    );
    scope.sources.push(("asset", form_id.to_owned()));
    scope
}

/// `createMarketingAsset`: `marketing-{kind}-{key}`, new-work.
pub fn asset_create_scope(key: &str, kind: &str) -> NativeR3PurchaseScope {
    scope(
        "marketing.asset.create",
        "asset",
        format!("marketing-{kind}-{key}"),
        NativeR3PurchasePurpose::NewWork,
        false,
    )
}

/// `changeMarketing` asset review: existing asset witness; activation
/// is new-work, reject/retire settle existing work.
pub fn asset_review_scope(action: &str, asset_id: &str) -> NativeR3PurchaseScope {
    let purpose = if action == "activate" {
        NativeR3PurchasePurpose::NewWork
    } else {
        NativeR3PurchasePurpose::SettleExisting
    };
    let operation: &'static str = match action {
        "activate" => "marketing.asset.activate",
        "reject" => "marketing.asset.reject",
        _ => "marketing.asset.retire",
    };
    scope(operation, "asset", asset_id.to_owned(), purpose, true)
}

/// `changeMarketing` candidate engagement: existing candidate witness,
/// settle-existing.
pub fn engagement_scope(candidate_id: &str) -> NativeR3PurchaseScope {
    scope(
        "marketing.candidate.engagement",
        "candidate",
        candidate_id.to_owned(),
        NativeR3PurchasePurpose::SettleExisting,
        true,
    )
}

/// One branch's resolved purchase admission: the scope facts with
/// replay-aware purpose and owned capability strings, ready for the
/// composition purchase inspector (capability inspection plus source
/// witnesses) without re-deriving branch policy there.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NativeR3PurchaseAdmission {
    pub operation: &'static str,
    pub target_kind: &'static str,
    pub target_id: String,
    pub capabilities: Vec<String>,
    /// `History` exactly when a prior receipt exists for the command
    /// (`replayed`), otherwise the scope's fresh purpose.
    pub purpose: NativeR3PurchasePurpose,
    pub finance_history: bool,
    pub existing_witness: bool,
    pub sources: Vec<(&'static str, String)>,
}

/// Resolve a branch scope into its admission facts. `replayed` is the
/// prior-receipt verdict for the same key/operation/target/actor/company
/// (the retained wrapper's replay check); it only switches the purpose
/// to `History`, mirroring `withMarketingPurchasedCommand`.
pub fn purchase_admission(
    scope: &NativeR3PurchaseScope,
    replayed: bool,
) -> NativeR3PurchaseAdmission {
    NativeR3PurchaseAdmission {
        operation: scope.operation,
        target_kind: scope.target_kind,
        target_id: scope.target_id.clone(),
        capabilities: scope.capabilities.iter().map(|value| (*value).to_owned()).collect(),
        purpose: if replayed {
            NativeR3PurchasePurpose::History
        } else {
            scope.purpose
        },
        finance_history: scope.finance_history,
        existing_witness: scope.existing_witness,
        sources: scope.sources.clone(),
    }
}

/// Candidate CRM handoff (`crmMarketingCandidateTransaction`):
/// settle-existing on both `sales.crm` and `sales.marketing`, existing
/// candidate witness.
pub fn handoff_scope(candidate_id: &str) -> NativeR3PurchaseScope {
    let mut scope = scope(
        "marketing.candidate.handoff",
        "candidate",
        candidate_id.to_owned(),
        NativeR3PurchasePurpose::SettleExisting,
        true,
    );
    scope.capabilities = &["sales.crm", "sales.marketing"];
    scope
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn envelope_wraps_data_only() {
        assert_eq!(browser_envelope(json!({"id": "x"})), json!({"data": {"id": "x"}}));
    }

    #[test]
    fn strip_transport_context_keeps_only_data() {
        assert_eq!(
            strip_transport_context(json!({"data": {"a": 1}, "context": {"companyId": "c"}}))
                .unwrap(),
            json!({"data": {"a": 1}})
        );
        assert_eq!(
            strip_transport_context(json!({"data": {"a": 1}})).unwrap(),
            json!({"data": {"a": 1}})
        );
        for value in [json!({"context": {}}), json!({"data": {}, "x": 1}), json!([])] {
            assert_eq!(
                strip_transport_context(value).unwrap_err().code,
                "MARKETING_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn receipt_envelope_is_the_six_field_native_receipt() {
        let receipt = MarketingCommandReceipt {
            id: "campaign-k1".into(),
            status: "active".into(),
            version: 1,
            crm_lead_id: None,
            code: Some("SPRING26".into()),
            name: Some("Spring".into()),
        };
        assert_eq!(
            receipt_envelope(&receipt).unwrap(),
            json!({"data": {"id": "campaign-k1", "status": "active", "version": 1,
                "crmLeadId": null, "code": "SPRING26", "name": "Spring"}})
        );
    }

    #[test]
    fn link_cost_envelope_requires_exact_id_and_version() {
        assert_eq!(
            link_cost_envelope(json!({"id": "campaign-cost-k1", "version": 1})).unwrap(),
            json!({"data": {"id": "campaign-cost-k1", "version": 1}})
        );
        for value in [
            json!({"id": "x", "version": 1, "status": "active"}),
            json!({"id": "x", "version": 2}),
            json!({"version": 1}),
        ] {
            assert_eq!(
                link_cost_envelope(value).unwrap_err().code,
                "MARKETING_SOURCE_INVALID"
            );
        }
    }

    #[test]
    fn scopes_mirror_the_retained_purchase_call_sites() {
        let create = campaign_create_scope("k1");
        assert_eq!(create.operation, "marketing.campaign.create");
        assert_eq!(create.target_id, "campaign-k1");
        assert_eq!(create.purpose, NativeR3PurchasePurpose::NewWork);
        assert_eq!(create.capabilities, &["sales.marketing"]);

        let link = link_cost_scope("k1", "campaign-1");
        assert_eq!(link.target_kind, "campaign-cost");
        assert_eq!(link.target_id, "campaign-cost-k1");
        assert_eq!(link.purpose, NativeR3PurchasePurpose::SettleExisting);
        assert!(link.finance_history);
        assert_eq!(link.sources, vec![("campaign", "campaign-1".to_owned())]);

        let candidate = candidate_create_scope("k1", "form-1");
        assert_eq!(candidate.target_id, "marketing-candidate-k1");
        assert_eq!(candidate.sources, vec![("asset", "form-1".to_owned())]);

        assert_eq!(asset_create_scope("k1", "form").target_id, "marketing-form-k1");

        let activate = asset_review_scope("activate", "asset-1");
        assert_eq!(activate.operation, "marketing.asset.activate");
        assert_eq!(activate.purpose, NativeR3PurchasePurpose::NewWork);
        assert!(activate.existing_witness);
        assert_eq!(
            asset_review_scope("retire", "asset-1").purpose,
            NativeR3PurchasePurpose::SettleExisting
        );

        let engagement = engagement_scope("candidate-1");
        assert_eq!(engagement.operation, "marketing.candidate.engagement");
        assert!(engagement.existing_witness);

        let handoff = handoff_scope("candidate-1");
        assert_eq!(handoff.operation, "marketing.candidate.handoff");
        assert_eq!(handoff.capabilities, &["sales.crm", "sales.marketing"]);
        assert!(handoff.existing_witness);
    }

    #[test]
    fn admission_selects_history_only_on_replay() {
        let fresh = purchase_admission(&campaign_create_scope("k1"), false);
        assert_eq!(fresh.purpose, NativeR3PurchasePurpose::NewWork);
        assert_eq!(fresh.capabilities, vec!["sales.marketing".to_owned()]);
        assert_eq!(fresh.target_id, "campaign-k1");
        assert!(!fresh.finance_history);
        assert!(fresh.sources.is_empty());

        let replayed = purchase_admission(&campaign_create_scope("k1"), true);
        assert_eq!(replayed.purpose, NativeR3PurchasePurpose::History);
        assert_eq!(replayed.capabilities, fresh.capabilities);

        let handoff = purchase_admission(&handoff_scope("candidate-1"), false);
        assert_eq!(handoff.purpose, NativeR3PurchasePurpose::SettleExisting);
        assert_eq!(
            handoff.capabilities,
            vec!["sales.crm".to_owned(), "sales.marketing".to_owned()]
        );

        let link = purchase_admission(&link_cost_scope("k1", "campaign-1"), true);
        assert_eq!(link.purpose, NativeR3PurchasePurpose::History);
        assert!(link.finance_history);
        assert_eq!(link.sources, vec![("campaign", "campaign-1".to_owned())]);
    }
}
