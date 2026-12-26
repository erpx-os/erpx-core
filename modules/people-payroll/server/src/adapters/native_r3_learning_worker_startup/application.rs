//! Ports for the native R3 Learning worker startup. No SQL and no HTTP
//! here: the shared production engine (`engine::WorkerStartupEngine`)
//! carries the retained `createWorkerStartup` orchestration over the
//! `WsBackend` unit primitives (Company-HR authority and purchase
//! admission, the Identity account subject/options reads, the
//! Organization source, `activeStaff`, the directory/lifecycle owned
//! writers and the native command replay/commit binding), which
//! composition binds on the caller transaction; the four People-owned
//! statements are executed by `postgres`
//! (`PgLearningWorkerStartupStore`).

use super::domain::{LearningWorkerStartupActor, LearningWorkerStartupSelection};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type LearningWorkerStartupFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Retained `createWorkerStartup('learn')` operations behind the
/// mounted subpaths: `learningWorkerStartupWorkspace`,
/// `learningWorkerStartupAccounts`, `prepareLearningWorkerStartup`,
/// `previewLearningWorkerPlacement`, `submitLearningWorkerPlacement`
/// and `cancelLearningWorkerPlacement`. Results are the retired
/// results verbatim (`LearningWorkerStartupView`, `{companyId,
/// accounts}`, `{id, version}`, `{token, ready, blockers}`,
/// `{id, version, status}`, `{id, status: "cancelled"}`).
pub trait LearningWorkerStartupEnginePort: Send + Sync {
    fn workspace<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        selection: &'a LearningWorkerStartupSelection,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    fn accounts<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        query: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    fn prepare<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    fn preview<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    fn submit<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    fn cancel<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        case_id: &'a str,
        body: &'a Value,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;
}

/// Fixed foundation consumer (`worker-startup.ts` `createWorkerStartup`
/// argument). The shared engine (`engine::WorkerStartupEngine`) is
/// parameterized by consumer; the project twin
/// (`native_r3_project_worker_startup::engine`) reuses it unchanged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WsConsumer {
    Learn,
    Projects,
}

/// Fixed per-consumer policy (`project-worker-startup-source-sql.ts`
/// `workerStartupSourcePolicy`): capabilities, proof tables/kinds,
/// native-command markers and the error-code prefix. No caller value
/// selects any of these.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WsPolicy {
    pub capabilities: [&'static str; 2],
    pub starter_table: &'static str,
    pub placement_table: &'static str,
    pub startup_kind: &'static str,
    pub placement_kind: &'static str,
    pub startup_marker: &'static str,
    pub placement_marker: &'static str,
    pub error_prefix: &'static str,
}

pub fn ws_policy(consumer: WsConsumer) -> WsPolicy {
    match consumer {
        WsConsumer::Learn => WsPolicy {
            capabilities: ["learn.assignments", "people.learner-reference"],
            starter_table: "people_learning_worker_starters",
            placement_table: "people_learning_worker_placements",
            startup_kind: "learning-worker-startup",
            placement_kind: "learning-worker-placement",
            startup_marker: "_learningWorkerStartup",
            placement_marker: "_learningWorkerPlacement",
            error_prefix: "LEARNING_WORKER_",
        },
        WsConsumer::Projects => WsPolicy {
            capabilities: ["projects.wbs", "people.worker-reference"],
            starter_table: "people_project_worker_starters",
            placement_table: "people_project_worker_placements",
            startup_kind: "project-worker-startup",
            placement_kind: "project-worker-placement",
            startup_marker: "_projectWorkerStartup",
            placement_marker: "_projectWorkerPlacement",
            error_prefix: "PROJECT_WORKER_",
        },
    }
}

/// Purchase purpose inside the worker-startup unit (`CapabilityPurpose`
/// wire values `history` / `new-work` / `settle-existing`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WsPurpose {
    History,
    NewWork,
    SettleExisting,
}

impl WsPurpose {
    pub fn as_str(self) -> &'static str {
        match self {
            WsPurpose::History => "history",
            WsPurpose::NewWork => "new-work",
            WsPurpose::SettleExisting => "settle-existing",
        }
    }
}

/// The unit's purchase/schema verdict (`withWorkerStartupUnit`):
/// schema witness plus `newWork`/`settleExisting` across every
/// consumer capability. Denial propagates as the purchase error code.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WsAccess {
    pub schema_available: bool,
    pub active: bool,
    pub settle: bool,
}

