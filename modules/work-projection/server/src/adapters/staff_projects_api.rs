//! Native staff projects API dispatch (wave-2 staff-approvals slice).
//!
//! Owner-local mirror of the TS `projects` resource in
//! `createStaffApiService`
//! (`modules/work-projection/server/src/application/staff-api.ts`) behind
//! `GET|POST /api/v1/holdings/{holdingSlug}/projects/{...path}`. Wave-1
//! (`staff_api.rs`) owns the `staff`/`approvals` resources of the same TS
//! handler; this slice owns the remaining routed resource, `projects`.
//! The TS `staff-tasks` resource has no retained route and is not routed
//! here.
//!
//! No SQL lives here: project reads, milestones, work logs, tasks and
//! members stay on the Projects/Operations owners and are supplied by
//! composition through [`StaffProjectsPorts`]; the five project writes go
//! through the same `nativeProjectCommand` port the TS handler used,
//! supplied as [`StaffProjectsPorts::project_command`]. Verified work
//! authority (`requireWorkContext`) is supplied through
//! [`StaffProjectsAuthority`]. This module never mints authority, never
//! opens a Holding transaction and never falls back to TypeScript. The
//! body schemas mirror the projects-server zod objects the TS dispatch
//! parsed before calling its ports (strict where TS was strict, defaults
//! and trims applied, unknown keys stripped only where TS stripped them).

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

// ---------------------------------------------------------------------------
// domain
// ---------------------------------------------------------------------------

/// Verified work actor scope subset the dispatch reads
/// (`WorkContext.scope` for the `holding`/`branch`/`department` kinds).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StaffProjectsScope {
    Holding,
    Branch {
        branch_slug: String,
    },
    Department {
        branch_slug: Option<String>,
        department_slug: String,
    },
}

/// Verified work actor facts the dispatch reads. Identity beyond these
/// fields crosses the ports opaquely through this struct.
#[derive(Clone, Debug, PartialEq)]
pub struct StaffProjectsActor {
    pub company_id: String,
    pub user_id: String,
    pub scope: StaffProjectsScope,
}

/// The five `nativeProjectCommand` operations the TS dispatch issued.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectOperation {
    ProjectSave,
    MilestoneSave,
    MilestoneTransition,
    WorkLogSave,
    WorkLogReview,
}

impl ProjectOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectOperation::ProjectSave => "project.save",
            ProjectOperation::MilestoneSave => "milestone.save",
            ProjectOperation::MilestoneTransition => "milestone.transition",
            ProjectOperation::WorkLogSave => "work-log.save",
            ProjectOperation::WorkLogReview => "work-log.review",
        }
    }
}

/// One validated project command, mirroring the TS `ProjectCommandPort`:
/// the scope spread is resolved here (`holding` carries neither slug,
/// `branch` carries `branchSlug`, `department` carries both) and `input`
/// is the zod-normalized body (defaults/trims applied).
#[derive(Clone, Debug, PartialEq)]
pub struct ProjectCommand {
    pub operation: ProjectOperation,
    pub project_id: Option<String>,
    pub record_id: Option<String>,
    pub input: Value,
    pub key: String,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

pub fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Use valid JSON.")
}

pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

/// TS: `404 NOT_FOUND "Staff resource not found."` (GET fall-through; the
/// projects GET chain is total, so this is kept for parity only).
pub fn resource_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff resource not found.",
    )
}

/// TS: `404 NOT_FOUND "Staff action not found."` (POST fall-through).
pub fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Staff action not found.",
    )
}

// ---------------------------------------------------------------------------
// domain: zod mirrors (projects-server domain schemas)
// ---------------------------------------------------------------------------

fn object(body: &Value) -> Result<&serde_json::Map<String, Value>, BusinessError> {
    body.as_object()
        .ok_or_else(|| validation("Input must be an object."))
}

fn reject_unknown(
    body: &serde_json::Map<String, Value>,
    allowed: &[&str],
    message: &'static str,
) -> Result<(), BusinessError> {
    if body.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation(message));
    }
    Ok(())
}

fn req_str(
    body: &serde_json::Map<String, Value>,
    field: &'static str,
    trim: bool,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let raw = body
        .get(field)
        .and_then(Value::as_str)
        .ok_or_else(|| validation(message))?;
    let value = if trim { raw.trim() } else { raw };
    let length = value.chars().count();
    if length < min || length > max {
        return Err(validation(message));
    }
    Ok(value.to_owned())
}

