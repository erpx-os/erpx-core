//! Application port and pure projections for the native Marketing
//! workspace/detail read. Mirrors `createMarketingApplication.workspace`
//! and `.detail` plus the `marketing.ts` purchase-envelope merges.
use crate::adapters::native_r3_marketing::domain::{
    MarketingQuery, PresentationRefs, presentation_invalid, presentation_refs, render_readiness,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use std::future::Future;
use std::pin::Pin;

pub type MarketingFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Scalar identities and authority facts resolved by the caller's backend
/// inside its transaction. Purchase facts are projected by the trusted
/// Commercial reader, never inferred from headers here.
#[derive(Clone, Copy, Debug)]
pub struct MarketingInput<'a> {
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub user_id: &'a str,
    pub candidate_id: Option<&'a str>,
    pub enforced: bool,
    pub can_link_cost: bool,
    pub finance_history: bool,
    pub publications_readable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WorkspaceRows {
    pub assets: Vec<Value>,
    pub candidates: Vec<Value>,
    pub branches: Vec<Value>,
    pub campaign_summary: Vec<Value>,
    pub campaigns: Vec<Value>,
    pub cost_sources: Vec<Value>,
    /// Per-form content/creative rows keyed by asset id, resolved by the
    /// store on the same connection; readiness is rendered here.
    pub form_content: Vec<(String, Value)>,
    pub form_media: Vec<(String, Value)>,
    pub content_publications: Vec<(String, Vec<Value>)>,
}

#[derive(Clone, Debug, Default)]
pub struct DetailRows {
    pub candidate: Option<Value>,
    pub history: Vec<Value>,
}

/// Composition injects the owner pool; the port never opens a transaction
/// and accepts no SQL from the wire.
pub trait MarketingStore: Send + Sync {
    fn workspace<'a>(&'a self, input: MarketingInput<'a>) -> MarketingFuture<'a, WorkspaceRows>;
    fn detail<'a>(
        &'a self,
        input: MarketingInput<'a>,
        candidate_id: &'a str,
    ) -> MarketingFuture<'a, DetailRows>;
}

/// One `{id, ...readiness}` form entry. A malformed saved configuration
/// fails the whole workspace read, exactly as the retained route does.
fn form_readiness_entry(asset: &Value, rows: &WorkspaceRows) -> Result<Value, BusinessError> {
    let id = asset
        .get("id")
        .and_then(Value::as_str)
        .ok_or_else(presentation_invalid)?
        .to_owned();
    let configuration = asset
        .get("configuration_json")
        .cloned()
        .unwrap_or(Value::Null);
    let refs: PresentationRefs = presentation_refs(&configuration)?;
    let content = rows
        .form_content
        .iter()
        .find(|(asset_id, _)| *asset_id == id)
        .map(|(_, row)| row);
    let media = rows
        .form_media
        .iter()
        .find(|(asset_id, _)| *asset_id == id)
        .map(|(_, row)| row);
    let readiness = render_readiness(&refs, content, media);
    let mut entry = Map::new();
    entry.insert("id".into(), json!(id));
    if let Value::Object(map) = readiness {
        entry.extend(map);
    }
    Ok(Value::Object(entry))
}

/// `application.workspace()` projection, without the purchase envelope.
pub fn render_workspace(
    rows: WorkspaceRows,
    input: MarketingInput<'_>,
) -> Result<Value, BusinessError> {
    let form_readiness = rows
        .assets
        .iter()
        .filter(|asset| asset.get("kind").and_then(Value::as_str) == Some("form"))
        .map(|asset| form_readiness_entry(asset, &rows))
        .collect::<Result<Vec<_>, _>>()?;
    let content_publications = if input.publications_readable {
        rows.content_publications
            .iter()
            .map(|(asset_id, items)| {
                let approved: Vec<Value> = items
                    .iter()
                    .filter(|item| item.get("state").and_then(Value::as_str) == Some("approved"))
                    .cloned()
                    .collect();
                json!({ "assetId": asset_id, "items": approved })
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    Ok(json!({
        "assets": rows.assets,
        "candidates": rows.candidates,
        "branches": rows.branches,
        "campaignSummary": rows.campaign_summary,
        "campaigns": rows.campaigns,
        "canLinkCost": input.can_link_cost,
        "costSources": if input.can_link_cost { rows.cost_sources } else { Vec::new() },
        "formReadiness": form_readiness,
        "contentPublications": content_publications,
    }))
}

/// `application.detail()` projection; a missing candidate is the retained
/// 404, never an empty payload.
pub fn render_detail(rows: DetailRows) -> Result<Value, BusinessError> {
    let candidate = rows.candidate.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "MARKETING_CANDIDATE_NOT_FOUND",
            "Lead candidate not found.",
        )
    })?;
    Ok(json!({ "candidate": candidate, "history": rows.history }))
}

