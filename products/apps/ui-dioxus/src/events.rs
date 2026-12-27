use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, CalAnnouncementStatus, CalAppointmentDraft, CalAppointmentStatus,
    CalEvent, CalPage, CalPreset, CalQuery, CalResponse, CalScope, CalView,
};
use crate::screens::{
    Row, browse_cleared, fail_block, latch_after, list_cleared, menu_stamp, showing_line,
};

const CSS: &str = include_str!("apps.css");

pub const CAL_SAVE_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this calendar change may already have been recorded. Try again resends exactly this content under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; changing workspace scope discards the held reference.";
pub const CAL_ACTION_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this calendar action may already have been recorded. Try again resends exactly this action under the same reference, so it cannot record a duplicate. Actions are locked until this resolves; changing workspace scope discards the held reference.";

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "appointment" => "Appointment",
        "announcement" => "Announcement",
        _ => "Calendar event",
    }
}

pub fn status_label(status: &str) -> String {
    match status {
        "scheduled" => "Scheduled".to_owned(),
        "cancelled" => "Cancelled".to_owned(),
        "completed" => "Completed".to_owned(),
        "no_show" => "No show".to_owned(),
        "draft" => "Draft".to_owned(),
        "published" => "Published".to_owned(),
        "withdrawn" => "Withdrawn".to_owned(),
        other => other.to_owned(),
    }
}

pub fn event_when(event: &CalEvent) -> String {
    if event.all_day {
        let start = event.start_date.as_deref().unwrap_or_default();
        let end = event.end_date.as_deref().unwrap_or_default();
        if start.is_empty() && end.is_empty() {
            return "All day".to_owned();
        }
        if end.is_empty() || end == start {
            return start.to_owned();
        }
        return format!("{start} to {end}");
    }
    match event.starts_at {
        Some(at) => format!("{at} ({})", event.timezone),
        None => event.timezone.clone(),
    }
}

pub fn event_row(event: &CalEvent) -> Row {
    if event.redacted {
        return Row {
            id: event.id.clone(),
            title: "Unavailable details".to_owned(),
            sub: kind_label(&event.kind).to_owned(),
            meta: status_label(&event.status),
        };
    }
    Row {
        id: event.id.clone(),
        title: event.title.clone(),
        sub: event
            .description
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| kind_label(&event.kind).to_owned()),
        meta: format!("{} \u{00b7} v{}", status_label(&event.status), event.version),
    }
}

pub fn event_rows(page: &CalPage) -> Vec<Row> {
    page.items.iter().map(event_row).collect()
}

pub fn join_event_pages(pages: Vec<CalPage>) -> CalPage {
    let mut items: Vec<CalEvent> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut from = String::new();
    let mut to = String::new();
    let mut next_cursor = None;
    let mut sources = Vec::new();
    let mut partial = false;
    let mut can_schedule = false;
    let mut can_announce = false;
    let mut team_default = false;
    let mut self_person_id = None;
    for page in pages {
        if from.is_empty() {
            from = page.from;
            to = page.to;
        }
        next_cursor = page.next_cursor;
        sources = page.sources;
        partial = page.partial;
        can_schedule = page.can_schedule;
        can_announce = page.can_announce;
        team_default = page.team_default;
        self_person_id = page.self_person_id;
        for item in page.items {
            if seen.insert((item.id.clone(), item.occurrence_id.clone())) {
                items.push(item);
            }
        }
    }
    CalPage {
        from,
        to,
        items,
        next_cursor,
        sources,
        partial,
        can_schedule,
        can_announce,
        team_default,
        self_person_id,
    }
}

pub fn event_cursor(current: Option<i64>, page: &CalPage) -> Option<i64> {
    page.next_cursor.filter(|next| Some(*next) != current)
}

pub fn can_action(event: &CalEvent, action: &str) -> bool {
    event.permitted_actions.iter().any(|seen| seen == action)
}

pub fn participant_ids(text: &str) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for part in text.split(',') {
        let person = part.trim();
        if person.is_empty() {
            continue;
        }
        let valid = person.encode_utf16().count() <= 180
            && person.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            });
        if !valid {
            return Err("Use valid participant ids, separated by commas.".to_owned());
        }
        if seen.insert(person.to_owned()) {
            out.push(person.to_owned());
        }
    }
    if out.len() > 100 {
        return Err("Keep participants under 100 people.".to_owned());
    }
    Ok(out)
}

pub fn announcement_draft(
    audience_id: &str,
    title: &str,
    content: &str,
    start_date: &str,
    end_date: &str,
) -> Result<(String, String, String, String, String), String> {
    let audience_id = audience_id.trim();
    let valid_audience = !audience_id.is_empty()
        && audience_id.encode_utf16().count() <= 180
        && audience_id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
        });
    if !valid_audience {
        return Err("Choose a valid announcement audience.".to_owned());
    }
    let title = title.trim();
    if title.is_empty() {
        return Err("Write an announcement title first.".to_owned());
    }
    if title.encode_utf16().count() > 160 {
        return Err("Keep announcement titles under 160 characters.".to_owned());
    }
    let content = content.trim();
    if content.is_empty() {
        return Err("Write announcement content first.".to_owned());
    }
    if content.encode_utf16().count() > 5000 {
        return Err("Keep announcement content under 5,000 characters.".to_owned());
    }
    if start_date.trim().is_empty() || end_date.trim().is_empty() {
        return Err("Choose announcement dates.".to_owned());
    }
    if end_date.trim() < start_date.trim() {
        return Err("The end date must follow the start date.".to_owned());
    }
    Ok((
        audience_id.to_owned(),
        title.to_owned(),
        content.to_owned(),
        start_date.trim().to_owned(),
        end_date.trim().to_owned(),
    ))
}

