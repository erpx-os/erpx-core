//! Pure domain contract for the native handover-view GET read.
//!
//! This is the native read half of
//! `GET /api/v1/holdings/{holdingSlug}/handover`. The retained TypeScript
//! `handoverView` (application/handover.ts) filters the work snapshot,
//! resolves task/PMS versions, sorts and projects one
//! `{date, ownerKey, items, defaultIds, people, unavailable, reason}` view;
//! this module owns that projection, the Bangkok-day math and the exact
//! owner version-read SQL head. No axum, sqlx, pool or I/O lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Serialize;

/// Byte-identical `FROM` span of the retired
/// `operations_handover_view_versions` owner statement in
/// `notification_statement.rs` (collaboration planner).
pub const VIEW_T_FROM: &str = "FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"department_id\", \"title\", \"description\", \"creator_user_id\", \"assignee_user_id\", \"due_at\", \"project_id\", \"completion_note\", \"start_approvers_json\", \"completion_approvers_json\", \"state\", \"blocked_reason\", \"revision\", \"version\", \"template_id\", \"template_version\", \"schedule_id\", \"occurrence_at\", \"created_at\", \"updated_at\" FROM staff_tasks) t";

/// Byte-identical task-origin exclusion of the retired view-versions read.
pub const TASK_ORIGIN_ABSENT: &str =
    "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)";

/// Render the owner versions statement head for a closed id list. No request
/// value reaches the SQL text: only the count of `?` placeholders. Ordered
/// binds are company_id, then the task ids.
pub fn render_versions_sql(id_count: usize) -> String {
    let mut sql = String::from("SELECT t.id,t.version ");
    sql.push_str(VIEW_T_FROM);
    sql.push_str("\n    WHERE t.company_id=? AND t.id IN (");
    for index in 0..id_count {
        if index > 0 {
            sql.push(',');
        }
        sql.push('?');
    }
    sql.push_str(")\n    ");
    sql.push_str(TASK_ORIGIN_ABSENT);
    sql
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_HANDOVER_VIEW_INVALID",
        "Use one bounded handover read.",
    )
}

/// Context identities use the same bounded character set as the
/// handover-acknowledgement read: never empty, at most 200 characters, no
/// whitespace, SQL metacharacters or placeholders.
fn validate_identity(value: &str) -> Result<(), BusinessError> {
    if value.is_empty()
        || value.chars().count() > 200
        || RecordId::new(value).is_err()
        || !value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return Err(invalid());
    }
    Ok(())
}

pub fn validate_actor(company: &str, user: &str) -> Result<(), BusinessError> {
    validate_identity(company)?;
    validate_identity(user)
}

/// Retained `bangkokToday`: the UTC calendar date of `now + 7h`, rendered
/// `YYYY-MM-DD`. Computed arithmetically (no tz database): the retained
/// implementation shifts the instant by the fixed +07:00 offset and slices
/// the ISO date.
pub fn bangkok_today(now_ms: i64) -> String {
    let shifted_seconds = now_ms.div_euclid(1000) + 7 * 3600;
    let days = shifted_seconds.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days-from-civil inverse (Howard Hinnant's algorithm), proleptic Gregorian.
fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100 + yoe / 400);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// Unix ms of Bangkok midnight starting `date`:
/// `Date.parse(date + "T00:00:00Z") - 7h` in the retained application.
pub fn bangkok_midnight_ms(date: &str) -> i64 {
    let days = days_from_civil(date);
    days * 86_400_000 - 7 * 3_600_000
}

fn days_from_civil(date: &str) -> i64 {
    let mut parts = date.split('-');
    let year: i64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1970);
    let month: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    let day: u32 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(1);
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + u64::from(day - 1);
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// One snapshot work item in the shape the retained projection reads. The
/// composition snapshot port supplies exactly these fields; the owner never
/// recomputes WorkItem hrefs or queues.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotItem {
    pub id: String,
    pub item_type: String,
    pub title: String,
    pub status: String,
    pub updated_at: i64,
    pub href: String,
    pub next_action: Option<String>,
    pub blocker: Option<String>,
    pub queue: String,
}

/// Retained `handoverKind`: a nonblank blocker wins, then a completed queue
/// with completed status, otherwise pending.
pub fn handover_kind(queue: &str, status: &str, blocker: Option<&str>) -> &'static str {
    if blocker.is_some_and(|value| !value.trim().is_empty()) {
        "blocked"
    } else if queue == "completed" && status == "completed" {
        "completed"
    } else {
        "pending"
    }
}

