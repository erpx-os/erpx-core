//! Native statement-commit command for the retained campaign `link-cost`
//! command.
//!
//! Builds the exact `marketing_stmt_6` envelope the native commit port
//! executes: record `campaign-cost-{key}`, operation
//! `marketing.campaign.link-cost`, result `{id, version: 1}`. The request
//! hash is the SHA-256 of the retained TypeScript replay input
//! (`{action, campaignId, journalLineId, evidence}` in schema order), so a
//! native replay of the same key collides exactly like the TS
//! `replayCommand` digest. Session, finance authority and purchase
//! admission stay composition duties; `authority` is the caller's session
//! authority object, stored verbatim in the receipt ledger.
use crate::adapters::native_commit_http::NativeCommitCommand;
use crate::domain::lead_candidate::js_trim;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Owner statement kind for the campaign-cost insert (7 binds).
pub const LINK_COST_KIND: &str = "marketing_stmt_6";
/// Workflow operation recorded on the command receipt.
pub const LINK_COST_OPERATION: &str = "marketing.campaign.link-cost";

/// Normalized link-cost facts (`parse_link_cost` output) plus the resolved
/// Company and reviewer. Evidence is trimmed here as in the TS schema.
pub struct CampaignCostLink<'a> {
    pub company_id: &'a str,
    pub reviewer_id: &'a str,
    pub campaign_id: &'a str,
    pub journal_line_id: &'a str,
    pub evidence: &'a str,
    pub command_key: &'a str,
}

fn request_hash(campaign_id: &str, journal_line_id: &str, evidence: &str) -> String {
    let quoted = |value: &str| serde_json::to_string(value).unwrap_or_default();
    let input = format!(
        "{{\"action\":\"link-cost\",\"campaignId\":{},\"journalLineId\":{},\"evidence\":{}}}",
        quoted(campaign_id),
        quoted(journal_line_id),
        quoted(evidence),
    );
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Build the admitted commit command for one link-cost. `authority` must be
/// the caller's session authority JSON object.
pub fn campaign_cost_link_command(
    link: &CampaignCostLink<'_>,
    now: i64,
    authority: Value,
) -> NativeCommitCommand {
    let evidence = js_trim(link.evidence);
    let id = format!("campaign-cost-{}", link.command_key);
    NativeCommitCommand {
        kind: LINK_COST_KIND.to_owned(),
        values: vec![
            json!(id),
            json!(link.company_id),
            json!(link.campaign_id),
            json!(link.journal_line_id),
            json!(evidence),
            json!(link.reviewer_id),
            json!(now),
        ],
        now,
        operation: LINK_COST_OPERATION.to_owned(),
        record_id: id.clone(),
        request_hash: request_hash(link.campaign_id, link.journal_line_id, evidence),
        result: json!({"id": id, "version": 1}),
        authority,
        statements: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_commit_http::admit;

    fn link() -> CampaignCostLink<'static> {
        CampaignCostLink {
            company_id: "company",
            reviewer_id: "reviewer",
            campaign_id: "campaign-autumn",
            journal_line_id: "journal-1",
            evidence: "  Finance evidence  ",
            command_key: "link-key-1",
        }
    }

    #[test]
    fn builds_the_admitted_cost_link_envelope() {
        let command = campaign_cost_link_command(&link(), 42, json!({"companyId": "company"}));
        assert_eq!(command.kind, "marketing_stmt_6");
        assert_eq!(command.operation, "marketing.campaign.link-cost");
        assert_eq!(command.record_id, "campaign-cost-link-key-1");
        assert_eq!(command.now, 42);
        assert_eq!(
            command.values,
            vec![
                json!("campaign-cost-link-key-1"),
                json!("company"),
                json!("campaign-autumn"),
                json!("journal-1"),
                json!("Finance evidence"),
                json!("reviewer"),
                json!(42),
            ]
        );
        assert_eq!(
            command.result,
            json!({"id": "campaign-cost-link-key-1", "version": 1})
        );
        assert!(admit(&command).is_ok());
    }

    #[test]
    fn hash_is_sha256_of_the_ts_replay_input_and_stable_per_facts() {
        let first = campaign_cost_link_command(&link(), 42, json!({}));
        let replayed = campaign_cost_link_command(&link(), 99, json!({}));
        assert_eq!(first.request_hash, replayed.request_hash);
        assert_eq!(first.request_hash.len(), 64);
        let mut hasher = Sha256::new();
        hasher.update(
            br#"{"action":"link-cost","campaignId":"campaign-autumn","journalLineId":"journal-1","evidence":"Finance evidence"}"#,
        );
        let expected: String = hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        assert_eq!(first.request_hash, expected);

        let mut other = link();
        other.evidence = "Different evidence";
        assert_ne!(
            campaign_cost_link_command(&other, 42, json!({})).request_hash,
            first.request_hash
        );
    }
}
