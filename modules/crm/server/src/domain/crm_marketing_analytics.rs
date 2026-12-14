//! Pure marketing-attribution computation for the CRM/marketing report.
//!
//! This is the native owner of the retired TypeScript
//! `marketingAnalytics` application computation: candidate filtering,
//! first/last-touch attribution, posted-cost ROI and the exact metric
//! and definition wording. SQL stays in the owner read plans
//! (`native_read_analytics_sql`); this module only reduces already
//! scoped rows to the report payload, mirroring how
//! `domain::sales_report::report` owns the CRM half of the same route.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

const TIMEZONE: &str = "Asia/Bangkok";

/// Bounded filter set shared with the native `sales-crm` report.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarketingAnalyticsFilters {
    pub from: String,
    pub to: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub campaign_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
}

/// Source-history access facts. `present` distinguishes a scoped actor
/// from the unscoped legacy path, exactly as the retired application
/// treated an absent access object: CRM and costs default to readable.
#[derive(Clone, Copy, Debug, Default)]
pub struct MarketingAnalyticsAccess {
    pub present: bool,
    pub crm: bool,
    pub costs: bool,
}

impl MarketingAnalyticsAccess {
    /// An absent access object never denies the CRM read.
    pub fn crm_readable(self) -> bool {
        !self.present || self.crm
    }

    /// Posted campaign costs are only fetched for a present actor that
    /// was granted cost history.
    pub fn costs_readable(self) -> bool {
        !self.present || self.costs
    }
}

/// One scoped lead row: identity and current opportunity stage.
#[derive(Clone, Debug)]
pub struct MarketingLeadRow {
    pub id: String,
    pub stage: Option<String>,
}

/// One scoped marketing form candidate.
#[derive(Clone, Debug)]
pub struct MarketingCandidateRow {
    pub id: String,
    pub crm_lead_id: Option<String>,
    pub status: String,
    pub attribution_json: Option<Value>,
}

/// One scoped marketing evidence touch.
#[derive(Clone, Debug)]
pub struct MarketingTouchRow {
    pub lead_id: String,
    pub campaign_id: Option<String>,
    pub source_kind: Option<String>,
}

/// One posted campaign cost line, in minor units.
#[derive(Clone, Debug)]
pub struct MarketingCostRow {
    pub campaign_id: String,
    pub amount_minor: i64,
}

/// Every scoped row family the attribution computation consumes.
#[derive(Default)]
pub struct MarketingSourceRows {
    pub leads: Vec<MarketingLeadRow>,
    pub candidates: Vec<MarketingCandidateRow>,
    pub touches: Vec<MarketingTouchRow>,
    pub qualification_lead_ids: Vec<String>,
    pub costs: Vec<MarketingCostRow>,
    pub revenue_minor: HashMap<String, i64>,
}

fn definition(
    f: &MarketingAnalyticsFilters,
    id: &str,
    unit: &str,
    formula: &str,
    source: &str,
) -> Value {
    json!({"id":id,"unit":unit,"formula":formula,"source":source,"from":f.from,"to":f.to,"timezone":TIMEZONE})
}

fn metric(
    f: &MarketingAnalyticsFilters,
    id: &str,
    label: &str,
    value: Value,
    formula: &str,
    source: &str,
    drilldown: Vec<&str>,
) -> Value {
    let mut result = definition(f, id, "count", formula, source);
    result["label"] = json!(label);
    result["value"] = value;
    result["drilldown"] = json!(drilldown);
    result
}

fn amount_out_of_range() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_MARKETING_ANALYTICS_AMOUNT_RANGE",
        "The report total exceeds the supported minor amount range.",
    )
}

fn report_amount(amount: i128) -> Result<Value, BusinessError> {
    // Report JSON is consumed as exact JavaScript integer minor amounts.
    const MAX_SAFE_AMOUNT: i128 = 9_007_199_254_740_991;
    if !(-MAX_SAFE_AMOUNT..=MAX_SAFE_AMOUNT).contains(&amount) {
        return Err(amount_out_of_range());
    }
    Ok(json!(amount as i64))
}

fn attribution_campaign(candidate: &MarketingCandidateRow) -> Option<&str> {
    candidate
        .attribution_json
        .as_ref()
        .and_then(|value| value.get("campaignId"))
        .and_then(Value::as_str)
}

fn touch_campaign<'a>(touch: Option<&'a MarketingTouchRow>) -> Option<&'a str> {
    touch
        .and_then(|touch| touch.campaign_id.as_deref())
        .filter(|campaign| !campaign.is_empty())
}