fn opt_str(
    body: &serde_json::Map<String, Value>,
    field: &'static str,
    min: usize,
    max: usize,
    message: &'static str,
) -> Result<Option<String>, BusinessError> {
    match body.get(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => {
            let length = raw.chars().count();
            if length < min || length > max {
                return Err(validation(message));
            }
            Ok(Some(raw.clone()))
        }
        Some(_) => Err(validation(message)),
    }
}

fn req_int(
    body: &serde_json::Map<String, Value>,
    field: &'static str,
    min: i64,
    max: i64,
    message: &'static str,
) -> Result<i64, BusinessError> {
    body.get(field)
        .and_then(Value::as_i64)
        .filter(|value| *value >= min && *value <= max)
        .ok_or_else(|| validation(message))
}

fn int_in(value: &Value, min: i64, max: i64) -> Option<i64> {
    value.as_i64().filter(|v| *v >= min && *v <= max)
}

/// Real `YYYY-MM-DD` calendar date (TS `z.string().date()`).
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let year: i64 = match value[0..4].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    let month: i64 = match value[5..7].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    let day: i64 = match value[8..10].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= days
}

/// ISO datetime with a required offset (TS
/// `z.iso.datetime({ offset: true })`): `YYYY-MM-DDTHH:MM:SS` with an
/// optional fraction, then `Z` or `±HH:MM`, on a real calendar date.
fn valid_iso_datetime_offset(value: &str) -> bool {
    let Some((head, tail)) = value.split_once('T') else {
        return false;
    };
    if !valid_iso_date(head) {
        return false;
    }
    let (clock, offset) = if let Some(prefix) = tail.strip_suffix('Z') {
        (prefix, "Z")
    } else if tail.len() > 6
        && (tail.as_bytes()[tail.len() - 6] == b'+' || tail.as_bytes()[tail.len() - 6] == b'-')
        && tail.as_bytes()[tail.len() - 3] == b':'
    {
        let (clock, offset) = tail.split_at(tail.len() - 6);
        (clock, offset)
    } else {
        return false;
    };
    let clock = match clock.split_once('.') {
        Some((base, fraction)) => {
            if fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            base
        }
        None => clock,
    };
    let parts: Vec<&str> = clock.split(':').collect();
    if parts.len() != 3 {
        return false;
    }
    let hour: i64 = match parts[0].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    let minute: i64 = match parts[1].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    let second: i64 = match parts[2].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    if parts.iter().any(|part| part.len() != 2) || hour > 23 || minute > 59 || second > 60 {
        return false;
    }
    if offset == "Z" {
        return true;
    }
    let off_hour: i64 = match offset[1..3].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    let off_minute: i64 = match offset[4..6].parse() {
        Ok(v) => v,
        Err(_) => return false,
    };
    off_hour <= 23 && off_minute <= 59
}

const UNKNOWN: &str = "Unrecognized key in input.";

/// Mirror of `projectSchema` (staff-projects domain; not strict, unknown
/// keys stripped): trimmed `title` 2..=200, trimmed `description`
/// max 10000 default `""`, `memberUserIds` default `[]`,
/// `expectedVersion` positive default 1.
pub fn parse_project(body: &Value) -> Result<Value, BusinessError> {
    let obj = object(body)?;
    let title = req_str(
        obj,
        "title",
        true,
        2,
        200,
        "title must be between 2 and 200 characters.",
    )?;
    let description = match obj.get("description") {
        None => String::new(),
        Some(Value::String(raw)) => {
            let value = raw.trim();
            if value.chars().count() > 10000 {
                return Err(validation("description must be at most 10000 characters."));
            }
            value.to_owned()
        }
        Some(_) => return Err(validation("description must be a string.")),
    };
    let members = match obj.get("memberUserIds") {
        None => Vec::new(),
        Some(Value::Array(items)) => {
            if items.len() > 200 {
                return Err(validation("memberUserIds must contain at most 200 items."));
            }
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let raw = item
                    .as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 160)
                    .ok_or_else(|| {
                        validation("memberUserIds items must be between 1 and 160 characters.")
                    })?;
                out.push(Value::String(raw.to_owned()));
            }
            out
        }
        Some(_) => return Err(validation("memberUserIds must be an array.")),
    };
    let expected = match obj.get("expectedVersion") {
        None => 1,
        Some(v) => int_in(v, 1, i64::MAX)
            .ok_or_else(|| validation("expectedVersion must be a positive integer."))?,
    };
    Ok(serde_json::json!({
        "title": title,
        "description": description,
        "memberUserIds": members,
        "expectedVersion": expected,
    }))
}

