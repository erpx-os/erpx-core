//! Orchestration for `POST .../executive/ezze-demo`: read the verified
//! metrics envelope from the native lower, then the verified narrative
//! envelope, returning the retained `{metrics, narrative}` payload.
//!
//! Composition supplies the two envelope calls behind
//! [`ExecutiveEzzeReads`] (the already-native `ezze-demo/metrics` and
//! `ezze-demo/narrative` reads); this layer owns envelope verification and
//! payload parsing, mirroring `nativeEzzeMetrics`/`nativeEzzeNarrative`.
use crate::domain::executive_ezze::{
    CODE_REQUEST_INVALID, EzzeActor, EzzeMetrics, EzzeNarrative, narrative_request_valid,
    parse_metrics, parse_narrative, verified_data,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type ExecutiveEzzeFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The two native envelope reads the wrapper composes. A lower failure
/// carries the lower's error code (the retained route forwards
/// `body.error.code`); a body without a code is the lower's
/// `NATIVE_EXECUTIVE_READS_UNAVAILABLE` equivalent.
pub trait ExecutiveEzzeReads: Send + Sync {
    fn metrics_envelope<'a>(&'a self, actor: &'a EzzeActor) -> ExecutiveEzzeFuture<'a, Value>;
    fn narrative_envelope<'a>(
        &'a self,
        actor: &'a EzzeActor,
        metrics: &'a EzzeMetrics,
    ) -> ExecutiveEzzeFuture<'a, Value>;
}

/// Settled demo payload: verified metrics plus the narrative union.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EzzeDemo {
    pub metrics: EzzeMetrics,
    pub narrative: EzzeNarrative,
}

/// Wrapper failure: a lower error, or a retained validation code
/// (`WORK_CONTEXT_CHANGED`, `..._RESPONSE_INVALID`, `..._REQUEST_INVALID`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EzzeFailure {
    Lower(BusinessError),
    Invalid(&'static str),
}

impl From<&'static str> for EzzeFailure {
    fn from(code: &'static str) -> Self {
        EzzeFailure::Invalid(code)
    }
}

impl From<BusinessError> for EzzeFailure {
    fn from(error: BusinessError) -> Self {
        EzzeFailure::Lower(error)
    }
}

/// Run the retained wrapper sequence against `now_ms` (expiry check).
pub async fn execute_ezze_demo(
    reads: &dyn ExecutiveEzzeReads,
    actor: &EzzeActor,
    now_ms: i64,
) -> Result<EzzeDemo, EzzeFailure> {
    let envelope = reads.metrics_envelope(actor).await?;
    let metrics = parse_metrics(verified_data(actor, &envelope, now_ms)?)?;
    if !narrative_request_valid(&metrics) {
        return Err(EzzeFailure::Invalid(CODE_REQUEST_INVALID));
    }
    let envelope = reads.narrative_envelope(actor, &metrics).await?;
    let narrative = parse_narrative(verified_data(actor, &envelope, now_ms)?)?;
    Ok(EzzeDemo { metrics, narrative })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::executive_ezze::{EzzeActor, expected_context};
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::sync::Mutex;

    fn actor() -> EzzeActor {
        EzzeActor {
            holding_id: "h004".into(),
            user_id: "usr_ezze_owner".into(),
            company_id: "ezze-co".into(),
            branch_id: Some("ezze-main".into()),
            department_id: None,
            scope_kind: "branch".into(),
            branch_slug: Some("main".into()),
            department_slug: None,
            assignment_id: "asg-1".into(),
            assignment_version: 7,
            revision: 11,
            role: "holding_owner".into(),
            assignment_scope: Some("branch".into()),
            modules: vec!["pos".into()],
            permissions: vec!["pos.read".into()],
            iam_present: true,
        }
    }

    fn envelope(actor: &EzzeActor, data: Value) -> Value {
        let mut context = expected_context(actor);
        context.insert("modules".into(), json!(actor.modules));
        context.insert("permissions".into(), json!(actor.permissions));
        context.insert("expiresAt".into(), json!(10_000));
        json!({ "data": data, "context": context })
    }

    fn metrics_data() -> Value {
        json!({
            "salesCount": 3, "salesMinor": 1500, "staffCount": 4,
            "receivableCount": 1, "receivableMinor": 900, "payableCount": 2,
            "payableMinor": 300, "updatedAt": 123,
        })
    }

    #[derive(Default)]
    struct Fake {
        context_company: Option<String>,
        lower_error: Option<BusinessError>,
        seen_metrics: Mutex<Option<EzzeMetrics>>,
    }

    impl ExecutiveEzzeReads for Fake {
        fn metrics_envelope<'a>(&'a self, actor: &'a EzzeActor) -> ExecutiveEzzeFuture<'a, Value> {
            Box::pin(async move {
                if let Some(error) = &self.lower_error {
                    return Err(error.clone());
                }
                let mut body = envelope(actor, metrics_data());
                if let Some(company) = &self.context_company {
                    body["context"]["companyId"] = json!(company);
                }
                Ok(body)
            })
        }
        fn narrative_envelope<'a>(
            &'a self,
            actor: &'a EzzeActor,
            metrics: &'a EzzeMetrics,
        ) -> ExecutiveEzzeFuture<'a, Value> {
            Box::pin(async move {
                *self.seen_metrics.lock().unwrap() = Some(*metrics);
                Ok(envelope(
                    actor,
                    json!({"status": "generated", "content": "Busy lunch."}),
                ))
            })
        }
    }

    #[tokio::test]
    async fn execute_composes_verified_metrics_into_narrative() {
        let fake = Fake::default();
        let demo = execute_ezze_demo(&fake, &actor(), 1_000).await.unwrap();
        assert_eq!(demo.metrics.sales_count, 3);
        assert_eq!(
            demo.narrative,
            EzzeNarrative::Generated {
                content: "Busy lunch.".into()
            }
        );
        assert_eq!(*fake.seen_metrics.lock().unwrap(), Some(demo.metrics));
    }

    #[tokio::test]
    async fn execute_surfaces_context_change_and_lower_errors() {
        let changed = Fake {
            context_company: Some("other-co".into()),
            ..Fake::default()
        };
        assert_eq!(
            execute_ezze_demo(&changed, &actor(), 1_000)
                .await
                .unwrap_err(),
            EzzeFailure::Invalid("WORK_CONTEXT_CHANGED")
        );
        let denied = Fake {
            lower_error: Some(BusinessError::new(
                FailureKind::Forbidden,
                "EZZE_DEMO_ACCESS_REQUIRED",
                "Ezze demo access is required.",
            )),
            ..Fake::default()
        };
        match execute_ezze_demo(&denied, &actor(), 1_000).await {
            Err(EzzeFailure::Lower(error)) => {
                assert_eq!(error.code, "EZZE_DEMO_ACCESS_REQUIRED")
            }
            other => panic!("expected lower failure, got {other:?}"),
        }
    }
}
