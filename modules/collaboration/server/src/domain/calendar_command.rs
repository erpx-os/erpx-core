//! Typed calendar write commands for the native calendar POST
//! migration (`.scratch/dev/rust-migration-baseline-20261212/
//! calendar-post-w24.md` §3.2), Slice 1 announcements
//! (`announcement.save`, `announcement.reschedule`,
//! `announcement.status`), Slice 2 invitation responses
//! (`appointment.respond`, `appointment.reminder.set`), Slice 3
//! appointment lifecycle (`appointment.save`, `appointment.reschedule`,
//! `appointment.status`) and Slice 4 preparation tasks and roster
//! shifts (`task.plan`, `task.complete`, `task.reschedule`,
//! `shift.reschedule`, OC514 §5.1).
//!
//! Parsing mirrors the retained zod members in
//! `modules/work-projection/ui/src/lib/calendar-domain.ts`
//! (`announcementInput` and the inline `announcement.reschedule` /
//! `announcement.status` members of `calendarCommandSchema`) field by
//! field, in schema order so the first validation failure matches:
//! `id` is 1..=180 chars of `[A-Za-z0-9:_.-]`, titles/contents are
//! trimmed before the 160 / 5000 UTF-16 length bounds, dates are real
//! ISO calendar dates, and `endDate >= startDate` is the member refine.
//! Unknown fields are stripped, exactly like the non-strict zod objects.
//! Every failure is the retained envelope's `VALIDATION_FAILED` (422)
//! with the first issue's message class.
use crate::domain::calendar_recurrence::{RecurrenceEndKind, RecurrenceFrequency};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

/// The retained `id` schema: 1..=180 chars from the key charset.
fn is_calendar_id(value: &str) -> bool {
    !value.is_empty()
        && utf16_len(value) <= 180
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if year < 0 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AnnouncementStatus {
    Published,
    Withdrawn,
}

impl AnnouncementStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            AnnouncementStatus::Published => "published",
            AnnouncementStatus::Withdrawn => "withdrawn",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppointmentResponse {
    Accepted,
    Tentative,
    Declined,
}

impl AppointmentResponse {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppointmentResponse::Accepted => "accepted",
            AppointmentResponse::Tentative => "tentative",
            AppointmentResponse::Declined => "declined",
        }
    }
}

/// The retained `scope` enum defaulting to `series` (zod
/// `.default("series")` materializes it into the parsed input even
/// when absent, hence into the receipt fingerprint).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AppointmentScope {
    Single,
    #[default]
    Series,
}

impl AppointmentScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppointmentScope::Single => "single",
            AppointmentScope::Series => "series",
        }
    }
}

/// The retained `appointment.status` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppointmentStatus {
    Cancelled,
    Completed,
    NoShow,
}

impl AppointmentStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppointmentStatus::Cancelled => "cancelled",
            AppointmentStatus::Completed => "completed",
            AppointmentStatus::NoShow => "no_show",
        }
    }
}

/// The retained reschedule/status `scope` enum. Unlike the respond
/// scope it has no zod default: absent stays absent, including in
/// the receipt fingerprint.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ChangeScope {
    Single,
    Future,
    Series,
}

impl ChangeScope {
    pub fn as_str(&self) -> &'static str {
        match self {
            ChangeScope::Single => "single",
            ChangeScope::Future => "future",
            ChangeScope::Series => "series",
        }
    }
}

/// The retained save `attendees[].attendance` enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AppointmentAttendance {
    Required,
    Optional,
}

impl AppointmentAttendance {
    pub fn as_str(&self) -> &'static str {
        match self {
            AppointmentAttendance::Required => "required",
            AppointmentAttendance::Optional => "optional",
        }
    }
}

/// One validated save attendee entry (`attendees[]` member).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppointmentAttendeeInput {
    pub user_id: String,
    pub attendance: AppointmentAttendance,
}

/// One validated save guest entry (`guests[]` member).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct AppointmentGuest {
    pub name: String,
    pub email: String,
    pub phone: String,
}

/// The retained save `recurrence` object with its zod defaults
/// materialized (`intervalCount`, `weekdays`, `endKind`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppointmentRecurrence {
    pub frequency: RecurrenceFrequency,
    pub interval_count: i64,
    pub weekdays: Vec<i64>,
    pub end_kind: RecurrenceEndKind,
    pub occurrence_count: Option<i64>,
    pub until_date: Option<String>,
}

/// The retained `task.complete` status enum (`clearanceCompletion`
/// in `people-payroll-ui/lib/retirement`), defaulting to
/// `completed`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TaskCompletionStatus {
    #[default]
    Completed,
    NotRequired,
}

impl TaskCompletionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            TaskCompletionStatus::Completed => "completed",
            TaskCompletionStatus::NotRequired => "not_required",
        }
    }
}

/// The retained clearance reference `kind` enum (strict object).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClearanceReferenceKind {
    Payroll,
    Expense,
    Invoice,
    Journal,
}

impl ClearanceReferenceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            ClearanceReferenceKind::Payroll => "payroll",
            ClearanceReferenceKind::Expense => "expense",
            ClearanceReferenceKind::Invoice => "invoice",
            ClearanceReferenceKind::Journal => "journal",
        }
    }
}

/// One validated clearance reference (`kind` + `id`, strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClearanceReference {
    pub kind: ClearanceReferenceKind,
    pub id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppointmentSaveInput {
    pub id: Option<String>,
    pub expected_version: Option<i64>,
    pub organizer_person_id: Option<String>,
    pub participant_ids: Vec<String>,
    pub attendees: Option<Vec<AppointmentAttendeeInput>>,
    pub title: String,
    pub description: String,
    pub start_local: Option<String>,
    pub end_local: Option<String>,
    pub all_day: bool,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
    /// Outer `None` is an absent member, inner `None` is the
    /// retained JSON `null` (delete the series row).
    pub recurrence: Option<Option<AppointmentRecurrence>>,
    pub timezone: String,
    pub location: String,
    pub meeting_url: String,
    pub private: bool,
    pub guests: Vec<AppointmentGuest>,
}

/// One validated calendar command (Slice 1 announcements, Slice 2
/// invitation responses, Slice 3 appointment lifecycle, Slice 4
/// preparation tasks and roster shifts). All twelve retained actions
/// parse here; transport (HTTP subpaths, gateway templates) and the
/// people-preparation / roster purchase boundaries stay with their
/// own slices (OC514 §5.3–5).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CalendarCommandKind {
    AnnouncementSave {
        id: Option<String>,
        expected_version: Option<i64>,
        audience_id: String,
        title: String,
        content: String,
        start_date: String,
        end_date: String,
    },
    AnnouncementReschedule {
        id: String,
        expected_version: i64,
        start_date: String,
        end_date: String,
    },
    AnnouncementStatus {
        id: String,
        expected_version: i64,
        status: AnnouncementStatus,
    },
    AppointmentRespond {
        id: String,
        expected_version: Option<i64>,
        response: AppointmentResponse,
        occurrence_id: Option<String>,
        scope: AppointmentScope,
    },
    /// `minutes: None` is the retained JSON `null` (clear the reminder).
    AppointmentReminderSet {
        id: String,
        expected_version: Option<i64>,
        minutes: Option<i64>,
    },
    AppointmentSave(Box<AppointmentSaveInput>),
    AppointmentReschedule {
        id: String,
        expected_version: i64,
        start_local: String,
        end_local: String,
        timezone: String,
        occurrence_id: Option<String>,
        scope: Option<ChangeScope>,
    },
    AppointmentStatusChange {
        id: String,
        expected_version: i64,
        status: AppointmentStatus,
        occurrence_id: Option<String>,
        scope: Option<ChangeScope>,
    },
    TaskPlan {
        id: String,
        expected_version: i64,
        /// JSON `null` (clear the due date) is `None`; the member
        /// itself is required.
        due_date: Option<String>,
        /// JSON `null` (unassign) is `None`; the member itself is
        /// required.
        assignee_id: Option<String>,
        responsibility: String,
    },
    /// Field order matches the retained schema shape
    /// (`...clearanceCompletion, id, expectedVersion`): the
    /// completion members precede `id` in the fingerprint.
    TaskComplete {
        status: TaskCompletionStatus,
        reason: String,
        references: Vec<ClearanceReference>,
        attachment_set_ids: Vec<String>,
        id: String,
        expected_version: i64,
    },
    TaskReschedule {
        id: String,
        expected_version: i64,
        due_date: String,
    },
    ShiftReschedule {
        id: String,
        expected_version: i64,
        date: String,
        start_time: String,
        end_time: String,
        reason: String,
    },
}