/// Identity account subject (`projectWorkerStartupSubject` /
/// `projectWorkerStartupRetainedSubject`): `image` is the retained
/// subject fingerprint the source guards compare.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsAccount {
    pub id: String,
    pub name: String,
    pub email: String,
    pub active: bool,
    pub image: String,
    pub person_ids: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsPerson {
    pub id: String,
    pub legal_name: String,
    pub version: i64,
    pub user_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsEngagement {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub worker_type: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub position_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
    pub currency: String,
    pub job_title: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsPlacement {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub effective_at: i64,
    pub source_command_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsNode {
    pub id: String,
    pub kind: String,
    pub display_name: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsPosition {
    pub id: String,
    pub title: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub is_ceo: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsManager {
    pub id: String,
    pub name: String,
}

/// Retained starter source row (`people_payroll_rd_project_worker_starter_*`):
/// present exactly when `starter_count == 1`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct WsSource {
    pub command_id: String,
    pub request_hash: String,
    pub engagement_id: String,
    pub account_id: String,
}

/// `projectWorkerState` (`project-worker-startup-state.ts:14`): the
/// selection-resolved account/person/engagements, the organization
/// source (nodes/levels/positions plus its `image` fingerprint), the
/// active managers, the starter source, placements and the marked
/// flag. `people` carries every candidate row the account-match and
/// context rules inspect.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct WsState {
    pub retained_selection: bool,
    pub account: Option<WsAccount>,
    pub person: Option<WsPerson>,
    pub people: Vec<WsPerson>,
    pub engagement: Option<WsEngagement>,
    pub engagements: Vec<WsEngagement>,
    pub org_image: String,
    pub nodes: Vec<WsNode>,
    pub levels: Vec<Value>,
    pub positions: Vec<WsPosition>,
    pub managers: Vec<WsManager>,
    pub source: Option<WsSource>,
    pub starter_count: usize,
    pub placements: Vec<WsPlacement>,
    pub marked: bool,
}

pub struct WsDirectoryRequest<'a> {
    pub actor: &'a LearningWorkerStartupActor,
    pub consumer: WsConsumer,
    pub key: &'a str,
    pub operation: &'a str,
    pub input: &'a Value,
    pub proof: &'a Value,
    pub person_id: Option<&'a str>,
}

/// The retained unit primitives behind the shared engine
/// (`worker-startup.ts` over `project-worker-startup-unit.ts`,
/// `project-worker-startup-state.ts`, `people-directory.ts:128-129`
/// and `people-lifecycle.ts:358-360`). Composition binds the Pg
/// implementation on the caller transaction (the leave `*_on`
/// shape): authority/purchase/schema (`access`), the state reads
/// (`state`, `active_staff`, `accounts`, `person_image`, `evidence`),
/// receipt/replay/witness reads, and the directory/lifecycle owned
/// writers, each told writer-side consumer policy so it stamps the
/// fixed marker. The proof inserts stay owner-local on the store
/// port (`SQL_WORKER_STARTER_INSERT` / `SQL_WORKER_PLACEMENT_INSERT`).
pub trait WsBackend: Send + Sync {
    fn access<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        purpose: WsPurpose,
    ) -> LearningWorkerStartupFuture<'a, WsAccess>;

    fn state<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        selection: &'a LearningWorkerStartupSelection,
    ) -> LearningWorkerStartupFuture<'a, WsState>;

    /// `activeStaff` narrowed: the linked person id, or `None` when
    /// no active staff link resolves (`STAFF_LINK_REQUIRED`).
    fn active_staff<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        account_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Option<String>>;

    /// `projectWorkerStartupAccountOptions`: `{id, name, email}` rows.
    fn accounts<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        query: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Vec<Value>>;

    /// Own command receipt (`people_payroll_rd_worker_startup_receipt`)
    /// as `{recordId, resultJson, requestHash}`; `None` = fresh work.
    fn receipt<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Option<Value>>;

    /// `people_payroll_rd_worker_startup_source_*` non-empty witness.
    fn source_witness<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        person_id: &'a str,
        key: &'a str,
        account_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, bool>;

    /// `people_payroll_rd_worker_startup_placement_*` non-empty witness.
    fn placement_witness<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        result_id: &'a str,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, bool>;

    /// Envelope-bound `replayCommand`: the recorded result, or `None`.
    fn replay<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        input: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Option<Value>>;

    /// `saveProjectWorkerDirectoryOwned` (`person_id` present only on
    /// the link/`update` arm): `{id, version}`.
    fn directory<'a>(
        &'a self,
        request: &'a WsDirectoryRequest<'a>,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    /// `readProjectWorkerDirectoryOwned`: the existing directory row
    /// (snake-case fields as read) the link arm rebuilds its input from.
    fn directory_person<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
        engagement_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    /// `previewProjectWorkerPlacementOwned`: `{token, ready, blockers}`.
    fn preview<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        input: &'a Value,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    /// `submitProjectWorkerPlacementOwned`: `{id, version, status}`.
    fn submit<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        consumer: WsConsumer,
        key: &'a str,
        proof: &'a Value,
        input: &'a Value,
        token: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    /// `cancelProjectWorkerPlacementOwned`: `{id, status: "cancelled"}`.
    fn cancel<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        case_id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> LearningWorkerStartupFuture<'a, Value>;

    /// `projectWorkerPersonImage` fingerprint for one person.
    fn person_image<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        person_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, String>;

    /// `projectWorkerCommandEvidenceImage` fingerprint for one record.
    fn evidence<'a>(
        &'a self,
        actor: &'a LearningWorkerStartupActor,
        record_id: &'a str,
    ) -> LearningWorkerStartupFuture<'a, String>;
}