/// Mirror of `projectMilestoneSchema` (milestones domain, `.strict()`):
/// trimmed `title` 2..=200, trimmed `description` default `""`, ISO
/// offset `dueAt`, `ownerUserId` 1..=160, nullable optional
/// `parentMilestoneId`, `ordinalPosition` 0..=1000000 optional, unique
/// `dependsOnMilestoneIds` max 50 optional, `expectedVersion` default 1,
/// trimmed `reason` 3..=2000 with the TS default reason.
pub fn parse_milestone(body: &Value) -> Result<Value, BusinessError> {
    let obj = object(body)?;
    reject_unknown(
        obj,
        &[
            "title",
            "description",
            "dueAt",
            "ownerUserId",
            "parentMilestoneId",
            "ordinalPosition",
            "dependsOnMilestoneIds",
            "expectedVersion",
            "reason",
        ],
        UNKNOWN,
    )?;
    let title = req_str(
        obj,
        "title",
        true,
        2,
        200,
        "title must be between 2 and 200 characters.",
    )?;
    let description = match obj.get("description") {
        None => String::new(),
        Some(Value::String(raw)) => {
            let value = raw.trim();
            if value.chars().count() > 10000 {
                return Err(validation("description must be at most 10000 characters."));
            }
            value.to_owned()
        }
        Some(_) => return Err(validation("description must be a string.")),
    };
    let due_at = obj
        .get("dueAt")
        .and_then(Value::as_str)
        .filter(|s| valid_iso_datetime_offset(s))
        .ok_or_else(|| validation("dueAt must be an ISO datetime with an offset."))?
        .to_owned();
    let owner = req_str(
        obj,
        "ownerUserId",
        false,
        1,
        160,
        "ownerUserId must be between 1 and 160 characters.",
    )?;
    let parent = opt_str(
        obj,
        "parentMilestoneId",
        1,
        200,
        "parentMilestoneId must be between 1 and 200 characters.",
    )?;
    let ordinal = match obj.get("ordinalPosition") {
        None => None,
        Some(v) => Some(
            int_in(v, 0, 1000000)
                .ok_or_else(|| validation("ordinalPosition must be between 0 and 1000000."))?,
        ),
    };
    let depends = match obj.get("dependsOnMilestoneIds") {
        None => None,
        Some(Value::Array(items)) => {
            if items.len() > 50 {
                return Err(validation(
                    "dependsOnMilestoneIds must contain at most 50 items.",
                ));
            }
            let mut out: Vec<Value> = Vec::with_capacity(items.len());
            for item in items {
                let raw = item
                    .as_str()
                    .filter(|s| !s.is_empty() && s.chars().count() <= 200)
                    .ok_or_else(|| {
                        validation(
                            "dependsOnMilestoneIds items must be between 1 and 200 characters.",
                        )
                    })?;
                if out.iter().any(|seen| seen.as_str() == Some(raw)) {
                    return Err(validation("Prerequisite milestones must be unique."));
                }
                out.push(Value::String(raw.to_owned()));
            }
            Some(out)
        }
        Some(_) => return Err(validation("dependsOnMilestoneIds must be an array.")),
    };
    let expected = match obj.get("expectedVersion") {
        None => 1,
        Some(v) => int_in(v, 1, i64::MAX)
            .ok_or_else(|| validation("expectedVersion must be a positive integer."))?,
    };
    let reason = match obj.get("reason") {
        None => "Milestone details reviewed by the project owner.".to_owned(),
        Some(Value::String(raw)) => {
            let value = raw.trim();
            if !(3..=2000).contains(&value.chars().count()) {
                return Err(validation("reason must be between 3 and 2000 characters."));
            }
            value.to_owned()
        }
        Some(_) => return Err(validation("reason must be a string.")),
    };
    let mut out = serde_json::json!({
        "title": title,
        "description": description,
        "dueAt": due_at,
        "ownerUserId": owner,
        "expectedVersion": expected,
        "reason": reason,
    });
    if let Some(parent) = parent {
        out["parentMilestoneId"] = Value::String(parent);
    } else if obj.contains_key("parentMilestoneId") {
        out["parentMilestoneId"] = Value::Null;
    }
    if let Some(ordinal) = ordinal {
        out["ordinalPosition"] = serde_json::json!(ordinal);
    }
    if let Some(depends) = depends {
        out["dependsOnMilestoneIds"] = Value::Array(depends);
    }
    Ok(out)
}

