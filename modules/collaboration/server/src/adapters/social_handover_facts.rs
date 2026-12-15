//! Handover-view facts port for `GET /feed/handovers` and the public
//! `GET /handover`.
//!
//! Sequencing mirrors the retained TypeScript `handoverView`
//! (`modules/operations/server/src/application/handover.ts`): load the
//! signed actor's work snapshot, then daily-plan planned ids, staff
//! directory and PMS recipients, resolve staff-task versions in one
//! owner read and each PMS item's readable source version in order
//! (a 404 drops only that item). [`handover_view_facts`] assembles
//! [`HandoverViewFacts`]; [`crate::adapters::handover_view::project`]
//! remains the only projection.
//!
//! Collaboration owns two of the reads and provides them here: staff
//! versions via [`read_handover_versions`] on a pooled connection, and
//! planned ids from `staff_daily_plans` (the exact
//! [`DAILY_PLAN_READ_SQL`] owner read) resolved against the snapshot.
//! Snapshot, staff directory and PMS facts stay composition ports
//! ([`SocialHandoverFactsSource`]): this crate never invents visibility
//! from other owners' tables (the `daily_plan_pg` boundary).
//! [`SocialHandoverBackend`] wraps any bound backend and overrides
//! `handover_view` through this port, so a wrapped backend no longer
//! answers the trait-default 503.

use super::{
    SocialCommentsData, SocialHttpBackend, SocialHttpCommandRequest, SocialHttpCommentsRequest,
    SocialHttpFuture, SocialHttpHandoverViewRequest, SocialHttpPageRequest,
    SocialHttpPostDetailRequest, SocialHttpReadReply, SocialHttpReadRequest,
    SocialHttpRevisionsRequest, SocialHttpSourceEntryRequest, SocialHttpStoriesRequest,
    SocialPageData, SocialSourceEntryData,
};
use crate::adapters::handover_view::{
    HandoverPerson, HandoverSnapshotItem, HandoverStaffPerson, HandoverViewFacts, bangkok_today,
    read_handover_versions,
};
use crate::adapters::http_ingress::{request_invalid, unique_header};
use crate::domain::daily_plan::DAILY_PLAN_READ_SQL;
use crate::domain::social::Receipt;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row as _;
use std::{future::Future, pin::Pin, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

pub type HandoverFactsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The signed actor scope the retained application reads. Branch and
/// department are optional exactly as on `WorkContext`.
#[derive(Clone, Debug)]
pub struct HandoverActor {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

impl HandoverActor {
    fn validate(&self) -> Result<(), BusinessError> {
        let scopes_valid = [&self.branch_id, &self.department_id]
            .into_iter()
            .flatten()
            .all(|scope| valid_id(scope));
        if !valid_id(&self.company_id) || !valid_id(&self.user_id) || !scopes_valid {
            return Err(BusinessError::invalid(
                "SOCIAL_HANDOVER_ACTOR_INVALID",
                "Use the current authorized workspace.",
            ));
        }
        Ok(())
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SOCIAL_HANDOVER_VIEW_UNAVAILABLE",
        "The native handover view could not be read.",
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Gateway-attested actor headers, mirroring `daily_plan_actor`: the
/// gateway forwards the signed Company/user context plus the selected
/// workspace branch/department. Composition may instead call
/// [`handover_view_facts`] with its resolved actor.
pub fn handover_actor(headers: &HeaderMap) -> Result<HandoverActor, BusinessError> {
    let company_id = unique_header(headers, CONTEXT_COMPANY)?
        .filter(|v| !v.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|v| !v.is_empty())
        .ok_or_else(request_invalid)?
        .to_owned();
    Ok(HandoverActor {
        company_id,
        user_id,
        branch_id: unique_header(headers, CONTEXT_BRANCH)?
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
        department_id: unique_header(headers, CONTEXT_DEPARTMENT)?
            .filter(|v| !v.is_empty())
            .map(str::to_owned),
    })
}

/// Composition facts port: the authorized work snapshot, the staff
/// directory, PMS recipients and per-item PMS source versions. The
/// owner never mints a permission, snapshot row or recipient.
pub trait SocialHandoverFactsSource: Send + Sync {
    /// `(items, unavailable_sources)` of the signed actor's snapshot.
    /// `host`/`headers` are the gateway-attested request facts the
    /// composition implementor resolves authority from (signed proof +
    /// workspace selectors); the actor alone carries no proof.
    fn snapshot<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a HandoverActor,
        now_ms: i64,
    ) -> HandoverFactsFuture<'a, (Vec<HandoverSnapshotItem>, Vec<String>)>;

    /// Staff-task ids in the actor's daily plan for `date`, resolved
    /// against the snapshot exactly as the retained `readDailyPlan`.
    fn planned_task_ids<'a>(
        &'a self,
        actor: &'a HandoverActor,
        date: &'a str,
        snapshot: &'a [HandoverSnapshotItem],
    ) -> HandoverFactsFuture<'a, Vec<String>>;

    /// Every staff-directory person in the company (`staffPeople`).
    fn staff_people<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> HandoverFactsFuture<'a, Vec<HandoverStaffPerson>>;

    /// PMS source recipients for the actor (`pmsSourceRecipients`).
    fn pms_recipients<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> HandoverFactsFuture<'a, Vec<HandoverPerson>>;

    /// Readable PMS source version for one snapshot item. `Ok(None)`
    /// (or a `NotFound` error) is the retained 404 skip; any other
    /// failure propagates.
    fn pms_source_version<'a>(
        &'a self,
        host: &'a str,
        headers: &'a HeaderMap,
        actor: &'a HandoverActor,
        id: &'a str,
    ) -> HandoverFactsFuture<'a, Option<i64>>;
}

/// Owner reader for staff-task versions (`readHandoverViewVersions`).
pub trait SocialHandoverVersionsSource: Send + Sync {
    fn versions<'a>(
        &'a self,
        company: &'a str,
        ids: &'a [String],
    ) -> HandoverFactsFuture<'a, Vec<(String, i64)>>;
}

