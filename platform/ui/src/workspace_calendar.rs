use dioxus::prelude::*;
use std::collections::BTreeSet;
use std::fmt;

use crate::workspace_grid::MEDIUM_MIN_WIDTH;

pub const MAX_EVENTS: usize = 1024;
pub const MAX_TRANSITIONS: usize = 512;
pub const MAX_ZONE_NAME: usize = 80;
pub const MAX_OFFSET_SECONDS: i32 = 18 * 3_600;
pub const MAX_EVENT_SECONDS: i64 = 366 * 86_400;
pub const DAY_SECONDS: i64 = 86_400;
pub const NUDGE_BUTTON_SECONDS: i64 = 900;
pub const NUDGE_KEY_SECONDS: i64 = 3_600;
pub const HOUR_ROW_PX: u32 = 44;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalError {
    EmptyZoneName,
    ZoneNameTooLong,
    ZoneNameControl,
    BadOffset(i32),
    TooManyTransitions,
    UnsortedTransitions,
    BadDate(i32, u32, u32),
    InvalidLocal(i64),
    Gap(i64),
    Ambiguous(i64),
    TooManyEvents,
    EmptyId,
    BadTitle(String),
    BadRange(String),
    DurationTooLong(String),
    Duplicate(String),
    Forbidden(String),
    Unknown(String),
}

impl fmt::Display for CalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CalError::EmptyZoneName => write!(f, "timezone name is empty"),
            CalError::ZoneNameTooLong => write!(f, "timezone name is too long"),
            CalError::ZoneNameControl => write!(f, "timezone name has control characters"),
            CalError::BadOffset(offset) => write!(f, "timezone offset is out of range: {offset}"),
            CalError::TooManyTransitions => write!(f, "timezone transition count exceeds the maximum"),
            CalError::UnsortedTransitions => write!(f, "timezone transitions are not increasing"),
            CalError::BadDate(year, month, day) => {
                write!(f, "invalid calendar date: {year:04}-{month:02}-{day:02}")
            }
            CalError::InvalidLocal(wall) => write!(f, "invalid local time of day: {wall}"),
            CalError::Gap(wall) => write!(f, "local time does not exist: {wall}"),
            CalError::Ambiguous(wall) => write!(f, "local time is ambiguous: {wall}"),
            CalError::TooManyEvents => write!(f, "event count exceeds the maximum"),
            CalError::EmptyId => write!(f, "event id is empty"),
            CalError::BadTitle(id) => write!(f, "event {id} has an invalid title"),
            CalError::BadRange(id) => write!(f, "event {id} ends before it starts"),
            CalError::DurationTooLong(id) => write!(f, "event {id} is too long"),
            CalError::Duplicate(id) => write!(f, "duplicate event id: {id}"),
            CalError::Forbidden(id) => write!(f, "event {id} cannot be rescheduled"),
            CalError::Unknown(id) => write!(f, "unknown event id: {id}"),
        }
    }
}

impl std::error::Error for CalError {}

pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let mut year = i64::from(year);
    if month <= 2 {
        year -= 1;
    }
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * i64::from(mp) + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year as i32, month, day)
}