/// Mirror of `projectMilestoneTransitionSchema` (`.strict()`).
pub fn parse_milestone_transition(body: &Value) -> Result<Value, BusinessError> {
    let obj = object(body)?;
    reject_unknown(obj, &["action", "expectedVersion", "reason"], UNKNOWN)?;
    let action = obj
        .get("action")
        .and_then(Value::as_str)
        .filter(|a| matches!(*a, "start" | "complete" | "reopen" | "cancel"))
        .ok_or_else(|| validation("action must be one of start, complete, reopen, cancel."))?;
    let expected = req_int(
        obj,
        "expectedVersion",
        1,
        i64::MAX,
        "expectedVersion must be a positive integer.",
    )?;
    let reason = req_str(
        obj,
        "reason",
        true,
        3,
        2000,
        "reason must be between 3 and 2000 characters.",
    )?;
    Ok(serde_json::json!({"action": action, "expectedVersion": expected, "reason": reason}))
}

/// Mirror of `projectWorkLogSchema` (actuals domain, `.strict()`):
/// real-date `workDate`, `minutes` 1..=1440, optional positive
/// `expectedVersion`.
pub fn parse_work_log(body: &Value) -> Result<Value, BusinessError> {
    let obj = object(body)?;
    reject_unknown(obj, &["workDate", "minutes", "expectedVersion"], UNKNOWN)?;
    let date = obj
        .get("workDate")
        .and_then(Value::as_str)
        .filter(|s| valid_iso_date(s))
        .ok_or_else(|| validation("workDate must be a valid date."))?;
    let minutes = req_int(
        obj,
        "minutes",
        1,
        1440,
        "minutes must be between 1 and 1440.",
    )?;
    let mut out = serde_json::json!({"workDate": date, "minutes": minutes});
    if let Some(v) = obj.get("expectedVersion") {
        let expected = int_in(v, 1, i64::MAX)
            .ok_or_else(|| validation("expectedVersion must be a positive integer."))?;
        out["expectedVersion"] = serde_json::json!(expected);
    }
    Ok(out)
}

/// Mirror of `projectWorkLogDecisionSchema` (`.strict()`).
pub fn parse_work_log_decision(body: &Value) -> Result<Value, BusinessError> {
    let obj = object(body)?;
    reject_unknown(obj, &["action", "expectedVersion", "reason"], UNKNOWN)?;
    let action = obj
        .get("action")
        .and_then(Value::as_str)
        .filter(|a| matches!(*a, "approve" | "reject"))
        .ok_or_else(|| validation("action must be one of approve, reject."))?;
    let expected = req_int(
        obj,
        "expectedVersion",
        1,
        i64::MAX,
        "expectedVersion must be a positive integer.",
    )?;
    let reason = req_str(
        obj,
        "reason",
        true,
        3,
        2000,
        "reason must be between 3 and 2000 characters.",
    )?;
    Ok(serde_json::json!({"action": action, "expectedVersion": expected, "reason": reason}))
}

// ---------------------------------------------------------------------------
// application (no SQL, no authority minting)
// ---------------------------------------------------------------------------

pub type StaffProjectsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Composition-supplied work authority (`requireWorkContext` equivalent).
pub trait StaffProjectsAuthority: Send + Sync {
    fn actor<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> StaffProjectsFuture<'a, StaffProjectsActor>;
}

/// Owner read/write ports. Each method executes on its owning service over
/// the Holding connection composition binds; nothing executes here.
pub trait StaffProjectsPorts: Send + Sync {
    /// Projects `listProjects(actor)`.
    fn list_projects<'a>(&'a self, actor: &'a StaffProjectsActor)
    -> StaffProjectsFuture<'a, Value>;
    /// Projects `getProject(actor, id)`.
    fn get_project<'a>(
        &'a self,
        actor: &'a StaffProjectsActor,
        id: &'a str,
    ) -> StaffProjectsFuture<'a, Value>;
    /// Projects facts `projectMembers(id).results`.
    fn project_members<'a>(&'a self, id: &'a str) -> StaffProjectsFuture<'a, Vec<Value>>;
    /// Operations `listTasks(actor, projectId)`.
    fn list_tasks<'a>(
        &'a self,
        actor: &'a StaffProjectsActor,
        project_id: &'a str,
    ) -> StaffProjectsFuture<'a, Value>;
    /// Projects `nativeProjectMilestones(actor, projectId)`.
    fn list_milestones<'a>(
        &'a self,
        actor: &'a StaffProjectsActor,
        project_id: &'a str,
    ) -> StaffProjectsFuture<'a, Value>;
    /// Projects `listProjectWorkLogs(actor, projectId)`.
    fn list_work_logs<'a>(
        &'a self,
        actor: &'a StaffProjectsActor,
        project_id: &'a str,
    ) -> StaffProjectsFuture<'a, Value>;
    /// Projects `nativeProjectCommand(...)` write port.
    fn project_command<'a>(&'a self, command: &'a ProjectCommand)
    -> StaffProjectsFuture<'a, Value>;
}

