//! Native handover-view GET read: pure projection plus the owner
//! staff-task versions SQL.
//!
//! Parity source is the retained TypeScript `handoverView`
//! (operations application/handover.ts): filter the work snapshot to
//! staff tasks and PMS records, resolve source versions, drop completed
//! work from before Bangkok midnight unless planned, sort
//! planned/blocked/newest, cap at 30, derive `defaultIds`, merge
//! recipients first-wins and keep the two unavailable reasons. Snapshot,
//! daily-plan, directory and PMS facts are composition ports supplied
//! through [`HandoverViewFacts`]; this module never mints them.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Byte-identical `FROM` span of the `operations_handover_view_versions`
/// owner statement planned in `notification_statement.rs`.
pub const VIEW_T_FROM: &str = "FROM (SELECT \"id\", \"company_id\", \"branch_id\", \"department_id\", \"title\", \"description\", \"creator_user_id\", \"assignee_user_id\", \"due_at\", \"project_id\", \"completion_note\", \"start_approvers_json\", \"completion_approvers_json\", \"state\", \"blocked_reason\", \"revision\", \"version\", \"template_id\", \"template_version\", \"schedule_id\", \"occurrence_at\", \"created_at\", \"updated_at\" FROM staff_tasks) t";

/// Byte-identical task-origin exclusion of the versions read: tasks born
/// from a conversation stay out of handovers.
pub const TASK_ORIGIN_ABSENT: &str =
    "AND NOT EXISTS(SELECT 1 FROM social_task_origins o WHERE o.task_id=t.id)";

/// Render the versions statement with planner `?` placeholders. No
/// request value reaches the SQL text; binds are company_id, then ids.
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

