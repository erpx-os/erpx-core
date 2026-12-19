use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, DailyPlanView, PlanItem, PlanSaveItem, PlanVariant, PlanWork,
};
use crate::screens::{
    Row, browse_cleared, fail_block, latch_after, list_cleared, menu_stamp,
};

const CSS: &str = include_str!("apps.css");

pub const PLAN_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this plan change may already have been saved. Try again resends exactly these items under the same reference, so it cannot save a duplicate. Saving is locked until this resolves; changing the plan date or workspace scope discards the held reference.";

pub fn plan_ref_key(item_type: &str, id: &str, variant: PlanVariant) -> String {
    serde_json::to_string(&(item_type, id, variant.as_str())).unwrap_or_default()
}

pub fn valid_plan_date(value: &str) -> bool {
    shift_plan_date(value, 0).is_some()
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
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

pub fn shift_plan_date(date: &str, days: i64) -> Option<String> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = date[..4].parse().ok()?;
    let month: i64 = date[5..7].parse().ok()?;
    let day: i64 = date[8..10].parse().ok()?;
    if !(1..=12).contains(&month) || day < 1 {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    };
    if day > last_day {
        return None;
    }
    let (next_year, next_month, next_day) =
        civil_from_days(days_from_civil(year, month, day) + days);
    if !(0..=9999).contains(&next_year) {
        return None;
    }
    Some(format!("{next_year:04}-{next_month:02}-{next_day:02}"))
}

pub fn plan_draft_error(items: &[PlanSaveItem]) -> Option<String> {
    if items.len() > 40 {
        return Some("Keep the daily plan under 40 items.".to_owned());
    }
    let mut seen = BTreeSet::new();
    for item in items {
        if item.item_type.is_empty()
            || item.item_type.chars().count() > 80
            || item.id.is_empty()
            || item.id.chars().count() > 200
            || item.source_updated_at < 0
        {
            return Some("A planned item is incomplete. Reload the plan and try again.".to_owned());
        }
        if !seen.insert(plan_ref_key(item.item_type.as_str(), item.id.as_str(), item.variant)) {
            return Some("Add each work item only once per day.".to_owned());
        }
        if item.start_minute.is_some_and(|value| !(0..=1439).contains(&value))
            || item
                .planned_minutes
                .is_some_and(|value| !(1..=1440).contains(&value))
        {
            return Some("Planned times are out of range.".to_owned());
        }
        if item.start_minute.is_some() && item.planned_minutes.is_none() {
            return Some("Set a duration for a timed work block.".to_owned());
        }
        if matches!((item.start_minute, item.planned_minutes), (Some(s), Some(p)) if s + p > 1440)
        {
            return Some("Finish the time block within the selected day.".to_owned());
        }
    }
    None
}

pub fn plan_add_choice(
    items: &[PlanSaveItem],
    choices: &[PlanWork],
    key: &str,
) -> Option<Vec<PlanSaveItem>> {
    if items.len() >= 40 {
        return None;
    }
    let work = choices.iter().find(|choice| {
        plan_ref_key(choice.item_type.as_str(), choice.id.as_str(), choice.variant) == key
    })?;
    if items
        .iter()
        .any(|item| plan_ref_key(item.item_type.as_str(), item.id.as_str(), item.variant) == key)
    {
        return None;
    }
    let mut next = items.to_vec();
    next.push(PlanSaveItem {
        item_type: work.item_type.clone(),
        id: work.id.clone(),
        variant: work.variant,
        start_minute: None,
        planned_minutes: None,
        source_updated_at: work.updated_at,
    });
    Some(next)
}

pub fn plan_remove_item(items: &[PlanSaveItem], index: usize) -> Vec<PlanSaveItem> {
    let mut next = items.to_vec();
    if index < next.len() {
        next.remove(index);
    }
    next
}

pub fn plan_move_item(items: &[PlanSaveItem], index: usize, up: bool) -> Vec<PlanSaveItem> {
    let mut next = items.to_vec();
    if index >= next.len() {
        return next;
    }
    let target = if up {
        index.checked_sub(1)
    } else {
        Some(index + 1)
    };
    if let Some(target) = target {
        if target < next.len() {
            next.swap(index, target);
        }
    }
    next
}