/// One projected handover row. Field order and camelCase names are the exact
/// `{data}` payload of the retained Next route. `nextAction` is omitted
/// when absent, mirroring `Response.json` dropping `undefined`; `blocker`
/// is always serialized because both retained snapshot producers
/// (staff-task `blockedReason`, PMS `taskView`) always set the key,
/// carrying `null` for unblocked work.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoverViewItem {
    pub id: String,
    pub title: String,
    pub status: String,
    pub updated_at: i64,
    pub href: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_action: Option<String>,
    pub blocker: Option<String>,
    pub kind: String,
    pub planned: bool,
    pub source_version: i64,
    pub source_kind: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct HandoverPerson {
    pub id: String,
    pub name: String,
}

/// One staff-directory row the retained `peopleInScope` filter reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffPersonFacts {
    pub user_id: String,
    pub legal_name: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The exact `{data}` payload the retained Next route returns.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoverView {
    pub date: String,
    pub owner_key: String,
    pub items: Vec<HandoverViewItem>,
    pub default_ids: Vec<String>,
    pub people: Vec<HandoverPerson>,
    pub unavailable: bool,
    pub reason: Option<String>,
}

/// Retained `peopleInScope`: exclude the actor, then keep only the actor's
/// department/branch when the actor carries one; first row wins per user.
pub fn people_in_scope<'a>(
    actor_user: &str,
    actor_department: Option<&str>,
    actor_branch: Option<&str>,
    people: &'a [StaffPersonFacts],
) -> Vec<&'a StaffPersonFacts> {
    let mut seen: Vec<&str> = Vec::new();
    let mut out = Vec::new();
    for person in people {
        if person.user_id == actor_user {
            continue;
        }
        if let Some(department) = actor_department.filter(|v| !v.is_empty())
            && person.department_id.as_deref() != Some(department)
        {
            continue;
        }
        if let Some(branch) = actor_branch.filter(|v| !v.is_empty())
            && person.branch_id.as_deref() != Some(branch)
        {
            continue;
        }
        if seen.contains(&person.user_id.as_str()) {
            continue;
        }
        seen.push(person.user_id.as_str());
        out.push(person);
    }
    out
}

