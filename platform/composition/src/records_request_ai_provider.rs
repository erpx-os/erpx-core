//! Composition-owned provider for the native Records `request.ai.prepare` drain.
//!
//! This is the only place in the Rust migration that supplies the Records
//! owner's injected [`RequestAiProvider`]. It is intentionally narrow:
//!
//! - the retained Thai-hotel simulation is respected **only** when every
//!   process-startup selector matches; a partial match fails closed;
//! - a real mode with no HTTP client dependency in composition returns a typed
//!   `AI_TRANSPORT_UNAVAILABLE` business error. No fake success is produced;
//! - every result is run through the Records-owned `validate_result_json`
//!   before it can be written by the drain.
//!
//! The mount (lib.rs) owns the choice of config; this adapter never opens a
//! pool, touches the database, commits or retries.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_records_server::public::request_ai_drain::{
    ClaimedProposal, ProviderFuture, ProviderOutput, RequestAiProvider, RequestSnapshot,
    validate_result_json,
};
use sha2::{Digest, Sha256};

const SIMULATION_MODEL: &str = "thai-hotel-v1-ai-deterministic-v1";
const SIMULATION_SUMMARY: &str =
    "Simulation-only draft based on the saved request. A person must review and confirm it.";
const SIMULATION_SLUG: &str = "riverside-lantern";
const SIMULATION_BROWSER: &str = "thai-hotel-v1";
const SIMULATION_ADAPTER: &str = "deterministic-v1";

fn config_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_CONFIG_UNAVAILABLE",
        "AI is not configured. Continue manually or ask an owner to configure a provider.",
    )
}

fn config_invalid() -> BusinessError {
    BusinessError::invalid(
        "AI_CONFIG_INVALID",
        "The AI simulation configuration is incomplete.",
    )
}

fn transport_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_TRANSPORT_UNAVAILABLE",
        "No native AI HTTP transport is mounted. Add reqwest to platform/composition/Cargo.toml and mount a real transport here.",
    )
}

/// The resolved provider configuration. Only process-startup selectors choose
/// the mode; request data never enables a simulation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RequestAiProviderMode {
    Simulation,
    Real {
        base_url: String,
        api_key: String,
        model: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestAiProviderConfig {
    pub mode: RequestAiProviderMode,
}

impl RequestAiProviderConfig {
    /// Resolve from process env for one registered Holding slug.
    ///
    /// All of `NODE_ENV=development`, `ERPX_ENVIRONMENT=local`,
    /// `ERPX_BROWSER_SIMULATION=thai-hotel-v1`, `holdingSlug=riverside-lantern`
    /// and `ERPX_AI_ADAPTER=deterministic-v1` must match for simulation.
    /// Otherwise a real provider needs `AI_BASE_URL`, `AI_API_KEY` and
    /// `AI_MODEL`; absent or partial configuration fails closed.
    pub fn from_env(holding_slug: &str) -> Result<Self, BusinessError> {
        let node = std::env::var("NODE_ENV").unwrap_or_default();
        let environment = std::env::var("ERPX_ENVIRONMENT").unwrap_or_default();
        let browser = std::env::var("ERPX_BROWSER_SIMULATION").unwrap_or_default();
        let adapter = std::env::var("ERPX_AI_ADAPTER").unwrap_or_default();
        let simulation_shape = node == "development"
            && environment == "local"
            && browser == SIMULATION_BROWSER
            && holding_slug == SIMULATION_SLUG;
        if simulation_shape {
            if adapter != SIMULATION_ADAPTER {
                return Err(config_invalid());
            }
            return Ok(Self {
                mode: RequestAiProviderMode::Simulation,
            });
        }
        let base_url = std::env::var("AI_BASE_URL").unwrap_or_default();
        let api_key = std::env::var("AI_API_KEY").unwrap_or_default();
        let model = std::env::var("AI_MODEL").unwrap_or_default();
        if base_url.is_empty() || api_key.is_empty() || model.is_empty() {
            return Err(config_unavailable());
        }
        Ok(Self {
            mode: RequestAiProviderMode::Real {
                base_url,
                api_key,
                model,
            },
        })
    }

    /// Canonical snapshot string, field-for-field identical to the retained
    /// `JSON.stringify(resolveAiProvider(...).snapshot)`. Queue and status
    /// both call this so a proposal is never staleness-flagged by key order.
    pub fn snapshot_json(&self, company_id: &str) -> Result<String, BusinessError> {
        #[derive(serde::Serialize)]
        #[serde(rename_all = "camelCase")]
        struct Snapshot<'a> {
            company_id: &'a str,
            connection_id: Option<()>,
            revision: u32,
            settings_version: u32,
            model: &'a str,
            kind: &'a str,
            deployment_digest: String,
        }
        let snapshot = match &self.mode {
            RequestAiProviderMode::Simulation => Snapshot {
                company_id,
                connection_id: None,
                revision: 1,
                settings_version: 0,
                model: SIMULATION_MODEL,
                kind: "text",
                deployment_digest: format!("simulation:{SIMULATION_MODEL}"),
            },
            RequestAiProviderMode::Real {
                base_url,
                api_key,
                model,
            } => {
                let digest = hex::encode(Sha256::digest(
                    format!("{base_url}:{model}:{api_key}").as_bytes(),
                ));
                Snapshot {
                    company_id,
                    connection_id: None,
                    revision: 0,
                    settings_version: 0,
                    model,
                    kind: "text",
                    deployment_digest: digest,
                }
            }
        };
        serde_json::to_string(&snapshot).map_err(|_| config_unavailable())
    }
}