impl CalendarCommandKind {
    pub fn action(&self) -> &'static str {
        match self {
            CalendarCommandKind::AnnouncementSave { .. } => "announcement.save",
            CalendarCommandKind::AnnouncementReschedule { .. } => "announcement.reschedule",
            CalendarCommandKind::AnnouncementStatus { .. } => "announcement.status",
            CalendarCommandKind::AppointmentRespond { .. } => "appointment.respond",
            CalendarCommandKind::AppointmentReminderSet { .. } => "appointment.reminder.set",
            CalendarCommandKind::AppointmentSave(_) => "appointment.save",
            CalendarCommandKind::AppointmentReschedule { .. } => "appointment.reschedule",
            CalendarCommandKind::AppointmentStatusChange { .. } => "appointment.status",
            CalendarCommandKind::TaskPlan { .. } => "task.plan",
            CalendarCommandKind::TaskComplete { .. } => "task.complete",
            CalendarCommandKind::TaskReschedule { .. } => "task.reschedule",
            CalendarCommandKind::ShiftReschedule { .. } => "shift.reschedule",
        }
    }

    /// The retained dispatch operation name (`calendar.{action}`).
    pub fn operation(&self) -> String {
        format!("calendar.{}", self.action())
    }

    pub fn supplied_id(&self) -> Option<&str> {
        match self {
            CalendarCommandKind::AnnouncementSave { id, .. } => id.as_deref(),
            CalendarCommandKind::AppointmentSave(input) => input.id.as_deref(),
            CalendarCommandKind::AnnouncementReschedule { id, .. }
            | CalendarCommandKind::AnnouncementStatus { id, .. }
            | CalendarCommandKind::AppointmentRespond { id, .. }
            | CalendarCommandKind::AppointmentReminderSet { id, .. }
            | CalendarCommandKind::AppointmentReschedule { id, .. }
            | CalendarCommandKind::AppointmentStatusChange { id, .. }
            | CalendarCommandKind::TaskPlan { id, .. }
            | CalendarCommandKind::TaskComplete { id, .. }
            | CalendarCommandKind::TaskReschedule { id, .. }
            | CalendarCommandKind::ShiftReschedule { id, .. } => Some(id.as_str()),
        }
    }

    /// `("id" in input && input.id) || calendar-{key}` from the retained
    /// application dispatch.
    pub fn record_id(&self, key: &str) -> String {
        self.supplied_id()
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("calendar-{key}"))
    }

    /// The `write57` history action: the action name, plus `.{status}`
    /// when the retained input carries a `status` member.
    pub fn history_action(&self) -> String {
        match self {
            CalendarCommandKind::AnnouncementStatus { status, .. } => {
                format!("{}.{}", self.action(), status.as_str())
            }
            CalendarCommandKind::AppointmentStatusChange { status, .. } => {
                format!("{}.{}", self.action(), status.as_str())
            }
            // The retained parsed input always carries `status`
            // (zod default), so the history action always suffixes.
            CalendarCommandKind::TaskComplete { status, .. } => {
                format!("{}.{}", self.action(), status.as_str())
            }
            _ => self.action().to_owned(),
        }
    }

    /// Purchase purpose from the retained `calendarCommandPurpose`
    /// rule: `announcement.save`, `appointment.save`, a publish
    /// transition and a non-null reminder set are `new-work`;
    /// everything else here settles existing work. The Slice 4
    /// kinds never enter the manual `work.calendar` boundary: the
    /// retained people-preparation and roster wrappers both settle
    /// existing work (`purpose: "settle-existing"`).
    pub fn is_new_work(&self) -> bool {
        match self {
            CalendarCommandKind::AnnouncementSave { .. }
            | CalendarCommandKind::AppointmentSave(_) => true,
            CalendarCommandKind::AnnouncementStatus { status, .. } => {
                *status == AnnouncementStatus::Published
            }
            CalendarCommandKind::AppointmentReminderSet { minutes, .. } => minutes.is_some(),
            CalendarCommandKind::AnnouncementReschedule { .. }
            | CalendarCommandKind::AppointmentRespond { .. }
            | CalendarCommandKind::AppointmentReschedule { .. }
            | CalendarCommandKind::AppointmentStatusChange { .. }
            | CalendarCommandKind::TaskPlan { .. }
            | CalendarCommandKind::TaskComplete { .. }
            | CalendarCommandKind::TaskReschedule { .. }
            | CalendarCommandKind::ShiftReschedule { .. } => false,
        }
    }

    /// The zod output object in schema key order, serialized exactly as
    /// `JSON.stringify` would for the receipt fingerprint: optional
    /// absent members are omitted, unknown members were stripped at
    /// parse time, and trimmed strings carry their retained values.
    pub fn fingerprint_input_json(&self) -> String {
        let text = |value: &str| serde_json::to_string(value).unwrap_or_default();
        let mut fields = vec![format!("\"action\":{}", text(self.action()))];
        match self {
            CalendarCommandKind::AnnouncementSave {
                id,
                expected_version,
                audience_id,
                title,
                content,
                start_date,
                end_date,
            } => {
                if let Some(id) = id {
                    fields.push(format!("\"id\":{}", text(id)));
                }
                if let Some(version) = expected_version {
                    fields.push(format!("\"expectedVersion\":{version}"));
                }
                fields.push(format!("\"audienceId\":{}", text(audience_id)));
                fields.push(format!("\"title\":{}", text(title)));
                fields.push(format!("\"content\":{}", text(content)));
                fields.push(format!("\"startDate\":{}", text(start_date)));
                fields.push(format!("\"endDate\":{}", text(end_date)));
            }
            CalendarCommandKind::AnnouncementReschedule {
                id,
                expected_version,
                start_date,
                end_date,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"startDate\":{}", text(start_date)));
                fields.push(format!("\"endDate\":{}", text(end_date)));
            }
            CalendarCommandKind::AnnouncementStatus {
                id,
                expected_version,
                status,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"status\":{}", text(status.as_str())));
            }
            CalendarCommandKind::AppointmentRespond {
                id,
                expected_version,
                response,
                occurrence_id,
                scope,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                if let Some(version) = expected_version {
                    fields.push(format!("\"expectedVersion\":{version}"));
                }
                fields.push(format!("\"response\":{}", text(response.as_str())));
                if let Some(occurrence) = occurrence_id {
                    fields.push(format!("\"occurrenceId\":{}", text(occurrence)));
                }
                // The zod `.default("series")` materializes `scope`
                // into the parsed input, so it is always fingerprinted.
                fields.push(format!("\"scope\":{}", text(scope.as_str())));
            }
            CalendarCommandKind::AppointmentReminderSet {
                id,
                expected_version,
                minutes,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                if let Some(version) = expected_version {
                    fields.push(format!("\"expectedVersion\":{version}"));
                }
                match minutes {
                    Some(minutes) => fields.push(format!("\"minutes\":{minutes}")),
                    None => fields.push("\"minutes\":null".to_owned()),
                }
            }
            CalendarCommandKind::AppointmentSave(input) => {
                let AppointmentSaveInput {
                    id,
                    expected_version,
                    organizer_person_id,
                    participant_ids,
                    attendees,
                    title,
                    description,
                    start_local,
                    end_local,
                    all_day,
                    start_date,
                    end_date,
                    recurrence,
                    timezone,
                    location,
                    meeting_url,
                    private,
                    guests,
                } = &**input;
                if let Some(id) = id {
                    fields.push(format!("\"id\":{}", text(id)));
                }
                if let Some(version) = expected_version {
                    fields.push(format!("\"expectedVersion\":{version}"));
                }
                if let Some(organizer) = organizer_person_id {
                    fields.push(format!("\"organizerPersonId\":{}", text(organizer)));
                }
                let participants = participant_ids
                    .iter()
                    .map(|id| text(id))
                    .collect::<Vec<_>>()
                    .join(",");
                fields.push(format!("\"participantIds\":[{participants}]"));
                if let Some(attendees) = attendees {
                    let entries = attendees
                        .iter()
                        .map(|attendee| {
                            format!(
                                "{{\"userId\":{},\"attendance\":{}}}",
                                text(&attendee.user_id),
                                text(attendee.attendance.as_str())
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",");
                    fields.push(format!("\"attendees\":[{entries}]"));
                }
                fields.push(format!("\"title\":{}", text(title)));
                fields.push(format!("\"description\":{}", text(description)));
                if let Some(start) = start_local {
                    fields.push(format!("\"startLocal\":{}", text(start)));
                }
                if let Some(end) = end_local {
                    fields.push(format!("\"endLocal\":{}", text(end)));
                }
                fields.push(format!("\"allDay\":{all_day}"));
                if let Some(start) = start_date {
                    fields.push(format!("\"startDate\":{}", text(start)));
                }
                if let Some(end) = end_date {
                    fields.push(format!("\"endDate\":{}", text(end)));
                }
                match recurrence {
                    None => {}
                    Some(None) => fields.push("\"recurrence\":null".to_owned()),
                    Some(Some(rule)) => {
                        let weekdays = rule
                            .weekdays
                            .iter()
                            .map(|day| day.to_string())
                            .collect::<Vec<_>>()
                            .join(",");
                        let mut members = vec![
                            format!("\"frequency\":{}", text(rule.frequency.as_str())),
                            format!("\"intervalCount\":{}", rule.interval_count),
                            format!("\"weekdays\":[{weekdays}]"),
                            format!("\"endKind\":{}", text(rule.end_kind.as_str())),
                        ];
                        if let Some(count) = rule.occurrence_count {
                            members.push(format!("\"occurrenceCount\":{count}"));
                        }
                        if let Some(until) = &rule.until_date {
                            members.push(format!("\"untilDate\":{}", text(until)));
                        }
                        fields.push(format!("\"recurrence\":{{{}}}", members.join(",")));
                    }
                }
                fields.push(format!("\"timezone\":{}", text(timezone)));
                fields.push(format!("\"location\":{}", text(location)));
                fields.push(format!("\"meetingUrl\":{}", text(meeting_url)));
                fields.push(format!("\"private\":{private}"));
                let guest_entries = guests
                    .iter()
                    .map(|guest| {
                        format!(
                            "{{\"name\":{},\"email\":{},\"phone\":{}}}",
                            text(&guest.name),
                            text(&guest.email),
                            text(&guest.phone)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                fields.push(format!("\"guests\":[{guest_entries}]"));
            }
            CalendarCommandKind::AppointmentReschedule {
                id,
                expected_version,
                start_local,
                end_local,
                timezone,
                occurrence_id,
                scope,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"startLocal\":{}", text(start_local)));
                fields.push(format!("\"endLocal\":{}", text(end_local)));
                fields.push(format!("\"timezone\":{}", text(timezone)));
                if let Some(occurrence) = occurrence_id {
                    fields.push(format!("\"occurrenceId\":{}", text(occurrence)));
                }
                if let Some(scope) = scope {
                    fields.push(format!("\"scope\":{}", text(scope.as_str())));
                }
            }
            CalendarCommandKind::AppointmentStatusChange {
                id,
                expected_version,
                status,
                occurrence_id,
                scope,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"status\":{}", text(status.as_str())));
                if let Some(occurrence) = occurrence_id {
                    fields.push(format!("\"occurrenceId\":{}", text(occurrence)));
                }
                if let Some(scope) = scope {
                    fields.push(format!("\"scope\":{}", text(scope.as_str())));
                }
            }
            CalendarCommandKind::TaskPlan {
                id,
                expected_version,
                due_date,
                assignee_id,
                responsibility,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                match due_date {
                    Some(date) => fields.push(format!("\"dueDate\":{}", text(date))),
                    None => fields.push("\"dueDate\":null".to_owned()),
                }
                match assignee_id {
                    Some(assignee) => {
                        fields.push(format!("\"assigneeId\":{}", text(assignee)))
                    }
                    None => fields.push("\"assigneeId\":null".to_owned()),
                }
                fields.push(format!("\"responsibility\":{}", text(responsibility)));
            }
            CalendarCommandKind::TaskComplete {
                status,
                reason,
                references,
                attachment_set_ids,
                id,
                expected_version,
            } => {
                // Schema shape order: the spread clearance members
                // precede `id`/`expectedVersion`; zod defaults
                // materialize all four members into the fingerprint.
                fields.push(format!("\"status\":{}", text(status.as_str())));
                fields.push(format!("\"reason\":{}", text(reason)));
                let entries = references
                    .iter()
                    .map(|reference| {
                        format!(
                            "{{\"kind\":{},\"id\":{}}}",
                            text(reference.kind.as_str()),
                            text(&reference.id)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                fields.push(format!("\"references\":[{entries}]"));
                let sets = attachment_set_ids
                    .iter()
                    .map(|set| text(set))
                    .collect::<Vec<_>>()
                    .join(",");
                fields.push(format!("\"attachmentSetIds\":[{sets}]"));
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
            }
            CalendarCommandKind::TaskReschedule {
                id,
                expected_version,
                due_date,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"dueDate\":{}", text(due_date)));
            }
            CalendarCommandKind::ShiftReschedule {
                id,
                expected_version,
                date,
                start_time,
                end_time,
                reason,
            } => {
                fields.push(format!("\"id\":{}", text(id)));
                fields.push(format!("\"expectedVersion\":{expected_version}"));
                fields.push(format!("\"date\":{}", text(date)));
                fields.push(format!("\"startTime\":{}", text(start_time)));
                fields.push(format!("\"endTime\":{}", text(end_time)));
                fields.push(format!("\"reason\":{}", text(reason)));
            }
        }
        format!("{{{}}}", fields.join(","))
    }
}

