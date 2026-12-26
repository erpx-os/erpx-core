//! Native CRM pipeline HTTP ingress and owner-local router.
pub use crate::adapters::pipeline_http::{
    CrmPipelineHttpBackend, CrmPipelineHttpCloseRequest, CrmPipelineHttpFuture,
    CrmPipelineHttpReadRequest, CrmPipelineHttpResponse, CrmPipelineHttpTarget,
    crm_pipeline_http_router,
};
pub use crate::domain::leads_native::OpportunityChangeInput;

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe;

    impl CrmPipelineHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: CrmPipelineHttpReadRequest<'a>,
        ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
            Box::pin(async move {
                Ok(CrmPipelineHttpResponse {
                    data: serde_json::json!({}),
                    context: serde_json::json!({}),
                })
            })
        }

        fn close<'a>(
            &'a self,
            request: CrmPipelineHttpCloseRequest<'a>,
        ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
            let command: &OpportunityChangeInput = request.command;
            Box::pin(async move {
                Ok(CrmPipelineHttpResponse {
                    data: serde_json::json!({
                        "action": command.action.clone(),
                        "expectedVersion": command.expected_version,
                        "leadVersion": command.lead_version,
                    }),
                    context: serde_json::json!({}),
                })
            })
        }
    }

    #[test]
    fn public_close_surface_names_versioned_input_and_close_port() {
        let input: OpportunityChangeInput = serde_json::from_value(serde_json::json!({
            "action": "lose",
            "expectedVersion": 2,
            "leadVersion": 3,
            "lossReason": "no_response",
            "reason": "No response"
        }))
        .expect("versioned input");
        assert_eq!(input.action, "lose");
        assert_eq!(input.expected_version, 2);
        assert_eq!(input.lead_version, 3);
        assert_eq!(input.loss_reason.as_deref(), Some("no_response"));
        assert_eq!(input.reason, "No response");
        assert!(serde_json::from_value::<OpportunityChangeInput>(serde_json::json!({
            "action": "lose",
            "expectedVersion": 2,
            "leadVersion": 3,
            "lossReason": "no_response",
            "reason": "No response",
            "extra": true
        }))
        .is_err());
        assert!(serde_json::from_value::<OpportunityChangeInput>(serde_json::json!({
            "action": "lose",
            "expectedVersion": 2,
            "lossReason": "no_response",
            "reason": "No response"
        }))
        .is_err());
        assert!(serde_json::from_value::<OpportunityChangeInput>(serde_json::json!({
            "action": "lose",
            "leadVersion": 3,
            "lossReason": "no_response",
            "reason": "No response"
        }))
        .is_err());
        let _close: for<'a> fn(
            &'a Probe,
            CrmPipelineHttpCloseRequest<'a>,
        ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> =
            <Probe as CrmPipelineHttpBackend>::close;
        let _ = std::mem::size_of::<CrmPipelineHttpCloseRequest<'static>>();
    }
}