/// The composition provider. Simulation is deterministic and bounded; real
/// mode fails closed until an honest HTTP transport is mounted.
pub struct CompositionRequestAiProvider {
    config: RequestAiProviderConfig,
}

impl CompositionRequestAiProvider {
    pub fn new(config: RequestAiProviderConfig) -> Self {
        Self { config }
    }
}

impl RequestAiProvider for CompositionRequestAiProvider {
    fn generate<'a>(
        &'a self,
        proposal: &'a ClaimedProposal,
        _request: &'a RequestSnapshot,
    ) -> ProviderFuture<'a> {
        Box::pin(async move {
            let result_json = match &self.config.mode {
                RequestAiProviderMode::Simulation => {
                    #[derive(serde::Serialize)]
                    struct SimulationResult {
                        title: Option<String>,
                        description: Option<String>,
                        category: Option<String>,
                        summary: &'static str,
                        sources: Vec<&'static str>,
                    }
                    let result = SimulationResult {
                        // The drain snapshot does not carry request text, so the
                        // deterministic double keeps unsupported fields null and
                        // the human-review summary explicit.
                        title: None,
                        description: None,
                        category: None,
                        summary: SIMULATION_SUMMARY,
                        sources: vec!["request"],
                    };
                    serde_json::to_string(&result).map_err(|_| {
                        BusinessError::new(
                            FailureKind::Unavailable,
                            "REQUEST_AI_RESULT_INVALID",
                            "The AI suggestion is unavailable. Continue manually or retry.",
                        )
                    })?
                }
                RequestAiProviderMode::Real { .. } => return Err(transport_unavailable()),
            };
            validate_result_json(&result_json)?;
            let input_tokens = 96_i64.saturating_add(proposal.request_id.len() as i64);
            Ok(ProviderOutput::new(result_json, input_tokens, 48))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proposal() -> ClaimedProposal {
        ClaimedProposal {
            id: "proposal-1".into(),
            company_id: "company".into(),
            request_id: "request-1".into(),
            source_version: 1,
            provider_json: "{}".into(),
            actor_json: "{}".into(),
            attempts: 1,
            lease_token: "lease".into(),
        }
    }

    fn request() -> RequestSnapshot {
        RequestSnapshot {
            id: "request-1".into(),
            company_id: "company".into(),
            version: 1,
            state: "draft".into(),
            requester_user_id: "actor".into(),
            assignee_user_id: None,
        }
    }

    #[tokio::test]
    async fn simulation_mode_returns_a_valid_deterministic_result() {
        let provider = CompositionRequestAiProvider::new(RequestAiProviderConfig {
            mode: RequestAiProviderMode::Simulation,
        });
        let p = proposal();
        let r = request();
        let output = provider.generate(&p, &r).await.expect("simulation succeeds");
        assert!(validate_result_json(&output.result_json).is_ok());
        let value: serde_json::Value = serde_json::from_str(&output.result_json).unwrap();
        assert_eq!(value["summary"], SIMULATION_SUMMARY);
        assert_eq!(value["sources"], serde_json::json!(["request"]));
        assert_eq!(value["title"], serde_json::Value::Null);
        assert!(output.input_tokens >= 0 && output.output_tokens >= 0);
    }

    #[tokio::test]
    async fn real_mode_without_a_transport_is_a_typed_error() {
        let provider = CompositionRequestAiProvider::new(RequestAiProviderConfig {
            mode: RequestAiProviderMode::Real {
                base_url: "https://example.test/v1".into(),
                api_key: "key".into(),
                model: "model".into(),
            },
        });
        let p = proposal();
        let r = request();
        let error = provider
            .generate(&p, &r)
            .await
            .expect_err("real mode must fail closed");
        assert_eq!(error.code, "AI_TRANSPORT_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn result_validation_accepts_the_retained_shape_only() {
        let valid = r#"{"title":"T","description":null,"category":null,"summary":"Do this.","sources":["request"]}"#;
        assert!(validate_result_json(valid).is_ok());
        assert!(validate_result_json(r#"{"title":"T"}"#).is_err());
        assert!(validate_result_json(
            r#"{"title":null,"description":null,"category":null,"summary":"","sources":["request"]}"#
        )
        .is_err());
        assert!(validate_result_json(
            r#"{"title":null,"description":null,"category":null,"summary":"Do this.","sources":[]}"#
        )
        .is_err());
    }

    #[test]
    fn snapshot_json_uses_the_retained_field_order() {
        let config = RequestAiProviderConfig {
            mode: RequestAiProviderMode::Simulation,
        };
        let json = config.snapshot_json("company").unwrap();
        assert_eq!(
            json,
            r#"{"companyId":"company","connectionId":null,"revision":1,"settingsVersion":0,"model":"thai-hotel-v1-ai-deterministic-v1","kind":"text","deploymentDigest":"simulation:thai-hotel-v1-ai-deterministic-v1"}"#
        );
    }
}