pub fn plan_with_start(
    items: &[PlanSaveItem],
    index: usize,
    start_minute: Option<i64>,
) -> Vec<PlanSaveItem> {
    let mut next = items.to_vec();
    if index >= next.len() {
        return next;
    }
    next[index].start_minute = start_minute;
    if start_minute.is_some() && next[index].planned_minutes.is_none() {
        next[index].planned_minutes = Some(60);
    }
    next
}

pub fn plan_with_planned(
    items: &[PlanSaveItem],
    index: usize,
    planned_minutes: Option<i64>,
) -> Vec<PlanSaveItem> {
    let mut next = items.to_vec();
    if index >= next.len() {
        return next;
    }
    next[index].planned_minutes = planned_minutes;
    if planned_minutes.is_none() {
        next[index].start_minute = None;
    }
    next
}

pub fn plan_choice_hits(
    choices: &[PlanWork],
    items: &[PlanSaveItem],
    query: &str,
) -> Vec<PlanWork> {
    let taken: BTreeSet<String> = items
        .iter()
        .map(|item| plan_ref_key(item.item_type.as_str(), item.id.as_str(), item.variant))
        .collect();
    let needle = query.trim().to_lowercase();
    choices
        .iter()
        .filter(|choice| {
            !taken.contains(&plan_ref_key(
                choice.item_type.as_str(),
                choice.id.as_str(),
                choice.variant,
            ))
        })
        .filter(|choice| {
            needle.is_empty()
                || format!("{} {}", choice.title, choice.detail)
                    .to_lowercase()
                    .contains(&needle)
        })
        .take(80)
        .cloned()
        .collect()
}

pub fn plan_total_minutes(items: &[PlanSaveItem]) -> i64 {
    items
        .iter()
        .filter_map(|item| item.planned_minutes)
        .filter(|value| *value >= 0)
        .sum()
}

pub fn plan_minute_text(minute: Option<i64>) -> String {
    match minute {
        Some(value) if (0..=1439).contains(&value) => {
            format!("{:02}:{:02}", value / 60, value % 60)
        }
        _ => String::new(),
    }
}

pub fn parse_plan_minute(raw: &str) -> Result<Option<i64>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let invalid = || "Choose a start time such as 09:00.".to_owned();
    let (hours, minutes) = raw.split_once(':').ok_or_else(invalid)?;
    if hours.len() != 2 || minutes.len() != 2 {
        return Err(invalid());
    }
    let hour: i64 = hours.parse().map_err(|_| invalid())?;
    let minute: i64 = minutes.parse().map_err(|_| invalid())?;
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) {
        return Err(invalid());
    }
    if !hours.bytes().all(|byte| byte.is_ascii_digit())
        || !minutes.bytes().all(|byte| byte.is_ascii_digit())
    {
        return Err(invalid());
    }
    Ok(Some(hour * 60 + minute))
}

pub fn parse_plan_planned(raw: &str) -> Result<Option<i64>, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(None);
    }
    let invalid = || "Enter a duration from 1 to 1440 minutes.".to_owned();
    if !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(invalid());
    }
    let value: i64 = raw.parse().map_err(|_| invalid())?;
    if !(1..=1440).contains(&value) {
        return Err(invalid());
    }
    Ok(Some(value))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanSaveIntent {
    pub date: String,
    pub expected_version: i64,
    pub items: Vec<PlanSaveItem>,
}

pub fn same_plan_intent(
    held: &PlanSaveIntent,
    date: &str,
    expected_version: i64,
    items: &[PlanSaveItem],
) -> bool {
    held.date == date && held.expected_version == expected_version && held.items == items
}

pub fn plan_locked(
    held: Option<&PlanSaveIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn plan_save_items(view: &DailyPlanView) -> Vec<PlanSaveItem> {
    view.items
        .iter()
        .map(|item| PlanSaveItem {
            item_type: item.item_type.clone(),
            id: item.id.clone(),
            variant: item.variant,
            start_minute: item.start_minute,
            planned_minutes: item.planned_minutes,
            source_updated_at: item.source_updated_at,
        })
        .collect()
}

pub fn plan_works_of(view: &DailyPlanView) -> BTreeMap<String, PlanWork> {
    let mut works = BTreeMap::new();
    for item in &view.items {
        works.insert(
            plan_ref_key(
                item.work.item_type.as_str(),
                item.work.id.as_str(),
                item.work.variant,
            ),
            item.work.clone(),
        );
    }
    for choice in &view.choices {
        works
            .entry(plan_ref_key(
                choice.item_type.as_str(),
                choice.id.as_str(),
                choice.variant,
            ))
            .or_insert_with(|| choice.clone());
    }
    works
}

pub fn plan_item_row(item: &PlanItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.work.title.clone(),
        sub: if item.work.detail.is_empty() {
            item.item_type.clone()
        } else {
            item.work.detail.clone()
        },
        meta: item.work.status.clone(),
    }
}

