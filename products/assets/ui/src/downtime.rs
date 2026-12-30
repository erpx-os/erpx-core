use crate::port::{DowntimeEvidence, WorkDetailView};

use crate::shared::{Row, join_bits, scheduled_text, work_datetime_ms};

pub fn downtime_window(view: &WorkDetailView) -> Option<String> {
    let started = view.work.downtime_started_at?;
    let start = scheduled_text(Some(started));
    Some(match view.work.downtime_ended_at {
        Some(ended) => format!("{start} to {}", scheduled_text(Some(ended))),
        None => format!("{start} · ongoing"),
    })
}

pub fn downtime_input_error(from: &str, to: &str, text: &str) -> Option<&'static str> {
    let Some(from_ms) = work_datetime_ms(from) else {
        return Some("Enter a valid start date and time in UTC.");
    };
    let Some(to_ms) = work_datetime_ms(to) else {
        return Some("Enter a valid end date and time in UTC.");
    };
    if from_ms >= to_ms {
        return Some("Choose an end after the start.");
    }
    if text.chars().count() > 200 {
        return Some("Search text must be 200 characters or fewer.");
    }
    None
}

pub fn downtime_duration(started_at: i64, ended_at: i64) -> String {
    let secs = ended_at.saturating_sub(started_at).div_euclid(1000).max(0);
    let days = secs / 86_400;
    let hours = (secs % 86_400) / 3600;
    let minutes = (secs % 3600) / 60;
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {minutes}m")
    } else if minutes > 0 {
        format!("{minutes}m")
    } else {
        format!("{secs}s")
    }
}

pub fn downtime_row(evidence: &DowntimeEvidence) -> Row {
    Row {
        id: evidence.id.clone(),
        title: evidence.title.clone(),
        sub: join_bits(&[&evidence.asset_code, &evidence.asset_name, &evidence.status]),
        amount: downtime_duration(evidence.started_at, evidence.ended_at),
    }
}

pub fn downtime_work_id(evidence: &DowntimeEvidence) -> String {
    evidence.id.trim().to_owned()
}

pub fn openable_downtime<'a>(items: &'a [DowntimeEvidence]) -> Vec<&'a DowntimeEvidence> {
    items
        .iter()
        .filter(|evidence| !downtime_work_id(evidence).is_empty())
        .collect()
}

pub fn downtime_next_cursor(items: &[DowntimeEvidence]) -> Option<(i64, String)> {
    items.last().map(|last| (last.ended_at, last.id.clone()))
}

pub const DOWNTIME_WINDOW_MS: i64 = 90 * 86_400_000;

pub fn downtime_default_from(now_ms: i64) -> i64 {
    (now_ms - DOWNTIME_WINDOW_MS).max(0)
}