fn scope_slugs(actor: &StaffProjectsActor) -> (Option<String>, Option<String>) {
    match &actor.scope {
        StaffProjectsScope::Holding => (None, None),
        StaffProjectsScope::Branch { branch_slug } => (Some(branch_slug.clone()), None),
        StaffProjectsScope::Department {
            branch_slug,
            department_slug,
        } => (branch_slug.clone(), Some(department_slug.clone())),
    }
}

fn present(path: &[String], index: usize) -> bool {
    path.get(index).is_some_and(|s| !s.is_empty())
}

fn segment<'a>(path: &'a [String], index: usize) -> Option<&'a str> {
    path.get(index).map(String::as_str)
}

/// GET dispatch, mirroring the TS chain exactly: milestones and work-logs
/// listings by second segment, then the project detail bundle
/// (`getProject` + members + tasks, in that await order), then the list.
pub async fn execute_get<P: StaffProjectsPorts + ?Sized>(
    ports: &P,
    actor: &StaffProjectsActor,
    path: &[String],
) -> Result<Value, BusinessError> {
    if present(path, 0) && segment(path, 1) == Some("milestones") {
        return ports.list_milestones(actor, &path[0]).await;
    }
    if present(path, 0) && segment(path, 1) == Some("work-logs") {
        return ports.list_work_logs(actor, &path[0]).await;
    }
    if present(path, 0) {
        let project = ports.get_project(actor, &path[0]).await?;
        let members = ports.project_members(&path[0]).await?;
        let tasks = ports.list_tasks(actor, &path[0]).await?;
        return Ok(serde_json::json!({
            "project": project,
            "members": members,
            "tasks": tasks,
        }));
    }
    ports.list_projects(actor).await
}

/// POST dispatch. Origin, key and JSON gates run in the http layer in TS
/// order (origin, key, body); this function owns the action chain in TS
/// order, including its quirks: `work-log.save` drops `recordId` even
/// when a third segment is present, and `milestone.save` accepts
/// `len <= 3` with an absent record id.
pub async fn execute_post<P: StaffProjectsPorts + ?Sized>(
    ports: &P,
    actor: &StaffProjectsActor,
    path: &[String],
    key: &str,
    body: &Value,
) -> Result<Value, BusinessError> {
    let (branch_slug, department_slug) = scope_slugs(actor);
    let project_id = || segment(path, 0).map(str::to_owned);
    let record_id = || segment(path, 2).map(str::to_owned);
    let build = |operation: ProjectOperation,
                 project_id: Option<String>,
                 record_id: Option<String>,
                 input: Value|
     -> ProjectCommand {
        ProjectCommand {
            operation,
            project_id,
            record_id,
            input,
            key: key.to_owned(),
            branch_slug: branch_slug.clone(),
            department_slug: department_slug.clone(),
        }
    };
    if segment(path, 1) == Some("milestones") && segment(path, 3) == Some("transition") {
        let input = parse_milestone_transition(body)?;
        return ports
            .project_command(&build(
                ProjectOperation::MilestoneTransition,
                project_id(),
                record_id(),
                input,
            ))
            .await;
    }
    if segment(path, 1) == Some("work-logs") && segment(path, 3) == Some("review") {
        let input = parse_work_log_decision(body)?;
        return ports
            .project_command(&build(
                ProjectOperation::WorkLogReview,
                project_id(),
                record_id(),
                input,
            ))
            .await;
    }
    if segment(path, 1) == Some("work-logs") && path.len() <= 3 {
        let input = parse_work_log(body)?;
        return ports
            .project_command(&build(
                ProjectOperation::WorkLogSave,
                project_id(),
                None,
                input,
            ))
            .await;
    }
    if segment(path, 1) == Some("milestones") && path.len() <= 3 {
        let input = parse_milestone(body)?;
        return ports
            .project_command(&build(
                ProjectOperation::MilestoneSave,
                project_id(),
                record_id(),
                input,
            ))
            .await;
    }
    if path.len() < 2 {
        let input = parse_project(body)?;
        return ports
            .project_command(&build(
                ProjectOperation::ProjectSave,
                project_id(),
                None,
                input,
            ))
            .await;
    }
    Err(action_not_found())
}

// ---------------------------------------------------------------------------
// http ingress
// ---------------------------------------------------------------------------

