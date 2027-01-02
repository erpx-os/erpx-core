use serde_json::Value;

use crate::port::{RecruitError, opt_text, req_int, req_text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proposal {
    pub id: String,
    pub recommendation: String,
    pub score_bps: i64,
    pub evidence: String,
    pub status: String,
    pub submitted_by: Option<String>,
    pub application_id: Option<String>,
    pub version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recommendation {
    Hire,
    Hold,
    Reject,
}

impl Recommendation {
    pub fn wire(self) -> &'static str {
        match self {
            Recommendation::Hire => "hire",
            Recommendation::Hold => "hold",
            Recommendation::Reject => "reject",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProposalAction {
    Accept,
    Reject,
}

impl ProposalAction {
    pub fn wire(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accept-proposal",
            ProposalAction::Reject => "reject-proposal",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            ProposalAction::Accept => "accepted",
            ProposalAction::Reject => "rejected",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposalReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub(crate) fn proposal_of(
    data: &Value,
    application_id: &str,
) -> Result<Option<Proposal>, RecruitError> {
    match data.get("proposal") {
        None | Some(Value::Null) => Ok(None),
        Some(row @ Value::Object(_)) => {
            let application_id_of = opt_text(row, "application_id")?;
            if application_id_of.as_deref() != Some(application_id) {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let recommendation = req_text(row, "recommendation")
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            if !matches!(recommendation.as_str(), "hire" | "hold" | "reject") {
                return Err(RecruitError::Unavailable("malformed proposal".into()));
            }
            let score_bps = req_int(row, "score_bps")
                .filter(|score| (0..=10_000).contains(score))
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            let version = req_int(row, "version")
                .filter(|version| *version >= 1)
                .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?;
            Ok(Some(Proposal {
                id: req_text(row, "id")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                recommendation,
                score_bps,
                evidence: req_text(row, "evidence")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                status: req_text(row, "status")
                    .ok_or_else(|| RecruitError::Unavailable("malformed proposal".into()))?,
                submitted_by: opt_text(row, "submitted_by")?,
                application_id: application_id_of,
                version,
            }))
        }
        Some(_) => Err(RecruitError::Unavailable(
            "malformed application detail".into(),
        )),
    }
}

pub(crate) fn proposal_body(
    application_id: &str,
    application_version: i64,
    recommendation: Recommendation,
    score_bps: i64,
    evidence: &str,
) -> Result<String, RecruitError> {
    if application_id.is_empty() || application_id.chars().count() > 200 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if application_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    if !(0..=10_000).contains(&score_bps) {
        return Err(RecruitError::Invalid(
            "Give a score between 0 and 10000.".into(),
        ));
    }
    let evidence = evidence.trim();
    if !(3..=3000).contains(&evidence.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give interview evidence of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "applicationId": application_id,
        "applicationVersion": application_version,
        "recommendation": recommendation.wire(),
        "scoreBps": score_bps,
        "evidence": evidence,
    })
    .to_string())
}

pub(crate) fn proposal_change_body(
    action: ProposalAction,
    expected_version: i64,
    reason: &str,
) -> Result<String, RecruitError> {
    if expected_version < 1 {
        return Err(RecruitError::Invalid(
            "Refresh the application before continuing.".into(),
        ));
    }
    let reason = reason.trim();
    if !(3..=3000).contains(&reason.chars().count()) {
        return Err(RecruitError::Invalid(
            "Give a reason of at least 3 characters.".into(),
        ));
    }
    Ok(serde_json::json!({
        "action": action.wire(),
        "expectedVersion": expected_version,
        "reason": reason,
    })
    .to_string())
}

pub(crate) fn proposal_receipt_of(data: &Value, id: &str) -> Result<ProposalReceipt, RecruitError> {
    let receipt = ProposalReceipt {
        id: req_text(data, "id")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        status: req_text(data, "status")
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
        version: req_int(data, "version")
            .filter(|version| *version >= 1)
            .ok_or_else(|| RecruitError::Unavailable("malformed proposal receipt".into()))?,
    };
    if receipt.id != id {
        return Err(RecruitError::Unavailable("proposal id mismatch".into()));
    }
    Ok(receipt)
}

pub(crate) fn proposal_create_receipt_of(
    data: &Value,
    key: &str,
) -> Result<ProposalReceipt, RecruitError> {
    let want = format!("talent-proposal-{key}");
    let receipt = proposal_receipt_of(data, &want)?;
    if receipt.status != "submitted" || receipt.version != 1 {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}

pub(crate) fn proposal_review_receipt_of(
    data: &Value,
    proposal_id: &str,
    action: ProposalAction,
    expected_version: i64,
) -> Result<ProposalReceipt, RecruitError> {
    let receipt = proposal_receipt_of(data, proposal_id)?;
    if receipt.status != action.status() || receipt.version != expected_version.saturating_add(1) {
        return Err(RecruitError::Unavailable(
            "malformed proposal receipt".into(),
        ));
    }
    Ok(receipt)
}
