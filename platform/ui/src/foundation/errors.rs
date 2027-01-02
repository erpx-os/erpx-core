use super::SIGN_IN_TEXT;
use super::company_selector::{context_live, valid_company_selector};

pub(super) fn is_expiry_message(message: &str) -> bool {
    message.contains("SESSION_EXPIRED") || message.contains("http 401")
}

pub(super) fn is_origin_error(message: &str) -> bool {
    message.contains("ORIGIN_FORBIDDEN") || message.contains("http 403")
}

pub(super) fn is_conflict_message(message: &str) -> bool {
    message.contains("WORKSPACE_PREFERENCE_CHANGED")
}

pub(super) fn http_typed_code(message: &str) -> Option<(u16, &str)> {
    let rest = message.strip_prefix("http ")?;
    let (status, rest) = rest.split_once(' ')?;
    if status.is_empty() || !status.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let status: u16 = status.parse().ok()?;
    let code = rest.split(':').next()?;
    if code.is_empty()
        || !code
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return None;
    }
    if rest.len() > code.len() && !rest[code.len()..].starts_with(": ") {
        return None;
    }
    Some((status, code))
}

pub(super) fn is_company_required_message(message: &str) -> bool {
    matches!(
        http_typed_code(message),
        Some((409, "COMPANY_REQUIRED") | (409, "COMPANY_CONTEXT_REQUIRED"))
    )
}

pub(super) fn company_switch_needed(
    recovery: bool,
    expired: bool,
    origin_error: bool,
    company_less: bool,
    conflict: Option<&str>,
) -> bool {
    !recovery
        && !expired
        && !origin_error
        && company_less
        && conflict.is_some_and(is_company_required_message)
}

pub(super) fn visible_load_retry(
    company_switch: bool,
    load_error: Option<&str>,
    conflict: Option<&str>,
) -> Option<String> {
    if company_switch {
        return None;
    }
    preserved_error(load_error).filter(|message| Some(message.as_str()) != conflict)
}

pub(super) fn is_context_conflict_message(message: &str) -> bool {
    message.contains("WORK_CONTEXT_CHANGED") || is_company_required_message(message)
}

pub(super) fn picked_conflict(
    error: Option<&str>,
    load_error: Option<&str>,
    work_error: Option<&str>,
    choice: Option<&str>,
    less: bool,
) -> Option<String> {
    let sources = [error, load_error, work_error, choice];
    let typed = less.then(|| {
        sources
            .iter()
            .copied()
            .flatten()
            .find(|message| is_company_required_message(message))
    });
    typed
        .flatten()
        .or_else(|| {
            sources
                .iter()
                .copied()
                .flatten()
                .find(|message| is_context_conflict_message(message))
        })
        .map(str::to_owned)
}

pub(super) fn company_less(work: Option<&erpx_client::WorkContext>) -> bool {
    work.is_none_or(|work| !valid_company_selector(work.company_id().unwrap_or_default()))
}

pub(super) fn is_denial_message(message: &str) -> bool {
    is_context_conflict_message(message) || is_expiry_message(message) || is_origin_error(message)
}

pub(super) fn auth_failure_message(message: &str) -> Option<String> {
    is_expiry_message(message).then(|| SIGN_IN_TEXT.to_owned())
}

pub(super) fn preserved_error(message: Option<&str>) -> Option<String> {
    message
        .filter(|message| !is_expiry_message(message))
        .map(str::to_owned)
}

pub(super) fn visible_sections(work: Option<&erpx_client::WorkContext>) -> Vec<erpx_client::Section> {
    let Some(work) = work.filter(|work| context_live(work)) else {
        return Vec::new();
    };
    work.sections()
        .iter()
        .filter(|section| {
            section
                .permission()
                .is_none_or(|permission| work.permissions().contains(&permission.to_owned()))
        })
        .cloned()
        .collect()
}

pub(super) fn ordered_sections(
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Vec<erpx_client::Section> {
    let mut sections = visible_sections(work);
    let Some(choice) = preference.and_then(|saved| saved.section_id()) else {
        return sections;
    };
    if let Some(index) = sections.iter().position(|section| section.id() == choice) {
        let chosen = sections.remove(index);
        sections.insert(0, chosen);
    }
    sections
}

pub(super) fn load_preference<P: erpx_client::InboxPort>(inbox: &mut erpx_client::Inbox<P>) {
    if inbox.work_context().is_some_and(|work| context_live(work)) {
        let _ = inbox.fetch_preference();
    }
}
