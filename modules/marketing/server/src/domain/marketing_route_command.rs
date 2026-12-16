//! Pure classification for the exact-path `POST /marketing` dispatch.
//!
//! Mirrors the retained TypeScript route exactly: the native attempts
//! (candidate engagement, campaign create, asset review/create, candidate
//! create) run first, then the retained fallbacks (campaign link-cost,
//! candidate CRM handoff, the remaining string-`id` changes and creates).
//! Bodies are stripped to the exact sub-path wire shapes so the owning
//! sub-path parsers revalidate them unchanged. Link-cost and handoff stay
//! composition ports on the lead-command backend. No transport, session
//! or SQL lives here.
use super::lead_candidate::invalid;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

/// One classified exact-path Marketing command. Bodies are already
/// stripped to their sub-path shapes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MarketingRouteCommand<'a> {
    RecordEngagement { candidate_id: &'a str, body: Value },
    CampaignCreate { body: Value },
    CampaignLinkCost { body: Value },
    AssetCreate { body: Value },
    AssetReview { asset_id: &'a str, body: Value },
    CandidateCreate { body: Value },
    CandidateHandoff { candidate_id: &'a str, body: Value },
}

const ASSET_REVIEW_ACTIONS: [&str; 3] = ["activate", "reject", "retire"];
const CANDIDATE_CREATE_KEYS: [&str; 8] = [
    "formId",
    "formVersion",
    "branchId",
    "contactName",
    "contactDetail",
    "consentEvidence",
    "attribution",
    "brief",
];

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_COMMAND_REQUEST_INVALID",
        "Use one bounded Marketing command.",
    )
}

fn asset_invalid() -> BusinessError {
    invalid(
        "MARKETING_ASSET_INPUT_INVALID",
        "Review the Marketing asset profile.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn copy_keys(input: &Map<String, Value>, keys: &[&str]) -> Value {
    let mut body = Map::new();
    for key in keys {
        if let Some(value) = input.get(*key) {
            body.insert((*key).to_owned(), value.clone());
        }
    }
    Value::Object(body)
}

fn engagement_body(input: &Map<String, Value>) -> Value {
    let mut body = copy_keys(
        input,
        &["expectedVersion", "eventType", "channel", "reason"],
    );
    if let Value::Object(map) = &mut body {
        map.insert("action".into(), Value::String("record-engagement".into()));
    }
    body
}

fn handoff_body(input: &Map<String, Value>) -> Value {
    let mut body = copy_keys(input, &["expectedVersion", "reason", "dueDate"]);
    if let Value::Object(map) = &mut body {
        map.insert("action".into(), Value::String("handoff".into()));
    }
    body
}

fn asset_create(
    input: &Map<String, Value>,
) -> Result<MarketingRouteCommand<'static>, BusinessError> {
    if !input.get("configuration").is_some_and(Value::is_object)
        || !input.get("preview").is_some_and(Value::is_object)
    {
        return Err(asset_invalid());
    }
    Ok(MarketingRouteCommand::AssetCreate {
        body: copy_keys(input, &["kind", "name", "configuration", "preview"]),
    })
}