/// The retained command receipt (`{id, version, status, warnings}`),
/// browser-validated at every action.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct CalendarCommandReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
    pub warnings: Vec<String>,
}

fn required_id(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<String, BusinessError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| is_calendar_id(value))
        .map(str::to_owned)
        .ok_or_else(|| validation("Required"))
}

fn optional_id(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    match object.get(name) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| is_calendar_id(text))
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| validation("Required")),
    }
}

fn positive_version(value: &Value) -> Option<i64> {
    let number = value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|float| {
                float.fract() == 0.0 && *float >= 1.0 && *float <= 9_007_199_254_740_991.0
            })
            .map(|float| float as i64)
    })?;
    (number >= 1).then_some(number)
}

fn required_version(object: &serde_json::Map<String, Value>) -> Result<i64, BusinessError> {
    object
        .get("expectedVersion")
        .and_then(positive_version)
        .ok_or_else(|| validation("Required"))
}

fn optional_version(object: &serde_json::Map<String, Value>) -> Result<Option<i64>, BusinessError> {
    match object.get("expectedVersion") {
        None => Ok(None),
        Some(value) => positive_version(value)
            .map(Some)
            .ok_or_else(|| validation("Required")),
    }
}

fn required_trimmed(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
    max_utf16: usize,
    message: &'static str,
) -> Result<String, BusinessError> {
    let text = object
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| validation("Required"))?;
    let trimmed = js_trim(text);
    if trimmed.is_empty() || utf16_len(trimmed) > max_utf16 {
        return Err(validation(message));
    }
    Ok(trimmed.to_owned())
}

fn required_date(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<String, BusinessError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| is_iso_date(text))
        .map(str::to_owned)
        .ok_or_else(|| validation("Required"))
}

/// The retained `localDateTime` schema: the
/// `^\d{4}-\d{2}-\d{2}T([01]\d|2[0-3]):[0-5]\d$` shape plus a real ISO
/// date part. No trimming: zod does not trim this member.
fn is_local_date_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13) || byte.is_ascii_digit())
    {
        return false;
    }
    let hour: u32 = value[11..13].parse().unwrap_or(99);
    let minute: u32 = value[14..16].parse().unwrap_or(99);
    hour <= 23 && minute <= 59 && is_iso_date(&value[0..10])
}

fn optional_local_date_time(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    match object.get(name) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| is_local_date_time(text))
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| validation("Required")),
    }
}

/// The retained `minutes` member: required, nullable, integral
/// `0..=10080`. JSON `null` clears the reminder (`None`).
fn required_minutes(
    object: &serde_json::Map<String, Value>,
) -> Result<Option<i64>, BusinessError> {
    match object.get("minutes") {
        Some(Value::Null) => Ok(None),
        Some(value) => {
            let number = value.as_i64().or_else(|| {
                value
                    .as_f64()
                    .filter(|float| float.fract() == 0.0)
                    .map(|float| float as i64)
            });
            match number.filter(|minutes| (0..=10080).contains(minutes)) {
                Some(minutes) => Ok(Some(minutes)),
                None => Err(validation("Required")),
            }
        }
        None => Err(validation("Required")),
    }
}

fn int_in_range(value: &Value, min: i64, max: i64) -> Option<i64> {
    let number = value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|float| float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_991.0)
            .map(|float| float as i64)
    })?;
    (min..=max).contains(&number).then_some(number)
}

/// The retained timezone member without an Intl lookup: a bounded
/// IANA-shaped name. An unknown-but-shaped name still fails at the
/// dispatch interval read, where PostgreSQL `AT TIME ZONE` is the
/// authority (the Slice 2 conversion deviation).
fn timezone_value(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    let shaped = !text.is_empty()
        && utf16_len(text) <= 80
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'+' | b'/' | b':' | b'.')
        });
    shaped.then(|| text.to_owned())
}

fn required_timezone(
    object: &serde_json::Map<String, Value>,
    fallback: Option<&str>,
) -> Result<String, BusinessError> {
    match object.get("timezone") {
        None => fallback
            .map(str::to_owned)
            .ok_or_else(|| validation("Required")),
        Some(value) => timezone_value(value)
            .ok_or_else(|| validation("Choose an IANA timezone.")),
    }
}

fn bool_with_default(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
    fallback: bool,
) -> Result<bool, BusinessError> {
    match object.get(name) {
        None => Ok(fallback),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(validation("Required")),
    }
}

fn trimmed_with_default(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
    max_utf16: usize,
) -> Result<String, BusinessError> {
    match object.get(name) {
        None => Ok(String::new()),
        Some(value) => {
            let text = value.as_str().ok_or_else(|| validation("Required"))?;
            let trimmed = js_trim(text);
            if utf16_len(trimmed) > max_utf16 {
                return Err(validation("Required"));
            }
            Ok(trimmed.to_owned())
        }
    }
}