/// Request body cap for the POST gates, matching the wave-1 native slice.
pub const STAFF_PROJECTS_MAX_BODY: usize = 64 * 1024;

#[derive(Clone)]
pub struct StaffProjectsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Expected public origin (`requestPublicOrigin` equivalent). POST
    /// fails closed when an `Origin` header differs.
    pub origin: String,
    pub authority: Arc<dyn StaffProjectsAuthority>,
    pub ports: Arc<dyn StaffProjectsPorts>,
}

struct AppState {
    targets: BTreeMap<(String, String), StaffProjectsTarget>,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| validation("Invalid header."))?;
    if values.next().is_some() {
        return Err(validation("Duplicate header."));
    }
    Ok(first)
}

fn target_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a StaffProjectsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)
}

fn split_path(rest: &str) -> Vec<String> {
    if rest.is_empty() {
        Vec::new()
    } else {
        rest.split('/').map(str::to_owned).collect()
    }
}

async fn handle(
    state: &AppState,
    slug: &str,
    rest: &str,
    request: Request,
) -> Result<Value, BusinessError> {
    let headers = request.headers().clone();
    let target = target_for(state, &headers, slug)?;
    let path = split_path(rest);
    let actor = target.authority.actor(slug, &headers).await?;
    if request.method().as_str() == "GET" {
        return execute_get(target.ports.as_ref(), &actor, &path).await;
    }
    // TS order after authority: Origin, then key, then JSON body.
    if let Some(origin) = unique_header(&headers, header::ORIGIN)? {
        if origin != target.origin {
            return Err(origin_forbidden());
        }
    }
    let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
        .filter(|value| !value.is_empty())
        .ok_or_else(command_key_required)?;
    let bytes = to_bytes(request.into_body(), STAFF_PROJECTS_MAX_BODY)
        .await
        .map_err(|_| invalid_json())?;
    let body: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_json())?;
    execute_post(target.ports.as_ref(), &actor, &path, &key, &body).await
}

async fn projects_exact(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, "", request).await)
}

