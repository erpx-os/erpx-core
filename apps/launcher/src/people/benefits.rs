use super::{Entry, Link, Screen, id_ok, pct_decode, roster_scope_ok};
use crate::select::record_section_query_ok;

pub(super) fn benefit_section_ok(section: &str) -> bool {
    section == "overview"
}

pub(super) fn benefit_section(section: &str) -> Option<&'static str> {
    benefit_section_ok(section).then_some("overview")
}

pub(super) fn benefit_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

pub(super) fn benefit_plan_section_ok(section: &str) -> bool {
    section == "overview"
}

pub(super) fn benefit_plan_section(section: &str) -> Option<&'static str> {
    benefit_plan_section_ok(section).then_some("overview")
}

pub(super) fn benefit_plan_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded && decoded != "." && decoded != ".." && id_ok(&decoded))
        .then_some(decoded)
}

pub(super) fn benefit_segment_id(text: &str) -> Option<String> {
    let decoded = pct_decode(text)?;
    (decoded.trim() == decoded
        && decoded != "."
        && decoded != ".."
        && !matches!(decoded.as_str(), "enrollments" | "mine" | "plans" | "records")
        && id_ok(&decoded))
    .then_some(decoded)
}

pub(super) fn root_benefits_entry(raw: &str) -> Entry {
    let query = raw
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
        .map(|(_, query)| query);
    let Some(query) = query else {
        return Entry::Nav;
    };
    let mut found: Option<Option<String>> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key_raw, value_raw) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = pct_decode(key_raw) else {
            return Entry::Unavailable;
        };
        if key != "product" {
            continue;
        }
        if found.is_some() {
            return Entry::Unavailable;
        }
        found = Some(pct_decode(value_raw));
    }
    match found {
        Some(Some(value)) if value == "benefits" => {
            if benefit_query_ok(raw) {
                Entry::List(Screen::Benefits)
            } else {
                Entry::Unavailable
            }
        }
        Some(Some(_)) => Entry::Nav,
        Some(None) => Entry::Unavailable,
        None => Entry::Nav,
    }
}

pub(super) fn entry_for_holding_benefits(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let org = parts
        .iter()
        .rposition(|part| *part == "people-organization");
    let Some(org) = org.filter(|org| *org >= 3) else {
        return Entry::Nav;
    };
    if parts.get(org + 1) != Some(&"benefits") {
        return Entry::Nav;
    }
    if pct_decode(parts[2]).as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    if !roster_scope_ok(&parts[3..org]) {
        return Entry::Unavailable;
    }
    if !benefit_query_ok(raw) {
        return Entry::Unavailable;
    }
    match &parts[org + 2..] {
        [] => Entry::List(Screen::Benefits),
        ["enrollments"] => Entry::List(Screen::Enrollments),
        ["plans"] => Entry::List(Screen::Benefits),
        ["mine"] => Entry::List(Screen::MyBenefits),
        ["records", "benefit_plan", id] => match benefit_plan_segment_id(id) {
            Some(id) => Entry::Link(Link::BenefitPlan(id, "overview")),
            None => Entry::Unavailable,
        },
        ["records", "benefit_plan", id, section] => {
            match (benefit_plan_segment_id(id), benefit_plan_section(section)) {
                (Some(id), Some(section)) => Entry::Link(Link::BenefitPlan(id, section)),
                _ => Entry::Unavailable,
            }
        }
        ["records", ..] | ["enrollments", ..] | ["plans", ..] | ["mine", ..] => {
            Entry::Unavailable
        }
        [id] => match benefit_segment_id(id) {
            Some(id) => Entry::Link(Link::Benefit(id, "overview")),
            None => Entry::Unavailable,
        },
        [id, section] => {
            match (benefit_segment_id(id), benefit_section(section)) {
                (Some(id), Some(section)) => Entry::Link(Link::Benefit(id, section)),
                _ => Entry::Unavailable,
            }
        }
        _ => Entry::Unavailable,
    }
}
