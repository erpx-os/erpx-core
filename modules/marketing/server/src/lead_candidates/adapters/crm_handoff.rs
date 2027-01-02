//! CRM lead creation for the Marketing candidate handoff.
//!
//! Composition builds [`CrmLeadHandoffPort`] from the resolved Marketing
//! actor (CRM `LeadActor` plus the selected department) and passes it to
//! the owner handoff use case, which runs it on the caller's connection
//! inside the candidate transaction. The CRM owner creates the lead rows;
//! Marketing never writes CRM tables itself.
use crate::lead_candidates::adapters::lead_candidate_use_cases::{
    MarketingCrmHandoffPort, MarketingLeadRepository, handoff_candidate as handoff_use_case,
};
use crate::lead_candidates::domain::lead_candidate::{
    MarketingCommandReceipt, MarketingCrmLeadRequest, MarketingCrmLeadResult,
    MarketingLeadActionInput, MarketingLeadActor, source_invalid,
};
use erpx_crm_server::public::leads_native::{
    LeadActor, LeadCreateInput, create_lead_on_connection,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

/// Map the exact handoff request onto the CRM create input. Optional
/// account/contact stay unset: the CRM owner creates the unnamed-prospect
/// identity rows for the new lead.
pub fn crm_lead_input(request: &MarketingCrmLeadRequest) -> LeadCreateInput {
    LeadCreateInput {
        branch_id: request.branch_id.clone(),
        title: request.title.clone(),
        contact_name: request.contact_name.clone(),
        contact_detail: request.contact_detail.clone(),
        source: request.source.clone(),
        source_evidence: Some(request.source_evidence.clone()),
        source_kind: Some(request.source_kind.clone()),
        source_id: Some(request.source_id.clone()),
        campaign_id: request.campaign_id.clone(),
        account_id: None,
        contact_id: None,
        brief: request.brief.clone(),
        due_date: request.due_date.clone(),
    }
}

/// [`MarketingCrmHandoffPort`] bound to one resolved actor. Composition
/// constructs it per handoff command; the port itself mints no session,
/// scope or authority.
pub struct CrmLeadHandoffPort {
    pub actor: LeadActor,
    pub department_id: Option<String>,
}

impl MarketingCrmHandoffPort for CrmLeadHandoffPort {
    fn create_lead<'a>(
        &'a mut self,
        c: &'a mut PgConnection,
        request: &'a MarketingCrmLeadRequest,
        command_key: &'a str,
        now: i64,
    ) -> PgWorkFuture<'a, MarketingCrmLeadResult, BusinessError> {
        Box::pin(async move {
            let input = crm_lead_input(request);
            let receipt = create_lead_on_connection(
                &self.actor,
                command_key,
                &input,
                self.department_id.as_deref(),
                c,
                now,
            )
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(business) => PgTransactionError::Business(business),
                PgTransactionError::Persistence(_) => {
                    PgTransactionError::Business(source_invalid())
                }
            })?;
            Ok(MarketingCrmLeadResult {
                lead_id: receipt.id,
            })
        })
    }
}

/// Run the owner handoff use case on the caller's connection with
/// the CRM lead port bound from the resolved CRM actor. Composition
/// owns session/purchase admission around this call; without a CRM
/// actor no handoff is attempted, keeping the command fail-closed.
#[allow(clippy::too_many_arguments)]
pub async fn handoff_candidate_on_connection<R: MarketingLeadRepository + ?Sized>(
    actor: &MarketingLeadActor,
    candidate_id: &str,
    input: &MarketingLeadActionInput,
    key: &str,
    repository: &mut R,
    crm_actor: LeadActor,
    department_id: Option<String>,
    c: &mut PgConnection,
    now: TimestampMillis,
) -> Result<MarketingCommandReceipt, PgTransactionError<BusinessError>> {
    let mut crm = CrmLeadHandoffPort {
        actor: crm_actor,
        department_id,
    };
    handoff_use_case(
        actor,
        candidate_id,
        input,
        key,
        repository,
        &mut crm,
        c,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> MarketingCrmLeadRequest {
        MarketingCrmLeadRequest {
            branch_id: "branch".into(),
            title: "Marketing lead · Contact".into(),
            contact_name: "Contact".into(),
            contact_detail: "channel".into(),
            source: "Marketing form form-1; campaign AUTUMN; source web".into(),
            source_evidence: "Reviewed candidate candidate-1 from form form-1 version 1".into(),
            source_kind: "form".into(),
            source_id: "candidate-1".into(),
            campaign_id: Some("campaign-autumn".into()),
            brief: "Brief".into(),
            due_date: "2026-11-20".into(),
        }
    }

    #[test]
    fn maps_every_request_fact_without_account_or_contact() {
        let input = crm_lead_input(&request());
        assert_eq!(input.branch_id, "branch");
        assert_eq!(input.title, "Marketing lead · Contact");
        assert_eq!(input.contact_name, "Contact");
        assert_eq!(input.contact_detail, "channel");
        assert_eq!(
            input.source,
            "Marketing form form-1; campaign AUTUMN; source web"
        );
        assert_eq!(
            input.source_evidence.as_deref(),
            Some("Reviewed candidate candidate-1 from form form-1 version 1")
        );
        assert_eq!(input.source_kind.as_deref(), Some("form"));
        assert_eq!(input.source_id.as_deref(), Some("candidate-1"));
        assert_eq!(input.campaign_id.as_deref(), Some("campaign-autumn"));
        assert_eq!(input.account_id, None);
        assert_eq!(input.contact_id, None);
        assert_eq!(input.brief, "Brief");
        assert_eq!(input.due_date, "2026-11-20");
    }

    #[test]
    fn absent_campaign_stays_absent() {
        let mut request = request();
        request.campaign_id = None;
        assert_eq!(crm_lead_input(&request).campaign_id, None);
    }
}