async fn projects_wild(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    respond(handle(&state, &slug, &rest, request).await)
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

/// Build the native router over composition-supplied ports. One exact
/// `(host, holding_slug)` target each; the optional catch-all mirrors the
/// retained `[[...path]]` route (bare resource root included).
pub fn staff_projects_router(targets: Vec<StaffProjectsTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(validation("Use exact distinct registered Holding targets."));
        }
    }
    if configured.is_empty() {
        return Err(validation("Use exact distinct registered Holding targets."));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects",
            get(projects_exact).post(projects_exact),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{*path}",
            get(projects_wild).post(projects_wild),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        commands: Arc<Mutex<Vec<ProjectCommand>>>,
    }

    impl Fake {
        fn record(&self, call: &str) {
            self.calls.lock().unwrap().push(call.to_owned());
        }
    }

    impl StaffProjectsPorts for Fake {
        fn list_projects<'a>(
            &'a self,
            _: &'a StaffProjectsActor,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record("list");
            Box::pin(async move { Ok(serde_json::json!([{"id":"p1"}])) })
        }
        fn get_project<'a>(
            &'a self,
            _: &'a StaffProjectsActor,
            id: &'a str,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record(&format!("get:{id}"));
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }
        fn project_members<'a>(&'a self, id: &'a str) -> StaffProjectsFuture<'a, Vec<Value>> {
            self.record(&format!("members:{id}"));
            Box::pin(async move { Ok(vec![serde_json::json!({"userId":"u1"})]) })
        }
        fn list_tasks<'a>(
            &'a self,
            _: &'a StaffProjectsActor,
            pid: &'a str,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record(&format!("tasks:{pid}"));
            Box::pin(async move { Ok(serde_json::json!([])) })
        }
        fn list_milestones<'a>(
            &'a self,
            _: &'a StaffProjectsActor,
            pid: &'a str,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record(&format!("milestones:{pid}"));
            Box::pin(async move { Ok(serde_json::json!([{"id":"m1"}])) })
        }
        fn list_work_logs<'a>(
            &'a self,
            _: &'a StaffProjectsActor,
            pid: &'a str,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record(&format!("worklogs:{pid}"));
            Box::pin(async move { Ok(serde_json::json!([{"id":"w1"}])) })
        }
        fn project_command<'a>(
            &'a self,
            cmd: &'a ProjectCommand,
        ) -> StaffProjectsFuture<'a, Value> {
            self.record(cmd.operation.as_str());
            self.commands.lock().unwrap().push(cmd.clone());
            Box::pin(async move { Ok(serde_json::json!({"ok":true})) })
        }
    }

    fn actor(scope: StaffProjectsScope) -> StaffProjectsActor {
        StaffProjectsActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            scope,
        }
    }

    fn holding() -> StaffProjectsActor {
        actor(StaffProjectsScope::Holding)
    }

    fn path(segments: &[&str]) -> Vec<String> {
        segments.iter().map(|s| (*s).to_owned()).collect()
    }

    #[tokio::test]
    async fn get_chain_matches_ts() {
        let fake = Fake::default();
        let who = holding();
        let data = execute_get(&fake, &who, &path(&["p1", "milestones"]))
            .await
            .unwrap();
        assert_eq!(data, serde_json::json!([{"id":"m1"}]));
        let data = execute_get(&fake, &who, &path(&["p1", "work-logs"]))
            .await
            .unwrap();
        assert_eq!(data, serde_json::json!([{"id":"w1"}]));
        let data = execute_get(&fake, &who, &path(&["p1"])).await.unwrap();
        assert_eq!(
            data,
            serde_json::json!({"project":{"id":"p1"},"members":[{"userId":"u1"}],"tasks":[]})
        );
        let data = execute_get(&fake, &who, &path(&[])).await.unwrap();
        assert_eq!(data, serde_json::json!([{"id":"p1"}]));
        assert_eq!(
            fake.calls.lock().unwrap().clone(),
            vec![
                "milestones:p1".to_owned(),
                "worklogs:p1".to_owned(),
                "get:p1".to_owned(),
                "members:p1".to_owned(),
                "tasks:p1".to_owned(),
                "list".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn post_chain_matches_ts_order_and_quirks() {
        let fake = Fake::default();
        let who = actor(StaffProjectsScope::Department {
            branch_slug: Some("main".into()),
            department_slug: "ops".into(),
        });
        // milestone.transition: p3==transition wins, scope spreads both slugs.
        let body =
            serde_json::json!({"action":"start","expectedVersion":1,"reason":" starting now "});
        execute_post(
            &fake,
            &who,
            &path(&["p1", "milestones", "m9", "transition"]),
            "k1",
            &body,
        )
        .await
        .unwrap();
        // work-log.review
        let body =
            serde_json::json!({"action":"approve","expectedVersion":2,"reason":"looks good"});
        execute_post(
            &fake,
            &who,
            &path(&["p1", "work-logs", "w9", "review"]),
            "k1",
            &body,
        )
        .await
        .unwrap();
        // work-log.save with len==3: recordId dropped (TS quirk).
        let body = serde_json::json!({"workDate":"2026-11-04","minutes":60});
        execute_post(&fake, &who, &path(&["p1", "work-logs", "w9"]), "k1", &body)
            .await
            .unwrap();
        // milestone.save len==2: recordId absent.
        let body = serde_json::json!({"title":" Ship it ","dueAt":"2026-12-01T09:00:00+07:00","ownerUserId":"u1"});
        execute_post(&fake, &who, &path(&["p1", "milestones"]), "k1", &body)
            .await
            .unwrap();
        // project.save len==1 on a holding-scoped actor shape check below.
        let body = serde_json::json!({"title":" New project ","extra":1});
        execute_post(&fake, &who, &path(&["p2"]), "k1", &body)
            .await
            .unwrap();

        let cmds = fake.commands.lock().unwrap().clone();
        assert_eq!(cmds.len(), 5);
        assert_eq!(cmds[0].operation, ProjectOperation::MilestoneTransition);
        assert_eq!(cmds[0].record_id.as_deref(), Some("m9"));
        assert_eq!(cmds[0].input["reason"], "starting now");
        assert_eq!(cmds[0].branch_slug.as_deref(), Some("main"));
        assert_eq!(cmds[0].department_slug.as_deref(), Some("ops"));
        assert_eq!(cmds[0].key, "k1");
        assert_eq!(cmds[1].operation, ProjectOperation::WorkLogReview);
        assert_eq!(cmds[1].record_id.as_deref(), Some("w9"));
        assert_eq!(cmds[2].operation, ProjectOperation::WorkLogSave);
        assert_eq!(cmds[2].record_id, None);
        assert_eq!(cmds[3].operation, ProjectOperation::MilestoneSave);
        assert_eq!(cmds[3].record_id, None);
        assert_eq!(cmds[3].input["title"], "Ship it");
        assert_eq!(cmds[3].input["expectedVersion"], 1);
        assert_eq!(
            cmds[3].input["reason"],
            "Milestone details reviewed by the project owner."
        );
        assert_eq!(cmds[4].operation, ProjectOperation::ProjectSave);
        assert_eq!(cmds[4].project_id.as_deref(), Some("p2"));
        assert!(cmds[4].input.get("extra").is_none());
        assert_eq!(cmds[4].input["memberUserIds"], serde_json::json!([]));
    }

    #[tokio::test]
    async fn post_unmatched_is_ts_404_and_holding_scope_has_no_slugs() {
        let fake = Fake::default();
        let err = execute_post(
            &fake,
            &holding(),
            &path(&["p1", "milestones", "m9", "bogus"]),
            "k1",
            &serde_json::json!({}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
        assert_eq!(err.message, "Staff action not found.");
        let err = execute_post(
            &fake,
            &holding(),
            &path(&["p1", "work-logs", "w9", "bogus"]),
            "k1",
            &serde_json::json!({}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "Staff action not found.");
        // Unknown two-segment action at len 2 falls to 404, not project.save.
        let err = execute_post(
            &fake,
            &holding(),
            &path(&["p1", "bogus"]),
            "k1",
            &serde_json::json!({"title":"Valid title"}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.message, "Staff action not found.");

        execute_post(
            &fake,
            &holding(),
            &path(&[]),
            "k1",
            &serde_json::json!({"title":"Root project"}),
        )
        .await
        .unwrap();
        let cmds = fake.commands.lock().unwrap().clone();
        assert_eq!(cmds.len(), 1);
        assert_eq!(cmds[0].operation, ProjectOperation::ProjectSave);
        assert_eq!(cmds[0].project_id, None);
        assert_eq!(cmds[0].branch_slug, None);
        assert_eq!(cmds[0].department_slug, None);
    }

    #[test]
    fn schemas_mirror_ts_zod() {
        // Strict milestone: unknown key, dup depends, bad dueAt, short title.
        let good = serde_json::json!({"title":"Ship it","dueAt":"2026-12-01T09:00:00Z","ownerUserId":"u1","dependsOnMilestoneIds":["a","b"],"parentMilestoneId":null});
        let parsed = parse_milestone(&good).unwrap();
        assert_eq!(parsed["parentMilestoneId"], Value::Null);
        let mut bad = good.clone();
        bad["extra"] = serde_json::json!(1);
        assert_eq!(parse_milestone(&bad).unwrap_err().code, "VALIDATION_FAILED");
        let dup = serde_json::json!({"title":"Ship it","dueAt":"2026-12-01T09:00:00Z","ownerUserId":"u1","dependsOnMilestoneIds":["a","a"]});
        assert_eq!(
            parse_milestone(&dup).unwrap_err().message,
            "Prerequisite milestones must be unique."
        );
        let no_offset =
            serde_json::json!({"title":"Ship it","dueAt":"2026-12-01T09:00:00","ownerUserId":"u1"});
        assert!(parse_milestone(&no_offset).is_err());
        let fake_date = serde_json::json!({"title":"Ship it","dueAt":"2026-02-30T09:00:00Z","ownerUserId":"u1"});
        assert!(parse_milestone(&fake_date).is_err());

        // Work log strict + real date.
        assert!(
            parse_work_log(&serde_json::json!({"workDate":"2026-02-30","minutes":60})).is_err()
        );
        assert!(parse_work_log(&serde_json::json!({"workDate":"2026-11-04","minutes":0})).is_err());
        assert!(
            parse_work_log(&serde_json::json!({"workDate":"2026-11-04","minutes":60,"x":1}))
                .is_err()
        );
        assert!(
            parse_work_log(
                &serde_json::json!({"workDate":"2026-11-04","minutes":1440,"expectedVersion":3})
            )
            .is_ok()
        );

        // Decisions.
        assert!(
            parse_work_log_decision(
                &serde_json::json!({"action":"maybe","expectedVersion":1,"reason":"because"})
            )
            .is_err()
        );
        assert!(parse_milestone_transition(&serde_json::json!({"action":"cancel","expectedVersion":1,"reason":"  no longer needed "})).is_ok());

        // Project: non-strict strip, defaults.
        let parsed =
            parse_project(&serde_json::json!({"title":"  Alpha  ","unknown":true})).unwrap();
        assert_eq!(parsed["title"], "Alpha");
        assert_eq!(parsed["description"], "");
        assert_eq!(parsed["expectedVersion"], 1);
        assert!(parse_project(&serde_json::json!({"title":"x"})).is_err());
        assert!(parse_project(&serde_json::json!([])).is_err());
    }
}