/// The retained `handoverView` projection, byte for byte: task filtering,
/// completed-before-midnight exclusion, planned/blocked/updated sort, the
/// 30-row cap, suggested-first `defaultIds`, first-wins people merge and
/// the two unavailable reasons. `versions` holds the resolved source
/// version per surviving snapshot item id (staff tasks from the owner
/// read, PMS records from the readable-source port; unresolved ids are
/// absent and drop out, exactly as the retained `if (!sourceVersion)`.
#[allow(clippy::too_many_arguments)]
pub fn project(
    date: &str,
    company: &str,
    actor_user: &str,
    items: &[SnapshotItem],
    planned_ids: &[String],
    versions: &[(String, i64)],
    staff_people: &[StaffPersonFacts],
    actor_department: Option<&str>,
    actor_branch: Option<&str>,
    pms_people: &[HandoverPerson],
    unavailable_sources: &[String],
) -> HandoverView {
    let midnight = bangkok_midnight_ms(date);
    let mut projected: Vec<HandoverViewItem> = Vec::new();
    for item in items {
        if !matches!(item.item_type.as_str(), "staff_task" | "pms") {
            continue;
        }
        if item.status == "cancelled" || item.status == "draft" {
            continue;
        }
        let Some(source_version) = versions
            .iter()
            .find(|(id, _)| id == &item.id)
            .map(|(_, version)| *version)
            .filter(|version| *version != 0)
        else {
            continue;
        };
        let kind = handover_kind(&item.queue, &item.status, item.blocker.as_deref());
        let planned = planned_ids.iter().any(|id| id == &item.id);
        if kind == "completed" && item.updated_at < midnight && !planned {
            continue;
        }
        projected.push(HandoverViewItem {
            id: item.id.clone(),
            title: item.title.clone(),
            status: item.status.clone(),
            updated_at: item.updated_at,
            href: item.href.clone(),
            next_action: item.next_action.clone(),
            blocker: item.blocker.clone(),
            kind: kind.to_owned(),
            planned,
            source_version,
            source_kind: if item.item_type == "pms" {
                "pms_record".into()
            } else {
                "staff_task".into()
            },
        });
    }
    projected.sort_by(|a, b| {
        b.planned
            .cmp(&a.planned)
            .then_with(|| (b.kind == "blocked").cmp(&(a.kind == "blocked")))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    projected.truncate(30);

    let unavailable = projected.is_empty();
    let suggested: Vec<&HandoverViewItem> = projected
        .iter()
        .filter(|item| item.planned || item.kind == "blocked" || item.kind == "completed")
        .collect();
    let default_source: Vec<&HandoverViewItem> = if suggested.is_empty() {
        projected.iter().take(3).collect()
    } else {
        suggested
    };
    let default_ids: Vec<String> = default_source
        .iter()
        .take(5)
        .map(|item| item.id.clone())
        .collect();

    let mut people: Vec<HandoverPerson> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for person in people_in_scope(
        actor_user,
        actor_department,
        actor_branch,
        staff_people,
    ) {
        if !seen.contains(&person.user_id.as_str()) {
            seen.push(person.user_id.as_str());
            people.push(HandoverPerson {
                id: person.user_id.clone(),
                name: person.legal_name.clone(),
            });
        }
    }
    for person in pms_people {
        if !seen.contains(&person.id.as_str()) {
            seen.push(person.id.as_str());
            people.push(person.clone());
        }
    }

    let reason = if unavailable && unavailable_sources.iter().any(|s| s == "Tasks") {
        Some("Tasks are temporarily unavailable. Try again when they return.".to_owned())
    } else if projected.is_empty() {
        Some("No readable task work is available for a handover yet.".to_owned())
    } else {
        None
    };

    HandoverView {
        date: date.to_owned(),
        owner_key: serde_json::json!([company, actor_user]).to_string(),
        items: projected,
        default_ids,
        people,
        unavailable,
        reason,
    }
}

pub fn unavailable_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_HANDOVER_VIEW_UNAVAILABLE",
        "The native handover read is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, item_type: &str, status: &str, updated_at: i64) -> SnapshotItem {
        SnapshotItem {
            id: id.into(),
            item_type: item_type.into(),
            title: format!("title-{id}"),
            status: status.into(),
            updated_at,
            href: format!("/{item_type}/{id}"),
            next_action: None,
            blocker: None,
            queue: "todo".into(),
        }
    }

    #[test]
    fn bangkok_day_matches_the_retained_shift_and_slice() {
        // 2026-01-01T00:00:00Z is still 2026-01-01 in Bangkok (+07:00).
        assert_eq!(bangkok_today(1_767_225_600_000), "2026-01-01");
        // 2025-12-31T17:00:00Z is exactly Bangkok midnight of 2026-01-01.
        assert_eq!(bangkok_today(1_767_200_400_000), "2026-01-01");
        assert_eq!(bangkok_today(1_767_200_399_999), "2025-12-31");
        assert_eq!(bangkok_midnight_ms("2026-01-01"), 1_767_200_400_000);
    }

    #[test]
    fn kind_priority_matches_the_retained_helper() {
        assert_eq!(handover_kind("completed", "completed", Some(" x ")), "blocked");
        assert_eq!(handover_kind("completed", "completed", Some("  ")), "completed");
        assert_eq!(handover_kind("completed", "completed", None), "completed");
        assert_eq!(handover_kind("todo", "completed", None), "pending");
        assert_eq!(handover_kind("todo", "open", Some("wait")), "blocked");
    }

    #[test]
    fn versions_sql_keeps_the_retired_bytes_and_placeholder_count() {
        assert_eq!(
            render_versions_sql(2),
            format!(
                "SELECT t.id,t.version {VIEW_T_FROM}\n    WHERE t.company_id=? AND t.id IN (?,?)\n    {TASK_ORIGIN_ABSENT}"
            )
        );
        assert!(render_versions_sql(3).contains("IN (?,?,?)"));
    }

    #[test]
    fn projection_filters_sorts_and_defaults_like_the_retained_application() {
        let date = bangkok_today(1_767_225_600_000);
        let midnight = bangkok_midnight_ms(&date);
        let mut done_old = item("done-old", "staff_task", "completed", midnight - 1);
        done_old.queue = "completed".into();
        let mut blocked = item("blocked-1", "staff_task", "open", 10);
        blocked.blocker = Some("waiting on parts".into());
        let items = vec![
            done_old,
            item("plain-1", "staff_task", "open", 30),
            item("plain-2", "staff_task", "open", 20),
            blocked,
            item("draft-1", "staff_task", "draft", 99),
            item("other-1", "leave", "open", 99),
            item("pms-1", "pms", "open", 40),
            item("noversion-1", "staff_task", "open", 50),
        ];
        let versions = vec![
            ("done-old".into(), 1),
            ("plain-1".into(), 2),
            ("plain-2".into(), 3),
            ("blocked-1".into(), 4),
            ("pms-1".into(), 5),
        ];
        let view = project(
            &date,
            "acme:001",
            "u-1",
            &items,
            &["plain-2".to_owned()],
            &versions,
            &[
                StaffPersonFacts {
                    user_id: "u-1".into(),
                    legal_name: "Self".into(),
                    branch_id: None,
                    department_id: None,
                },
                StaffPersonFacts {
                    user_id: "u-2".into(),
                    legal_name: "Two".into(),
                    branch_id: Some("b-1".into()),
                    department_id: Some("d-1".into()),
                },
            ],
            Some("d-1"),
            None,
            &[HandoverPerson {
                id: "u-2".into(),
                name: "Pms Two".into(),
            }],
            &[],
        );
        // done-old excluded (completed before midnight, unplanned); draft,
        // other-type and versionless rows excluded; planned first, then
        // blocked, then newest.
        let ids: Vec<&str> = view.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["plain-2", "blocked-1", "pms-1", "plain-1"]);
        assert_eq!(
            view.items.iter().find(|i| i.id == "pms-1").unwrap().source_kind,
            "pms_record"
        );
        // Suggested = planned + blocked (newest-first order preserved).
        assert_eq!(view.default_ids, ["plain-2", "blocked-1"]);
        assert_eq!(view.owner_key, "[\"acme:001\",\"u-1\"]");
        // peopleInScope drops the actor; PMS duplicate loses first-wins.
        assert_eq!(
            view.people,
            [HandoverPerson {
                id: "u-2".into(),
                name: "Two".into()
            }]
        );
        assert!(!view.unavailable);
        assert_eq!(view.reason, None);
    }

    #[test]
    fn empty_projection_keeps_the_retained_reasons() {
        let view = project(
            "2026-01-01",
            "c",
            "u",
            &[],
            &[],
            &[],
            &[],
            None,
            None,
            &[],
            &["Tasks".to_owned()],
        );
        assert!(view.unavailable);
        assert_eq!(
            view.reason.as_deref(),
            Some("Tasks are temporarily unavailable. Try again when they return.")
        );
        let view = project("2026-01-01", "c", "u", &[], &[], &[], &[], None, None, &[], &[]);
        assert_eq!(
            view.reason.as_deref(),
            Some("No readable task work is available for a handover yet.")
        );
    }

    #[test]
    fn wire_shape_keeps_null_blocker_and_omits_absent_next_action() {
        // Retained producers always set `blocker` (null when unblocked)
        // and omit `nextAction` when unset, so the wire carries
        // `"blocker":null` and no `nextAction` key on plain staff work.
        let mut blocked = item("blocked-1", "staff_task", "open", 10);
        blocked.blocker = Some("waiting on parts".into());
        blocked.next_action = Some("do it".into());
        let view = project(
            "2026-01-01",
            "acme:001",
            "u-1",
            &[item("plain-1", "staff_task", "open", 30), blocked],
            &[],
            &[("plain-1".into(), 2), ("blocked-1".into(), 4)],
            &[],
            None,
            None,
            &[],
            &[],
        );
        assert_eq!(
            serde_json::to_string(&view.items).unwrap(),
            r#"[{"id":"blocked-1","title":"title-blocked-1","status":"open","updatedAt":10,"href":"/staff_task/blocked-1","nextAction":"do it","blocker":"waiting on parts","kind":"blocked","planned":false,"sourceVersion":4,"sourceKind":"staff_task"},{"id":"plain-1","title":"title-plain-1","status":"open","updatedAt":30,"href":"/staff_task/plain-1","blocker":null,"kind":"pending","planned":false,"sourceVersion":2,"sourceKind":"staff_task"}]"#
        );
    }

    #[test]
    fn empty_scope_is_unset_like_the_retained_people_in_scope() {
        // Retained TS (domain/handover.ts:30-31): `!actor.departmentId`
        // makes "" unset exactly like undefined; a blank " " is truthy
        // and still narrows. Oracle (Node): ""/"" -> all, ""/b-1 -> a,d,
        // " "/"" -> d only.
        let person = |id: &str, dept: Option<&str>, branch: Option<&str>| StaffPersonFacts {
            user_id: id.into(),
            legal_name: format!("name-{id}"),
            branch_id: branch.map(Into::into),
            department_id: dept.map(Into::into),
        };
        let people = vec![
            person("actor", Some(""), Some("")),
            person("a", Some("d-1"), Some("b-1")),
            person("b", None, None),
            person("c", Some(""), Some("")),
            person("d", Some(" "), Some("b-1")),
        ];
        let ids = |dept: Option<&str>, branch: Option<&str>| -> Vec<&str> {
            people_in_scope("actor", dept, branch, &people)
                .iter()
                .map(|p| p.user_id.as_str())
                .collect()
        };
        assert_eq!(ids(Some(""), Some("")), ["a", "b", "c", "d"]);
        assert_eq!(ids(None, None), ["a", "b", "c", "d"]);
        assert_eq!(ids(Some(""), Some("b-1")), ["a", "d"]);
        assert_eq!(ids(Some(" "), Some("")), ["d"]);
        assert_eq!(ids(Some("d-1"), Some("b-1")), ["a"]);
    }
}