/// One People-owned worker-startup statement (`SQL_WORKER_STARTUP_*`
/// in `postgres`). Composition's engine port stages these inside its
/// owner transaction (schema witness, own-receipt history check,
/// starter and placement proof inserts); the Pg store executes each
/// statement verbatim on its own unit of work for owner-local paths.
pub trait LearningWorkerStartupStorePort: Send + Sync {
    fn execute<'a>(
        &'a self,
        statement: &'a str,
        binds: &'a [Value],
    ) -> LearningWorkerStartupFuture<'a, u64>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_fields_match_the_ts_source_policy() {
        let learn = ws_policy(WsConsumer::Learn);
        assert_eq!(
            learn.capabilities,
            ["learn.assignments", "people.learner-reference"]
        );
        assert_eq!(learn.starter_table, "people_learning_worker_starters");
        assert_eq!(learn.placement_table, "people_learning_worker_placements");
        assert_eq!(learn.startup_kind, "learning-worker-startup");
        assert_eq!(learn.placement_kind, "learning-worker-placement");
        assert_eq!(learn.startup_marker, "_learningWorkerStartup");
        assert_eq!(learn.placement_marker, "_learningWorkerPlacement");
        assert_eq!(learn.error_prefix, "LEARNING_WORKER_");
        let projects = ws_policy(WsConsumer::Projects);
        assert_eq!(
            projects.capabilities,
            ["projects.wbs", "people.worker-reference"]
        );
        assert_eq!(projects.starter_table, "people_project_worker_starters");
        assert_eq!(projects.placement_table, "people_project_worker_placements");
        assert_eq!(projects.startup_kind, "project-worker-startup");
        assert_eq!(projects.placement_kind, "project-worker-placement");
        assert_eq!(projects.startup_marker, "_projectWorkerStartup");
        assert_eq!(projects.placement_marker, "_projectWorkerPlacement");
        assert_eq!(projects.error_prefix, "PROJECT_WORKER_");
        assert_ne!(learn.capabilities, projects.capabilities);
        assert_ne!(learn.starter_table, projects.starter_table);
        assert_ne!(learn.placement_table, projects.placement_table);
        assert_ne!(learn.startup_kind, projects.startup_kind);
        assert_ne!(learn.placement_kind, projects.placement_kind);
        assert_ne!(learn.startup_marker, projects.startup_marker);
        assert_ne!(learn.placement_marker, projects.placement_marker);
        assert_ne!(learn.error_prefix, projects.error_prefix);
    }

    #[test]
    fn purpose_wire_values_match_the_capability_purpose() {
        assert_eq!(WsPurpose::History.as_str(), "history");
        assert_eq!(WsPurpose::NewWork.as_str(), "new-work");
        assert_eq!(WsPurpose::SettleExisting.as_str(), "settle-existing");
    }
}