pub fn plan_choice_row(work: &PlanWork) -> Row {
    Row {
        id: work.id.clone(),
        title: work.title.clone(),
        sub: if work.detail.is_empty() {
            work.item_type.clone()
        } else {
            work.detail.clone()
        },
        meta: work.status.clone(),
    }
}

static PLAN_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn plan_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_plan_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_plan_revision(key: &str) -> u64 {
    let store = PLAN_REVISIONS.read();
    plan_revision_of(&store, key)
}

fn bump_shared_plan_revision(key: &str) {
    let mut store = PLAN_REVISIONS.write();
    bump_plan_revision(&mut store, key);
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps \u{00b7} {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

type PlanKey = (String, String);

#[allow(non_snake_case)]
pub fn DailyPlan(port: Arc<dyn AppsPort>, holding_slug: String, initial_date: String) -> Element {
    let mut date_draft = use_signal(|| initial_date.clone());
    let mut date_applied = use_signal(|| initial_date.clone());
    let mut shown = use_signal(|| None::<(PlanKey, DailyPlanView)>);
    let mut items = use_signal(Vec::<PlanSaveItem>::new);
    let mut works = use_signal(BTreeMap::<String, PlanWork>::new);
    let mut seeded = use_signal(|| None::<(String, i64)>);
    let mut seeded_items = use_signal(Vec::<PlanSaveItem>::new);
    let mut search = use_signal(String::new);
    let mut intent = use_signal(|| None::<PlanSaveIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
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
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let key: PlanKey = (key_stamp.read().clone(), date_applied.read().clone());
        if !valid_plan_date(&key.1) {
            return (
                key,
                Err(AppsError::Invalid("choose a valid plan date".into())),
            );
        }
        (key.clone(), p.get_daily_plan(&key.1).await)
    });
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.save_daily_plan(&want.date, want.expected_version, &want.items, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    let stamp_key = stamp_now.clone();
    let mut seen_rev = use_signal(move || shared_plan_revision(&stamp_now));
    use_effect(move || {
        let current = shared_plan_revision(&stamp_key);
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = load;
        next.restart();
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        shown.set(None);
        items.set(Vec::new());
        works.set(BTreeMap::new());
        seeded.set(None);
        seeded_items.set(Vec::new());
        search.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = load;
        next.restart();
        let mut again = save;
        again.restart();
    });
    use_effect(move || {
        let got = load.read().clone();
        let current: PlanKey = (key_stamp.read().clone(), date_applied.read().clone());
        match got {
            Some((key, Ok(view))) if key == current => {
                let seeded_value = seeded.read().clone();
                let fresh = seeded_value.as_ref().is_none_or(|seed| *seed != (view.date.clone(), view.version));
                let date_changed = seeded
                    .read()
                    .as_ref()
                    .is_none_or(|seed| seed.0 != view.date);
                shown.set(Some((key, view.clone())));
                let user_clean = *items.read() == *seeded_items.read();
                if fresh || user_clean {
                    let target = (view.date.clone(), view.version);
                    if seeded_value.as_ref() != Some(&target) {
                        seeded.set(Some(target));
                    }
                    let seeded_now = plan_save_items(&view);
                    if *seeded_items.read() != seeded_now {
                        seeded_items.set(seeded_now.clone());
                    }
                    if *items.read() != seeded_now {
                        items.set(seeded_now);
                    }
                    works.set(plan_works_of(&view));
                    intent.set(None);
                    held_key.set(String::new());
                    latched.set(false);
                    validation.set(String::new());
                    if date_changed {
                        saved_line.set(String::new());
                        search.set(String::new());
                    }
                }
            }
            Some((_, Err(error))) if list_cleared(Some(&error)) => {
                if shown.read().is_some() {
                    shown.set(None);
                }
                if !items.read().is_empty() {
                    items.set(Vec::new());
                }
                if !works.read().is_empty() {
                    works.set(BTreeMap::new());
                }
                if seeded.read().is_some() {
                    seeded.set(None);
                }
                if !seeded_items.read().is_empty() {
                    seeded_items.set(Vec::new());
                }
                if intent.read().is_some() {
                    intent.set(None);
                }
                if !held_key.read().is_empty() {
                    held_key.set(String::new());
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let Some(_want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                saved_line.set("Plan saved. Work status and deadlines are unchanged.".to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                bump_shared_plan_revision(&key_stamp.read().clone());
                let mut next = load;
                next.restart();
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
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let current_key: PlanKey = (key_stamp.read().clone(), date_applied.read().clone());
    let got_load = load.read().clone();
    let load_error = match &got_load {
        Some((key, Err(error))) if *key == current_key => Some(error.clone()),
        _ => None,
    };
    let load_denied = list_cleared(load_error.as_ref());
    let fresh_view = match &got_load {
        Some((key, Ok(view))) if *key == current_key => Some(view.clone()),
        _ => None,
    };
    let shown_view = shown
        .read()
        .clone()
        .and_then(|(key, view)| if key == current_key { Some(view) } else { None });
    let view_now = if load_denied {
        None
    } else {
        fresh_view.or(shown_view)
    };
    let loading = view_now.is_none() && load_error.is_none();
    let items_now = items.read().clone();
    let works_now = works.read().clone();
    let seeded_now = seeded.read().clone();
    let dirty = view_now.as_ref().is_some_and(|view| {
        seeded_now.as_ref() == Some(&(view.date.clone(), view.version))
            && plan_save_items(view) != items_now
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let save_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = plan_locked(
        intent_now.as_ref(),
        &held_key.read(),
        save_error.as_ref(),
        *latched.read(),
    );
    let editing_open = !submitting && !locked && view_now.is_some();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let search_now = search.read().clone();
    let draft_now = date_draft.read().clone();
    let total_now = plan_total_minutes(&items_now);
    let choices_now = view_now
        .as_ref()
        .map(|view| plan_choice_hits(&view.choices, &items_now, &search_now))
        .unwrap_or_default();
    let all_choices_now: Vec<PlanWork> = view_now
        .as_ref()
        .map(|view| view.choices.clone())
        .unwrap_or_default();
    let hidden_now = view_now.as_ref().map(|view| view.hidden_count).unwrap_or(0);
    let sources_now = view_now
        .as_ref()
        .is_some_and(|view| view.sources_unavailable);
    let version_now = view_now.as_ref().map(|view| view.version).unwrap_or(0);
    let retry_load = Callback::new(move |_: ()| {
        let mut next = load;
        next.restart();
    });
    let retry_save = {
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
            }
        })
    };
    let apply_date = {
        let wanted = date_draft.read().clone();
        Callback::new(move |_: ()| {
            if submitting || locked {
                return;
            }
            if !valid_plan_date(&wanted) {
                validation.set("Choose a plan date such as 2026-09-26.".to_owned());
                return;
            }
            validation.set(String::new());
            saved_line.set(String::new());
            intent.set(None);
            held_key.set(String::new());
            latched.set(false);
            date_applied.set(wanted.clone());
            let mut next = load;
            next.restart();
        })
    };
    let shift_day = {
        let busy_now = submitting || locked;
        Callback::new(move |days: i64| {
            if busy_now {
                return;
            }
            let base = date_applied.read().clone();
            match shift_plan_date(&base, days) {
                Some(next_date) => {
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(None);
                    held_key.set(String::new());
                    latched.set(false);
                    date_draft.set(next_date.clone());
                    date_applied.set(next_date);
                    let mut next = load;
                    next.restart();
                }
                None => validation.set("Choose a plan date such as 2026-09-26.".to_owned()),
            }
        })
    };
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let view_date = view_now.as_ref().map(|view| view.date.clone());
        let view_version = view_now.as_ref().map(|view| view.version);
        let ready_now = dirty && view_date.is_some() && view_version.is_some();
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
            if !ready_now {
                return;
            }
            let current = items.read().clone();
            if let Some(message) = plan_draft_error(&current) {
                validation.set(message);
                return;
            }
            let (Some(date), Some(version)) = (view_date.clone(), view_version) else {
                return;
            };
            let same = matches!(intent.read().as_ref(), Some(want) if same_plan_intent(want, &date, version, &current));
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
            intent.set(Some(PlanSaveIntent {
                date,
                expected_version: version,
                items: current,
            }));
            let mut next = save;
            next.restart();
        })
    };
    let is_conflict = matches!(&save_error, Some(AppsError::Conflict(_)));
    let is_forbidden = matches!(&save_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let has_items = !items_now.is_empty();
    let date_id = "app-plan-date".to_owned();
    let search_id = "app-plan-search".to_owned();
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Plan my day", &holding_slug)}
            section { class: "app-card", aria_label: "Plan my day",
                div { class: "app-form-field",
                    label { r#for: "{date_id}", "Plan date" }
                    div { class: "app-scope-row",
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting || locked,
                            onclick: move |_| shift_day.call(-1_i64),
                            "Previous day"
                        }
                        input {
                            id: "{date_id}",
                            class: "app-input",
                            r#type: "text",
                            placeholder: "2026-09-26",
                            value: "{draft_now}",
                            disabled: submitting || locked,
                            oninput: move |evt| {
                                if submitting || locked {
                                    return;
                                }
                                date_draft.set(evt.value());
                            },
                        }
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting || locked,
                            onclick: move |_| shift_day.call(1_i64),
                            "Next day"
                        }
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: submitting || locked,
                            onclick: move |_| apply_date.call(()),
                            "Load date"
                        }
                    }
                }
                if loading && view_now.is_none() {
                    p { class: "app-muted", "Loading\u{2026}" }
                }
                if let Some(error) = &load_error {
                    {fail_block(error, retry_load.clone())}
                    if matches!(
                        error,
                        AppsError::Forbidden(_) | AppsError::BroadcastScope(_)
                    ) {
                        p { class: "app-muted", "Your current role cannot open this plan." }
                    }
                }
                if let Some(view) = &view_now {
                    p { class: "app-muted",
                        "Plan version {version_now} \u{00b7} {view.date} \u{00b7} {total_now} planned minutes"
                    }
                    if hidden_now > 0 {
                        p { class: "app-muted",
                            "{hidden_now} planned item(s) are no longer available and are hidden."
                        }
                    }
                    if sources_now {
                        p { class: "app-muted",
                            "Some work sources are unavailable, so the choices below may be incomplete."
                        }
                    }
                }
                if !validation_now.is_empty() {
                    p { class: "app-error", role: "alert", "{validation_now}" }
                }
                if !saved_now.is_empty() {
                    p { class: "app-muted", role: "status", "{saved_now}" }
                }
                if has_items && view_now.is_some() && !load_denied {
                    div { class: "app-rows",
                        for (index, item) in items_now.iter().enumerate() {
                            {
                                let key = plan_ref_key(item.item_type.as_str(), item.id.as_str(), item.variant);
                                let found = works_now.get(&key);
                                let title = found.map(|work| work.title.clone()).unwrap_or_else(|| item.id.clone());
                                let detail = found.map(|work| work.detail.clone()).unwrap_or_default();
                                let meta = found.map(|work| work.status.clone()).unwrap_or_default();
                                let start_text = plan_minute_text(item.start_minute);
                                let planned_text = item.planned_minutes.map(|value| value.to_string()).unwrap_or_default();
                                let start_id = format!("app-plan-start-{index}");
                                let planned_id = format!("app-plan-planned-{index}");
                                rsx! {
                                    div { class: "app-row", key: "{key}",
                                        span {
                                            span { class: "app-row-title", "{title}" }
                                            span { class: "app-row-sub", "{detail}" }
                                        }
                                        span { class: "app-row-amount", "{meta}" }
                                        div { class: "app-form-field",
                                            label { r#for: "{start_id}", "Start" }
                                            input {
                                                id: "{start_id}",
                                                class: "app-input",
                                                r#type: "text",
                                                placeholder: "09:00",
                                                value: "{start_text}",
                                                disabled: !editing_open,
                                                oninput: move |evt| {
                                                    if submitting || locked {
                                                        return;
                                                    }
                                                    match parse_plan_minute(&evt.value()) {
                                                        Ok(parsed) => {
                                                            validation.set(String::new());
                                                            let next = plan_with_start(&items.read(), index, parsed);
                                                            items.set(next);
                                                            held_key.set(String::new());
                                                            saved_line.set(String::new());
                                                        }
                                                        Err(message) => validation.set(message),
                                                    }
                                                },
                                            }
                                        }
                                        div { class: "app-form-field",
                                            label { r#for: "{planned_id}", "Minutes" }
                                            input {
                                                id: "{planned_id}",
                                                class: "app-input",
                                                r#type: "text",
                                                placeholder: "60",
                                                value: "{planned_text}",
                                                disabled: !editing_open,
                                                oninput: move |evt| {
                                                    if submitting || locked {
                                                        return;
                                                    }
                                                    match parse_plan_planned(&evt.value()) {
                                                        Ok(parsed) => {
                                                            validation.set(String::new());
                                                            let next = plan_with_planned(&items.read(), index, parsed);
                                                            items.set(next);
                                                            held_key.set(String::new());
                                                            saved_line.set(String::new());
                                                        }
                                                        Err(message) => validation.set(message),
                                                    }
                                                },
                                            }
                                        }
                                        button {
                                            class: "app-btn app-btn-ghost",
                                            disabled: !editing_open || index == 0,
                                            onclick: move |_| {
                                                if submitting || locked {
                                                    return;
                                                }
                                                let current = items.read().clone();
                                                items.set(plan_move_item(&current, index, true));
                                                held_key.set(String::new());
                                                saved_line.set(String::new());
                                            },
                                            "Move up"
                                        }
                                        button {
                                            class: "app-btn app-btn-ghost",
                                            disabled: !editing_open || index + 1 >= items_now.len(),
                                            onclick: move |_| {
                                                if submitting || locked {
                                                    return;
                                                }
                                                let current = items.read().clone();
                                                items.set(plan_move_item(&current, index, false));
                                                held_key.set(String::new());
                                                saved_line.set(String::new());
                                            },
                                            "Move down"
                                        }
                                        button {
                                            class: "app-btn app-btn-ghost",
                                            disabled: !editing_open,
                                            onclick: move |_| {
                                                if submitting || locked {
                                                    return;
                                                }
                                                let current = items.read().clone();
                                                items.set(plan_remove_item(&current, index));
                                                held_key.set(String::new());
                                                saved_line.set(String::new());
                                            },
                                            "Remove"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if view_now.is_some() && !load_denied {
                    div { class: "app-form-field",
                        label { r#for: "{search_id}", "Add available work" }
                        input {
                            id: "{search_id}",
                            class: "app-input",
                            r#type: "text",
                            placeholder: "Search your available work",
                            value: "{search_now}",
                            disabled: !editing_open,
                            oninput: move |evt| {
                                if submitting || locked {
                                    return;
                                }
                                search.set(evt.value());
                            },
                        }
                    }
                    if !choices_now.is_empty() {
                        div { class: "app-rows",
                            for choice in choices_now.iter() {
                                {
                                    let key = plan_ref_key(choice.item_type.as_str(), choice.id.as_str(), choice.variant);
                                    let add_key = key.clone();
                                    let all_choices = all_choices_now.clone();
                                    let row = plan_choice_row(choice);
                                    rsx! {
                                        div { class: "app-row", key: "{key}",
                                            span {
                                                span { class: "app-row-title", "{row.title}" }
                                                span { class: "app-row-sub", "{row.sub}" }
                                            }
                                            span { class: "app-row-amount", "{row.meta}" }
                                            button {
                                                class: "app-btn app-btn-ghost",
                                                disabled: !editing_open || items_now.len() >= 40,
                                                onclick: move |_| {
                                                    if submitting || locked {
                                                        return;
                                                    }
                                                    let current = items.read().clone();
                                                    if let Some(next) = plan_add_choice(&current, &all_choices, &add_key) {
                                                        items.set(next);
                                                        held_key.set(String::new());
                                                        saved_line.set(String::new());
                                                    }
                                                },
                                                "Add"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if let Some(error) = &save_error {
                    if locked {
                        p { class: "app-muted", role: "alert", "{PLAN_UNCERTAIN_LINE}" }
                    }
                    {fail_block(error, retry_save.clone())}
                    if is_conflict {
                        p { class: "app-muted", "The plan changed since it was loaded. Reload the plan, then save again." }
                    }
                    if is_forbidden {
                        p { class: "app-muted", "A planned item is no longer available with your current role. Reload the plan before saving again." }
                    }
                }
                if load_denied {
                    p { class: "app-muted", "Sign in again, then try again. A denied attempt loaded no plan items." }
                }
                button {
                    class: "app-btn",
                    disabled: submitting || !dirty,
                    onclick: move |_| do_save.call(()),
                    if submitting { "Saving\u{2026}" }
                    if !submitting { "Save plan" }
                }
            }
        }
    }
}

#[cfg(test)]
mod plan_screen_tests {
    use super::*;

    fn work(id: &str, title: &str) -> PlanWork {
        PlanWork {
            item_type: "staff_task".to_owned(),
            id: id.to_owned(),
            variant: PlanVariant::Record,
            title: title.to_owned(),
            detail: "Check supplies".to_owned(),
            href: "/staff-tasks/task-1".to_owned(),
            status: "ready".to_owned(),
            queue: "todo".to_owned(),
            due_at: None,
            updated_at: 100,
            next_action: None,
        }
    }

    fn save(id: &str) -> PlanSaveItem {
        PlanSaveItem {
            item_type: "staff_task".to_owned(),
            id: id.to_owned(),
            variant: PlanVariant::Record,
            start_minute: None,
            planned_minutes: None,
            source_updated_at: 100,
        }
    }

    #[test]
    fn plan_dates_are_strict_and_shift_across_months() {
        assert!(valid_plan_date("2026-09-26"));
        assert!(valid_plan_date("2024-02-29"));
        assert!(!valid_plan_date("2026-02-29"));
        assert!(!valid_plan_date("2026-9-26"));
        assert!(!valid_plan_date("2026-09-26T00:00:00Z"));
        assert_eq!(shift_plan_date("2026-09-26", -1).as_deref(), Some("2026-09-25"));
        assert_eq!(shift_plan_date("2026-10-01", -1).as_deref(), Some("2026-09-30"));
        assert_eq!(shift_plan_date("2024-02-28", 1).as_deref(), Some("2024-02-29"));
        assert_eq!(shift_plan_date("2026-12-31", 1).as_deref(), Some("2027-01-01"));
        assert_eq!(shift_plan_date("2026-01-01", -1).as_deref(), Some("2025-12-31"));
        assert_eq!(shift_plan_date("bogus", 1), None);
    }

    #[test]
    fn plan_draft_error_mirrors_the_server_rules() {
        assert_eq!(plan_draft_error(&[]), None);
        assert_eq!(plan_draft_error(&[save("task-1")]), None);
        let dup = vec![save("task-1"), save("task-1")];
        assert_eq!(
            plan_draft_error(&dup).as_deref(),
            Some("Add each work item only once per day.")
        );
        let mut untimed = save("task-1");
        untimed.start_minute = Some(540);
        assert_eq!(
            plan_draft_error(&[untimed]).as_deref(),
            Some("Set a duration for a timed work block.")
        );
        let mut overflow = save("task-1");
        overflow.start_minute = Some(1430);
        overflow.planned_minutes = Some(30);
        assert_eq!(
            plan_draft_error(&[overflow]).as_deref(),
            Some("Finish the time block within the selected day.")
        );
        let many: Vec<PlanSaveItem> = (0..41).map(|i| save(&format!("task-{i}"))).collect();
        assert!(plan_draft_error(&many).is_some());
    }

    #[test]
    fn plan_add_move_remove_and_timing_follow_the_client_rules() {
        let choices = vec![work("task-1", "Prepare room"), work("task-2", "Call vendor")];
        let key1 = plan_ref_key("staff_task", "task-1", PlanVariant::Record);
        let added = plan_add_choice(&[], &choices, &key1).expect("added");
        assert_eq!(added.len(), 1);
        assert_eq!(added[0].source_updated_at, 100);
        assert_eq!(plan_add_choice(&added, &choices, &key1), None);
        let key2 = plan_ref_key("staff_task", "task-2", PlanVariant::Record);
        let both = plan_add_choice(&added, &choices, &key2).expect("both");
        assert_eq!(both.len(), 2);
        let moved = plan_move_item(&both, 1, true);
        assert_eq!(moved[0].id, "task-2");
        assert_eq!(plan_move_item(&moved, 0, true)[0].id, "task-2");
        assert_eq!(plan_move_item(&moved, 1, false)[1].id, "task-1");
        assert_eq!(plan_remove_item(&moved, 0).len(), 1);
        assert_eq!(plan_remove_item(&moved, 9).len(), 2);
        let timed = plan_with_start(&both, 0, Some(540));
        assert_eq!(timed[0].planned_minutes, Some(60));
        let cleared = plan_with_planned(&timed, 0, None);
        assert_eq!(cleared[0].start_minute, None);
        assert_eq!(cleared[0].planned_minutes, None);
        assert_eq!(plan_total_minutes(&timed), 60);
    }

    #[test]
    fn plan_choice_hits_exclude_taken_and_match_search() {
        let choices = vec![
            work("task-1", "Prepare room"),
            work("task-2", "Call vendor"),
            work("task-3", "Prepare agenda"),
        ];
        let items = vec![save("task-1")];
        let hits = plan_choice_hits(&choices, &items, "prepare");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, "task-3");
        assert_eq!(plan_choice_hits(&choices, &[], "").len(), 3);
        assert_eq!(plan_choice_hits(&choices, &[], "zzz").len(), 0);
    }

    #[test]
    fn plan_minute_and_planned_parsing_is_strict() {
        assert_eq!(plan_minute_text(Some(540)), "09:00");
        assert_eq!(plan_minute_text(Some(0)), "00:00");
        assert_eq!(plan_minute_text(None), "");
        assert_eq!(parse_plan_minute("09:30"), Ok(Some(570)));
        assert_eq!(parse_plan_minute(" 23:59 "), Ok(Some(1439)));
        assert!(parse_plan_minute("24:00").is_err());
        assert!(parse_plan_minute("9:00").is_err());
        assert!(parse_plan_minute("09:60").is_err());
        assert_eq!(parse_plan_minute(""), Ok(None));
        assert_eq!(parse_plan_planned("60"), Ok(Some(60)));
        assert_eq!(parse_plan_planned(""), Ok(None));
        assert!(parse_plan_planned("0").is_err());
        assert!(parse_plan_planned("1441").is_err());
        assert!(parse_plan_planned("-5").is_err());
        assert!(parse_plan_planned("1.5").is_err());
    }

    #[test]
    fn plan_intent_and_lock_universe() {
        let intent = PlanSaveIntent {
            date: "2026-09-26".to_owned(),
            expected_version: 1,
            items: vec![save("task-1")],
        };
        assert!(same_plan_intent(
            &intent,
            "2026-09-26",
            1,
            &[save("task-1")]
        ));
        assert!(!same_plan_intent(
            &intent,
            "2026-09-26",
            2,
            &[save("task-1")]
        ));
        assert!(!same_plan_intent(&intent, "2026-09-27", 1, &[save("task-1")]));
        assert!(!same_plan_intent(&intent, "2026-09-26", 1, &[]));
        assert!(!plan_locked(Some(&intent), "", None, true));
        assert!(!plan_locked(None, "key-00000001", None, true));
        assert!(plan_locked(
            Some(&intent),
            "key-00000001",
            Some(&AppsError::Unavailable("offline".into())),
            false
        ));
        assert!(plan_locked(Some(&intent), "key-00000001", None, true));
        assert!(!plan_locked(
            Some(&intent),
            "key-00000001",
            Some(&AppsError::Conflict("changed".into())),
            false
        ));
        assert!(!plan_locked(
            Some(&intent),
            "key-00000001",
            Some(&AppsError::Forbidden("denied".into())),
            false
        ));
    }

    #[test]
    fn plan_rows_and_ref_keys_are_stable() {
        assert_eq!(
            plan_ref_key("staff_task", "task-1", PlanVariant::Record),
            r#"["staff_task","task-1","record"]"#
        );
        let item = PlanItem {
            item_type: "staff_task".to_owned(),
            id: "task-1".to_owned(),
            variant: PlanVariant::Record,
            start_minute: Some(540),
            planned_minutes: Some(60),
            source_updated_at: 100,
            work: work("task-1", "Prepare room"),
        };
        let row = plan_item_row(&item);
        assert_eq!(row.title, "Prepare room");
        assert_eq!(row.sub, "Check supplies");
        let choice_row = plan_choice_row(&work("task-2", "Call vendor"));
        assert_eq!(choice_row.title, "Call vendor");
    }
}