/// Postgres-backed staff versions on a pooled connection, using the
/// collaboration owner read in `handover_view`.
pub struct PgSocialHandoverVersions {
    pool: DatabasePool,
}

impl PgSocialHandoverVersions {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SocialHandoverVersionsSource for PgSocialHandoverVersions {
    fn versions<'a>(
        &'a self,
        company: &'a str,
        ids: &'a [String],
    ) -> HandoverFactsFuture<'a, Vec<(String, i64)>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let ids = ids.to_vec();
        Box::pin(async move {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
            read_handover_versions(&mut connection, &company, &ids)
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

/// Resolve a stored `staff_daily_plans.items_json` against the current
/// snapshot: staff-task references only, first occurrence wins. The
/// snapshot item carries no plan variant, so resolution keys on
/// `(type, id)`; the retained projection consumes planned ids only.
pub fn planned_ids_from_plan(
    items_json: &str,
    snapshot: &[HandoverSnapshotItem],
) -> Result<Vec<String>, BusinessError> {
    let stored: Vec<serde_json::Value> =
        serde_json::from_str(items_json).map_err(|_| unavailable())?;
    let mut planned: Vec<String> = Vec::new();
    for raw in &stored {
        let Some(item_type) = raw.get("type").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(id) = raw.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if item_type != "staff_task" || planned.iter().any(|seen| seen == id) {
            continue;
        }
        if snapshot
            .iter()
            .any(|item| item.item_type == "staff_task" && item.id == id)
        {
            planned.push(id.to_owned());
        }
    }
    Ok(planned)
}

/// Planned staff-task ids for `actor` on `date` from the exact owner
/// daily-plan read, resolved against `snapshot`.
pub async fn read_planned_ids(
    pool: &DatabasePool,
    actor: &HandoverActor,
    date: &str,
    snapshot: &[HandoverSnapshotItem],
) -> Result<Vec<String>, BusinessError> {
    let row = sqlx::query(DAILY_PLAN_READ_SQL)
        .bind(&actor.company_id)
        .bind(&actor.user_id)
        .bind(date)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match row {
        None => Ok(Vec::new()),
        Some(r) => {
            let items_json = r
                .try_get::<Option<String>, _>("items_json")
                .ok()
                .flatten()
                .unwrap_or_else(|| "[]".into());
            planned_ids_from_plan(&items_json, snapshot)
        }
    }
}

/// Assemble one [`HandoverViewFacts`] in the retained order: validate
/// the actor, load the snapshot, then planned ids, staff directory
/// and PMS recipients, resolve staff versions in one read and each
/// PMS item's version in snapshot order (404 skips only that item).
pub async fn handover_view_facts(
    source: &dyn SocialHandoverFactsSource,
    versions: &dyn SocialHandoverVersionsSource,
    host: &str,
    headers: &HeaderMap,
    actor: &HandoverActor,
    now_ms: i64,
) -> Result<HandoverViewFacts, BusinessError> {
    actor.validate()?;
    let date = bangkok_today(now_ms);
    let (snapshot, unavailable_sources) = source.snapshot(host, headers, actor, now_ms).await?;
    let planned_ids = source.planned_task_ids(actor, &date, &snapshot).await?;
    let staff_people = source.staff_people(actor).await?;
    let pms_people = source.pms_recipients(actor).await?;

    let task_ids: Vec<String> = snapshot
        .iter()
        .filter(|item| {
            item.item_type == "staff_task" && item.status != "cancelled" && item.status != "draft"
        })
        .map(|item| item.id.clone())
        .collect();
    let mut resolved = versions.versions(&actor.company_id, &task_ids).await?;
    for item in snapshot.iter().filter(|item| {
        item.item_type == "pms" && item.status != "cancelled" && item.status != "draft"
    }) {
        match source
            .pms_source_version(host, headers, actor, &item.id)
            .await
        {
            Ok(Some(version)) => resolved.push((item.id.clone(), version)),
            Ok(None) => {}
            Err(error) if error.kind == FailureKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }

    Ok(HandoverViewFacts {
        company_id: actor.company_id.clone(),
        user_id: actor.user_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        now_ms,
        snapshot,
        planned_ids,
        versions: resolved,
        staff_people,
        pms_people,
        unavailable_sources,
    })
}

/// Backend wrapper: delegates every read/command to `inner` and
/// overrides `handover_view` through the facts port, with the actor
/// taken from the gateway-attested context headers. Composition
/// mounts it around the bound social backend; the trait-default 503
/// then never answers a handover read.
pub struct SocialHandoverBackend {
    inner: Arc<dyn SocialHttpBackend>,
    source: Arc<dyn SocialHandoverFactsSource>,
    versions: Arc<dyn SocialHandoverVersionsSource>,
}

impl SocialHandoverBackend {
    pub fn new(
        inner: Arc<dyn SocialHttpBackend>,
        source: Arc<dyn SocialHandoverFactsSource>,
        versions: Arc<dyn SocialHandoverVersionsSource>,
    ) -> Self {
        Self {
            inner,
            source,
            versions,
        }
    }
}

impl SocialHttpBackend for SocialHandoverBackend {
    fn read<'a>(
        &'a self,
        request: SocialHttpReadRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
        self.inner.read(request)
    }

    fn command<'a>(
        &'a self,
        request: SocialHttpCommandRequest<'a>,
    ) -> SocialHttpFuture<'a, Receipt> {
        self.inner.command(request)
    }

    fn comments_page<'a>(
        &'a self,
        request: SocialHttpCommentsRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialCommentsData> {
        self.inner.comments_page(request)
    }

    fn revisions<'a>(
        &'a self,
        request: SocialHttpRevisionsRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::RevisionRow>> {
        self.inner.revisions(request)
    }

    fn post_detail<'a>(
        &'a self,
        request: SocialHttpPostDetailRequest<'a>,
    ) -> SocialHttpFuture<'a, serde_json::Value> {
        self.inner.post_detail(request)
    }

    fn stories<'a>(
        &'a self,
        request: SocialHttpStoriesRequest<'a>,
    ) -> SocialHttpFuture<'a, Vec<crate::adapters::social::StoryRow>> {
        self.inner.stories(request)
    }

    fn handover_view<'a>(
        &'a self,
        request: SocialHttpHandoverViewRequest<'a>,
    ) -> SocialHttpFuture<'a, HandoverViewFacts> {
        let actor = handover_actor(request.headers);
        let host = request.host;
        let headers = request.headers;
        Box::pin(async move {
            let actor = actor?;
            handover_view_facts(
                self.source.as_ref(),
                self.versions.as_ref(),
                host,
                headers,
                &actor,
                now_ms(),
            )
            .await
        })
    }

    fn source_entry<'a>(
        &'a self,
        request: SocialHttpSourceEntryRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialSourceEntryData> {
        self.inner.source_entry(request)
    }

    fn page<'a>(
        &'a self,
        request: SocialHttpPageRequest<'a>,
    ) -> SocialHttpFuture<'a, SocialPageData> {
        self.inner.page(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use std::collections::HashMap;
    use std::sync::Mutex;

    fn item(id: &str, item_type: &str, status: &str) -> HandoverSnapshotItem {
        HandoverSnapshotItem {
            id: id.into(),
            item_type: item_type.into(),
            title: format!("title-{id}"),
            status: status.into(),
            updated_at: 10,
            href: format!("/{item_type}/{id}"),
            queue: "todo".into(),
            ..HandoverSnapshotItem::default()
        }
    }

    fn actor() -> HandoverActor {
        HandoverActor {
            company_id: "acme:001".into(),
            user_id: "u-1".into(),
            branch_id: Some("b-1".into()),
            department_id: Some("d-1".into()),
        }
    }

    #[derive(Default)]
    struct FakeSource {
        calls: Arc<Mutex<usize>>,
        planned_date: Arc<Mutex<Option<String>>>,
        pms_versions: HashMap<String, Result<Option<i64>, BusinessError>>,
    }

    impl FakeSource {
        fn snapshot_items() -> Vec<HandoverSnapshotItem> {
            vec![
                item("task-1", "staff_task", "open"),
                item("task-draft", "staff_task", "draft"),
                item("pms-1", "pms", "open"),
                item("pms-gone", "pms", "open"),
            ]
        }
    }

    impl SocialHandoverFactsSource for FakeSource {
        fn snapshot<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            _actor: &'a HandoverActor,
            _now_ms: i64,
        ) -> HandoverFactsFuture<'a, (Vec<HandoverSnapshotItem>, Vec<String>)> {
            *self.calls.lock().unwrap() += 1;
            Box::pin(async move { Ok((Self::snapshot_items(), vec!["Tasks".into()])) })
        }

        fn planned_task_ids<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            date: &'a str,
            _snapshot: &'a [HandoverSnapshotItem],
        ) -> HandoverFactsFuture<'a, Vec<String>> {
            *self.planned_date.lock().unwrap() = Some(date.into());
            Box::pin(async move { Ok(vec!["task-1".into()]) })
        }

        fn staff_people<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> HandoverFactsFuture<'a, Vec<HandoverStaffPerson>> {
            Box::pin(async move {
                Ok(vec![HandoverStaffPerson {
                    user_id: "u-2".into(),
                    legal_name: "Two".into(),
                    branch_id: Some("b-1".into()),
                    department_id: Some("d-1".into()),
                }])
            })
        }

        fn pms_recipients<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> HandoverFactsFuture<'a, Vec<HandoverPerson>> {
            Box::pin(async move {
                Ok(vec![HandoverPerson {
                    id: "u-3".into(),
                    name: "Three".into(),
                }])
            })
        }

        fn pms_source_version<'a>(
            &'a self,
            _host: &'a str,
            _headers: &'a HeaderMap,
            _actor: &'a HandoverActor,
            id: &'a str,
        ) -> HandoverFactsFuture<'a, Option<i64>> {
            let result = self
                .pms_versions
                .get(id)
                .cloned()
                .unwrap_or(Ok(None))
                .map_err(|e| e.clone());
            Box::pin(async move { result })
        }
    }

    #[derive(Default)]
    struct FakeVersions {
        seen: Arc<Mutex<Vec<(String, Vec<String>)>>>,
    }

    impl SocialHandoverVersionsSource for FakeVersions {
        fn versions<'a>(
            &'a self,
            company: &'a str,
            ids: &'a [String],
        ) -> HandoverFactsFuture<'a, Vec<(String, i64)>> {
            self.seen
                .lock()
                .unwrap()
                .push((company.into(), ids.to_vec()));
            Box::pin(async move { Ok(vec![("task-1".into(), 3)]) })
        }
    }

    #[tokio::test]
    async fn assembler_resolves_versions_and_skips_unreadable_pms_items() {
        let source = FakeSource {
            pms_versions: HashMap::from([
                ("pms-1".into(), Ok(Some(7))),
                (
                    "pms-gone".into(),
                    Err(BusinessError::new(
                        FailureKind::NotFound,
                        "PMS_SOURCE_NOT_FOUND",
                        "gone",
                    )),
                ),
            ]),
            ..FakeSource::default()
        };
        let versions = FakeVersions::default();
        let facts = handover_view_facts(
            &source,
            &versions,
            "acme.example",
            &HeaderMap::new(),
            &actor(),
            1_767_225_600_000,
        )
        .await
        .unwrap();
        assert_eq!(facts.company_id, "acme:001");
        assert_eq!(facts.user_id, "u-1");
        assert_eq!(facts.branch_id.as_deref(), Some("b-1"));
        assert_eq!(facts.department_id.as_deref(), Some("d-1"));
        assert_eq!(facts.snapshot.len(), 4);
        assert_eq!(facts.planned_ids, ["task-1"]);
        assert_eq!(facts.versions, [("task-1".into(), 3), ("pms-1".into(), 7)]);
        assert_eq!(facts.staff_people.len(), 1);
        assert_eq!(facts.pms_people.len(), 1);
        assert_eq!(facts.unavailable_sources, ["Tasks"]);
        assert_eq!(
            source.planned_date.lock().unwrap().as_deref(),
            Some("2026-01-01")
        );
        // Draft staff tasks never reach the versions read.
        assert_eq!(
            versions.seen.lock().unwrap().as_slice(),
            [("acme:001".into(), vec!["task-1".to_owned()])]
        );
    }

    #[tokio::test]
    async fn assembler_propagates_non_404_pms_failures() {
        let source = FakeSource {
            pms_versions: HashMap::from([(
                "pms-1".into(),
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "PMS_DOWN",
                    "down",
                )),
            )]),
            ..FakeSource::default()
        };
        let versions = FakeVersions::default();
        let error = handover_view_facts(
            &source,
            &versions,
            "acme.example",
            &HeaderMap::new(),
            &actor(),
            1_767_225_600_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_DOWN");
    }

    #[tokio::test]
    async fn assembler_rejects_invalid_actor_before_any_fact_read() {
        let source = FakeSource::default();
        let versions = FakeVersions::default();
        let mut bad = actor();
        bad.company_id = String::new();
        let error = handover_view_facts(
            &source,
            &versions,
            "acme.example",
            &HeaderMap::new(),
            &bad,
            0,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "SOCIAL_HANDOVER_ACTOR_INVALID");
        assert_eq!(*source.calls.lock().unwrap(), 0);
        assert!(versions.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn planned_ids_resolve_against_the_snapshot() {
        let snapshot = FakeSource::snapshot_items();
        let planned = planned_ids_from_plan(
            r#"[{"type":"staff_task","id":"task-1"},{"type":"pms","id":"pms-1"},{"type":"staff_task","id":"missing"},{"type":"staff_task","id":"task-1"},{"type":"staff_task"}]"#,
            &snapshot,
        )
        .unwrap();
        assert_eq!(planned, ["task-1"]);
        assert!(planned_ids_from_plan("not-json", &snapshot).is_err());
        assert!(planned_ids_from_plan("[]", &snapshot).unwrap().is_empty());
    }

    fn headers(company: bool, user: bool) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if company {
            headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("acme:001"));
        }
        if user {
            headers.insert(CONTEXT_USER, HeaderValue::from_static("u-1"));
        }
        headers.insert(CONTEXT_BRANCH, HeaderValue::from_static("b-1"));
        headers.insert(CONTEXT_DEPARTMENT, HeaderValue::from_static("d-1"));
        headers
    }

    #[test]
    fn header_actor_requires_company_and_user() {
        let actor = handover_actor(&headers(true, true)).unwrap();
        assert_eq!(actor.company_id, "acme:001");
        assert_eq!(actor.user_id, "u-1");
        assert_eq!(actor.branch_id.as_deref(), Some("b-1"));
        assert_eq!(actor.department_id.as_deref(), Some("d-1"));
        assert!(handover_actor(&headers(false, true)).is_err());
        assert!(handover_actor(&headers(true, false)).is_err());
    }

    #[derive(Default)]
    struct FakeInner {
        reads: Arc<Mutex<usize>>,
    }

    impl SocialHttpBackend for FakeInner {
        fn read<'a>(
            &'a self,
            _request: SocialHttpReadRequest<'a>,
        ) -> SocialHttpFuture<'a, SocialHttpReadReply> {
            *self.reads.lock().unwrap() += 1;
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "INNER_READ_MARKER",
                    "inner",
                ))
            })
        }

        fn command<'a>(
            &'a self,
            _request: SocialHttpCommandRequest<'a>,
        ) -> SocialHttpFuture<'a, Receipt> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "INNER_COMMAND_MARKER",
                    "inner",
                ))
            })
        }
    }

    #[tokio::test]
    async fn handover_backend_overrides_the_trait_default_and_delegates() {
        let inner = Arc::new(FakeInner::default());
        let source = Arc::new(FakeSource {
            pms_versions: HashMap::from([("pms-1".into(), Ok(Some(7)))]),
            ..FakeSource::default()
        });
        let backend =
            SocialHandoverBackend::new(inner.clone(), source, Arc::new(FakeVersions::default()));
        let headers = headers(true, true);
        let facts = backend
            .handover_view(SocialHttpHandoverViewRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
            })
            .await
            .unwrap();
        assert_eq!(facts.company_id, "acme:001");
        assert!(facts.versions.contains(&("task-1".into(), 3)), "{facts:?}");
        let error = match backend
            .read(SocialHttpReadRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: super::super::SocialReadKind::Feed {
                    filter: crate::adapters::social::FeedFilter::All,
                    cursor: None,
                    limit: 1,
                },
            })
            .await
        {
            Ok(_) => panic!("inner read must fail"),
            Err(error) => error,
        };
        assert_eq!(error.code, "INNER_READ_MARKER");
        assert_eq!(*inner.reads.lock().unwrap(), 1);
    }
}