fn guest_trimmed(
    member: &serde_json::Map<String, Value>,
    name: &'static str,
    max_utf16: usize,
    required: bool,
) -> Result<String, BusinessError> {
    match member.get(name) {
        None if !required => Ok(String::new()),
        _ => {
            let text = member
                .get(name)
                .and_then(Value::as_str)
                .ok_or_else(|| validation("Required"))?;
            let trimmed = js_trim(text);
            if (required && trimmed.is_empty()) || utf16_len(trimmed) > max_utf16 {
                return Err(validation("Required"));
            }
            Ok(trimmed.to_owned())
        }
    }
}

/// Retained guest email shape (`""` or a zod email). Zod permits a
/// single-label domain; the check here only refuses whitespace,
/// controls and a missing or repeated `@` separator.
fn is_email_shape(text: &str) -> bool {
    !text.is_empty()
        && !text.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
        && text.bytes().filter(|byte| *byte == b'@').count() == 1
        && text
            .split_once('@')
            .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty())
}

fn meeting_url_value(object: &serde_json::Map<String, Value>) -> Result<String, BusinessError> {
    match object.get("meetingUrl") {
        None => Ok(String::new()),
        Some(Value::String(text)) if text.is_empty() => Ok(String::new()),
        Some(Value::String(text)) => {
            let rest = text
                .strip_prefix("https://")
                .or_else(|| text.strip_prefix("http://"));
            let valid = rest.is_some_and(|host| {
                !host.is_empty()
                    && !text.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
                    && !host.starts_with('/')
            });
            if valid {
                Ok(text.clone())
            } else {
                Err(validation("Use an HTTP or HTTPS link."))
            }
        }
        Some(_) => Err(validation("Required")),
    }
}

fn required_local_date_time(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<String, BusinessError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| is_local_date_time(text))
        .map(str::to_owned)
        .ok_or_else(|| validation("Required"))
}

fn optional_change_scope(
    object: &serde_json::Map<String, Value>,
) -> Result<Option<ChangeScope>, BusinessError> {
    match object.get("scope") {
        None => Ok(None),
        Some(value) => match value.as_str() {
            Some("single") => Ok(Some(ChangeScope::Single)),
            Some("future") => Ok(Some(ChangeScope::Future)),
            Some("series") => Ok(Some(ChangeScope::Series)),
            _ => Err(validation("Required")),
        },
    }
}

fn id_list(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
    max_items: usize,
) -> Result<Vec<String>, BusinessError> {
    match object.get(name) {
        None => Ok(Vec::new()),
        Some(Value::Array(items)) if items.len() <= max_items => items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|text| is_calendar_id(text))
                    .map(str::to_owned)
                    .ok_or_else(|| validation("Required"))
            })
            .collect(),
        Some(_) => Err(validation("Required")),
    }
}

fn parse_recurrence(raw: &Value) -> Result<AppointmentRecurrence, BusinessError> {
    let object = raw.as_object().ok_or_else(|| validation("Required"))?;
    let frequency = match object.get("frequency").and_then(Value::as_str) {
        Some("daily") => RecurrenceFrequency::Daily,
        Some("weekly") => RecurrenceFrequency::Weekly,
        Some("monthly") => RecurrenceFrequency::Monthly,
        Some("yearly") => RecurrenceFrequency::Yearly,
        _ => return Err(validation("Required")),
    };
    let interval_count = match object.get("intervalCount") {
        None => 1,
        Some(value) => int_in_range(value, 1, 99).ok_or_else(|| validation("Required"))?,
    };
    let weekdays = match object.get("weekdays") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 7 => items
            .iter()
            .map(|item| int_in_range(item, 1, 7).ok_or_else(|| validation("Required")))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(validation("Required")),
    };
    let end_kind = match object.get("endKind") {
        None => RecurrenceEndKind::Never,
        Some(value) => match value.as_str() {
            Some("never") => RecurrenceEndKind::Never,
            Some("count") => RecurrenceEndKind::Count,
            Some("until") => RecurrenceEndKind::Until,
            _ => return Err(validation("Required")),
        },
    };
    let occurrence_count = match object.get("occurrenceCount") {
        None => None,
        Some(value) => Some(
            int_in_range(value, 1, 1000).ok_or_else(|| validation("Required"))?,
        ),
    };
    let until_date = match object.get("untilDate") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .filter(|text| is_iso_date(text))
                .map(str::to_owned)
                .ok_or_else(|| validation("Required"))?,
        ),
    };
    if end_kind == RecurrenceEndKind::Count && occurrence_count.is_none() {
        return Err(validation("Choose the number of occurrences."));
    }
    if end_kind == RecurrenceEndKind::Until && until_date.is_none() {
        return Err(validation("Choose a final date."));
    }
    Ok(AppointmentRecurrence {
        frequency,
        interval_count,
        weekdays,
        end_kind,
        occurrence_count,
        until_date,
    })
}

/// The retained `task.plan` responsibility member: required,
/// trimmed, at most 300 UTF-16 units, empty allowed (no zod min).
fn required_responsibility(
    object: &serde_json::Map<String, Value>,
) -> Result<String, BusinessError> {
    let text = object
        .get("responsibility")
        .and_then(Value::as_str)
        .ok_or_else(|| validation("Required"))?;
    let trimmed = js_trim(text);
    if utf16_len(trimmed) > 300 {
        return Err(validation("Required"));
    }
    Ok(trimmed.to_owned())
}

/// The retained nullable ISO-date member (`task.plan` `dueDate`):
/// the key must be present; JSON `null` is `None`.
fn required_nullable_date(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    match object.get(name) {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| is_iso_date(text))
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| validation("Required")),
        None => Err(validation("Required")),
    }
}

/// The retained nullable id member (`task.plan` `assigneeId`): the
/// key must be present; JSON `null` is `None`.
fn required_nullable_id(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<Option<String>, BusinessError> {
    match object.get(name) {
        Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_str()
            .filter(|text| is_calendar_id(text))
            .map(|text| Some(text.to_owned()))
            .ok_or_else(|| validation("Required")),
        None => Err(validation("Required")),
    }
}

/// The retained shift time shape: `^([01]\d|2[0-3]):[0-5]\d$`.
fn is_shift_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 2 || byte.is_ascii_digit())
    {
        return false;
    }
    let hour: u32 = value[0..2].parse().unwrap_or(99);
    let minute: u32 = value[3..5].parse().unwrap_or(99);
    hour <= 23 && minute <= 59
}

fn required_shift_time(
    object: &serde_json::Map<String, Value>,
    name: &'static str,
) -> Result<String, BusinessError> {
    object
        .get(name)
        .and_then(Value::as_str)
        .filter(|text| is_shift_time(text))
        .map(str::to_owned)
        .ok_or_else(|| validation("Required"))
}

/// One strict clearance reference: exactly `kind` and `id`, with
/// `id` 1..=180 UTF-16 units (no calendar-id charset, no trim).
fn parse_clearance_reference(raw: &Value) -> Result<ClearanceReference, BusinessError> {
    let object = raw.as_object().ok_or_else(|| validation("Required"))?;
    if object.len() != 2 || !object.contains_key("kind") || !object.contains_key("id") {
        return Err(validation("Required"));
    }
    let kind = match object.get("kind").and_then(Value::as_str) {
        Some("payroll") => ClearanceReferenceKind::Payroll,
        Some("expense") => ClearanceReferenceKind::Expense,
        Some("invoice") => ClearanceReferenceKind::Invoice,
        Some("journal") => ClearanceReferenceKind::Journal,
        _ => return Err(validation("Required")),
    };
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty() && utf16_len(text) <= 180)
        .map(str::to_owned)
        .ok_or_else(|| validation("Required"))?;
    Ok(ClearanceReference { kind, id })
}

fn date_range(start: &str, end: &str) -> Result<(), BusinessError> {
    if end < start {
        return Err(validation(
            "The visible end date must follow the start date.",
        ));
    }
    Ok(())
}