fn lead_id_of<'a>(candidate: &'a MarketingCandidateRow) -> &'a str {
    candidate.crm_lead_id.as_deref().unwrap_or("")
}

struct Attribution {
    campaign_id: Option<String>,
    source: String,
    leads: usize,
    wins: usize,
}

/// Reduce scoped rows to the retired marketing report payload:
/// `{filters, metrics, definitions, firstTouch, lastTouch,
/// unattributed, unattributedCandidateIds}` with the same candidate
/// filter, attribution keys and ROI wording as the TypeScript owner.
pub fn marketing_report(
    filters: &MarketingAnalyticsFilters,
    access: MarketingAnalyticsAccess,
    source: MarketingSourceRows,
) -> Result<Value, BusinessError> {
    let can_crm = access.crm_readable();
    let lead_ids: HashSet<&str> = source.leads.iter().map(|lead| lead.id.as_str()).collect();
    let candidates: Vec<&MarketingCandidateRow> = source
        .candidates
        .iter()
        .filter(|candidate| {
            let linked = candidate.crm_lead_id.as_deref().filter(|id| !id.is_empty());
            if linked.is_some() && can_crm {
                linked.is_some_and(|id| lead_ids.contains(id))
            } else {
                filters.property_id.is_none()
                    && filters.owner_id.is_none()
                    && (filters.campaign_id.is_none()
                        || attribution_campaign(candidate) == filters.campaign_id.as_deref())
            }
        })
        .collect();
    let touches: Vec<&MarketingTouchRow> = source
        .touches
        .iter()
        .filter(|touch| lead_ids.contains(touch.lead_id.as_str()))
        .collect();
    let mut by_lead: HashMap<&str, Vec<&MarketingTouchRow>> = HashMap::new();
    for touch in &touches {
        by_lead
            .entry(touch.lead_id.as_str())
            .or_default()
            .push(touch);
    }
    let linked: Vec<&MarketingCandidateRow> = candidates
        .iter()
        .copied()
        .filter(|candidate| {
            candidate
                .crm_lead_id
                .as_deref()
                .is_some_and(|id| !id.is_empty())
        })
        .collect();
    let mut seen_leads: HashSet<&str> = HashSet::new();
    let linked_leads: Vec<&MarketingCandidateRow> = linked
        .iter()
        .copied()
        .filter(|candidate| seen_leads.insert(candidate.crm_lead_id.as_deref().unwrap_or_default()))
        .collect();
    let qualified_ids: HashSet<&str> = source
        .qualification_lead_ids
        .iter()
        .map(String::as_str)
        .collect();
    let stage_of = |lead_id: &str| {
        source
            .leads
            .iter()
            .find(|lead| lead.id == lead_id)
            .and_then(|lead| lead.stage.as_deref())
    };
    let qualified: Vec<&MarketingCandidateRow> = linked_leads
        .iter()
        .copied()
        .filter(|candidate| {
            qualified_ids.contains(candidate.crm_lead_id.as_deref().unwrap_or_default())
        })
        .collect();
    let won: Vec<&MarketingCandidateRow> = linked_leads
        .iter()
        .copied()
        .filter(|candidate| {
            stage_of(candidate.crm_lead_id.as_deref().unwrap_or_default()) == Some("won")
        })
        .collect();
    let won_lead_ids: HashSet<&str> = won
        .iter()
        .map(|candidate| candidate.crm_lead_id.as_deref().unwrap_or_default())
        .collect();
    let cost_map: HashMap<&str, i64> = source
        .costs
        .iter()
        .map(|cost| (cost.campaign_id.as_str(), cost.amount_minor))
        .collect();

    let attribute = |last: bool| -> Vec<Attribution> {
        let mut groups: Vec<Attribution> = Vec::new();
        for candidate in &linked_leads {
            let lead_id = candidate.crm_lead_id.as_deref().unwrap_or_default();
            let lead_touches = by_lead.get(lead_id).map(Vec::as_slice).unwrap_or(&[]);
            let touch = if last {
                lead_touches.last().copied()
            } else {
                lead_touches.first().copied()
            };
            let campaign = touch_campaign(touch).map(str::to_owned);
            let source_label = match touch {
                Some(touch) => touch.source_kind.as_deref().unwrap_or_default().to_owned(),
                None => "No evidence".to_owned(),
            };
            let is_won = won_lead_ids.contains(lead_id);
            match groups
                .iter_mut()
                .find(|group| group.campaign_id == campaign)
            {
                Some(group) => {
                    if group.source != source_label {
                        group.source = "Multiple sources".to_owned();
                    }
                    group.leads += 1;
                    group.wins += usize::from(is_won);
                }
                None => groups.push(Attribution {
                    campaign_id: campaign,
                    source: source_label,
                    leads: 1,
                    wins: usize::from(is_won),
                }),
            }
        }
        groups
    };

    let view = |last: bool| -> Result<Vec<Value>, BusinessError> {
        if !can_crm {
            return Ok(Vec::new());
        }
        let mut rows = Vec::new();
        for group in attribute(last) {
            if let Some(wanted) = filters.campaign_id.as_deref()
                && group.campaign_id.as_deref() != Some(wanted)
            {
                continue;
            }
            let cost = group
                .campaign_id
                .as_deref()
                .map(|campaign| cost_map.get(campaign).copied())
                .unwrap_or_default();
            let mut recognized: i128 = 0;
            let mut candidate_ids = Vec::new();
            let mut lead_ids = Vec::new();
            for candidate in &linked_leads {
                let lead_id = candidate.crm_lead_id.as_deref().unwrap_or_default();
                let lead_touches = by_lead.get(lead_id).map(Vec::as_slice).unwrap_or(&[]);
                let touch = if last {
                    lead_touches.last().copied()
                } else {
                    lead_touches.first().copied()
                };
                // The retired view compared the raw touch campaign with the
                // group key, so a lead with no touch never joins the
                // unattributed group even though both keys read as null.
                let relevant = touch.is_some_and(|touch| {
                    touch.campaign_id.as_deref() == group.campaign_id.as_deref()
                });
                if relevant {
                    recognized += i128::from(
                        source
                            .revenue_minor
                            .get(lead_id)
                            .copied()
                            .unwrap_or_default(),
                    );
                    candidate_ids.push(candidate.id.as_str());
                    lead_ids.push(lead_id);
                }
            }
            let roi_reason = if access.present && !access.costs {
                json!("Finance cost history is unavailable under current access.")
            } else if group.campaign_id.is_none() {
                json!("No campaign touch evidence.")
            } else if cost.is_none() {
                json!("No explicitly linked posted Finance cost.")
            } else if cost == Some(0) || cost.is_some_and(|value| value < 0) {
                json!("Posted campaign cost must be greater than zero.")
            } else {
                Value::Null
            };
            let roi = match cost {
                Some(value) if value > 0 && group.campaign_id.is_some() => {
                    json!((recognized as f64 - value as f64) / value as f64)
                }
                _ => Value::Null,
            };
            rows.push(json!({
                "campaignId": group.campaign_id,
                "source": group.source,
                "leads": group.leads,
                "wins": group.wins,
                "costMinor": match cost { Some(value) => report_amount(i128::from(value))?, None => Value::Null },
                "recognizedMinor": report_amount(recognized)?,
                "roi": roi,
                "roiReason": roi_reason,
                "candidateIds": candidate_ids,
                "leadIds": lead_ids,
            }));
        }
        Ok(rows)
    };

    let count =
        |id: &str, label: &str, value: usize, formula: &str, source: &str, drilldown: Vec<&str>| {
            metric(filters, id, label, json!(value), formula, source, drilldown)
        };
    let unattributed_leads: Vec<&MarketingCandidateRow> = if can_crm {
        linked_leads
            .iter()
            .copied()
            .filter(|candidate| {
                by_lead
                    .get(lead_id_of(candidate))
                    .map(Vec::as_slice)
                    .unwrap_or(&[])
                    .iter()
                    .all(|touch| touch_campaign(Some(touch)).is_none())
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(json!({
        "filters": filters,
        "metrics": [
            count("received", "Form submissions", candidates.len(),
                "Distinct candidates received from a form in the selected dates", "marketing_lead_candidates",
                candidates.iter().map(|c| c.id.as_str()).collect()),
            count("pending", "Awaiting review",
                candidates.iter().filter(|c| c.status == "pending").count(),
                "Received candidates still pending review", "marketing_lead_candidates", vec![]),
            count("handed_off", "Handed to CRM", linked.len(),
                "Received candidates with a reviewed CRM lead link", "marketing_lead_candidates",
                linked.iter().map(|c| c.id.as_str()).collect()),
            metric(filters, "qualified", "Qualified in CRM",
                if can_crm { json!(qualified.len()) } else { Value::Null },
                "Distinct handed-off CRM leads with a qualification event by the end date", "crm_case_events",
                qualified.iter().map(|c| lead_id_of(c)).collect()),
            metric(filters, "won", "Confirmed outcome",
                if can_crm { json!(won.len()) } else { Value::Null },
                "Distinct handed-off CRM leads with a confirmed Sales or PMS win", "crm_opportunities",
                won.iter().map(|c| lead_id_of(c)).collect()),
        ],
        "definitions": [
            definition(filters, "firstTouch", "count / minor THB / ratio", "One distinct handed-off lead assigned to its earliest evidence touch; wins are confirmed outcomes, revenue is posted Finance revenue, cost is explicitly linked posted expense, ROI=(revenue-cost)/cost when cost is positive", "marketing_touches + crm_opportunities + finance_journals + marketing_campaign_costs"),
            definition(filters, "lastTouch", "count / minor THB / ratio", "One distinct handed-off lead assigned to its latest evidence touch; wins are confirmed outcomes, revenue is posted Finance revenue, cost is explicitly linked posted expense, ROI=(revenue-cost)/cost when cost is positive", "marketing_touches + crm_opportunities + finance_journals + marketing_campaign_costs"),
            definition(filters, "unattributed", "count", "Distinct handed-off leads without a linked campaign touch", "marketing_touches + marketing_lead_candidates"),
        ],
        "firstTouch": view(false)?,
        "lastTouch": view(true)?,
        "unattributed": if can_crm { json!(unattributed_leads.len()) } else { Value::Null },
        "unattributedCandidateIds": unattributed_leads.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn filters(campaign_id: Option<&str>) -> MarketingAnalyticsFilters {
        MarketingAnalyticsFilters {
            from: "2026-11-01".to_owned(),
            to: "2026-11-30".to_owned(),
            branch_id: None,
            property_id: None,
            campaign_id: campaign_id.map(str::to_owned),
            owner_id: None,
        }
    }

    fn granted() -> MarketingAnalyticsAccess {
        MarketingAnalyticsAccess {
            present: true,
            crm: true,
            costs: true,
        }
    }

    fn fixture() -> MarketingSourceRows {
        let mut revenue = HashMap::new();
        revenue.insert("lead-1".to_owned(), 1500_i64);
        revenue.insert("lead-2".to_owned(), 500_i64);
        MarketingSourceRows {
            leads: vec![
                MarketingLeadRow {
                    id: "lead-1".to_owned(),
                    stage: Some("won".to_owned()),
                },
                MarketingLeadRow {
                    id: "lead-2".to_owned(),
                    stage: Some("open".to_owned()),
                },
                MarketingLeadRow {
                    id: "lead-3".to_owned(),
                    stage: Some("open".to_owned()),
                },
            ],
            candidates: vec![
                MarketingCandidateRow {
                    id: "cand-1".to_owned(),
                    crm_lead_id: Some("lead-1".to_owned()),
                    status: "handed_off".to_owned(),
                    attribution_json: None,
                },
                MarketingCandidateRow {
                    id: "cand-2".to_owned(),
                    crm_lead_id: Some("lead-2".to_owned()),
                    status: "handed_off".to_owned(),
                    attribution_json: None,
                },
                MarketingCandidateRow {
                    id: "cand-3".to_owned(),
                    crm_lead_id: Some("lead-3".to_owned()),
                    status: "handed_off".to_owned(),
                    attribution_json: None,
                },
                MarketingCandidateRow {
                    id: "cand-4".to_owned(),
                    crm_lead_id: None,
                    status: "pending".to_owned(),
                    attribution_json: Some(json!({"campaignId":"camp-1"})),
                },
            ],
            touches: vec![
                MarketingTouchRow {
                    lead_id: "lead-1".to_owned(),
                    campaign_id: Some("camp-1".to_owned()),
                    source_kind: Some("form".to_owned()),
                },
                MarketingTouchRow {
                    lead_id: "lead-1".to_owned(),
                    campaign_id: Some("camp-2".to_owned()),
                    source_kind: Some("staff".to_owned()),
                },
                MarketingTouchRow {
                    lead_id: "lead-2".to_owned(),
                    campaign_id: Some("camp-1".to_owned()),
                    source_kind: Some("form".to_owned()),
                },
            ],
            qualification_lead_ids: vec!["lead-1".to_owned()],
            costs: vec![MarketingCostRow {
                campaign_id: "camp-1".to_owned(),
                amount_minor: 1000,
            }],
            revenue_minor: revenue,
        }
    }

    fn metric_value(report: &Value, id: &str) -> Value {
        report["metrics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|metric| metric["id"] == id)
            .unwrap()["value"]
            .clone()
    }

    #[test]
    fn first_and_last_touch_attribute_the_same_lead_differently() {
        let report = marketing_report(&filters(None), granted(), fixture()).unwrap();
        assert_eq!(metric_value(&report, "received"), json!(4));
        assert_eq!(metric_value(&report, "pending"), json!(1));
        assert_eq!(metric_value(&report, "handed_off"), json!(3));
        assert_eq!(metric_value(&report, "qualified"), json!(1));
        assert_eq!(metric_value(&report, "won"), json!(1));
        assert_eq!(report["unattributed"], json!(1));
        assert_eq!(report["unattributedCandidateIds"], json!(["cand-3"]));

        let first = report["firstTouch"].as_array().unwrap();
        let camp1 = first
            .iter()
            .find(|row| row["campaignId"] == "camp-1")
            .unwrap();
        assert_eq!(camp1["leads"], json!(2));
        assert_eq!(camp1["wins"], json!(1));
        assert_eq!(camp1["source"], json!("form"));
        assert_eq!(camp1["costMinor"], json!(1000));
        assert_eq!(camp1["recognizedMinor"], json!(2000));
        assert_eq!(camp1["roi"], json!(1.0));
        assert_eq!(camp1["roiReason"], Value::Null);
        assert_eq!(camp1["leadIds"], json!(["lead-1", "lead-2"]));

        let last = report["lastTouch"].as_array().unwrap();
        let camp2 = last
            .iter()
            .find(|row| row["campaignId"] == "camp-2")
            .unwrap();
        assert_eq!(camp2["leads"], json!(1));
        assert_eq!(camp2["wins"], json!(1));
        assert_eq!(camp2["costMinor"], Value::Null);
        assert_eq!(camp2["roi"], Value::Null);
        assert_eq!(
            camp2["roiReason"],
            json!("No explicitly linked posted Finance cost.")
        );
        // The no-touch lead groups as unattributed but never joins its rows.
        let unattributed = last.iter().find(|row| row["campaignId"].is_null()).unwrap();
        assert_eq!(unattributed["source"], json!("No evidence"));
        assert_eq!(unattributed["candidateIds"], json!([]));
        assert_eq!(
            unattributed["roiReason"],
            json!("No campaign touch evidence.")
        );
    }

    #[test]
    fn denied_crm_read_nulls_outcomes_and_views() {
        let access = MarketingAnalyticsAccess {
            present: true,
            crm: false,
            costs: true,
        };
        let report = marketing_report(&filters(None), access, fixture()).unwrap();
        assert_eq!(metric_value(&report, "qualified"), Value::Null);
        assert_eq!(metric_value(&report, "won"), Value::Null);
        assert_eq!(report["firstTouch"], json!([]));
        assert_eq!(report["unattributed"], Value::Null);
        assert_eq!(report["unattributedCandidateIds"], json!([]));
    }

    #[test]
    fn denied_costs_explain_the_roi_gap() {
        let access = MarketingAnalyticsAccess {
            present: true,
            crm: true,
            costs: false,
        };
        let mut source = fixture();
        source.costs.clear();
        let report = marketing_report(&filters(None), access, source).unwrap();
        let camp1 = report["firstTouch"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["campaignId"] == "camp-1")
            .unwrap();
        assert_eq!(camp1["costMinor"], Value::Null);
        assert_eq!(
            camp1["roiReason"],
            json!("Finance cost history is unavailable under current access.")
        );
    }

    #[test]
    fn campaign_filter_keeps_linked_leads_but_scopes_unlinked_candidates() {
        let report = marketing_report(&filters(Some("camp-2")), granted(), fixture()).unwrap();
        // Linked candidates survive on lead visibility alone; the unlinked
        // camp-1 candidate drops out, so received falls from 4 to 3.
        assert_eq!(metric_value(&report, "received"), json!(3));
        // No first-touch group carries camp-2, so the view is empty.
        assert_eq!(report["firstTouch"], json!([]));
        let last = report["lastTouch"].as_array().unwrap();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0]["campaignId"], json!("camp-2"));
    }
}