fn render_pg_placeholders(literal: &str) -> String {
    let mut next = 0usize;
    literal
        .chars()
        .map(|c| {
            if c == '?' {
                next += 1;
                format!("${next}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Staff-task versions for `company_id` on the caller's connection,
/// excluding conversation-origin tasks. Empty id list reads nothing.
pub async fn read_handover_versions(
    c: &mut PgConnection,
    company_id: &str,
    ids: &[String],
) -> Result<Vec<(String, i64)>, Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = render_pg_placeholders(&render_versions_sql(ids.len()));
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql)).bind(company_id);
    for id in ids {
        query = query.bind(id.as_str());
    }
    let rows = query.fetch_all(&mut *c).await?;
    rows.into_iter()
        .map(|row| Ok((row.try_get(0)?, row.try_get(1)?)))
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(Into::into)
}

/// Retained `bangkokToday`: UTC date of `now + 7h`, as `YYYY-MM-DD`.
pub fn bangkok_today(now_ms: i64) -> String {
    let days = (now_ms.div_euclid(1000) + 7 * 3600).div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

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

/// Unix ms of Bangkok midnight starting `date`.
pub fn bangkok_midnight_ms(date: &str) -> i64 {
    days_from_civil(date) * 86_400_000 - 7 * 3_600_000
}

/// One snapshot work item in the shape the retained projection reads.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HandoverSnapshotItem {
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

/// Retained `handoverKind`: nonblank blocker wins, then completed queue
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

/// One projected handover row. `nextAction` is omitted when absent,
/// mirroring `Response.json` dropping `undefined`; `blocker` is always
/// serialized because both retained snapshot producers (staff-task
/// `blockedReason`, PMS `taskView`) always set the key, carrying `null`
/// for unblocked work.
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
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HandoverStaffPerson {
    pub user_id: String,
    pub legal_name: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Composition facts for one read: the signed actor scope and clock,
/// the work snapshot, planned staff-task ids, resolved source versions
/// (staff tasks from [`read_handover_versions`], PMS records from the
/// readable-source port), both recipient lists and the snapshot's
/// unavailable sources.
#[derive(Clone, Debug, Default)]
pub struct HandoverViewFacts {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub now_ms: i64,
    pub snapshot: Vec<HandoverSnapshotItem>,
    pub planned_ids: Vec<String>,
    pub versions: Vec<(String, i64)>,
    pub staff_people: Vec<HandoverStaffPerson>,
    pub pms_people: Vec<HandoverPerson>,
    pub unavailable_sources: Vec<String>,
}

/// The exact `{data}` payload of the retained Next handover route.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoverViewData {
    pub date: String,
    pub owner_key: String,
    pub items: Vec<HandoverViewItem>,
    pub default_ids: Vec<String>,
    pub people: Vec<HandoverPerson>,
    pub unavailable: bool,
    pub reason: Option<String>,
}

/// Retained `peopleInScope`: exclude the actor, then keep only the
/// actor's department/branch when set; first row wins per user.
fn people_in_scope<'a>(
    actor_user: &str,
    actor_department: Option<&str>,
    actor_branch: Option<&str>,
    people: &'a [HandoverStaffPerson],
) -> Vec<&'a HandoverStaffPerson> {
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

/// The retained `handoverView` projection over composition facts.
pub fn project(facts: &HandoverViewFacts) -> HandoverViewData {
    let date = bangkok_today(facts.now_ms);
    let midnight = bangkok_midnight_ms(&date);
    let mut items: Vec<HandoverViewItem> = Vec::new();
    for item in &facts.snapshot {
        if !matches!(item.item_type.as_str(), "staff_task" | "pms")
            || item.status == "cancelled"
            || item.status == "draft"
        {
            continue;
        }
        let Some(source_version) = facts
            .versions
            .iter()
            .find(|(id, _)| id == &item.id)
            .map(|(_, version)| *version)
            .filter(|version| *version != 0)
        else {
            continue;
        };
        let kind = handover_kind(&item.queue, &item.status, item.blocker.as_deref());
        let planned = facts.planned_ids.iter().any(|id| id == &item.id);
        if kind == "completed" && item.updated_at < midnight && !planned {
            continue;
        }
        items.push(HandoverViewItem {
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
    items.sort_by(|a, b| {
        b.planned
            .cmp(&a.planned)
            .then_with(|| (b.kind == "blocked").cmp(&(a.kind == "blocked")))
            .then_with(|| b.updated_at.cmp(&a.updated_at))
    });
    items.truncate(30);

    let unavailable = items.is_empty();
    let suggested: Vec<&HandoverViewItem> = items
        .iter()
        .filter(|item| item.planned || item.kind == "blocked" || item.kind == "completed")
        .collect();
    let default_source: Vec<&HandoverViewItem> = if suggested.is_empty() {
        items.iter().take(3).collect()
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
        &facts.user_id,
        facts.department_id.as_deref(),
        facts.branch_id.as_deref(),
        &facts.staff_people,
    ) {
        if !seen.contains(&person.user_id.as_str()) {
            seen.push(person.user_id.as_str());
            people.push(HandoverPerson {
                id: person.user_id.clone(),
                name: person.legal_name.clone(),
            });
        }
    }
    for person in &facts.pms_people {
        if !seen.contains(&person.id.as_str()) {
            seen.push(person.id.as_str());
            people.push(person.clone());
        }
    }

    let reason = if unavailable && facts.unavailable_sources.iter().any(|s| s == "Tasks") {
        Some("Tasks are temporarily unavailable. Try again when they return.".to_owned())
    } else if unavailable {
        Some("No readable task work is available for a handover yet.".to_owned())
    } else {
        None
    };

    HandoverViewData {
        date,
        owner_key: serde_json::json!([facts.company_id, facts.user_id]).to_string(),
        items,
        default_ids,
        people,
        unavailable,
        reason,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, item_type: &str, status: &str, updated_at: i64) -> HandoverSnapshotItem {
        HandoverSnapshotItem {
            id: id.into(),
            item_type: item_type.into(),
            title: format!("title-{id}"),
            status: status.into(),
            updated_at,
            href: format!("/{item_type}/{id}"),
            ..HandoverSnapshotItem::default()
        }
    }

    #[test]
    fn bangkok_day_matches_the_retained_shift_and_slice() {
        // 2026-01-01T00:00:00Z is still 2026-01-01 in Bangkok (+07:00).
        assert_eq!(bangkok_today(1_767_225_600_000), "2026-01-01");
        // Bangkok midnight of 2026-01-01 is 2025-12-31T17:00:00Z.
        assert_eq!(bangkok_today(1_767_200_400_000), "2026-01-01");
        assert_eq!(bangkok_today(1_767_200_399_999), "2025-12-31");
        assert_eq!(bangkok_midnight_ms("2026-01-01"), 1_767_200_400_000);
    }

    #[test]
    fn versions_sql_keeps_the_planner_bytes_and_placeholder_count() {
        assert_eq!(
            render_versions_sql(2),
            format!(
                "SELECT t.id,t.version {VIEW_T_FROM}\n    WHERE t.company_id=? AND t.id IN (?,?)\n    {TASK_ORIGIN_ABSENT}"
            )
        );
        let pg = render_pg_placeholders(&render_versions_sql(2));
        assert!(pg.contains("t.company_id=$1 AND t.id IN ($2,$3)"));
        assert_eq!(pg.matches('$').count(), 3);
    }

    #[test]
    fn projection_filters_sorts_and_defaults_like_the_retained_view() {
        let now_ms = 1_767_225_600_000;
        let midnight = bangkok_midnight_ms(&bangkok_today(now_ms));
        let mut done_old = item("done-old", "staff_task", "completed", midnight - 1);
        done_old.queue = "completed".into();
        let mut blocked = item("blocked-1", "staff_task", "open", 10);
        blocked.blocker = Some("waiting on parts".into());
        let facts = HandoverViewFacts {
            company_id: "acme:001".into(),
            user_id: "u-1".into(),
            department_id: Some("d-1".into()),
            now_ms,
            snapshot: vec![
                done_old,
                item("plain-1", "staff_task", "open", 30),
                item("plain-2", "staff_task", "open", 20),
                blocked,
                item("draft-1", "staff_task", "draft", 99),
                item("other-1", "leave", "open", 99),
                item("pms-1", "pms", "open", 40),
                item("noversion-1", "staff_task", "open", 50),
                item("zero-1", "staff_task", "open", 60),
            ],
            planned_ids: vec!["plain-2".into()],
            versions: vec![
                ("done-old".into(), 1),
                ("plain-1".into(), 2),
                ("plain-2".into(), 3),
                ("blocked-1".into(), 4),
                ("pms-1".into(), 5),
                ("zero-1".into(), 0),
            ],
            staff_people: vec![
                HandoverStaffPerson {
                    user_id: "u-1".into(),
                    legal_name: "Self".into(),
                    ..HandoverStaffPerson::default()
                },
                HandoverStaffPerson {
                    user_id: "u-2".into(),
                    legal_name: "Two".into(),
                    branch_id: Some("b-1".into()),
                    department_id: Some("d-1".into()),
                },
                HandoverStaffPerson {
                    user_id: "u-3".into(),
                    legal_name: "Other Dept".into(),
                    department_id: Some("d-2".into()),
                    ..HandoverStaffPerson::default()
                },
            ],
            pms_people: vec![HandoverPerson {
                id: "u-2".into(),
                name: "Pms Two".into(),
            }],
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        let ids: Vec<&str> = view.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["plain-2", "blocked-1", "pms-1", "plain-1"]);
        assert_eq!(view.items[2].source_kind, "pms_record");
        assert_eq!(view.items[2].source_version, 5);
        assert_eq!(view.default_ids, ["plain-2", "blocked-1"]);
        assert_eq!(view.owner_key, "[\"acme:001\",\"u-1\"]");
        assert_eq!(view.date, "2026-01-01");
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
        let mut facts = HandoverViewFacts {
            company_id: "c".into(),
            user_id: "u".into(),
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        assert!(view.unavailable);
        assert_eq!(
            view.reason.as_deref(),
            Some("No readable task work is available for a handover yet.")
        );
        facts.unavailable_sources = vec!["Tasks".into()];
        assert_eq!(
            project(&facts).reason.as_deref(),
            Some("Tasks are temporarily unavailable. Try again when they return.")
        );
    }

    #[test]
    fn kind_priority_matches_the_retained_helper() {
        assert_eq!(handover_kind("completed", "completed", Some(" x ")), "blocked");
        assert_eq!(handover_kind("completed", "completed", Some("  ")), "completed");
        assert_eq!(handover_kind("todo", "completed", None), "pending");
    }

    #[test]
    fn wire_shape_keeps_null_blocker_and_omits_absent_next_action() {
        // Retained producers always set `blocker` (null when unblocked) and
        // omit `nextAction` when unset, so the wire carries `"blocker":null`
        // and no `nextAction` key on plain staff work.
        let mut blocked = item("blocked-1", "staff_task", "open", 10);
        blocked.blocker = Some("waiting on parts".into());
        blocked.next_action = Some("do it".into());
        let facts = HandoverViewFacts {
            company_id: "acme:001".into(),
            user_id: "u-1".into(),
            now_ms: 1_767_225_600_000,
            snapshot: vec![item("plain-1", "staff_task", "open", 30), blocked],
            versions: vec![("plain-1".into(), 2), ("blocked-1".into(), 4)],
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        assert_eq!(
            serde_json::to_string(&view.items).unwrap(),
            r#"[{"id":"blocked-1","title":"title-blocked-1","status":"open","updatedAt":10,"href":"/staff_task/blocked-1","nextAction":"do it","blocker":"waiting on parts","kind":"blocked","planned":false,"sourceVersion":4,"sourceKind":"staff_task"},{"id":"plain-1","title":"title-plain-1","status":"open","updatedAt":30,"href":"/staff_task/plain-1","blocker":null,"kind":"pending","planned":false,"sourceVersion":2,"sourceKind":"staff_task"}]"#
        );
    }

    #[test]
    fn projection_caps_at_thirty_and_defaults_to_the_first_three() {
        let snapshot: Vec<_> = (0..35)
            .map(|n| item(&format!("t-{n:02}"), "staff_task", "open", 100 - n))
            .collect();
        let versions: Vec<_> = snapshot
            .iter()
            .map(|row| (row.id.clone(), 1))
            .collect();
        let facts = HandoverViewFacts {
            company_id: "c".into(),
            user_id: "u".into(),
            now_ms: 1_767_225_600_000,
            snapshot,
            versions,
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        assert_eq!(view.items.len(), 30);
        assert_eq!(view.default_ids, ["t-00", "t-01", "t-02"]);
    }

    #[test]
    fn midnight_and_planned_completed_survive_and_cancelled_drops() {
        let now_ms = 1_767_225_600_000;
        let midnight = bangkok_midnight_ms(&bangkok_today(now_ms));
        let mut done_at_midnight = item("done-now", "staff_task", "completed", midnight);
        done_at_midnight.queue = "completed".into();
        let mut done_old_planned = item("done-old", "staff_task", "completed", midnight - 1);
        done_old_planned.queue = "completed".into();
        let facts = HandoverViewFacts {
            company_id: "c".into(),
            user_id: "u".into(),
            now_ms,
            snapshot: vec![
                done_at_midnight,
                done_old_planned,
                item("gone-1", "staff_task", "cancelled", 99),
            ],
            planned_ids: vec!["done-old".into()],
            versions: vec![
                ("done-now".into(), 1),
                ("done-old".into(), 2),
                ("gone-1".into(), 3),
            ],
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        let ids: Vec<&str> = view.items.iter().map(|i| i.id.as_str()).collect();
        // Planned sorts first; the at-midnight completion is not dropped.
        assert_eq!(ids, ["done-old", "done-now"]);
    }

    #[test]
    fn sort_ties_keep_the_snapshot_order() {
        let facts = HandoverViewFacts {
            company_id: "c".into(),
            user_id: "u".into(),
            now_ms: 1_767_225_600_000,
            snapshot: vec![
                item("b-1", "staff_task", "open", 50),
                item("a-1", "staff_task", "open", 50),
                item("c-1", "staff_task", "open", 50),
            ],
            versions: vec![
                ("b-1".into(), 1),
                ("a-1".into(), 1),
                ("c-1".into(), 1),
            ],
            ..HandoverViewFacts::default()
        };
        let view = project(&facts);
        let ids: Vec<&str> = view.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["b-1", "a-1", "c-1"]);
    }

    #[test]
    fn branch_scope_filters_and_empty_scope_strings_do_not() {
        let people = vec![HandoverStaffPerson {
            user_id: "u-2".into(),
            legal_name: "Two".into(),
            branch_id: Some("b-2".into()),
            department_id: Some("d-2".into()),
        }];
        let base = HandoverViewFacts {
            company_id: "c".into(),
            user_id: "u-1".into(),
            now_ms: 1_767_225_600_000,
            staff_people: people.clone(),
            ..HandoverViewFacts::default()
        };
        // Retained `!actor.departmentId` / `!actor.branchId`: an empty
        // string is unset, a set branch must match exactly.
        let mut facts = base.clone();
        facts.department_id = Some(String::new());
        facts.branch_id = Some("b-1".into());
        assert!(project(&facts).people.is_empty());
        facts.branch_id = None;
        assert_eq!(project(&facts).people.len(), 1);
        let mut facts = base;
        facts.branch_id = Some("b-2".into());
        assert_eq!(project(&facts).people.len(), 1);
    }
}
