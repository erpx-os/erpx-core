//! Tick logic for the Executive report events stream.
//!
//! One tick re-reads access for the acting user, re-checks the distribution
//! publisher when the share is a distribution share, then folds the work
//! cache revisions plus report/share versions into the revision hash the
//! SSE frame carries. Composition supplies every fact behind
//! [`ExecutiveEventsPort`]; this layer owns only the sequencing and frame
//! selection, mirroring the retained route tick exactly.
use crate::domain::executive_events::{HEARTBEAT_FRAME, revision_frame, revision_hash};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

/// Retained publisher permission for distribution shares.
pub const DISTRIBUTE_PERMISSION: &str = "executive.data.distribute";

pub type ExecutiveEventsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Opaque acting WorkContext resolved by composition for the whole stream;
/// ticks reuse it verbatim, as the retained handler reuses its actor.
pub struct EventsActor {
    pub work: Value,
}

/// Access facts one tick needs: report/share versions for the hash, and the
/// stored publisher snapshot only for distribution shares (`None` else).
#[derive(Clone, Debug)]
pub struct ReportAccessView {
    pub report_version: i64,
    pub share_version: Option<i64>,
    pub distribution_publisher_json: Option<String>,
}

/// Composition-owned facts behind one events tick.
pub trait ExecutiveEventsPort: Send + Sync {
    /// `reportAccess` for the acting user on this report.
    fn report_access<'a>(
        &'a self,
        actor: &'a EventsActor,
        report_id: &'a str,
    ) -> ExecutiveEventsFuture<'a, ReportAccessView>;
    /// `requireAuthor` over the parsed publisher snapshot with
    /// [`DISTRIBUTE_PERMISSION`].
    fn require_distributor<'a>(
        &'a self,
        actor: &'a EventsActor,
        publisher_json: &'a str,
    ) -> ExecutiveEventsFuture<'a, ()>;
    /// `nativeWorkAll(WP_RD_WORK_CACHE_REVISIONS)` results for the actor.
    fn work_revisions<'a>(&'a self, actor: &'a EventsActor) -> ExecutiveEventsFuture<'a, Value>;
}

/// One settled tick: the exact SSE frame bytes and the new last revision.
#[derive(Debug)]
pub struct Tick {
    pub frame: String,
    pub revision: String,
}

/// Run one retained tick against `last` (the client's `Last-Event-ID` on
/// the first tick, then the previous tick's hash).
pub async fn tick(
    port: &dyn ExecutiveEventsPort,
    actor: &EventsActor,
    report_id: &str,
    last: &str,
) -> Result<Tick, BusinessError> {
    let access = port.report_access(actor, report_id).await?;
    if let Some(publisher_json) = access.distribution_publisher_json.as_deref() {
        port.require_distributor(actor, publisher_json).await?;
    }
    let revisions = port.work_revisions(actor).await?;
    let revision = revision_hash(&revisions, access.report_version, access.share_version);
    let frame = if revision != last {
        revision_frame(&revision)
    } else {
        HEARTBEAT_FRAME.to_owned()
    };
    Ok(Tick { frame, revision })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::executive_events::revision_hash;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        report_version: i64,
        share_version: Option<i64>,
        publisher: Option<String>,
        publisher_calls: Mutex<Vec<String>>,
        fail_publisher: bool,
        fail_revisions: bool,
    }

    impl ExecutiveEventsPort for Fake {
        fn report_access<'a>(
            &'a self,
            _actor: &'a EventsActor,
            _report_id: &'a str,
        ) -> ExecutiveEventsFuture<'a, ReportAccessView> {
            Box::pin(async move {
                Ok(ReportAccessView {
                    report_version: self.report_version,
                    share_version: self.share_version,
                    distribution_publisher_json: self.publisher.clone(),
                })
            })
        }
        fn require_distributor<'a>(
            &'a self,
            _actor: &'a EventsActor,
            publisher_json: &'a str,
        ) -> ExecutiveEventsFuture<'a, ()> {
            Box::pin(async move {
                self.publisher_calls
                    .lock()
                    .unwrap()
                    .push(publisher_json.to_owned());
                if self.fail_publisher {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "FORBIDDEN",
                        "publisher lost distribute",
                    ))
                } else {
                    Ok(())
                }
            })
        }
        fn work_revisions<'a>(
            &'a self,
            _actor: &'a EventsActor,
        ) -> ExecutiveEventsFuture<'a, Value> {
            Box::pin(async move {
                if self.fail_revisions {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "NATIVE_WORK_UNAVAILABLE",
                        "revisions unavailable",
                    ))
                } else {
                    Ok(serde_json::json!([{"r": 1}]))
                }
            })
        }
    }

    fn actor() -> EventsActor {
        EventsActor {
            work: serde_json::json!({"userId": "u1"}),
        }
    }

    #[tokio::test]
    async fn tick_emits_revision_then_heartbeat() {
        let fake = Fake {
            report_version: 2,
            share_version: Some(5),
            ..Fake::default()
        };
        let first = tick(&fake, &actor(), "rep-1", "").await.unwrap();
        let expected = revision_hash(&serde_json::json!([{"r": 1}]), 2, Some(5));
        assert_eq!(first.revision, expected);
        assert_eq!(
            first.frame,
            format!("id: {expected}\nevent: revision\ndata: {{}}\n\n")
        );
        let second = tick(&fake, &actor(), "rep-1", &expected).await.unwrap();
        assert_eq!(second.frame, ": heartbeat\n\n");
        assert!(fake.publisher_calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn distribution_tick_rechecks_publisher() {
        let fake = Fake {
            report_version: 1,
            publisher: Some("{\"userId\":\"owner\"}".into()),
            ..Fake::default()
        };
        tick(&fake, &actor(), "rep-1", "").await.unwrap();
        assert_eq!(
            fake.publisher_calls.lock().unwrap().clone(),
            vec!["{\"userId\":\"owner\"}".to_owned()]
        );
        let denied = Fake {
            publisher: Some("{}".into()),
            fail_publisher: true,
            ..Fake::default()
        };
        let error = tick(&denied, &actor(), "rep-1", "").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        let broken = Fake {
            fail_revisions: true,
            ..Fake::default()
        };
        let error = tick(&broken, &actor(), "rep-1", "").await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}
