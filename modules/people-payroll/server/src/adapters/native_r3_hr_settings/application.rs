//! Ports for the native R3 HR-settings read. No SQL and no HTTP here: the
//! People-owned repository reads execute in `postgres` (and through the
//! landed lane-8 Rust reads); the retained aggregate branches
//! (`peopleHrSettingsData`, `peopleWorkingTimeData`,
//! `peoplePositionWorkingTimeData`, `peopleNewPersonData`,
//! `peopleMoveWorkImpact` in `application/people-hr-settings.ts`) mix those
//! rows with cross-owner ports (company authority, staff settings,
//! organization defaults/overview, leave administration, IAM overview,
//! directory options, templates, lifecycle, pay groups and purchase
//! controls), so composition assembles the branch payloads behind
//! [`HrSettingsDataPort`] and injects [`HrRepositoryPort`] into them,
//! exactly as the retained `PeopleHrPorts` wiring did.

use super::domain::{HrActor, HrQuery};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type HrFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Builds the retained branch payload for one actor and parsed query.
/// The HTTP layer owns the retained pure gates (`COMPANY_SCOPE_REQUIRED`,
/// `HR_SETTINGS_FORBIDDEN`, and the no-topic list); the port owns the
/// payload assembly and its data-dependent failures
/// (`ENGAGEMENT_NOT_FOUND` / `POSITION_NOT_FOUND`).
pub trait HrSettingsDataPort: Send + Sync {
    fn data<'a>(&'a self, actor: &'a HrActor, query: &'a HrQuery) -> HrFuture<'a, Value>;
}

/// People-owned repository reads behind the retained `PeopleHrRepository`.
/// Row collections return the retained row objects; `engagement` and
/// `eligibility` return the retained row object or `null`; the lane-8
/// list reads return the retained row-object arrays.
pub trait HrRepositoryPort: Send + Sync {
    fn holidays<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>>;

    fn assignments<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrFuture<'a, Vec<Value>>;

    fn policies<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>>;

    fn calendars<'a>(&'a self, company_id: &'a str) -> HrFuture<'a, Vec<Value>>;

    fn engagement<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrFuture<'a, Value>;

    fn eligibility<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
    ) -> HrFuture<'a, Value>;

    fn affected_people<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> HrFuture<'a, Value>;

    fn future_shifts<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        now_ms: i64,
    ) -> HrFuture<'a, Value>;

    fn future_leaves<'a>(
        &'a self,
        company_id: &'a str,
        today: &'a str,
        engagement_ids: &'a [String],
    ) -> HrFuture<'a, Vec<Value>>;

    fn current_policies<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
        today: &'a str,
    ) -> HrFuture<'a, Value>;

    fn pay_groups<'a>(
        &'a self,
        company_id: &'a str,
        engagement_ids: &'a [String],
    ) -> HrFuture<'a, Value>;
}