#[allow(clippy::too_many_arguments)]
pub fn appointment_draft(
    title: &str,
    description: &str,
    start_local: &str,
    end_local: &str,
    start_date: &str,
    end_date: &str,
    all_day: bool,
    timezone: &str,
    location: &str,
    meeting_url: &str,
    private: bool,
    participants: Vec<String>,
) -> Result<CalAppointmentDraft, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("Write an appointment title first.".to_owned());
    }
    if title.encode_utf16().count() > 160 {
        return Err("Keep appointment titles under 160 characters.".to_owned());
    }
    let description = description.trim();
    if description.encode_utf16().count() > 3000 {
        return Err("Keep appointment descriptions under 3,000 characters.".to_owned());
    }
    let location = location.trim();
    if location.encode_utf16().count() > 300 {
        return Err("Keep appointment locations under 300 characters.".to_owned());
    }
    let meeting_url = meeting_url.trim();
    if !meeting_url.is_empty() {
        let rest = meeting_url
            .strip_prefix("https://")
            .or_else(|| meeting_url.strip_prefix("http://"));
        let valid = rest.is_some_and(|host| {
            !host.is_empty()
                && !meeting_url.bytes().any(|byte| byte <= b' ' || byte == 0x7f)
                && !host.starts_with('/')
        });
        if !valid {
            return Err("Use an HTTP or HTTPS meeting link.".to_owned());
        }
    }
    let timezone = timezone.trim();
    let timezone = if timezone.is_empty() {
        "Asia/Bangkok"
    } else {
        timezone
    };
    let timing_ok = if all_day {
        !start_date.trim().is_empty()
            && !end_date.trim().is_empty()
            && end_date.trim() > start_date.trim()
    } else {
        !start_local.trim().is_empty()
            && !end_local.trim().is_empty()
            && end_local.trim() > start_local.trim()
    };
    if !timing_ok {
        return Err("Choose a valid start and end.".to_owned());
    }
    Ok(CalAppointmentDraft {
        organizer_person_id: None,
        participant_ids: participants,
        attendees: None,
        title: title.to_owned(),
        description: description.to_owned(),
        start_local: if all_day {
            None
        } else {
            Some(start_local.trim().to_owned())
        },
        end_local: if all_day {
            None
        } else {
            Some(end_local.trim().to_owned())
        },
        all_day,
        start_date: if all_day {
            Some(start_date.trim().to_owned())
        } else {
            None
        },
        end_date: if all_day {
            Some(end_date.trim().to_owned())
        } else {
            None
        },
        recurrence: None,
        timezone: timezone.to_owned(),
        location: location.to_owned(),
        meeting_url: meeting_url.to_owned(),
        private,
        guests: Vec::new(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalSaveIntent {
    pub id: Option<String>,
    pub expected_version: Option<i64>,
    pub draft: CalAppointmentDraft,
}

pub fn same_cal_save_intent(
    held: &CalSaveIntent,
    id: Option<&str>,
    expected_version: Option<i64>,
    draft: &CalAppointmentDraft,
) -> bool {
    held.id.as_deref() == id && held.expected_version == expected_version && held.draft == *draft
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalAnnouncementIntent {
    pub id: Option<String>,
    pub expected_version: Option<i64>,
    pub audience_id: String,
    pub title: String,
    pub content: String,
    pub start_date: String,
    pub end_date: String,
}

pub fn same_cal_announcement_intent(
    held: &CalAnnouncementIntent,
    id: Option<&str>,
    expected_version: Option<i64>,
    audience_id: &str,
    title: &str,
    content: &str,
    start_date: &str,
    end_date: &str,
) -> bool {
    held.id.as_deref() == id
        && held.expected_version == expected_version
        && held.audience_id == audience_id
        && held.title == title
        && held.content == content
        && held.start_date == start_date
        && held.end_date == end_date
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalAction {
    AppointmentReschedule {
        want_status: String,
        start_local: String,
        end_local: String,
        timezone: String,
        occurrence_id: Option<String>,
        scope: Option<CalScope>,
    },
    AppointmentStatus {
        status: CalAppointmentStatus,
        occurrence_id: Option<String>,
        scope: Option<CalScope>,
    },
    Respond {
        response: CalResponse,
        occurrence_id: Option<String>,
        scope: CalScope,
    },
    Reminder {
        minutes: Option<i64>,
    },
    AnnouncementStatus {
        status: CalAnnouncementStatus,
    },
    AnnouncementReschedule {
        want_status: CalAnnouncementStatus,
        start_date: String,
        end_date: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalActionIntent {
    pub id: String,
    pub expected_version: i64,
    pub action: CalAction,
}

pub fn same_cal_action_intent(
    held: &CalActionIntent,
    id: &str,
    expected_version: i64,
    action: &CalAction,
) -> bool {
    held.id == id && held.expected_version == expected_version && held.action == *action
}

pub fn cal_save_locked(
    held: Option<&CalSaveIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn cal_announcement_locked(
    held: Option<&CalAnnouncementIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn cal_action_locked(
    held: Option<&CalActionIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn cal_action_line(action: &CalAction) -> &'static str {
    match action {
        CalAction::AppointmentReschedule { .. } => "Appointment moved.",
        CalAction::AppointmentStatus { status, .. } => match status {
            CalAppointmentStatus::Cancelled => "Appointment cancelled.",
            CalAppointmentStatus::Completed => "Appointment completed.",
            CalAppointmentStatus::NoShow => "Appointment marked as no-show.",
        },
        CalAction::Respond { response, .. } => match response {
            CalResponse::Accepted => "Response recorded: accepted.",
            CalResponse::Tentative => "Response recorded: tentative.",
            CalResponse::Declined => "Response recorded: declined.",
        },
        CalAction::Reminder { .. } => "Reminder updated.",
        CalAction::AnnouncementStatus { status } => match status {
            CalAnnouncementStatus::Published => "Announcement published.",
            CalAnnouncementStatus::Withdrawn => "Announcement withdrawn.",
            CalAnnouncementStatus::Draft => "Announcement status saved.",
        },
        CalAction::AnnouncementReschedule { .. } => "Announcement dates updated.",
    }
}

static CAL_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn cal_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_cal_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_cal_revision(key: &str) -> u64 {
    let store = CAL_REVISIONS.read();
    cal_revision_of(&store, key)
}

fn bump_shared_cal_revision(key: &str) {
    let mut store = CAL_REVISIONS.write();
    bump_cal_revision(&mut store, key);
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps \u{00b7} {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

fn event_detail(event: &CalEvent) -> Element {
    if event.redacted {
        return rsx! {
            dl { class: "app-fields",
                div { class: "app-field", dt { "Kind" } dd { "{kind_label(&event.kind)}" } }
                div { class: "app-field", dt { "Status" } dd { "{status_label(&event.status)}" } }
                div { class: "app-field", dt { "When" } dd { "{event_when(event)}" } }
                div { class: "app-field", dt { "Version" } dd { "{event.version}" } }
            }
            p { class: "app-muted", "Details are private. Ask the organizer to share them with you." }
        };
    }
    let details = event.details.as_ref();
    let location = details.and_then(|value| value.location.clone());
    let meeting_url = details.and_then(|value| value.meeting_url.clone());
    let organizer = details.and_then(|value| value.organizer_person_id.clone());
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{event.title}" } }
            div { class: "app-field", dt { "Kind" } dd { "{kind_label(&event.kind)}" } }
            div { class: "app-field", dt { "Status" } dd { "{status_label(&event.status)}" } }
            div { class: "app-field", dt { "When" } dd { "{event_when(event)}" } }
            div { class: "app-field", dt { "Timezone" } dd { "{event.timezone}" } }
            div { class: "app-field", dt { "Version" } dd { "{event.version}" } }
            if let Some(text) = &event.description {
                if !text.is_empty() {
                    div { class: "app-field", dt { "Description" } dd { "{text}" } }
                }
            }
            if let Some(text) = &location {
                if !text.is_empty() {
                    div { class: "app-field", dt { "Location" } dd { "{text}" } }
                }
            }
            if let Some(text) = &meeting_url {
                if !text.is_empty() {
                    div { class: "app-field", dt { "Meeting link" } dd { "{text}" } }
                }
            }
            if let Some(text) = &organizer {
                div { class: "app-field", dt { "Organizer" } dd { "{text}" } }
            }
            if let Some(response) = &event.my_response {
                div { class: "app-field", dt { "Your response" } dd { "{response}" } }
            }
            if !event.participants.is_empty() {
                div { class: "app-field", dt { "Participants" } dd { "{event.participants.len()}" } }
            }
        }
        if !event.warnings.is_empty() {
            for warning in &event.warnings {
                p { class: "app-error", role: "alert", "{warning}" }
            }
        }
        if details.is_some_and(|value| !value.attendees.is_empty()) {
            p { class: "app-muted", "Attendees" }
            div { class: "app-rows",
                for attendee in &details.expect("details").attendees {
                    div { class: "app-row", key: "{attendee.user_id}",
                        span {
                            span { class: "app-row-title", "{attendee.user_id}" }
                            span { class: "app-row-sub", "{attendee.attendance}" }
                        }
                        span { class: "app-row-amount", "{attendee.response}" }
                    }
                }
            }
        }
        if details.is_some_and(|value| !value.guests.is_empty()) {
            p { class: "app-muted", "Guests" }
            div { class: "app-rows",
                for guest in &details.expect("details").guests {
                    div { class: "app-row", key: "{guest.name}",
                        span {
                            span { class: "app-row-title", "{guest.name}" }
                            span { class: "app-row-sub", "{guest.email}" }
                        }
                        span { class: "app-row-amount", "Guest" }
                    }
                }
            }
        }
        if !event.history.is_empty() {
            p { class: "app-muted", "{event.history.len()} history entries" }
        }
    }
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719468;
    let era = if days >= 0 { days } else { days - 146096 } / 146097;
    let doe = days - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub fn cal_local_seed(at_ms: i64, timezone: &str) -> String {
    let offset_min: i64 = match timezone {
        "Asia/Bangkok" => 420,
        _ => 0,
    };
    let shifted = at_ms + offset_min * 60_000;
    let days = shifted.div_euclid(86_400_000);
    let rest = shifted.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}",
        rest / 3_600_000,
        (rest % 3_600_000) / 60_000
    )
}

#[allow(non_snake_case)]
pub fn AppointmentCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    existing: Option<CalEvent>,
    surface: &'static str,
) -> Element {
    let existing_id = existing.as_ref().map(|event| event.id.clone());
    let existing_version = existing.as_ref().map(|event| event.version);
    let init_title = existing.as_ref().map(|event| event.title.clone()).unwrap_or_default();
    let init_description = existing
        .as_ref()
        .and_then(|event| event.description.clone())
        .unwrap_or_default();
    let init_all_day = existing.as_ref().is_some_and(|event| event.all_day);
    let init_start_date = existing
        .as_ref()
        .and_then(|event| event.start_date.clone())
        .unwrap_or_default();
    let init_end_date = existing
        .as_ref()
        .and_then(|event| event.end_date.clone())
        .unwrap_or_default();
    let init_timezone = existing
        .as_ref()
        .map(|event| event.timezone.clone())
        .unwrap_or_else(|| "Asia/Bangkok".to_owned());
    let init_location = existing
        .as_ref()
        .and_then(|event| event.details.as_ref())
        .and_then(|details| details.location.clone())
        .unwrap_or_default();
    let init_meeting = existing
        .as_ref()
        .and_then(|event| event.details.as_ref())
        .and_then(|details| details.meeting_url.clone())
        .unwrap_or_default();
    let init_private = existing
        .as_ref()
        .and_then(|event| event.details.as_ref())
        .and_then(|details| details.private)
        .unwrap_or(true);
    let init_participants = existing
        .as_ref()
        .map(|event| {
            event
                .participants
                .iter()
                .map(|person| person.id.clone())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let init_start_local = existing
        .as_ref()
        .and_then(|event| event.starts_at)
        .map(|at| cal_local_seed(at, &init_timezone))
        .unwrap_or_default();
    let init_end_local = existing
        .as_ref()
        .and_then(|event| event.ends_at)
        .map(|at| cal_local_seed(at, &init_timezone))
        .unwrap_or_default();
    let mut title = use_signal(|| init_title.clone());
    let mut description = use_signal(|| init_description.clone());
    let mut start_local = use_signal(|| init_start_local.clone());
    let mut end_local = use_signal(|| init_end_local.clone());
    let mut start_date = use_signal(|| init_start_date.clone());
    let mut end_date = use_signal(|| init_end_date.clone());
    let mut all_day = use_signal(|| init_all_day);
    let mut timezone = use_signal(|| init_timezone.clone());
    let mut location = use_signal(|| init_location.clone());
    let mut meeting_url = use_signal(|| init_meeting.clone());
    let mut private = use_signal(|| init_private);
    let mut participants = use_signal(|| init_participants.clone());
    let mut intent = use_signal(|| None::<CalSaveIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (existing_id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != existing_id || seeded.read().1 != current_stamp {
        seeded.set((existing_id.clone(), current_stamp.clone()));
        title.set(init_title.clone());
        description.set(init_description.clone());
        start_local.set(init_start_local.clone());
        end_local.set(init_end_local.clone());
        start_date.set(init_start_date.clone());
        end_date.set(init_end_date.clone());
        all_day.set(init_all_day);
        timezone.set(init_timezone.clone());
        location.set(init_location.clone());
        meeting_url.set(init_meeting.clone());
        private.set(init_private);
        participants.set(init_participants.clone());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                match (&want.id, want.expected_version) {
                    (Some(id), Some(version)) => {
                        p.update_appointment(id, version, &want.draft, &held).await.map(Some)
                    }
                    _ => p.create_appointment(&want.draft, &held).await.map(Some),
                }
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let was_create = want.id.is_none();
                saved_line.set(format!(
                    "Appointment saved as {} (version {}).",
                    receipt.id, receipt.version
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                if was_create && !receipt.warnings.is_empty() {
                    saved_line.set(format!(
                        "Appointment saved as {}. Warning: {}",
                        receipt.id,
                        receipt.warnings.join(" ")
                    ));
                }
                validation.set(String::new());
                bump_shared_cal_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let save_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(save_error.as_ref());
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = cal_save_locked(
        intent_now.as_ref(),
        &held_key.read(),
        save_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let all_day_now = *all_day.read();
    let private_now = *private.read();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let wanted_id = existing_id.clone();
        let wanted_version = existing_version;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            let people = match participant_ids(&participants.read()) {
                Ok(people) => people,
                Err(message) => {
                    validation.set(message);
                    return;
                }
            };
            let built = appointment_draft(
                &title.read(),
                &description.read(),
                &start_local.read(),
                &end_local.read(),
                &start_date.read(),
                &end_date.read(),
                *all_day.read(),
                &timezone.read(),
                &location.read(),
                &meeting_url.read(),
                *private.read(),
                people,
            );
            match built {
                Err(message) => validation.set(message),
                Ok(draft) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_cal_save_intent(want, wanted_id.as_deref(), wanted_version, &draft));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again.".to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(CalSaveIntent {
                        id: wanted_id.clone(),
                        expected_version: wanted_version,
                        draft,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let do_save = do_save.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            if has_intent && title.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure saving key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            do_save.call(());
        })
    };
    let is_invalid = matches!(&save_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&save_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&save_error, Some(AppsError::Conflict(_)));
    let title_id = format!("app-cal-appt-{surface}-title");
    let desc_id = format!("app-cal-appt-{surface}-description");
    let start_id = format!("app-cal-appt-{surface}-start");
    let end_id = format!("app-cal-appt-{surface}-end");
    let tz_id = format!("app-cal-appt-{surface}-timezone");
    let loc_id = format!("app-cal-appt-{surface}-location");
    let meet_id = format!("app-cal-appt-{surface}-meeting");
    let people_id = format!("app-cal-appt-{surface}-participants");
    rsx! {
        section { class: "app-card app-compose", aria_label: "Appointment form",
            h2 { class: "app-h2", if existing_id.is_some() { "Edit appointment" } else { "New appointment" } }
            div { class: "app-form-field",
                label { r#for: "{title_id}", "Appointment title" }
                input {
                    id: "{title_id}", class: "app-input", r#type: "text", placeholder: "Planning",
                    value: "{title.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        title.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{desc_id}", "Description" }
                textarea {
                    id: "{desc_id}", class: "app-input app-area", rows: "2",
                    value: "{description.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        description.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-scope-row", role: "group", aria_label: "Appointment type",
                button {
                    class: if !all_day_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if !all_day_now { "true" } else { "false" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked || !all_day_now { return; }
                        all_day.set(false);
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                    "Timed"
                }
                button {
                    class: if all_day_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if all_day_now { "true" } else { "false" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked || all_day_now { return; }
                        all_day.set(true);
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                    "All day"
                }
                button {
                    class: if private_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if private_now { "true" } else { "false" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked { return; }
                        private.set(!private_now);
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                    if private_now { "Private" } else { "Shared" }
                }
            }
            if all_day_now {
                div { class: "app-form-field",
                    label { r#for: "{start_id}", "First date (YYYY-MM-DD)" }
                    input {
                        id: "{start_id}", class: "app-input", r#type: "text", placeholder: "2026-12-02",
                        value: "{start_date.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            start_date.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "{end_id}", "Last date, excluded (YYYY-MM-DD)" }
                    input {
                        id: "{end_id}", class: "app-input", r#type: "text", placeholder: "2026-12-04",
                        value: "{end_date.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            end_date.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
            } else {
                div { class: "app-form-field",
                    label { r#for: "{start_id}", "Starts (YYYY-MM-DDTHH:MM)" }
                    input {
                        id: "{start_id}", class: "app-input", r#type: "text", placeholder: "2026-12-02T09:00",
                        value: "{start_local.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            start_local.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "{end_id}", "Ends (YYYY-MM-DDTHH:MM)" }
                    input {
                        id: "{end_id}", class: "app-input", r#type: "text", placeholder: "2026-12-02T10:00",
                        value: "{end_local.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            end_local.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "{tz_id}", "Timezone" }
                    input {
                        id: "{tz_id}", class: "app-input", r#type: "text", placeholder: "Asia/Bangkok",
                        value: "{timezone.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            timezone.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{loc_id}", "Location" }
                input {
                    id: "{loc_id}", class: "app-input", r#type: "text",
                    value: "{location.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        location.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{meet_id}", "Meeting link" }
                input {
                    id: "{meet_id}", class: "app-input", r#type: "text", placeholder: "https://",
                    value: "{meeting_url.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        meeting_url.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{people_id}", "Participant ids, comma-separated" }
                input {
                    id: "{people_id}", class: "app-input", r#type: "text",
                    value: "{participants.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        participants.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &save_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{CAL_SAVE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this appointment, so it was not saved. Correct the details above and try again." }
                }
                if is_conflict {
                    p { class: "app-muted", "This appointment changed since you opened it. Refresh the list, then try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot save appointments in this scope." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not saved." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting && existing_id.is_some() { "Save changes" }
                if !submitting && existing_id.is_none() { "Create appointment" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AppointmentActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    event: CalEvent,
) -> Element {
    let mut intent = use_signal(|| None::<CalActionIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let mut respond_scope = use_signal(|| CalScope::Series);
    let mut change_scope = use_signal(|| None::<CalScope>);
    let mut minutes_text = use_signal(String::new);
    let mut move_start = use_signal(String::new);
    let mut move_end = use_signal(String::new);
    let mut move_tz = use_signal(|| event.timezone.clone());
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let result = match &want.action {
                    CalAction::AppointmentReschedule {
                        want_status,
                        start_local,
                        end_local,
                        timezone,
                        occurrence_id,
                        scope,
                    } => {
                        p.reschedule_appointment(
                            &want.id,
                            want.expected_version,
                            want_status,
                            start_local,
                            end_local,
                            timezone,
                            occurrence_id.as_deref(),
                            *scope,
                            &held,
                        )
                        .await
                    }
                    CalAction::AppointmentStatus {
                        status,
                        occurrence_id,
                        scope,
                    } => {
                        p.set_appointment_status(
                            &want.id,
                            want.expected_version,
                            *status,
                            occurrence_id.as_deref(),
                            *scope,
                            &held,
                        )
                        .await
                    }
                    CalAction::Respond {
                        response,
                        occurrence_id,
                        scope,
                    } => {
                        p.respond_appointment(
                            &want.id,
                            want.expected_version,
                            *response,
                            occurrence_id.as_deref(),
                            *scope,
                            &held,
                        )
                        .await
                    }
                    CalAction::Reminder { minutes } => {
                        p.set_appointment_reminder(&want.id, want.expected_version, *minutes, &held)
                            .await
                    }
                    CalAction::AnnouncementStatus { .. } | CalAction::AnnouncementReschedule { .. } => {
                        return Err(AppsError::Invalid("choose an appointment action".into()));
                    }
                };
                result.map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(format!(
                    "{} Version {}.",
                    cal_action_line(&want.action),
                    receipt.version
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_cal_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = cal_action_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let respond_scope_now = *respond_scope.read();
    let change_scope_now = *change_scope.read();
    let event_id = event.id.clone();
    let event_version = event.version;
    let event_status = event.status.clone();
    let event_occurrence = event.occurrence_id.clone();
    let occ_accept = event_occurrence.clone();
    let occ_tentative = event_occurrence.clone();
    let occ_declined = event_occurrence.clone();
    let occ_cancelled = event_occurrence.clone();
    let occ_move = event_occurrence.clone();
    let do_action = {
        let locked_now = locked;
        let busy_now = submitting;
        Callback::new(move |action: CalAction| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_cal_action_intent(want, &event_id, event_version, &action));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure saving key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            saved_line.set(String::new());
            intent.set(Some(CalActionIntent {
                id: event_id.clone(),
                expected_version: event_version,
                action,
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_action = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now || intent_now.is_some() {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    let is_invalid = matches!(&apply_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&apply_error, Some(AppsError::Conflict(_)));
    let show_respond = can_action(&event, "appointment.respond");
    let show_reminder = can_action(&event, "appointment.reminder.set") && !event.redacted;
    let show_cancel = can_action(&event, "appointment.cancelled")
        && !event.redacted
        && event.status == "scheduled";
    let show_completed = can_action(&event, "appointment.completed")
        && !event.redacted
        && event.status == "scheduled";
    let show_no_show = can_action(&event, "appointment.no_show")
        && !event.redacted
        && event.status == "scheduled";
    let show_status = show_cancel || show_completed || show_no_show;
    let show_move = can_action(&event, "appointment.reschedule") && !event.redacted;
    if !show_respond && !show_reminder && !show_status && !show_move {
        return rsx! {};
    }
    let scope_buttons = |current: Option<CalScope>| {
        rsx! {
            div { class: "app-scope-row", role: "group", aria_label: "Applies to",
                button {
                    class: if current.is_none() { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if current.is_none() { "true" } else { "false" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked { return; }
                        change_scope.set(None);
                        held_key.set(String::new());
                    },
                    "Whole appointment"
                }
                for value in [CalScope::Single, CalScope::Future, CalScope::Series] {
                    button {
                        key: "{value.as_str()}",
                        class: if current == Some(value) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if current == Some(value) { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked { return; }
                            change_scope.set(Some(value));
                            held_key.set(String::new());
                        },
                        "{value.as_str()}"
                    }
                }
            }
        }
    };
    rsx! {
        section { class: "app-card", aria_label: "Appointment actions",
            h2 { class: "app-h2", "Appointment actions" }
            if show_respond {
                p { class: "app-muted", "Your response" }
                div { class: "app-scope-row", role: "group", aria_label: "Response scope",
                    button {
                        class: if respond_scope_now == CalScope::Series { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if respond_scope_now == CalScope::Series { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked { return; }
                            respond_scope.set(CalScope::Series);
                            held_key.set(String::new());
                        },
                        "Whole series"
                    }
                    button {
                        class: if respond_scope_now == CalScope::Single { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if respond_scope_now == CalScope::Single { "true" } else { "false" },
                        disabled: submitting || locked || event_occurrence.is_none(),
                        onclick: move |_| {
                            if submitting || locked { return; }
                            respond_scope.set(CalScope::Single);
                            held_key.set(String::new());
                        },
                        "This occurrence"
                    }
                }
                div { class: "app-scope-row",
                    button {
                        class: "app-btn",
                        disabled: submitting,
                        onclick: move |_| {
                            do_action.call(CalAction::Respond {
                                response: CalResponse::Accepted,
                                occurrence_id: occ_accept.clone(),
                                scope: respond_scope_now,
                            });
                        },
                        "Accept"
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        disabled: submitting,
                        onclick: move |_| {
                            do_action.call(CalAction::Respond {
                                response: CalResponse::Tentative,
                                occurrence_id: occ_tentative.clone(),
                                scope: respond_scope_now,
                            });
                        },
                        "Tentative"
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        disabled: submitting,
                        onclick: move |_| {
                            do_action.call(CalAction::Respond {
                                response: CalResponse::Declined,
                                occurrence_id: occ_declined.clone(),
                                scope: respond_scope_now,
                            });
                        },
                        "Decline"
                    }
                }
            }
            if show_reminder {
                div { class: "app-form-field",
                    label { r#for: "app-cal-appt-reminder-minutes", "Reminder minutes before (0\u{2013}10080)" }
                    input {
                        id: "app-cal-appt-reminder-minutes",
                        class: "app-input", r#type: "text", placeholder: "15",
                        value: "{minutes_text.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            minutes_text.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-scope-row",
                    button {
                        class: "app-btn",
                        disabled: submitting,
                        onclick: move |_| {
                            let text = minutes_text.read().trim().to_owned();
                            match text.parse::<i64>() {
                                Ok(minutes) if (0..=10080).contains(&minutes) => {
                                    do_action.call(CalAction::Reminder { minutes: Some(minutes) });
                                }
                                _ => validation.set("Enter reminder minutes between 0 and 10080.".to_owned()),
                            }
                        },
                        "Set reminder"
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        disabled: submitting,
                        onclick: move |_| {
                            do_action.call(CalAction::Reminder { minutes: None });
                        },
                        "Turn off reminder"
                    }
                }
            }
            if show_move || show_cancel {
                {scope_buttons(change_scope_now)}
            }
            if show_status {
                div { class: "app-scope-row",
                    if show_cancel {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting,
                            onclick: move |_| {
                                do_action.call(CalAction::AppointmentStatus {
                                    status: CalAppointmentStatus::Cancelled,
                                    occurrence_id: occ_cancelled.clone(),
                                    scope: if occ_cancelled.is_some() {
                                        change_scope_now
                                    } else {
                                        None
                                    },
                                });
                            },
                            "Cancel appointment"
                        }
                    }
                    if show_completed {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting,
                            onclick: move |_| {
                                do_action.call(CalAction::AppointmentStatus {
                                    status: CalAppointmentStatus::Completed,
                                    occurrence_id: None,
                                    scope: None,
                                });
                            },
                            "Mark completed"
                        }
                    }
                    if show_no_show {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting,
                            onclick: move |_| {
                                do_action.call(CalAction::AppointmentStatus {
                                    status: CalAppointmentStatus::NoShow,
                                    occurrence_id: None,
                                    scope: None,
                                });
                            },
                            "Mark no-show"
                        }
                    }
                }
            }
            if show_move {
                div { class: "app-form-field",
                    label { r#for: "app-cal-appt-move-start", "New start (YYYY-MM-DDTHH:MM)" }
                    input {
                        id: "app-cal-appt-move-start", class: "app-input", r#type: "text",
                        placeholder: "2026-12-03T09:00",
                        value: "{move_start.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            move_start.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "app-cal-appt-move-end", "New end (YYYY-MM-DDTHH:MM)" }
                    input {
                        id: "app-cal-appt-move-end", class: "app-input", r#type: "text",
                        placeholder: "2026-12-03T10:00",
                        value: "{move_end.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            move_end.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "app-cal-appt-move-tz", "Timezone" }
                    input {
                        id: "app-cal-appt-move-tz", class: "app-input", r#type: "text",
                        value: "{move_tz.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            move_tz.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                button {
                    class: "app-btn",
                    disabled: submitting,
                    onclick: move |_| {
                        let start = move_start.read().trim().to_owned();
                        let end = move_end.read().trim().to_owned();
                        if start.is_empty() || end.is_empty() || end <= start {
                            validation.set("Choose a valid new start and end.".to_owned());
                            return;
                        }
                        do_action.call(CalAction::AppointmentReschedule {
                            want_status: event_status.clone(),
                            start_local: start,
                            end_local: end,
                            timezone: move_tz.read().trim().to_owned(),
                            occurrence_id: occ_move.clone(),
                            scope: if occ_move.is_some() {
                                change_scope_now
                            } else {
                                None
                            },
                        });
                    },
                    "Move appointment"
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{CAL_ACTION_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_action.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this action, so nothing changed." }
                }
                if is_conflict {
                    p { class: "app-muted", "This appointment changed since you opened it. Refresh the list, then try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot do this on this appointment." }
                }
            }
            if browse_cleared(apply_error.as_ref()) {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AnnouncementCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    existing: Option<CalEvent>,
    surface: &'static str,
) -> Element {
    let existing_id = existing.as_ref().map(|event| event.id.clone());
    let existing_version = existing.as_ref().map(|event| event.version);
    let existing_status = existing
        .as_ref()
        .and_then(|event| CalAnnouncementStatus::parse(&event.status))
        .unwrap_or(CalAnnouncementStatus::Draft);
    let init_title = existing.as_ref().map(|event| event.title.clone()).unwrap_or_default();
    let init_content = existing
        .as_ref()
        .and_then(|event| event.description.clone())
        .unwrap_or_default();
    let init_audience = existing
        .as_ref()
        .and_then(|event| {
            event
                .department_id
                .clone()
                .or_else(|| event.branch_id.clone())
        })
        .unwrap_or_default();
    let init_start = existing
        .as_ref()
        .and_then(|event| event.start_date.clone())
        .unwrap_or_default();
    let init_end = existing
        .as_ref()
        .and_then(|event| event.end_date.clone())
        .unwrap_or_default();
    let mut audience = use_signal(|| init_audience.clone());
    let mut title = use_signal(|| init_title.clone());
    let mut content = use_signal(|| init_content.clone());
    let mut start_date = use_signal(|| init_start.clone());
    let mut end_date = use_signal(|| init_end.clone());
    let mut intent = use_signal(|| None::<CalAnnouncementIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (existing_id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != existing_id || seeded.read().1 != current_stamp {
        seeded.set((existing_id.clone(), current_stamp.clone()));
        audience.set(init_audience.clone());
        title.set(init_title.clone());
        content.set(init_content.clone());
        start_date.set(init_start.clone());
        end_date.set(init_end.clone());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                match (&want.id, want.expected_version) {
                    (Some(id), Some(version)) => {
                        p.update_announcement(
                            id,
                            version,
                            existing_status,
                            &want.audience_id,
                            &want.title,
                            &want.content,
                            &want.start_date,
                            &want.end_date,
                            &held,
                        )
                        .await
                        .map(Some)
                    }
                    _ => {
                        p.create_announcement(
                            &want.audience_id,
                            &want.title,
                            &want.content,
                            &want.start_date,
                            &want.end_date,
                            &held,
                        )
                        .await
                        .map(Some)
                    }
                }
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(format!(
                    "Announcement saved as {} ({}).",
                    receipt.id,
                    status_label(&receipt.status)
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_cal_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let save_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(save_error.as_ref());
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = cal_announcement_locked(
        intent_now.as_ref(),
        &held_key.read(),
        save_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let wanted_id = existing_id.clone();
        let wanted_version = existing_version;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            match announcement_draft(
                &audience.read(),
                &title.read(),
                &content.read(),
                &start_date.read(),
                &end_date.read(),
            ) {
                Err(message) => validation.set(message),
                Ok((aud, ttl, body, start, end)) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_cal_announcement_intent(want, wanted_id.as_deref(), wanted_version, &aud, &ttl, &body, &start, &end));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again.".to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(CalAnnouncementIntent {
                        id: wanted_id.clone(),
                        expected_version: wanted_version,
                        audience_id: aud,
                        title: ttl,
                        content: body,
                        start_date: start,
                        end_date: end,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now || intent_now.is_some() {
                validation.set(String::new());
                let mut next = save;
                next.restart();
            }
        })
    };
    let is_invalid = matches!(&save_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&save_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&save_error, Some(AppsError::Conflict(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Announcement form",
            h2 { class: "app-h2", if existing_id.is_some() { "Edit announcement" } else { "New announcement" } }
            div { class: "app-form-field",
                label { r#for: "app-cal-ann-{surface}-audience", "Audience id (company, branch or department)" }
                input {
                    id: "app-cal-ann-{surface}-audience", class: "app-input", r#type: "text",
                    value: "{audience.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        audience.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "app-cal-ann-{surface}-title", "Announcement title" }
                input {
                    id: "app-cal-ann-{surface}-title", class: "app-input", r#type: "text",
                    value: "{title.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        title.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "app-cal-ann-{surface}-content", "Announcement content" }
                textarea {
                    id: "app-cal-ann-{surface}-content", class: "app-input app-area", rows: "3",
                    value: "{content.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        content.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "app-cal-ann-{surface}-start", "First visible date (YYYY-MM-DD)" }
                input {
                    id: "app-cal-ann-{surface}-start", class: "app-input", r#type: "text", placeholder: "2026-12-24",
                    value: "{start_date.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        start_date.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "app-cal-ann-{surface}-end", "Last visible date, inclusive (YYYY-MM-DD)" }
                input {
                    id: "app-cal-ann-{surface}-end", class: "app-input", r#type: "text", placeholder: "2026-12-26",
                    value: "{end_date.read()}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked { return; }
                        end_date.set(evt.value());
                        held_key.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &save_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{CAL_SAVE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this announcement, so it was not saved. Correct the details above and try again." }
                }
                if is_conflict {
                    p { class: "app-muted", "This announcement changed since you opened it. Refresh the list, then try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot publish announcements in this scope." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not saved." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting && existing_id.is_some() { "Save changes" }
                if !submitting && existing_id.is_none() { "Create announcement" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn AnnouncementActions(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    event: CalEvent,
) -> Element {
    let mut intent = use_signal(|| None::<CalActionIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let init_start = event.start_date.clone().unwrap_or_default();
    let init_end = event.end_date.clone().unwrap_or_default();
    let mut start_date = use_signal(|| init_start.clone());
    let mut end_date = use_signal(|| init_end.clone());
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let apply = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                let result = match &want.action {
                    CalAction::AnnouncementStatus { status } => {
                        p.set_announcement_status(&want.id, want.expected_version, *status, &held)
                            .await
                    }
                    CalAction::AnnouncementReschedule {
                        want_status,
                        start_date,
                        end_date,
                    } => {
                        p.reschedule_announcement(
                            &want.id,
                            want.expected_version,
                            *want_status,
                            start_date,
                            end_date,
                            &held,
                        )
                        .await
                    }
                    _ => {
                        return Err(AppsError::Invalid("choose an announcement action".into()));
                    }
                };
                result.map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = apply;
        next.restart();
    });
    use_effect(move || {
        let got = apply.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                saved_line.set(format!(
                    "{} Version {}.",
                    cal_action_line(&want.action),
                    receipt.version
                ));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_cal_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = apply.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_apply = apply.read();
    let intent_now = intent.read().clone();
    let apply_error = match ((*got_apply).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_apply).is_none();
    let locked = cal_action_locked(
        intent_now.as_ref(),
        &held_key.read(),
        apply_error.as_ref(),
        *latched.read(),
    );
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let event_id = event.id.clone();
    let event_version = event.version;
    let event_status = CalAnnouncementStatus::parse(&event.status);
    let do_action = {
        let locked_now = locked;
        let busy_now = submitting;
        Callback::new(move |action: CalAction| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
                return;
            }
            let same = matches!(intent.read().as_ref(), Some(want) if same_cal_action_intent(want, &event_id, event_version, &action));
            if !same || held_key.read().is_empty() {
                match erpx_client::new_intent_nonce() {
                    Some(key) => held_key.set(key),
                    None => {
                        validation.set(
                            "A secure saving key could not be created. Try again.".to_owned(),
                        );
                        return;
                    }
                }
            }
            validation.set(String::new());
            saved_line.set(String::new());
            intent.set(Some(CalActionIntent {
                id: event_id.clone(),
                expected_version: event_version,
                action,
            }));
            let mut next = apply;
            next.restart();
        })
    };
    let retry_action = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now || intent_now.is_some() {
                validation.set(String::new());
                let mut next = apply;
                next.restart();
            }
        })
    };
    let is_invalid = matches!(&apply_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&apply_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&apply_error, Some(AppsError::Conflict(_)));
    let show_publish =
        can_action(&event, "announcement.published") && event_status.is_some();
    let show_withdraw =
        can_action(&event, "announcement.withdrawn") && event_status.is_some();
    let show_status = show_publish || show_withdraw;
    let show_move = can_action(&event, "announcement.reschedule")
        && matches!(
            event_status,
            Some(CalAnnouncementStatus::Draft) | Some(CalAnnouncementStatus::Published)
        );
    if !show_status && !show_move {
        return rsx! {};
    }
    rsx! {
        section { class: "app-card", aria_label: "Announcement actions",
            h2 { class: "app-h2", "Announcement actions" }
            if show_status {
                div { class: "app-scope-row",
                    if show_publish
                        && (event_status == Some(CalAnnouncementStatus::Draft)
                            || event_status == Some(CalAnnouncementStatus::Withdrawn)) {
                        button {
                            class: "app-btn",
                            disabled: submitting,
                            onclick: move |_| {
                                do_action.call(CalAction::AnnouncementStatus {
                                    status: CalAnnouncementStatus::Published,
                                });
                            },
                            "Publish announcement"
                        }
                    }
                    if show_withdraw && event_status == Some(CalAnnouncementStatus::Published) {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting,
                            onclick: move |_| {
                                do_action.call(CalAction::AnnouncementStatus {
                                    status: CalAnnouncementStatus::Withdrawn,
                                });
                            },
                            "Withdraw announcement"
                        }
                    }
                }
            }
            if show_move {
                div { class: "app-form-field",
                    label { r#for: "app-cal-ann-move-start", "New first visible date (YYYY-MM-DD)" }
                    input {
                        id: "app-cal-ann-move-start", class: "app-input", r#type: "text",
                        value: "{start_date.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            start_date.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                div { class: "app-form-field",
                    label { r#for: "app-cal-ann-move-end", "New last visible date (YYYY-MM-DD)" }
                    input {
                        id: "app-cal-ann-move-end", class: "app-input", r#type: "text",
                        value: "{end_date.read()}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked { return; }
                            end_date.set(evt.value());
                            held_key.set(String::new());
                        },
                    }
                }
                button {
                    class: "app-btn",
                    disabled: submitting,
                    onclick: move |_| {
                        let start = start_date.read().trim().to_owned();
                        let end = end_date.read().trim().to_owned();
                        if start.is_empty() || end.is_empty() || end < start {
                            validation.set("Choose a valid announcement date range.".to_owned());
                            return;
                        }
                        if let Some(want_status) = event_status {
                            do_action.call(CalAction::AnnouncementReschedule {
                                want_status,
                                start_date: start,
                                end_date: end,
                            });
                        }
                    },
                    "Move announcement dates"
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &apply_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{CAL_ACTION_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_action.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this action, so nothing changed." }
                }
                if is_conflict {
                    p { class: "app-muted", "This announcement changed since you opened it. Refresh the list, then try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot do this on this announcement." }
                }
            }
            if browse_cleared(apply_error.as_ref()) {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
        }
    }
}

type CalListKey = (String, Option<CalPreset>, CalView, String, String);

#[allow(non_snake_case)]
pub fn Appointments(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<(CalListKey, CalPage)>);
    let mut search_draft = use_signal(String::new);
    let mut search_applied = use_signal(String::new);
    let mut date_draft = use_signal(String::new);
    let mut date_applied = use_signal(String::new);
    let mut preset = use_signal(|| None::<CalPreset>);
    let mut cal_view = use_signal(|| CalView::Week);
    let mut picked = use_signal(|| None::<CalEvent>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: CalListKey = (
            key_stamp.read().clone(),
            *preset.read(),
            *cal_view.read(),
            date_applied.read().clone(),
            search_applied.read().clone(),
        );
        let want = *want_pages.read();
        let mut got: Vec<CalPage> = Vec::new();
        let mut cursor: i64 = 0;
        let mut follow: Option<i64> = None;
        for _ in 0..want {
            let query = CalQuery {
                date: if key.3.trim().is_empty() {
                    None
                } else {
                    Some(key.3.clone())
                },
                view: key.2,
                preset: key.1,
                search: key.4.clone(),
                cursor,
                ..CalQuery::default()
            };
            match p.list_appointments(&query).await {
                Ok(page) => {
                    let current = if cursor == 0 { None } else { Some(cursor) };
                    let next = event_cursor(current, &page);
                    got.push(page);
                    follow = next;
                    match next {
                        Some(value) => cursor = value,
                        None => break,
                    }
                }
                Err(error) => return (key, Err(error)),
            }
        }
        let mut joined = join_event_pages(got);
        joined.next_cursor = follow;
        (key, Ok(joined))
    });
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_cal_revision(&stamp_now));
    use_effect(move || {
        let current = shared_cal_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        picked.set(None);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        picked.set(None);
        search_draft.set(String::new());
        search_applied.set(String::new());
        date_draft.set(String::new());
        date_applied.set(String::new());
        preset.set(None);
        cal_view.set(CalView::Week);
        want_pages.set(1);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        let current: CalListKey = (
            key_stamp.read().clone(),
            *preset.read(),
            *cal_view.read(),
            date_applied.read().clone(),
            search_applied.read().clone(),
        );
        match got {
            Some((key, Ok(page))) if key == current => {
                shown.set(Some((key, page)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if picked.read().is_some() {
                    picked.set(None);
                }
                if *want_pages.read() != 1 {
                    want_pages.set(1);
                }
            }
            _ => {}
        }
    });
    let current_key: CalListKey = (
        key_stamp.read().clone(),
        *preset.read(),
        *cal_view.read(),
        date_applied.read().clone(),
        search_applied.read().clone(),
    );
    let got_list = list.read().clone();
    let list_error = match &got_list {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let busy = match &got_list {
        Some((key, _)) => *key != current_key,
        None => true,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == current_key { Some(page) } else { None });
    let fresh_page = match &got_list {
        Some((key, Ok(page))) if *key == current_key => Some(page.clone()),
        _ => None,
    };
    let items_page = shown_page.or(fresh_page);
    let ready = items_page.is_some();
    let denied = list_cleared(list_error.as_ref());
    let loaded = items_page.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let items: Vec<CalEvent> = if denied {
        Vec::new()
    } else {
        items_page
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default()
    };
    let waiting = !ready && busy && list_error.is_none();
    let partial = items_page.as_ref().is_some_and(|page| page.partial);
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading\u{2026}".to_owned()
    } else if ready {
        let line = showing_line(items.len(), Some(loaded), "appointment", "appointments");
        if partial {
            format!("{line} Some sources failed; results may be incomplete.")
        } else {
            line
        }
    } else {
        String::new()
    };
    let preset_now = *preset.read();
    let view_now = *cal_view.read();
    let filters_active = preset_now.is_some()
        || view_now != CalView::Week
        || !search_applied.read().trim().is_empty()
        || !date_applied.read().trim().is_empty();
    let no_matches = ready && items.is_empty() && filters_active && list_error.is_none();
    let no_records = ready && items.is_empty() && !filters_active && list_error.is_none();
    let more = items_page
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let can_schedule = items_page.as_ref().is_some_and(|page| page.can_schedule);
    let want_now = if denied { None } else { picked.read().clone() };
    let draft_now = search_draft.read().clone();
    let date_now = date_draft.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut next = list;
        next.restart();
    });
    let reset_list = Callback::new(move |_: ()| {
        want_pages.set(1);
        shown.set(None);
        picked.set(None);
        let mut next = list;
        next.restart();
    });
    let apply_filters = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_applied.set(search_draft.read().clone());
            date_applied.set(date_draft.read().clone());
            reset_list.call(());
        })
    };
    let clear_filters = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            date_draft.set(String::new());
            date_applied.set(String::new());
            preset.set(None);
            cal_view.set(CalView::Week);
            reset_list.call(());
        })
    };
    let pick_preset = {
        let reset_list = reset_list.clone();
        Callback::new(move |value: Option<CalPreset>| {
            if *preset.read() == value {
                return;
            }
            preset.set(value);
            reset_list.call(());
        })
    };
    let pick_view = {
        let reset_list = reset_list.clone();
        Callback::new(move |value: CalView| {
            if *cal_view.read() == value {
                return;
            }
            cal_view.set(value);
            reset_list.call(());
        })
    };
    let load_more = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut again = list;
        again.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if picked.read().is_some() {
                        picked.set(None);
                    }
                }
            },
            style { "{CSS}" }
            {head("Appointments", &holding_slug)}
            if ready && can_schedule {
                {AppointmentCompose(port.clone(), holding_slug.clone(), None, "list")}
            }
            if ready && !can_schedule {
                p { class: "app-muted", "Your current role cannot schedule appointments. Ask a scheduling delegate for access." }
            }
            section { class: "app-card", aria_label: "Appointments",
                h2 { class: "app-h2", "Appointments" }
                div { class: "app-search",
                    label { r#for: "app-cal-appt-query", "Search appointments" }
                    div { class: "app-search-row",
                        input {
                            id: "app-cal-appt-query", class: "app-input", r#type: "search",
                            placeholder: "Title or participant",
                            value: "{draft_now}",
                            oninput: move |evt| search_draft.set(evt.value()),
                            onkeydown: move |evt| {
                                if evt.key() == Key::Named(NamedKey::Enter) {
                                    apply_filters.call(());
                                }
                            },
                        }
                        button { class: "app-btn", onclick: move |_| apply_filters.call(()), "Apply" }
                        if filters_active {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| clear_filters.call(()),
                                "Clear filters"
                            }
                        }
                    }
                    label { r#for: "app-cal-appt-date", "Date (YYYY-MM-DD)" }
                    div { class: "app-search-row",
                        input {
                            id: "app-cal-appt-date", class: "app-input", r#type: "text", placeholder: "2026-12-01",
                            value: "{date_now}",
                            oninput: move |evt| date_draft.set(evt.value()),
                            onkeydown: move |evt| {
                                if evt.key() == Key::Named(NamedKey::Enter) {
                                    apply_filters.call(());
                                }
                            },
                        }
                    }
                }
                div { class: "app-scope-row", role: "group", aria_label: "Appointment preset",
                    button {
                        class: if preset_now.is_none() { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if preset_now.is_none() { "true" } else { "false" },
                        onclick: move |_| pick_preset.call(None),
                        "All"
                    }
                    button {
                        class: if preset_now == Some(CalPreset::Mine) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if preset_now == Some(CalPreset::Mine) { "true" } else { "false" },
                        onclick: move |_| pick_preset.call(Some(CalPreset::Mine)),
                        "Mine"
                    }
                    button {
                        class: if preset_now == Some(CalPreset::Team) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if preset_now == Some(CalPreset::Team) { "true" } else { "false" },
                        onclick: move |_| pick_preset.call(Some(CalPreset::Team)),
                        "Team"
                    }
                    button {
                        class: if preset_now == Some(CalPreset::Coverage) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if preset_now == Some(CalPreset::Coverage) { "true" } else { "false" },
                        onclick: move |_| pick_preset.call(Some(CalPreset::Coverage)),
                        "Coverage"
                    }
                }
                div { class: "app-scope-row", role: "group", aria_label: "Calendar view",
                    for value in [CalView::Day, CalView::Week, CalView::Month, CalView::Agenda] {
                        button {
                            key: "{value.as_str()}",
                            class: if view_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if view_now == value { "true" } else { "false" },
                            onclick: move |_| pick_view.call(value),
                            "{value.as_str()}"
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search or date." }
                    }
                }
                if no_records {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No appointments yet" }
                        p { class: "app-muted", "Appointments in this view will appear here as soon as they are scheduled." }
                    }
                }
                div { class: "app-rows",
                    for event in items.clone() {
                        {
                            let row = event_row(&event);
                            let active = want_now.as_ref().is_some_and(|picked_event| {
                                picked_event.id == event.id && picked_event.occurrence_id == event.occurrence_id
                            });
                            rsx! {
                                button {
                                    key: "{event.id}@{event.occurrence_id.as_deref().unwrap_or_default()}",
                                    class: if active { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if active { "true" } else { "false" },
                                    onclick: move |_| picked.set(Some(event.clone())),
                                    span {
                                        span { class: "app-row-title", "{row.title}" }
                                        span { class: "app-row-sub", "{row.sub}" }
                                    }
                                    span { class: "app-row-amount", "{row.meta}" }
                                }
                            }
                        }
                    }
                }
                if ready && more {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| load_more.call(()),
                        "Load more appointments"
                    }
                }
            }
            if let Some(event) = &want_now {
                section { class: "app-card", aria_label: "Appointment record",
                    h2 { class: "app-h2", "{kind_label(&event.kind)}" }
                    {event_detail(event)}
                    {AppointmentActions(port.clone(), holding_slug.clone(), event.clone())}
                    if can_action(event, "appointment.save") && !event.redacted {
                        {AppointmentCompose(port.clone(), holding_slug.clone(), Some(event.clone()), "edit")}
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

type AnnListKey = (String, Option<CalPreset>, CalView, String, String, bool);

#[allow(non_snake_case)]
pub fn Announcements(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<(AnnListKey, CalPage)>);
    let mut search_draft = use_signal(String::new);
    let mut search_applied = use_signal(String::new);
    let mut date_draft = use_signal(String::new);
    let mut date_applied = use_signal(String::new);
    let mut preset = use_signal(|| None::<CalPreset>);
    let mut cal_view = use_signal(|| CalView::Week);
    let mut published_only = use_signal(|| false);
    let mut picked = use_signal(|| None::<CalEvent>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: AnnListKey = (
            key_stamp.read().clone(),
            *preset.read(),
            *cal_view.read(),
            date_applied.read().clone(),
            search_applied.read().clone(),
            *published_only.read(),
        );
        if key.5 {
            return match p.list_published_announcements().await {
                Ok(published) => {
                    let partial = published.sources.iter().any(|source| source.status == "error");
                    (
                        key,
                        Ok(CalPage {
                            from: String::new(),
                            to: String::new(),
                            items: published.items,
                            next_cursor: None,
                            sources: published.sources,
                            partial,
                            can_schedule: false,
                            can_announce: false,
                            team_default: false,
                            self_person_id: None,
                        }),
                    )
                }
                Err(error) => (key, Err(error)),
            };
        }
        let want = *want_pages.read();
        let mut got: Vec<CalPage> = Vec::new();
        let mut cursor: i64 = 0;
        let mut follow: Option<i64> = None;
        for _ in 0..want {
            let query = CalQuery {
                date: if key.3.trim().is_empty() {
                    None
                } else {
                    Some(key.3.clone())
                },
                view: key.2,
                preset: key.1,
                search: key.4.clone(),
                cursor,
                ..CalQuery::default()
            };
            match p.list_announcements(&query).await {
                Ok(page) => {
                    let current = if cursor == 0 { None } else { Some(cursor) };
                    let next = event_cursor(current, &page);
                    got.push(page);
                    follow = next;
                    match next {
                        Some(value) => cursor = value,
                        None => break,
                    }
                }
                Err(error) => return (key, Err(error)),
            }
        }
        let mut joined = join_event_pages(got);
        joined.next_cursor = follow;
        (key, Ok(joined))
    });
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_cal_revision(&stamp_now));
    use_effect(move || {
        let current = shared_cal_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        picked.set(None);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        picked.set(None);
        search_draft.set(String::new());
        search_applied.set(String::new());
        date_draft.set(String::new());
        date_applied.set(String::new());
        preset.set(None);
        cal_view.set(CalView::Week);
        published_only.set(false);
        want_pages.set(1);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        let current: AnnListKey = (
            key_stamp.read().clone(),
            *preset.read(),
            *cal_view.read(),
            date_applied.read().clone(),
            search_applied.read().clone(),
            *published_only.read(),
        );
        match got {
            Some((key, Ok(page))) if key == current => {
                shown.set(Some((key, page)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if picked.read().is_some() {
                    picked.set(None);
                }
                if *want_pages.read() != 1 {
                    want_pages.set(1);
                }
            }
            _ => {}
        }
    });
    let current_key: AnnListKey = (
        key_stamp.read().clone(),
        *preset.read(),
        *cal_view.read(),
        date_applied.read().clone(),
        search_applied.read().clone(),
        *published_only.read(),
    );
    let got_list = list.read().clone();
    let list_error = match &got_list {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let busy = match &got_list {
        Some((key, _)) => *key != current_key,
        None => true,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == current_key { Some(page) } else { None });
    let fresh_page = match &got_list {
        Some((key, Ok(page))) if *key == current_key => Some(page.clone()),
        _ => None,
    };
    let items_page = shown_page.or(fresh_page);
    let ready = items_page.is_some();
    let denied = list_cleared(list_error.as_ref());
    let loaded = items_page.as_ref().map(|page| page.items.len()).unwrap_or(0);
    let items: Vec<CalEvent> = if denied {
        Vec::new()
    } else {
        items_page
            .as_ref()
            .map(|page| page.items.clone())
            .unwrap_or_default()
    };
    let waiting = !ready && busy && list_error.is_none();
    let partial = items_page.as_ref().is_some_and(|page| page.partial);
    let published_now = *published_only.read();
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading\u{2026}".to_owned()
    } else if ready {
        let line = showing_line(items.len(), Some(loaded), "announcement", "announcements");
        if partial {
            format!("{line} Some sources failed; results may be incomplete.")
        } else {
            line
        }
    } else {
        String::new()
    };
    let preset_now = *preset.read();
    let view_now = *cal_view.read();
    let filters_active = published_now
        || preset_now.is_some()
        || view_now != CalView::Week
        || !search_applied.read().trim().is_empty()
        || !date_applied.read().trim().is_empty();
    let no_matches = ready && items.is_empty() && filters_active && list_error.is_none();
    let no_records = ready && items.is_empty() && !filters_active && list_error.is_none();
    let more = !published_now
        && items_page
            .as_ref()
            .map(|page| page.next_cursor.is_some())
            .unwrap_or(false);
    let can_announce = items_page.as_ref().is_some_and(|page| page.can_announce);
    let want_now = if denied { None } else { picked.read().clone() };
    let draft_now = search_draft.read().clone();
    let date_now = date_draft.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut next = list;
        next.restart();
    });
    let reset_list = Callback::new(move |_: ()| {
        want_pages.set(1);
        shown.set(None);
        picked.set(None);
        let mut next = list;
        next.restart();
    });
    let apply_filters = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_applied.set(search_draft.read().clone());
            date_applied.set(date_draft.read().clone());
            reset_list.call(());
        })
    };
    let clear_filters = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            date_draft.set(String::new());
            date_applied.set(String::new());
            preset.set(None);
            cal_view.set(CalView::Week);
            published_only.set(false);
            reset_list.call(());
        })
    };
    let pick_preset = {
        let reset_list = reset_list.clone();
        Callback::new(move |value: Option<CalPreset>| {
            if *preset.read() == value {
                return;
            }
            preset.set(value);
            reset_list.call(());
        })
    };
    let pick_view = {
        let reset_list = reset_list.clone();
        Callback::new(move |value: CalView| {
            if *cal_view.read() == value {
                return;
            }
            cal_view.set(value);
            reset_list.call(());
        })
    };
    let pick_published = {
        let reset_list = reset_list.clone();
        Callback::new(move |value: bool| {
            if *published_only.read() == value {
                return;
            }
            published_only.set(value);
            reset_list.call(());
        })
    };
    let load_more = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut again = list;
        again.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if picked.read().is_some() {
                        picked.set(None);
                    }
                }
            },
            style { "{CSS}" }
            {head("Announcements", &holding_slug)}
            if ready && can_announce && !published_now {
                {AnnouncementCompose(port.clone(), holding_slug.clone(), None, "list")}
            }
            if ready && !can_announce && !published_now {
                p { class: "app-muted", "Your current role cannot publish announcements. Ask an owner or HR manager for access." }
            }
            section { class: "app-card", aria_label: "Announcements",
                h2 { class: "app-h2", "Announcements" }
                div { class: "app-scope-row", role: "group", aria_label: "Announcement view",
                    button {
                        class: if !published_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if !published_now { "true" } else { "false" },
                        onclick: move |_| pick_published.call(false),
                        "All announcements"
                    }
                    button {
                        class: if published_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if published_now { "true" } else { "false" },
                        onclick: move |_| pick_published.call(true),
                        "Published only"
                    }
                    if filters_active {
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| clear_filters.call(()),
                            "Clear filters"
                        }
                    }
                }
                if !published_now {
                    div { class: "app-search",
                        label { r#for: "app-cal-ann-query", "Search announcements" }
                        div { class: "app-search-row",
                            input {
                                id: "app-cal-ann-query", class: "app-input", r#type: "search",
                                placeholder: "Title or content",
                                value: "{draft_now}",
                                oninput: move |evt| search_draft.set(evt.value()),
                                onkeydown: move |evt| {
                                    if evt.key() == Key::Named(NamedKey::Enter) {
                                        apply_filters.call(());
                                    }
                                },
                            }
                            button { class: "app-btn", onclick: move |_| apply_filters.call(()), "Apply" }
                        }
                        label { r#for: "app-cal-ann-date", "Date (YYYY-MM-DD)" }
                        div { class: "app-search-row",
                            input {
                                id: "app-cal-ann-date", class: "app-input", r#type: "text", placeholder: "2026-12-01",
                                value: "{date_now}",
                                oninput: move |evt| date_draft.set(evt.value()),
                                onkeydown: move |evt| {
                                    if evt.key() == Key::Named(NamedKey::Enter) {
                                        apply_filters.call(());
                                    }
                                },
                            }
                        }
                    }
                    div { class: "app-scope-row", role: "group", aria_label: "Announcement preset",
                        button {
                            class: if preset_now.is_none() { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if preset_now.is_none() { "true" } else { "false" },
                            onclick: move |_| pick_preset.call(None),
                            "All"
                        }
                        button {
                            class: if preset_now == Some(CalPreset::Mine) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if preset_now == Some(CalPreset::Mine) { "true" } else { "false" },
                            onclick: move |_| pick_preset.call(Some(CalPreset::Mine)),
                            "Mine"
                        }
                        button {
                            class: if preset_now == Some(CalPreset::Team) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if preset_now == Some(CalPreset::Team) { "true" } else { "false" },
                            onclick: move |_| pick_preset.call(Some(CalPreset::Team)),
                            "Team"
                        }
                        button {
                            class: if preset_now == Some(CalPreset::Coverage) { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                            aria_pressed: if preset_now == Some(CalPreset::Coverage) { "true" } else { "false" },
                            onclick: move |_| pick_preset.call(Some(CalPreset::Coverage)),
                            "Coverage"
                        }
                    }
                    div { class: "app-scope-row", role: "group", aria_label: "Calendar view",
                        for value in [CalView::Day, CalView::Week, CalView::Month, CalView::Agenda] {
                            button {
                                key: "{value.as_str()}",
                                class: if view_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                                aria_pressed: if view_now == value { "true" } else { "false" },
                                onclick: move |_| pick_view.call(value),
                                "{value.as_str()}"
                            }
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search or date." }
                    }
                }
                if no_records {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No announcements yet" }
                        p { class: "app-muted", "Announcements in this view will appear here as soon as they are published." }
                    }
                }
                div { class: "app-rows",
                    for event in items.clone() {
                        {
                            let row = event_row(&event);
                            let active = want_now.as_ref().is_some_and(|picked_event| {
                                picked_event.id == event.id && picked_event.occurrence_id == event.occurrence_id
                            });
                            rsx! {
                                button {
                                    key: "{event.id}",
                                    class: if active { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if active { "true" } else { "false" },
                                    onclick: move |_| picked.set(Some(event.clone())),
                                    span {
                                        span { class: "app-row-title", "{row.title}" }
                                        span { class: "app-row-sub", "{row.sub}" }
                                    }
                                    span { class: "app-row-amount", "{row.meta}" }
                                }
                            }
                        }
                    }
                }
                if ready && more {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| load_more.call(()),
                        "Load more announcements"
                    }
                }
            }
            if let Some(event) = &want_now {
                section { class: "app-card", aria_label: "Announcement record",
                    h2 { class: "app-h2", "{kind_label(&event.kind)}" }
                    {event_detail(event)}
                    {AnnouncementActions(port.clone(), holding_slug.clone(), event.clone())}
                    if can_action(event, "announcement.save") && !event.redacted {
                        {AnnouncementCompose(port.clone(), holding_slug.clone(), Some(event.clone()), "edit")}
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn HierarchyList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut want_pages = use_signal(|| 1usize);
    let mut shown = use_signal(|| None::<((String, String), crate::port::CalHierarchy)>);
    let mut search_draft = use_signal(String::new);
    let mut search_applied = use_signal(String::new);
    let mut picked = use_signal(|| None::<crate::port::CalPerson>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: (String, String) = (key_stamp.read().clone(), search_applied.read().clone());
        let want = *want_pages.read();
        let mut nodes: Vec<crate::port::CalNode> = Vec::new();
        let mut people: Vec<crate::port::CalPerson> = Vec::new();
        let mut seen_nodes = BTreeSet::new();
        let mut seen_people = BTreeSet::new();
        let mut self_person_id: Option<String> = None;
        let mut cursor: i64 = 0;
        let mut follow: Option<i64> = None;
        for _ in 0..want {
            match p.list_calendar_hierarchy(cursor, &key.1, 200).await {
                Ok(page) => {
                    self_person_id = page.self_person_id;
                    let next = page.next_cursor.filter(|value| {
                        !(cursor != 0 && *value == cursor)
                    });
                    follow = next;
                    for node in page.nodes {
                        if seen_nodes.insert(node.id.clone()) {
                            nodes.push(node);
                        }
                    }
                    for person in page.people {
                        if seen_people.insert(person.id.clone()) {
                            people.push(person);
                        }
                    }
                    match next {
                        Some(value) => cursor = value,
                        None => break,
                    }
                }
                Err(error) => return (key, Err(error)),
            }
        }
        (
            key,
            Ok(crate::port::CalHierarchy {
                nodes,
                people,
                next_cursor: follow,
                self_person_id,
            }),
        )
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        picked.set(None);
        search_draft.set(String::new());
        search_applied.set(String::new());
        want_pages.set(1);
        let mut next = list;
        next.restart();
    });
    use_effect(move || {
        let got = list.read().clone();
        let current: (String, String) = (key_stamp.read().clone(), search_applied.read().clone());
        match got {
            Some((key, Ok(page))) if key == current => {
                shown.set(Some((key, page)));
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if picked.read().is_some() {
                    picked.set(None);
                }
                if *want_pages.read() != 1 {
                    want_pages.set(1);
                }
            }
            _ => {}
        }
    });
    let current_key: (String, String) = (key_stamp.read().clone(), search_applied.read().clone());
    let got_list = list.read().clone();
    let list_error = match &got_list {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let busy = match &got_list {
        Some((key, _)) => *key != current_key,
        None => true,
    };
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == current_key { Some(page) } else { None });
    let fresh_page = match &got_list {
        Some((key, Ok(page))) if *key == current_key => Some(page.clone()),
        _ => None,
    };
    let items_page = shown_page.or(fresh_page);
    let ready = items_page.is_some();
    let denied = list_cleared(list_error.as_ref());
    let people: Vec<crate::port::CalPerson> = if denied {
        Vec::new()
    } else {
        items_page
            .as_ref()
            .map(|page| page.people.clone())
            .unwrap_or_default()
    };
    let node_count = items_page.as_ref().map(|page| page.nodes.len()).unwrap_or(0);
    let waiting = !ready && busy && list_error.is_none();
    let status_text = if denied {
        String::new()
    } else if waiting {
        "Loading\u{2026}".to_owned()
    } else if ready {
        format!("{} people \u{00b7} {node_count} groups", people.len())
    } else {
        String::new()
    };
    let filters_active = !search_applied.read().trim().is_empty();
    let no_matches = ready && people.is_empty() && filters_active && list_error.is_none();
    let no_records = ready && people.is_empty() && !filters_active && list_error.is_none();
    let more = items_page
        .as_ref()
        .map(|page| page.next_cursor.is_some())
        .unwrap_or(false);
    let want_now = if denied { None } else { picked.read().clone() };
    let draft_now = search_draft.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut next = list;
        next.restart();
    });
    let reset_list = Callback::new(move |_: ()| {
        want_pages.set(1);
        shown.set(None);
        picked.set(None);
        let mut next = list;
        next.restart();
    });
    let apply_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_applied.set(search_draft.read().clone());
            reset_list.call(());
        })
    };
    let clear_search = {
        let reset_list = reset_list.clone();
        Callback::new(move |_: ()| {
            search_draft.set(String::new());
            search_applied.set(String::new());
            reset_list.call(());
        })
    };
    let load_more = Callback::new(move |_: ()| {
        let next = *want_pages.read() + 1;
        want_pages.set(next);
        let mut again = list;
        again.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if picked.read().is_some() {
                        picked.set(None);
                    }
                }
            },
            style { "{CSS}" }
            {head("Calendar people", &holding_slug)}
            section { class: "app-card", aria_label: "Calendar people",
                h2 { class: "app-h2", "People and groups" }
                div { class: "app-search",
                    label { r#for: "app-cal-people-query", "Search people" }
                    div { class: "app-search-row",
                        input {
                            id: "app-cal-people-query", class: "app-input", r#type: "search",
                            placeholder: "Name",
                            value: "{draft_now}",
                            oninput: move |evt| search_draft.set(evt.value()),
                            onkeydown: move |evt| {
                                if evt.key() == Key::Named(NamedKey::Enter) {
                                    apply_search.call(());
                                }
                            },
                        }
                        button { class: "app-btn", onclick: move |_| apply_search.call(()), "Search" }
                        if filters_active {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| clear_search.call(()),
                                "Clear search"
                            }
                        }
                    }
                }
                p { class: "app-muted", role: "status", "{status_text}" }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if no_matches {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No matches" }
                        p { class: "app-muted", "Try a different search." }
                    }
                }
                if no_records {
                    div { class: "app-empty",
                        p { class: "app-empty-title", "No people yet" }
                        p { class: "app-muted", "People in this workspace will appear here." }
                    }
                }
                div { class: "app-rows",
                    for person in people.clone() {
                        {
                            let active = want_now.as_ref().is_some_and(|picked_person| picked_person.id == person.id);
                            rsx! {
                                button {
                                    key: "{person.id}",
                                    class: if active { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if active { "true" } else { "false" },
                                    onclick: move |_| picked.set(Some(person.clone())),
                                    span {
                                        span { class: "app-row-title", "{person.name}" }
                                        span { class: "app-row-sub", "{person.status}" }
                                    }
                                    span { class: "app-row-amount", "{person.id}" }
                                }
                            }
                        }
                    }
                }
                if ready && more {
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| load_more.call(()),
                        "Load more people"
                    }
                }
            }
            if let Some(person) = &want_now {
                section { class: "app-card", aria_label: "Person record",
                    h2 { class: "app-h2", "{person.name}" }
                    dl { class: "app-fields",
                        div { class: "app-field", dt { "Status" } dd { "{person.status}" } }
                        if let Some(value) = &person.user_id {
                            div { class: "app-field", dt { "Account" } dd { "{value}" } }
                        }
                        if let Some(value) = &person.department_id {
                            div { class: "app-field", dt { "Department" } dd { "{value}" } }
                        }
                        if let Some(value) = &person.branch_id {
                            div { class: "app-field", dt { "Branch" } dd { "{value}" } }
                        }
                        if let Some(value) = &person.manager_id {
                            div { class: "app-field", dt { "Manager" } dd { "{value}" } }
                        }
                    }
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::cal_local_seed;

    #[test]
    fn cal_local_seed_formats_epoch_in_timezone() {
        assert_eq!(cal_local_seed(0, "UTC"), "1970-01-01T00:00");
        assert_eq!(cal_local_seed(0, "Asia/Bangkok"), "1970-01-01T07:00");
        assert_eq!(
            cal_local_seed(1790000000000, "Asia/Bangkok"),
            "2026-09-21T21:13"
        );
        assert_eq!(
            cal_local_seed(1790003600000, "Asia/Bangkok"),
            "2026-09-21T22:13"
        );
        assert_eq!(cal_local_seed(0, "Europe/Berlin"), "1970-01-01T00:00");
        assert_eq!(cal_local_seed(0, "America/New_York"), "1970-01-01T00:00");
        assert_eq!(
            cal_local_seed(1790000000000, "Asia/Tokyo"),
            "2026-09-21T14:13"
        );
    }
}