/// Classify one decoded exact-path body. The retained route objectifies
/// non-objects to `{}`, which falls through to the candidate-create
/// fallback and fails there; mirror that by classifying against an
/// empty object.
pub fn marketing_route_command(input: &Value) -> Result<MarketingRouteCommand<'_>, BusinessError> {
    let Some(input) = input.as_object() else {
        return Ok(MarketingRouteCommand::CandidateCreate {
            body: Value::Object(Map::new()),
        });
    };
    let entity = input.get("entity").and_then(Value::as_str);
    let action = input.get("action").and_then(Value::as_str);
    let id = input.get("id").and_then(Value::as_str);
    // Native attempts, in retained-route order.
    if entity == Some("candidate") && action == Some("record-engagement") {
        if let Some(candidate_id) = id {
            return Ok(MarketingRouteCommand::RecordEngagement {
                candidate_id,
                body: engagement_body(input),
            });
        }
    }
    if entity == Some("campaign") && action == Some("create") {
        return Ok(MarketingRouteCommand::CampaignCreate {
            body: copy_keys(input, &["code", "name"]),
        });
    }
    if entity == Some("asset") && ASSET_REVIEW_ACTIONS.contains(&action.unwrap_or("")) {
        if let Some(asset_id) = id {
            return Ok(MarketingRouteCommand::AssetReview {
                asset_id,
                body: copy_keys(input, &["action", "expectedVersion", "reason"]),
            });
        }
    }
    if asset_create_attempt(entity, action, id) {
        return asset_create(input);
    }
    if entity == Some("candidate") && id.is_none() {
        return Ok(MarketingRouteCommand::CandidateCreate {
            body: copy_keys(input, &CANDIDATE_CREATE_KEYS),
        });
    }
    // Retained fallbacks.
    if entity == Some("campaign") {
        return match action {
            Some("link-cost") => Ok(MarketingRouteCommand::CampaignLinkCost {
                body: copy_keys(input, &["campaignId", "journalLineId", "evidence"]),
            }),
            _ => Err(malformed()),
        };
    }
    if let Some(id) = id {
        return match action {
            Some("activate" | "reject" | "retire") => {
                if entity == Some("asset") {
                    Ok(MarketingRouteCommand::AssetReview {
                        asset_id: id,
                        body: copy_keys(input, &["action", "expectedVersion", "reason"]),
                    })
                } else {
                    Err(conflict(
                        "INVALID_MARKETING_TRANSITION",
                        "Only a pending candidate can enter CRM.",
                    ))
                }
            }
            Some("record-engagement") => {
                if entity == Some("asset") {
                    Err(conflict(
                        "CONFLICT",
                        "Asset changed or transition is invalid.",
                    ))
                } else {
                    Ok(MarketingRouteCommand::RecordEngagement {
                        candidate_id: id,
                        body: engagement_body(input),
                    })
                }
            }
            Some("handoff") => {
                if entity == Some("asset") {
                    Err(conflict(
                        "CONFLICT",
                        "Asset changed or transition is invalid.",
                    ))
                } else {
                    Ok(MarketingRouteCommand::CandidateHandoff {
                        candidate_id: id,
                        body: handoff_body(input),
                    })
                }
            }
            _ => Err(malformed()),
        };
    }
    if entity == Some("asset") {
        return asset_create(input);
    }
    Ok(MarketingRouteCommand::CandidateCreate {
        body: copy_keys(input, &CANDIDATE_CREATE_KEYS),
    })
}