fn leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub fn new(year: i32, month: u32, day: u32) -> Result<Self, CalError> {
        if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return Err(CalError::BadDate(year, month, day));
        }
        Ok(Self { year, month, day })
    }

    pub fn is_valid(self) -> bool {
        (1..=12).contains(&self.month)
            && self.day >= 1
            && self.day <= days_in_month(self.year, self.month)
    }

    pub fn days(self) -> i64 {
        days_from_civil(self.year, self.month, self.day)
    }

    pub fn from_days(days: i64) -> Self {
        let (year, month, day) = civil_from_days(days);
        Self { year, month, day }
    }

    pub fn add_days(self, days: i64) -> Self {
        if !self.is_valid() {
            return self;
        }
        Self::from_days(self.days().saturating_add(days))
    }

    pub fn weekday(self) -> u32 {
        (self.days() + 3).rem_euclid(7) as u32
    }

    pub fn label(self) -> String {
        if !self.is_valid() {
            return String::new();
        }
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    pub fn long_label(self) -> String {
        if !self.is_valid() {
            return String::new();
        }
        let name = MONTHS
            .get(self.month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("Month");
        format!("{name} {}, {}", self.day, self.year)
    }

    pub fn weekday_label(self) -> &'static str {
        if !self.is_valid() {
            return "";
        }
        WEEKDAYS.get(self.weekday() as usize).copied().unwrap_or("")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OffsetTransition {
    pub utc_seconds: i64,
    pub offset_after_seconds: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    name: String,
    initial_offset_seconds: i32,
    transitions: Vec<OffsetTransition>,
}

fn offset_ok(offset: i32) -> bool {
    (-MAX_OFFSET_SECONDS..=MAX_OFFSET_SECONDS).contains(&offset)
}

impl Zone {
    pub fn fixed(name: impl Into<String>, offset_seconds: i32) -> Result<Self, CalError> {
        Self::new(name, offset_seconds, Vec::new())
    }

    pub fn new(
        name: impl Into<String>,
        initial_offset_seconds: i32,
        transitions: Vec<OffsetTransition>,
    ) -> Result<Self, CalError> {
        let zone = Self {
            name: name.into(),
            initial_offset_seconds,
            transitions,
        };
        zone.validate()?;
        Ok(zone)
    }

    pub fn validate(&self) -> Result<(), CalError> {
        if self.name.trim().is_empty() {
            return Err(CalError::EmptyZoneName);
        }
        if self.name.chars().count() > MAX_ZONE_NAME {
            return Err(CalError::ZoneNameTooLong);
        }
        if self.name.chars().any(char::is_control) {
            return Err(CalError::ZoneNameControl);
        }
        if !offset_ok(self.initial_offset_seconds) {
            return Err(CalError::BadOffset(self.initial_offset_seconds));
        }
        if self.transitions.len() > MAX_TRANSITIONS {
            return Err(CalError::TooManyTransitions);
        }
        let mut previous: Option<i64> = None;
        for transition in &self.transitions {
            if !offset_ok(transition.offset_after_seconds) {
                return Err(CalError::BadOffset(transition.offset_after_seconds));
            }
            if previous.is_some_and(|last| transition.utc_seconds <= last) {
                return Err(CalError::UnsortedTransitions);
            }
            previous = Some(transition.utc_seconds);
        }
        Ok(())
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn offset_at(&self, utc_seconds: i64) -> i32 {
        let index = self
            .transitions
            .partition_point(|transition| transition.utc_seconds <= utc_seconds);
        if index == 0 {
            self.initial_offset_seconds
        } else {
            self.transitions[index - 1].offset_after_seconds
        }
    }

    pub fn offsets(&self) -> Vec<i32> {
        let mut seen: BTreeSet<i32> = BTreeSet::from([self.initial_offset_seconds]);
        for transition in &self.transitions {
            seen.insert(transition.offset_after_seconds);
        }
        seen.into_iter().collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapPolicy {
    Reject,
    ShiftForward,
    ShiftBackward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlapPolicy {
    Reject,
    Earlier,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub date: Date,
    pub seconds_of_day: i32,
    pub offset_seconds: i32,
    pub fold: bool,
}

fn wall_candidates(zone: &Zone, wall_seconds: i64) -> Vec<i64> {
    let mut found: Vec<i64> = Vec::new();
    for offset in zone.offsets() {
        let candidate = wall_seconds - i64::from(offset);
        if zone.offset_at(candidate) == offset && !found.contains(&candidate) {
            found.push(candidate);
        }
    }
    found.sort_unstable();
    found
}

fn gap_step(zone: &Zone, wall_seconds: i64) -> Option<(i64, i64)> {
    for transition in &zone.transitions {
        let before = i64::from(zone.offset_at(transition.utc_seconds - 1));
        let after = i64::from(transition.offset_after_seconds);
        if after > before
            && wall_seconds >= transition.utc_seconds + before
            && wall_seconds < transition.utc_seconds + after
        {
            return Some((transition.utc_seconds, before));
        }
    }
    None
}

pub fn utc_to_local(zone: &Zone, utc_seconds: i64) -> LocalTime {
    let offset = zone.offset_at(utc_seconds);
    let wall = utc_seconds + i64::from(offset);
    let days = wall.div_euclid(DAY_SECONDS);
    let seconds = wall.rem_euclid(DAY_SECONDS) as i32;
    let candidates = wall_candidates(zone, wall);
    LocalTime {
        date: Date::from_days(days),
        seconds_of_day: seconds,
        offset_seconds: offset,
        fold: candidates.len() > 1 && candidates.first() != Some(&utc_seconds),
    }
}

pub fn local_to_utc(
    zone: &Zone,
    date: Date,
    seconds_of_day: i32,
    gap: GapPolicy,
    overlap: OverlapPolicy,
) -> Result<i64, CalError> {
    if !date.is_valid() {
        return Err(CalError::BadDate(date.year, date.month, date.day));
    }
    if !(0..DAY_SECONDS as i32).contains(&seconds_of_day) {
        return Err(CalError::InvalidLocal(i64::from(seconds_of_day)));
    }
    let wall = date.days() * DAY_SECONDS + i64::from(seconds_of_day);
    let candidates = wall_candidates(zone, wall);
    match candidates.len() {
        1 => Ok(candidates[0]),
        0 => match gap {
            GapPolicy::Reject => Err(CalError::Gap(wall)),
            GapPolicy::ShiftForward => {
                let (_instant, before) = gap_step(zone, wall).ok_or(CalError::Gap(wall))?;
                Ok(wall - before)
            }
            GapPolicy::ShiftBackward => {
                let (instant, before) = gap_step(zone, wall).ok_or(CalError::Gap(wall))?;
                let after = i64::from(zone.offset_at(instant));
                Ok(wall - after.max(before))
            }
        },
        _ => match overlap {
            OverlapPolicy::Reject => Err(CalError::Ambiguous(wall)),
            OverlapPolicy::Earlier => Ok(candidates[0]),
            OverlapPolicy::Later => Ok(*candidates.last().unwrap_or(&candidates[0])),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HourKind {
    Normal,
    Gap,
    OverlapFirst,
    OverlapSecond,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HourSlot {
    pub local_hour: u8,
    pub utc_start: i64,
    pub utc_end: i64,
    pub kind: HourKind,
}

fn hour_boundary(zone: &Zone, wall_seconds: i64) -> i64 {
    let candidates = wall_candidates(zone, wall_seconds);
    if let Some(first) = candidates.first() {
        return *first;
    }
    if let Some((instant, _before)) = gap_step(zone, wall_seconds) {
        return instant;
    }
    wall_seconds - i64::from(zone.offset_at(wall_seconds))
}

pub fn day_bounds(zone: &Zone, date: Date) -> (i64, i64) {
    if !date.is_valid() {
        return (0, 0);
    }
    let midnight = date.days() * DAY_SECONDS;
    (
        hour_boundary(zone, midnight),
        hour_boundary(zone, midnight + DAY_SECONDS),
    )
}

pub fn day_hour_slots(zone: &Zone, date: Date) -> Vec<HourSlot> {
    if !date.is_valid() {
        return Vec::new();
    }
    let midnight = date.days() * DAY_SECONDS;
    let mut bounds: Vec<i64> = Vec::with_capacity(25);
    for hour in 0..=24u8 {
        bounds.push(hour_boundary(zone, midnight + i64::from(hour) * 3_600));
    }
    let mut slots: Vec<HourSlot> = Vec::with_capacity(25);
    for hour in 0..24u8 {
        let wall = midnight + i64::from(hour) * 3_600;
        let candidates = wall_candidates(zone, wall);
        match candidates.len() {
            0 => slots.push(HourSlot {
                local_hour: hour,
                utc_start: bounds[usize::from(hour)],
                utc_end: bounds[usize::from(hour) + 1],
                kind: HourKind::Gap,
            }),
            1 => slots.push(HourSlot {
                local_hour: hour,
                utc_start: bounds[usize::from(hour)],
                utc_end: bounds[usize::from(hour) + 1],
                kind: HourKind::Normal,
            }),
            _ => {
                slots.push(HourSlot {
                    local_hour: hour,
                    utc_start: candidates[0],
                    utc_end: *candidates.last().unwrap_or(&candidates[0]),
                    kind: HourKind::OverlapFirst,
                });
                slots.push(HourSlot {
                    local_hour: hour,
                    utc_start: *candidates.last().unwrap_or(&candidates[0]),
                    utc_end: bounds[usize::from(hour) + 1],
                    kind: HourKind::OverlapSecond,
                });
            }
        }
    }
    slots
}

pub fn clock_label(zone: &Zone, utc_seconds: i64) -> String {
    let local = utc_to_local(zone, utc_seconds);
    format!(
        "{:02}:{:02}",
        local.seconds_of_day / 3_600,
        (local.seconds_of_day % 3_600) / 60
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarEvent {
    pub id: String,
    pub title: String,
    pub start_utc: i64,
    pub end_utc: i64,
    pub visible: bool,
    pub reschedulable: bool,
}

impl CalendarEvent {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        start_utc: i64,
        end_utc: i64,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            start_utc,
            end_utc,
            visible: true,
            reschedulable: false,
        }
    }

    pub fn visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    pub fn reschedulable(mut self, reschedulable: bool) -> Self {
        self.reschedulable = reschedulable;
        self
    }

    pub fn duration_seconds(&self) -> i64 {
        self.end_utc.saturating_sub(self.start_utc)
    }
}

pub fn validate_events(events: &[CalendarEvent]) -> Result<(), CalError> {
    if events.len() > MAX_EVENTS {
        return Err(CalError::TooManyEvents);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for event in events {
        if event.id.trim().is_empty() || event.id.chars().count() > 180 {
            return Err(CalError::EmptyId);
        }
        if event.id.chars().any(char::is_control) {
            return Err(CalError::BadTitle(event.id.clone()));
        }
        let title = event.title.trim();
        if title.is_empty() || event.title.chars().count() > 200 {
            return Err(CalError::BadTitle(event.id.clone()));
        }
        if event.end_utc <= event.start_utc {
            return Err(CalError::BadRange(event.id.clone()));
        }
        if event.duration_seconds() > MAX_EVENT_SECONDS {
            return Err(CalError::DurationTooLong(event.id.clone()));
        }
        if !seen.insert(event.id.as_str()) {
            return Err(CalError::Duplicate(event.id.clone()));
        }
    }
    Ok(())
}

pub fn visible_events(events: &[CalendarEvent]) -> Vec<&CalendarEvent> {
    let mut visible: Vec<&CalendarEvent> =
        events.iter().filter(|event| event.visible).collect();
    visible.sort_by(|a, b| (a.start_utc, &a.id).cmp(&(b.start_utc, &b.id)));
    visible
}

pub fn events_on_day<'a>(
    zone: &Zone,
    date: Date,
    events: &'a [CalendarEvent],
) -> Vec<&'a CalendarEvent> {
    if !date.is_valid() {
        return Vec::new();
    }
    let (day_start, day_end) = day_bounds(zone, date);
    if day_start >= day_end {
        return Vec::new();
    }
    events
        .iter()
        .filter(|event| {
            event.visible && event.start_utc < day_end && event.end_utc > day_start
        })
        .collect()
}

pub fn event_segment(zone: &Zone, date: Date, event: &CalendarEvent) -> Option<(i64, i64)> {
    if !date.is_valid() || event.end_utc <= event.start_utc {
        return None;
    }
    let (day_start, day_end) = day_bounds(zone, date);
    let start = event.start_utc.max(day_start);
    let end = event.end_utc.min(day_end);
    if end <= start {
        return None;
    }
    Some((start, end))
}

pub fn segment_label(zone: &Zone, date: Date, event: &CalendarEvent) -> String {
    let Some((start, end)) = event_segment(zone, date, event) else {
        return String::new();
    };
    let (_, day_end) = day_bounds(zone, date);
    let tail = if end >= day_end {
        "24:00".to_string()
    } else {
        clock_label(zone, end)
    };
    format!("{} – {}", clock_label(zone, start), tail)
}

pub fn event_span_label(zone: &Zone, event: &CalendarEvent) -> String {
    if event.end_utc <= event.start_utc {
        return String::new();
    }
    let start = utc_to_local(zone, event.start_utc);
    let end = utc_to_local(zone, event.end_utc);
    if end.date == start.date {
        return format!(
            "{} {} – {}",
            start.date.long_label(),
            clock_label(zone, event.start_utc),
            clock_label(zone, event.end_utc)
        );
    }
    let end_at_day_start = event.end_utc == day_bounds(zone, end.date).0;
    if end_at_day_start {
        return format!(
            "{} {} – midnight at the start of {}",
            start.date.long_label(),
            clock_label(zone, event.start_utc),
            end.date.long_label()
        );
    }
    format!(
        "{} {} – {} {}",
        start.date.long_label(),
        clock_label(zone, event.start_utc),
        end.date.long_label(),
        clock_label(zone, event.end_utc)
    )
}

pub fn event_accessible_label(zone: &Zone, event: &CalendarEvent) -> String {
    let span = event_span_label(zone, event);
    if span.is_empty() {
        return event.title.clone();
    }
    format!("{}, {}", event.title, span)
}

pub fn placed_accessible_label(zone: &Zone, date: Date, event: &CalendarEvent) -> String {
    let Some((start, end)) = event_segment(zone, date, event) else {
        return String::new();
    };
    let clipped = event.start_utc < start || event.end_utc > end;
    if !clipped {
        return event_accessible_label(zone, event);
    }
    let (_, day_end) = day_bounds(zone, date);
    let tail = if end >= day_end {
        "midnight".to_string()
    } else {
        clock_label(zone, end)
    };
    format!(
        "{} on {} {} – {}; full event: {}",
        event.title,
        date.long_label(),
        clock_label(zone, start),
        tail,
        event_span_label(zone, event)
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedEvent {
    pub id: String,
    pub col: u32,
    pub cols: u32,
    pub top_minutes: u32,
    pub height_minutes: u32,
}

fn wall_minutes(zone: &Zone, date: Date, utc_seconds: i64) -> i64 {
    let local = utc_to_local(zone, utc_seconds);
    (local.date.days() - date.days()) * 1_440 + i64::from(local.seconds_of_day) / 60
}

fn wall_minutes_at(date: Date, wall_seconds: i64) -> i64 {
    (wall_seconds.div_euclid(DAY_SECONDS) - date.days()) * 1_440
        + wall_seconds.rem_euclid(DAY_SECONDS) / 60
}

fn wall_bottom_minutes(zone: &Zone, date: Date, start: i64, end: i64) -> i64 {
    let mut bottom = wall_minutes(zone, date, end);
    let mut cursor = start;
    for transition in &zone.transitions {
        let cut = transition.utc_seconds;
        if cut <= cursor {
            continue;
        }
        if cut >= end {
            break;
        }
        let bound = cut + i64::from(zone.offset_at(cursor));
        bottom = bottom.max(wall_minutes_at(date, bound));
        cursor = cut;
    }
    let bound = end + i64::from(zone.offset_at(cursor));
    bottom.max(wall_minutes_at(date, bound))
}

pub fn layout_day(
    zone: &Zone,
    date: Date,
    events: &[CalendarEvent],
) -> Result<Vec<PlacedEvent>, CalError> {
    if !date.is_valid() {
        return Err(CalError::BadDate(date.year, date.month, date.day));
    }
    let visible: Vec<CalendarEvent> =
        events.iter().filter(|event| event.visible).cloned().collect();
    validate_events(&visible)?;
    let (day_start, day_end) = day_bounds(zone, date);
    let mut day: Vec<&CalendarEvent> = visible
        .iter()
        .filter(|event| {
            day_start < day_end && event.start_utc < day_end && event.end_utc > day_start
        })
        .collect();
    day.sort_by(|a, b| (a.start_utc, &a.id).cmp(&(b.start_utc, &b.id)));
    let mut placed: Vec<PlacedEvent> = Vec::new();
    let mut index = 0usize;
    while index < day.len() {
        let cluster_start = index;
        let mut cluster_end = day[index].end_utc.min(day_end);
        index += 1;
        while index < day.len() && day[index].start_utc < cluster_end {
            cluster_end = cluster_end.max(day[index].end_utc.min(day_end));
            index += 1;
        }
        let mut column_ends: Vec<i64> = Vec::new();
        let mut cluster: Vec<(usize, u32)> = Vec::new();
        for position in cluster_start..index {
            let event = day[position];
            let start = event.start_utc.max(day_start);
            let slot = column_ends
                .iter()
                .position(|end| *end <= start)
                .unwrap_or(column_ends.len());
            if slot == column_ends.len() {
                column_ends.push(event.end_utc.min(day_end));
            } else {
                column_ends[slot] = event.end_utc.min(day_end);
            }
            cluster.push((position, slot as u32));
        }
        let cols = column_ends.len().max(1) as u32;
        for (position, col) in cluster {
            let event = day[position];
            let start = event.start_utc.max(day_start);
            let end = event.end_utc.min(day_end);
            let top = wall_minutes(zone, date, start).clamp(0, 1_439) as u32;
            let wall_height = if end >= day_end {
                1_440i64 - i64::from(top)
            } else {
                wall_bottom_minutes(zone, date, start, end) - i64::from(top)
            };
            let utc_height = (end - start) / 60;
            let height = if wall_height > 0 {
                wall_height
            } else {
                utc_height
            }
            .clamp(1, 1_440) as u32;
            placed.push(PlacedEvent {
                id: event.id.clone(),
                col,
                cols,
                top_minutes: top,
                height_minutes: height,
            });
        }
    }
    Ok(placed)
}

pub fn event_ids_in_order(
    zone: &Zone,
    dates: &[Date],
    events: &[CalendarEvent],
) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for date in dates {
        let mut day = events_on_day(zone, *date, events);
        day.sort_by(|a, b| (a.start_utc, &a.id).cmp(&(b.start_utc, &b.id)));
        for event in day {
            if !ordered.contains(&event.id) {
                ordered.push(event.id.clone());
            }
        }
    }
    ordered
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RescheduleRequest {
    pub id: String,
    pub new_start_utc: i64,
    pub new_end_utc: i64,
}

fn guard_event<'a>(
    events: &'a mut [CalendarEvent],
    id: &str,
    permitted: bool,
) -> Result<&'a mut CalendarEvent, CalError> {
    let event = events
        .iter_mut()
        .find(|existing| existing.id == id)
        .ok_or_else(|| CalError::Unknown(id.to_string()))?;
    if !event.visible || !event.reschedulable || !permitted {
        return Err(CalError::Forbidden(id.to_string()));
    }
    Ok(event)
}

pub fn try_reschedule(
    events: &mut Vec<CalendarEvent>,
    id: &str,
    new_start_utc: i64,
    permitted: bool,
) -> Result<RescheduleRequest, CalError> {
    let event = guard_event(events, id, permitted)?;
    let duration = event.duration_seconds();
    let new_end_utc = new_start_utc
        .checked_add(duration)
        .ok_or_else(|| CalError::BadRange(id.to_string()))?;
    if new_end_utc <= new_start_utc || duration > MAX_EVENT_SECONDS {
        return Err(CalError::BadRange(id.to_string()));
    }
    event.start_utc = new_start_utc;
    event.end_utc = new_end_utc;
    Ok(RescheduleRequest {
        id: id.to_string(),
        new_start_utc,
        new_end_utc,
    })
}

pub fn shift_event(
    events: &mut Vec<CalendarEvent>,
    id: &str,
    delta_seconds: i64,
    permitted: bool,
) -> Result<RescheduleRequest, CalError> {
    let start = events
        .iter()
        .find(|existing| existing.id == id)
        .map(|event| event.start_utc)
        .ok_or_else(|| CalError::Unknown(id.to_string()))?;
    let target = start
        .checked_add(delta_seconds)
        .ok_or_else(|| CalError::BadRange(id.to_string()))?;
    try_reschedule(events, id, target, permitted)
}

pub fn nudge_request(
    events: &[CalendarEvent],
    id: &str,
    delta_seconds: i64,
    permitted: bool,
) -> Result<RescheduleRequest, CalError> {
    let event = events
        .iter()
        .find(|existing| existing.id == id)
        .ok_or_else(|| CalError::Unknown(id.to_string()))?;
    if !can_reschedule(event, permitted) {
        return Err(CalError::Forbidden(id.to_string()));
    }
    let new_start_utc = event
        .start_utc
        .checked_add(delta_seconds)
        .ok_or_else(|| CalError::BadRange(id.to_string()))?;
    let new_end_utc = new_start_utc
        .checked_add(event.duration_seconds())
        .ok_or_else(|| CalError::BadRange(id.to_string()))?;
    if new_end_utc <= new_start_utc || event.duration_seconds() > MAX_EVENT_SECONDS {
        return Err(CalError::BadRange(id.to_string()));
    }
    Ok(RescheduleRequest {
        id: id.to_string(),
        new_start_utc,
        new_end_utc,
    })
}

pub fn can_reschedule(event: &CalendarEvent, permitted: bool) -> bool {
    event.visible && event.reschedulable && permitted
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NudgeGate {
    pending: Option<RescheduleRequest>,
    base: Option<CalendarEvent>,
}

impl NudgeGate {
    pub fn pending(&self) -> Option<&RescheduleRequest> {
        self.pending.as_ref()
    }

    fn clear(&mut self) {
        self.pending = None;
        self.base = None;
    }

    pub fn request(
        &mut self,
        events: &[CalendarEvent],
        id: &str,
        delta_seconds: i64,
        permitted: bool,
    ) -> Option<RescheduleRequest> {
        self.sync(events, permitted);
        if self.pending.is_some() {
            return None;
        }
        let base = events.iter().find(|event| event.id == id)?.clone();
        let request = nudge_request(events, id, delta_seconds, permitted).ok()?;
        self.base = Some(base);
        self.pending = Some(request.clone());
        Some(request)
    }

    pub fn sync(&mut self, host: &[CalendarEvent], permitted: bool) {
        let Some(pending) = self.pending.clone() else {
            return;
        };
        let Some(base) = self.base.clone() else {
            self.pending = None;
            return;
        };
        let event = host.iter().find(|event| event.id == pending.id);
        let same_event = event.is_some_and(|event| {
            event.title == base.title
                && event.visible == base.visible
                && event.reschedulable == base.reschedulable
        });
        let confirmed = same_event
            && event.is_some_and(|event| {
                event.start_utc == pending.new_start_utc && event.end_utc == pending.new_end_utc
            });
        let unchanged = same_event
            && event.is_some_and(|event| {
                event.start_utc == base.start_utc && event.end_utc == base.end_utc
            });
        let revoked =
            !permitted || !same_event || event.is_none_or(|event| !can_reschedule(event, true));
        if revoked || confirmed || !unchanged {
            self.pending = None;
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CalendarView {
    Day,
    #[default]
    Week,
}

pub fn days_per_page(view: CalendarView, width: u32) -> usize {
    match view {
        CalendarView::Day => 1,
        CalendarView::Week => {
            if width >= MEDIUM_MIN_WIDTH {
                7
            } else {
                1
            }
        }
    }
}

pub fn page_dates(view: CalendarView, width: u32, anchor: Date, page: i32) -> Vec<Date> {
    if !anchor.is_valid() {
        return Vec::new();
    }
    let per_page = days_per_page(view, width) as i64;
    let first = anchor.add_days(i64::from(page).saturating_mul(per_page));
    (0..per_page).map(|offset| first.add_days(offset)).collect()
}

pub fn page_label(dates: &[Date]) -> String {
    let Some(first) = dates.first() else {
        return String::new();
    };
    let Some(last) = dates.last() else {
        return first.long_label();
    };
    if !first.is_valid() || !last.is_valid() {
        return String::new();
    }
    if first == last {
        return first.long_label();
    }
    if first.year == last.year && first.month == last.month {
        let name = MONTHS
            .get(first.month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("Month");
        format!("{name} {} – {}, {}", first.day, last.day, first.year)
    } else if first.year == last.year {
        let start_name = MONTHS
            .get(first.month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("Month");
        let end_name = MONTHS
            .get(last.month.wrapping_sub(1) as usize)
            .copied()
            .unwrap_or("Month");
        format!(
            "{start_name} {} – {end_name} {}, {}",
            first.day, last.day, last.year
        )
    } else {
        format!("{} – {}", first.long_label(), last.long_label())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarKey {
    PreviousDay,
    NextDay,
    PreviousEvent,
    NextEvent,
    FirstEvent,
    LastEvent,
    NudgeEarlier,
    NudgeLater,
}

pub fn key_action(key: &Key) -> Option<CalendarKey> {
    match key {
        Key::Named(NamedKey::ArrowLeft) => Some(CalendarKey::PreviousDay),
        Key::Named(NamedKey::ArrowRight) => Some(CalendarKey::NextDay),
        Key::Named(NamedKey::ArrowUp) => Some(CalendarKey::PreviousEvent),
        Key::Named(NamedKey::ArrowDown) => Some(CalendarKey::NextEvent),
        Key::Named(NamedKey::Home) => Some(CalendarKey::FirstEvent),
        Key::Named(NamedKey::End) => Some(CalendarKey::LastEvent),
        Key::Character(text) if text == "+" || text == "=" => Some(CalendarKey::NudgeLater),
        Key::Character(text) if text == "-" || text == "_" => Some(CalendarKey::NudgeEarlier),
        _ => None,
    }
}

fn pct(part: i64, total: i64) -> String {
    format!("{:.2}", part as f64 * 100.0 / total as f64)
}

fn refreshed(source: &[CalendarEvent], incoming: &[CalendarEvent]) -> Option<Vec<CalendarEvent>> {
    if source == incoming {
        None
    } else {
        Some(incoming.to_vec())
    }
}

fn selection_ok(selected: Option<&str>, events: &[CalendarEvent]) -> bool {
    selected.is_some_and(|id| events.iter().any(|event| event.visible && event.id == id))
}

fn range_changed(
    scope: &(Date, CalendarView, usize, Zone),
    anchor: Date,
    view: CalendarView,
    width: u32,
    zone: &Zone,
) -> bool {
    *scope != (anchor, view, days_per_page(view, width), zone.clone())
}

fn window_origin_changed(
    scope: &(Date, CalendarView, usize, Zone),
    anchor: Date,
    view: CalendarView,
    width: u32,
) -> bool {
    scope.0 != anchor || scope.1 != view || scope.2 != days_per_page(view, width)
}

fn selected_in_window(
    selected: Option<&str>,
    zone: &Zone,
    dates: &[Date],
    events: &[CalendarEvent],
) -> bool {
    let Some(id) = selected else {
        return false;
    };
    let Some(event) = events
        .iter()
        .find(|event| event.visible && event.id == id)
    else {
        return false;
    };
    dates
        .iter()
        .any(|date| event_segment(zone, *date, event).is_some())
}

fn permitted_zone_name<'a>(zone: &'a Zone, visible: &[CalendarEvent]) -> &'a str {
    if visible.is_empty() {
        ""
    } else {
        zone.name()
    }
}

fn sync_pending_render(gate: &mut NudgeGate, events: &[CalendarEvent], permitted: bool) {
    gate.sync(events, permitted);
}

#[component]
pub fn WorkspaceCalendar(
    events: Vec<CalendarEvent>,
    zone: Zone,
    anchor: Date,
    view: CalendarView,
    width: u32,
    can_reschedule: bool,
    on_nudge: Option<EventHandler<RescheduleRequest>>,
    on_select: Option<EventHandler<String>>,
) -> Element {
    let mut items = use_signal(|| events.clone());
    let mut source = use_signal(|| events.clone());
    let mut window_scope = use_signal(|| (anchor, view, days_per_page(view, width), zone.clone()));
    let mut page = use_signal(|| 0i32);
    let mut selected = use_signal(|| None::<String>);
    let mut pending = use_signal(|| NudgeGate::default());
    let mut origin_changed_now = false;
    if range_changed(&window_scope.peek(), anchor, view, width, &zone) {
        let origin_changed = window_origin_changed(&window_scope.peek(), anchor, view, width);
        *window_scope.write() = (anchor, view, days_per_page(view, width), zone.clone());
        if origin_changed {
            origin_changed_now = true;
            page.set(0);
            pending.write().clear();
        }
    }
    let next = refreshed(&source.peek(), &events);
    let adopted = next.is_some();
    if let Some(fresh) = next {
        *source.write() = events.clone();
        *items.write() = fresh;
        if !selection_ok(selected.peek().as_deref(), &events) {
            selected.set(None);
        }
    }
    let granted = can_reschedule && on_nudge.is_some();
    let has_pending = pending.peek().pending().is_some();
    if has_pending && (adopted || !granted) {
        let mut gate = pending.write();
        sync_pending_render(&mut gate, &events, granted);
    }
    let current: Vec<CalendarEvent> = items.read().clone();
    let visible: Vec<CalendarEvent> = current
        .iter()
        .filter(|event| event.visible)
        .cloned()
        .collect();
    let page_value = *page.read();
    let dates = page_dates(view, width, anchor, page_value);
    if origin_changed_now
        && selected.peek().is_some()
        && !selected_in_window(selected.peek().as_deref(), &zone, &dates, &visible)
    {
        selected.set(None);
    }
    let selected_value = selected
        .read()
        .clone()
        .filter(|id| selected_in_window(Some(id), &zone, &dates, &visible));
    let ordered = event_ids_in_order(&zone, &dates, &visible);
    let selected_event = selected_value
        .as_ref()
        .and_then(|id| visible.iter().find(|event| &event.id == id).cloned());
    let label = page_label(&dates);
    let zone_label = permitted_zone_name(&zone, &visible);
    let validation = validate_events(&visible);
    let ordered_for_keys = ordered.clone();
    let nudge_for_keys = on_nudge.clone();
    let mut gate_for_keys = pending;
    let select_for_keys = on_select.clone();
    match validation {
        Err(error) => rsx! {
            div { class: "workspace-calendar", role: "region", aria_label: "Calendar",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Calendar unavailable" }
                    p { class: "fx-error", "{error}" }
                }
            }
        },
        Ok(()) => {
            let mut columns: Vec<(Date, Vec<PlacedEvent>)> = Vec::new();
            for date in &dates {
                let placed = layout_day(&zone, *date, &visible).unwrap_or_default();
                columns.push((*date, placed));
            }
            let body_height = HOUR_ROW_PX * 24;
            let gutter_style = format!("height:{body_height}px;flex:0 0 52px;position:relative;");
            let body_background = format!(
                "repeating-linear-gradient(to bottom, var(--fx-line, #dce2e9) 0 1px, transparent 1px {}px)",
                HOUR_ROW_PX
            );
            rsx! {
                div {
                    class: "workspace-calendar",
                    role: "region",
                    aria_label: "Calendar",
                    tabindex: "0",
                    onkeydown: move |evt| {
                        let Some(action) = key_action(&evt.key()) else { return };
                        match action {
                            CalendarKey::PreviousDay => {
                                let value = page.read().saturating_sub(1);
                                page.set(value);
                            }
                            CalendarKey::NextDay => {
                                let value = page.read().saturating_add(1);
                                page.set(value);
                            }
                            CalendarKey::PreviousEvent | CalendarKey::NextEvent => {
                                if !ordered_for_keys.is_empty() {
                                    let current_id = selected.read().clone();
                                    let position = current_id.as_ref().and_then(|current| {
                                        ordered_for_keys.iter().position(|id| id == current)
                                    });
                                    let next_id = match position {
                                        Some(found) if action == CalendarKey::NextEvent => {
                                            ordered_for_keys[(found + 1) % ordered_for_keys.len()].clone()
                                        }
                                        Some(found) => {
                                            let slot = (found + ordered_for_keys.len() - 1)
                                                % ordered_for_keys.len();
                                            ordered_for_keys[slot].clone()
                                        }
                                        None if action == CalendarKey::NextEvent => {
                                            ordered_for_keys[0].clone()
                                        }
                                        None => {
                                            ordered_for_keys[ordered_for_keys.len() - 1].clone()
                                        }
                                    };
                                    selected.set(Some(next_id.clone()));
                                    if let Some(handler) = select_for_keys.as_ref() {
                                        handler.call(next_id);
                                    }
                                }
                            }
                            CalendarKey::FirstEvent => {
                                if let Some(first) = ordered_for_keys.first() {
                                    let next_id = first.clone();
                                    selected.set(Some(next_id.clone()));
                                    if let Some(handler) = select_for_keys.as_ref() {
                                        handler.call(next_id);
                                    }
                                }
                            }
                            CalendarKey::LastEvent => {
                                if let Some(last) = ordered_for_keys.last() {
                                    let next_id = last.clone();
                                    selected.set(Some(next_id.clone()));
                                    if let Some(handler) = select_for_keys.as_ref() {
                                        handler.call(next_id);
                                    }
                                }
                            }
                            CalendarKey::NudgeEarlier | CalendarKey::NudgeLater => {
                                let delta = if action == CalendarKey::NudgeLater {
                                    NUDGE_KEY_SECONDS
                                } else {
                                    -NUDGE_KEY_SECONDS
                                };
                                if let Some(handler) = nudge_for_keys.as_ref() {
                                    if let Some(id) = selected
                                        .read()
                                        .clone()
                                        .filter(|id| ordered_for_keys.contains(id))
                                    {
                                        let request = gate_for_keys.write().request(
                                            &items.read(),
                                            &id,
                                            delta,
                                            can_reschedule,
                                        );
                                        if let Some(request) = request {
                                            handler.call(request);
                                        }
                                    }
                                }
                            }
                        }
                    },
                    div { class: "workspace-calendar-bar",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            aria_label: "Previous page",
                            onclick: move |_| {
                                let value = page.read().saturating_sub(1);
                                page.set(value);
                            },
                            "Previous"
                        }
                        span { class: "workspace-calendar-label", aria_label: "{label}", "{label}" }
                        span { class: "fx-muted", "{zone_label}" }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            aria_label: "Next page",
                            onclick: move |_| {
                                let value = page.read().saturating_add(1);
                                page.set(value);
                            },
                            "Next"
                        }
                    }
                    p { class: "fx-muted", "Arrow keys move between days and events. + and - reschedule the selected event." }
                    div {
                        class: "workspace-calendar-columns",
                        style: "display:flex;overflow-x:auto;gap:0.5rem;",
                        div { class: "workspace-calendar-gutter", style: "{gutter_style}",
                            for hour in 0..24u8 {
                                {
                                    let top = hour as u32 * HOUR_ROW_PX;
                                    let label = format!("{:02}:00", hour);
                                    rsx! {
                                        span {
                                            class: "workspace-calendar-hour",
                                            style: format!("position:absolute;top:{top}px;left:0;right:0;height:{}px;", HOUR_ROW_PX),
                                            "{label}"
                                        }
                                    }
                                }
                            }
                        }
                        for (date, placed_list) in &columns {
                            {
                                let date = *date;
                                let heading = format!("{} {}", date.weekday_label(), date.day);
                                let heading_label = format!("{}, {}", date.weekday_label(), date.long_label());
                                rsx! {
                                    div { key: "{date_label_key(date)}", class: "workspace-calendar-day", style: "flex:1 1 0;min-width:120px;",
                                        p { class: "workspace-calendar-day-heading", aria_label: "{heading_label}", "{heading}" }
                                        div {
                                            class: "workspace-calendar-body",
                                            style: format!("position:relative;height:{body_height}px;background-image:{body_background};"),
                                            for placed in placed_list {
                                                {
                                                    let event = visible.iter().find(|item| item.id == placed.id);
                                                    match event {
                                                        None => rsx! { span {} },
                                                        Some(event) => {
                                                            let eid = placed.id.clone();
                                                            let select_id = eid.clone();
                                                            let select_handler = on_select.clone();
                                                            let is_selected = selected_value.as_deref() == Some(eid.as_str());
                                                            let tile_class = if is_selected {
                                                                "workspace-calendar-event workspace-calendar-event-selected"
                                                            } else {
                                                                "workspace-calendar-event"
                                                            };
                                                            let pressed = if is_selected { "true" } else { "false" };
                                                            let range = segment_label(&zone, date, event);
                                                            let aria = placed_accessible_label(&zone, date, event);
                                                            let style = format!(
                                                                "position:absolute;top:{}%;height:{}%;left:{}%;width:{}%;min-height:{}px;",
                                                                pct(i64::from(placed.top_minutes), 1_440),
                                                                pct(i64::from(placed.height_minutes), 1_440),
                                                                pct(i64::from(placed.col), i64::from(placed.cols.max(1))),
                                                                pct(1, i64::from(placed.cols.max(1))),
                                                                HOUR_ROW_PX
                                                            );
                                                            rsx! {
                                                                button {
                                                                    key: "{eid}",
                                                                    class: "{tile_class}",
                                                                    style: "{style}",
                                                                    r#type: "button",
                                                                    aria_label: "{aria}",
                                                                    aria_pressed: "{pressed}",
                                                                    onclick: move |_| {
                                                                        selected.set(Some(select_id.clone()));
                                                                        if let Some(handler) = select_handler.as_ref() {
                                                                            handler.call(select_id.clone());
                                                                        }
                                                                    },
                                                                    span { class: "workspace-calendar-event-title", "{event.title}" }
                                                                    span { class: "workspace-calendar-event-time", "{range}" }
                                                                }
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    {
                        match &selected_event {
                            None => rsx! {
                                p { class: "fx-muted", "Select an event to view details." }
                            },
                            Some(event) => {
                                let detail =
                                    format!("{} · {}", event.title, event_span_label(&zone, event));
                                let permitted = crate::workspace_calendar::can_reschedule(event, can_reschedule)
                                    && on_nudge.is_some();
                                let earlier_id = event.id.clone();
                                let later_id = event.id.clone();
                                let earlier_label = format!("Move {} earlier", event.title);
                                let later_label = format!("Move {} later", event.title);
                                let earlier_handler = on_nudge.clone();
                                let later_handler = on_nudge.clone();
                                let mut gate_earlier = pending;
                                let mut gate_later = pending;
                                rsx! {
                                    div { class: "workspace-calendar-detail", role: "region", aria_label: "Selected event",
                                        span { class: "workspace-calendar-detail-label", "{detail}" }
                                        if permitted {
                                            button {
                                                class: "fx-btn fx-btn-ghost",
                                                r#type: "button",
                                                aria_label: "{earlier_label}",
                                                onclick: move |_| {
                                                    if let Some(handler) = earlier_handler.as_ref() {
                                                        let request = gate_earlier.write().request(
                                                            &items.read(),
                                                            &earlier_id,
                                                            -NUDGE_BUTTON_SECONDS,
                                                            can_reschedule,
                                                        );
                                                        if let Some(request) = request {
                                                            handler.call(request);
                                                        }
                                                    }
                                                },
                                                "Earlier"
                                            }
                                            button {
                                                class: "fx-btn fx-btn-ghost",
                                                r#type: "button",
                                                aria_label: "{later_label}",
                                                onclick: move |_| {
                                                    if let Some(handler) = later_handler.as_ref() {
                                                        let request = gate_later.write().request(
                                                            &items.read(),
                                                            &later_id,
                                                            NUDGE_BUTTON_SECONDS,
                                                            can_reschedule,
                                                        );
                                                        if let Some(request) = request {
                                                            handler.call(request);
                                                        }
                                                    }
                                                },
                                                "Later"
                                            }
                                        }
                                        if !permitted {
                                            span { class: "fx-muted", "Rescheduling unavailable" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn date_label_key(date: Date) -> String {
    date.label()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(year: i32, month: u32, day: u32, hour: u32) -> i64 {
        days_from_civil(year, month, day) * DAY_SECONDS + i64::from(hour) * 3_600
    }

    fn date(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    fn spring_zone() -> Zone {
        Zone::new(
            "America/New_York",
            -5 * 3_600,
            vec![OffsetTransition {
                utc_seconds: at(2026, 3, 8, 7),
                offset_after_seconds: -4 * 3_600,
            }],
        )
        .unwrap()
    }

    fn fall_zone() -> Zone {
        Zone::new(
            "America/New_York",
            -4 * 3_600,
            vec![OffsetTransition {
                utc_seconds: at(2026, 11, 1, 6),
                offset_after_seconds: -5 * 3_600,
            }],
        )
        .unwrap()
    }

    fn ev(id: &str, start: i64, end: i64) -> CalendarEvent {
        CalendarEvent::new(id, id, start, end).reschedulable(true)
    }

    #[test]
    fn date_weekday_leap_and_roundtrip() {
        assert_eq!(date(1970, 1, 1).weekday(), 3);
        assert_eq!(date(2026, 3, 8).weekday(), 6);
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert!(Date::new(2026, 2, 29).is_err());
        assert_eq!(Date::from_days(date(2026, 11, 1).days()), date(2026, 11, 1));
        assert_eq!(date(2026, 3, 8).add_days(1), date(2026, 3, 9));
        assert_eq!(date(2026, 3, 8).label(), "2026-03-08");
    }

    #[test]
    fn invalid_and_leap_dates_project_safely() {
        assert!(Date::new(2000, 2, 29).is_ok());
        assert!(Date::new(1900, 2, 29).is_err());
        assert_eq!(date(2024, 2, 28).add_days(1), date(2024, 2, 29));
        assert_eq!(date(2024, 2, 29).add_days(1), date(2024, 3, 1));
        assert_eq!(date(2026, 2, 28).add_days(1), date(2026, 3, 1));
        let week = page_dates(CalendarView::Week, 1_280, date(2024, 2, 26), 0);
        assert!(week.contains(&date(2024, 2, 29)));
        assert_eq!(page_label(&week), "February 26 – March 3, 2024");
        let zone = Zone::fixed("UTC", 0).unwrap();
        let bad = Date {
            year: 2026,
            month: 2,
            day: 29,
        };
        assert!(!bad.is_valid());
        assert_eq!(bad.add_days(1), bad);
        assert_eq!(bad.label(), "");
        assert_eq!(bad.long_label(), "");
        assert_eq!(bad.weekday_label(), "");
        assert_eq!(page_label(&[bad]), "");
        assert!(page_dates(CalendarView::Week, 1_280, bad, 0).is_empty());
        assert_eq!(day_bounds(&zone, bad), (0, 0));
        assert!(day_hour_slots(&zone, bad).is_empty());
        assert_eq!(
            local_to_utc(&zone, bad, 0, GapPolicy::Reject, OverlapPolicy::Reject),
            Err(CalError::BadDate(2026, 2, 29))
        );
        let events = vec![
            ev("open", at(2026, 3, 1, 9), at(2026, 3, 1, 10)),
            CalendarEvent::new("secret", "Secret briefing", at(2026, 3, 1, 9), at(2026, 3, 1, 10))
                .visible(false),
        ];
        assert!(events_on_day(&zone, bad, &events).is_empty());
        let err = layout_day(&zone, bad, &events).unwrap_err();
        assert_eq!(err, CalError::BadDate(2026, 2, 29));
        let text = err.to_string();
        assert!(!text.contains("secret"));
        assert!(!text.contains("Secret"));
        for invalid in [
            Date { year: 2026, month: 13, day: 1 },
            Date { year: 2026, month: 1, day: 0 },
            Date { year: 2026, month: 4, day: 31 },
        ] {
            assert!(!invalid.is_valid());
            assert!(events_on_day(&zone, invalid, &events).is_empty());
            assert!(day_hour_slots(&zone, invalid).is_empty());
        }
    }

    #[test]
    fn zone_offsets_and_validation() {
        let zone = spring_zone();
        assert_eq!(zone.offset_at(at(2026, 3, 8, 6)), -5 * 3_600);
        assert_eq!(zone.offset_at(at(2026, 3, 8, 7)), -4 * 3_600);
        assert_eq!(zone.offset_at(at(2026, 3, 8, 8)), -4 * 3_600);
        assert!(Zone::fixed("", 0).is_err());
        assert!(Zone::fixed("UTC", 19 * 3_600).is_err());
        let unsorted = Zone::new(
            "Bad/Zone",
            0,
            vec![
                OffsetTransition {
                    utc_seconds: 200,
                    offset_after_seconds: 3_600,
                },
                OffsetTransition {
                    utc_seconds: 100,
                    offset_after_seconds: 7_200,
                },
            ],
        );
        assert_eq!(unsorted, Err(CalError::UnsortedTransitions));
    }

    #[test]
    fn spring_forward_gap_slots() {
        let zone = spring_zone();
        let slots = day_hour_slots(&zone, date(2026, 3, 8));
        assert_eq!(slots.len(), 24);
        assert_eq!(slots[2].kind, HourKind::Gap);
        assert_eq!(slots[2].utc_start, at(2026, 3, 8, 7));
        assert_eq!(slots[2].utc_end, at(2026, 3, 8, 7));
        assert_eq!(slots[1].utc_end, at(2026, 3, 8, 7));
        assert_eq!(slots[3].utc_start, at(2026, 3, 8, 7));
        assert_eq!(slots[3].kind, HourKind::Normal);
        let (start, end) = day_bounds(&zone, date(2026, 3, 8));
        assert_eq!(start, at(2026, 3, 8, 5));
        assert_eq!(end - start, 23 * 3_600);
    }

    #[test]
    fn partial_spring_forward_slots_tile_day() {
        let transition = at(2026, 10, 4, 2);
        let zone = Zone::new(
            "Test/Partial",
            0,
            vec![OffsetTransition {
                utc_seconds: transition,
                offset_after_seconds: 1_800,
            }],
        )
        .unwrap();
        let date = date(2026, 10, 4);
        let (start, end) = day_bounds(&zone, date);
        assert_eq!(end - start, DAY_SECONDS - 1_800);
        assert_eq!(utc_to_local(&zone, transition).seconds_of_day, 9_000);
        let slots = day_hour_slots(&zone, date);
        assert_eq!(slots.len(), 24);
        assert_eq!(slots[0].utc_start, start);
        assert_eq!(slots[23].utc_end, end);
        for pair in slots.windows(2) {
            assert_eq!(pair[0].utc_end, pair[1].utc_start);
        }
        assert_eq!(slots[2].kind, HourKind::Gap);
        assert_eq!(slots[2].utc_start, transition);
        assert_eq!(slots[2].utc_end, transition + 1_800);
        assert_eq!(slots[3].utc_start, transition + 1_800);
    }

    #[test]
    fn fall_back_overlap_slots() {
        let zone = fall_zone();
        let slots = day_hour_slots(&zone, date(2026, 11, 1));
        assert_eq!(slots.len(), 25);
        let first = slots.iter().find(|s| s.kind == HourKind::OverlapFirst).unwrap();
        let second = slots.iter().find(|s| s.kind == HourKind::OverlapSecond).unwrap();
        assert_eq!(first.local_hour, 1);
        assert_eq!(second.local_hour, 1);
        assert_eq!(first.utc_start, at(2026, 11, 1, 5));
        assert_eq!(second.utc_start, at(2026, 11, 1, 6));
        let (start, end) = day_bounds(&zone, date(2026, 11, 1));
        assert_eq!(start, at(2026, 11, 1, 4));
        assert_eq!(end - start, 25 * 3_600);
    }

    #[test]
    fn normal_day_slots_are_uniform() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let slots = day_hour_slots(&zone, date(2026, 3, 9));
        assert_eq!(slots.len(), 24);
        assert!(slots.iter().all(|s| s.kind == HourKind::Normal));
        assert!(slots.iter().all(|s| s.utc_end - s.utc_start == 3_600));
    }

    #[test]
    fn local_gap_policies() {
        let zone = spring_zone();
        let day = date(2026, 3, 8);
        assert_eq!(
            local_to_utc(&zone, day, 9_000, GapPolicy::Reject, OverlapPolicy::Reject),
            Err(CalError::Gap(day.days() * DAY_SECONDS + 9_000))
        );
        assert_eq!(
            local_to_utc(
                &zone,
                day,
                9_000,
                GapPolicy::ShiftForward,
                OverlapPolicy::Reject
            ),
            Ok(at(2026, 3, 8, 7) + 1_800)
        );
        assert_eq!(
            local_to_utc(
                &zone,
                day,
                9_000,
                GapPolicy::ShiftBackward,
                OverlapPolicy::Reject
            ),
            Ok(at(2026, 3, 8, 6) + 1_800)
        );
    }

    #[test]
    fn local_overlap_policies_and_fold() {
        let zone = fall_zone();
        let day = date(2026, 11, 1);
        assert_eq!(
            local_to_utc(&zone, day, 5_400, GapPolicy::Reject, OverlapPolicy::Earlier),
            Ok(at(2026, 11, 1, 5) + 1_800)
        );
        assert_eq!(
            local_to_utc(&zone, day, 5_400, GapPolicy::Reject, OverlapPolicy::Later),
            Ok(at(2026, 11, 1, 6) + 1_800)
        );
        assert!(matches!(
            local_to_utc(&zone, day, 5_400, GapPolicy::Reject, OverlapPolicy::Reject),
            Err(CalError::Ambiguous(_))
        ));
        let first = utc_to_local(&zone, at(2026, 11, 1, 5) + 1_800);
        let second = utc_to_local(&zone, at(2026, 11, 1, 6) + 1_800);
        assert!(!first.fold);
        assert!(second.fold);
        assert_eq!(first.seconds_of_day, 5_400);
        assert_eq!(second.seconds_of_day, 5_400);
        assert_eq!(clock_label(&zone, at(2026, 11, 1, 6) + 1_800), "01:30");
    }

    #[test]
    fn spring_event_layout_uses_wall_positions() {
        let zone = spring_zone();
        let event = ev("standup", at(2026, 3, 8, 6), at(2026, 3, 8, 7) + 1_800);
        let placed = layout_day(&zone, date(2026, 3, 8), &[event]).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].top_minutes, 60);
        assert_eq!(placed[0].height_minutes, 150);
        assert_eq!(placed[0].cols, 1);
    }

    #[test]
    fn fall_second_occurrence_layout() {
        let zone = fall_zone();
        let event = ev(
            "night",
            at(2026, 11, 1, 6) + 1_800,
            at(2026, 11, 1, 7) + 1_800,
        );
        let placed = layout_day(&zone, date(2026, 11, 1), &[event]).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].top_minutes, 90);
        assert_eq!(placed[0].height_minutes, 60);
    }

    #[test]
    fn fall_back_repeated_hour_exclusive_end() {
        let zone = fall_zone();
        let day = date(2026, 11, 1);
        let span = ev("span", at(2026, 11, 1, 4), at(2026, 11, 1, 6));
        let placed = layout_day(&zone, day, std::slice::from_ref(&span)).unwrap();
        assert_eq!((placed[0].top_minutes, placed[0].height_minutes), (0, 120));
        assert_eq!(segment_label(&zone, day, &span), "00:00 – 01:00");
        let cross = ev(
            "cross",
            at(2026, 11, 1, 4) + 1_800,
            at(2026, 11, 1, 6) + 1_800,
        );
        let placed = layout_day(&zone, day, std::slice::from_ref(&cross)).unwrap();
        assert_eq!((placed[0].top_minutes, placed[0].height_minutes), (30, 90));
        let after = ev("after", at(2026, 11, 1, 4), at(2026, 11, 1, 7));
        let placed = layout_day(&zone, day, std::slice::from_ref(&after)).unwrap();
        assert_eq!((placed[0].top_minutes, placed[0].height_minutes), (0, 120));
        let whole = ev("whole", at(2026, 11, 1, 4), at(2026, 11, 2, 5));
        let placed = layout_day(&zone, day, std::slice::from_ref(&whole)).unwrap();
        assert_eq!((placed[0].top_minutes, placed[0].height_minutes), (0, 1_440));
        assert_eq!(segment_label(&zone, day, &whole), "00:00 – 24:00");
        assert!(layout_day(&zone, date(2026, 11, 2), std::slice::from_ref(&whole))
            .unwrap()
            .is_empty());
        assert_eq!(segment_label(&zone, date(2026, 11, 2), &whole), "");
    }

    #[test]
    fn denied_events_are_concealed_entirely() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let open = ev("open", at(2026, 3, 9, 9), at(2026, 3, 9, 10));
        let denied = CalendarEvent::new(
            "secret",
            "Secret briefing",
            at(2026, 3, 9, 9),
            at(2026, 3, 9, 10),
        )
        .visible(false)
        .reschedulable(true);
        let malformed_denied = CalendarEvent::new(
            "hidden",
            "x".repeat(201),
            at(2026, 3, 9, 11),
            at(2026, 3, 9, 12),
        )
        .visible(false);
        let events = vec![open, denied, malformed_denied];
        let visible_ids: Vec<&str> = visible_events(&events).iter().map(|e| e.id.as_str()).collect();
        assert_eq!(visible_ids, vec!["open"]);
        let placed = layout_day(&zone, date(2026, 3, 9), &events).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].id, "open");
        assert_eq!(placed[0].cols, 1);
        let on_day = events_on_day(&zone, date(2026, 3, 9), &events);
        assert_eq!(on_day.len(), 1);
        assert_eq!(on_day[0].id, "open");
        let ordered = event_ids_in_order(&zone, &[date(2026, 3, 9)], &events);
        assert_eq!(ordered, vec!["open".to_string()]);
    }

    #[test]
    fn live_revoked_scope_redacts_title_and_zone() {
        let zone = Zone::fixed("America/New_York", -5 * 3_600).unwrap();
        let shown = |events: &[CalendarEvent]| -> Vec<CalendarEvent> {
            events.iter().filter(|event| event.visible).cloned().collect()
        };
        let live = vec![CalendarEvent::new(
            "secret",
            "Secret briefing",
            at(2026, 3, 9, 9),
            at(2026, 3, 9, 10),
        )];
        assert_eq!(permitted_zone_name(&zone, &shown(&live)), zone.name());
        assert_eq!(visible_events(&live)[0].title, "Secret briefing");
        let revoked = vec![CalendarEvent::new(
            "secret",
            "Secret briefing",
            at(2026, 3, 9, 9),
            at(2026, 3, 9, 10),
        )
        .visible(false)];
        assert_eq!(permitted_zone_name(&zone, &shown(&revoked)), "");
        assert!(visible_events(&revoked).is_empty());
        assert!(layout_day(&zone, date(2026, 3, 9), &revoked).unwrap().is_empty());
        assert!(events_on_day(&zone, date(2026, 3, 9), &revoked).is_empty());
        assert!(event_ids_in_order(&zone, &[date(2026, 3, 9)], &revoked).is_empty());
        assert!(!selection_ok(Some("secret"), &revoked));
        let removed: Vec<CalendarEvent> = Vec::new();
        assert_eq!(permitted_zone_name(&zone, &shown(&removed)), "");
        let mixed = vec![
            ev("open", at(2026, 3, 9, 9), at(2026, 3, 9, 10)),
            CalendarEvent::new(
                "secret",
                "Secret briefing",
                at(2026, 3, 9, 11),
                at(2026, 3, 9, 12),
            )
            .visible(false),
        ];
        assert_eq!(permitted_zone_name(&zone, &shown(&mixed)), zone.name());
        let titles: Vec<&str> = visible_events(&mixed)
            .iter()
            .map(|event| event.title.as_str())
            .collect();
        assert_eq!(titles, vec!["open"]);
        assert!(!titles.iter().any(|title| title.contains("Secret")));
    }

    #[test]
    fn reschedule_permission_guard() {
        let mut events = vec![
            ev("free", at(2026, 3, 9, 9), at(2026, 3, 9, 10)),
            CalendarEvent::new("locked", "locked", at(2026, 3, 9, 11), at(2026, 3, 9, 12)),
            ev("hidden", at(2026, 3, 9, 13), at(2026, 3, 9, 14)).visible(false),
        ];
        assert_eq!(
            try_reschedule(&mut events, "free", at(2026, 3, 9, 12), false),
            Err(CalError::Forbidden("free".to_string()))
        );
        assert_eq!(
            try_reschedule(&mut events, "locked", at(2026, 3, 9, 12), true),
            Err(CalError::Forbidden("locked".to_string()))
        );
        assert_eq!(
            try_reschedule(&mut events, "hidden", at(2026, 3, 9, 12), true),
            Err(CalError::Forbidden("hidden".to_string()))
        );
        assert_eq!(
            try_reschedule(&mut events, "missing", at(2026, 3, 9, 12), true),
            Err(CalError::Unknown("missing".to_string()))
        );
        let request = shift_event(&mut events, "free", 900, true).unwrap();
        assert_eq!(request.new_start_utc, at(2026, 3, 9, 9) + 900);
        assert_eq!(request.new_end_utc, at(2026, 3, 9, 10) + 900);
        assert_eq!(events[0].start_utc, at(2026, 3, 9, 9) + 900);
        assert_eq!(events[0].duration_seconds(), 3_600);
        assert!(can_reschedule(&events[0], true));
        assert!(!can_reschedule(&events[1], true));
        assert!(!can_reschedule(&events[2], true));
        assert!(!can_reschedule(&events[0], false));
    }

    #[test]
    fn overlapping_events_share_columns() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let events = vec![
            ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10)),
            ev("b", at(2026, 3, 9, 9) + 1_800, at(2026, 3, 9, 10) + 1_800),
            ev("c", at(2026, 3, 9, 10), at(2026, 3, 9, 11)),
        ];
        let placed = layout_day(&zone, date(2026, 3, 9), &events).unwrap();
        assert_eq!(placed.len(), 3);
        assert_eq!((placed[0].id.as_str(), placed[0].col, placed[0].cols), ("a", 0, 2));
        assert_eq!((placed[1].id.as_str(), placed[1].col, placed[1].cols), ("b", 1, 2));
        assert_eq!((placed[2].id.as_str(), placed[2].col, placed[2].cols), ("c", 0, 2));
    }

    #[test]
    fn multi_day_event_appears_on_each_day() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let event = ev("long", at(2026, 3, 9, 22), at(2026, 3, 10, 2));
        let first = layout_day(&zone, date(2026, 3, 9), std::slice::from_ref(&event)).unwrap();
        let second = layout_day(&zone, date(2026, 3, 10), std::slice::from_ref(&event)).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].top_minutes, 22 * 60);
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].top_minutes, 0);
        assert_eq!(second[0].height_minutes, 120);
    }

    #[test]
    fn spanning_month_event_uses_actual_zone_segment_and_labels() {
        let zone = Zone::fixed("America/New_York", -5 * 3_600).unwrap();
        let event =
            CalendarEvent::new("conf", "Conference", at(2026, 4, 1, 3), at(2026, 4, 1, 7));
        let mar31 = events_on_day(&zone, date(2026, 3, 31), std::slice::from_ref(&event));
        let apr1 = events_on_day(&zone, date(2026, 4, 1), std::slice::from_ref(&event));
        assert_eq!(mar31.len(), 1);
        assert_eq!(apr1.len(), 1);
        assert!(
            events_on_day(&zone, date(2026, 3, 30), std::slice::from_ref(&event)).is_empty()
        );
        assert!(
            events_on_day(&zone, date(2026, 4, 2), std::slice::from_ref(&event)).is_empty()
        );
        let first = layout_day(&zone, date(2026, 3, 31), std::slice::from_ref(&event)).unwrap();
        let second = layout_day(&zone, date(2026, 4, 1), std::slice::from_ref(&event)).unwrap();
        assert_eq!((first[0].top_minutes, first[0].height_minutes), (1_320, 120));
        assert_eq!((second[0].top_minutes, second[0].height_minutes), (0, 120));
        assert_eq!(
            segment_label(&zone, date(2026, 3, 31), &event),
            "22:00 – 24:00"
        );
        assert_eq!(segment_label(&zone, date(2026, 4, 1), &event), "00:00 – 02:00");
        assert_eq!(
            event_accessible_label(&zone, &event),
            "Conference, March 31, 2026 22:00 – April 1, 2026 02:00"
        );
        assert_eq!(
            placed_accessible_label(&zone, date(2026, 3, 31), &event),
            "Conference on March 31, 2026 22:00 – midnight; \
             full event: March 31, 2026 22:00 – April 1, 2026 02:00"
        );
        assert_eq!(
            placed_accessible_label(&zone, date(2026, 4, 1), &event),
            "Conference on April 1, 2026 00:00 – 02:00; \
             full event: March 31, 2026 22:00 – April 1, 2026 02:00"
        );
        let standup =
            CalendarEvent::new("standup", "Standup", at(2026, 4, 1, 14), at(2026, 4, 1, 15));
        assert_eq!(segment_label(&zone, date(2026, 4, 1), &standup), "09:00 – 10:00");
        assert_eq!(
            event_accessible_label(&zone, &standup),
            "Standup, April 1, 2026 09:00 – 10:00"
        );
        assert_eq!(
            placed_accessible_label(&zone, date(2026, 4, 1), &standup),
            event_accessible_label(&zone, &standup)
        );
    }

    #[test]
    fn all_day_end_exclusive_midnight_segment_and_label() {
        let zone = Zone::fixed("America/New_York", -5 * 3_600).unwrap();
        let shutdown =
            CalendarEvent::new("shutdown", "Shutdown", at(2026, 3, 31, 5), at(2026, 4, 1, 5));
        let retreat =
            CalendarEvent::new("retreat", "Retreat", at(2026, 3, 31, 5), at(2026, 4, 2, 5));
        assert_eq!(
            events_on_day(&zone, date(2026, 3, 31), std::slice::from_ref(&shutdown)).len(),
            1
        );
        assert!(
            events_on_day(&zone, date(2026, 4, 1), std::slice::from_ref(&shutdown)).is_empty()
        );
        let placed =
            layout_day(&zone, date(2026, 3, 31), std::slice::from_ref(&shutdown)).unwrap();
        assert_eq!((placed[0].top_minutes, placed[0].height_minutes), (0, 1_440));
        assert_eq!(
            segment_label(&zone, date(2026, 3, 31), &shutdown),
            "00:00 – 24:00"
        );
        assert_eq!(segment_label(&zone, date(2026, 4, 1), &shutdown), "");
        assert_eq!(event_segment(&zone, date(2026, 4, 1), &shutdown), None);
        assert_eq!(
            event_accessible_label(&zone, &shutdown),
            "Shutdown, March 31, 2026 00:00 – midnight at the start of April 1, 2026"
        );
        assert_eq!(
            placed_accessible_label(&zone, date(2026, 3, 31), &shutdown),
            event_accessible_label(&zone, &shutdown)
        );
        assert_eq!(segment_label(&zone, date(2026, 4, 1), &retreat), "00:00 – 24:00");
        assert!(
            events_on_day(&zone, date(2026, 4, 2), std::slice::from_ref(&retreat)).is_empty()
        );
        assert_eq!(
            placed_accessible_label(&zone, date(2026, 4, 1), &retreat),
            "Retreat on April 1, 2026 00:00 – midnight; \
             full event: March 31, 2026 00:00 – midnight at the start of April 2, 2026"
        );
    }

    #[test]
    fn end_exclusive_midnight_across_dst_boundaries() {
        let spring = spring_zone();
        let spring_event = ev(
            "spring",
            day_bounds(&spring, date(2026, 3, 8)).0,
            day_bounds(&spring, date(2026, 3, 9)).0,
        );
        assert_eq!(
            events_on_day(&spring, date(2026, 3, 8), std::slice::from_ref(&spring_event)).len(),
            1
        );
        assert!(
            events_on_day(&spring, date(2026, 3, 9), std::slice::from_ref(&spring_event)).is_empty()
        );
        assert_eq!(
            segment_label(&spring, date(2026, 3, 8), &spring_event),
            "00:00 – 24:00"
        );
        assert_eq!(
            event_accessible_label(&spring, &spring_event),
            "spring, March 8, 2026 00:00 – midnight at the start of March 9, 2026"
        );
        let fall = fall_zone();
        let fall_event = ev(
            "fall",
            day_bounds(&fall, date(2026, 11, 1)).0,
            day_bounds(&fall, date(2026, 11, 2)).0,
        );
        assert_eq!(
            events_on_day(&fall, date(2026, 11, 1), std::slice::from_ref(&fall_event)).len(),
            1
        );
        assert!(
            events_on_day(&fall, date(2026, 11, 2), std::slice::from_ref(&fall_event)).is_empty()
        );
        assert_eq!(
            event_accessible_label(&fall, &fall_event),
            "fall, November 1, 2026 00:00 – midnight at the start of November 2, 2026"
        );
        let gap_start = at(2026, 3, 8, 5);
        let gap_zone = Zone::new(
            "Test/Midnight",
            -5 * 3_600,
            vec![OffsetTransition {
                utc_seconds: gap_start,
                offset_after_seconds: -4 * 3_600,
            }],
        )
        .unwrap();
        let gap_event = ev("gap", day_bounds(&gap_zone, date(2026, 3, 7)).0, gap_start);
        assert_eq!(day_bounds(&gap_zone, date(2026, 3, 8)).0, gap_start);
        assert_eq!(utc_to_local(&gap_zone, gap_start).seconds_of_day, 3_600);
        assert_eq!(
            events_on_day(&gap_zone, date(2026, 3, 7), std::slice::from_ref(&gap_event)).len(),
            1
        );
        assert!(
            events_on_day(&gap_zone, date(2026, 3, 8), std::slice::from_ref(&gap_event)).is_empty()
        );
        let gap_placed =
            layout_day(&gap_zone, date(2026, 3, 7), std::slice::from_ref(&gap_event)).unwrap();
        assert_eq!(
            (gap_placed[0].top_minutes, gap_placed[0].height_minutes),
            (0, 1_440)
        );
        assert_eq!(
            segment_label(&gap_zone, date(2026, 3, 7), &gap_event),
            "00:00 – 24:00"
        );
        assert_eq!(segment_label(&gap_zone, date(2026, 3, 8), &gap_event), "");
        assert_eq!(
            event_accessible_label(&gap_zone, &gap_event),
            "gap, March 7, 2026 00:00 – midnight at the start of March 8, 2026"
        );
        assert_eq!(
            placed_accessible_label(&gap_zone, date(2026, 3, 7), &gap_event),
            event_accessible_label(&gap_zone, &gap_event)
        );
    }

    #[test]
    fn skipped_date_never_buckets_crossing_event() {
        let transition = at(2011, 12, 30, 10);
        let zone = Zone::new(
            "Test/Skip",
            -10 * 3_600,
            vec![OffsetTransition {
                utc_seconds: transition,
                offset_after_seconds: 14 * 3_600,
            }],
        )
        .unwrap();
        assert_eq!(
            day_bounds(&zone, date(2011, 12, 30)),
            (transition, transition)
        );
        let crossing = ev("cross", transition - 3_600, transition + 3_600);
        assert_eq!(
            events_on_day(&zone, date(2011, 12, 29), std::slice::from_ref(&crossing)).len(),
            1
        );
        assert!(
            events_on_day(&zone, date(2011, 12, 30), std::slice::from_ref(&crossing)).is_empty()
        );
        assert_eq!(
            events_on_day(&zone, date(2011, 12, 31), std::slice::from_ref(&crossing)).len(),
            1
        );
        assert_eq!(event_segment(&zone, date(2011, 12, 30), &crossing), None);
        assert!(
            layout_day(&zone, date(2011, 12, 30), std::slice::from_ref(&crossing))
                .unwrap()
                .is_empty()
        );
        let first =
            layout_day(&zone, date(2011, 12, 29), std::slice::from_ref(&crossing)).unwrap();
        assert_eq!((first[0].top_minutes, first[0].height_minutes), (1_380, 60));
        let second =
            layout_day(&zone, date(2011, 12, 31), std::slice::from_ref(&crossing)).unwrap();
        assert_eq!((second[0].top_minutes, second[0].height_minutes), (0, 60));
        let ending = ev("end", transition - 3_600, transition);
        assert!(
            events_on_day(&zone, date(2011, 12, 31), std::slice::from_ref(&ending)).is_empty()
        );
        assert!(
            layout_day(&zone, date(2011, 12, 30), std::slice::from_ref(&ending))
                .unwrap()
                .is_empty()
        );
        let starting = ev("start", transition, transition + 3_600);
        assert!(
            events_on_day(&zone, date(2011, 12, 29), std::slice::from_ref(&starting)).is_empty()
        );
        assert_eq!(
            events_on_day(&zone, date(2011, 12, 31), std::slice::from_ref(&starting)).len(),
            1
        );
    }

    #[test]
    fn spring_boundary_segment_uses_local_midnight() {
        let zone = spring_zone();
        let event = ev("night", at(2026, 3, 8, 3), at(2026, 3, 8, 7) + 1_800);
        let first = layout_day(&zone, date(2026, 3, 7), std::slice::from_ref(&event)).unwrap();
        let second = layout_day(&zone, date(2026, 3, 8), std::slice::from_ref(&event)).unwrap();
        assert_eq!((first[0].top_minutes, first[0].height_minutes), (1_320, 120));
        assert_eq!((second[0].top_minutes, second[0].height_minutes), (0, 210));
        assert_eq!(segment_label(&zone, date(2026, 3, 7), &event), "22:00 – 24:00");
        assert_eq!(segment_label(&zone, date(2026, 3, 8), &event), "00:00 – 03:30");
        assert_eq!(
            event_accessible_label(&zone, &event),
            "night, March 7, 2026 22:00 – March 8, 2026 03:30"
        );
    }

    #[test]
    fn responsive_paging_and_labels() {
        assert_eq!(days_per_page(CalendarView::Week, 1_280), 7);
        assert_eq!(days_per_page(CalendarView::Week, 900), 7);
        assert_eq!(days_per_page(CalendarView::Week, 899), 1);
        assert_eq!(days_per_page(CalendarView::Day, 1_280), 1);
        let anchor = date(2026, 3, 8);
        let week = page_dates(CalendarView::Week, 1_280, anchor, 0);
        assert_eq!(week.len(), 7);
        assert_eq!(week[0], anchor);
        assert_eq!(page_label(&week), "March 8 – 14, 2026");
        let next = page_dates(CalendarView::Week, 1_280, anchor, 1);
        assert_eq!(next[0], date(2026, 3, 15));
        let narrow = page_dates(CalendarView::Week, 800, anchor, 3);
        assert_eq!(narrow, vec![date(2026, 3, 11)]);
        assert_eq!(page_label(&narrow), "March 11, 2026");
        let crossing = page_dates(CalendarView::Week, 1_280, date(2026, 3, 30), 0);
        assert_eq!(page_label(&crossing), "March 30 – April 5, 2026");
    }

    #[test]
    fn keyboard_actions_map() {
        assert_eq!(
            key_action(&Key::Named(NamedKey::ArrowLeft)),
            Some(CalendarKey::PreviousDay)
        );
        assert_eq!(
            key_action(&Key::Named(NamedKey::ArrowRight)),
            Some(CalendarKey::NextDay)
        );
        assert_eq!(
            key_action(&Key::Named(NamedKey::ArrowUp)),
            Some(CalendarKey::PreviousEvent)
        );
        assert_eq!(
            key_action(&Key::Named(NamedKey::ArrowDown)),
            Some(CalendarKey::NextEvent)
        );
        assert_eq!(
            key_action(&Key::Named(NamedKey::Home)),
            Some(CalendarKey::FirstEvent)
        );
        assert_eq!(
            key_action(&Key::Named(NamedKey::End)),
            Some(CalendarKey::LastEvent)
        );
        assert_eq!(
            key_action(&Key::Character("+".to_string())),
            Some(CalendarKey::NudgeLater)
        );
        assert_eq!(
            key_action(&Key::Character("-".to_string())),
            Some(CalendarKey::NudgeEarlier)
        );
        assert_eq!(key_action(&Key::Named(NamedKey::Escape)), None);
    }

    #[test]
    fn event_validation_errors() {
        let dup = vec![
            ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10)),
            ev("a", at(2026, 3, 9, 11), at(2026, 3, 9, 12)),
        ];
        assert_eq!(validate_events(&dup), Err(CalError::Duplicate("a".to_string())));
        let bad_range = vec![ev("a", at(2026, 3, 9, 10), at(2026, 3, 9, 10))];
        assert_eq!(
            validate_events(&bad_range),
            Err(CalError::BadRange("a".to_string()))
        );
        let empty_id = vec![CalendarEvent::new("", "x", 0, 60)];
        assert_eq!(validate_events(&empty_id), Err(CalError::EmptyId));
    }

    #[test]
    fn refresh_adopts_pushed_events_and_keeps_optimistic_nudge() {
        let base = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        assert_eq!(refreshed(&base, &base), None);
        let pushed = vec![
            ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10)),
            ev("b", at(2026, 3, 9, 11), at(2026, 3, 9, 12)),
        ];
        let adopted = refreshed(&base, &pushed).unwrap();
        assert_eq!(adopted.len(), 2);
        assert_eq!(adopted[1].id, "b");
        let nudged = vec![ev("a", at(2026, 3, 9, 9) + 900, at(2026, 3, 9, 10) + 900)];
        let echoed = refreshed(&base, &nudged).unwrap();
        assert_eq!(echoed[0].start_utc, at(2026, 3, 9, 9) + 900);
        assert_eq!(echoed[0].end_utc, at(2026, 3, 9, 10) + 900);
    }

    #[test]
    fn refresh_prunes_selection_and_revokes_stale_reschedule() {
        let visible = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        assert!(selection_ok(Some("a"), &visible));
        assert!(!selection_ok(None, &visible));
        assert!(!selection_ok(Some("gone"), &visible));
        let revoked = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10)).visible(false)];
        assert!(!selection_ok(Some("a"), &revoked));
        let locked = vec![CalendarEvent::new(
            "a",
            "a",
            at(2026, 3, 9, 9),
            at(2026, 3, 9, 10),
        )];
        let mut adopted = refreshed(&visible, &locked).unwrap();
        assert_eq!(
            shift_event(&mut adopted, "a", 900, true),
            Err(CalError::Forbidden("a".to_string()))
        );
    }

    #[test]
    fn unconfirmed_nudge_never_mutates_events() {
        let events = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let request = nudge_request(&events, "a", 900, true).unwrap();
        assert_eq!(request.new_start_utc, at(2026, 3, 9, 9) + 900);
        assert_eq!(request.new_end_utc, at(2026, 3, 9, 10) + 900);
        assert_eq!(events[0].start_utc, at(2026, 3, 9, 9));
        assert_eq!(events[0].end_utc, at(2026, 3, 9, 10));
        assert_eq!(refreshed(&events, &events), None);
        assert_eq!(
            nudge_request(&events, "a", 900, false),
            Err(CalError::Forbidden("a".to_string()))
        );
        assert_eq!(
            nudge_request(&events, "missing", 900, true),
            Err(CalError::Unknown("missing".to_string()))
        );
        assert_eq!(events[0].start_utc, at(2026, 3, 9, 9));
    }

    #[test]
    fn repeated_unconfirmed_nudge_emits_once_until_host_confirms() {
        let events = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let mut gate = NudgeGate::default();
        let first = gate.request(&events, "a", 900, true).unwrap();
        assert_eq!(first.new_start_utc, at(2026, 3, 9, 9) + 900);
        assert_eq!(first.new_end_utc, at(2026, 3, 9, 10) + 900);
        assert_eq!(gate.pending(), Some(&first));
        assert_eq!(gate.request(&events, "a", 900, true), None);
        assert_eq!(gate.request(&events, "a", -900, true), None);
        gate.sync(&events, true);
        assert_eq!(gate.request(&events, "a", 900, true), None);
        assert_eq!(events[0].start_utc, at(2026, 3, 9, 9));
        assert_eq!(events[0].end_utc, at(2026, 3, 9, 10));
        let confirmed = vec![ev(
            "a",
            at(2026, 3, 9, 9) + 900,
            at(2026, 3, 9, 10) + 900,
        )];
        gate.sync(&confirmed, true);
        assert_eq!(gate.pending(), None);
        let second = gate.request(&confirmed, "a", 900, true).unwrap();
        assert_eq!(second.new_start_utc, at(2026, 3, 9, 9) + 1_800);
        assert_eq!(gate.request(&confirmed, "a", 900, true), None);
        let diverged = vec![ev("a", at(2026, 3, 9, 12), at(2026, 3, 9, 13))];
        let after_diverge = gate.request(&diverged, "a", 900, true).unwrap();
        assert_eq!(after_diverge.new_start_utc, at(2026, 3, 9, 12) + 900);
        assert_eq!(after_diverge.new_end_utc, at(2026, 3, 9, 13) + 900);
    }

    #[test]
    fn revocation_during_pending_nudge_closes_gesture() {
        let events = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let locked = vec![CalendarEvent::new(
            "a",
            "a",
            at(2026, 3, 9, 9),
            at(2026, 3, 9, 10),
        )];
        let hidden = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10)).visible(false)];
        let mut gate = NudgeGate::default();
        assert!(gate.request(&events, "a", 900, true).is_some());
        gate.sync(&locked, true);
        assert_eq!(gate.pending(), None);
        assert_eq!(gate.request(&locked, "a", 900, true), None);
        assert!(gate.request(&events, "a", 900, true).is_some());
        gate.sync(&events, false);
        assert_eq!(gate.pending(), None);
        assert_eq!(gate.request(&events, "a", 900, false), None);
        assert!(gate.request(&events, "a", 900, true).is_some());
        gate.sync(&hidden, true);
        assert_eq!(gate.pending(), None);
        assert_eq!(gate.request(&hidden, "a", 900, true), None);
        assert!(gate.request(&events, "a", 900, true).is_some());
        gate.sync(&[], true);
        assert_eq!(gate.pending(), None);
        assert!(gate.request(&events, "a", 900, true).is_some());
        assert_eq!(gate.request(&locked, "a", 900, true), None);
        assert_eq!(gate.pending(), None);
    }

    #[test]
    fn grant_expiry_render_releases_pending_nudge_for_renewed_grant() {
        let zone = spring_zone();
        let start = at(2026, 3, 8, 5);
        assert_eq!(day_bounds(&zone, date(2026, 3, 8)).0, start);
        let events = vec![ev("a", start, start + 3_600)];
        let mut gate = NudgeGate::default();
        let first = gate.request(&events, "a", 900, true).unwrap();
        assert_eq!(first.new_start_utc, start + 900);
        assert_eq!(gate.request(&events, "a", 900, true), None);
        sync_pending_render(&mut gate, &events, false);
        assert_eq!(gate.pending(), None);
        sync_pending_render(&mut gate, &events, true);
        assert_eq!(gate.pending(), None);
        let renewed = gate.request(&events, "a", 900, true).unwrap();
        assert_eq!(renewed, first);
        assert_eq!(gate.request(&events, "a", 900, true), None);
    }

    #[test]
    fn range_switch_resets_window_and_prunes_stale_selection() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let anchor = date(2026, 3, 8);
        let scope = (
            anchor,
            CalendarView::Week,
            days_per_page(CalendarView::Week, 1_280),
            zone.clone(),
        );
        assert!(!range_changed(&scope, anchor, CalendarView::Week, 1_280, &zone));
        assert!(!range_changed(&scope, anchor, CalendarView::Week, 900, &zone));
        assert!(range_changed(
            &scope,
            date(2026, 4, 1),
            CalendarView::Week,
            1_280,
            &zone
        ));
        assert!(range_changed(&scope, anchor, CalendarView::Day, 1_280, &zone));
        assert!(range_changed(&scope, anchor, CalendarView::Week, 899, &zone));
        let narrow = (
            anchor,
            CalendarView::Week,
            days_per_page(CalendarView::Week, 800),
            zone.clone(),
        );
        assert!(!range_changed(&narrow, anchor, CalendarView::Week, 800, &zone));
        assert!(range_changed(&narrow, anchor, CalendarView::Week, 900, &zone));
        let day = (
            anchor,
            CalendarView::Day,
            days_per_page(CalendarView::Day, 800),
            zone.clone(),
        );
        assert!(!range_changed(&day, anchor, CalendarView::Day, 1_280, &zone));
        let stale = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let new_window = page_dates(CalendarView::Week, 1_280, date(2026, 4, 1), 0);
        assert!(selection_ok(Some("a"), &stale));
        assert!(!selected_in_window(Some("a"), &zone, &new_window, &stale));
        let fresh = vec![ev("a", at(2026, 4, 1, 9), at(2026, 4, 1, 10))];
        assert!(selected_in_window(Some("a"), &zone, &new_window, &fresh));
        let denied = vec![ev("a", at(2026, 4, 1, 9), at(2026, 4, 1, 10)).visible(false)];
        assert!(!selected_in_window(Some("a"), &zone, &new_window, &denied));
        assert!(!selected_in_window(None, &zone, &new_window, &fresh));
        assert!(!selected_in_window(Some("a"), &zone, &[], &fresh));
    }

    #[test]
    fn fold_midnight_exclusive_end_and_zone_range_reset() {
        let zone = Zone::new(
            "Test/MidnightFold",
            -4 * 3_600,
            vec![OffsetTransition {
                utc_seconds: at(2026, 11, 1, 5),
                offset_after_seconds: -5 * 3_600,
            }],
        )
        .unwrap();
        let first_midnight = at(2026, 11, 1, 4);
        let second_midnight = at(2026, 11, 1, 5);
        assert_eq!(day_bounds(&zone, date(2026, 11, 1)).0, first_midnight);
        assert_eq!(day_bounds(&zone, date(2026, 10, 31)).1, first_midnight);
        let ending_first = ev("a", at(2026, 11, 1, 3), first_midnight);
        assert!(
            events_on_day(&zone, date(2026, 11, 1), std::slice::from_ref(&ending_first))
                .is_empty()
        );
        assert_eq!(
            event_accessible_label(&zone, &ending_first),
            "a, October 31, 2026 23:00 – midnight at the start of November 1, 2026"
        );
        let ending_second = ev("b", at(2026, 11, 1, 3), second_midnight);
        assert_eq!(
            events_on_day(&zone, date(2026, 11, 1), std::slice::from_ref(&ending_second)).len(),
            1
        );
        assert_eq!(
            event_accessible_label(&zone, &ending_second),
            "b, October 31, 2026 23:00 – November 1, 2026 00:00"
        );
        let starting_second = ev("c", second_midnight, at(2026, 11, 1, 6));
        assert!(!selected_in_window(
            Some("c"),
            &zone,
            &[date(2026, 10, 31)],
            std::slice::from_ref(&starting_second)
        ));
        assert!(selected_in_window(
            Some("c"),
            &zone,
            &[date(2026, 11, 1)],
            std::slice::from_ref(&starting_second)
        ));
        let utc = Zone::fixed("UTC", 0).unwrap();
        let scope = (date(2026, 11, 1), CalendarView::Day, 1, utc.clone());
        assert!(!range_changed(
            &scope,
            date(2026, 11, 1),
            CalendarView::Day,
            800,
            &utc
        ));
        assert!(range_changed(
            &scope,
            date(2026, 11, 1),
            CalendarView::Day,
            800,
            &zone
        ));
    }

    #[test]
    fn pending_nudge_drops_when_adopted_event_identity_changes() {
        let events = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let mut gate = NudgeGate::default();
        let first = gate.request(&events, "a", 900, true).unwrap();
        let mut replaced = events.clone();
        replaced[0].title = "Other workspace event".to_owned();
        gate.sync(&replaced, true);
        assert_eq!(gate.pending(), None);
        let renewed = gate.request(&replaced, "a", 900, true).unwrap();
        assert_eq!(renewed, first);
    }

    #[test]
    fn month_window_buckets_by_civil_day_ahead_of_utc() {
        let zone = Zone::fixed("Pacific/Kiritimati", 14 * 3_600).unwrap();
        let event = ev("first", at(2026, 3, 31, 11), at(2026, 3, 31, 12));
        let event_ref = std::slice::from_ref(&event);
        assert_eq!(events_on_day(&zone, date(2026, 4, 1), event_ref).len(), 1);
        assert!(events_on_day(&zone, date(2026, 3, 31), event_ref).is_empty());
        let window = page_dates(CalendarView::Week, 1_280, date(2026, 3, 30), 0);
        assert!(selected_in_window(Some("first"), &zone, &window, event_ref));
        assert_eq!(
            segment_label(&zone, date(2026, 4, 1), &event),
            "01:00 – 02:00"
        );
    }

    #[test]
    fn timezone_change_preserves_page_origin_and_selected_event() {
        let utc = Zone::fixed("UTC", 0).unwrap();
        let plus14 = Zone::fixed("Pacific/Kiritimati", 14 * 3_600).unwrap();
        let anchor = date(2026, 3, 30);
        let scope = (
            anchor,
            CalendarView::Week,
            days_per_page(CalendarView::Week, 1_280),
            utc.clone(),
        );
        assert!(range_changed(
            &scope,
            anchor,
            CalendarView::Week,
            1_280,
            &plus14
        ));
        assert!(!window_origin_changed(
            &scope,
            anchor,
            CalendarView::Week,
            1_280
        ));
        assert!(window_origin_changed(
            &scope,
            date(2026, 3, 31),
            CalendarView::Week,
            1_280
        ));
        assert!(window_origin_changed(
            &scope,
            anchor,
            CalendarView::Day,
            1_280
        ));
        assert!(window_origin_changed(
            &scope,
            anchor,
            CalendarView::Week,
            899
        ));
        assert!(!window_origin_changed(
            &scope,
            anchor,
            CalendarView::Week,
            900
        ));
        let event = ev("first", at(2026, 3, 31, 20), at(2026, 3, 31, 21));
        let events = std::slice::from_ref(&event);
        let week = page_dates(CalendarView::Week, 1_280, anchor, 0);
        assert!(selected_in_window(Some("first"), &utc, &week, events));
        assert!(selected_in_window(Some("first"), &plus14, &week, events));
        let day = [date(2026, 3, 31)];
        assert!(selected_in_window(Some("first"), &utc, &day, events));
        assert!(!selected_in_window(Some("first"), &plus14, &day, events));
        assert!(selection_ok(Some("first"), events));
    }

    #[test]
    fn origin_change_releases_pending_nudge_for_new_range() {
        let events = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        let mut gate = NudgeGate::default();
        let first = gate.request(&events, "a", 900, true).unwrap();
        gate.sync(&events, true);
        assert!(gate.pending().is_some());
        assert_eq!(gate.request(&events, "a", 900, true), None);
        gate.clear();
        assert_eq!(gate.pending(), None);
        assert_eq!(gate.request(&events, "a", 900, true), Some(first));
    }

    #[test]
    fn anchor_change_prunes_selection_outside_new_window() {
        let zone = Zone::fixed("UTC", 0).unwrap();
        let old_window = page_dates(CalendarView::Week, 1_280, date(2026, 3, 8), 0);
        let new_window = page_dates(CalendarView::Week, 1_280, date(2026, 4, 1), 0);
        let stale = vec![ev("a", at(2026, 3, 9, 9), at(2026, 3, 9, 10))];
        assert!(selected_in_window(Some("a"), &zone, &old_window, &stale));
        assert!(!selected_in_window(Some("a"), &zone, &new_window, &stale));
        let spanning = vec![ev("a", at(2026, 3, 9, 9), at(2026, 4, 3, 10))];
        assert!(selected_in_window(Some("a"), &zone, &new_window, &spanning));
    }
}