/// Parse one calendar command object. The caller has already run
/// the transport guards (product policy, then the per-resource prefix
/// check); an action outside the twelve retained members fails
/// closed here as `INVALID_CALENDAR_ACTION` rather than dispatching.
pub fn parse_calendar_command(raw: &Value) -> Result<CalendarCommandKind, BusinessError> {
    let object = raw.as_object().ok_or_else(|| {
        BusinessError::invalid(
            "INVALID_CALENDAR_ACTION",
            "Use an action for this calendar resource.",
        )
    })?;
    match object.get("action").and_then(Value::as_str) {
        Some("announcement.save") => {
            let id = optional_id(object, "id")?;
            let expected_version = optional_version(object)?;
            let audience_id = required_id(object, "audienceId")?;
            let title = required_trimmed(object, "title", 160, "Required")?;
            let content = required_trimmed(object, "content", 5000, "Required")?;
            let start_date = required_date(object, "startDate")?;
            let end_date = required_date(object, "endDate")?;
            date_range(&start_date, &end_date)?;
            Ok(CalendarCommandKind::AnnouncementSave {
                id,
                expected_version,
                audience_id,
                title,
                content,
                start_date,
                end_date,
            })
        }
        Some("announcement.reschedule") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let start_date = required_date(object, "startDate")?;
            let end_date = required_date(object, "endDate")?;
            date_range(&start_date, &end_date)?;
            Ok(CalendarCommandKind::AnnouncementReschedule {
                id,
                expected_version,
                start_date,
                end_date,
            })
        }
        Some("announcement.status") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let status = match object.get("status").and_then(Value::as_str) {
                Some("published") => AnnouncementStatus::Published,
                Some("withdrawn") => AnnouncementStatus::Withdrawn,
                _ => return Err(validation("Required")),
            };
            Ok(CalendarCommandKind::AnnouncementStatus {
                id,
                expected_version,
                status,
            })
        }
        Some("appointment.respond") => {
            let id = required_id(object, "id")?;
            let expected_version = optional_version(object)?;
            let response = match object.get("response").and_then(Value::as_str) {
                Some("accepted") => AppointmentResponse::Accepted,
                Some("tentative") => AppointmentResponse::Tentative,
                Some("declined") => AppointmentResponse::Declined,
                _ => return Err(validation("Required")),
            };
            let occurrence_id = optional_local_date_time(object, "occurrenceId")?;
            let scope = match object.get("scope") {
                None => AppointmentScope::Series,
                Some(value) => match value.as_str() {
                    Some("single") => AppointmentScope::Single,
                    Some("series") => AppointmentScope::Series,
                    _ => return Err(validation("Required")),
                },
            };
            Ok(CalendarCommandKind::AppointmentRespond {
                id,
                expected_version,
                response,
                occurrence_id,
                scope,
            })
        }
        Some("appointment.reminder.set") => {
            let id = required_id(object, "id")?;
            let expected_version = optional_version(object)?;
            let minutes = required_minutes(object)?;
            Ok(CalendarCommandKind::AppointmentReminderSet {
                id,
                expected_version,
                minutes,
            })
        }
        Some("appointment.save") => {
            let id = optional_id(object, "id")?;
            let expected_version = optional_version(object)?;
            let organizer_person_id = optional_id(object, "organizerPersonId")?;
            let participant_ids = id_list(object, "participantIds", 100)?;
            let attendees = match object.get("attendees") {
                None => None,
                Some(Value::Array(items)) if items.len() <= 100 => Some(
                    items
                        .iter()
                        .map(|item| {
                            let member =
                                item.as_object().ok_or_else(|| validation("Required"))?;
                            let user_id = required_id(member, "userId")?;
                            let attendance = match member.get("attendance").and_then(Value::as_str)
                            {
                                Some("required") => AppointmentAttendance::Required,
                                Some("optional") => AppointmentAttendance::Optional,
                                _ => return Err(validation("Required")),
                            };
                            Ok(AppointmentAttendeeInput {
                                user_id,
                                attendance,
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                ),
                Some(_) => return Err(validation("Required")),
            };
            let title = required_trimmed(object, "title", 160, "Required")?;
            let description = trimmed_with_default(object, "description", 3000)?;
            let start_local = optional_local_date_time(object, "startLocal")?;
            let end_local = optional_local_date_time(object, "endLocal")?;
            let all_day = bool_with_default(object, "allDay", false)?;
            let start_date = match object.get("startDate") {
                None => None,
                Some(value) => Some(
                    value
                        .as_str()
                        .filter(|text| is_iso_date(text))
                        .map(str::to_owned)
                        .ok_or_else(|| validation("Required"))?,
                ),
            };
            let end_date = match object.get("endDate") {
                None => None,
                Some(value) => Some(
                    value
                        .as_str()
                        .filter(|text| is_iso_date(text))
                        .map(str::to_owned)
                        .ok_or_else(|| validation("Required"))?,
                ),
            };
            let recurrence = match object.get("recurrence") {
                None => None,
                Some(Value::Null) => Some(None),
                Some(value) => Some(Some(parse_recurrence(value)?)),
            };
            let timezone = required_timezone(object, Some("Asia/Bangkok"))?;
            let location = trimmed_with_default(object, "location", 300)?;
            let meeting_url = meeting_url_value(object)?;
            let private = bool_with_default(object, "private", true)?;
            let guests = match object.get("guests") {
                None => Vec::new(),
                Some(Value::Array(items)) if items.len() <= 30 => items
                    .iter()
                    .map(|item| {
                        let member =
                            item.as_object().ok_or_else(|| validation("Required"))?;
                        let name = guest_trimmed(member, "name", 120, true)?;
                        let email = match member.get("email") {
                            None => String::new(),
                            Some(Value::String(text)) if text.is_empty() => String::new(),
                            Some(Value::String(text)) if is_email_shape(text) => {
                                text.clone()
                            }
                            Some(_) => return Err(validation("Required")),
                        };
                        let phone = guest_trimmed(member, "phone", 80, false)?;
                        Ok(AppointmentGuest {
                            name,
                            email,
                            phone,
                        })
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(validation("Required")),
            };
            let timed_valid = start_local.is_some() && end_local.is_some();
            let all_day_valid = matches!(
                (&start_date, &end_date),
                (Some(start), Some(end)) if end.as_str() > start.as_str()
            );
            if if all_day { all_day_valid } else { timed_valid } {
                Ok(CalendarCommandKind::AppointmentSave(Box::new(
                    AppointmentSaveInput {
                        id,
                        expected_version,
                        organizer_person_id,
                        participant_ids,
                        attendees,
                        title,
                        description,
                        start_local,
                        end_local,
                        all_day,
                        start_date,
                        end_date,
                        recurrence,
                        timezone,
                        location,
                        meeting_url,
                        private,
                        guests,
                    },
                )))
            } else {
                Err(validation("Choose a valid start and end."))
            }
        }
        Some("appointment.reschedule") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let start_local = required_local_date_time(object, "startLocal")?;
            let end_local = required_local_date_time(object, "endLocal")?;
            let timezone = required_timezone(object, None)?;
            let occurrence_id = optional_local_date_time(object, "occurrenceId")?;
            let scope = optional_change_scope(object)?;
            Ok(CalendarCommandKind::AppointmentReschedule {
                id,
                expected_version,
                start_local,
                end_local,
                timezone,
                occurrence_id,
                scope,
            })
        }
        Some("appointment.status") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let status = match object.get("status").and_then(Value::as_str) {
                Some("cancelled") => AppointmentStatus::Cancelled,
                Some("completed") => AppointmentStatus::Completed,
                Some("no_show") => AppointmentStatus::NoShow,
                _ => return Err(validation("Required")),
            };
            let occurrence_id = optional_local_date_time(object, "occurrenceId")?;
            let scope = optional_change_scope(object)?;
            Ok(CalendarCommandKind::AppointmentStatusChange {
                id,
                expected_version,
                status,
                occurrence_id,
                scope,
            })
        }
        Some("task.reschedule") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let due_date = required_date(object, "dueDate")?;
            Ok(CalendarCommandKind::TaskReschedule {
                id,
                expected_version,
                due_date,
            })
        }
        Some("shift.reschedule") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let date = required_date(object, "date")?;
            let start_time = required_shift_time(object, "startTime")?;
            let end_time = required_shift_time(object, "endTime")?;
            let reason = trimmed_with_default(object, "reason", 1000)?;
            Ok(CalendarCommandKind::ShiftReschedule {
                id,
                expected_version,
                date,
                start_time,
                end_time,
                reason,
            })
        }
        Some("task.plan") => {
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            let due_date = required_nullable_date(object, "dueDate")?;
            let assignee_id = required_nullable_id(object, "assigneeId")?;
            let responsibility = required_responsibility(object)?;
            Ok(CalendarCommandKind::TaskPlan {
                id,
                expected_version,
                due_date,
                assignee_id,
                responsibility,
            })
        }
        Some("task.complete") => {
            // Schema shape order: spread clearance members first.
            let status = match object.get("status") {
                None => TaskCompletionStatus::Completed,
                Some(value) => match value.as_str() {
                    Some("completed") => TaskCompletionStatus::Completed,
                    Some("not_required") => TaskCompletionStatus::NotRequired,
                    _ => return Err(validation("Required")),
                },
            };
            let reason = trimmed_with_default(object, "reason", 2000)?;
            let references = match object.get("references") {
                None => Vec::new(),
                Some(Value::Array(items)) if items.len() <= 30 => items
                    .iter()
                    .map(parse_clearance_reference)
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(validation("Required")),
            };
            let attachment_set_ids = match object.get("attachmentSetIds") {
                None => Vec::new(),
                Some(Value::Array(items)) if items.len() <= 20 => items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .filter(|text| !text.is_empty())
                            .map(str::to_owned)
                            .ok_or_else(|| validation("Required"))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                Some(_) => return Err(validation("Required")),
            };
            let id = required_id(object, "id")?;
            let expected_version = required_version(object)?;
            Ok(CalendarCommandKind::TaskComplete {
                status,
                reason,
                references,
                attachment_set_ids,
                id,
                expected_version,
            })
        }
        _ => Err(BusinessError::invalid(
            "INVALID_CALENDAR_ACTION",
            "Use an action for this calendar resource.",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn save_parses_trimmed_bounded_fields_and_strips_unknown() {
        let kind = parse_calendar_command(&json!({
            "action": "announcement.save",
            "audienceId": "company-1",
            "title": "  Holiday notice  ",
            "content": "  Closed on Friday. ",
            "startDate": "2026-12-24",
            "endDate": "2026-12-26",
            "surprise": true
        }))
        .unwrap();
        assert_eq!(
            kind,
            CalendarCommandKind::AnnouncementSave {
                id: None,
                expected_version: None,
                audience_id: "company-1".into(),
                title: "Holiday notice".into(),
                content: "Closed on Friday.".into(),
                start_date: "2026-12-24".into(),
                end_date: "2026-12-26".into(),
            }
        );
        assert_eq!(kind.action(), "announcement.save");
        assert_eq!(kind.operation(), "calendar.announcement.save");
        assert_eq!(kind.record_id("key-0001"), "calendar-key-0001");
        assert!(kind.is_new_work());
        assert_eq!(
            kind.fingerprint_input_json(),
            r#"{"action":"announcement.save","audienceId":"company-1","title":"Holiday notice","content":"Closed on Friday.","startDate":"2026-12-24","endDate":"2026-12-26"}"#
        );
    }

    #[test]
    fn save_with_id_and_version_keeps_schema_key_order() {
        let kind = parse_calendar_command(&json!({
            "action": "announcement.save",
            "id": "ann-1",
            "expectedVersion": 2,
            "audienceId": "branch-1",
            "title": "T",
            "content": "C",
            "startDate": "2026-01-01",
            "endDate": "2026-01-01"
        }))
        .unwrap();
        assert_eq!(kind.record_id("key-0001"), "ann-1");
        assert_eq!(
            kind.fingerprint_input_json(),
            r#"{"action":"announcement.save","id":"ann-1","expectedVersion":2,"audienceId":"branch-1","title":"T","content":"C","startDate":"2026-01-01","endDate":"2026-01-01"}"#
        );
    }

    #[test]
    fn reschedule_and_status_parse_with_purposes() {
        let reschedule = parse_calendar_command(&json!({
            "action": "announcement.reschedule", "id": "ann-1", "expectedVersion": 3,
            "startDate": "2026-02-01", "endDate": "2026-02-02"
        }))
        .unwrap();
        assert_eq!(reschedule.action(), "announcement.reschedule");
        assert!(!reschedule.is_new_work());
        assert_eq!(reschedule.history_action(), "announcement.reschedule");

        let publish = parse_calendar_command(&json!({
            "action": "announcement.status", "id": "ann-1", "expectedVersion": 1,
            "status": "published"
        }))
        .unwrap();
        assert!(publish.is_new_work());
        assert_eq!(publish.history_action(), "announcement.status.published");

        let withdraw = parse_calendar_command(&json!({
            "action": "announcement.status", "id": "ann-1", "expectedVersion": 1,
            "status": "withdrawn"
        }))
        .unwrap();
        assert!(!withdraw.is_new_work());
        assert_eq!(withdraw.history_action(), "announcement.status.withdrawn");
        assert_eq!(
            withdraw.fingerprint_input_json(),
            r#"{"action":"announcement.status","id":"ann-1","expectedVersion":1,"status":"withdrawn"}"#
        );
    }

    #[test]
    fn invalid_members_fail_validation_with_date_refine_message() {
        let cases = [
            // end before start hits the retained refine message.
            (
                json!({"action":"announcement.save","audienceId":"c1","title":"T","content":"C","startDate":"2026-12-26","endDate":"2026-12-24"}),
                "The visible end date must follow the start date.",
            ),
            (
                json!({"action":"announcement.reschedule","id":"a1","expectedVersion":1,"startDate":"2026-13-01","endDate":"2026-12-01"}),
                "Required",
            ),
            (
                json!({"action":"announcement.save","audienceId":"bad id","title":"T","content":"C","startDate":"2026-12-01","endDate":"2026-12-02"}),
                "Required",
            ),
            (
                json!({"action":"announcement.save","audienceId":"c1","title":"   ","content":"C","startDate":"2026-12-01","endDate":"2026-12-02"}),
                "Required",
            ),
            (
                json!({"action":"announcement.save","audienceId":"c1","title":"T","content":"C","startDate":"2026-02-30","endDate":"2026-12-02"}),
                "Required",
            ),
            (
                json!({"action":"announcement.status","id":"a1","expectedVersion":0,"status":"published"}),
                "Required",
            ),
            (
                json!({"action":"announcement.status","id":"a1","expectedVersion":1.5,"status":"published"}),
                "Required",
            ),
            (
                json!({"action":"announcement.status","id":"a1","expectedVersion":1,"status":"draft"}),
                "Required",
            ),
            (
                json!({"action":"announcement.save","id":null,"audienceId":"c1","title":"T","content":"C","startDate":"2026-12-01","endDate":"2026-12-02"}),
                "Required",
            ),
        ];
        for (raw, message) in cases {
            let error = parse_calendar_command(&raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{raw}");
            assert_eq!(error.message, message, "{raw}");
        }
        let too_long = "x".repeat(161);
        let error = parse_calendar_command(&json!({
            "action":"announcement.save","audienceId":"c1","title":too_long,
            "content":"C","startDate":"2026-12-01","endDate":"2026-12-02"
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        // Unknown actions never dispatch from the domain parser.
        for raw in [
            json!({"action":"task.delete"}),
            json!({"id":"a1"}),
            json!(["announcement.save"]),
        ] {
            let error = parse_calendar_command(&raw).unwrap_err();
            assert_eq!(error.code, "INVALID_CALENDAR_ACTION", "{raw}");
            assert_eq!(error.message, "Use an action for this calendar resource.");
        }
    }

    #[test]
    fn respond_parses_with_materialized_series_scope_in_fingerprint() {
        let kind = parse_calendar_command(&json!({
            "action": "appointment.respond",
            "id": "appt-1",
            "response": "accepted"
        }))
        .unwrap();
        assert_eq!(
            kind,
            CalendarCommandKind::AppointmentRespond {
                id: "appt-1".into(),
                expected_version: None,
                response: AppointmentResponse::Accepted,
                occurrence_id: None,
                scope: AppointmentScope::Series,
            }
        );
        assert_eq!(kind.action(), "appointment.respond");
        assert_eq!(kind.operation(), "calendar.appointment.respond");
        assert_eq!(kind.supplied_id(), Some("appt-1"));
        assert_eq!(kind.record_id("key-0001"), "appt-1");
        assert!(!kind.is_new_work());
        assert_eq!(kind.history_action(), "appointment.respond");
        // Absent scope still fingerprints as the zod default.
        assert_eq!(
            kind.fingerprint_input_json(),
            r#"{"action":"appointment.respond","id":"appt-1","response":"accepted","scope":"series"}"#
        );

        let single = parse_calendar_command(&json!({
            "action": "appointment.respond",
            "id": "appt-1",
            "expectedVersion": 4,
            "response": "tentative",
            "occurrenceId": "2026-12-01T09:00",
            "scope": "single",
            "surprise": true
        }))
        .unwrap();
        assert_eq!(
            single.fingerprint_input_json(),
            r#"{"action":"appointment.respond","id":"appt-1","expectedVersion":4,"response":"tentative","occurrenceId":"2026-12-01T09:00","scope":"single"}"#
        );
        assert_eq!(
            parse_calendar_command(&json!({
                "action":"appointment.respond","id":"a1","response":"declined","scope":"series"
            }))
            .unwrap()
            .fingerprint_input_json(),
            r#"{"action":"appointment.respond","id":"a1","response":"declined","scope":"series"}"#
        );
    }

    #[test]
    fn reminder_set_parses_nullable_minutes_bounds_and_purpose() {
        for (minutes, new_work) in [(json!(0), true), (json!(10080), true), (json!(null), false)] {
            let kind = parse_calendar_command(&json!({
                "action": "appointment.reminder.set",
                "id": "appt-1",
                "minutes": minutes
            }))
            .unwrap();
            assert_eq!(kind.action(), "appointment.reminder.set");
            assert_eq!(kind.is_new_work(), new_work, "{minutes}");
            assert_eq!(kind.history_action(), "appointment.reminder.set");
            assert_eq!(kind.supplied_id(), Some("appt-1"));
        }
        let null_kind = parse_calendar_command(&json!({
            "action":"appointment.reminder.set","id":"appt-1","minutes":null
        }))
        .unwrap();
        assert_eq!(
            null_kind.fingerprint_input_json(),
            r#"{"action":"appointment.reminder.set","id":"appt-1","minutes":null}"#
        );
        let set_kind = parse_calendar_command(&json!({
            "action":"appointment.reminder.set","id":"appt-1","expectedVersion":2,"minutes":15
        }))
        .unwrap();
        assert_eq!(
            set_kind.fingerprint_input_json(),
            r#"{"action":"appointment.reminder.set","id":"appt-1","expectedVersion":2,"minutes":15}"#
        );
    }

    #[test]
    fn respond_and_reminder_reject_invalid_members() {
        let cases = [
            json!({"action":"appointment.respond","id":"a1","response":"maybe"}),
            json!({"action":"appointment.respond","id":"a1"}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","scope":"future"}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","scope":null}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","occurrenceId":"2026-02-30T09:00"}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","occurrenceId":"2026-01-01T24:00"}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","occurrenceId":"2026-01-01 09:00"}),
            json!({"action":"appointment.respond","id":"a1","response":"accepted","occurrenceId":null}),
            json!({"action":"appointment.respond","id":"a1","expectedVersion":0,"response":"accepted"}),
            json!({"action":"appointment.reminder.set","id":"a1"}),
            json!({"action":"appointment.reminder.set","id":"a1","minutes":-1}),
            json!({"action":"appointment.reminder.set","id":"a1","minutes":10081}),
            json!({"action":"appointment.reminder.set","id":"a1","minutes":1.5}),
            json!({"action":"appointment.reminder.set","id":"a1","minutes":"15"}),
            json!({"action":"appointment.reminder.set","id":"a1","minutes":true}),
        ];
        for raw in cases {
            let error = parse_calendar_command(&raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{raw}");
            assert_eq!(error.message, "Required", "{raw}");
        }
        // A DST-gap-shaped string is valid at parse time; its validity
        // is a dispatch-side (timezone) question.
        assert!(parse_calendar_command(&json!({
            "action":"appointment.respond","id":"a1","response":"accepted",
            "occurrenceId":"2026-03-08T02:30","scope":"single"
        }))
        .is_ok());
        // Slice 3 appointment actions reach member validation instead
        // of the action fence (their full parses are pinned below).
        for action in ["appointment.save", "appointment.reschedule", "appointment.status"] {
            let error = parse_calendar_command(&json!({"action": action})).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{action}");
        }
    }

    #[test]
    fn save_parses_timed_defaults_and_materialized_fingerprint() {
        let kind = parse_calendar_command(&json!({
            "action": "appointment.save",
            "title": "  Planning  ",
            "startLocal": "2026-12-01T09:00",
            "endLocal": "2026-12-01T10:00",
            "surprise": true
        }))
        .unwrap();
        assert_eq!(kind.action(), "appointment.save");
        assert_eq!(kind.operation(), "calendar.appointment.save");
        assert_eq!(kind.supplied_id(), None);
        assert_eq!(kind.record_id("key-0001"), "calendar-key-0001");
        assert!(kind.is_new_work());
        assert_eq!(kind.history_action(), "appointment.save");
        // Zod defaults materialize participantIds, description,
        // allDay, timezone, location, meetingUrl, private, guests.
        assert_eq!(
            kind.fingerprint_input_json(),
            r#"{"action":"appointment.save","participantIds":[],"title":"Planning","description":"","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","allDay":false,"timezone":"Asia/Bangkok","location":"","meetingUrl":"","private":true,"guests":[]}"#
        );
    }

    #[test]
    fn save_parses_all_day_recurrence_guests_and_attendees() {
        let kind = parse_calendar_command(&json!({
            "action": "appointment.save",
            "id": "appt-1",
            "expectedVersion": 2,
            "organizerPersonId": "person-1",
            "participantIds": ["person-2"],
            "attendees": [{"userId": "user-9", "attendance": "optional", "extra": 1}],
            "title": "Retreat",
            "description": " Offsite ",
            "allDay": true,
            "startDate": "2026-12-01",
            "endDate": "2026-12-03",
            "recurrence": {"frequency": "weekly", "weekdays": [1, 3], "endKind": "count", "occurrenceCount": 4},
            "timezone": "Asia/Bangkok",
            "location": " Campus ",
            "meetingUrl": "https://meet.example.test/abc",
            "private": false,
            "guests": [{"name": " Guest One ", "email": "guest@example.test"}]
        }))
        .unwrap();
        assert_eq!(kind.supplied_id(), Some("appt-1"));
        assert_eq!(
            kind.fingerprint_input_json(),
            r#"{"action":"appointment.save","id":"appt-1","expectedVersion":2,"organizerPersonId":"person-1","participantIds":["person-2"],"attendees":[{"userId":"user-9","attendance":"optional"}],"title":"Retreat","description":"Offsite","allDay":true,"startDate":"2026-12-01","endDate":"2026-12-03","recurrence":{"frequency":"weekly","intervalCount":1,"weekdays":[1,3],"endKind":"count","occurrenceCount":4},"timezone":"Asia/Bangkok","location":"Campus","meetingUrl":"https://meet.example.test/abc","private":false,"guests":[{"name":"Guest One","email":"guest@example.test","phone":""}]}"#
        );
        // Explicit null recurrence materializes as null; absent stays absent.
        let null_kind = parse_calendar_command(&json!({
            "action": "appointment.save",
            "title": "T",
            "startLocal": "2026-12-01T09:00",
            "endLocal": "2026-12-01T10:00",
            "recurrence": null
        }))
        .unwrap();
        assert!(null_kind
            .fingerprint_input_json()
            .contains(r#""recurrence":null"#));
    }

    #[test]
    fn lifecycle_reschedule_and_status_parse_with_purposes() {
        let reschedule = parse_calendar_command(&json!({
            "action": "appointment.reschedule",
            "id": "appt-1",
            "expectedVersion": 3,
            "startLocal": "2026-12-02T09:00",
            "endLocal": "2026-12-02T10:00",
            "timezone": "Asia/Bangkok",
            "occurrenceId": "2026-12-01T09:00",
            "scope": "future"
        }))
        .unwrap();
        assert_eq!(reschedule.action(), "appointment.reschedule");
        assert!(!reschedule.is_new_work());
        assert_eq!(reschedule.history_action(), "appointment.reschedule");
        assert_eq!(
            reschedule.fingerprint_input_json(),
            r#"{"action":"appointment.reschedule","id":"appt-1","expectedVersion":3,"startLocal":"2026-12-02T09:00","endLocal":"2026-12-02T10:00","timezone":"Asia/Bangkok","occurrenceId":"2026-12-01T09:00","scope":"future"}"#
        );

        let status = parse_calendar_command(&json!({
            "action": "appointment.status",
            "id": "appt-1",
            "expectedVersion": 4,
            "status": "no_show"
        }))
        .unwrap();
        assert!(!status.is_new_work());
        assert_eq!(status.history_action(), "appointment.status.no_show");
        // No zod default here: absent scope is omitted, unlike respond.
        assert_eq!(
            status.fingerprint_input_json(),
            r#"{"action":"appointment.status","id":"appt-1","expectedVersion":4,"status":"no_show"}"#
        );
    }

    #[test]
    fn lifecycle_rejects_invalid_members() {
        let cases = [
            // Timed save without locals hits the retained refine.
            (
                json!({"action":"appointment.save","title":"T"}),
                "Choose a valid start and end.",
            ),
            (
                json!({"action":"appointment.save","title":"T","allDay":true,"startDate":"2026-12-03","endDate":"2026-12-03"}),
                "Choose a valid start and end.",
            ),
            (
                json!({"action":"appointment.save","title":" ","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00"}),
                "Required",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","meetingUrl":"ftp://example.test"}),
                "Use an HTTP or HTTPS link.",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","timezone":"Not A Zone"}),
                "Choose an IANA timezone.",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","participantIds":["bad id"]}),
                "Required",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","attendees":[{"userId":"u1","attendance":"organizer"}]}),
                "Required",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","guests":[{"name":"G","email":"not-an-email"}]}),
                "Required",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","recurrence":{"frequency":"daily","endKind":"count"}}),
                "Choose the number of occurrences.",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","recurrence":{"frequency":"daily","endKind":"until"}}),
                "Choose a final date.",
            ),
            (
                json!({"action":"appointment.save","title":"T","startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","recurrence":{"frequency":"hourly"}}),
                "Required",
            ),
            (
                json!({"action":"appointment.reschedule","id":"a1","expectedVersion":1,"startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00"}),
                "Required",
            ),
            (
                json!({"action":"appointment.reschedule","id":"a1","expectedVersion":1,"startLocal":"2026-12-01T09:00","endLocal":"2026-12-01T10:00","timezone":"Asia/Bangkok","scope":"single "}),
                "Required",
            ),
            (
                json!({"action":"appointment.status","id":"a1","expectedVersion":1,"status":"scheduled"}),
                "Required",
            ),
            (
                json!({"action":"appointment.status","id":"a1","expectedVersion":0,"status":"cancelled"}),
                "Required",
            ),
        ];
        for (raw, message) in cases {
            let error = parse_calendar_command(&raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{raw}");
            assert_eq!(error.message, message, "{raw}");
        }
    }

    #[test]
    fn task_and_shift_kinds_parse_with_purposes_and_fingerprints() {
        let plan = parse_calendar_command(&json!({
            "action": "task.plan", "id": "task-1", "expectedVersion": 2,
            "dueDate": "2026-12-20", "assigneeId": "user-9",
            "responsibility": "  HR review ", "surprise": true
        }))
        .unwrap();
        assert_eq!(
            plan,
            CalendarCommandKind::TaskPlan {
                id: "task-1".into(),
                expected_version: 2,
                due_date: Some("2026-12-20".into()),
                assignee_id: Some("user-9".into()),
                responsibility: "HR review".into(),
            }
        );
        assert_eq!(plan.action(), "task.plan");
        assert_eq!(plan.operation(), "calendar.task.plan");
        assert_eq!(plan.supplied_id(), Some("task-1"));
        assert!(!plan.is_new_work());
        assert_eq!(plan.history_action(), "task.plan");
        assert_eq!(
            plan.fingerprint_input_json(),
            r#"{"action":"task.plan","id":"task-1","expectedVersion":2,"dueDate":"2026-12-20","assigneeId":"user-9","responsibility":"HR review"}"#
        );

        // Nullable members stay explicit nulls in the fingerprint.
        let unplanned = parse_calendar_command(&json!({
            "action": "task.plan", "id": "task-1", "expectedVersion": 2,
            "dueDate": null, "assigneeId": null, "responsibility": ""
        }))
        .unwrap();
        assert_eq!(
            unplanned.fingerprint_input_json(),
            r#"{"action":"task.plan","id":"task-1","expectedVersion":2,"dueDate":null,"assigneeId":null,"responsibility":""}"#
        );

        let reschedule = parse_calendar_command(&json!({
            "action": "task.reschedule", "id": "task-1", "expectedVersion": 3,
            "dueDate": "2027-01-05"
        }))
        .unwrap();
        assert_eq!(reschedule.action(), "task.reschedule");
        assert!(!reschedule.is_new_work());
        assert_eq!(reschedule.history_action(), "task.reschedule");
        assert_eq!(
            reschedule.fingerprint_input_json(),
            r#"{"action":"task.reschedule","id":"task-1","expectedVersion":3,"dueDate":"2027-01-05"}"#
        );

        let shift = parse_calendar_command(&json!({
            "action": "shift.reschedule", "id": "shift-1", "expectedVersion": 4,
            "date": "2026-12-21", "startTime": "09:00", "endTime": "17:30"
        }))
        .unwrap();
        assert_eq!(shift.action(), "shift.reschedule");
        assert!(!shift.is_new_work());
        assert_eq!(shift.history_action(), "shift.reschedule");
        // The zod reason default materializes into the fingerprint.
        assert_eq!(
            shift.fingerprint_input_json(),
            r#"{"action":"shift.reschedule","id":"shift-1","expectedVersion":4,"date":"2026-12-21","startTime":"09:00","endTime":"17:30","reason":""}"#
        );
        let shift_reason = parse_calendar_command(&json!({
            "action": "shift.reschedule", "id": "shift-1", "expectedVersion": 4,
            "date": "2026-12-21", "startTime": "09:00", "endTime": "17:30",
            "reason": "  Cover swap  "
        }))
        .unwrap();
        assert!(shift_reason
            .fingerprint_input_json()
            .contains(r#""reason":"Cover swap""#));
    }

    #[test]
    fn task_complete_parses_clearance_defaults_and_references() {
        // Absent clearance members materialize their zod defaults.
        let minimal = parse_calendar_command(&json!({
            "action": "task.complete", "id": "task-1", "expectedVersion": 5
        }))
        .unwrap();
        assert_eq!(
            minimal,
            CalendarCommandKind::TaskComplete {
                status: TaskCompletionStatus::Completed,
                reason: String::new(),
                references: Vec::new(),
                attachment_set_ids: Vec::new(),
                id: "task-1".into(),
                expected_version: 5,
            }
        );
        assert!(!minimal.is_new_work());
        assert_eq!(minimal.history_action(), "task.complete.completed");
        assert_eq!(
            minimal.fingerprint_input_json(),
            r#"{"action":"task.complete","status":"completed","reason":"","references":[],"attachmentSetIds":[],"id":"task-1","expectedVersion":5}"#
        );

        let full = parse_calendar_command(&json!({
            "action": "task.complete",
            "status": "not_required",
            "reason": "  Reviewed  ",
            "references": [{"kind": "payroll", "id": "run-1"}, {"kind": "expense", "id": "exp 1"}],
            "attachmentSetIds": ["set-1"],
            "id": "task-1", "expectedVersion": 6
        }))
        .unwrap();
        assert_eq!(full.history_action(), "task.complete.not_required");
        assert_eq!(
            full.fingerprint_input_json(),
            r#"{"action":"task.complete","status":"not_required","reason":"Reviewed","references":[{"kind":"payroll","id":"run-1"},{"kind":"expense","id":"exp 1"}],"attachmentSetIds":["set-1"],"id":"task-1","expectedVersion":6}"#
        );
    }

    #[test]
    fn task_and_shift_kinds_reject_invalid_members() {
        let cases = [
            // Bare actions reach member validation, not the action fence.
            json!({"action":"task.plan"}),
            json!({"action":"task.complete"}),
            json!({"action":"task.reschedule"}),
            json!({"action":"shift.reschedule"}),
            // task.plan: nullable keys must be present, ids/dates keep
            // the retained shapes, responsibility is capped.
            json!({"action":"task.plan","id":"t1","expectedVersion":1,"assigneeId":null,"responsibility":"R"}),
            json!({"action":"task.plan","id":"t1","expectedVersion":1,"dueDate":"2026-12-01","responsibility":"R"}),
            json!({"action":"task.plan","id":"t1","expectedVersion":1,"dueDate":"2026-02-30","assigneeId":null,"responsibility":"R"}),
            json!({"action":"task.plan","id":"t1","expectedVersion":1,"dueDate":null,"assigneeId":"bad id","responsibility":"R"}),
            json!({"action":"task.plan","id":"t1","expectedVersion":0,"dueDate":null,"assigneeId":null,"responsibility":"R"}),
            json!({"action":"task.plan","id":"t1","expectedVersion":1,"dueDate":null,"assigneeId":null}),
            // task.reschedule: dueDate is a required real date.
            json!({"action":"task.reschedule","id":"t1","expectedVersion":1,"dueDate":null}),
            json!({"action":"task.reschedule","id":"t1","expectedVersion":1,"dueDate":"2026-13-01"}),
            // shift.reschedule: HH:MM shape bounds both times.
            json!({"action":"shift.reschedule","id":"s1","expectedVersion":1,"date":"2026-12-01","startTime":"24:00","endTime":"17:00"}),
            json!({"action":"shift.reschedule","id":"s1","expectedVersion":1,"date":"2026-12-01","startTime":"9:00","endTime":"17:00"}),
            json!({"action":"shift.reschedule","id":"s1","expectedVersion":1,"date":"2026-12-01","startTime":"09:00","endTime":"17:60"}),
            json!({"action":"shift.reschedule","id":"s1","expectedVersion":1,"date":"2026-12-01","startTime":"09:00"}),
            // task.complete: status enum, strict references, set ids.
            json!({"action":"task.complete","status":"done","id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","status":null,"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","references":[{"kind":"payroll","id":"r1","extra":1}],"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","references":[{"kind":"other","id":"r1"}],"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","references":[{"kind":"payroll","id":""}],"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","references":[{"kind":"payroll"}],"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","references":"r1","id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","attachmentSetIds":[""],"id":"t1","expectedVersion":1}),
            json!({"action":"task.complete","attachmentSetIds":[1],"id":"t1","expectedVersion":1}),
        ];
        for raw in cases {
            let error = parse_calendar_command(&raw).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{raw}");
            assert_eq!(error.message, "Required", "{raw}");
        }
        let long_responsibility = "x".repeat(301);
        let error = parse_calendar_command(&json!({
            "action":"task.plan","id":"t1","expectedVersion":1,
            "dueDate":null,"assigneeId":null,"responsibility":long_responsibility
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        let long_reason = "x".repeat(1001);
        let error = parse_calendar_command(&json!({
            "action":"shift.reschedule","id":"s1","expectedVersion":1,
            "date":"2026-12-01","startTime":"09:00","endTime":"17:00","reason":long_reason
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        let long_clearance_reason = "x".repeat(2001);
        let error = parse_calendar_command(&json!({
            "action":"task.complete","reason":long_clearance_reason,
            "id":"t1","expectedVersion":1
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        let many_refs: Vec<Value> = (0..31)
            .map(|index| json!({"kind":"payroll","id":format!("r{index}")}))
            .collect();
        let error = parse_calendar_command(&json!({
            "action":"task.complete","references":many_refs,
            "id":"t1","expectedVersion":1
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        let many_sets: Vec<Value> = (0..21).map(|index| json!(format!("set-{index}"))).collect();
        let error = parse_calendar_command(&json!({
            "action":"task.complete","attachmentSetIds":many_sets,
            "id":"t1","expectedVersion":1
        }))
        .unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
    }

    #[test]
    fn receipt_serializes_the_retained_shape() {
        let receipt = CalendarCommandReceipt {
            id: "ann-1".into(),
            version: 2,
            status: "published".into(),
            warnings: Vec::new(),
        };
        assert_eq!(
            serde_json::to_value(&receipt).unwrap(),
            json!({"id":"ann-1","version":2,"status":"published","warnings":[]})
        );
    }
}