/// Validate the dispatch and render one read through the store. Purchase
/// admission and authority re-derivation happen in the backend before the
/// store runs; this layer owns only the retained payload shape.
pub async fn read_marketing(
    store: &dyn MarketingStore,
    query: &MarketingQuery,
    input: MarketingInput<'_>,
) -> Result<Value, BusinessError> {
    if input.company_id.is_empty() || input.user_id.is_empty() {
        return Err(BusinessError::invalid(
            "MARKETING_REQUEST_INVALID",
            "Use one bounded Marketing request.",
        ));
    }
    match query {
        MarketingQuery::Workspace => {
            let rows = store.workspace(input).await?;
            render_workspace(rows, input)
        }
        MarketingQuery::Detail(candidate_id) => {
            if input.candidate_id != Some(candidate_id.as_str()) {
                return Err(BusinessError::invalid(
                    "MARKETING_REQUEST_INVALID",
                    "Use one bounded Marketing request.",
                ));
            }
            let rows = store.detail(input, candidate_id).await?;
            render_detail(rows)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Store {
        seen: Arc<Mutex<Option<String>>>,
    }

    impl MarketingStore for Store {
        fn workspace<'a>(
            &'a self,
            _input: MarketingInput<'a>,
        ) -> MarketingFuture<'a, WorkspaceRows> {
            Box::pin(async {
                Ok(WorkspaceRows {
                    assets: vec![
                        json!({"id":"form-1","kind":"form","configuration_json":"{\"contentAssetId\":\"content-1\",\"contentVersion\":1}"}),
                        json!({"id":"content-1","kind":"content","status":"active"}),
                    ],
                    candidates: vec![json!({"id":"candidate-1","form_name":"Spring form"})],
                    branches: vec![json!({"id":"branch-1","name":"HQ"})],
                    campaign_summary: vec![
                        json!({"campaign":"launch","source":"newsletter","captured":2,"pending":1,"handed_off":1,"rejected":0}),
                    ],
                    campaigns: vec![json!({"id":"campaign-1","code":"launch"})],
                    cost_sources: vec![json!({"source_line_id":"line-1"})],
                    form_content: vec![(
                        "form-1".into(),
                        json!({"id":"content-1","version":1,"preview_json":"{\"headline\":\"Hi\"}"}),
                    )],
                    form_media: vec![],
                    content_publications: vec![(
                        "content-1".into(),
                        vec![
                            json!({"id":"pub-1","state":"approved"}),
                            json!({"id":"pub-2","state":"pending"}),
                        ],
                    )],
                })
            })
        }

        fn detail<'a>(
            &'a self,
            _input: MarketingInput<'a>,
            candidate_id: &'a str,
        ) -> MarketingFuture<'a, DetailRows> {
            let seen = self.seen.clone();
            let owned = candidate_id.to_owned();
            Box::pin(async move {
                *seen.lock().unwrap() = Some(owned);
                Ok(DetailRows {
                    candidate: Some(json!({"id":"candidate-1","created_by":"creator-1"})),
                    history: vec![json!({"event_type":"form_submit","version":1})],
                })
            })
        }
    }

    fn input() -> MarketingInput<'static> {
        MarketingInput {
            company_id: "company-1",
            branch_id: None,
            department_id: None,
            user_id: "user-1",
            candidate_id: None,
            enforced: false,
            can_link_cost: true,
            finance_history: true,
            publications_readable: true,
        }
    }

    #[tokio::test]
    async fn workspace_renders_the_retained_shape() {
        let store = Store {
            seen: Arc::new(Mutex::new(None)),
        };
        let value = read_marketing(&store, &MarketingQuery::Workspace, input())
            .await
            .expect("workspace");
        assert_eq!(value["assets"][1]["id"], "content-1");
        assert_eq!(value["candidates"][0]["form_name"], "Spring form");
        assert_eq!(value["campaignSummary"][0]["captured"], 2);
        assert_eq!(value["canLinkCost"], true);
        assert_eq!(value["costSources"][0]["source_line_id"], "line-1");
        assert_eq!(value["formReadiness"][0]["id"], "form-1");
        assert_eq!(value["formReadiness"][0]["ready"], true);
        assert_eq!(value["formReadiness"][0]["content"]["headline"], "Hi");
        // Only approved publications survive, as in the retained route.
        assert_eq!(
            value["contentPublications"][0]["items"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }

    #[tokio::test]
    async fn cost_sources_stay_empty_without_link_permission() {
        let store = Store {
            seen: Arc::new(Mutex::new(None)),
        };
        let mut allowed = input();
        allowed.can_link_cost = false;
        let value = read_marketing(&store, &MarketingQuery::Workspace, allowed)
            .await
            .expect("workspace");
        assert_eq!(value["costSources"], json!([]));
    }

    #[tokio::test]
    async fn detail_renders_candidate_and_history() {
        let seen = Arc::new(Mutex::new(None));
        let store = Store { seen: seen.clone() };
        let mut detail_input = input();
        detail_input.candidate_id = Some("candidate-1");
        let value = read_marketing(
            &store,
            &MarketingQuery::Detail("candidate-1".into()),
            detail_input,
        )
        .await
        .expect("detail");
        assert_eq!(value["candidate"]["id"], "candidate-1");
        assert_eq!(value["history"][0]["event_type"], "form_submit");
        assert_eq!(seen.lock().unwrap().as_deref(), Some("candidate-1"));
    }

    #[tokio::test]
    async fn missing_candidate_is_the_retained_404() {
        struct Empty;
        impl MarketingStore for Empty {
            fn workspace<'a>(
                &'a self,
                _: MarketingInput<'a>,
            ) -> MarketingFuture<'a, WorkspaceRows> {
                Box::pin(async { Ok(WorkspaceRows::default()) })
            }
            fn detail<'a>(
                &'a self,
                _: MarketingInput<'a>,
                _: &'a str,
            ) -> MarketingFuture<'a, DetailRows> {
                Box::pin(async { Ok(DetailRows::default()) })
            }
        }
        let mut detail_input = input();
        detail_input.candidate_id = Some("missing");
        let error = read_marketing(
            &Empty,
            &MarketingQuery::Detail("missing".into()),
            detail_input,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "MARKETING_CANDIDATE_NOT_FOUND");
    }
}