fn asset_create_attempt(entity: Option<&str>, action: Option<&str>, id: Option<&str>) -> bool {
    entity == Some("asset") && id.is_none() && matches!(action, None | Some("create"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn native_attempts_strip_to_subpath_bodies() {
        let engagement = json!({
            "entity":"candidate","id":"candidate-1","action":"record-engagement",
            "expectedVersion":2,"eventType":"email-open","channel":"email",
            "reason":"Opened the follow-up","dueDate":"2026-03-01"
        });
        assert_eq!(
            marketing_route_command(&engagement),
            Ok(MarketingRouteCommand::RecordEngagement {
                candidate_id: "candidate-1",
                body: json!({
                    "action":"record-engagement","expectedVersion":2,
                    "eventType":"email-open","channel":"email",
                    "reason":"Opened the follow-up"
                }),
            })
        );
        let campaign = json!({
            "entity":"campaign","action":"create","code":"SPRING26",
            "name":"Spring campaign"
        });
        assert_eq!(
            marketing_route_command(&campaign),
            Ok(MarketingRouteCommand::CampaignCreate {
                body: json!({"code":"SPRING26","name":"Spring campaign"}),
            })
        );
        let review = json!({
            "entity":"asset","id":"asset-1","action":"activate",
            "expectedVersion":1,"reason":"Approved profile"
        });
        assert_eq!(
            marketing_route_command(&review),
            Ok(MarketingRouteCommand::AssetReview {
                asset_id: "asset-1",
                body: json!({
                    "action":"activate","expectedVersion":1,
                    "reason":"Approved profile"
                }),
            })
        );
        let asset = json!({
            "entity":"asset","kind":"form","name":"Spring form",
            "configuration":{"consentRequired":true},"preview":{}
        });
        assert_eq!(
            marketing_route_command(&asset),
            Ok(MarketingRouteCommand::AssetCreate {
                body: json!({
                    "kind":"form","name":"Spring form",
                    "configuration":{"consentRequired":true},"preview":{}
                }),
            })
        );
        let candidate = json!({
            "entity":"candidate","formId":"form-1","formVersion":1,
            "branchId":"branch-1","contactName":"Ada","contactDetail":"ada@example.com",
            "consentEvidence":"Signed consent","attribution":{"source":"spring"},
            "brief":"Needs follow-up"
        });
        let routed = marketing_route_command(&candidate).unwrap();
        assert!(
            matches!(routed, MarketingRouteCommand::CandidateCreate { .. }),
            "{routed:?}"
        );
    }

    #[test]
    fn asset_create_requires_configuration_and_preview_objects() {
        let missing = json!({
            "entity":"asset","kind":"form","name":"Spring form","configuration":{}
        });
        assert_eq!(
            marketing_route_command(&missing).unwrap_err().code,
            "MARKETING_ASSET_INPUT_INVALID"
        );
        let retained = json!({
            "entity":"asset","action":"activate","kind":"form","name":"Spring form",
            "configuration":{},"preview":{}
        });
        assert!(matches!(
            marketing_route_command(&retained),
            Ok(MarketingRouteCommand::AssetCreate { .. })
        ));
    }

    #[test]
    fn retained_campaign_link_cost_and_unknown_action() {
        let link = json!({
            "entity":"campaign","action":"link-cost","campaignId":"campaign-1",
            "journalLineId":"journal-1","evidence":"Spring spend"
        });
        assert_eq!(
            marketing_route_command(&link),
            Ok(MarketingRouteCommand::CampaignLinkCost {
                body: json!({
                    "campaignId":"campaign-1","journalLineId":"journal-1",
                    "evidence":"Spring spend"
                }),
            })
        );
        let unknown = json!({"entity":"campaign","action":"archive","campaignId":"campaign-1"});
        assert_eq!(
            marketing_route_command(&unknown).unwrap_err().code,
            "MARKETING_COMMAND_REQUEST_INVALID"
        );
    }

    #[test]
    fn retained_string_id_handoff_and_wrong_kind_conflicts() {
        let handoff = json!({
            "entity":"candidate","id":"candidate-1","action":"handoff",
            "expectedVersion":1,"reason":"Consent reviewed","dueDate":"2026-03-08"
        });
        assert_eq!(
            marketing_route_command(&handoff),
            Ok(MarketingRouteCommand::CandidateHandoff {
                candidate_id: "candidate-1",
                body: json!({
                    "action":"handoff","expectedVersion":1,
                    "reason":"Consent reviewed","dueDate":"2026-03-08"
                }),
            })
        );
        let quirk = json!({
            "entity":"other","id":"candidate-1","action":"record-engagement",
            "expectedVersion":1,"eventType":"call","channel":"phone",
            "reason":"Called the lead"
        });
        assert!(matches!(
            marketing_route_command(&quirk),
            Ok(MarketingRouteCommand::RecordEngagement { .. })
        ));
        let asset_handoff = json!({
            "entity":"asset","id":"asset-1","action":"handoff",
            "expectedVersion":1,"reason":"Wrong kind"
        });
        let error = marketing_route_command(&asset_handoff).unwrap_err();
        assert_eq!(error.code, "CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
        let candidate_activate = json!({
            "entity":"candidate","id":"candidate-1","action":"activate",
            "expectedVersion":1,"reason":"Wrong kind"
        });
        assert_eq!(
            marketing_route_command(&candidate_activate)
                .unwrap_err()
                .code,
            "INVALID_MARKETING_TRANSITION"
        );
    }

    #[test]
    fn non_object_falls_through_to_candidate_create() {
        let input = json!([]);
        let routed = marketing_route_command(&input).unwrap();
        assert_eq!(
            routed,
            MarketingRouteCommand::CandidateCreate { body: json!({}) }
        );
    }
}
