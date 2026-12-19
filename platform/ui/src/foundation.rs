use std::sync::Arc;

use dioxus::prelude::*;

use crate::aurora::{Aurora, EmptyState, RetryState};

const CSS: &str = include_str!("foundation.css");
const REVIEW_ID: &str = "fx-review";
const DRAWER_CLOSE_ID: &str = "fx-drawer-close";
const DRAWER_CANCEL_ID: &str = "fx-drawer-cancel";
const DRAWER_DONE_ID: &str = "fx-drawer-complete";
const DRAWER_RETRY_ID: &str = "fx-drawer-retry";
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const STALE_CHOICE_TEXT: &str = "Your start page changed elsewhere. Showing the latest saved choice — review it, then save again.";
const SAVED_CHOICE_TEXT: &str = "Start page saved.";
const TASKS_ID: &str = "fx-tasks";
const TASK_GONE_TEXT: &str = "That task isn't in your inbox. It may belong to another role or workspace, or it may no longer exist. Showing your tasks instead.";
const LINK_PAGE_LIMIT: usize = 20;
const LINK_DEEP_TEXT: &str = "That task is deeper in your inbox than we loaded while following your link. Use Load more, then open it, or view all tasks.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Filter {
    All,
    Open,
    Done,
}

#[derive(Clone)]
struct Row {
    id: u64,
    wire: String,
    title: String,
    context: String,
    done: bool,
    pending: bool,
    href: Option<String>,
    source_id: Option<String>,
}

fn safe_link(href: &str) -> Option<&str> {
    let href = href.trim();
    if href.is_empty()
        || href.starts_with("//")
        || href.contains('\\')
        || href.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    if href.starts_with('/') || href.starts_with('?') || href.starts_with('#') {
        return Some(href);
    }
    let lower = href.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
        return (!host.is_empty()).then_some(href);
    }
    let first = href.split(['/', '?', '#']).next().unwrap_or(href);
    (!first.contains(':')).then_some(href)
}

fn snapshot(items: &[erpx_client::Item]) -> Vec<Row> {
    snapshot_with_pending(items, &[])
}

fn row_of(item: &erpx_client::Item, pending: &[u64], wire: String) -> Row {
    Row {
        id: item.id,
        wire,
        title: item.title.clone(),
        context: item.context.clone(),
        done: item.done,
        pending: pending.contains(&item.id),
        href: item.href.as_deref().and_then(safe_link).map(str::to_owned),
        source_id: item.source_id.clone(),
    }
}

fn snapshot_with_pending(items: &[erpx_client::Item], pending: &[u64]) -> Vec<Row> {
    items
        .iter()
        .map(|item| row_of(item, pending, item.id.to_string()))
        .collect()
}

fn wire_rows<P: erpx_client::InboxPort>(
    inbox: &erpx_client::Inbox<P>,
    pending: &[u64],
) -> Vec<Row> {
    inbox
        .items()
        .iter()
        .map(|item| {
            row_of(
                item,
                pending,
                inbox
                    .wire_id(item.id)
                    .map(str::to_owned)
                    .unwrap_or_else(|| item.id.to_string()),
            )
        })
        .collect()
}

fn is_expiry_message(message: &str) -> bool {
    message.contains("SESSION_EXPIRED") || message.contains("http 401")
}

fn is_origin_error(message: &str) -> bool {
    message.contains("ORIGIN_FORBIDDEN") || message.contains("http 403")
}

fn is_conflict_message(message: &str) -> bool {
    message.contains("WORKSPACE_PREFERENCE_CHANGED")
}

fn is_context_conflict_message(message: &str) -> bool {
    message.contains("WORK_CONTEXT_CHANGED")
        || message.contains("COMPANY_REQUIRED")
        || message.contains("COMPANY_CONTEXT_REQUIRED")
}

fn is_denial_message(message: &str) -> bool {
    is_context_conflict_message(message) || is_expiry_message(message) || is_origin_error(message)
}

fn auth_failure_message(message: &str) -> Option<String> {
    is_expiry_message(message).then(|| SIGN_IN_TEXT.to_owned())
}

fn preserved_error(message: Option<&str>) -> Option<String> {
    message
        .filter(|message| !is_expiry_message(message))
        .map(str::to_owned)
}

fn visible_sections(work: Option<&erpx_client::WorkContext>) -> Vec<erpx_client::Section> {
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

fn ordered_sections(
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

fn load_preference<P: erpx_client::InboxPort>(inbox: &mut erpx_client::Inbox<P>) {
    if inbox.work_context().is_some_and(|work| context_live(work)) {
        let _ = inbox.fetch_preference();
    }
}

#[cfg(target_arch = "wasm32")]
const SELECTOR_KEY: &str = "erpx:standalone-company";

fn valid_company_selector(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && !value.starts_with(' ')
        && !value.ends_with(' ')
        && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
}

fn live_at(work: &erpx_client::WorkContext, now_ms: i64) -> bool {
    now_ms > 0
        && work.valid()
        && matches!(work.expires_at(), Some(expires) if expires > now_ms)
}

fn context_live(work: &erpx_client::WorkContext) -> bool {
    live_at(work, now_millis())
}

fn confirmed_selector(
    work: Option<&erpx_client::WorkContext>,
    expired: bool,
    now_ms: i64,
) -> Option<String> {
    if expired || now_ms <= 0 {
        return None;
    }
    let work = work.filter(|work| live_at(work, now_ms))?;
    work.company_id()
        .filter(|company| valid_company_selector(company))
        .map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Confirmed {
    company: String,
    expires_at: i64,
}

#[derive(Clone)]
pub struct CompanySelector {
    confirmed: Signal<Option<Confirmed>>,
}

impl CompanySelector {
    pub fn get(&self) -> Option<String> {
        self.confirmed
            .read()
            .as_ref()
            .and_then(|confirmed| confirmed_live(confirmed, now_millis()))
    }

    fn set(&self, next: Option<Confirmed>) {
        let mut confirmed = self.confirmed;
        let current = { confirmed.read().clone() };
        if current != next {
            confirmed.set(next);
        }
    }
}

pub fn provide_company_selector() -> CompanySelector {
    let confirmed = use_signal(|| None::<Confirmed>);
    use_context_provider(|| CompanySelector { confirmed })
}

pub fn company_selector() -> Option<String> {
    try_consume_context::<CompanySelector>().and_then(|selector| selector.get())
}

fn selector_next(
    work: Option<&erpx_client::WorkContext>,
    expired: bool,
    denied: bool,
    now_ms: i64,
) -> Option<Confirmed> {
    if expired || denied {
        return None;
    }
    let company = confirmed_selector(work, false, now_ms)?;
    let expires_at = work.and_then(|work| work.expires_at())?;
    (expires_at > now_ms).then_some(Confirmed {
        company,
        expires_at,
    })
}

fn confirmed_live(confirmed: &Confirmed, now_ms: i64) -> Option<String> {
    (now_ms > 0 && confirmed.expires_at > now_ms && valid_company_selector(&confirmed.company))
        .then(|| confirmed.company.clone())
}

#[cfg(target_arch = "wasm32")]
fn now_millis() -> i64 {
    web_sys::window()
        .and_then(|window| window.performance())
        .map(|performance| (performance.time_origin() + performance.now()) as i64)
        .unwrap_or(0)
}

#[cfg(not(target_arch = "wasm32"))]
fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(target_arch = "wasm32")]
fn store_company_selector(value: &str) {
    if let Some(storage) = web_sys::window().and_then(|window| window.session_storage().ok().flatten()) {
        let _ = storage.set_item(SELECTOR_KEY, value);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn store_company_selector(_value: &str) {}

#[cfg(target_arch = "wasm32")]
fn clear_company_selector() {
    if let Some(storage) = web_sys::window().and_then(|window| window.session_storage().ok().flatten()) {
        let _ = storage.remove_item(SELECTOR_KEY);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn clear_company_selector() {}

#[cfg(target_arch = "wasm32")]
fn stored_company_selector() -> Option<String> {
    let storage =
        web_sys::window().and_then(|window| window.session_storage().ok().flatten())?;
    let value = storage.get_item(SELECTOR_KEY).ok().flatten()?;
    valid_company_selector(&value).then_some(value)
}

#[cfg(not(target_arch = "wasm32"))]
fn stored_company_selector() -> Option<String> {
    None
}

fn apply_company_selector(work: Option<&erpx_client::WorkContext>, expired: bool, denied: bool) {
    let Some(selector) = try_consume_context::<CompanySelector>() else {
        return;
    };
    let next = selector_next(work, expired, denied, now_millis());
    match &next {
        Some(confirmed) => store_company_selector(&confirmed.company),
        None => clear_company_selector(),
    }
    selector.set(next);
}

fn landing(
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Option<String> {
    let choice = preference.and_then(|saved| saved.section_id())?;
    ordered_sections(work, preference)
        .iter()
        .find(|section| section.id() == choice)
        .map(|section| section.id().to_owned())
}
fn visible_area(
    area: Option<&str>,
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Option<String> {
    let area = area?;
    let kept = ordered_sections(work, preference)
        .iter()
        .any(|section| section.id() == area)
        || area_tiles(work).iter().any(|tile| area_term(tile) == area);
    kept.then(|| area.to_owned())
        .or_else(|| landing(work, preference))
}

fn visible_draft(
    draft: Option<&str>,
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Option<String> {
    let draft = draft?;
    let kept = ordered_sections(work, preference)
        .iter()
        .any(|section| section.id() == draft);
    kept.then(|| draft.to_owned())
        .or_else(|| landing(work, preference))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NavItem {
    term: String,
    label: String,
}

fn nav_items(
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Vec<NavItem> {
    let mut items: Vec<NavItem> = Vec::new();
    for section in ordered_sections(work, preference) {
        if !items.iter().any(|item| item.term == section.id()) {
            items.push(NavItem {
                term: section.id().to_owned(),
                label: section.label().to_owned(),
            });
        }
    }
    for tile in area_tiles(work) {
        let term = area_term(&tile);
        if !items.iter().any(|item| item.term == term) {
            items.push(NavItem {
                term,
                label: tile.label.clone(),
            });
        }
    }
    items
}

fn denied_area(
    requested: Option<&str>,
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> Option<String> {
    let requested = requested?;
    let work = work.filter(|work| context_live(work))?;
    let items = nav_items(Some(work), preference);
    (!items.iter().any(|item| item.term == requested)).then(|| requested.to_owned())
}

fn draft_is_stale(base_revision: u64, saved: Option<&erpx_client::Preference>) -> bool {
    saved.is_some_and(|saved| saved.revision() != base_revision)
}

fn draft_sync(
    draft: Option<&str>,
    origin: Option<&str>,
    base_revision: u64,
    saved: Option<&erpx_client::Preference>,
) -> Option<(Option<String>, u64)> {
    let saved = saved?;
    if saved.revision() == base_revision || draft != origin {
        return None;
    }
    Some((saved.section_id().map(str::to_owned), saved.revision()))
}

fn finance_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("finance")
        && (sections.iter().any(|section| section.id() == "finance")
            || tiles.iter().any(|tile| area_term(tile) == "finance"))
}

fn sales_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("sales")
        && (sections.iter().any(|section| section.id() == "sales")
            || tiles.iter().any(|tile| area_term(tile) == "sales"))
}

fn assets_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("assets")
        && (sections.iter().any(|section| section.id() == "assets")
            || tiles.iter().any(|tile| area_term(tile) == "assets"))
}

fn pos_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("pos")
        && (sections.iter().any(|section| section.id() == "pos")
            || tiles.iter().any(|tile| area_term(tile) == "pos"))
}

fn projects_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("projects")
        && (sections.iter().any(|section| section.id() == "projects")
            || tiles.iter().any(|tile| area_term(tile) == "projects"))
}

fn support_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("support")
        && (sections.iter().any(|section| section.id() == "support")
            || tiles.iter().any(|tile| area_term(tile) == "support"))
}

fn manufacturing_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("manufacturing")
        && (sections
            .iter()
            .any(|section| section.id() == "manufacturing")
            || tiles.iter().any(|tile| area_term(tile) == "manufacturing"))
}

fn pms_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("pms")
        && (sections.iter().any(|section| section.id() == "pms")
            || tiles.iter().any(|tile| area_term(tile) == "pms"))
}

fn crm_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("crm")
        && (sections.iter().any(|section| section.id() == "crm")
            || tiles.iter().any(|tile| area_term(tile) == "crm"))
}

fn customer_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("customer_360")
        && (sections
            .iter()
            .any(|section| section.id() == "customer_360")
            || tiles.iter().any(|tile| area_term(tile) == "customer_360"))
}

fn legal_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("legal")
        && (sections.iter().any(|section| section.id() == "legal")
            || tiles.iter().any(|tile| area_term(tile) == "legal"))
}

fn portal_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("portal")
        && (sections.iter().any(|section| section.id() == "portal")
            || tiles.iter().any(|tile| area_term(tile) == "portal"))
}

fn it_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("identity_access")
        && (sections
            .iter()
            .any(|section| section.id() == "identity_access")
            || tiles
                .iter()
                .any(|tile| area_term(tile) == "identity_access"))
}

fn people_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("people_payroll")
        && (sections
            .iter()
            .any(|section| section.id() == "people_payroll")
            || tiles.iter().any(|tile| area_term(tile) == "people_payroll"))
}

fn supply_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("procurement")
        && (sections.iter().any(|section| section.id() == "procurement")
            || tiles.iter().any(|tile| area_term(tile) == "procurement"))
}

fn learn_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("learning")
        && (sections.iter().any(|section| section.id() == "learning")
            || tiles.iter().any(|tile| area_term(tile) == "learning"))
}

fn recruit_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("talent")
        && (sections.iter().any(|section| section.id() == "talent")
            || tiles.iter().any(|tile| area_term(tile) == "talent"))
}

fn service_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("field_service")
        && (sections
            .iter()
            .any(|section| section.id() == "field_service")
            || tiles.iter().any(|tile| area_term(tile) == "field_service"))
}

fn apps_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("collaboration")
        && (sections
            .iter()
            .any(|section| section.id() == "collaboration")
            || tiles.iter().any(|tile| area_term(tile) == "collaboration"))
}

fn booking_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("booking")
        && (sections.iter().any(|section| section.id() == "booking")
            || tiles.iter().any(|tile| area_term(tile) == "booking"))
}

fn agent_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("agent")
        && (sections.iter().any(|section| section.id() == "agent")
            || tiles.iter().any(|tile| area_term(tile) == "agent"))
}

fn catalog_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("catalogue")
        && (sections.iter().any(|section| section.id() == "catalogue")
            || tiles.iter().any(|tile| area_term(tile) == "catalogue"))
}

fn toks(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

fn in_area(row: &Row, area: &str) -> bool {
    let terms = toks(area);
    if terms.is_empty() {
        return true;
    }
    let dest = format!(
        "{} {}",
        row.context,
        row.href.as_deref().unwrap_or_default()
    );
    let mut hay = toks(&dest);
    if hay.is_empty() {
        hay = toks(&format!("{} {}", row.title, row.context));
    }
    terms.iter().any(|term| hay.contains(term))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FinanceRecord {
    Invoice(String),
    Journal(String),
    Payment(String),
    Refund(String),
}

fn finance_record(row: &Row) -> Option<FinanceRecord> {
    let href = row.href.as_deref()?;
    let parts: Vec<&str> = href.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() != 3 || parts[0] != "finance" {
        return None;
    }
    let id = parts[2];
    if row.source_id.as_deref().is_some_and(|source| source != id) {
        return None;
    }
    match parts[1] {
        "invoices" => Some(FinanceRecord::Invoice(id.to_owned())),
        "journals" => Some(FinanceRecord::Journal(id.to_owned())),
        "payments" => Some(FinanceRecord::Payment(id.to_owned())),
        "refunds" => Some(FinanceRecord::Refund(id.to_owned())),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum SupportRecord {
    Incident(String),
    Session(String),
    Sla(String),
    ServiceTeam(String),
}

fn support_record(row: &Row) -> Option<SupportRecord> {
    let href = row.href.as_deref()?;
    let parts: Vec<&str> = href.split('/').filter(|part| !part.is_empty()).collect();
    if parts.len() != 3 || parts[0] != "support" {
        return None;
    }
    let id = parts[2];
    if row.source_id.as_deref().is_some_and(|source| source != id) {
        return None;
    }
    match parts[1] {
        "incidents" => Some(SupportRecord::Incident(id.to_owned())),
        "sessions" => Some(SupportRecord::Session(id.to_owned())),
        "sla" => Some(SupportRecord::Sla(id.to_owned())),
        "service-teams" => Some(SupportRecord::ServiceTeam(id.to_owned())),
        _ => None,
    }
}

fn area_rows(rows: &[Row], area: Option<&str>) -> Vec<Row> {
    rows.iter()
        .filter(|row| area.is_none_or(|term| in_area(row, term)))
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AreaTile {
    label: String,
    permissions: Vec<String>,
}

impl AreaTile {
    fn caption(&self) -> String {
        self.permissions.join(" · ")
    }
}

fn area_label(permission: &str) -> String {
    let prefix = permission
        .split('.')
        .next()
        .unwrap_or(permission)
        .replace('_', " ");
    let mut chars = prefix.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => prefix,
    }
}

fn area_tiles(work: Option<&erpx_client::WorkContext>) -> Vec<AreaTile> {
    let Some(work) = work.filter(|work| context_live(work)) else {
        return Vec::new();
    };
    let mut tiles: Vec<AreaTile> = Vec::new();
    for permission in work.permissions() {
        let label = area_label(permission);
        if let Some(tile) = tiles.iter_mut().find(|tile| tile.label == label) {
            tile.permissions.push(permission.clone());
        } else {
            tiles.push(AreaTile {
                label,
                permissions: vec![permission.clone()],
            });
        }
    }
    tiles
}

fn area_term(tile: &AreaTile) -> String {
    tile.permissions
        .first()
        .map(|permission| {
            permission
                .split('.')
                .next()
                .unwrap_or(permission)
                .to_owned()
        })
        .unwrap_or_else(|| tile.label.to_lowercase())
}

fn needs_recovery(work: Option<&erpx_client::WorkContext>) -> bool {
    work.is_some_and(|work| !context_live(work))
}

fn workspace_label(work: Option<&erpx_client::WorkContext>) -> Option<String> {
    let work = work.filter(|work| context_live(work))?;
    let company = work
        .company_name()
        .or_else(|| work.company_slug())
        .or_else(|| work.company_id());
    let parts: Vec<&str> = [company, work.role(), work.branch_slug()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

fn last_checked_line(checked: Option<i64>) -> Option<String> {
    checked.map(|ms| format!("Last checked {} UTC", format_ms(ms)))
}

fn format_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (hour, minute, second) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let shifted = days + 719468;
    let era = shifted.div_euclid(146097);
    let doe = shifted.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

fn visible(rows: &[Row], filter: Filter, query: &str) -> Vec<Row> {
    let needle = query.trim().to_lowercase();
    rows.iter()
        .filter(|row| match filter {
            Filter::All => true,
            Filter::Open => !row.done,
            Filter::Done => row.done,
        })
        .filter(|row| {
            needle.is_empty()
                || row.title.to_lowercase().contains(&needle)
                || row.context.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

fn filter_name(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "all",
        Filter::Open => "open",
        Filter::Done => "done",
    }
}

fn filter_from(value: &str) -> Filter {
    match value.trim().to_ascii_lowercase().as_str() {
        "all" => Filter::All,
        "done" => Filter::Done,
        _ => Filter::Open,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct UrlQuery {
    filter: Filter,
    q: String,
    task: Option<String>,
    area: Option<String>,
    tiles: bool,
}

fn decode_part(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn encode_part(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn parse_query(search: &str) -> UrlQuery {
    let mut query = UrlQuery {
        filter: Filter::Open,
        q: String::new(),
        task: None,
        area: None,
        tiles: false,
    };
    let mut seen_filter = false;
    let mut seen_q = false;
    let mut seen_task = false;
    let mut seen_area = false;
    let mut seen_tiles = false;
    for pair in search.trim_start_matches('?').split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        match key {
            "filter" if !seen_filter => {
                seen_filter = true;
                query.filter = filter_from(&decode_part(value));
            }
            "q" if !seen_q => {
                seen_q = true;
                query.q = decode_part(value);
            }
            "task" if !seen_task => {
                seen_task = true;
                let task = decode_part(value);
                let task = task.trim();
                query.task = (!task.is_empty()).then(|| task.to_owned());
            }
            "area" if !seen_area => {
                seen_area = true;
                let area = decode_part(value);
                let area = area.trim();
                query.area = (!area.is_empty()).then(|| area.to_owned());
            }
            "tiles" if !seen_tiles => {
                seen_tiles = true;
                query.tiles = decode_part(value) == "1";
            }
            _ => {}
        }
    }
    query
}

fn build_query(
    filter: Filter,
    q: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) -> String {
    let mut parts = Vec::new();
    if filter != Filter::Open {
        parts.push(format!("filter={}", filter_name(filter)));
    }
    if !q.is_empty() {
        parts.push(format!("q={}", encode_part(q)));
    }
    if let Some(task) = task.filter(|task| !task.trim().is_empty()) {
        parts.push(format!("task={}", encode_part(task.trim())));
    }
    if let Some(area) = area.filter(|area| !area.trim().is_empty()) {
        parts.push(format!("area={}", encode_part(area.trim())));
    }
    if tiles {
        parts.push("tiles=1".to_owned());
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

fn needs_replace(
    current: &str,
    filter: Filter,
    q: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) -> Option<String> {
    let next = build_query(filter, q, task, area, tiles);
    (next != current).then_some(next)
}

fn pick(rows: &[Row], want: &str) -> Option<u64> {
    rows.iter().find(|row| row.wire == want).map(|row| row.id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Wait,
    Pick(u64),
    Continue,
    Gone(String),
}

fn link(rows: &[Row], want: Option<&str>, expired: bool, failed: bool, more: bool) -> Link {
    let Some(want) = want else {
        return Link::Wait;
    };
    if expired || failed {
        return Link::Wait;
    }
    match pick(rows, want) {
        Some(id) => Link::Pick(id),
        None if more => Link::Continue,
        None => Link::Gone(want.to_owned()),
    }
}

fn url_area(area: Option<&str>, land: Option<&str>) -> Option<String> {
    area.filter(|term| Some(*term) != land).map(str::to_owned)
}

fn task_param(rows: &[Row], selected: Option<u64>, want: Option<&str>) -> Option<String> {
    selected
        .and_then(|id| rows.iter().find(|row| row.id == id))
        .map(|row| row.wire.clone())
        .or_else(|| want.map(str::to_owned))
}

type LinkStamp = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn stamp_of(work: Option<&erpx_client::WorkContext>) -> Option<LinkStamp> {
    let work = work.filter(|work| work.valid())?;
    Some((
        work.company_id().map(str::to_owned),
        work.company_slug().map(str::to_owned),
        work.role().map(str::to_owned),
        work.branch_slug().map(str::to_owned),
        work.department_slug().map(str::to_owned),
    ))
}

fn link_stale(bound: Option<&LinkStamp>, now: Option<&LinkStamp>) -> bool {
    matches!((bound, now), (Some(bound), Some(now)) if bound != now)
}

fn ports_stale(bound: Option<&str>, now: Option<&str>) -> bool {
    bound != now
}

fn link_exhausted(pages: usize) -> bool {
    pages >= LINK_PAGE_LIMIT
}

fn commit_input(query: &str, composing: bool, value: &str) -> String {
    if composing {
        query.to_owned()
    } else {
        value.to_owned()
    }
}

fn commit_composed(query: &str, pending: Option<&str>) -> String {
    match pending {
        Some(value) => value.to_owned(),
        None => query.to_owned(),
    }
}

fn meta_line(open: usize, done: usize, loaded: usize, partial: bool) -> String {
    if partial {
        format!("{open} open · {done} read · {loaded} loaded, more available")
    } else {
        format!("{open} open · {done} read")
    }
}

fn partial_caption(pct: usize, partial: bool) -> String {
    if partial {
        format!("{pct}% of loaded")
    } else {
        format!("{pct}% read")
    }
}

fn progress_line(done: usize, total: usize, pct: usize, partial: bool) -> String {
    if partial {
        format!("{done} of {total} loaded read ({pct}%).")
    } else {
        format!("{done} of {total} tasks read ({pct}%).")
    }
}

fn step(rows: &[Row], selected: Option<u64>, forward: bool) -> Option<u64> {
    if rows.is_empty() {
        return None;
    }
    let current = selected.and_then(|id| rows.iter().position(|row| row.id == id));
    let index = match current {
        Some(index) => {
            if forward {
                (index + 1) % rows.len()
            } else if index == 0 {
                rows.len() - 1
            } else {
                index - 1
            }
        }
        None => 0,
    };
    Some(rows[index].id)
}

fn row_id(id: u64) -> String {
    format!("fx-row-{id}")
}

fn drawer_targets(done: bool) -> Vec<&'static str> {
    drawer_targets_for(done, false)
}

fn drawer_targets_for(done: bool, pending: bool) -> Vec<&'static str> {
    let mut targets = vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID];
    if pending && !done {
        targets.push(DRAWER_RETRY_ID);
    } else if !done {
        targets.push(DRAWER_DONE_ID);
    }
    targets
}

fn retry_id(id: u64) -> String {
    format!("fx-retry-{id}")
}

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

fn rove(current: usize, count: usize, key: &Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
            Some(trap_next(current, count, false))
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
            Some(trap_next(current, count, true))
        }
        Key::Named(NamedKey::Home) => Some(0),
        Key::Named(NamedKey::End) => Some(count - 1),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

fn close_drawer(mut drawer: Signal<bool>) {
    let open = *drawer.read();
    if open {
        drawer.set(false);
        focus_id(REVIEW_ID);
    }
}

fn cancel_link(
    mut want: Signal<Option<String>>,
    mut pages: Signal<usize>,
    mut stamp: Signal<Option<LinkStamp>>,
) {
    want.set(None);
    pages.set(0);
    stamp.set(None);
}

fn refresh_task<P: erpx_client::InboxPort + 'static>(
    state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    selected: Signal<Option<u64>>,
    error: Signal<Option<String>>,
    notice: Signal<Option<String>>,
    gone: Signal<Option<String>>,
) {
    refresh_task_ctx(state, selected, error, notice, gone, false);
}

fn refresh_context_task<P: erpx_client::InboxPort + 'static>(
    state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    selected: Signal<Option<u64>>,
    error: Signal<Option<String>>,
    notice: Signal<Option<String>>,
    gone: Signal<Option<String>>,
) {
    refresh_task_ctx(state, selected, error, notice, gone, true);
}

fn refresh_inbox_task<P: erpx_client::InboxPort + 'static>(
    mut state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    mut selected: Signal<Option<u64>>,
    mut error: Signal<Option<String>>,
    mut notice: Signal<Option<String>>,
) {
    let result = state.write().0.refresh();
    let denied = result
        .as_ref()
        .is_err_and(|message| is_denial_message(message));
    {
        let guard = state.read();
        apply_company_selector(guard.0.work_context(), guard.0.session_expired(), denied);
    }
    match result {
        Ok(()) => {
            state.write().1 = None;
            error.set(None);
            notice.set(None);
            let rows = snapshot(state.read().0.items());
            if selected
                .read()
                .is_none_or(|id| !rows.iter().any(|row| row.id == id))
            {
                selected.set(rows.first().map(|row| row.id));
            }
        }
        Err(message) => {
            error.set(Some(message));
            notice.set(None);
        }
    }
}

fn refresh_task_ctx<P: erpx_client::InboxPort + 'static>(
    mut state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    mut selected: Signal<Option<u64>>,
    mut error: Signal<Option<String>>,
    mut notice: Signal<Option<String>>,
    mut gone: Signal<Option<String>>,
    force_context: bool,
) {
    let result = {
        let mut inbox = state.write();
        if force_context || inbox.0.work_context().is_none_or(|work| !context_live(work)) {
            let _ = inbox.0.fetch_work_context();
        }
        let result = inbox.0.refresh();
        let conflict = result
            .as_ref()
            .is_err_and(|message| is_context_conflict_message(message));
        if !conflict && inbox.0.probe().is_some_and(|probe| probe.allows_writes()) {
            let _ = inbox.0.fetch_work_context();
            load_preference(&mut inbox.0);
        }
        apply_company_selector(
            inbox.0.work_context(),
            inbox.0.session_expired(),
            conflict
                || result
                    .as_ref()
                    .is_err_and(|message| is_denial_message(message))
                || inbox.0.work_error().is_some_and(is_denial_message),
        );
        result
    };
    match result {
        Ok(()) => {
            state.write().1 = None;
            error.set(None);
            notice.set(None);
            gone.set(None);
            let rows = snapshot(state.read().0.items());
            if selected
                .read()
                .is_none_or(|id| !rows.iter().any(|row| row.id == id))
            {
                selected.set(rows.first().map(|row| row.id));
            }
        }
        Err(message) => {
            error.set(Some(message));
            notice.set(None);
        }
    }
}

fn complete_task<P: erpx_client::InboxPort + 'static>(
    mut state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    id: u64,
    retry: bool,
    mut selected: Signal<Option<u64>>,
    mut drawer: Signal<bool>,
    mut error: Signal<Option<String>>,
    mut notice: Signal<Option<String>>,
) {
    let title = snapshot(state.read().0.items())
        .into_iter()
        .find(|row| row.id == id)
        .map(|row| row.title)
        .unwrap_or_default();
    let result = {
        if retry {
            state.write().0.retry_pending(id)
        } else {
            state.write().0.complete(id)
        }
    };
    match result {
        Ok(()) => {
            let was_open = *drawer.read();
            let rows = snapshot(state.read().0.items());
            let next = rows
                .iter()
                .find(|row| !row.done && row.id != id)
                .map(|row| row.id)
                .or_else(|| rows.iter().find(|row| row.id == id).map(|row| row.id))
                .or_else(|| rows.first().map(|row| row.id));
            selected.set(next);
            drawer.set(false);
            if was_open {
                focus_id(REVIEW_ID);
            }
            error.set(None);
            notice.set(Some(format!("Task read · {title}")));
        }
        Err(message) => {
            let denied = is_denial_message(&message);
            {
                let guard = state.read();
                apply_company_selector(guard.0.work_context(), guard.0.session_expired(), denied);
            }
            error.set(Some(message));
            notice.set(None);
        }
    }
}

fn save_choice<P: erpx_client::InboxPort + 'static>(
    mut state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
    mut draft: Signal<Option<String>>,
    mut draft_origin: Signal<Option<String>>,
    mut draft_base: Signal<u64>,
    mut message: Signal<Option<String>>,
) {
    let choice = draft.read().clone();
    {
        let guard = state.read();
        if draft_is_stale(*draft_base.read(), guard.0.preference()) {
            let latest = guard
                .0
                .preference()
                .and_then(|saved| saved.section_id().map(str::to_owned));
            let revision = guard
                .0
                .preference()
                .map(|saved| saved.revision())
                .unwrap_or(0);
            drop(guard);
            draft_origin.set(latest.clone());
            draft.set(latest);
            draft_base.set(revision);
            message.set(Some(STALE_CHOICE_TEXT.to_owned()));
            return;
        }
        let effective = visible_draft(
            choice.as_deref(),
            guard.0.work_context(),
            guard.0.preference(),
        );
        if effective != choice {
            drop(guard);
            draft.set(effective);
            message.set(Some(STALE_CHOICE_TEXT.to_owned()));
            return;
        }
    }
    let expected = *draft_base.read();
    let result = state.write().0.save_preference(choice.as_deref(), expected);
    match result {
        Ok(saved) => {
            let saved_choice = saved.section_id().map(str::to_owned);
            draft_origin.set(saved_choice.clone());
            draft.set(saved_choice);
            draft_base.set(saved.revision());
            message.set(Some(SAVED_CHOICE_TEXT.to_owned()));
        }
        Err(text) => {
            if is_context_conflict_message(&text) {
                {
                    let guard = state.read();
                    apply_company_selector(guard.0.work_context(), guard.0.session_expired(), true);
                }
                message.set(Some(text));
            } else if is_conflict_message(&text) {
                let latest = state
                    .read()
                    .0
                    .preference()
                    .and_then(|saved| saved.section_id().map(str::to_owned));
                let revision = state
                    .read()
                    .0
                    .preference()
                    .map(|saved| saved.revision())
                    .unwrap_or(*draft_base.read());
                draft_origin.set(latest.clone());
                draft.set(latest);
                draft_base.set(revision);
                message.set(Some(STALE_CHOICE_TEXT.to_owned()));
            } else if is_denial_message(&text) {
                {
                    let guard = state.read();
                    apply_company_selector(guard.0.work_context(), guard.0.session_expired(), true);
                }
                message.set(Some(auth_failure_message(&text).unwrap_or(text)));
            } else {
                message.set(Some(text));
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct Live {
    fingerprint: Option<String>,
    blocked: Option<String>,
}

#[cfg(target_arch = "wasm32")]
pub struct Live {
    blocked: Option<String>,
}

#[cfg(target_arch = "wasm32")]
impl Live {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<erpx_client::TransportResponse, String> {
        use erpx_client::Transport as _;
        if let Some(error) = &self.blocked {
            return Err(error.clone());
        }
        match method {
            "GET" => erpx_client::Browser.get(url, headers),
            "PATCH" => erpx_client::Browser.patch(url, headers, body.unwrap_or_default()),
            _ => erpx_client::Browser.post(url, headers, body.unwrap_or_default()),
        }
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_client::Transport for Live {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

#[cfg(target_arch = "wasm32")]
pub fn live_transport() -> Live {
    Live { blocked: None }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn live_transport() -> Live {
    match live_config() {
        Ok(config) => client_transport(config.fingerprint),
        Err(error) => blocked_transport(format!("client configuration invalid: {error}")),
    }
}

#[cfg(target_arch = "wasm32")]
pub fn account_transport(_origin: &str) -> Live {
    Live { blocked: None }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn account_transport(origin: &str) -> Live {
    match live_config() {
        Ok(config) => match account_pin(
            origin,
            &config.anchor,
            config.fingerprint.as_deref(),
            config.account_anchor.as_deref(),
            config.account_fingerprint.as_deref(),
        ) {
            Ok(fingerprint) => client_transport(fingerprint),
            Err(error) => blocked_transport(format!("account trust invalid: {error}")),
        },
        Err(error) => blocked_transport(format!("client configuration invalid: {error}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn client_transport(fingerprint: Option<String>) -> Live {
    Live {
        fingerprint,
        blocked: None,
    }
}

#[cfg(target_arch = "wasm32")]
fn client_transport(_fingerprint: Option<String>) -> Live {
    Live { blocked: None }
}

#[cfg(not(target_arch = "wasm32"))]
fn blocked_transport(error: String) -> Live {
    Live {
        fingerprint: None,
        blocked: Some(error),
    }
}

#[cfg(target_arch = "wasm32")]
fn blocked_transport(error: String) -> Live {
    Live {
        blocked: Some(error),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn url_host_port(url: &str) -> Option<(String, String, u16)> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split('/').next()?;
    let (_, host, port) = split_authority(authority)?;
    let port = port.unwrap_or(if scheme == "https" { 443 } else { 80 });
    Some((scheme, host, port))
}

#[cfg(not(target_arch = "wasm32"))]
fn pem_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("-----BEGIN CERTIFICATE-----") {
        let after = &rest[start..];
        let Some(end) = after.find("-----END CERTIFICATE-----") else {
            break;
        };
        let end = end + 25;
        blocks.push(after[..end].to_owned());
        rest = &after[end..];
    }
    blocks
}

#[cfg(not(target_arch = "wasm32"))]
const OPENSSL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(not(target_arch = "wasm32"))]
const S_CLIENT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

#[cfg(not(target_arch = "wasm32"))]
const OPENSSL_OUTPUT_LIMIT: usize = 1 << 20;

#[cfg(not(target_arch = "wasm32"))]
fn drain_limited(mut pipe: impl std::io::Read, limit: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let mut overflow = false;
    let mut chunk = [0u8; 8192];
    loop {
        match pipe.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => {
                if overflow {
                    continue;
                }
                if buf.len() + count > limit {
                    overflow = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(&chunk[..count]);
                }
            }
        }
    }
    (buf, overflow)
}

#[cfg(not(target_arch = "wasm32"))]
fn trusted_tool_candidate(
    env_value: Option<String>,
    candidates: &[std::path::PathBuf],
) -> Option<std::path::PathBuf> {
    let usable = |path: &std::path::Path| {
        if !path.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
        }
        #[cfg(not(unix))]
        {
            true
        }
    };
    if let Some(value) = env_value.filter(|value| !value.is_empty()) {
        let path = std::path::PathBuf::from(value);
        return path.is_absolute().then(|| path).filter(|path| usable(path));
    }
    candidates.iter().find(|path| usable(path)).cloned()
}

#[cfg(not(target_arch = "wasm32"))]
fn trusted_tool(name: &str, env: &str, probe_arg: &str) -> Option<std::path::PathBuf> {
    let candidates: Vec<std::path::PathBuf> = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"]
        .iter()
        .map(|dir| std::path::Path::new(dir).join(name))
        .collect();
    let path = trusted_tool_candidate(std::env::var(env).ok(), &candidates)?;
    std::process::Command::new(&path)
        .arg(probe_arg)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
        .then_some(path)
}

#[cfg(not(target_arch = "wasm32"))]
fn openssl_tool() -> Option<std::path::PathBuf> {
    static CACHE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| trusted_tool("openssl", "ERPX_OPENSSL_PATH", "version"))
        .clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn curl_tool() -> Option<std::path::PathBuf> {
    static CACHE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| trusted_tool("curl", "ERPX_CURL_PATH", "--version"))
        .clone()
}

#[cfg(not(target_arch = "wasm32"))]
fn curl_config(headers: &[(String, String)]) -> Result<String, String> {
    let mut out = String::new();
    for (name, value) in headers {
        if name.is_empty()
            || !name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
            || value.chars().any(|ch| ch.is_control())
        {
            return Err("curl header is invalid".into());
        }
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        out.push_str(&format!("header = \"{name}: {escaped}\"\n"));
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_private_temp(data: &[u8]) -> Result<PinnedCert, String> {
    use std::io::Write;
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_000_000);
    for _ in 0..16 {
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = pinned_temp_path(serial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(data) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                return Ok(PinnedCert(path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("private temp file unavailable".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn openssl_run(
    args: &[&str],
    stdin_data: Option<&[u8]>,
    timeout: std::time::Duration,
    require_success: bool,
) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let tool = openssl_tool().ok_or_else(|| "openssl unavailable at a trusted path".to_owned())?;
    let mut cmd = std::process::Command::new(tool);
    cmd.args(args)
        .stdin(if stdin_data.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|error| format!("openssl unavailable: {error}"))?;
    let mut stdin = child.stdin.take();
    let writer = stdin_data.map(|data| {
        let data = data.to_vec();
        std::thread::spawn(move || {
            if let Some(mut pipe) = stdin.take() {
                let _ = pipe.write_all(&data);
            }
        })
    });
    let mut stdout_pipe = child.stdout.take();
    let stdout_thread = std::thread::spawn(move || match stdout_pipe.take() {
        Some(pipe) => drain_limited(pipe, OPENSSL_OUTPUT_LIMIT),
        None => (Vec::new(), false),
    });
    let mut stderr_pipe = child.stderr.take();
    let stderr_thread = std::thread::spawn(move || {
        if let Some(pipe) = stderr_pipe.take() {
            let _ = drain_limited(pipe, OPENSSL_OUTPUT_LIMIT);
        }
    });
    let deadline = std::time::Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("openssl command timed out".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(error) => return Err(error.to_string()),
        }
    };
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let (stdout, overflow) = stdout_thread.join().unwrap_or_default();
    let _ = stderr_thread.join();
    if overflow {
        return Err("openssl output too large".into());
    }
    if require_success && !status.success() {
        return Err("openssl command failed".into());
    }
    Ok(stdout)
}

#[cfg(not(target_arch = "wasm32"))]
fn presented_fingerprint(pem: &str) -> Result<String, String> {
    let out = openssl_run(
        &["x509", "-noout", "-fingerprint", "-sha256"],
        Some(pem.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let text = String::from_utf8_lossy(&out);
    text.rsplit('=')
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "server certificate fingerprint unavailable".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn b64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
fn connect_target(host: &str, port: u16) -> String {
    if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_chain(shown: &str, pin: &str) -> Result<String, String> {
    let blocks = pem_blocks(shown);
    let leaf = blocks
        .first()
        .ok_or_else(|| "pinned server certificate unavailable".to_owned())?;
    let presented = presented_fingerprint(leaf)?;
    if !erpx_client::fingerprint_matches(pin, &presented) {
        return Err("trust anchor fingerprint mismatch".into());
    }
    Ok(blocks.join("\n"))
}

#[cfg(not(target_arch = "wasm32"))]
struct PinnedCert(std::path::PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for PinnedCert {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_temp_path(serial: u64) -> std::path::PathBuf {
    let mut seed = [0u8; 8];
    #[cfg(unix)]
    {
        use std::io::Read as _;
        if let Ok(file) = std::fs::File::open("/dev/urandom") {
            let mut limited = file.take(8);
            let _ = limited.read_exact(&mut seed);
        }
    }
    if seed == [0u8; 8] {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|dur| dur.as_nanos() as u64)
            .unwrap_or_default();
        let mut mixed = nanos
            ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ serial.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 30;
        mixed = mixed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed ^= mixed >> 27;
        mixed = mixed.wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^= mixed >> 31;
        seed.copy_from_slice(&mixed.to_be_bytes());
    }
    std::env::temp_dir().join(format!(
        "erpx-pin-{}-{:016x}-{}.pem",
        std::process::id(),
        u64::from_be_bytes(seed),
        serial
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn pin_cache() -> &'static std::sync::Mutex<
    std::collections::HashMap<(String, String, u16, String), (String, std::path::PathBuf)>,
> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<
            std::collections::HashMap<(String, String, u16, String), (String, std::path::PathBuf)>,
        >,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

#[cfg(not(target_arch = "wasm32"))]
fn pinned_curl_args(url: &str, pin: &str) -> Result<(String, std::path::PathBuf), String> {
    use std::io::Write;
    let (scheme, host, port) =
        url_host_port(url).ok_or_else(|| "pinned request URL is invalid".to_owned())?;
    if scheme != "https" {
        return Err("trust anchor fingerprint requires an https request".into());
    }
    let key = (scheme.clone(), host.clone(), port, pin.to_owned());
    if let Ok(cache) = pin_cache().lock() {
        if let Some((pin_arg, path)) = cache.get(&key) {
            if path.is_file() {
                return Ok((pin_arg.clone(), path.clone()));
            }
        }
    }
    let target = connect_target(&host, port);
    let shown = openssl_run(
        &[
            "s_client",
            "-showcerts",
            "-connect",
            &target,
            "-servername",
            &host,
        ],
        None,
        S_CLIENT_TIMEOUT,
        false,
    )?;
    let shown = String::from_utf8_lossy(&shown).into_owned();
    let pem = pinned_chain(&shown, pin)?;
    let pubkey = openssl_run(
        &["x509", "-noout", "-pubkey"],
        Some(pem.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let pubkey = String::from_utf8_lossy(&pubkey).into_owned();
    let der = openssl_run(
        &["pkey", "-pubin", "-outform", "DER"],
        Some(pubkey.as_bytes()),
        OPENSSL_TIMEOUT,
        true,
    )?;
    let hashed = openssl_run(
        &["dgst", "-sha256", "-binary"],
        Some(&der),
        OPENSSL_TIMEOUT,
        true,
    )?;
    if hashed.is_empty() {
        return Err("openssl command failed".into());
    }
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    for _ in 0..16 {
        let serial = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = pinned_temp_path(serial);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        match options.open(&path) {
            Ok(mut file) => {
                if let Err(error) = file.write_all(pem.as_bytes()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error.to_string());
                }
                let pin_arg = format!("sha256//{}", b64_encode(&hashed));
                if let Ok(mut cache) = pin_cache().lock() {
                    cache.insert(key, (pin_arg.clone(), path.clone()));
                }
                return Ok((pin_arg, path));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("pinned certificate file unavailable".into())
}

#[cfg(not(target_arch = "wasm32"))]
impl Live {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
    ) -> Result<erpx_client::TransportResponse, String> {
        use std::io::Write;
        if let Some(error) = &self.blocked {
            return Err(error.clone());
        }
        let tool = curl_tool().ok_or_else(|| "curl unavailable at a trusted path".to_owned())?;
        let pinned = match &self.fingerprint {
            Some(pin) => Some(pinned_curl_args(url, pin)?),
            None => None,
        };
        let config = curl_config(headers)?;
        let body_file = match body {
            Some(data) => Some(write_private_temp(data)?),
            None => None,
        };
        let mut cmd = std::process::Command::new(tool);
        cmd.args([
            "-q",
            "-sS",
            "--proxy",
            "",
            "-X",
            method,
            "-w",
            "\n%{http_code}",
            "--max-time",
            "20",
            "--max-filesize",
            "16777216",
            "-K",
            "-",
        ]);
        if let Some((pin_arg, cert)) = &pinned {
            cmd.args(["--pinnedpubkey", pin_arg, "--cacert"]);
            cmd.arg(cert.as_os_str());
        }
        if let Some(file) = &body_file {
            cmd.arg("--data-binary");
            cmd.arg(format!("@{}", file.0.display()));
        }
        cmd.arg(url)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|error| format!("curl unavailable: {error}"))?;
        let mut stdin = child.stdin.take();
        let writer = std::thread::spawn(move || {
            if let Some(mut pipe) = stdin.take() {
                let _ = pipe.write_all(config.as_bytes());
            }
        });
        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;
        let _ = writer.join();
        drop(body_file);
        if !output.status.success() {
            let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if text.is_empty() {
                "curl failed".to_owned()
            } else {
                text
            });
        }
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let Some(split) = text.rfind('\n') else {
            return Err("curl response is missing its status".to_owned());
        };
        let status: u16 = text[split + 1..]
            .trim()
            .parse()
            .map_err(|_| "curl response status is invalid".to_owned())?;
        Ok(erpx_client::TransportResponse {
            status,
            body: text[..split].to_owned(),
        })
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_client::Transport for Live {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("POST", url, headers, Some(body.as_bytes()))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<erpx_client::TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body.as_bytes()))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn setting(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|value| !value.is_empty())
}

#[cfg(target_arch = "wasm32")]
fn setting(_name: &str) -> Option<String> {
    None
}

fn slug_from(env_slug: Option<&str>, host: Option<&str>) -> String {
    erpx_client::slug_from(env_slug, host)
}

#[cfg(target_arch = "wasm32")]
fn location_host() -> Option<String> {
    web_sys::window()?.location().hostname().ok()
}

#[cfg(target_arch = "wasm32")]
fn url_search() -> String {
    web_sys::window()
        .map(|window| window.location().search().unwrap_or_default())
        .unwrap_or_default()
}

#[cfg(not(target_arch = "wasm32"))]
fn url_search() -> String {
    String::new()
}

#[cfg(target_arch = "wasm32")]
fn reflect_url(
    filter: Filter,
    query: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) {
    let Some(window) = web_sys::window() else {
        return;
    };
    let location = window.location();
    let Some(search) = needs_replace(
        &location.search().unwrap_or_default(),
        filter,
        query,
        task,
        area,
        tiles,
    ) else {
        return;
    };
    let url = format!(
        "{}{}{}",
        location.pathname().unwrap_or_default(),
        search,
        location.hash().unwrap_or_default()
    );
    document::eval(&format!("history.replaceState(null, '', {url:?});"));
}

#[cfg(not(target_arch = "wasm32"))]
fn reflect_url(
    filter: Filter,
    query: &str,
    task: Option<&str>,
    area: Option<&str>,
    tiles: bool,
) {
    let _ = needs_replace("", filter, query, task, area, tiles);
}

#[cfg(target_arch = "wasm32")]
fn location_origin() -> Option<String> {
    web_sys::window()?
        .location()
        .origin()
        .ok()
        .filter(|value| !value.is_empty())
}

fn live_config() -> Result<ClientConfig, String> {
    #[cfg(not(target_arch = "wasm32"))]
    let file = match setting("ERPX_CLIENT_CONFIG") {
        Some(path) => Some(read_client_file(std::path::Path::new(&path))?),
        None => None,
    };
    #[cfg(target_arch = "wasm32")]
    let file: Option<ClientFile> = None;
    #[cfg(target_arch = "wasm32")]
    let host = location_host();
    #[cfg(not(target_arch = "wasm32"))]
    let host: Option<String> = None;
    #[cfg(target_arch = "wasm32")]
    let origin = location_origin();
    #[cfg(not(target_arch = "wasm32"))]
    let origin: Option<String> = None;
    resolve_config(
        setting("ERPX_INBOX_BASE_URL"),
        setting("ERPX_HOLDING_SLUG"),
        file,
        host,
        origin,
    )
}

#[cfg(target_arch = "wasm32")]
fn default_base() -> String {
    String::new()
}

#[cfg(not(target_arch = "wasm32"))]
fn default_base() -> String {
    "http://127.0.0.1:3100".to_owned()
}

fn inbox_base(env_base: Option<String>) -> String {
    env_base.unwrap_or_else(default_base)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    #[cfg(not(target_arch = "wasm32"))]
    Native,
    #[cfg(target_arch = "wasm32")]
    Browser,
}

fn transport_kind() -> Kind {
    #[cfg(target_arch = "wasm32")]
    {
        Kind::Browser
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Kind::Native
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
struct ClientConfig {
    base: String,
    slug: String,
    anchor: String,
    fingerprint: Option<String>,
    account_anchor: Option<String>,
    account_fingerprint: Option<String>,
    api_min: i64,
    api_max: i64,
    kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ClientFile {
    base: Option<String>,
    slug: Option<String>,
    anchor: Option<String>,
    fingerprint: Option<String>,
    account_anchor: Option<String>,
    account_fingerprint: Option<String>,
}

fn parse_port(digits: &str) -> Option<u16> {
    if digits.is_empty() || digits.len() > 5 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u16>().ok()
}

fn split_authority(authority: &str) -> Option<(String, String, Option<u16>)> {
    let lower = authority.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        if host.is_empty() {
            return None;
        }
        let tail = &rest[end + 1..];
        let port = if tail.is_empty() {
            None
        } else {
            Some(parse_port(tail.strip_prefix(':')?)?)
        };
        return Some((format!("[{host}]"), host.to_owned(), port));
    }
    match lower.rsplit_once(':') {
        Some((host, digits)) => {
            let port = parse_port(digits)?;
            if host.is_empty() {
                return None;
            }
            Some((host.to_owned(), host.to_owned(), Some(port)))
        }
        None => {
            if lower.is_empty() {
                return None;
            }
            Some((lower.clone(), lower, None))
        }
    }
}

fn origin_parts(value: &str) -> Option<(String, String, String)> {
    if value.is_empty()
        || value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
    {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.contains('@') || rest.contains('?') || rest.contains('#') {
        return None;
    }
    let authority = rest.split('/').next()?;
    let (display, host, port) = split_authority(authority)?;
    let default_port = if scheme == "http" { 80 } else { 443 };
    let normalized = match port {
        Some(port) if port != default_port => format!("{display}:{port}"),
        _ => display,
    };
    Some((scheme, host, normalized))
}

fn origin_of(value: &str) -> Option<String> {
    let (scheme, _, authority) = origin_parts(value)?;
    Some(format!("{scheme}://{authority}"))
}

fn loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

fn build_config(
    base: &str,
    slug: &str,
    anchor: &str,
    fingerprint: Option<&str>,
    api_min: i64,
    api_max: i64,
) -> Result<ClientConfig, String> {
    let base_parts = if base.is_empty() {
        None
    } else {
        Some(origin_parts(base).ok_or_else(|| "invalid base URL".to_owned())?)
    };
    if slug.is_empty() || slug.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err("holding slug is required".into());
    }
    if anchor.matches('/').count() != 2 {
        return Err("invalid trust anchor".into());
    }
    let anchor_parts = origin_parts(anchor).ok_or_else(|| "invalid trust anchor".to_owned())?;
    if let Some((scheme, host, authority)) = &base_parts {
        let expected = format!("{scheme}://{authority}");
        let actual = format!("{}://{}", anchor_parts.0, anchor_parts.2);
        if actual != expected {
            return Err("trust anchor does not match base URL".into());
        }
        if loopback_host(host) && !loopback_host(&anchor_parts.1) {
            return Err("trust anchor does not match base URL".into());
        }
    }
    let fingerprint = match fingerprint {
        Some(raw) => {
            let normalized = erpx_client::normalize_fingerprint(raw)
                .ok_or_else(|| "invalid trust anchor fingerprint".to_owned())?;
            #[cfg(target_arch = "wasm32")]
            {
                let _ = &normalized;
                return Err("trust anchor fingerprint requires the native transport".into());
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                match &base_parts {
                    Some((scheme, _, _)) if scheme == "https" => Some(normalized),
                    _ => return Err("trust anchor fingerprint requires an https base URL".into()),
                }
            }
        }
        None => None,
    };
    if api_min < 0 || api_max < api_min {
        return Err("invalid client API version range".into());
    }
    Ok(ClientConfig {
        base: base.trim_end_matches('/').to_owned(),
        slug: slug.to_owned(),
        anchor: format!("{}://{}", anchor_parts.0, anchor_parts.2),
        fingerprint,
        account_anchor: None,
        account_fingerprint: None,
        api_min,
        api_max,
        kind: transport_kind(),
    })
}

fn resolve_config(
    env_base: Option<String>,
    env_slug: Option<String>,
    file: Option<ClientFile>,
    host: Option<String>,
    origin: Option<String>,
) -> Result<ClientConfig, String> {
    let base = inbox_base(env_base.filter(|value| !value.is_empty()).or_else(|| {
        file.as_ref()
            .and_then(|item| item.base.clone())
            .filter(|value| !value.is_empty())
    }));
    let preferred = env_slug.or_else(|| file.as_ref().and_then(|item| item.slug.clone()));
    let slug = slug_from(preferred.as_deref(), host.as_deref());
    let anchor = file
        .as_ref()
        .and_then(|item| item.anchor.clone())
        .or_else(|| origin_of(&base))
        .or(origin)
        .unwrap_or_default();
    let account_anchor = file.as_ref().and_then(|item| item.account_anchor.clone());
    let account_fingerprint = file
        .as_ref()
        .and_then(|item| item.account_fingerprint.clone());
    let fingerprint = file.and_then(|item| item.fingerprint);
    let mut config = build_config(
        &base,
        &slug,
        &anchor,
        fingerprint.as_deref(),
        erpx_client::CLIENT_MIN_API_VERSION,
        erpx_client::CLIENT_MAX_API_VERSION,
    )?;
    let (account_anchor, account_fingerprint) =
        account_trust(account_anchor.as_deref(), account_fingerprint.as_deref())?;
    config.account_anchor = account_anchor;
    config.account_fingerprint = account_fingerprint;
    Ok(config)
}

fn account_trust(
    anchor: Option<&str>,
    fingerprint: Option<&str>,
) -> Result<(Option<String>, Option<String>), String> {
    let anchor = match anchor {
        Some(raw) => {
            let (scheme, host, authority) =
                origin_parts(raw).ok_or_else(|| "invalid account trust anchor".to_owned())?;
            if scheme != "https" && !loopback_host(&host) {
                return Err("account trust anchor requires https".into());
            }
            Some(format!("{scheme}://{authority}"))
        }
        None => None,
    };
    let fingerprint = match fingerprint {
        Some(raw) => {
            if anchor.is_none() {
                return Err(
                    "account trust anchor fingerprint requires an account trust anchor".into(),
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = raw;
                return Err(
                    "account trust anchor fingerprint requires the native transport".into(),
                );
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                Some(
                    erpx_client::normalize_fingerprint(raw)
                        .ok_or_else(|| "invalid account trust anchor fingerprint".to_owned())?,
                )
            }
        }
        None => None,
    };
    Ok((anchor, fingerprint))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn account_pin(
    origin: &str,
    holding_anchor: &str,
    holding_fingerprint: Option<&str>,
    account_anchor: Option<&str>,
    account_fingerprint: Option<&str>,
) -> Result<Option<String>, String> {
    let (scheme, host, authority) =
        origin_parts(origin).ok_or_else(|| "invalid account origin".to_owned())?;
    let normalized = format!("{scheme}://{authority}");
    if scheme == "http" {
        return if loopback_host(&host) {
            Ok(None)
        } else {
            Err("account origin requires https".into())
        };
    }
    let same_authority = |anchor: &str| origin_of(anchor).as_deref() == Some(normalized.as_str());
    if let Some(anchor) = account_anchor {
        if !same_authority(anchor) {
            return Err("account trust anchor does not match account origin".into());
        }
    }
    if let Some(raw) = account_fingerprint {
        if account_anchor.is_none() {
            return Err("account trust anchor fingerprint requires an account trust anchor".into());
        }
        return erpx_client::normalize_fingerprint(raw)
            .map(Some)
            .ok_or_else(|| "invalid account trust anchor fingerprint".to_owned());
    }
    match holding_fingerprint {
        Some(raw) => {
            if !same_authority(holding_anchor) {
                return Err("trust anchor fingerprint does not match account origin".into());
            }
            erpx_client::normalize_fingerprint(raw)
                .map(Some)
                .ok_or_else(|| "invalid trust anchor fingerprint".to_owned())
        }
        None => Ok(None),
    }
}

fn probe_line(probe: Option<&erpx_client::ClientProbe>) -> Option<String> {
    let probe = probe?;
    if probe.allows_writes() {
        if probe.reason.is_empty() {
            None
        } else {
            Some(probe.reason.clone())
        }
    } else {
        Some(format!("Writes blocked: {}", probe.reason))
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
enum FileValue {
    Text(String),
    Number(String),
}

#[cfg(any(not(target_arch = "wasm32"), test))]
struct FileParser {
    chars: Vec<char>,
    index: usize,
}

#[cfg(any(not(target_arch = "wasm32"), test))]
impl FileParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.index += 1;
        Some(ch)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.index += 1;
        }
    }

    fn expect(&mut self, want: char) -> Result<(), String> {
        match self.next() {
            Some(ch) if ch == want => Ok(()),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn value(&mut self) -> Result<FileValue, String> {
        self.ws();
        match self.peek() {
            Some('"') => Ok(FileValue::Text(self.string()?)),
            Some(ch) if ch == '-' || ch.is_ascii_digit() => Ok(FileValue::Number(self.number()?)),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn number(&mut self) -> Result<String, String> {
        let start = self.index;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.index += 1;
        }
        if self.index == start {
            return Err("invalid client configuration".into());
        }
        Ok(self.chars[start..self.index].iter().collect())
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err("invalid client configuration".into()),
                Some('"') => break,
                Some('\\') => out.push(self.escape()?),
                Some(ch) if !ch.is_control() => out.push(ch),
                Some(_) => return Err("invalid client configuration".into()),
            }
        }
        Ok(out)
    }

    fn escape(&mut self) -> Result<char, String> {
        match self.next() {
            Some('"') => Ok('"'),
            Some('\\') => Ok('\\'),
            Some('/') => Ok('/'),
            Some('b') => Ok('\u{0008}'),
            Some('f') => Ok('\u{000c}'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('u') => self.unicode(),
            _ => Err("invalid client configuration".into()),
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..4 {
            let ch = self
                .next()
                .ok_or_else(|| "invalid client configuration".to_owned())?;
            value = value * 16
                + ch.to_digit(16)
                    .ok_or_else(|| "invalid client configuration".to_owned())?;
        }
        Ok(value)
    }

    fn unicode(&mut self) -> Result<char, String> {
        let first = self.hex4()?;
        if (0xd800..0xdc00).contains(&first) {
            if self.next() == Some('\\') && self.peek() == Some('u') {
                self.index += 1;
                let second = self.hex4()?;
                if (0xdc00..0xe000).contains(&second) {
                    let combined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                    return char::from_u32(combined)
                        .ok_or_else(|| "invalid client configuration".to_owned());
                }
                return Err("invalid client configuration".into());
            }
            return Err("invalid client configuration".into());
        }
        char::from_u32(first).ok_or_else(|| "invalid client configuration".to_owned())
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn file_text(value: FileValue, key: &str) -> Result<String, String> {
    match value {
        FileValue::Text(text) => Ok(text),
        FileValue::Number(_) => Err(format!("{key} must be a string")),
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn parse_client_file(text: &str) -> Result<ClientFile, String> {
    if text.len() > 32 * 1024 {
        return Err("client configuration is too large".into());
    }
    let mut parser = FileParser {
        chars: text.chars().collect(),
        index: 0,
    };
    parser.ws();
    parser.expect('{')?;
    let mut version: Option<FileValue> = None;
    let mut file = ClientFile {
        base: None,
        slug: None,
        anchor: None,
        fingerprint: None,
        account_anchor: None,
        account_fingerprint: None,
    };
    parser.ws();
    if parser.peek() == Some('}') {
        parser.index += 1;
    } else {
        loop {
            parser.ws();
            let key = parser.string()?;
            parser.ws();
            parser.expect(':')?;
            let value = parser.value()?;
            match key.as_str() {
                "version" => {
                    if version.replace(value).is_some() {
                        return Err("duplicate version field".into());
                    }
                }
                "baseUrl" => {
                    let text = file_text(value, "baseUrl")?;
                    if file.base.replace(text).is_some() {
                        return Err("duplicate baseUrl field".into());
                    }
                }
                "holdingSlug" => {
                    let text = file_text(value, "holdingSlug")?;
                    if file.slug.replace(text).is_some() {
                        return Err("duplicate holdingSlug field".into());
                    }
                }
                "trustAnchor" => {
                    let text = file_text(value, "trustAnchor")?;
                    if file.anchor.replace(text).is_some() {
                        return Err("duplicate trustAnchor field".into());
                    }
                }
                "trustAnchorFingerprint" => {
                    let text = file_text(value, "trustAnchorFingerprint")?;
                    if file.fingerprint.replace(text).is_some() {
                        return Err("duplicate trustAnchorFingerprint field".into());
                    }
                }
                "accountTrustAnchor" => {
                    let text = file_text(value, "accountTrustAnchor")?;
                    if file.account_anchor.replace(text).is_some() {
                        return Err("duplicate accountTrustAnchor field".into());
                    }
                }
                "accountTrustAnchorFingerprint" => {
                    let text = file_text(value, "accountTrustAnchorFingerprint")?;
                    if file.account_fingerprint.replace(text).is_some() {
                        return Err("duplicate accountTrustAnchorFingerprint field".into());
                    }
                }
                _ => return Err(format!("unknown field {key}")),
            }
            parser.ws();
            match parser.next() {
                Some(',') => continue,
                Some('}') => break,
                _ => return Err("invalid client configuration".into()),
            }
        }
    }
    parser.ws();
    if parser.index != parser.chars.len() {
        return Err("invalid client configuration".into());
    }
    match version {
        Some(FileValue::Number(raw)) if raw == "1" => {}
        Some(_) => return Err("client configuration version is unsupported".into()),
        None => return Err("client configuration version is required".into()),
    }
    Ok(file)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_client_file(path: &std::path::Path) -> Result<ClientFile, String> {
    use std::io::Read;
    if !path.is_absolute() {
        return Err("client configuration path must be absolute".into());
    }
    let unavailable = || "client configuration is unavailable".to_owned();
    let link = std::fs::symlink_metadata(path).map_err(|_| unavailable())?;
    if link.file_type().is_symlink() || !link.is_file() || link.len() > 32 * 1024 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if link.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(target_os = "linux")]
        options.custom_flags(131_072);
        #[cfg(any(
            target_os = "macos",
            target_os = "freebsd",
            target_os = "netbsd",
            target_os = "openbsd",
            target_os = "dragonfly"
        ))]
        options.custom_flags(256);
    }
    let file = options.open(path).map_err(|_| unavailable())?;
    let meta = file.metadata().map_err(|_| unavailable())?;
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return Err(unavailable());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err(unavailable());
        }
    }
    let mut text = String::new();
    file.take(32 * 1024 + 1)
        .read_to_string(&mut text)
        .map_err(|_| "invalid client configuration".to_owned())?;
    parse_client_file(&text)
}

fn context_from_env(
    company: Option<String>,
    assignment: Option<String>,
    revision: Option<String>,
    assignment_version: Option<String>,
    branch: Option<String>,
    department: Option<String>,
) -> Option<erpx_client::Context> {
    erpx_client::Context::new(
        company?,
        assignment?,
        revision?.parse().ok()?,
        assignment_version?.parse().ok()?,
        branch,
        department,
    )
}

fn live_context() -> Option<erpx_client::Context> {
    context_from_env(
        setting("ERPX_CONTEXT_COMPANY"),
        setting("ERPX_CONTEXT_ASSIGNMENT"),
        setting("ERPX_CONTEXT_REVISION"),
        setting("ERPX_CONTEXT_ASSIGNMENT_VERSION"),
        setting("ERPX_CONTEXT_BRANCH"),
        setting("ERPX_CONTEXT_DEPARTMENT"),
    )
}

fn held_context(held: Option<erpx_client::Context>) -> Option<erpx_client::Context> {
    held.or_else(live_context)
}

fn with_selector_header(
    mut headers: Vec<(String, String)>,
    held: Option<&erpx_client::Context>,
    stored: Option<String>,
) -> Vec<(String, String)> {
    let company = held
        .map(|context| context.company().to_owned())
        .or_else(|| stored.filter(|value| valid_company_selector(value)));
    if let Some(company) = company {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            headers.push(("x-erpx-requested-company".to_owned(), company));
        }
    }
    headers
}

fn held_for_selector(
    held: Option<erpx_client::Context>,
    confirmed: Option<&str>,
) -> Option<erpx_client::Context> {
    held.filter(|context| Some(context.company()) == confirmed)
}

fn live_inbox() -> (
    erpx_client::Inbox<erpx_client::HttpInbox<Live>>,
    Option<String>,
    String,
    Option<erpx_client::Context>,
) {
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let config = match live_config() {
        Ok(config) => config,
        Err(message) => {
            let http = erpx_client::HttpInbox::new(
                default_base(),
                String::new(),
                headers,
                blocked_transport(message.clone()),
            );
            let wrapped = erpx_client::Inbox::new(http);
            apply_company_selector(wrapped.work_context(), wrapped.session_expired(), false);
            return (wrapped, Some(message), String::new(), None);
        }
    };
    let slug = config.slug.clone();
    let transport = client_transport(config.fingerprint.clone());
    let mut http =
        erpx_client::HttpInbox::new(config.base.clone(), slug.clone(), headers, transport)
            .with_requested_company(stored_company_selector());
    if let Some(context) = live_context() {
        http = http.with_context(context);
    }
    let _ = http.bootstrap();
    let error = http.refresh().err().map(|error| error.to_string());
    let held = http.context().cloned();
    let mut wrapped = erpx_client::Inbox::new(http);
    load_preference(&mut wrapped);
    let denied = error.as_deref().is_some_and(is_denial_message)
        || wrapped.work_error().is_some_and(is_denial_message);
    apply_company_selector(wrapped.work_context(), wrapped.session_expired(), denied);
    (wrapped, error, slug, held)
}

#[derive(Clone)]
struct FinPort(Arc<dyn erpx_finance_product_ui::FinancePort>);

impl PartialEq for FinPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_finance_port(held: Option<erpx_client::Context>) -> FinPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_finance_product_ui::HttpFinancePort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    FinPort(Arc::new(http))
}

fn bootstrapped_finance_port<I: erpx_client::Transport, F: erpx_client::Transport>(
    mut inbox: erpx_client::HttpInbox<I>,
    finance: erpx_finance_product_ui::HttpFinancePort<F>,
    fallback: Option<erpx_client::Context>,
) -> erpx_finance_product_ui::HttpFinancePort<F> {
    let _ = inbox.bootstrap();
    let held = inbox.context().cloned().or(fallback);
    finance.with_shared_context(Arc::new(std::sync::Mutex::new(held)))
}

pub fn standalone_finance_port(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    fallback: Option<erpx_client::Context>,
) -> Arc<dyn erpx_finance_product_ui::FinancePort> {
    let inbox = erpx_client::HttpInbox::new(
        base.clone(),
        slug.clone(),
        headers.clone(),
        live_transport(),
    )
    .with_requested_company(stored_company_selector());
    let finance =
        erpx_finance_product_ui::HttpFinancePort::new(base, slug, headers, live_transport());
    Arc::new(bootstrapped_finance_port(inbox, finance, fallback))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FinanceScreen {
    Home,
    Invoices,
    Invoice,
    Journals,
    NewJournal,
    Journal,
    Bank,
    Payments,
    Payment,
    Refunds,
    Refund,
    Books,
    DueDrafts,
    BookAdjustments,
    Accruals,
    YearClosings,
    Periods,
    Engines,
    AssetPolicies,
    AccountingProfiles,
    App,
}

fn finance_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn finance_id_trims_and_rejects_empty() {
    assert_eq!(finance_id("  inv-1  "), Some("inv-1".to_owned()));
    assert_eq!(finance_id(""), None);
    assert_eq!(finance_id("   "), None);
}

#[component]
fn FinanceHomeView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::FinanceHome(port.0, slug)
}

#[component]
fn InvoiceListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::InvoiceList(port.0, slug)
}

#[component]
fn InvoiceRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::InvoiceRecord(port.0, slug, id)
}

#[component]
fn JournalListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::JournalList(port.0, slug)
}

#[component]
fn NewJournalView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::JournalCreate(port.0, slug)
}

#[component]
fn JournalRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::JournalRecord(port.0, slug, id)
}

#[component]
fn BankReconciliationView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BankReconciliation(port.0, slug)
}

#[component]
fn PaymentListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::PaymentList(port.0, slug)
}

#[component]
fn PaymentRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::PaymentRecord(port.0, slug, id)
}

#[component]
fn RefundListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::RefundList(port.0, slug)
}

#[component]
fn RefundRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::RefundRecord(port.0, slug, id)
}

#[component]
fn BookMappingsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BookMappings(port.0, slug)
}

#[component]
fn DueDraftsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::DueDrafts(port.0, slug)
}

#[component]
fn BookAdjustmentsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BookAdjustments(port.0, slug)
}

#[component]
fn AccrualsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Accruals(port.0, slug)
}

#[component]
fn YearClosingsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::YearClosings(port.0, slug)
}

#[component]
fn PeriodsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Periods(port.0, slug)
}

#[component]
fn EnginesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Engines(port.0, slug)
}

#[component]
fn AssetPoliciesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::AssetPolicies(port.0, slug)
}

#[component]
fn AccountingProfilesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::AccountingProfiles(port.0, slug)
}

#[component]
fn FinanceAppView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::FinanceApp(port.0, slug)
}

const FIN_IDS: [&str; 21] = [
    "fx-fin-0", "fx-fin-1", "fx-fin-2", "fx-fin-3", "fx-fin-4", "fx-fin-5", "fx-fin-6",
    "fx-fin-7", "fx-fin-8", "fx-fin-9", "fx-fin-10", "fx-fin-11", "fx-fin-12", "fx-fin-13",
    "fx-fin-14", "fx-fin-15", "fx-fin-16", "fx-fin-17", "fx-fin-18", "fx-fin-19", "fx-fin-20",
];

#[component]
fn FinancePanel(port: FinPort, slug: String, record: Option<FinanceRecord>) -> Element {
    let mut screen = use_signal(|| FinanceScreen::Home);
    let mut fin_focus = use_signal(|| 0usize);
    let mut invoice_text = use_signal(String::new);
    let mut invoice_id = use_signal(|| None::<String>);
    let mut journal_text = use_signal(String::new);
    let mut journal_id = use_signal(|| None::<String>);
    let mut payment_text = use_signal(String::new);
    let mut payment_id = use_signal(|| None::<String>);
    let mut refund_text = use_signal(String::new);
    let mut refund_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let invoice_value = invoice_text.read().clone();
    let journal_value = journal_text.read().clone();
    let payment_value = payment_text.read().clone();
    let refund_value = refund_text.read().clone();
    let invoice = invoice_id.read().clone();
    let journal = journal_id.read().clone();
    let payment = payment_id.read().clone();
    let refund = refund_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Finance",
            nav { class: "fx-tiles", aria_label: "Finance screens",
                onkeydown: move |evt| {
                    let key = evt.key();
                    let current = *fin_focus.read();
                    if let Some(i) = rove(current, FIN_IDS.len(), &key) {
                        evt.prevent_default();
                        fin_focus.set(i);
                        focus_id(FIN_IDS[i]);
                    }
                },
                button {
                    class: if now == FinanceScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Home { "true" } else { "false" },
                    id: FIN_IDS[0],
                    aria_label: "Open finance home",
                    onfocus: move |_| fin_focus.set(0),
                    onclick: move |_| screen.set(FinanceScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Invoices { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Invoices { "true" } else { "false" },
                    id: FIN_IDS[1],
                    aria_label: "Open invoices",
                    onfocus: move |_| fin_focus.set(1),
                    onclick: move |_| screen.set(FinanceScreen::Invoices),
                    span { class: "fx-tile-label", "Invoices" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Invoice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Invoice { "true" } else { "false" },
                    id: FIN_IDS[2],
                    aria_label: "Open invoice",
                    onfocus: move |_| fin_focus.set(2),
                    onclick: move |_| screen.set(FinanceScreen::Invoice),
                    span { class: "fx-tile-label", "Invoice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Journals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Journals { "true" } else { "false" },
                    id: FIN_IDS[3],
                    aria_label: "Open journals",
                    onfocus: move |_| fin_focus.set(3),
                    onclick: move |_| screen.set(FinanceScreen::Journals),
                    span { class: "fx-tile-label", "Journals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::NewJournal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::NewJournal { "true" } else { "false" },
                    id: FIN_IDS[4],
                    aria_label: "Open new journal",
                    onfocus: move |_| fin_focus.set(4),
                    onclick: move |_| screen.set(FinanceScreen::NewJournal),
                    span { class: "fx-tile-label", "New journal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Journal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Journal { "true" } else { "false" },
                    id: FIN_IDS[5],
                    aria_label: "Open journal",
                    onfocus: move |_| fin_focus.set(5),
                    onclick: move |_| screen.set(FinanceScreen::Journal),
                    span { class: "fx-tile-label", "Journal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Bank { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Bank { "true" } else { "false" },
                    id: FIN_IDS[6],
                    aria_label: "Open bank reconciliation",
                    onfocus: move |_| fin_focus.set(6),
                    onclick: move |_| screen.set(FinanceScreen::Bank),
                    span { class: "fx-tile-label", "Bank reconciliation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Payments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Payments { "true" } else { "false" },
                    id: FIN_IDS[7],
                    aria_label: "Open payments",
                    onfocus: move |_| fin_focus.set(7),
                    onclick: move |_| screen.set(FinanceScreen::Payments),
                    span { class: "fx-tile-label", "Payments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Payment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Payment { "true" } else { "false" },
                    id: FIN_IDS[8],
                    aria_label: "Open payment",
                    onfocus: move |_| fin_focus.set(8),
                    onclick: move |_| screen.set(FinanceScreen::Payment),
                    span { class: "fx-tile-label", "Payment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Refunds { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Refunds { "true" } else { "false" },
                    id: FIN_IDS[9],
                    aria_label: "Open refunds",
                    onfocus: move |_| fin_focus.set(9),
                    onclick: move |_| screen.set(FinanceScreen::Refunds),
                    span { class: "fx-tile-label", "Refunds" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Refund { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Refund { "true" } else { "false" },
                    id: FIN_IDS[10],
                    aria_label: "Open refund",
                    onfocus: move |_| fin_focus.set(10),
                    onclick: move |_| screen.set(FinanceScreen::Refund),
                    span { class: "fx-tile-label", "Refund" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Books { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Books { "true" } else { "false" },
                    id: FIN_IDS[11],
                    aria_label: "Open books",
                    onfocus: move |_| fin_focus.set(11),
                    onclick: move |_| screen.set(FinanceScreen::Books),
                    span { class: "fx-tile-label", "Books" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::DueDrafts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::DueDrafts { "true" } else { "false" },
                    id: FIN_IDS[12],
                    aria_label: "Open due drafts",
                    onfocus: move |_| fin_focus.set(12),
                    onclick: move |_| screen.set(FinanceScreen::DueDrafts),
                    span { class: "fx-tile-label", "Due drafts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::BookAdjustments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::BookAdjustments { "true" } else { "false" },
                    id: FIN_IDS[13],
                    aria_label: "Open book adjustments",
                    onfocus: move |_| fin_focus.set(13),
                    onclick: move |_| screen.set(FinanceScreen::BookAdjustments),
                    span { class: "fx-tile-label", "Book adjustments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Accruals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Accruals { "true" } else { "false" },
                    id: FIN_IDS[14],
                    aria_label: "Open accruals",
                    onfocus: move |_| fin_focus.set(14),
                    onclick: move |_| screen.set(FinanceScreen::Accruals),
                    span { class: "fx-tile-label", "Accruals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::YearClosings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::YearClosings { "true" } else { "false" },
                    id: FIN_IDS[15],
                    aria_label: "Open fiscal closings",
                    onfocus: move |_| fin_focus.set(15),
                    onclick: move |_| screen.set(FinanceScreen::YearClosings),
                    span { class: "fx-tile-label", "Fiscal closings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Periods { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Periods { "true" } else { "false" },
                    id: FIN_IDS[16],
                    aria_label: "Open periods",
                    onfocus: move |_| fin_focus.set(16),
                    onclick: move |_| screen.set(FinanceScreen::Periods),
                    span { class: "fx-tile-label", "Periods" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::Engines { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Engines { "true" } else { "false" },
                    id: FIN_IDS[17],
                    aria_label: "Open calculations",
                    onfocus: move |_| fin_focus.set(17),
                    onclick: move |_| screen.set(FinanceScreen::Engines),
                    span { class: "fx-tile-label", "Calculations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::AssetPolicies { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::AssetPolicies { "true" } else { "false" },
                    id: FIN_IDS[18],
                    aria_label: "Open asset policies",
                    onfocus: move |_| fin_focus.set(18),
                    onclick: move |_| screen.set(FinanceScreen::AssetPolicies),
                    span { class: "fx-tile-label", "Asset policies" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::AccountingProfiles { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::AccountingProfiles { "true" } else { "false" },
                    id: FIN_IDS[19],
                    aria_label: "Open accounting profiles",
                    onfocus: move |_| fin_focus.set(19),
                    onclick: move |_| screen.set(FinanceScreen::AccountingProfiles),
                    span { class: "fx-tile-label", "Accounting profiles" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == FinanceScreen::App { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::App { "true" } else { "false" },
                    id: FIN_IDS[20],
                    aria_label: "Open finance app",
                    onfocus: move |_| fin_focus.set(20),
                    onclick: move |_| screen.set(FinanceScreen::App),
                    span { class: "fx-tile-label", "Finance app" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                FinanceScreen::Home => rsx! {
                    FinanceHomeView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Invoices => rsx! {
                    InvoiceListView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Invoice => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{invoice_value}",
                            placeholder: "Invoice number or ID",
                            aria_label: "Invoice number or ID",
                            oninput: move |evt| invoice_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: finance_id(&invoice_value).is_none(),
                            onclick: move |_| invoice_id.set(finance_id(&invoice_text.read())),
                            "Open invoice"
                        }
                    }
                    if let Some(id) = &invoice {
                        div { key: "{id}",
                            InvoiceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an invoice number or ID to open the invoice." }
                    }
                },
                FinanceScreen::Journals => rsx! {
                    JournalListView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::NewJournal => rsx! {
                    NewJournalView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Journal => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{journal_value}",
                            placeholder: "Journal number or ID",
                            aria_label: "Journal number or ID",
                            oninput: move |evt| journal_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: finance_id(&journal_value).is_none(),
                            onclick: move |_| journal_id.set(finance_id(&journal_text.read())),
                            "Open journal"
                        }
                    }
                    if let Some(id) = &journal {
                        div { key: "{id}",
                            JournalRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a journal number or ID to open the journal." }
                    }
                },
                FinanceScreen::Bank => rsx! {
                    BankReconciliationView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Payments => rsx! {
                    PaymentListView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Payment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{payment_value}",
                            placeholder: "Payment number or ID",
                            aria_label: "Payment number or ID",
                            oninput: move |evt| payment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: finance_id(&payment_value).is_none(),
                            onclick: move |_| payment_id.set(finance_id(&payment_text.read())),
                            "Open payment"
                        }
                    }
                    if let Some(id) = &payment {
                        div { key: "{id}",
                            PaymentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payment number or ID to open the payment." }
                    }
                },
                FinanceScreen::Refunds => rsx! {
                    RefundListView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Refund => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{refund_value}",
                            placeholder: "Refund number or ID",
                            aria_label: "Refund number or ID",
                            oninput: move |evt| refund_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: finance_id(&refund_value).is_none(),
                            onclick: move |_| refund_id.set(finance_id(&refund_text.read())),
                            "Open refund"
                        }
                    }
                    if let Some(id) = &refund {
                        div { key: "{id}",
                            RefundRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a refund number or ID to open the refund." }
                    }
                },
                FinanceScreen::Books => rsx! {
                    BookMappingsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::DueDrafts => rsx! {
                    DueDraftsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::BookAdjustments => rsx! {
                    BookAdjustmentsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Accruals => rsx! {
                    AccrualsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::YearClosings => rsx! {
                    YearClosingsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Periods => rsx! {
                    PeriodsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Engines => rsx! {
                    EnginesView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::AssetPolicies => rsx! {
                    AssetPoliciesView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::AccountingProfiles => rsx! {
                    AccountingProfilesView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::App => rsx! {
                    FinanceAppView { port: port.clone(), slug: slug.clone() }
                },
            }
            match &record {
                Some(FinanceRecord::Invoice(id)) if !(now == FinanceScreen::Invoice && invoice.as_ref() == Some(id)) => rsx! {
                    InvoiceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Journal(id)) if !(now == FinanceScreen::Journal && journal.as_ref() == Some(id)) => rsx! {
                    JournalRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Payment(id)) if !(now == FinanceScreen::Payment && payment.as_ref() == Some(id)) => rsx! {
                    PaymentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Refund(id)) if !(now == FinanceScreen::Refund && refund.as_ref() == Some(id)) => rsx! {
                    RefundRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                _ => rsx! {},
            }
        }
    }
}

#[derive(Clone)]
struct SalesPort(Arc<dyn erpx_sales_product_ui::SalesPort>);

impl PartialEq for SalesPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_sales_port(held: Option<erpx_client::Context>) -> SalesPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_sales_product_ui::HttpSalesPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    SalesPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SalesScreen {
    Home,
    Quotes,
    Quote,
    Orders,
    Order,
    Pricing,
    Price,
    Services,
    Followups,
    Followup,
    Today,
    Pipeline,
    Reports,
    Notes,
    Posting,
    Notifications,
    Notification,
    InitialStock,
    InitialStockRecord,
    Customers,
    Returns,
    Settlement,
}

fn sales_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn sales_id_trims_and_rejects_empty() {
    assert_eq!(sales_id("  QT-1  "), Some("QT-1".to_owned()));
    assert_eq!(sales_id(""), None);
    assert_eq!(sales_id("   "), None);
}

#[component]
fn SalesHomeView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesHome(port.0, slug)
}

#[component]
fn QuoteListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::QuoteList(port.0, slug)
}

#[component]
fn QuoteRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::QuoteRecord(port.0, slug, id)
}

#[component]
fn OrderListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::OrderList(port.0, slug)
}

#[component]
fn OrderRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::OrderRecord(port.0, slug, id)
}

#[component]
fn PricingListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::PricingList(port.0, slug)
}

#[component]
fn PricingRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::PricingRecord(port.0, slug, id)
}

#[component]
fn ServiceCatalogueView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::ServiceCatalogue(port.0, slug)
}

#[component]
fn FollowupListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::FollowupList(port.0, slug)
}

#[component]
fn FollowupRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::FollowupRecord(port.0, slug, id)
}

#[component]
fn SalesTodayView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesToday(port.0, slug)
}

#[component]
fn SalesPipelineView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesPipeline(port.0, slug)
}

#[component]
fn SalesReportsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesReports(port.0, slug)
}

#[component]
fn DocumentNotesView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::DocumentNotes(port.0, slug, id)
}

#[component]
fn PostingSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::PostingSettings(port.0, slug)
}

#[component]
fn NotificationSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::NotificationSettings(port.0, slug)
}

#[component]
fn NotificationRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::NotificationRecord(port.0, slug, id)
}

#[component]
fn InitialStockSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::InitialStockSettings(port.0, slug)
}

#[component]
fn InitialStockRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
fn SalesCustomersView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesCustomers(port.0, slug)
}

#[component]
fn SalesReturnsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesReturns(port.0, slug)
}

#[component]
fn InvoiceSettlementView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::InvoiceSettlement(port.0, slug)
}

#[component]
fn SalesPanel(port: SalesPort, slug: String) -> Element {
    let mut screen = use_signal(|| SalesScreen::Home);
    let mut quote_text = use_signal(String::new);
    let mut quote_id = use_signal(|| None::<String>);
    let mut order_text = use_signal(String::new);
    let mut order_id = use_signal(|| None::<String>);
    let mut price_text = use_signal(String::new);
    let mut price_id = use_signal(|| None::<String>);
    let mut followup_text = use_signal(String::new);
    let mut followup_id = use_signal(|| None::<String>);
    let mut notes_text = use_signal(String::new);
    let mut notes_id = use_signal(|| None::<String>);
    let mut notification_text = use_signal(String::new);
    let mut notification_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let quote_value = quote_text.read().clone();
    let order_value = order_text.read().clone();
    let price_value = price_text.read().clone();
    let followup_value = followup_text.read().clone();
    let notes_value = notes_text.read().clone();
    let notification_value = notification_text.read().clone();
    let stock_value = stock_text.read().clone();
    let quote = quote_id.read().clone();
    let order = order_id.read().clone();
    let price = price_id.read().clone();
    let followup = followup_id.read().clone();
    let notes = notes_id.read().clone();
    let notification = notification_id.read().clone();
    let stock = stock_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Sales",
            nav { class: "fx-tiles", aria_label: "Sales screens",
                button {
                    class: if now == SalesScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Home { "true" } else { "false" },
                    aria_label: "Open sales home",
                    onclick: move |_| screen.set(SalesScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Quotes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Quotes { "true" } else { "false" },
                    aria_label: "Open quotations",
                    onclick: move |_| screen.set(SalesScreen::Quotes),
                    span { class: "fx-tile-label", "Quotations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Quote { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Quote { "true" } else { "false" },
                    aria_label: "Open quotation",
                    onclick: move |_| screen.set(SalesScreen::Quote),
                    span { class: "fx-tile-label", "Quotation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Orders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Orders { "true" } else { "false" },
                    aria_label: "Open sales orders",
                    onclick: move |_| screen.set(SalesScreen::Orders),
                    span { class: "fx-tile-label", "Sales orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Order { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Order { "true" } else { "false" },
                    aria_label: "Open sales order",
                    onclick: move |_| screen.set(SalesScreen::Order),
                    span { class: "fx-tile-label", "Sales order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Pricing { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Pricing { "true" } else { "false" },
                    aria_label: "Open pricing",
                    onclick: move |_| screen.set(SalesScreen::Pricing),
                    span { class: "fx-tile-label", "Pricing" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Price { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Price { "true" } else { "false" },
                    aria_label: "Open price list",
                    onclick: move |_| screen.set(SalesScreen::Price),
                    span { class: "fx-tile-label", "Price list" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Services { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Services { "true" } else { "false" },
                    aria_label: "Open services",
                    onclick: move |_| screen.set(SalesScreen::Services),
                    span { class: "fx-tile-label", "Services" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Followups { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Followups { "true" } else { "false" },
                    aria_label: "Open follow-ups",
                    onclick: move |_| screen.set(SalesScreen::Followups),
                    span { class: "fx-tile-label", "Follow-ups" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Followup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Followup { "true" } else { "false" },
                    aria_label: "Open follow-up",
                    onclick: move |_| screen.set(SalesScreen::Followup),
                    span { class: "fx-tile-label", "Follow-up" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Today { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Today { "true" } else { "false" },
                    aria_label: "Open sales today",
                    onclick: move |_| screen.set(SalesScreen::Today),
                    span { class: "fx-tile-label", "Today" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Pipeline { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Pipeline { "true" } else { "false" },
                    aria_label: "Open sales pipeline",
                    onclick: move |_| screen.set(SalesScreen::Pipeline),
                    span { class: "fx-tile-label", "Pipeline" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Reports { "true" } else { "false" },
                    aria_label: "Open sales reports",
                    onclick: move |_| screen.set(SalesScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Notes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notes { "true" } else { "false" },
                    aria_label: "Open document notes",
                    onclick: move |_| screen.set(SalesScreen::Notes),
                    span { class: "fx-tile-label", "Document notes" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Posting { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Posting { "true" } else { "false" },
                    aria_label: "Open posting settings",
                    onclick: move |_| screen.set(SalesScreen::Posting),
                    span { class: "fx-tile-label", "Posting settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open customer delivery notifications",
                    onclick: move |_| screen.set(SalesScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Notification { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notification { "true" } else { "false" },
                    aria_label: "Open customer notification",
                    onclick: move |_| screen.set(SalesScreen::Notification),
                    span { class: "fx-tile-label", "Notification" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock settings",
                    onclick: move |_| screen.set(SalesScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock count",
                    onclick: move |_| screen.set(SalesScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Customers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Customers { "true" } else { "false" },
                    aria_label: "Open customers",
                    onclick: move |_| screen.set(SalesScreen::Customers),
                    span { class: "fx-tile-label", "Customers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Returns { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Returns { "true" } else { "false" },
                    aria_label: "Open returns",
                    onclick: move |_| screen.set(SalesScreen::Returns),
                    span { class: "fx-tile-label", "Returns" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SalesScreen::Settlement { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Settlement { "true" } else { "false" },
                    aria_label: "Open invoice settlement",
                    onclick: move |_| screen.set(SalesScreen::Settlement),
                    span { class: "fx-tile-label", "Invoice settlement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                SalesScreen::Home => rsx! {
                    SalesHomeView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Quotes => rsx! {
                    QuoteListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Quote => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{quote_value}",
                            placeholder: "Quotation number or ID",
                            aria_label: "Quotation number or ID",
                            oninput: move |evt| quote_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&quote_value).is_none(),
                            onclick: move |_| quote_id.set(sales_id(&quote_text.read())),
                            "Open quotation"
                        }
                    }
                    if let Some(id) = &quote {
                        div { key: "{id}",
                            QuoteRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a quotation number or ID to open the quotation." }
                    }
                },
                SalesScreen::Orders => rsx! {
                    OrderListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Order => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{order_value}",
                            placeholder: "Sales order number or ID",
                            aria_label: "Sales order number or ID",
                            oninput: move |evt| order_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&order_value).is_none(),
                            onclick: move |_| order_id.set(sales_id(&order_text.read())),
                            "Open sales order"
                        }
                    }
                    if let Some(id) = &order {
                        div { key: "{id}",
                            OrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sales order number or ID to open the sales order." }
                    }
                },
                SalesScreen::Pricing => rsx! {
                    PricingListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Price => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{price_value}",
                            placeholder: "Price list number or ID",
                            aria_label: "Price list number or ID",
                            oninput: move |evt| price_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&price_value).is_none(),
                            onclick: move |_| price_id.set(sales_id(&price_text.read())),
                            "Open price list"
                        }
                    }
                    if let Some(id) = &price {
                        div { key: "{id}",
                            PricingRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a price list number or ID to open the price list." }
                    }
                },
                SalesScreen::Services => rsx! {
                    ServiceCatalogueView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Followups => rsx! {
                    FollowupListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Followup => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{followup_value}",
                            placeholder: "Follow-up number or ID",
                            aria_label: "Follow-up number or ID",
                            oninput: move |evt| followup_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&followup_value).is_none(),
                            onclick: move |_| followup_id.set(sales_id(&followup_text.read())),
                            "Open follow-up"
                        }
                    }
                    if let Some(id) = &followup {
                        div { key: "{id}",
                            FollowupRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a follow-up number or ID to open the follow-up." }
                    }
                },
                SalesScreen::Today => rsx! {
                    SalesTodayView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Pipeline => rsx! {
                    SalesPipelineView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Reports => rsx! {
                    SalesReportsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notes => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notes_value}",
                            placeholder: "Sales order number or ID",
                            aria_label: "Sales order number or ID",
                            oninput: move |evt| notes_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&notes_value).is_none(),
                            onclick: move |_| notes_id.set(sales_id(&notes_text.read())),
                            "Open document notes"
                        }
                    }
                    if let Some(id) = &notes {
                        div { key: "{id}",
                            DocumentNotesView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sales order number or ID to open the document notes." }
                    }
                },
                SalesScreen::Posting => rsx! {
                    PostingSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notifications => rsx! {
                    NotificationSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notification => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notification_value}",
                            placeholder: "Notification number or ID",
                            aria_label: "Notification number or ID",
                            oninput: move |evt| notification_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&notification_value).is_none(),
                            onclick: move |_| notification_id.set(sales_id(&notification_text.read())),
                            "Open notification"
                        }
                    }
                    if let Some(id) = &notification {
                        div { key: "{id}",
                            NotificationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a notification number or ID to open the notification." }
                    }
                },
                SalesScreen::InitialStock => rsx! {
                    InitialStockSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock number or ID",
                            aria_label: "Initial stock number or ID",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(sales_id(&stock_text.read())),
                            "Open initial stock count"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            InitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock number or ID to open the initial stock count." }
                    }
                },
                SalesScreen::Customers => rsx! {
                    SalesCustomersView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Returns => rsx! {
                    SalesReturnsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Settlement => rsx! {
                    InvoiceSettlementView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct AssetPort(Arc<dyn erpx_assets_product_ui::AssetsPort>);

impl PartialEq for AssetPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_assets_port(held: Option<erpx_client::Context>) -> AssetPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_assets_product_ui::HttpAssetsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    AssetPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetsScreen {
    Home,
    Assets,
    Asset,
    WorkOrders,
    WorkOrder,
    Plans,
    Plan,
    FinancialAssets,
    FinancialAsset,
    App,
}

fn assets_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn assets_id_trims_and_rejects_empty() {
    assert_eq!(assets_id("  a1  "), Some("a1".to_owned()));
    assert_eq!(assets_id(""), None);
    assert_eq!(assets_id("   "), None);
}

#[component]
fn AssetsHomeView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::AssetsHome(port.0, slug)
}

#[component]
fn AssetListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::AssetList(port.0, slug)
}

#[component]
fn AssetRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::AssetRecord(port.0, slug, id)
}

#[component]
fn WorkListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::WorkList(port.0, slug)
}

#[component]
fn WorkRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::WorkRecord(port.0, slug, id)
}

#[component]
fn PlanListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::PlanList(port.0, slug)
}

#[component]
fn PlanRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::PlanRecord(port.0, slug, id)
}

#[component]
fn FinancialListView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::FinancialList(port.0, slug)
}

#[component]
fn FinancialRecordView(port: AssetPort, slug: String, id: String) -> Element {
    erpx_assets_product_ui::FinancialRecord(port.0, slug, id)
}

#[component]
fn AssetsAppView(port: AssetPort, slug: String) -> Element {
    erpx_assets_product_ui::AssetsStandalone(port.0, slug)
}

#[component]
fn AssetsPanel(port: AssetPort, slug: String) -> Element {
    let mut screen = use_signal(|| AssetsScreen::Home);
    let mut asset_text = use_signal(String::new);
    let mut asset_pick = use_signal(|| None::<String>);
    let mut work_text = use_signal(String::new);
    let mut work_pick = use_signal(|| None::<String>);
    let mut plan_text = use_signal(String::new);
    let mut plan_pick = use_signal(|| None::<String>);
    let mut finance_text = use_signal(String::new);
    let mut finance_pick = use_signal(|| None::<String>);
    let now = *screen.read();
    let asset_value = asset_text.read().clone();
    let work_value = work_text.read().clone();
    let plan_value = plan_text.read().clone();
    let finance_value = finance_text.read().clone();
    let asset = asset_pick.read().clone();
    let work = work_pick.read().clone();
    let plan = plan_pick.read().clone();
    let finance = finance_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Assets",
            nav { class: "fx-tiles", aria_label: "Assets screens",
                button {
                    class: if now == AssetsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Home { "true" } else { "false" },
                    aria_label: "Open assets home",
                    onclick: move |_| screen.set(AssetsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::Assets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Assets { "true" } else { "false" },
                    aria_label: "Open assets",
                    onclick: move |_| screen.set(AssetsScreen::Assets),
                    span { class: "fx-tile-label", "Assets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::Asset { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Asset { "true" } else { "false" },
                    aria_label: "Open asset",
                    onclick: move |_| screen.set(AssetsScreen::Asset),
                    span { class: "fx-tile-label", "Asset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::WorkOrders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::WorkOrders { "true" } else { "false" },
                    aria_label: "Open work orders",
                    onclick: move |_| screen.set(AssetsScreen::WorkOrders),
                    span { class: "fx-tile-label", "Work orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::WorkOrder { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::WorkOrder { "true" } else { "false" },
                    aria_label: "Open work order",
                    onclick: move |_| screen.set(AssetsScreen::WorkOrder),
                    span { class: "fx-tile-label", "Work order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::Plans { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Plans { "true" } else { "false" },
                    aria_label: "Open preventive plans",
                    onclick: move |_| screen.set(AssetsScreen::Plans),
                    span { class: "fx-tile-label", "Preventive plans" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::Plan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::Plan { "true" } else { "false" },
                    aria_label: "Open preventive plan",
                    onclick: move |_| screen.set(AssetsScreen::Plan),
                    span { class: "fx-tile-label", "Preventive plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::FinancialAssets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::FinancialAssets { "true" } else { "false" },
                    aria_label: "Open financial assets",
                    onclick: move |_| screen.set(AssetsScreen::FinancialAssets),
                    span { class: "fx-tile-label", "Financial assets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::FinancialAsset { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::FinancialAsset { "true" } else { "false" },
                    aria_label: "Open financial asset",
                    onclick: move |_| screen.set(AssetsScreen::FinancialAsset),
                    span { class: "fx-tile-label", "Financial asset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AssetsScreen::App { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AssetsScreen::App { "true" } else { "false" },
                    aria_label: "Open assets app",
                    onclick: move |_| screen.set(AssetsScreen::App),
                    span { class: "fx-tile-label", "Assets app" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                AssetsScreen::Home => rsx! {
                    AssetsHomeView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::Assets => rsx! {
                    AssetListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::Asset => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{asset_value}",
                            placeholder: "Asset ID",
                            aria_label: "Asset ID",
                            oninput: move |evt| asset_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&asset_value).is_none(),
                            onclick: move |_| asset_pick.set(assets_id(&asset_text.read())),
                            "Open asset"
                        }
                    }
                    if let Some(id) = &asset {
                        div { key: "{id}",
                            AssetRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an asset ID to open the asset." }
                    }
                },
                AssetsScreen::WorkOrders => rsx! {
                    WorkListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::WorkOrder => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{work_value}",
                            placeholder: "Work ID",
                            aria_label: "Work ID",
                            oninput: move |evt| work_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&work_value).is_none(),
                            onclick: move |_| work_pick.set(assets_id(&work_text.read())),
                            "Open work order"
                        }
                    }
                    if let Some(id) = &work {
                        div { key: "{id}",
                            WorkRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work ID to open the work order." }
                    }
                },
                AssetsScreen::Plans => rsx! {
                    PlanListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::Plan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{plan_value}",
                            placeholder: "Plan ID",
                            aria_label: "Plan ID",
                            oninput: move |evt| plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&plan_value).is_none(),
                            onclick: move |_| plan_pick.set(assets_id(&plan_text.read())),
                            "Open preventive plan"
                        }
                    }
                    if let Some(id) = &plan {
                        div { key: "{id}",
                            PlanRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a plan ID to open the preventive plan." }
                    }
                },
                AssetsScreen::FinancialAssets => rsx! {
                    FinancialListView { port: port.clone(), slug: slug.clone() }
                },
                AssetsScreen::FinancialAsset => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{finance_value}",
                            placeholder: "Financial asset ID",
                            aria_label: "Financial asset ID",
                            oninput: move |evt| finance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: assets_id(&finance_value).is_none(),
                            onclick: move |_| finance_pick.set(assets_id(&finance_text.read())),
                            "Open financial asset"
                        }
                    }
                    if let Some(id) = &finance {
                        div { key: "{id}",
                            FinancialRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a financial asset ID to open the financial asset." }
                    }
                },
                AssetsScreen::App => rsx! {
                    AssetsAppView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct PosPort(Arc<dyn erpx_pos_product_ui::PosPort>);

impl PartialEq for PosPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_pos_port(held: Option<erpx_client::Context>) -> PosPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_pos_product_ui::HttpPosPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(pos_context(context));
    }
    PosPort(Arc::new(http))
}

fn pos_context(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("pos").with_destination("pos");
    match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => context.with_proof(cookie),
        None => context,
    }
}

#[cfg(test)]
#[test]
fn live_pos_context_carries_pos_stamp() {
    let context = erpx_client::Context::new("co-acme", "as-7", 42, 3, None, None).expect("context");
    let context = pos_context(context);
    assert_eq!(context.module(), Some("pos"));
    assert_eq!(context.destination(), Some("pos"));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PosScreen {
    Home,
    Sales,
    Ticket,
    Shifts,
    SaleRecord,
    ShiftRecord,
    Kitchen,
    History,
    DayClose,
    Settings,
    DayReport,
    InitialStock,
    InitialStockRecord,
    RoomCharges,
    ProviderPayments,
    Receipt,
    PendingTransfers,
    Readiness,
    Startup,
}

fn pos_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn pos_id_trims_and_rejects_empty() {
    assert_eq!(pos_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(pos_id(""), None);
    assert_eq!(pos_id("   "), None);
}

#[component]
fn PosHomeView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosHome(port.0, slug)
}

#[component]
fn PosSaleListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::SaleList(port.0, slug)
}

#[component]
fn PosTicketView(port: PosPort, id: String) -> Element {
    erpx_pos_product_ui::CashTicket(port.0, id)
}

#[component]
fn PosShiftListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::ShiftList(port.0, slug)
}

#[component]
fn PosSaleRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::SaleRecord(port.0, slug, id)
}

#[component]
fn PosShiftRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::ShiftRecord(port.0, slug, id)
}

#[component]
fn PosKitchenListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::KitchenList(port.0, slug)
}

#[component]
fn PosHistoryListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::HistoryList(port.0, slug)
}

#[component]
fn PosDayCloseListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::DayCloseList(port.0, slug)
}

#[component]
fn PosSettingsListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::SettingsList(port.0, slug)
}

#[component]
fn PosDayReportRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::DayReportRecord(port.0, slug, id, String::new())
}

#[component]
fn PosInitialStockListView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::InitialStockList(port.0, slug)
}

#[component]
fn PosInitialStockRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
fn PosRoomChargeReviewsView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::RoomChargeReviews(port.0, slug)
}

#[component]
fn PosProviderPaymentsView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::ProviderPayments(port.0, slug)
}

#[component]
fn PosReceiptRecordView(port: PosPort, slug: String, id: String) -> Element {
    erpx_pos_product_ui::ReceiptRecord(port.0, slug, id)
}

#[component]
fn PosPendingTransfersView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PendingTransfers(port.0, slug)
}

#[component]
fn PosReadinessView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosReadiness(port.0, slug)
}

#[component]
fn PosStartupView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosStartup(port.0, slug)
}

#[component]
fn PosPackageNoticeView(port: PosPort, slug: String) -> Element {
    erpx_pos_product_ui::PosPackageNotice(port.0, slug)
}

#[component]
fn PosPanel(port: PosPort, slug: String) -> Element {
    let mut screen = use_signal(|| PosScreen::Home);
    let mut sale_text = use_signal(String::new);
    let mut sale_id = use_signal(|| None::<String>);
    let mut shift_text = use_signal(String::new);
    let mut shift_id = use_signal(|| None::<String>);
    let mut day_text = use_signal(String::new);
    let mut day_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let sale_value = sale_text.read().clone();
    let shift_value = shift_text.read().clone();
    let day_value = day_text.read().clone();
    let stock_value = stock_text.read().clone();
    let sale = sale_id.read().clone();
    let shift = shift_id.read().clone();
    let day = day_id.read().clone();
    let stock = stock_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Point of sale",
            PosPackageNoticeView { port: port.clone(), slug: slug.clone() }
            nav { class: "fx-tiles", aria_label: "Point of sale screens",
                button {
                    class: if now == PosScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Home { "true" } else { "false" },
                    aria_label: "Open point of sale home",
                    onclick: move |_| screen.set(PosScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Sales { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Sales { "true" } else { "false" },
                    aria_label: "Open sales",
                    onclick: move |_| screen.set(PosScreen::Sales),
                    span { class: "fx-tile-label", "Sales" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open cash ticket",
                    onclick: move |_| screen.set(PosScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Shifts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Shifts { "true" } else { "false" },
                    aria_label: "Open shifts",
                    onclick: move |_| screen.set(PosScreen::Shifts),
                    span { class: "fx-tile-label", "Shifts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::SaleRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::SaleRecord { "true" } else { "false" },
                    aria_label: "Open sale record",
                    onclick: move |_| screen.set(PosScreen::SaleRecord),
                    span { class: "fx-tile-label", "Sale record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::ShiftRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::ShiftRecord { "true" } else { "false" },
                    aria_label: "Open shift record",
                    onclick: move |_| screen.set(PosScreen::ShiftRecord),
                    span { class: "fx-tile-label", "Shift record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Kitchen { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Kitchen { "true" } else { "false" },
                    aria_label: "Open kitchen",
                    onclick: move |_| screen.set(PosScreen::Kitchen),
                    span { class: "fx-tile-label", "Kitchen" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::History { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::History { "true" } else { "false" },
                    aria_label: "Open history",
                    onclick: move |_| screen.set(PosScreen::History),
                    span { class: "fx-tile-label", "History" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::DayClose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::DayClose { "true" } else { "false" },
                    aria_label: "Open day close",
                    onclick: move |_| screen.set(PosScreen::DayClose),
                    span { class: "fx-tile-label", "Day close" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Settings { "true" } else { "false" },
                    aria_label: "Open settings",
                    onclick: move |_| screen.set(PosScreen::Settings),
                    span { class: "fx-tile-label", "Settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::DayReport { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::DayReport { "true" } else { "false" },
                    aria_label: "Open day report",
                    onclick: move |_| screen.set(PosScreen::DayReport),
                    span { class: "fx-tile-label", "Day report" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock",
                    onclick: move |_| screen.set(PosScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock record",
                    onclick: move |_| screen.set(PosScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::RoomCharges { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::RoomCharges { "true" } else { "false" },
                    aria_label: "Open room charges",
                    onclick: move |_| screen.set(PosScreen::RoomCharges),
                    span { class: "fx-tile-label", "Room charges" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::ProviderPayments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::ProviderPayments { "true" } else { "false" },
                    aria_label: "Open provider payments",
                    onclick: move |_| screen.set(PosScreen::ProviderPayments),
                    span { class: "fx-tile-label", "Provider payments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Receipt { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Receipt { "true" } else { "false" },
                    aria_label: "Open receipt",
                    onclick: move |_| screen.set(PosScreen::Receipt),
                    span { class: "fx-tile-label", "Receipt" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::PendingTransfers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::PendingTransfers { "true" } else { "false" },
                    aria_label: "Open pending transfers",
                    onclick: move |_| screen.set(PosScreen::PendingTransfers),
                    span { class: "fx-tile-label", "Pending transfers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Readiness { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Readiness { "true" } else { "false" },
                    aria_label: "Open readiness",
                    onclick: move |_| screen.set(PosScreen::Readiness),
                    span { class: "fx-tile-label", "Readiness" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PosScreen::Startup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PosScreen::Startup { "true" } else { "false" },
                    aria_label: "Open startup",
                    onclick: move |_| screen.set(PosScreen::Startup),
                    span { class: "fx-tile-label", "Startup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                PosScreen::Home => rsx! {
                    PosHomeView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Sales => rsx! {
                    PosSaleListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosTicketView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the ticket." }
                    }
                },
                PosScreen::Shifts => rsx! {
                    PosShiftListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::SaleRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open sale record"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosSaleRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the sale record." }
                    }
                },
                PosScreen::ShiftRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{shift_value}",
                            placeholder: "Shift id",
                            aria_label: "Shift id",
                            oninput: move |evt| shift_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&shift_value).is_none(),
                            onclick: move |_| shift_id.set(pos_id(&shift_text.read())),
                            "Open shift record"
                        }
                    }
                    if let Some(id) = &shift {
                        div { key: "{id}",
                            PosShiftRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a shift id to open the shift record." }
                    }
                },
                PosScreen::Kitchen => rsx! {
                    PosKitchenListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::History => rsx! {
                    PosHistoryListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::DayClose => rsx! {
                    PosDayCloseListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Settings => rsx! {
                    PosSettingsListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::DayReport => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{day_value}",
                            placeholder: "Day close id",
                            aria_label: "Day close id",
                            oninput: move |evt| day_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&day_value).is_none(),
                            onclick: move |_| day_id.set(pos_id(&day_text.read())),
                            "Open day report"
                        }
                    }
                    if let Some(id) = &day {
                        div { key: "{id}",
                            PosDayReportRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a day close id to open the day report." }
                    }
                },
                PosScreen::InitialStock => rsx! {
                    PosInitialStockListView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock id",
                            aria_label: "Initial stock id",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(pos_id(&stock_text.read())),
                            "Open initial stock record"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            PosInitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock id to open the initial stock record." }
                    }
                },
                PosScreen::RoomCharges => rsx! {
                    PosRoomChargeReviewsView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::ProviderPayments => rsx! {
                    PosProviderPaymentsView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Receipt => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sale_value}",
                            placeholder: "Sale id",
                            aria_label: "Sale id",
                            oninput: move |evt| sale_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pos_id(&sale_value).is_none(),
                            onclick: move |_| sale_id.set(pos_id(&sale_text.read())),
                            "Open receipt"
                        }
                    }
                    if let Some(id) = &sale {
                        div { key: "{id}",
                            PosReceiptRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sale id to open the receipt." }
                    }
                },
                PosScreen::PendingTransfers => rsx! {
                    PosPendingTransfersView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Readiness => rsx! {
                    PosReadinessView { port: port.clone(), slug: slug.clone() }
                },
                PosScreen::Startup => rsx! {
                    PosStartupView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct ProjectsPort(Arc<dyn erpx_projects_product_ui::ProjectsPort>);

impl PartialEq for ProjectsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_projects_port(held: Option<erpx_client::Context>) -> ProjectsPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_projects_product_ui::HttpProjectsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    ProjectsPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProjectsScreen {
    Home,
    Projects,
    Record,
    Milestones,
    Members,
    Wbs,
    Actuals,
}

fn projects_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 100).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn projects_id_trims_and_rejects_empty_and_long() {
    assert_eq!(projects_id("  p1  "), Some("p1".to_owned()));
    assert_eq!(projects_id(""), None);
    assert_eq!(projects_id("   "), None);
    assert_eq!(projects_id(&"x".repeat(100)), Some("x".repeat(100)));
    assert_eq!(projects_id(&"x".repeat(101)), None);
}

#[component]
fn ProjectsHomeView(port: ProjectsPort, slug: String) -> Element {
    erpx_projects_product_ui::ProjectsHome(port.0, slug)
}

#[component]
fn ProjectListView(port: ProjectsPort, slug: String) -> Element {
    erpx_projects_product_ui::ProjectList(port.0, slug)
}

#[component]
fn ProjectRecordView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectRecord(port.0, slug, id)
}

#[component]
fn MilestoneListView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::MilestoneList(port.0, slug, id)
}

#[component]
fn ProjectMembersView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectMembers(port.0, slug, id)
}

#[component]
fn WbsRecordView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::WbsRecord(port.0, slug, id)
}

#[component]
fn ProjectActualsView(port: ProjectsPort, slug: String, id: String) -> Element {
    erpx_projects_product_ui::ProjectActuals(port.0, slug, id)
}

#[component]
fn ProjectsPanel(port: ProjectsPort, slug: String) -> Element {
    let mut screen = use_signal(|| ProjectsScreen::Home);
    let mut text = use_signal(String::new);
    let mut picked = use_signal(|| None::<String>);
    let now = *screen.read();
    let value = text.read().clone();
    let picked_id = picked.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Projects",
            nav { class: "fx-tiles", aria_label: "Projects screens",
                button {
                    class: if now == ProjectsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Home { "true" } else { "false" },
                    aria_label: "Open home",
                    onclick: move |_| screen.set(ProjectsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Projects { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Projects { "true" } else { "false" },
                    aria_label: "Open projects",
                    onclick: move |_| screen.set(ProjectsScreen::Projects),
                    span { class: "fx-tile-label", "Projects" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Record { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Record { "true" } else { "false" },
                    aria_label: "Open project record",
                    onclick: move |_| screen.set(ProjectsScreen::Record),
                    span { class: "fx-tile-label", "Project record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Milestones { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Milestones { "true" } else { "false" },
                    aria_label: "Open milestones",
                    onclick: move |_| screen.set(ProjectsScreen::Milestones),
                    span { class: "fx-tile-label", "Milestones" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Members { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Members { "true" } else { "false" },
                    aria_label: "Open members",
                    onclick: move |_| screen.set(ProjectsScreen::Members),
                    span { class: "fx-tile-label", "Members" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Wbs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Wbs { "true" } else { "false" },
                    aria_label: "Open work breakdown",
                    onclick: move |_| screen.set(ProjectsScreen::Wbs),
                    span { class: "fx-tile-label", "Work breakdown" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ProjectsScreen::Actuals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ProjectsScreen::Actuals { "true" } else { "false" },
                    aria_label: "Open actuals",
                    onclick: move |_| screen.set(ProjectsScreen::Actuals),
                    span { class: "fx-tile-label", "Actuals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                ProjectsScreen::Home => rsx! {
                    ProjectsHomeView { port: port.clone(), slug: slug.clone() }
                },
                ProjectsScreen::Projects => rsx! {
                    ProjectListView { port: port.clone(), slug: slug.clone() }
                },
                ProjectsScreen::Record => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open project"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the project record." }
                    }
                },
                ProjectsScreen::Milestones => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open milestones"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            MilestoneListView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the milestones." }
                    }
                },
                ProjectsScreen::Members => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open members"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectMembersView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the members." }
                    }
                },
                ProjectsScreen::Wbs => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open work breakdown"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            WbsRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the work breakdown." }
                    }
                },
                ProjectsScreen::Actuals => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{value}",
                            placeholder: "Project ID",
                            aria_label: "Project ID",
                            oninput: move |evt| text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: projects_id(&value).is_none(),
                            onclick: move |_| picked.set(projects_id(&text.read())),
                            "Open actuals"
                        }
                    }
                    if let Some(id) = &picked_id {
                        div { key: "{id}",
                            ProjectActualsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a project ID to open the actuals." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct SupportPort(Arc<dyn erpx_support_product_ui::SupportPort>);

impl PartialEq for SupportPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_support_port(held: Option<erpx_client::Context>) -> SupportPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_support_product_ui::HttpSupportPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    SupportPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SupportScreen {
    Home,
    Tickets,
    Ticket,
    DeskTickets,
    DeskTicket,
    CaseTickets,
    CaseTicket,
    Incidents,
    Incident,
    Sessions,
    Session,
    Sla,
    SlaRecord,
    Portal,
    PortalRecord,
    ServiceTeams,
    ServiceTeamRecord,
}

fn support_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn support_id_trims_and_rejects_empty() {
    assert_eq!(support_id("  T-1  "), Some("T-1".to_owned()));
    assert_eq!(support_id(""), None);
    assert_eq!(support_id("   "), None);
}

#[component]
fn SupportHomeView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SupportHome(port.0, slug)
}

#[component]
fn TicketListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::TicketList(port.0, slug)
}

#[component]
fn DeskListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::DeskList(port.0, slug)
}

#[component]
fn CaseListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::CaseList(port.0, slug)
}

#[component]
fn TicketRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::TicketRecord(port.0, slug, id)
}

#[component]
fn DeskRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::DeskRecord(port.0, slug, id)
}

#[component]
fn CaseRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::CaseRecord(port.0, slug, id)
}

#[component]
fn IncidentListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::IncidentList(port.0, slug)
}

#[component]
fn IncidentRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::IncidentRecord(port.0, slug, id)
}

#[component]
fn SessionListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SessionList(port.0, slug)
}

#[component]
fn SessionRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::SessionRecord(port.0, slug, id)
}

#[component]
fn SlaListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::SlaList(port.0, slug)
}

#[component]
fn SlaRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::SlaRecord(port.0, slug, id)
}

#[component]
fn PortalListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::PortalList(port.0, slug)
}

#[component]
fn PortalRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::PortalRecord(port.0, slug, id)
}

#[component]
fn ServiceTeamListView(port: SupportPort, slug: String) -> Element {
    erpx_support_product_ui::ServiceTeamList(port.0, slug)
}

#[component]
fn ServiceTeamRecordView(port: SupportPort, slug: String, id: String) -> Element {
    erpx_support_product_ui::ServiceTeamRecord(port.0, slug, id)
}

#[component]
fn SupportPanel(port: SupportPort, slug: String, record: Option<SupportRecord>) -> Element {
    let mut screen = use_signal(|| SupportScreen::Home);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_id = use_signal(|| None::<String>);
    let mut desk_text = use_signal(String::new);
    let mut desk_id = use_signal(|| None::<String>);
    let mut case_text = use_signal(String::new);
    let mut case_id = use_signal(|| None::<String>);
    let mut incident_text = use_signal(String::new);
    let mut incident_id = use_signal(|| None::<String>);
    let mut session_text = use_signal(String::new);
    let mut session_id = use_signal(|| None::<String>);
    let mut sla_text = use_signal(String::new);
    let mut sla_id = use_signal(|| None::<String>);
    let mut portal_text = use_signal(String::new);
    let mut portal_id = use_signal(|| None::<String>);
    let mut team_text = use_signal(String::new);
    let mut team_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let desk_value = desk_text.read().clone();
    let case_value = case_text.read().clone();
    let incident_value = incident_text.read().clone();
    let session_value = session_text.read().clone();
    let sla_value = sla_text.read().clone();
    let portal_value = portal_text.read().clone();
    let team_value = team_text.read().clone();
    let ticket = ticket_id.read().clone();
    let desk = desk_id.read().clone();
    let case_id_value = case_id.read().clone();
    let incident = incident_id.read().clone();
    let session = session_id.read().clone();
    let sla = sla_id.read().clone();
    let portal = portal_id.read().clone();
    let team = team_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Support",
            nav { class: "fx-tiles", aria_label: "Support screens",
                button {
                    class: if now == SupportScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Home { "true" } else { "false" },
                    aria_label: "Open support home",
                    onclick: move |_| screen.set(SupportScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open tickets",
                    onclick: move |_| screen.set(SupportScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open ticket",
                    onclick: move |_| screen.set(SupportScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::DeskTickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::DeskTickets { "true" } else { "false" },
                    aria_label: "Open desk tickets",
                    onclick: move |_| screen.set(SupportScreen::DeskTickets),
                    span { class: "fx-tile-label", "Desk tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::DeskTicket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::DeskTicket { "true" } else { "false" },
                    aria_label: "Open desk ticket",
                    onclick: move |_| screen.set(SupportScreen::DeskTicket),
                    span { class: "fx-tile-label", "Desk ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::CaseTickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::CaseTickets { "true" } else { "false" },
                    aria_label: "Open cases",
                    onclick: move |_| screen.set(SupportScreen::CaseTickets),
                    span { class: "fx-tile-label", "Cases" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::CaseTicket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::CaseTicket { "true" } else { "false" },
                    aria_label: "Open case",
                    onclick: move |_| screen.set(SupportScreen::CaseTicket),
                    span { class: "fx-tile-label", "Case" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Incidents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Incidents { "true" } else { "false" },
                    aria_label: "Open incidents",
                    onclick: move |_| screen.set(SupportScreen::Incidents),
                    span { class: "fx-tile-label", "Incidents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Incident { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Incident { "true" } else { "false" },
                    aria_label: "Open incident",
                    onclick: move |_| screen.set(SupportScreen::Incident),
                    span { class: "fx-tile-label", "Incident" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Sessions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Sessions { "true" } else { "false" },
                    aria_label: "Open sessions",
                    onclick: move |_| screen.set(SupportScreen::Sessions),
                    span { class: "fx-tile-label", "Sessions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Session { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Session { "true" } else { "false" },
                    aria_label: "Open session",
                    onclick: move |_| screen.set(SupportScreen::Session),
                    span { class: "fx-tile-label", "Session" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Sla { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Sla { "true" } else { "false" },
                    aria_label: "Open SLA",
                    onclick: move |_| screen.set(SupportScreen::Sla),
                    span { class: "fx-tile-label", "SLA" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::SlaRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::SlaRecord { "true" } else { "false" },
                    aria_label: "Open SLA record",
                    onclick: move |_| screen.set(SupportScreen::SlaRecord),
                    span { class: "fx-tile-label", "SLA record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::Portal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::Portal { "true" } else { "false" },
                    aria_label: "Open portal",
                    onclick: move |_| screen.set(SupportScreen::Portal),
                    span { class: "fx-tile-label", "Portal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::PortalRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::PortalRecord { "true" } else { "false" },
                    aria_label: "Open portal record",
                    onclick: move |_| screen.set(SupportScreen::PortalRecord),
                    span { class: "fx-tile-label", "Portal record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::ServiceTeams { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::ServiceTeams { "true" } else { "false" },
                    aria_label: "Open service teams",
                    onclick: move |_| screen.set(SupportScreen::ServiceTeams),
                    span { class: "fx-tile-label", "Service teams" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupportScreen::ServiceTeamRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupportScreen::ServiceTeamRecord { "true" } else { "false" },
                    aria_label: "Open service team record",
                    onclick: move |_| screen.set(SupportScreen::ServiceTeamRecord),
                    span { class: "fx-tile-label", "Service team record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                SupportScreen::Home => rsx! {
                    SupportHomeView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Tickets => rsx! {
                    TicketListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_id.set(support_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &ticket {
                        div { key: "{id}",
                            TicketRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket." }
                    }
                },
                SupportScreen::DeskTickets => rsx! {
                    DeskListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::DeskTicket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{desk_value}",
                            placeholder: "Desk ticket ID",
                            aria_label: "Desk ticket ID",
                            oninput: move |evt| desk_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&desk_value).is_none(),
                            onclick: move |_| desk_id.set(support_id(&desk_text.read())),
                            "Open desk ticket"
                        }
                    }
                    if let Some(id) = &desk {
                        div { key: "{id}",
                            DeskRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a desk ticket ID to open the desk ticket." }
                    }
                },
                SupportScreen::CaseTickets => rsx! {
                    CaseListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::CaseTicket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{case_value}",
                            placeholder: "Case ID",
                            aria_label: "Case ID",
                            oninput: move |evt| case_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&case_value).is_none(),
                            onclick: move |_| case_id.set(support_id(&case_text.read())),
                            "Open case"
                        }
                    }
                    if let Some(id) = &case_id_value {
                        div { key: "{id}",
                            CaseRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a case ID to open the case." }
                    }
                },
                SupportScreen::Incidents => rsx! {
                    IncidentListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Incident => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{incident_value}",
                            placeholder: "Incident ID",
                            aria_label: "Incident ID",
                            oninput: move |evt| incident_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&incident_value).is_none(),
                            onclick: move |_| incident_id.set(support_id(&incident_text.read())),
                            "Open incident"
                        }
                    }
                    if let Some(id) = &incident {
                        div { key: "{id}",
                            IncidentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an incident ID to open the incident." }
                    }
                },
                SupportScreen::Sessions => rsx! {
                    SessionListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::Session => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{session_value}",
                            placeholder: "Session ID",
                            aria_label: "Session ID",
                            oninput: move |evt| session_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&session_value).is_none(),
                            onclick: move |_| session_id.set(support_id(&session_text.read())),
                            "Open session"
                        }
                    }
                    if let Some(id) = &session {
                        div { key: "{id}",
                            SessionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a session ID to open the session." }
                    }
                },
                SupportScreen::Sla => rsx! {
                    SlaListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::SlaRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{sla_value}",
                            placeholder: "SLA policy ID",
                            aria_label: "SLA policy ID",
                            oninput: move |evt| sla_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&sla_value).is_none(),
                            onclick: move |_| sla_id.set(support_id(&sla_text.read())),
                            "Open SLA record"
                        }
                    }
                    if let Some(id) = &sla {
                        div { key: "{id}",
                            SlaRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an SLA policy ID to open the SLA record." }
                    }
                },
                SupportScreen::Portal => rsx! {
                    PortalListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::PortalRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{portal_value}",
                            placeholder: "Portal binding ID",
                            aria_label: "Portal binding ID",
                            oninput: move |evt| portal_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&portal_value).is_none(),
                            onclick: move |_| portal_id.set(support_id(&portal_text.read())),
                            "Open portal record"
                        }
                    }
                    if let Some(id) = &portal {
                        div { key: "{id}",
                            PortalRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a portal binding ID to open the portal record." }
                    }
                },
                SupportScreen::ServiceTeams => rsx! {
                    ServiceTeamListView { port: port.clone(), slug: slug.clone() }
                },
                SupportScreen::ServiceTeamRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{team_value}",
                            placeholder: "Service team ID",
                            aria_label: "Service team ID",
                            oninput: move |evt| team_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: support_id(&team_value).is_none(),
                            onclick: move |_| team_id.set(support_id(&team_text.read())),
                            "Open service team record"
                        }
                    }
                    if let Some(id) = &team {
                        div { key: "{id}",
                            ServiceTeamRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a service team ID to open the service team record." }
                    }
                },
            }
            match &record {
                Some(SupportRecord::Incident(id)) if !(now == SupportScreen::Incident && incident.as_ref() == Some(id)) => rsx! {
                    IncidentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(SupportRecord::Session(id)) if !(now == SupportScreen::Session && session.as_ref() == Some(id)) => rsx! {
                    SessionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(SupportRecord::Sla(id)) if !(now == SupportScreen::SlaRecord && sla.as_ref() == Some(id)) => rsx! {
                    SlaRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(SupportRecord::ServiceTeam(id)) if !(now == SupportScreen::ServiceTeamRecord && team.as_ref() == Some(id)) => rsx! {
                    ServiceTeamRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                _ => rsx! {},
            }
        }
    }
}

#[derive(Clone)]
struct ManufacturingPort(Arc<dyn erpx_manufacturing_product_ui::ManufacturingPort>);

impl PartialEq for ManufacturingPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_manufacturing_port(held: Option<erpx_client::Context>) -> ManufacturingPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http =
        erpx_manufacturing_product_ui::HttpManufacturingPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    ManufacturingPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MfgScreen {
    Home,
    Specs,
    Spec,
    Scenarios,
    Scenario,
    Orders,
    Order,
    OrderList,
    Resources,
    Settings,
    PostingSettings,
    PostingPreparation,
    ExistingPostingSetup,
    InitialStock,
    InitialStockRecord,
}

fn mfg_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn mfg_id_trims_and_rejects_empty() {
    assert_eq!(mfg_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(mfg_id(""), None);
    assert_eq!(mfg_id("   "), None);
}

#[component]
fn MfgHomeView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ManufacturingHome(port.0, slug)
}

#[component]
fn MfgSpecListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::SpecList(port.0, slug)
}

#[component]
fn MfgSpecRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::SpecRecord(port.0, slug, id)
}

#[component]
fn MfgScenarioListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ScenarioList(port.0, slug)
}

#[component]
fn MfgScenarioRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::ScenarioRecord(port.0, slug, id)
}

#[component]
fn MfgOrderPanelView(port: ManufacturingPort, id: String) -> Element {
    erpx_manufacturing_product_ui::OrderPanel(
        port.0,
        Some(id),
        None,
        false,
        erpx_manufacturing_product_ui::Access::none(),
    )
}

#[component]
fn MfgOrderRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::OrderRecord(port.0, slug, id)
}

#[component]
fn MfgOrderListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::OrderList(port.0, slug)
}

#[component]
fn MfgResourceListView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ResourceList(port.0, slug)
}

#[component]
fn MfgSettingsView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ManufacturingSettings(port.0, slug)
}

#[component]
fn MfgPostingSettingsView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::PostingSettings(port.0, slug)
}

#[component]
fn MfgPostingPreparationView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::PostingPreparation(port.0, slug)
}

#[component]
fn MfgExistingPostingSetupView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::ExistingPostingSetup(port.0, slug)
}

#[component]
fn MfgInitialStockSettingsView(port: ManufacturingPort, slug: String) -> Element {
    erpx_manufacturing_product_ui::InitialStockSettings(port.0, slug)
}

#[component]
fn MfgInitialStockRecordView(port: ManufacturingPort, slug: String, id: String) -> Element {
    erpx_manufacturing_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
fn ManufacturingPanel(port: ManufacturingPort, slug: String) -> Element {
    let mut screen = use_signal(|| MfgScreen::Home);
    let mut spec_text = use_signal(String::new);
    let mut spec_id = use_signal(|| None::<String>);
    let mut scenario_text = use_signal(String::new);
    let mut scenario_id = use_signal(|| None::<String>);
    let mut order_text = use_signal(String::new);
    let mut order_id = use_signal(|| None::<String>);
    let mut orders_text = use_signal(String::new);
    let mut orders_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let spec_value = spec_text.read().clone();
    let scenario_value = scenario_text.read().clone();
    let order_value = order_text.read().clone();
    let orders_value = orders_text.read().clone();
    let stock_value = stock_text.read().clone();
    let spec = spec_id.read().clone();
    let scenario = scenario_id.read().clone();
    let order = order_id.read().clone();
    let orders = orders_id.read().clone();
    let stock = stock_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Manufacturing",
            nav { class: "fx-tiles", aria_label: "Manufacturing screens",
                button {
                    class: if now == MfgScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Home { "true" } else { "false" },
                    aria_label: "Open manufacturing home",
                    onclick: move |_| screen.set(MfgScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Specs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Specs { "true" } else { "false" },
                    aria_label: "Open specifications",
                    onclick: move |_| screen.set(MfgScreen::Specs),
                    span { class: "fx-tile-label", "Specifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Spec { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Spec { "true" } else { "false" },
                    aria_label: "Open specification",
                    onclick: move |_| screen.set(MfgScreen::Spec),
                    span { class: "fx-tile-label", "Specification" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Scenarios { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Scenarios { "true" } else { "false" },
                    aria_label: "Open scenarios",
                    onclick: move |_| screen.set(MfgScreen::Scenarios),
                    span { class: "fx-tile-label", "Scenarios" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Scenario { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Scenario { "true" } else { "false" },
                    aria_label: "Open scenario",
                    onclick: move |_| screen.set(MfgScreen::Scenario),
                    span { class: "fx-tile-label", "Scenario" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Orders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Orders { "true" } else { "false" },
                    aria_label: "Open work orders",
                    onclick: move |_| screen.set(MfgScreen::Orders),
                    span { class: "fx-tile-label", "Work orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Order { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Order { "true" } else { "false" },
                    aria_label: "Open work order",
                    onclick: move |_| screen.set(MfgScreen::Order),
                    span { class: "fx-tile-label", "Work order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::OrderList { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::OrderList { "true" } else { "false" },
                    aria_label: "Open work order list",
                    onclick: move |_| screen.set(MfgScreen::OrderList),
                    span { class: "fx-tile-label", "Work order list" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Resources { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Resources { "true" } else { "false" },
                    aria_label: "Open resources",
                    onclick: move |_| screen.set(MfgScreen::Resources),
                    span { class: "fx-tile-label", "Resources" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::Settings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::Settings { "true" } else { "false" },
                    aria_label: "Open settings",
                    onclick: move |_| screen.set(MfgScreen::Settings),
                    span { class: "fx-tile-label", "Settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::PostingSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::PostingSettings { "true" } else { "false" },
                    aria_label: "Open posting settings",
                    onclick: move |_| screen.set(MfgScreen::PostingSettings),
                    span { class: "fx-tile-label", "Posting settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::PostingPreparation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::PostingPreparation { "true" } else { "false" },
                    aria_label: "Open posting preparation",
                    onclick: move |_| screen.set(MfgScreen::PostingPreparation),
                    span { class: "fx-tile-label", "Posting preparation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::ExistingPostingSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::ExistingPostingSetup { "true" } else { "false" },
                    aria_label: "Open existing posting setup",
                    onclick: move |_| screen.set(MfgScreen::ExistingPostingSetup),
                    span { class: "fx-tile-label", "Existing posting setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock settings",
                    onclick: move |_| screen.set(MfgScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == MfgScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == MfgScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock count",
                    onclick: move |_| screen.set(MfgScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                MfgScreen::Home => rsx! {
                    MfgHomeView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Specs => rsx! {
                    MfgSpecListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Spec => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{spec_value}",
                            placeholder: "Specification id",
                            aria_label: "Specification id",
                            oninput: move |evt| spec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&spec_value).is_none(),
                            onclick: move |_| spec_id.set(mfg_id(&spec_text.read())),
                            "Open specification"
                        }
                    }
                    if let Some(id) = &spec {
                        div { key: "{id}",
                            MfgSpecRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a specification id to open the specification." }
                    }
                },
                MfgScreen::Scenarios => rsx! {
                    MfgScenarioListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Scenario => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{scenario_value}",
                            placeholder: "Scenario id",
                            aria_label: "Scenario id",
                            oninput: move |evt| scenario_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&scenario_value).is_none(),
                            onclick: move |_| scenario_id.set(mfg_id(&scenario_text.read())),
                            "Open scenario"
                        }
                    }
                    if let Some(id) = &scenario {
                        div { key: "{id}",
                            MfgScenarioRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a scenario id to open the scenario." }
                    }
                },
                MfgScreen::Orders => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{orders_value}",
                            placeholder: "Work order id",
                            aria_label: "Work order id",
                            oninput: move |evt| orders_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&orders_value).is_none(),
                            onclick: move |_| orders_id.set(mfg_id(&orders_text.read())),
                            "Open work orders"
                        }
                    }
                    if let Some(id) = &orders {
                        div { key: "{id}",
                            MfgOrderPanelView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work order id to open the work orders." }
                    }
                },
                MfgScreen::Order => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{order_value}",
                            placeholder: "Work order id",
                            aria_label: "Work order id",
                            oninput: move |evt| order_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&order_value).is_none(),
                            onclick: move |_| order_id.set(mfg_id(&order_text.read())),
                            "Open work order"
                        }
                    }
                    if let Some(id) = &order {
                        div { key: "{id}",
                            MfgOrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a work order id to open the work order." }
                    }
                },
                MfgScreen::OrderList => rsx! {
                    MfgOrderListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Resources => rsx! {
                    MfgResourceListView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::Settings => rsx! {
                    MfgSettingsView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::PostingSettings => rsx! {
                    MfgPostingSettingsView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::PostingPreparation => rsx! {
                    MfgPostingPreparationView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::ExistingPostingSetup => rsx! {
                    MfgExistingPostingSetupView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::InitialStock => rsx! {
                    MfgInitialStockSettingsView { port: port.clone(), slug: slug.clone() }
                },
                MfgScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock id",
                            aria_label: "Initial stock id",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: mfg_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(mfg_id(&stock_text.read())),
                            "Open initial stock count"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            MfgInitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock id to open the initial stock count." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct PmsPort(Arc<dyn erpx_pms_product_ui::PmsPort>);

impl PartialEq for PmsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_pms_port(held: Option<erpx_client::Context>) -> PmsPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_pms_product_ui::HttpPmsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    PmsPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PmsScreen {
    Home,
    Rooms,
    RoomRecord,
    Stays,
    StayRecord,
    Housekeeping,
    NightAudit,
    Cashier,
    Today,
    GuestAccounts,
    Guests,
    Reservations,
    ReservationRecord,
}

fn pms_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn pms_id_trims_and_rejects_empty() {
    assert_eq!(pms_id("  s1  "), Some("s1".to_owned()));
    assert_eq!(pms_id(""), None);
    assert_eq!(pms_id("   "), None);
}

#[component]
fn PmsHomeView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::PmsHome(port.0, slug)
}

#[component]
fn PmsRoomListView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::RoomList(port.0, slug)
}

#[component]
fn PmsRoomRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::RoomRecord(port.0, slug, id)
}

#[component]
fn PmsStayListView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::StayList(port.0, slug)
}

#[component]
fn PmsStayRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::StayRecord(port.0, slug, id)
}

#[component]
fn PmsHousekeepingView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Housekeeping(port.0, slug)
}

#[component]
fn PmsNightAuditView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::NightAudit(port.0, slug)
}

#[component]
fn PmsCashierView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Cashier(port.0, slug)
}

#[component]
fn PmsTodayView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Today(port.0, slug)
}

#[component]
fn PmsGuestAccountsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::GuestAccounts(port.0, slug)
}

#[component]
fn PmsGuestsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Guests(port.0, slug)
}

#[component]
fn PmsReservationsView(port: PmsPort, slug: String) -> Element {
    erpx_pms_product_ui::Reservations(port.0, slug)
}

#[component]
fn PmsReservationRecordView(port: PmsPort, slug: String, id: String) -> Element {
    erpx_pms_product_ui::ReservationRecord(port.0, slug, id)
}

#[component]
fn PmsPanel(port: PmsPort, slug: String) -> Element {
    let mut screen = use_signal(|| PmsScreen::Home);
    let mut room_text = use_signal(String::new);
    let mut room_id = use_signal(|| None::<String>);
    let mut stay_text = use_signal(String::new);
    let mut stay_id = use_signal(|| None::<String>);
    let mut reservation_text = use_signal(String::new);
    let mut reservation_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let room_value = room_text.read().clone();
    let stay_value = stay_text.read().clone();
    let reservation_value = reservation_text.read().clone();
    let room = room_id.read().clone();
    let stay = stay_id.read().clone();
    let reservation = reservation_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "PMS",
            nav { class: "fx-tiles", aria_label: "PMS screens",
                button {
                    class: if now == PmsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Home { "true" } else { "false" },
                    aria_label: "Open PMS home",
                    onclick: move |_| screen.set(PmsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Rooms { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Rooms { "true" } else { "false" },
                    aria_label: "Open rooms",
                    onclick: move |_| screen.set(PmsScreen::Rooms),
                    span { class: "fx-tile-label", "Rooms" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::RoomRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::RoomRecord { "true" } else { "false" },
                    aria_label: "Open room record",
                    onclick: move |_| screen.set(PmsScreen::RoomRecord),
                    span { class: "fx-tile-label", "Room record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Stays { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Stays { "true" } else { "false" },
                    aria_label: "Open stays",
                    onclick: move |_| screen.set(PmsScreen::Stays),
                    span { class: "fx-tile-label", "Stays" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::StayRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::StayRecord { "true" } else { "false" },
                    aria_label: "Open stay record",
                    onclick: move |_| screen.set(PmsScreen::StayRecord),
                    span { class: "fx-tile-label", "Stay record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Housekeeping { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Housekeeping { "true" } else { "false" },
                    aria_label: "Open housekeeping",
                    onclick: move |_| screen.set(PmsScreen::Housekeeping),
                    span { class: "fx-tile-label", "Housekeeping" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::NightAudit { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::NightAudit { "true" } else { "false" },
                    aria_label: "Open night audit",
                    onclick: move |_| screen.set(PmsScreen::NightAudit),
                    span { class: "fx-tile-label", "Night audit" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Cashier { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Cashier { "true" } else { "false" },
                    aria_label: "Open cashier",
                    onclick: move |_| screen.set(PmsScreen::Cashier),
                    span { class: "fx-tile-label", "Cashier" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Today { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Today { "true" } else { "false" },
                    aria_label: "Open today",
                    onclick: move |_| screen.set(PmsScreen::Today),
                    span { class: "fx-tile-label", "Today" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::GuestAccounts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::GuestAccounts { "true" } else { "false" },
                    aria_label: "Open guest accounts",
                    onclick: move |_| screen.set(PmsScreen::GuestAccounts),
                    span { class: "fx-tile-label", "Guest accounts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Guests { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Guests { "true" } else { "false" },
                    aria_label: "Open guests",
                    onclick: move |_| screen.set(PmsScreen::Guests),
                    span { class: "fx-tile-label", "Guests" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::Reservations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::Reservations { "true" } else { "false" },
                    aria_label: "Open reservations",
                    onclick: move |_| screen.set(PmsScreen::Reservations),
                    span { class: "fx-tile-label", "Reservations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PmsScreen::ReservationRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PmsScreen::ReservationRecord { "true" } else { "false" },
                    aria_label: "Open reservation record",
                    onclick: move |_| screen.set(PmsScreen::ReservationRecord),
                    span { class: "fx-tile-label", "Reservation record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                PmsScreen::Home => rsx! {
                    PmsHomeView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Rooms => rsx! {
                    PmsRoomListView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::RoomRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{room_value}",
                            placeholder: "Room id",
                            aria_label: "Room id",
                            oninput: move |evt| room_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&room_value).is_none(),
                            onclick: move |_| room_id.set(pms_id(&room_text.read())),
                            "Open room record"
                        }
                    }
                    if let Some(id) = &room {
                        div { key: "{id}",
                            PmsRoomRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room id to open the room record." }
                    }
                },
                PmsScreen::Stays => rsx! {
                    PmsStayListView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::StayRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stay_value}",
                            placeholder: "Stay id",
                            aria_label: "Stay id",
                            oninput: move |evt| stay_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&stay_value).is_none(),
                            onclick: move |_| stay_id.set(pms_id(&stay_text.read())),
                            "Open stay record"
                        }
                    }
                    if let Some(id) = &stay {
                        div { key: "{id}",
                            PmsStayRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stay id to open the stay record." }
                    }
                },
                PmsScreen::Housekeeping => rsx! {
                    PmsHousekeepingView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::NightAudit => rsx! {
                    PmsNightAuditView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Cashier => rsx! {
                    PmsCashierView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Today => rsx! {
                    PmsTodayView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::GuestAccounts => rsx! {
                    PmsGuestAccountsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Guests => rsx! {
                    PmsGuestsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::Reservations => rsx! {
                    PmsReservationsView { port: port.clone(), slug: slug.clone() }
                },
                PmsScreen::ReservationRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{reservation_value}",
                            placeholder: "Reservation id",
                            aria_label: "Reservation id",
                            oninput: move |evt| reservation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: pms_id(&reservation_value).is_none(),
                            onclick: move |_| reservation_id.set(pms_id(&reservation_text.read())),
                            "Open reservation record"
                        }
                    }
                    if let Some(id) = &reservation {
                        div { key: "{id}",
                            PmsReservationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a reservation id to open the reservation record." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct CrmPort(Arc<dyn erpx_crm_product_ui::CrmPort>);

impl PartialEq for CrmPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_crm_port(held: Option<erpx_client::Context>) -> CrmPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_crm_product_ui::HttpCrmPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    CrmPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CrmScreen {
    Home,
    Leads,
    Capture,
    Lead,
    Opportunity,
    Activities,
    Activity,
    ActivityChange,
}

fn crm_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn crm_id_trims_and_rejects_empty() {
    assert_eq!(crm_id("  lead-1  "), Some("lead-1".to_owned()));
    assert_eq!(crm_id(""), None);
    assert_eq!(crm_id("   "), None);
}

#[component]
fn CrmHomeView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::CrmHome(port.0, slug)
}

#[component]
fn LeadListView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::LeadList(port.0, slug)
}

#[component]
fn LeadCaptureView(port: CrmPort, slug: String, on_created: Callback<String>) -> Element {
    erpx_crm_product_ui::LeadCapture(port.0, slug, on_created)
}

#[component]
fn LeadRecordView(port: CrmPort, slug: String, id: String) -> Element {
    erpx_crm_product_ui::LeadRecord(port.0, slug, id)
}

#[component]
fn OpportunityView(port: CrmPort, slug: String, lead_id: String) -> Element {
    erpx_crm_product_ui::OpportunityPanel(port.0, slug, lead_id)
}

#[component]
fn ActivityListView(port: CrmPort, slug: String, lead_id: String) -> Element {
    erpx_crm_product_ui::ActivityList(port.0, slug, lead_id)
}

#[component]
fn ActivityRecordView(port: CrmPort, slug: String, id: String) -> Element {
    erpx_crm_product_ui::ActivityRecord(port.0, slug, id)
}

#[component]
fn ActivityChangeView(port: CrmPort, slug: String, activity_id: String) -> Element {
    erpx_crm_product_ui::ActivityChangePanel(port.0, slug, activity_id)
}

#[component]
fn CrmPanel(port: CrmPort, slug: String) -> Element {
    let mut screen = use_signal(|| CrmScreen::Home);
    let mut lead_text = use_signal(String::new);
    let mut lead_id = use_signal(|| None::<String>);
    let mut activity_text = use_signal(String::new);
    let mut activity_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let lead_value = lead_text.read().clone();
    let activity_value = activity_text.read().clone();
    let lead = lead_id.read().clone();
    let activity = activity_id.read().clone();
    let created = Callback::new(move |id: String| {
        lead_text.set(id.clone());
        lead_id.set(crm_id(&id));
        screen.set(CrmScreen::Lead);
    });
    rsx! {
        section { class: "fx-card", aria_label: "CRM",
            nav { class: "fx-tiles", aria_label: "CRM screens",
                button {
                    class: if now == CrmScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Home { "true" } else { "false" },
                    aria_label: "Open CRM home",
                    onclick: move |_| screen.set(CrmScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Leads { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Leads { "true" } else { "false" },
                    aria_label: "Open leads",
                    onclick: move |_| screen.set(CrmScreen::Leads),
                    span { class: "fx-tile-label", "Leads" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Capture { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Capture { "true" } else { "false" },
                    aria_label: "Open lead capture",
                    onclick: move |_| screen.set(CrmScreen::Capture),
                    span { class: "fx-tile-label", "Capture lead" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Lead { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Lead { "true" } else { "false" },
                    aria_label: "Open lead record",
                    onclick: move |_| screen.set(CrmScreen::Lead),
                    span { class: "fx-tile-label", "Lead record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Opportunity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Opportunity { "true" } else { "false" },
                    aria_label: "Open opportunity",
                    onclick: move |_| screen.set(CrmScreen::Opportunity),
                    span { class: "fx-tile-label", "Opportunity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Activities { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Activities { "true" } else { "false" },
                    aria_label: "Open activities",
                    onclick: move |_| screen.set(CrmScreen::Activities),
                    span { class: "fx-tile-label", "Activities" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::Activity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Activity { "true" } else { "false" },
                    aria_label: "Open activity record",
                    onclick: move |_| screen.set(CrmScreen::Activity),
                    span { class: "fx-tile-label", "Activity record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CrmScreen::ActivityChange { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::ActivityChange { "true" } else { "false" },
                    aria_label: "Open activity change",
                    onclick: move |_| screen.set(CrmScreen::ActivityChange),
                    span { class: "fx-tile-label", "Activity change" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                CrmScreen::Home => rsx! {
                    CrmHomeView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Leads => rsx! {
                    LeadListView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Capture => rsx! {
                    LeadCaptureView { port: port.clone(), slug: slug.clone(), on_created: created }
                },
                CrmScreen::Lead => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-lead-{id}",
                            LeadRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the lead record." }
                    }
                },
                CrmScreen::Opportunity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-opportunity-{id}",
                            OpportunityView { port: port.clone(), slug: slug.clone(), lead_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the opportunity." }
                    }
                },
                CrmScreen::Activities => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-activities-{id}",
                            ActivityListView { port: port.clone(), slug: slug.clone(), lead_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the activities." }
                    }
                },
                CrmScreen::Activity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&activity_value).is_none(),
                            onclick: move |_| activity_id.set(crm_id(&activity_text.read())),
                            "Open activity"
                        }
                    }
                    if let Some(id) = &activity {
                        div { key: "crm-activity-{id}",
                            ActivityRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an activity ID to open the activity record." }
                    }
                },
                CrmScreen::ActivityChange => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&activity_value).is_none(),
                            onclick: move |_| activity_id.set(crm_id(&activity_text.read())),
                            "Open activity"
                        }
                    }
                    if let Some(id) = &activity {
                        div { key: "crm-activity-change-{id}",
                            ActivityChangeView { port: port.clone(), slug: slug.clone(), activity_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an activity ID to open the activity change." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct CustomerPort(Arc<dyn erpx_customer_product_ui::CustomerPort>);

impl PartialEq for CustomerPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_customer_port(held: Option<erpx_client::Context>) -> CustomerPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_customer_product_ui::HttpCustomerPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    CustomerPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CustomerScreen {
    Home,
    PortalHome,
    Customers,
    Customer,
    Documents,
    Document,
    Upload,
    SupportThreads,
    Duplicates,
    DuplicateReview,
    Identity,
    IdentityReview,
    CustomerIdentity,
    Notes,
    Legal,
    LegalPreselected,
    LegalEnroll,
    Tickets,
    Ticket,
    Booking,
    PortalEnroll,
    PublicForm,
    PublicRoute,
}

fn customer_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn customer_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(customer_id("  c1  "), Some("c1".to_owned()));
    assert_eq!(customer_id(""), None);
    assert_eq!(customer_id("   "), None);
    assert_eq!(customer_id("c\n1"), None);
    assert_eq!(customer_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(customer_id(&"x".repeat(201)), None);
}

fn customer_home_ports(
    port: &Arc<dyn erpx_customer_product_ui::CustomerPort>,
) -> erpx_customer_product_ui::HomePorts {
    erpx_customer_product_ui::HomePorts {
        legal: port.legal_port(),
        tickets: port.ticket_port(),
        booking: port.booking_port(),
        forms: port.form_port(),
        form_config: None,
        portal_enroll: port.portal_enroll_port(),
    }
}

#[component]
fn CustomerUploadView(port: CustomerPort, id: String, on_added: Callback<()>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let doc = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_doc(&want).await }
    });
    let got = doc.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_customer_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(doc))) => rsx! {
                    { erpx_customer_product_ui::EvidenceUploadForm(port.0.clone(), doc.clone(), on_added) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Document not found" } },
            }
        }
    }
}

#[component]
fn CustomerSupportThreadsView(port: CustomerPort, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let doc = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_doc(&want).await }
    });
    let got = doc.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_customer_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(doc))) => rsx! {
                    { erpx_customer_product_ui::SupportThreads(port.0.clone(), doc.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Document not found" } },
            }
        }
    }
}

#[derive(Clone)]
struct CusLegal(Arc<dyn erpx_customer_product_ui::LegalPortalPort>);

impl PartialEq for CusLegal {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct CusTicket(Arc<dyn erpx_customer_product_ui::TicketPort>);

impl PartialEq for CusTicket {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct CusBooking(Arc<dyn erpx_customer_product_ui::BookingPort>);

impl PartialEq for CusBooking {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct CusForm(Arc<dyn erpx_customer_product_ui::PublicFormPort>);

impl PartialEq for CusForm {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct CusEnroll(Arc<dyn erpx_customer_product_ui::PortalEnrollPort>);

impl PartialEq for CusEnroll {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn CusHomeView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerHome(port.0, slug)
}

#[component]
fn CusPortalHomeView(port: CustomerPort, slug: String) -> Element {
    let ports = customer_home_ports(&port.0);
    erpx_customer_product_ui::CustomerHomeWithPorts(port.0, ports, slug)
}

#[component]
fn CusListView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerList(port.0, slug)
}

#[component]
fn CusRecordView(port: CustomerPort, slug: String, id: String) -> Element {
    erpx_customer_product_ui::CustomerRecord(port.0, slug, id)
}

#[component]
fn CusDocListView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::DocList(port.0, slug)
}

#[component]
fn CusDocView(port: CustomerPort, slug: String, id: String) -> Element {
    erpx_customer_product_ui::DocRecord(port.0, slug, id)
}

#[component]
fn CusDupView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerDuplicates(port.0, slug)
}

#[component]
fn CusDupReviewView(port: CustomerPort, id: String, on_refresh: Callback<()>) -> Element {
    erpx_customer_product_ui::DupReview(port.0, id, on_refresh)
}

#[component]
fn CusIdentityView(port: CustomerPort, slug: String) -> Element {
    erpx_customer_product_ui::CustomerIdentity(port.0, slug)
}

#[component]
fn CusIdentityReviewView(port: CustomerPort, id: String, on_refresh: Callback<()>) -> Element {
    erpx_customer_product_ui::IdentityReview(port.0, id, on_refresh)
}

#[component]
fn CusIdentityForView(port: CustomerPort, id: String) -> Element {
    erpx_customer_product_ui::CustomerIdentityFor(port.0, id)
}

#[component]
fn CusNotesView(port: CustomerPort, id: String) -> Element {
    erpx_customer_product_ui::CustomerNotes(port.0, id)
}

#[component]
fn CusLegalView(legal: CusLegal, slug: String) -> Element {
    erpx_customer_product_ui::LegalPortalHome(legal.0, slug)
}

#[component]
fn CusLegalPreView(legal: CusLegal, slug: String, share: Option<String>) -> Element {
    erpx_customer_product_ui::LegalPortalHomePreselected(legal.0, slug, share)
}

#[component]
fn CusLegalEnrollView(legal: CusLegal, token: String) -> Element {
    erpx_customer_product_ui::LegalEnrollForm(legal.0, token)
}

#[component]
fn CusTicketListView(tickets: CusTicket, slug: String) -> Element {
    erpx_customer_product_ui::TicketList(tickets.0, slug)
}

#[component]
fn CusTicketView(tickets: CusTicket, slug: String, id: String) -> Element {
    erpx_customer_product_ui::TicketRecord(tickets.0, slug, id)
}

#[component]
fn CusBookingView(booking: CusBooking, slug: String) -> Element {
    erpx_customer_product_ui::BookingPanel(booking.0, slug, None)
}

#[component]
fn CusEnrollView(enroll: CusEnroll, token: String) -> Element {
    erpx_customer_product_ui::PortalEnrollForm(enroll.0, token)
}

#[component]
fn CusFormView(forms: CusForm, config: erpx_customer_product_ui::PublicFormConfig) -> Element {
    erpx_customer_product_ui::PublicCustomerForm(forms.0, config)
}

#[component]
fn CusPublicRouteView(
    port: CustomerPort,
    slug: String,
    route: erpx_customer_product_ui::PublicRoute,
) -> Element {
    let ports = customer_home_ports(&port.0);
    erpx_customer_product_ui::CustomerPublicRoute(port.0, ports, slug, route)
}

#[component]
fn CustomerPanel(port: CustomerPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| CustomerScreen::Home);
    let mut customer_text = use_signal(String::new);
    let mut customer_pick = use_signal(|| None::<String>);
    let mut doc_text = use_signal(String::new);
    let mut doc_pick = use_signal(|| None::<String>);
    let mut review_text = use_signal(String::new);
    let mut review_pick = use_signal(|| None::<String>);
    let mut change_text = use_signal(String::new);
    let mut change_pick = use_signal(|| None::<String>);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_pick = use_signal(|| None::<String>);
    let mut token_text = use_signal(String::new);
    let mut share_text = use_signal(String::new);
    let mut route_text = use_signal(String::new);
    let mut form_text = use_signal(String::new);
    let mut form_pick = use_signal(|| None::<String>);
    let mut refresh = use_signal(|| 0u64);
    let on_refresh = Callback::new(move |_: ()| {
        let next = refresh.read().wrapping_add(1);
        refresh.set(next);
    });
    let now = *screen.read();
    let customer_value = customer_text.read().clone();
    let customer = customer_pick.read().clone();
    let doc_value = doc_text.read().clone();
    let doc = doc_pick.read().clone();
    let review_value = review_text.read().clone();
    let review = review_pick.read().clone();
    let change_value = change_text.read().clone();
    let change = change_pick.read().clone();
    let ticket_value = ticket_text.read().clone();
    let ticket = ticket_pick.read().clone();
    let token_value = token_text.read().clone();
    let token = erpx_customer_product_ui::token_ok(token_value.trim())
        .then(|| token_value.trim().to_owned());
    let share_value = share_text.read().clone();
    let share = customer_id(&share_value);
    let route_value = route_text.read().clone();
    let form_value = form_text.read().clone();
    let form = form_pick.read().clone();
    let refresh_now = *refresh.read();
    let token_ready = erpx_customer_product_ui::token_ok(token_value.trim());
    rsx! {
        section { class: "fx-card", aria_label: "Customer",
            nav { class: "fx-tiles", aria_label: "Customer screens",
                button {
                    class: if now == CustomerScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Home { "true" } else { "false" },
                    aria_label: "Open customer home",
                    onclick: move |_| screen.set(CustomerScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::PortalHome { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PortalHome { "true" } else { "false" },
                    aria_label: "Open customer portal home",
                    onclick: move |_| screen.set(CustomerScreen::PortalHome),
                    span { class: "fx-tile-label", "Portal home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Customers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Customers { "true" } else { "false" },
                    aria_label: "Open customers",
                    onclick: move |_| screen.set(CustomerScreen::Customers),
                    span { class: "fx-tile-label", "Customers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Customer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Customer { "true" } else { "false" },
                    aria_label: "Open customer record",
                    onclick: move |_| screen.set(CustomerScreen::Customer),
                    span { class: "fx-tile-label", "Customer record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Documents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Documents { "true" } else { "false" },
                    aria_label: "Open customer documents",
                    onclick: move |_| screen.set(CustomerScreen::Documents),
                    span { class: "fx-tile-label", "Documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Document { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Document { "true" } else { "false" },
                    aria_label: "Open customer document",
                    onclick: move |_| screen.set(CustomerScreen::Document),
                    span { class: "fx-tile-label", "Document record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Upload { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Upload { "true" } else { "false" },
                    aria_label: "Open evidence upload",
                    onclick: move |_| screen.set(CustomerScreen::Upload),
                    span { class: "fx-tile-label", "Upload evidence" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::SupportThreads { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::SupportThreads { "true" } else { "false" },
                    aria_label: "Open support threads",
                    onclick: move |_| screen.set(CustomerScreen::SupportThreads),
                    span { class: "fx-tile-label", "Support threads" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Duplicates { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Duplicates { "true" } else { "false" },
                    aria_label: "Open customer duplicates",
                    onclick: move |_| screen.set(CustomerScreen::Duplicates),
                    span { class: "fx-tile-label", "Duplicates" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::DuplicateReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::DuplicateReview { "true" } else { "false" },
                    aria_label: "Open duplicate review",
                    onclick: move |_| screen.set(CustomerScreen::DuplicateReview),
                    span { class: "fx-tile-label", "Duplicate review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Identity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Identity { "true" } else { "false" },
                    aria_label: "Open customer identity",
                    onclick: move |_| screen.set(CustomerScreen::Identity),
                    span { class: "fx-tile-label", "Identity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::IdentityReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::IdentityReview { "true" } else { "false" },
                    aria_label: "Open identity review",
                    onclick: move |_| screen.set(CustomerScreen::IdentityReview),
                    span { class: "fx-tile-label", "Identity review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::CustomerIdentity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::CustomerIdentity { "true" } else { "false" },
                    aria_label: "Open identity for customer",
                    onclick: move |_| screen.set(CustomerScreen::CustomerIdentity),
                    span { class: "fx-tile-label", "Customer identity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Notes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Notes { "true" } else { "false" },
                    aria_label: "Open customer notes",
                    onclick: move |_| screen.set(CustomerScreen::Notes),
                    span { class: "fx-tile-label", "Notes" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Legal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Legal { "true" } else { "false" },
                    aria_label: "Open legal documents",
                    onclick: move |_| screen.set(CustomerScreen::Legal),
                    span { class: "fx-tile-label", "Legal documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::LegalPreselected { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::LegalPreselected { "true" } else { "false" },
                    aria_label: "Open preselected legal documents",
                    onclick: move |_| screen.set(CustomerScreen::LegalPreselected),
                    span { class: "fx-tile-label", "Legal preselected" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::LegalEnroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::LegalEnroll { "true" } else { "false" },
                    aria_label: "Open legal enrollment",
                    onclick: move |_| screen.set(CustomerScreen::LegalEnroll),
                    span { class: "fx-tile-label", "Legal enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open support tickets",
                    onclick: move |_| screen.set(CustomerScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open support ticket",
                    onclick: move |_| screen.set(CustomerScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::Booking { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::Booking { "true" } else { "false" },
                    aria_label: "Open booking",
                    onclick: move |_| screen.set(CustomerScreen::Booking),
                    span { class: "fx-tile-label", "Booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::PortalEnroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PortalEnroll { "true" } else { "false" },
                    aria_label: "Open portal enrollment",
                    onclick: move |_| screen.set(CustomerScreen::PortalEnroll),
                    span { class: "fx-tile-label", "Portal enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::PublicForm { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PublicForm { "true" } else { "false" },
                    aria_label: "Open public contact form",
                    onclick: move |_| screen.set(CustomerScreen::PublicForm),
                    span { class: "fx-tile-label", "Public form" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == CustomerScreen::PublicRoute { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CustomerScreen::PublicRoute { "true" } else { "false" },
                    aria_label: "Open public customer route",
                    onclick: move |_| screen.set(CustomerScreen::PublicRoute),
                    span { class: "fx-tile-label", "Public route" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                CustomerScreen::Home => rsx! {
                    CusHomeView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::PortalHome => rsx! {
                    CusPortalHomeView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Customers => rsx! {
                    CusListView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Customer => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-record-{id}",
                            CusRecordView { port: CustomerPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the customer record." }
                    }
                },
                CustomerScreen::Documents => rsx! {
                    CusDocListView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::Document => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-document-{id}",
                            CusDocView { port: CustomerPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to open the document record." }
                    }
                },
                CustomerScreen::Upload => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-upload-{id}-{refresh_now}",
                            CustomerUploadView { port: CustomerPort(port.clone()), id: id.clone(), on_added: on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to upload evidence." }
                    }
                },
                CustomerScreen::SupportThreads => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&doc_value).is_none(),
                            onclick: move |_| doc_pick.set(customer_id(&doc_text.read())),
                            "Open document"
                        }
                    }
                    if let Some(id) = &doc {
                        div { key: "customer-support-threads-{id}",
                            CustomerSupportThreadsView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a document ID to open support threads." }
                    }
                },
                CustomerScreen::Duplicates => rsx! {
                    CusDupView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::DuplicateReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{review_value}",
                            placeholder: "Review ID",
                            aria_label: "Review ID",
                            oninput: move |evt| review_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&review_value).is_none(),
                            onclick: move |_| review_pick.set(customer_id(&review_text.read())),
                            "Open review"
                        }
                    }
                    if let Some(id) = &review {
                        div { key: "customer-duplicate-review-{id}-{refresh_now}",
                            CusDupReviewView { port: CustomerPort(port.clone()), id: id.clone(), on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a duplicate review ID to open the review." }
                    }
                },
                CustomerScreen::Identity => rsx! {
                    CusIdentityView { port: CustomerPort(port.clone()), slug: slug.clone() }
                },
                CustomerScreen::IdentityReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{change_value}",
                            placeholder: "Change ID",
                            aria_label: "Change ID",
                            oninput: move |evt| change_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&change_value).is_none(),
                            onclick: move |_| change_pick.set(customer_id(&change_text.read())),
                            "Open review"
                        }
                    }
                    if let Some(id) = &change {
                        div { key: "customer-identity-review-{id}-{refresh_now}",
                            CusIdentityReviewView { port: CustomerPort(port.clone()), id: id.clone(), on_refresh }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an identity change ID to open the review." }
                    }
                },
                CustomerScreen::CustomerIdentity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-identity-for-{id}",
                            CusIdentityForView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the customer identity." }
                    }
                },
                CustomerScreen::Notes => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{customer_value}",
                            placeholder: "Customer ID",
                            aria_label: "Customer ID",
                            oninput: move |evt| customer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&customer_value).is_none(),
                            onclick: move |_| customer_pick.set(customer_id(&customer_text.read())),
                            "Open customer"
                        }
                    }
                    if let Some(id) = &customer {
                        div { key: "customer-notes-{id}-{refresh_now}",
                            CusNotesView { port: CustomerPort(port.clone()), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a customer ID to open the notes." }
                    }
                },
                CustomerScreen::Legal => rsx! {
                    if let Some(legal) = port.legal_port() {
                        CusLegalView { legal: CusLegal(legal), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Legal documents are unavailable for this workspace." }
                    }
                },
                CustomerScreen::LegalPreselected => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{share_value}",
                            placeholder: "Share ID (optional)",
                            aria_label: "Share ID",
                            oninput: move |evt| share_text.set(evt.value()),
                        }
                    }
                    if let Some(legal) = port.legal_port() {
                        div { key: "customer-legal-preselected-{share_value}",
                            CusLegalPreView { legal: CusLegal(legal), slug: slug.clone(), share: share.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Legal documents are unavailable for this workspace." }
                    }
                },
                CustomerScreen::LegalEnroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                    }
                    if let (Some(legal), Some(enroll_token)) = (port.legal_port(), token.clone()) {
                        div {
                            CusLegalEnrollView { legal: CusLegal(legal), token: enroll_token }
                        }
                    } else if !token_ready {
                        p { class: "fx-muted", "Enter an invitation token to enroll." }
                    } else {
                        p { class: "fx-muted", "Legal enrollment is unavailable for this workspace." }
                    }
                },
                CustomerScreen::Tickets => rsx! {
                    if let Some(tickets) = port.ticket_port() {
                        CusTicketListView { tickets: CusTicket(tickets), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Support tickets are unavailable for this workspace." }
                    }
                },
                CustomerScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_pick.set(customer_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let (Some(tickets), Some(id)) = (port.ticket_port(), ticket.clone()) {
                        div { key: "customer-ticket-{id}",
                            CusTicketView { tickets: CusTicket(tickets), slug: slug.clone(), id }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket record." }
                    }
                },
                CustomerScreen::Booking => rsx! {
                    if let Some(booking) = port.booking_port() {
                        CusBookingView { booking: CusBooking(booking), slug: slug.clone() }
                    } else {
                        p { class: "fx-muted", "Online booking is unavailable for this workspace." }
                    }
                },
                CustomerScreen::PortalEnroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                    }
                    if let (Some(enroll), Some(enroll_token)) = (port.portal_enroll_port(), token.clone()) {
                        div {
                            CusEnrollView { enroll: CusEnroll(enroll), token: enroll_token }
                        }
                    } else if !token_ready {
                        p { class: "fx-muted", "Enter an invitation token to enroll." }
                    } else {
                        p { class: "fx-muted", "Portal enrollment is unavailable for this workspace." }
                    }
                },
                CustomerScreen::PublicForm => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{form_value}",
                            placeholder: "Form ID",
                            aria_label: "Form ID",
                            oninput: move |evt| form_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: customer_id(&form_value).is_none(),
                            onclick: move |_| form_pick.set(customer_id(&form_text.read())),
                            "Open form"
                        }
                    }
                    if let (Some(forms), Some(id)) = (port.form_port(), form.clone()) {
                        div { key: "customer-public-form-{id}",
                            CusFormView { forms: CusForm(forms), config: erpx_customer_product_ui::PublicFormConfig::new(String::new(), slug.clone(), id) }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a form ID to open the public form." }
                    }
                },
                CustomerScreen::PublicRoute => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{route_value}",
                            placeholder: "Public route",
                            aria_label: "Public route",
                            oninput: move |evt| route_text.set(evt.value()),
                        }
                    }
                    match erpx_customer_product_ui::PublicRoute::parse(route_value.trim()) {
                        Ok(route) if route.scoped_to(&slug) => rsx! {
                            div { key: "customer-public-route-{route_value}",
                                CusPublicRouteView { port: CustomerPort(port.clone()), slug: slug.clone(), route }
                            }
                        },
                        _ => rsx! {
                            { erpx_customer_product_ui::CustomerRouteUnavailable() }
                        },
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct LegalPort(Arc<dyn erpx_legal_product_ui::LegalPort>);

impl PartialEq for LegalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_legal_port(held: Option<erpx_client::Context>) -> LegalPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_legal_product_ui::HttpLegalPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    LegalPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LegalScreen {
    Home,
    Deadlines,
    Mine,
    Citations,
    Citation,
    Knowledge,
    Laws,
    Thailand,
    Reports,
    Releases,
    Requests,
    Matters,
    Contracts,
    Kinds,
    Create,
    Record,
}

fn legal_id(text: &str) -> Option<String> {
    erpx_legal_product_ui::checked_target(text)
}

#[cfg(test)]
#[test]
fn legal_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(legal_id("  r1  "), Some("r1".to_owned()));
    assert_eq!(legal_id(""), None);
    assert_eq!(legal_id("   "), None);
    assert_eq!(legal_id("r\n1"), None);
    assert_eq!(legal_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(legal_id(&"x".repeat(201)), None);
}

#[component]
fn LegalHomeView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::LegalHome(port.0, slug)
}

#[component]
fn LegalDeadlineListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::DeadlineList(port.0, slug)
}

#[component]
fn LegalMineListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::MineList(port.0, slug)
}

#[component]
fn LegalCitationListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::CitationList(port.0, slug)
}

#[component]
fn LegalCitationRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::CitationRecord(port.0, slug, id)
}

#[component]
fn LegalKnowledgeListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::KnowledgeList(port.0, slug)
}

#[component]
fn LegalLawsListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::LawsList(port.0, slug)
}

#[component]
fn LegalThailandListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ThailandList(port.0, slug)
}

#[component]
fn LegalReportsListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ReportsList(port.0, slug)
}

#[component]
fn LegalReleasesListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ReleasesList(port.0, slug)
}

#[component]
fn LegalRequestListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::RequestList(port.0, slug)
}

#[component]
fn LegalMatterListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::MatterList(port.0, slug)
}

#[component]
fn LegalContractListView(port: LegalPort, slug: String) -> Element {
    erpx_legal_product_ui::ContractList(port.0, slug)
}

#[component]
fn LegalKindListView(port: LegalPort, slug: String, kind: &'static str) -> Element {
    erpx_legal_product_ui::KindList(port.0, slug, kind)
}

#[component]
fn LegalKindCreateView(port: LegalPort, slug: String, kind: &'static str) -> Element {
    erpx_legal_product_ui::KindCreate(port.0, slug, kind)
}

#[component]
fn LegalRequestRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::RequestRecord(port.0, slug, id)
}

#[component]
fn LegalMatterRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::MatterRecord(port.0, slug, id)
}

#[component]
fn LegalContractRecordView(port: LegalPort, slug: String, id: String) -> Element {
    erpx_legal_product_ui::ContractRecord(port.0, slug, id)
}

#[component]
fn LegalKindRecordView(port: LegalPort, slug: String, kind: &'static str, id: String) -> Element {
    erpx_legal_product_ui::KindRecord(port.0, slug, kind, id)
}

#[component]
fn LegalPanel(port: LegalPort, slug: String) -> Element {
    let mut screen = use_signal(|| LegalScreen::Home);
    let mut kind_pick = use_signal(|| "request");
    let mut record_text = use_signal(String::new);
    let mut record_pick = use_signal(|| None::<String>);
    let mut citation_text = use_signal(String::new);
    let mut citation_pick = use_signal(|| None::<String>);
    let now = *screen.read();
    let kind_now = *kind_pick.read();
    let record_value = record_text.read().clone();
    let citation_value = citation_text.read().clone();
    let record = record_pick.read().clone();
    let citation = citation_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Legal",
            nav { class: "fx-tiles", aria_label: "Legal screens",
                button {
                    class: if now == LegalScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Home { "true" } else { "false" },
                    aria_label: "Open legal home",
                    onclick: move |_| screen.set(LegalScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Deadlines { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Deadlines { "true" } else { "false" },
                    aria_label: "Open deadlines",
                    onclick: move |_| screen.set(LegalScreen::Deadlines),
                    span { class: "fx-tile-label", "Deadlines" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Mine { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Mine { "true" } else { "false" },
                    aria_label: "Open my legal work",
                    onclick: move |_| screen.set(LegalScreen::Mine),
                    span { class: "fx-tile-label", "Mine" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Citations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Citations { "true" } else { "false" },
                    aria_label: "Open citations",
                    onclick: move |_| screen.set(LegalScreen::Citations),
                    span { class: "fx-tile-label", "Citations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Citation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Citation { "true" } else { "false" },
                    aria_label: "Open citation record",
                    onclick: move |_| screen.set(LegalScreen::Citation),
                    span { class: "fx-tile-label", "Citation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Knowledge { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Knowledge { "true" } else { "false" },
                    aria_label: "Open knowledge",
                    onclick: move |_| screen.set(LegalScreen::Knowledge),
                    span { class: "fx-tile-label", "Knowledge" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Laws { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Laws { "true" } else { "false" },
                    aria_label: "Open laws",
                    onclick: move |_| screen.set(LegalScreen::Laws),
                    span { class: "fx-tile-label", "Laws" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Thailand { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Thailand { "true" } else { "false" },
                    aria_label: "Open Thailand",
                    onclick: move |_| screen.set(LegalScreen::Thailand),
                    span { class: "fx-tile-label", "Thailand" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Reports { "true" } else { "false" },
                    aria_label: "Open reports",
                    onclick: move |_| screen.set(LegalScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Releases { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Releases { "true" } else { "false" },
                    aria_label: "Open releases",
                    onclick: move |_| screen.set(LegalScreen::Releases),
                    span { class: "fx-tile-label", "Releases" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Requests { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Requests { "true" } else { "false" },
                    aria_label: "Open requests",
                    onclick: move |_| screen.set(LegalScreen::Requests),
                    span { class: "fx-tile-label", "Requests" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Matters { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Matters { "true" } else { "false" },
                    aria_label: "Open matters",
                    onclick: move |_| screen.set(LegalScreen::Matters),
                    span { class: "fx-tile-label", "Matters" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Contracts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Contracts { "true" } else { "false" },
                    aria_label: "Open contracts",
                    onclick: move |_| screen.set(LegalScreen::Contracts),
                    span { class: "fx-tile-label", "Contracts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Kinds { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Kinds { "true" } else { "false" },
                    aria_label: "Open legal kinds",
                    onclick: move |_| screen.set(LegalScreen::Kinds),
                    span { class: "fx-tile-label", "Kinds" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Create { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Create { "true" } else { "false" },
                    aria_label: "Open create record",
                    onclick: move |_| screen.set(LegalScreen::Create),
                    span { class: "fx-tile-label", "Create" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LegalScreen::Record { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LegalScreen::Record { "true" } else { "false" },
                    aria_label: "Open legal record",
                    onclick: move |_| screen.set(LegalScreen::Record),
                    span { class: "fx-tile-label", "Record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                LegalScreen::Home => rsx! {
                    LegalHomeView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Deadlines => rsx! {
                    LegalDeadlineListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Mine => rsx! {
                    LegalMineListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Citations => rsx! {
                    LegalCitationListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Citation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{citation_value}",
                            placeholder: "Citation source ID",
                            aria_label: "Citation source ID",
                            oninput: move |evt| citation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_id(&citation_value).is_none(),
                            onclick: move |_| citation_pick.set(legal_id(&citation_text.read())),
                            "Open citation"
                        }
                    }
                    if let Some(id) = &citation {
                        div { key: "legal-citation-{id}",
                            LegalCitationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a citation source ID to open the citation." }
                    }
                },
                LegalScreen::Knowledge => rsx! {
                    LegalKnowledgeListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Laws => rsx! {
                    LegalLawsListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Thailand => rsx! {
                    LegalThailandListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Reports => rsx! {
                    LegalReportsListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Releases => rsx! {
                    LegalReleasesListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Requests => rsx! {
                    LegalRequestListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Matters => rsx! {
                    LegalMatterListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Contracts => rsx! {
                    LegalContractListView { port: port.clone(), slug: slug.clone() }
                },
                LegalScreen::Kinds => rsx! {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)}",
                                onclick: move |_| kind_pick.set(kind),
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                            }
                        }
                    }
                    div { key: "legal-kind-{kind_now}",
                        LegalKindListView { port: port.clone(), slug: slug.clone(), kind: kind_now }
                    }
                },
                LegalScreen::Create => rsx! {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)}",
                                onclick: move |_| kind_pick.set(kind),
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                            }
                        }
                    }
                    div { key: "legal-create-{kind_now}",
                        LegalKindCreateView { port: port.clone(), slug: slug.clone(), kind: kind_now }
                    }
                },
                LegalScreen::Record => rsx! {
                    div { class: "fx-tiles", role: "group", aria_label: "Legal record kinds",
                        for kind in erpx_legal_product_ui::KINDS {
                            button {
                                key: "{kind}",
                                class: if kind_now == kind { "fx-tile fx-tile-active" } else { "fx-tile" },
                                aria_pressed: if kind_now == kind { "true" } else { "false" },
                                aria_label: "Open {erpx_legal_product_ui::kind_title(kind)} record",
                                onclick: move |_| {
                                    kind_pick.set(kind);
                                    record_pick.set(None);
                                },
                                span { class: "fx-tile-label", "{erpx_legal_product_ui::kind_title(kind)}" }
                                span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                            }
                        }
                    }
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{record_value}",
                            placeholder: "Record number",
                            aria_label: "Record number",
                            oninput: move |evt| record_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: legal_id(&record_value).is_none(),
                            onclick: move |_| record_pick.set(legal_id(&record_text.read())),
                            "Open record"
                        }
                    }
                    if let Some(id) = &record {
                        match kind_now {
                            "request" => rsx! {
                                div { key: "legal-record-request-{id}",
                                    LegalRequestRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                }
                            },
                            "matter" => rsx! {
                                div { key: "legal-record-matter-{id}",
                                    LegalMatterRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                }
                            },
                            "contract" => rsx! {
                                div { key: "legal-record-contract-{id}",
                                    LegalContractRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                                }
                            },
                            kind => rsx! {
                                div { key: "legal-record-{kind}-{id}",
                                    LegalKindRecordView { port: port.clone(), slug: slug.clone(), kind, id: id.clone() }
                                }
                            },
                        }
                    } else {
                        p { class: "fx-muted", "Enter a record number to open the record." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct PortalPort(Arc<dyn erpx_portal_product_ui::PortalPort>);

impl PartialEq for PortalPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_portal_port(held: Option<erpx_client::Context>) -> PortalPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let http = erpx_portal_product_ui::HttpPortalPort::new(base, slug, headers, transport);
    PortalPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PortalScreen {
    Home,
    Tickets,
    Ticket,
    Enroll,
    EnrollNotice,
}

fn portal_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control))
        .then(|| id.to_owned())
}

fn portal_token(text: &str) -> Option<String> {
    let token = text.trim();
    (!token.is_empty() && token.chars().count() <= 2048 && !token.chars().any(char::is_control))
        .then(|| token.to_owned())
}

#[cfg(test)]
#[test]
fn portal_id_trims_and_rejects_empty() {
    assert_eq!(portal_id("  tb-1  "), Some("tb-1".to_owned()));
    assert_eq!(portal_id(""), None);
    assert_eq!(portal_id("   "), None);
    assert_eq!(portal_id("a\nb"), None);
    assert_eq!(portal_id(&"x".repeat(201)), None);
    assert_eq!(portal_id(&"x".repeat(200)), Some("x".repeat(200)));
}

#[cfg(test)]
#[test]
fn portal_token_trims_and_bounds_length() {
    assert_eq!(portal_token("  tok-1  "), Some("tok-1".to_owned()));
    assert_eq!(portal_token(""), None);
    assert_eq!(portal_token("   "), None);
    assert_eq!(portal_token("a\nb"), None);
    assert_eq!(portal_token(&"x".repeat(2049)), None);
    assert_eq!(portal_token(&"x".repeat(2048)), Some("x".repeat(2048)));
}

#[component]
fn PortalHomeView(port: PortalPort, slug: String) -> Element {
    erpx_portal_product_ui::PortalHome(port.0, slug)
}

#[component]
fn PortalTicketListView(port: PortalPort, slug: String) -> Element {
    erpx_portal_product_ui::TicketList(port.0, slug)
}

#[component]
fn PortalTicketRecordView(port: PortalPort, slug: String, id: String) -> Element {
    erpx_portal_product_ui::TicketRecord(port.0, slug, id)
}

#[component]
fn PortalEnrollView(port: PortalPort, token: String, verified: bool) -> Element {
    erpx_portal_product_ui::EnrollForm(port.0, token, verified)
}

#[component]
fn PortalEnrollNoticeView(verified: bool) -> Element {
    erpx_portal_product_ui::EnrollNotice(verified)
}

#[component]
fn PortalPanel(port: PortalPort, slug: String) -> Element {
    let mut screen = use_signal(|| PortalScreen::Home);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_pick = use_signal(|| None::<String>);
    let mut enroll_text = use_signal(String::new);
    let mut enroll_pick = use_signal(|| None::<String>);
    let mut verified = use_signal(|| false);
    let now = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let enroll_value = enroll_text.read().clone();
    let ticket = ticket_pick.read().clone();
    let enroll = enroll_pick.read().clone();
    let verified_now = *verified.read();
    rsx! {
        section { class: "fx-card", aria_label: "Customer portal",
            nav { class: "fx-tiles", aria_label: "Customer portal screens",
                button {
                    class: if now == PortalScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Home { "true" } else { "false" },
                    aria_label: "Open customer documents",
                    onclick: move |_| screen.set(PortalScreen::Home),
                    span { class: "fx-tile-label", "Documents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PortalScreen::Tickets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Tickets { "true" } else { "false" },
                    aria_label: "Open support tickets",
                    onclick: move |_| screen.set(PortalScreen::Tickets),
                    span { class: "fx-tile-label", "Tickets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PortalScreen::Ticket { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Ticket { "true" } else { "false" },
                    aria_label: "Open support ticket",
                    onclick: move |_| screen.set(PortalScreen::Ticket),
                    span { class: "fx-tile-label", "Ticket" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PortalScreen::Enroll { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::Enroll { "true" } else { "false" },
                    aria_label: "Open portal enrollment",
                    onclick: move |_| screen.set(PortalScreen::Enroll),
                    span { class: "fx-tile-label", "Enroll" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PortalScreen::EnrollNotice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PortalScreen::EnrollNotice { "true" } else { "false" },
                    aria_label: "Open enrollment notice",
                    onclick: move |_| screen.set(PortalScreen::EnrollNotice),
                    span { class: "fx-tile-label", "Enroll notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            if now == PortalScreen::Enroll || now == PortalScreen::EnrollNotice {
                label {
                    input {
                        r#type: "checkbox",
                        checked: verified_now,
                        aria_label: "Email verified",
                        onclick: move |_| {
                            let current = *verified.read();
                            verified.set(!current);
                        },
                    }
                    " Email verified"
                }
            }
            match now {
                PortalScreen::Home => rsx! {
                    PortalHomeView { port: port.clone(), slug: slug.clone() }
                },
                PortalScreen::Tickets => rsx! {
                    PortalTicketListView { port: port.clone(), slug: slug.clone() }
                },
                PortalScreen::Ticket => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: portal_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_pick.set(portal_id(&ticket_text.read())),
                            "Open ticket"
                        }
                    }
                    if let Some(id) = &ticket {
                        div { key: "portal-ticket-{id}",
                            PortalTicketRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the ticket." }
                    }
                },
                PortalScreen::Enroll => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "password",
                            value: "{enroll_value}",
                            placeholder: "Invitation token",
                            aria_label: "Invitation token",
                            autocomplete: "off",
                            oninput: move |evt| enroll_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: portal_token(&enroll_value).is_none(),
                            onclick: move |_| enroll_pick.set(portal_token(&enroll_text.read())),
                            "Open enrollment"
                        }
                    }
                    if let Some(token) = &enroll {
                        div { key: "portal-enroll-{token}",
                            PortalEnrollView { port: port.clone(), token: token.clone(), verified: verified_now }
                        }
                    } else {
                        p { class: "fx-muted", "Enter the invitation token to open enrollment." }
                    }
                },
                PortalScreen::EnrollNotice => rsx! {
                    PortalEnrollNoticeView { verified: verified_now }
                },
            }
        }
    }
}

#[derive(Clone)]
struct ItPort {
    port: Arc<dyn erpx_it_product_ui::ItPort>,
    approvals: Arc<dyn erpx_it_product_ui::ApprovalPort>,
    executive: Arc<dyn erpx_it_product_ui::ExecutivePort>,
    usage: Arc<dyn erpx_it_product_ui::UsagePort>,
}

impl PartialEq for ItPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.port, &other.port)
    }
}

fn live_it_port(held: Option<erpx_client::Context>) -> ItPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_it_product_ui::HttpItPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let http = Arc::new(http);
    ItPort {
        port: http.clone(),
        approvals: http.clone(),
        executive: http.clone(),
        usage: http,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItScreen {
    Home,
    Entries,
    Entry,
    Assignments,
    Assignment,
    Agents,
    Agent,
    AccessSetup,
    Approvals,
    ApprovalRecord,
    AiProviders,
    Notifications,
    ExecutiveReports,
    ExecutiveRecord,
    Readiness,
    Usage,
    UsageRecord,
    PlatformUsage,
    Suite,
}

fn it_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty() && id.chars().count() <= 200 && !id.chars().any(char::is_control)).then(|| id.to_owned())
}

fn it_agent(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = it_id(id)?;
    (erpx_it_product_ui::AgentKind::parse(kind).is_some() && erpx_it_product_ui::agent_id_ok(&id))
        .then(|| (kind.to_owned(), id))
}

fn it_approval(kind: &str, id: &str) -> Option<(String, String)> {
    let kind = kind.trim();
    let id = id.trim();
    (erpx_it_product_ui::evidence_query_ok(kind, id)).then(|| (kind.to_owned(), id.to_owned()))
}

fn it_usage(month: &str, id: &str) -> Option<(String, String)> {
    let month = month.trim();
    let id = id.trim();
    let item_ok = !id.is_empty()
        && id.chars().count() <= 512
        && !id.chars().any(char::is_control)
        && !id.chars().any(char::is_whitespace);
    (erpx_it_product_ui::usage::usage_month_ok(month) && item_ok)
        .then(|| (month.to_owned(), id.to_owned()))
}

fn it_month() -> String {
    erpx_it_product_ui::screens::bangkok_month_at(now_millis() / 1000)
}

#[cfg(test)]
#[test]
fn it_id_trims_and_rejects_empty() {
    assert_eq!(it_id("  person:p-1  "), Some("person:p-1".to_owned()));
    assert_eq!(it_id(""), None);
    assert_eq!(it_id("   "), None);
    assert_eq!(it_id("a\nb"), None);
    assert_eq!(it_id(&"x".repeat(201)), None);
    assert_eq!(it_id(&"x".repeat(200)), Some("x".repeat(200)));
}

#[cfg(test)]
#[test]
fn it_pair_lookups_need_valid_kind_and_id() {
    assert_eq!(
        it_agent(" agent_version ", " av-1 "),
        Some(("agent_version".to_owned(), "av-1".to_owned()))
    );
    assert_eq!(it_agent("bogus", "av-1"), None);
    assert_eq!(it_agent("agent_version", ""), None);
    assert_eq!(
        it_approval(" expense ", "rec-1"),
        Some(("expense".to_owned(), "rec-1".to_owned()))
    );
    assert_eq!(it_approval("bogus", "rec-1"), None);
    assert_eq!(it_approval("expense", "has space"), None);
    assert_eq!(
        it_usage(" 2026-12 ", "item-1"),
        Some(("2026-12".to_owned(), "item-1".to_owned()))
    );
    assert_eq!(it_usage("2026-13", "item-1"), None);
    assert_eq!(it_usage("2026-12", ""), None);
    assert_eq!(it_usage("2026-12", "has space"), None);
}

#[component]
fn ItHomeView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ItHome(port.port, slug)
}

#[component]
fn ItEntryListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::EntryList(port.port, slug)
}

#[component]
fn ItEntryRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::EntryRecord(port.port, slug, id)
}

#[component]
fn ItAssignmentListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AssignmentList(port.port, slug)
}

#[component]
fn ItAssignmentRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::AssignmentRecord(port.port, slug, id)
}

#[component]
fn ItAgentListView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AgentList(port.port, slug)
}

#[component]
fn ItAgentRecordView(port: ItPort, slug: String, kind: String, id: String) -> Element {
    erpx_it_product_ui::AgentRecord(port.port, slug, kind, id)
}

#[component]
fn ItAccessSetupView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AccessSetup(port.port, slug)
}

#[component]
fn ItApprovalsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ApprovalSection(port.port, slug)
}

#[component]
fn ItApprovalRecordView(port: ItPort, slug: String, kind: String, id: String) -> Element {
    erpx_it_product_ui::ApprovalRecord(port.approvals, slug, kind, id)
}

#[component]
fn ItAiProvidersView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::AiAdminSection(port.port, slug)
}

#[component]
fn ItNotificationsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::NotificationsSection(port.port, slug)
}

#[component]
fn ItExecutiveReportsView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ExecutiveSection(port.port, slug)
}

#[component]
fn ItExecutiveRecordView(port: ItPort, slug: String, id: String) -> Element {
    erpx_it_product_ui::ExecutiveRecord(port.executive, slug, id)
}

#[component]
fn ItReadinessView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ReadinessSection(port.port, slug)
}

#[component]
fn ItUsageView(port: ItPort, slug: String, month: String) -> Element {
    erpx_it_product_ui::UsageSection(port.port, slug, month)
}

#[component]
fn ItUsageRecordView(port: ItPort, slug: String, month: String, id: String) -> Element {
    erpx_it_product_ui::UsageRecord(port.usage, slug, month, id)
}

#[component]
fn ItPlatformUsageView(port: ItPort, month: String) -> Element {
    erpx_it_product_ui::PlatformUsageList(port.usage, month)
}

#[component]
fn ItSuiteView(port: ItPort, slug: String) -> Element {
    erpx_it_product_ui::ItSuite(port.port, slug)
}

#[component]
fn ItPanel(port: ItPort, slug: String) -> Element {
    let mut screen = use_signal(|| ItScreen::Home);
    let mut entry_text = use_signal(String::new);
    let mut entry_id = use_signal(|| None::<String>);
    let mut assignment_text = use_signal(String::new);
    let mut assignment_id = use_signal(|| None::<String>);
    let mut agent_kind_text = use_signal(String::new);
    let mut agent_id_text = use_signal(String::new);
    let mut agent_pick = use_signal(|| None::<(String, String)>);
    let mut approval_kind_text = use_signal(String::new);
    let mut approval_id_text = use_signal(String::new);
    let mut approval_pick = use_signal(|| None::<(String, String)>);
    let mut executive_text = use_signal(String::new);
    let mut executive_id = use_signal(|| None::<String>);
    let mut record_month_text = use_signal(it_month);
    let mut usage_item_text = use_signal(String::new);
    let mut usage_pick = use_signal(|| None::<(String, String)>);
    let seed_month = use_signal(it_month);
    let now = *screen.read();
    let entry_value = entry_text.read().clone();
    let assignment_value = assignment_text.read().clone();
    let agent_kind_value = agent_kind_text.read().clone();
    let agent_id_value = agent_id_text.read().clone();
    let approval_kind_value = approval_kind_text.read().clone();
    let approval_id_value = approval_id_text.read().clone();
    let executive_value = executive_text.read().clone();
    let record_month_value = record_month_text.read().clone();
    let usage_item_value = usage_item_text.read().clone();
    let entry = entry_id.read().clone();
    let assignment = assignment_id.read().clone();
    let agent = agent_pick.read().clone();
    let approval = approval_pick.read().clone();
    let executive = executive_id.read().clone();
    let usage = usage_pick.read().clone();
    let month_seed = seed_month.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Technology",
            nav { class: "fx-tiles", aria_label: "Technology screens",
                button {
                    class: if now == ItScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Home { "true" } else { "false" },
                    aria_label: "Open technology home",
                    onclick: move |_| screen.set(ItScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Entries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Entries { "true" } else { "false" },
                    aria_label: "Open entries",
                    onclick: move |_| screen.set(ItScreen::Entries),
                    span { class: "fx-tile-label", "Entries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Entry { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Entry { "true" } else { "false" },
                    aria_label: "Open entry",
                    onclick: move |_| screen.set(ItScreen::Entry),
                    span { class: "fx-tile-label", "Entry" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Assignments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Assignments { "true" } else { "false" },
                    aria_label: "Open assignments",
                    onclick: move |_| screen.set(ItScreen::Assignments),
                    span { class: "fx-tile-label", "Assignments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Assignment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Assignment { "true" } else { "false" },
                    aria_label: "Open assignment",
                    onclick: move |_| screen.set(ItScreen::Assignment),
                    span { class: "fx-tile-label", "Assignment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Agents { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Agents { "true" } else { "false" },
                    aria_label: "Open agents",
                    onclick: move |_| screen.set(ItScreen::Agents),
                    span { class: "fx-tile-label", "Agents" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Agent { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Agent { "true" } else { "false" },
                    aria_label: "Open agent",
                    onclick: move |_| screen.set(ItScreen::Agent),
                    span { class: "fx-tile-label", "Agent" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::AccessSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::AccessSetup { "true" } else { "false" },
                    aria_label: "Open access setup",
                    onclick: move |_| screen.set(ItScreen::AccessSetup),
                    span { class: "fx-tile-label", "Access setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Approvals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Approvals { "true" } else { "false" },
                    aria_label: "Open approvals",
                    onclick: move |_| screen.set(ItScreen::Approvals),
                    span { class: "fx-tile-label", "Approvals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::ApprovalRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ApprovalRecord { "true" } else { "false" },
                    aria_label: "Open approval record",
                    onclick: move |_| screen.set(ItScreen::ApprovalRecord),
                    span { class: "fx-tile-label", "Approval record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::AiProviders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::AiProviders { "true" } else { "false" },
                    aria_label: "Open AI providers",
                    onclick: move |_| screen.set(ItScreen::AiProviders),
                    span { class: "fx-tile-label", "AI providers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open notifications",
                    onclick: move |_| screen.set(ItScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::ExecutiveReports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ExecutiveReports { "true" } else { "false" },
                    aria_label: "Open executive reports",
                    onclick: move |_| screen.set(ItScreen::ExecutiveReports),
                    span { class: "fx-tile-label", "Executive reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::ExecutiveRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::ExecutiveRecord { "true" } else { "false" },
                    aria_label: "Open executive record",
                    onclick: move |_| screen.set(ItScreen::ExecutiveRecord),
                    span { class: "fx-tile-label", "Executive record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Readiness { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Readiness { "true" } else { "false" },
                    aria_label: "Open readiness",
                    onclick: move |_| screen.set(ItScreen::Readiness),
                    span { class: "fx-tile-label", "Readiness" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Usage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Usage { "true" } else { "false" },
                    aria_label: "Open usage",
                    onclick: move |_| screen.set(ItScreen::Usage),
                    span { class: "fx-tile-label", "Usage" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::UsageRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::UsageRecord { "true" } else { "false" },
                    aria_label: "Open usage record",
                    onclick: move |_| screen.set(ItScreen::UsageRecord),
                    span { class: "fx-tile-label", "Usage record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::PlatformUsage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::PlatformUsage { "true" } else { "false" },
                    aria_label: "Open platform usage",
                    onclick: move |_| screen.set(ItScreen::PlatformUsage),
                    span { class: "fx-tile-label", "Platform usage" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ItScreen::Suite { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ItScreen::Suite { "true" } else { "false" },
                    aria_label: "Open suite",
                    onclick: move |_| screen.set(ItScreen::Suite),
                    span { class: "fx-tile-label", "Suite" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                ItScreen::Home => rsx! {
                    ItHomeView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Entries => rsx! {
                    ItEntryListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Entry => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{entry_value}",
                            placeholder: "Entry id",
                            aria_label: "Entry id",
                            oninput: move |evt| entry_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&entry_value).is_none(),
                            onclick: move |_| entry_id.set(it_id(&entry_text.read())),
                            "Open entry"
                        }
                    }
                    if let Some(id) = &entry {
                        div { key: "{id}",
                            ItEntryRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an entry id to open the entry." }
                    }
                },
                ItScreen::Assignments => rsx! {
                    ItAssignmentListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Assignment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{assignment_value}",
                            placeholder: "Assignment id",
                            aria_label: "Assignment id",
                            oninput: move |evt| assignment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&assignment_value).is_none(),
                            onclick: move |_| assignment_id.set(it_id(&assignment_text.read())),
                            "Open assignment"
                        }
                    }
                    if let Some(id) = &assignment {
                        div { key: "{id}",
                            ItAssignmentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an assignment id to open the assignment." }
                    }
                },
                ItScreen::Agents => rsx! {
                    ItAgentListView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Agent => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{agent_kind_value}",
                            placeholder: "Agent kind",
                            aria_label: "Agent kind",
                            oninput: move |evt| agent_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{agent_id_value}",
                            placeholder: "Agent id",
                            aria_label: "Agent id",
                            oninput: move |evt| agent_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_agent(&agent_kind_value, &agent_id_value).is_none(),
                            onclick: move |_| {
                                agent_pick.set(it_agent(&agent_kind_text.read(), &agent_id_text.read()))
                            },
                            "Open agent"
                        }
                    }
                    if let Some((kind, id)) = &agent {
                        div { key: "{kind}-{id}",
                            ItAgentRecordView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an agent kind and id to open the agent." }
                    }
                },
                ItScreen::AccessSetup => rsx! {
                    ItAccessSetupView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Approvals => rsx! {
                    ItApprovalsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ApprovalRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{approval_kind_value}",
                            placeholder: "Approval kind",
                            aria_label: "Approval kind",
                            oninput: move |evt| approval_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{approval_id_value}",
                            placeholder: "Record id",
                            aria_label: "Record id",
                            oninput: move |evt| approval_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_approval(&approval_kind_value, &approval_id_value).is_none(),
                            onclick: move |_| {
                                approval_pick.set(it_approval(&approval_kind_text.read(), &approval_id_text.read()))
                            },
                            "Open approval record"
                        }
                    }
                    if let Some((kind, id)) = &approval {
                        div { key: "{kind}-{id}",
                            ItApprovalRecordView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an approval kind and record id to open the approval record." }
                    }
                },
                ItScreen::AiProviders => rsx! {
                    ItAiProvidersView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Notifications => rsx! {
                    ItNotificationsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ExecutiveReports => rsx! {
                    ItExecutiveReportsView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::ExecutiveRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{executive_value}",
                            placeholder: "Executive record id",
                            aria_label: "Executive record id",
                            oninput: move |evt| executive_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_id(&executive_value).is_none(),
                            onclick: move |_| executive_id.set(it_id(&executive_text.read())),
                            "Open executive record"
                        }
                    }
                    if let Some(id) = &executive {
                        div { key: "{id}",
                            ItExecutiveRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an executive record id to open the executive record." }
                    }
                },
                ItScreen::Readiness => rsx! {
                    ItReadinessView { port: port.clone(), slug: slug.clone() }
                },
                ItScreen::Usage => rsx! {
                    ItUsageView { port: port.clone(), slug: slug.clone(), month: month_seed.clone() }
                },
                ItScreen::UsageRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{record_month_value}",
                            placeholder: "Month (YYYY-MM)",
                            aria_label: "Month (YYYY-MM)",
                            oninput: move |evt| record_month_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{usage_item_value}",
                            placeholder: "Item id",
                            aria_label: "Item id",
                            oninput: move |evt| usage_item_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: it_usage(&record_month_value, &usage_item_value).is_none(),
                            onclick: move |_| {
                                usage_pick.set(it_usage(&record_month_text.read(), &usage_item_text.read()))
                            },
                            "Open usage record"
                        }
                    }
                    if let Some((month, id)) = &usage {
                        div { key: "{month}-{id}",
                            ItUsageRecordView { port: port.clone(), slug: slug.clone(), month: month.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a month and item id to open the usage record." }
                    }
                },
                ItScreen::PlatformUsage => rsx! {
                    ItPlatformUsageView { port: port.clone(), month: month_seed.clone() }
                },
                ItScreen::Suite => rsx! {
                    ItSuiteView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct PeoplePort(Arc<dyn erpx_people_product_ui::PeoplePort>);

impl PartialEq for PeoplePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_people_port(held: Option<erpx_client::Context>) -> PeoplePort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_people_product_ui::HttpPeoplePort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    PeoplePort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PeopleScreen {
    Home,
    People,
    Person,
    NewPerson,
    PersonManage,
    Runs,
    Run,
    Leave,
    Overtime,
    Payslips,
    RunPayslips,
    Payslip,
    Benefits,
    MyBenefits,
    Benefit,
    OrgDrafts,
    OrgDraft,
    OrgMoves,
    OrgMove,
    Roster,
    Relationships,
    HireHandoffs,
    HireHandoff,
    Advances,
    Advance,
    Recoveries,
    Recovery,
    Evaluations,
    Evaluation,
    HrSettings,
    Retirement,
    MoveBatch,
    PayrollDashboard,
    PayrollSettings,
    PayrollPosting,
    Explorer,
    CountryPacks,
    TimeEntries,
    LeaveAdmin,
    LifecycleOpen,
    LifecycleManage,
    HoldingTemplates,
    EvaluationGraph,
    Enrollments,
    BenefitPlan,
    Clearance,
    PayrollMonth,
    UsersAccessUsers,
    UsersAccessRoles,
    UsersAccessTeams,
    UsersAccessOrganizations,
    MoveReview,
    EngagementSetup,
    PayrollMappings,
}

fn people_id(text: &str) -> Option<String> {
    let id = text.trim();
    erpx_people_product_ui::record_id_ok(id).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn people_id_trims_and_rejects_blank_control_or_overlong_text() {
    assert_eq!(people_id("  person-1  "), Some("person-1".to_owned()));
    assert_eq!(people_id(""), None);
    assert_eq!(people_id("   "), None);
    assert_eq!(people_id("person\n1"), None);
    assert_eq!(people_id(&"x".repeat(200)), Some("x".repeat(200)));
    assert_eq!(people_id(&"x".repeat(201)), None);
}

#[component]
fn PplPeopleHomeView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PeopleHome(port.0, slug)
}

#[component]
fn PplPersonListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PersonList(port.0, slug)
}

#[component]
fn PplPersonRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PersonRecord(port.0, slug, id)
}

#[component]
fn PplPersonCreateView(port: PeoplePort, created: Callback<()>) -> Element {
    erpx_people_product_ui::PersonCreate(port.0, created)
}

#[component]
fn PplPersonManageFormView(port: PeoplePort, id: String) -> Element {
    erpx_people_product_ui::PersonManageForm(port.0, id)
}

#[component]
fn PplRunListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RunList(port.0, slug)
}

#[component]
fn PplRunRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RunRecord(port.0, slug, id)
}

#[component]
fn PplLeaveListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LeaveList(port.0, slug)
}

#[component]
fn PplOvertimeListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OvertimeList(port.0, slug)
}

#[component]
fn PplPayslipListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayslipList(port.0, slug)
}

#[component]
fn PplRunPayslipListView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RunPayslipList(port.0, slug, id)
}

#[component]
fn PplPayslipRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PayslipRecord(port.0, slug, id)
}

#[component]
fn PplBenefitsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::BenefitsList(port.0, slug)
}

#[component]
fn PplMyBenefitsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::MyBenefitsList(port.0, slug)
}

#[component]
fn PplBenefitRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::BenefitRecord(port.0, slug, id)
}

#[component]
fn PplOrgDraftListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OrgDraftList(port.0, slug)
}

#[component]
fn PplOrgDraftRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::OrgDraftRecord(port.0, slug, id)
}

#[component]
fn PplOrgMoveListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::OrgMoveList(port.0, slug)
}

#[component]
fn PplOrgMoveRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::OrgMoveRecord(port.0, slug, id)
}

#[component]
fn PplRosterListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RosterList(port.0, slug)
}

#[component]
fn PplRelationshipsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RelationshipsList(port.0, slug)
}

#[component]
fn PplHireHandoffListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HireHandoffList(port.0, slug)
}

#[component]
fn PplHireHandoffRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::HireHandoffRecord(port.0, slug, id)
}

#[component]
fn PplAdvanceListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::AdvanceList(port.0, slug)
}

#[component]
fn PplAdvanceRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::AdvanceRecord(port.0, slug, id)
}

#[component]
fn PplRecoveryListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RecoveryList(port.0, slug)
}

#[component]
fn PplRecoveryRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::RecoveryRecord(port.0, slug, id)
}

#[component]
fn PplEvaluationListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EvaluationList(port.0, slug)
}

#[component]
fn PplEvaluationRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::EvaluationRecord(port.0, slug, id)
}

#[component]
fn PplHrSettingsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HrSettingsList(port.0, slug)
}

#[component]
fn PplRetirementListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::RetirementList(port.0, slug)
}

#[component]
fn PplMoveBatchReviewView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::MoveBatchReview(port.0, slug)
}

#[component]
fn PplPayrollDashboardView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollDashboard(port.0, slug)
}

#[component]
fn PplPayrollSettingsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollSettings(port.0, slug)
}

#[component]
fn PplPayrollPostingView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollPosting(port.0, slug)
}

#[component]
fn PplExplorerListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::ExplorerList(port.0, slug)
}

#[component]
fn PplCountryPacksListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::CountryPacksList(port.0, slug)
}

#[component]
fn PplTimeEntriesView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::TimeEntries(port.0, slug)
}

#[component]
fn PplLeaveAdminView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LeaveAdmin(port.0, slug)
}

#[component]
fn PplLifecycleOpenView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LifecycleOpen(port.0, slug)
}

#[component]
fn PplLifecycleManageView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::LifecycleManage(port.0, slug)
}

#[component]
fn PplHoldingTemplatesListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::HoldingTemplatesList(port.0, slug)
}

#[component]
fn PplEvaluationGraphView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EvaluationGraph(port.0, slug)
}

#[component]
fn PplBenefitsEnrollmentsListView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::BenefitsEnrollmentsList(port.0, slug)
}

#[component]
fn PplBenefitPlanRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::BenefitPlanRecord(port.0, slug, id)
}

#[component]
fn PplClearanceRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::ClearanceRecord(port.0, slug, id)
}

#[component]
fn PplPayrollMonthRecordView(port: PeoplePort, slug: String, id: String) -> Element {
    erpx_people_product_ui::PayrollMonthRecord(port.0, slug, id)
}

#[component]
fn PplUsersAccessUsersView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessUsers(port.0, slug)
}

#[component]
fn PplUsersAccessRolesView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessRoles(port.0, slug)
}

#[component]
fn PplUsersAccessTeamsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessTeams(port.0, slug)
}

#[component]
fn PplUsersAccessOrganizationsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::UsersAccessOrganizations(port.0, slug)
}

#[component]
fn PplMoveReviewView(port: PeoplePort, slug: String, kind: String, id: String, target_kind: String, target_id: String) -> Element {
    erpx_people_product_ui::MoveReview(port.0, slug, kind, id, target_kind, target_id)
}

#[component]
fn PplEngagementSetupView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::EngagementSetup(port.0, slug)
}

#[component]
fn PplPayrollMappingsView(port: PeoplePort, slug: String) -> Element {
    erpx_people_product_ui::PayrollMappings(port.0, slug)
}

#[component]
fn PeoplePanel(port: PeoplePort, slug: String) -> Element {
    let mut screen = use_signal(|| PeopleScreen::Home);
    let mut person_text = use_signal(String::new);
    let mut person_id = use_signal(|| None::<String>);
    let mut manage_text = use_signal(String::new);
    let mut manage_id = use_signal(|| None::<String>);
    let mut run_text = use_signal(String::new);
    let mut run_id = use_signal(|| None::<String>);
    let mut run_payslips_text = use_signal(String::new);
    let mut run_payslips_id = use_signal(|| None::<String>);
    let mut payslip_text = use_signal(String::new);
    let mut payslip_id = use_signal(|| None::<String>);
    let mut benefit_text = use_signal(String::new);
    let mut benefit_id = use_signal(|| None::<String>);
    let mut org_draft_text = use_signal(String::new);
    let mut org_draft_id = use_signal(|| None::<String>);
    let mut org_move_text = use_signal(String::new);
    let mut org_move_id = use_signal(|| None::<String>);
    let mut hire_text = use_signal(String::new);
    let mut hire_id = use_signal(|| None::<String>);
    let mut advance_text = use_signal(String::new);
    let mut advance_id = use_signal(|| None::<String>);
    let mut recovery_text = use_signal(String::new);
    let mut recovery_id = use_signal(|| None::<String>);
    let mut evaluation_text = use_signal(String::new);
    let mut evaluation_id = use_signal(|| None::<String>);
    let mut benefit_plan_text = use_signal(String::new);
    let mut benefit_plan_id = use_signal(|| None::<String>);
    let mut clearance_text = use_signal(String::new);
    let mut clearance_id = use_signal(|| None::<String>);
    let mut payroll_month_text = use_signal(String::new);
    let mut payroll_month_id = use_signal(|| None::<String>);
    let mut move_kind_text = use_signal(String::new);
    let mut move_id_text = use_signal(String::new);
    let mut move_target_kind_text = use_signal(String::new);
    let mut move_target_id_text = use_signal(String::new);
    let mut move_held = use_signal(|| None::<(String, String, String, String)>);
    let created = Callback::new(move |_: ()| screen.set(PeopleScreen::People));
    let now = *screen.read();
    let person_value = person_text.read().clone();
    let manage_value = manage_text.read().clone();
    let run_value = run_text.read().clone();
    let run_payslips_value = run_payslips_text.read().clone();
    let payslip_value = payslip_text.read().clone();
    let benefit_value = benefit_text.read().clone();
    let org_draft_value = org_draft_text.read().clone();
    let org_move_value = org_move_text.read().clone();
    let hire_value = hire_text.read().clone();
    let advance_value = advance_text.read().clone();
    let recovery_value = recovery_text.read().clone();
    let evaluation_value = evaluation_text.read().clone();
    let benefit_plan_value = benefit_plan_text.read().clone();
    let clearance_value = clearance_text.read().clone();
    let payroll_month_value = payroll_month_text.read().clone();
    let move_kind_value = move_kind_text.read().clone();
    let move_id_value = move_id_text.read().clone();
    let move_target_kind_value = move_target_kind_text.read().clone();
    let move_target_id_value = move_target_id_text.read().clone();
    let person = person_id.read().clone();
    let manage = manage_id.read().clone();
    let run = run_id.read().clone();
    let run_payslips = run_payslips_id.read().clone();
    let payslip = payslip_id.read().clone();
    let benefit = benefit_id.read().clone();
    let org_draft = org_draft_id.read().clone();
    let org_move = org_move_id.read().clone();
    let hire = hire_id.read().clone();
    let advance = advance_id.read().clone();
    let recovery = recovery_id.read().clone();
    let evaluation = evaluation_id.read().clone();
    let benefit_plan = benefit_plan_id.read().clone();
    let clearance = clearance_id.read().clone();
    let payroll_month = payroll_month_id.read().clone();
    let move_review = move_held.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "People",
            nav { class: "fx-tiles", aria_label: "People screens",
                button {
                    class: if now == PeopleScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Home { "true" } else { "false" },
                    aria_label: "Open people home",
                    onclick: move |_| screen.set(PeopleScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::People { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::People { "true" } else { "false" },
                    aria_label: "Open people",
                    onclick: move |_| screen.set(PeopleScreen::People),
                    span { class: "fx-tile-label", "People" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Person { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Person { "true" } else { "false" },
                    aria_label: "Open person",
                    onclick: move |_| screen.set(PeopleScreen::Person),
                    span { class: "fx-tile-label", "Person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::NewPerson { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::NewPerson { "true" } else { "false" },
                    aria_label: "Open new person",
                    onclick: move |_| screen.set(PeopleScreen::NewPerson),
                    span { class: "fx-tile-label", "New person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PersonManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PersonManage { "true" } else { "false" },
                    aria_label: "Open manage person",
                    onclick: move |_| screen.set(PeopleScreen::PersonManage),
                    span { class: "fx-tile-label", "Manage person" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Runs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Runs { "true" } else { "false" },
                    aria_label: "Open payroll runs",
                    onclick: move |_| screen.set(PeopleScreen::Runs),
                    span { class: "fx-tile-label", "Payroll runs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Run { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Run { "true" } else { "false" },
                    aria_label: "Open payroll run",
                    onclick: move |_| screen.set(PeopleScreen::Run),
                    span { class: "fx-tile-label", "Payroll run" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Leave { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Leave { "true" } else { "false" },
                    aria_label: "Open leave",
                    onclick: move |_| screen.set(PeopleScreen::Leave),
                    span { class: "fx-tile-label", "Leave" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Overtime { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Overtime { "true" } else { "false" },
                    aria_label: "Open overtime",
                    onclick: move |_| screen.set(PeopleScreen::Overtime),
                    span { class: "fx-tile-label", "Overtime" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Payslips { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Payslips { "true" } else { "false" },
                    aria_label: "Open payslips",
                    onclick: move |_| screen.set(PeopleScreen::Payslips),
                    span { class: "fx-tile-label", "Payslips" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::RunPayslips { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::RunPayslips { "true" } else { "false" },
                    aria_label: "Open run payslips",
                    onclick: move |_| screen.set(PeopleScreen::RunPayslips),
                    span { class: "fx-tile-label", "Run payslips" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Payslip { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Payslip { "true" } else { "false" },
                    aria_label: "Open payslip",
                    onclick: move |_| screen.set(PeopleScreen::Payslip),
                    span { class: "fx-tile-label", "Payslip" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Benefits { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Benefits { "true" } else { "false" },
                    aria_label: "Open benefits",
                    onclick: move |_| screen.set(PeopleScreen::Benefits),
                    span { class: "fx-tile-label", "Benefits" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::MyBenefits { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MyBenefits { "true" } else { "false" },
                    aria_label: "Open my benefits",
                    onclick: move |_| screen.set(PeopleScreen::MyBenefits),
                    span { class: "fx-tile-label", "My benefits" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Benefit { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Benefit { "true" } else { "false" },
                    aria_label: "Open benefit",
                    onclick: move |_| screen.set(PeopleScreen::Benefit),
                    span { class: "fx-tile-label", "Benefit" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::OrgDrafts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgDrafts { "true" } else { "false" },
                    aria_label: "Open org drafts",
                    onclick: move |_| screen.set(PeopleScreen::OrgDrafts),
                    span { class: "fx-tile-label", "Org drafts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::OrgDraft { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgDraft { "true" } else { "false" },
                    aria_label: "Open org draft",
                    onclick: move |_| screen.set(PeopleScreen::OrgDraft),
                    span { class: "fx-tile-label", "Org draft" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::OrgMoves { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgMoves { "true" } else { "false" },
                    aria_label: "Open org moves",
                    onclick: move |_| screen.set(PeopleScreen::OrgMoves),
                    span { class: "fx-tile-label", "Org moves" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::OrgMove { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::OrgMove { "true" } else { "false" },
                    aria_label: "Open org move",
                    onclick: move |_| screen.set(PeopleScreen::OrgMove),
                    span { class: "fx-tile-label", "Org move" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Roster { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Roster { "true" } else { "false" },
                    aria_label: "Open roster",
                    onclick: move |_| screen.set(PeopleScreen::Roster),
                    span { class: "fx-tile-label", "Roster" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Relationships { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Relationships { "true" } else { "false" },
                    aria_label: "Open relationships",
                    onclick: move |_| screen.set(PeopleScreen::Relationships),
                    span { class: "fx-tile-label", "Relationships" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::HireHandoffs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HireHandoffs { "true" } else { "false" },
                    aria_label: "Open hire handoffs",
                    onclick: move |_| screen.set(PeopleScreen::HireHandoffs),
                    span { class: "fx-tile-label", "Hire handoffs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::HireHandoff { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HireHandoff { "true" } else { "false" },
                    aria_label: "Open hire handoff",
                    onclick: move |_| screen.set(PeopleScreen::HireHandoff),
                    span { class: "fx-tile-label", "Hire handoff" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Advances { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Advances { "true" } else { "false" },
                    aria_label: "Open advances",
                    onclick: move |_| screen.set(PeopleScreen::Advances),
                    span { class: "fx-tile-label", "Advances" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Advance { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Advance { "true" } else { "false" },
                    aria_label: "Open advance",
                    onclick: move |_| screen.set(PeopleScreen::Advance),
                    span { class: "fx-tile-label", "Advance" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Recoveries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Recoveries { "true" } else { "false" },
                    aria_label: "Open recoveries",
                    onclick: move |_| screen.set(PeopleScreen::Recoveries),
                    span { class: "fx-tile-label", "Recoveries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Recovery { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Recovery { "true" } else { "false" },
                    aria_label: "Open recovery",
                    onclick: move |_| screen.set(PeopleScreen::Recovery),
                    span { class: "fx-tile-label", "Recovery" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Evaluations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Evaluations { "true" } else { "false" },
                    aria_label: "Open evaluations",
                    onclick: move |_| screen.set(PeopleScreen::Evaluations),
                    span { class: "fx-tile-label", "Evaluations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Evaluation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Evaluation { "true" } else { "false" },
                    aria_label: "Open evaluation",
                    onclick: move |_| screen.set(PeopleScreen::Evaluation),
                    span { class: "fx-tile-label", "Evaluation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::HrSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HrSettings { "true" } else { "false" },
                    aria_label: "Open HR settings",
                    onclick: move |_| screen.set(PeopleScreen::HrSettings),
                    span { class: "fx-tile-label", "HR settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Retirement { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Retirement { "true" } else { "false" },
                    aria_label: "Open retirement",
                    onclick: move |_| screen.set(PeopleScreen::Retirement),
                    span { class: "fx-tile-label", "Retirement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::MoveBatch { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MoveBatch { "true" } else { "false" },
                    aria_label: "Open move batch",
                    onclick: move |_| screen.set(PeopleScreen::MoveBatch),
                    span { class: "fx-tile-label", "Move batch" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PayrollDashboard { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollDashboard { "true" } else { "false" },
                    aria_label: "Open payroll dashboard",
                    onclick: move |_| screen.set(PeopleScreen::PayrollDashboard),
                    span { class: "fx-tile-label", "Payroll dashboard" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PayrollSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollSettings { "true" } else { "false" },
                    aria_label: "Open payroll settings",
                    onclick: move |_| screen.set(PeopleScreen::PayrollSettings),
                    span { class: "fx-tile-label", "Payroll settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PayrollPosting { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollPosting { "true" } else { "false" },
                    aria_label: "Open payroll posting",
                    onclick: move |_| screen.set(PeopleScreen::PayrollPosting),
                    span { class: "fx-tile-label", "Payroll posting" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Explorer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Explorer { "true" } else { "false" },
                    aria_label: "Open explorer",
                    onclick: move |_| screen.set(PeopleScreen::Explorer),
                    span { class: "fx-tile-label", "Explorer" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::CountryPacks { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::CountryPacks { "true" } else { "false" },
                    aria_label: "Open country packs",
                    onclick: move |_| screen.set(PeopleScreen::CountryPacks),
                    span { class: "fx-tile-label", "Country packs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::TimeEntries { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::TimeEntries { "true" } else { "false" },
                    aria_label: "Open time entries",
                    onclick: move |_| screen.set(PeopleScreen::TimeEntries),
                    span { class: "fx-tile-label", "Time entries" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::LeaveAdmin { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LeaveAdmin { "true" } else { "false" },
                    aria_label: "Open leave admin",
                    onclick: move |_| screen.set(PeopleScreen::LeaveAdmin),
                    span { class: "fx-tile-label", "Leave admin" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::LifecycleOpen { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LifecycleOpen { "true" } else { "false" },
                    aria_label: "Open open lifecycle",
                    onclick: move |_| screen.set(PeopleScreen::LifecycleOpen),
                    span { class: "fx-tile-label", "Open lifecycle" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::LifecycleManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::LifecycleManage { "true" } else { "false" },
                    aria_label: "Open manage lifecycle",
                    onclick: move |_| screen.set(PeopleScreen::LifecycleManage),
                    span { class: "fx-tile-label", "Manage lifecycle" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::HoldingTemplates { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::HoldingTemplates { "true" } else { "false" },
                    aria_label: "Open holding templates",
                    onclick: move |_| screen.set(PeopleScreen::HoldingTemplates),
                    span { class: "fx-tile-label", "Holding templates" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::EvaluationGraph { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::EvaluationGraph { "true" } else { "false" },
                    aria_label: "Open evaluation graph",
                    onclick: move |_| screen.set(PeopleScreen::EvaluationGraph),
                    span { class: "fx-tile-label", "Evaluation graph" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Enrollments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Enrollments { "true" } else { "false" },
                    aria_label: "Open enrollments",
                    onclick: move |_| screen.set(PeopleScreen::Enrollments),
                    span { class: "fx-tile-label", "Enrollments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::BenefitPlan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::BenefitPlan { "true" } else { "false" },
                    aria_label: "Open benefit plan",
                    onclick: move |_| screen.set(PeopleScreen::BenefitPlan),
                    span { class: "fx-tile-label", "Benefit plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::Clearance { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::Clearance { "true" } else { "false" },
                    aria_label: "Open clearance",
                    onclick: move |_| screen.set(PeopleScreen::Clearance),
                    span { class: "fx-tile-label", "Clearance" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PayrollMonth { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollMonth { "true" } else { "false" },
                    aria_label: "Open payroll month",
                    onclick: move |_| screen.set(PeopleScreen::PayrollMonth),
                    span { class: "fx-tile-label", "Payroll month" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessUsers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessUsers { "true" } else { "false" },
                    aria_label: "Open access users",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessUsers),
                    span { class: "fx-tile-label", "Access users" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessRoles { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessRoles { "true" } else { "false" },
                    aria_label: "Open access roles",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessRoles),
                    span { class: "fx-tile-label", "Access roles" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessTeams { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessTeams { "true" } else { "false" },
                    aria_label: "Open access teams",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessTeams),
                    span { class: "fx-tile-label", "Access teams" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::UsersAccessOrganizations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::UsersAccessOrganizations { "true" } else { "false" },
                    aria_label: "Open access organizations",
                    onclick: move |_| screen.set(PeopleScreen::UsersAccessOrganizations),
                    span { class: "fx-tile-label", "Access organizations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::MoveReview { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::MoveReview { "true" } else { "false" },
                    aria_label: "Open move review",
                    onclick: move |_| screen.set(PeopleScreen::MoveReview),
                    span { class: "fx-tile-label", "Move review" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::EngagementSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::EngagementSetup { "true" } else { "false" },
                    aria_label: "Open engagement setup",
                    onclick: move |_| screen.set(PeopleScreen::EngagementSetup),
                    span { class: "fx-tile-label", "Engagement setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == PeopleScreen::PayrollMappings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == PeopleScreen::PayrollMappings { "true" } else { "false" },
                    aria_label: "Open payroll mappings",
                    onclick: move |_| screen.set(PeopleScreen::PayrollMappings),
                    span { class: "fx-tile-label", "Payroll mappings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                PeopleScreen::Home => rsx! {
                    PplPeopleHomeView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::People => rsx! {
                    PplPersonListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Person => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{person_value}",
                            placeholder: "Person ID",
                            aria_label: "Person ID",
                            oninput: move |evt| person_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&person_value).is_none(),
                            onclick: move |_| person_id.set(people_id(&person_text.read())),
                            "Open person"
                        }
                    }
                    if let Some(id) = &person {
                        div { key: "people-person-{id}",
                            PplPersonRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a person ID to open the person." }
                    }
                },
                PeopleScreen::NewPerson => rsx! {
                    PplPersonCreateView { port: port.clone(), created: created }
                },
                PeopleScreen::PersonManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{manage_value}",
                            placeholder: "Person ID",
                            aria_label: "Person ID",
                            oninput: move |evt| manage_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&manage_value).is_none(),
                            onclick: move |_| manage_id.set(people_id(&manage_text.read())),
                            "Open manage form"
                        }
                    }
                    if let Some(id) = &manage {
                        div { key: "people-manage-{id}",
                            PplPersonManageFormView { port: port.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a person ID to open the manage form." }
                    }
                },
                PeopleScreen::Runs => rsx! {
                    PplRunListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Run => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{run_value}",
                            placeholder: "Run ID",
                            aria_label: "Run ID",
                            oninput: move |evt| run_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&run_value).is_none(),
                            onclick: move |_| run_id.set(people_id(&run_text.read())),
                            "Open payroll run"
                        }
                    }
                    if let Some(id) = &run {
                        div { key: "people-run-{id}",
                            PplRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a run ID to open the payroll run." }
                    }
                },
                PeopleScreen::Leave => rsx! {
                    PplLeaveListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Overtime => rsx! {
                    PplOvertimeListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Payslips => rsx! {
                    PplPayslipListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::RunPayslips => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{run_payslips_value}",
                            placeholder: "Run ID",
                            aria_label: "Run ID",
                            oninput: move |evt| run_payslips_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&run_payslips_value).is_none(),
                            onclick: move |_| run_payslips_id.set(people_id(&run_payslips_text.read())),
                            "Open run payslips"
                        }
                    }
                    if let Some(id) = &run_payslips {
                        div { key: "people-run-payslips-{id}",
                            PplRunPayslipListView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a run ID to open the run payslips." }
                    }
                },
                PeopleScreen::Payslip => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{payslip_value}",
                            placeholder: "Payslip ID",
                            aria_label: "Payslip ID",
                            oninput: move |evt| payslip_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&payslip_value).is_none(),
                            onclick: move |_| payslip_id.set(people_id(&payslip_text.read())),
                            "Open payslip"
                        }
                    }
                    if let Some(id) = &payslip {
                        div { key: "people-payslip-{id}",
                            PplPayslipRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payslip ID to open the payslip." }
                    }
                },
                PeopleScreen::Benefits => rsx! {
                    PplBenefitsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MyBenefits => rsx! {
                    PplMyBenefitsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Benefit => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{benefit_value}",
                            placeholder: "Benefit election ID",
                            aria_label: "Benefit election ID",
                            oninput: move |evt| benefit_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&benefit_value).is_none(),
                            onclick: move |_| benefit_id.set(people_id(&benefit_text.read())),
                            "Open benefit"
                        }
                    }
                    if let Some(id) = &benefit {
                        div { key: "people-benefit-{id}",
                            PplBenefitRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a benefit election ID to open the benefit." }
                    }
                },
                PeopleScreen::OrgDrafts => rsx! {
                    PplOrgDraftListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::OrgDraft => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{org_draft_value}",
                            placeholder: "Draft ID",
                            aria_label: "Draft ID",
                            oninput: move |evt| org_draft_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&org_draft_value).is_none(),
                            onclick: move |_| org_draft_id.set(people_id(&org_draft_text.read())),
                            "Open org draft"
                        }
                    }
                    if let Some(id) = &org_draft {
                        div { key: "people-org-draft-{id}",
                            PplOrgDraftRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a draft ID to open the org draft." }
                    }
                },
                PeopleScreen::OrgMoves => rsx! {
                    PplOrgMoveListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::OrgMove => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{org_move_value}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| org_move_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&org_move_value).is_none(),
                            onclick: move |_| org_move_id.set(people_id(&org_move_text.read())),
                            "Open org move"
                        }
                    }
                    if let Some(id) = &org_move {
                        div { key: "people-org-move-{id}",
                            PplOrgMoveRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a move ID to open the org move." }
                    }
                },
                PeopleScreen::Roster => rsx! {
                    PplRosterListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Relationships => rsx! {
                    PplRelationshipsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HireHandoffs => rsx! {
                    PplHireHandoffListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HireHandoff => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hire_value}",
                            placeholder: "Handoff ID",
                            aria_label: "Handoff ID",
                            oninput: move |evt| hire_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&hire_value).is_none(),
                            onclick: move |_| hire_id.set(people_id(&hire_text.read())),
                            "Open hire handoff"
                        }
                    }
                    if let Some(id) = &hire {
                        div { key: "people-hire-handoff-{id}",
                            PplHireHandoffRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a handoff ID to open the hire handoff." }
                    }
                },
                PeopleScreen::Advances => rsx! {
                    PplAdvanceListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Advance => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{advance_value}",
                            placeholder: "Advance ID",
                            aria_label: "Advance ID",
                            oninput: move |evt| advance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&advance_value).is_none(),
                            onclick: move |_| advance_id.set(people_id(&advance_text.read())),
                            "Open advance"
                        }
                    }
                    if let Some(id) = &advance {
                        div { key: "people-advance-{id}",
                            PplAdvanceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an advance ID to open the advance." }
                    }
                },
                PeopleScreen::Recoveries => rsx! {
                    PplRecoveryListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Recovery => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{recovery_value}",
                            placeholder: "Recovery ID",
                            aria_label: "Recovery ID",
                            oninput: move |evt| recovery_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&recovery_value).is_none(),
                            onclick: move |_| recovery_id.set(people_id(&recovery_text.read())),
                            "Open recovery"
                        }
                    }
                    if let Some(id) = &recovery {
                        div { key: "people-recovery-{id}",
                            PplRecoveryRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a recovery ID to open the recovery." }
                    }
                },
                PeopleScreen::Evaluations => rsx! {
                    PplEvaluationListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Evaluation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{evaluation_value}",
                            placeholder: "Evaluation ID",
                            aria_label: "Evaluation ID",
                            oninput: move |evt| evaluation_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&evaluation_value).is_none(),
                            onclick: move |_| evaluation_id.set(people_id(&evaluation_text.read())),
                            "Open evaluation"
                        }
                    }
                    if let Some(id) = &evaluation {
                        div { key: "people-evaluation-{id}",
                            PplEvaluationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an evaluation ID to open the evaluation." }
                    }
                },
                PeopleScreen::HrSettings => rsx! {
                    PplHrSettingsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Retirement => rsx! {
                    PplRetirementListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MoveBatch => rsx! {
                    PplMoveBatchReviewView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollDashboard => rsx! {
                    PplPayrollDashboardView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollSettings => rsx! {
                    PplPayrollSettingsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollPosting => rsx! {
                    PplPayrollPostingView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Explorer => rsx! {
                    PplExplorerListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::CountryPacks => rsx! {
                    PplCountryPacksListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::TimeEntries => rsx! {
                    PplTimeEntriesView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LeaveAdmin => rsx! {
                    PplLeaveAdminView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LifecycleOpen => rsx! {
                    PplLifecycleOpenView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::LifecycleManage => rsx! {
                    PplLifecycleManageView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::HoldingTemplates => rsx! {
                    PplHoldingTemplatesListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::EvaluationGraph => rsx! {
                    PplEvaluationGraphView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::Enrollments => rsx! {
                    PplBenefitsEnrollmentsListView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::BenefitPlan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{benefit_plan_value}",
                            placeholder: "Benefit plan ID",
                            aria_label: "Benefit plan ID",
                            oninput: move |evt| benefit_plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&benefit_plan_value).is_none(),
                            onclick: move |_| benefit_plan_id.set(people_id(&benefit_plan_text.read())),
                            "Open benefit plan"
                        }
                    }
                    if let Some(id) = &benefit_plan {
                        div { key: "people-benefit-plan-{id}",
                            PplBenefitPlanRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a benefit plan ID to open the benefit plan." }
                    }
                },
                PeopleScreen::Clearance => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{clearance_value}",
                            placeholder: "Clearance ID",
                            aria_label: "Clearance ID",
                            oninput: move |evt| clearance_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&clearance_value).is_none(),
                            onclick: move |_| clearance_id.set(people_id(&clearance_text.read())),
                            "Open clearance"
                        }
                    }
                    if let Some(id) = &clearance {
                        div { key: "people-clearance-{id}",
                            PplClearanceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a clearance ID to open the clearance." }
                    }
                },
                PeopleScreen::PayrollMonth => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{payroll_month_value}",
                            placeholder: "Payroll month (YYYY-MM)",
                            aria_label: "Payroll month",
                            oninput: move |evt| payroll_month_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&payroll_month_value).is_none() || !erpx_people_product_ui::payroll_month_ok(payroll_month_value.trim()),
                            onclick: move |_| payroll_month_id.set(people_id(&payroll_month_text.read()).filter(|id| erpx_people_product_ui::payroll_month_ok(id.as_str()))),
                            "Open payroll month"
                        }
                    }
                    if let Some(id) = &payroll_month {
                        div { key: "people-payroll-month-{id}",
                            PplPayrollMonthRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payroll month (YYYY-MM) to open the payroll month." }
                    }
                },
                PeopleScreen::UsersAccessUsers => rsx! {
                    PplUsersAccessUsersView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessRoles => rsx! {
                    PplUsersAccessRolesView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessTeams => rsx! {
                    PplUsersAccessTeamsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::UsersAccessOrganizations => rsx! {
                    PplUsersAccessOrganizationsView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::MoveReview => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_kind_value}",
                            placeholder: "Move kind",
                            aria_label: "Move kind",
                            oninput: move |evt| move_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_id_value}",
                            placeholder: "Move ID",
                            aria_label: "Move ID",
                            oninput: move |evt| move_id_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_target_kind_value}",
                            placeholder: "Target kind",
                            aria_label: "Target kind",
                            oninput: move |evt| move_target_kind_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{move_target_id_value}",
                            placeholder: "Target ID",
                            aria_label: "Target ID",
                            oninput: move |evt| move_target_id_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: people_id(&move_id_value).is_none() || people_id(&move_target_id_value).is_none() || !erpx_people_product_ui::move_review_supported(move_kind_value.trim(), move_target_kind_value.trim()),
                            onclick: move |_| {
                                let kind = move_kind_text.read().trim().to_owned();
                                let target_kind = move_target_kind_text.read().trim().to_owned();
                                move_held.set(match (people_id(&move_id_text.read()), people_id(&move_target_id_text.read())) {
                                    (Some(id), Some(target_id)) if erpx_people_product_ui::move_review_supported(&kind, &target_kind) => Some((kind, id, target_kind, target_id)),
                                    _ => None,
                                });
                            },
                            "Open move review"
                        }
                    }
                    if let Some((kind, id, target_kind, target_id)) = &move_review {
                        div { key: "people-move-review-{kind}-{id}-{target_kind}-{target_id}",
                            PplMoveReviewView { port: port.clone(), slug: slug.clone(), kind: kind.clone(), id: id.clone(), target_kind: target_kind.clone(), target_id: target_id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a move kind, ID, target kind, and target ID to open the move review." }
                    }
                },
                PeopleScreen::EngagementSetup => rsx! {
                    PplEngagementSetupView { port: port.clone(), slug: slug.clone() }
                },
                PeopleScreen::PayrollMappings => rsx! {
                    PplPayrollMappingsView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct SupplyPort(Arc<dyn erpx_supply_product_ui::SupplyPort>);

impl PartialEq for SupplyPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_supply_port(held: Option<erpx_client::Context>) -> SupplyPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_supply_product_ui::HttpSupplyPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    SupplyPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SupplyScreen {
    Home,
    Stock,
    Rfqs,
    NewRfq,
    Rfq,
    RfqAct,
    Bills,
    Bill,
    BillCapture,
    BillDecision,
    Transfers,
    TransferJourney,
    NewTransfer,
    Transfer,
    TransferTransition,
    Counts,
    CountJourney,
    NewCount,
    Count,
    CountRevise,
    CountTransition,
    Promise,
    Transits,
    TransitJourney,
    Transit,
    TransitDispatch,
    TransitCancel,
    TransitReceive,
    TransitLoss,
    Quality,
    Lot,
    LandedCosts,
    Products,
    PurchaseOrders,
    ReorderPolicies,
    StockRegister,
    Suppliers,
    Warehouses,
    PostingSetup,
    LandedCost,
    InventoryMovement,
    Product,
    PurchaseOrder,
    QualityHold,
    ReorderPolicy,
    Supplier,
    Warehouse,
    StockPosition,
}

fn supply_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn supply_id_trims_and_rejects_empty() {
    assert_eq!(supply_id("  rfq-1  "), Some("rfq-1".to_owned()));
    assert_eq!(supply_id(""), None);
    assert_eq!(supply_id("   "), None);
}

#[component]
fn SupplyRfqActView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_rfq_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::RfqActJourney(port.0.clone(), detail.clone(), acted) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Request not found" } },
            }
        }
    }
}

#[component]
fn SupplyBillDecisionView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_bill_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let decided = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::BillDecisionJourney(port.0.clone(), detail.clone(), decided) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Bill not found" } },
            }
        }
    }
}

#[component]
fn SupplyTransferTransitionView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transfer(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let transitioned = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(transfer))) => rsx! {
                    { erpx_supply_product_ui::TransferTransitionJourney(port.0.clone(), transfer.clone(), transitioned) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Warehouse transfer not found" } },
            }
        }
    }
}

#[component]
fn SupplyCountReviseView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_stock_count_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let saved = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::StockCountReviseJourney(port.0.clone(), detail.clone(), saved) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Stock count not found" } },
            }
        }
    }
}

#[component]
fn SupplyCountTransitionView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_stock_count_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let transitioned = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::StockCountTransitionJourney(port.0.clone(), detail.clone(), transitioned) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Stock count not found" } },
            }
        }
    }
}

#[component]
fn SupplyTransitDispatchView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::TransitDispatchJourney(port.0.clone(), detail.clone(), acted) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Transport record not found" } },
            }
        }
    }
}

#[component]
fn SupplyTransitCancelView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::TransitCancelJourney(port.0.clone(), detail.clone(), acted) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Transport record not found" } },
            }
        }
    }
}

#[component]
fn SupplyTransitReceiveView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_supply_product_ui::TransitReceiveJourney(port.0.clone(), detail.clone(), acted) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Transport record not found" } },
            }
        }
    }
}

#[component]
fn SupplyTransitLossView(port: SupplyPort, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let loss_event = match (*got).as_ref() {
        Some(Ok(Some(detail))) => {
            erpx_supply_product_ui::screens::transit_pending_losses(detail)
                .into_iter()
                .next()
        }
        _ => None,
    };
    let done_id = id.clone();
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_supply_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    if let Some(event) = &loss_event {
                        { erpx_supply_product_ui::TransitLossDecideJourney(port.0.clone(), detail.clone(), event.clone(), acted) }
                    } else {
                        p { class: "fx-muted", "No pending loss to decide for this transport." }
                    }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Transport record not found" } },
            }
        }
    }
}

#[component]
fn SupSupplyHomeView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::SupplyHome(port.0, slug)
}

#[component]
fn SupStockMovementJourneyView(port: SupplyPort) -> Element {
    erpx_supply_product_ui::StockMovementJourney(port.0)
}

#[component]
fn SupRfqListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::RfqList(port.0, slug)
}

#[component]
fn SupRfqCreateJourneyView(port: SupplyPort, rfq_created: Callback<String>) -> Element {
    erpx_supply_product_ui::RfqCreateJourney(port.0, rfq_created)
}

#[component]
fn SupRfqRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::RfqRecord(port.0, slug, id)
}

#[component]
fn SupBillListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::BillList(port.0, slug)
}

#[component]
fn SupBillRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::BillRecord(port.0, slug, id)
}

#[component]
fn SupBillCaptureJourneyView(port: SupplyPort, bill_captured: Callback<String>) -> Element {
    erpx_supply_product_ui::BillCaptureJourney(port.0, bill_captured)
}

#[component]
fn SupTransferListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::TransferList(port.0, slug)
}

#[component]
fn SupTransferJourneyView(port: SupplyPort) -> Element {
    erpx_supply_product_ui::TransferJourney(port.0)
}

#[component]
fn SupTransferCreateJourneyView(port: SupplyPort, transfer_created: Callback<String>) -> Element {
    erpx_supply_product_ui::TransferCreateJourney(port.0, transfer_created)
}

#[component]
fn SupTransferRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::TransferRecord(port.0, slug, id)
}

#[component]
fn SupStockCountListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::StockCountList(port.0, slug)
}

#[component]
fn SupStockCountJourneyView(port: SupplyPort) -> Element {
    erpx_supply_product_ui::StockCountJourney(port.0)
}

#[component]
fn SupStockCountSaveJourneyView(port: SupplyPort, count_saved: Callback<String>) -> Element {
    erpx_supply_product_ui::StockCountSaveJourney(port.0, count_saved)
}

#[component]
fn SupStockCountRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::StockCountRecord(port.0, slug, id)
}

#[component]
fn SupSupplierPromiseJourneyView(port: SupplyPort) -> Element {
    erpx_supply_product_ui::SupplierPromiseJourney(port.0)
}

#[component]
fn SupTransitListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::TransitList(port.0, slug)
}

#[component]
fn SupTransitJourneyView(port: SupplyPort) -> Element {
    erpx_supply_product_ui::TransitJourney(port.0)
}

#[component]
fn SupTransitRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::TransitRecord(port.0, slug, id)
}

#[component]
fn SupQualityHoldListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::QualityHoldList(port.0, slug)
}

#[component]
fn SupInventoryLotRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::InventoryLotRecord(port.0, slug, id)
}

#[component]
fn SupLandedCostListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::LandedCostList(port.0, slug)
}

#[component]
fn SupProductListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::ProductList(port.0, slug)
}

#[component]
fn SupPurchaseOrderListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::PurchaseOrderList(port.0, slug)
}

#[component]
fn SupReorderPolicyListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::ReorderPolicyList(port.0, slug)
}

#[component]
fn SupStockRegisterListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::StockRegisterList(port.0, slug)
}

#[component]
fn SupSupplierListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::SupplierList(port.0, slug)
}

#[component]
fn SupWarehouseListView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::WarehouseList(port.0, slug)
}

#[component]
fn SupPostingSetupPageView(port: SupplyPort, slug: String) -> Element {
    erpx_supply_product_ui::PostingSetupPage(port.0, slug)
}

#[component]
fn SupLandedCostRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::LandedCostRecord(port.0, slug, id)
}

#[component]
fn SupMovementRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::MovementRecord(port.0, slug, id)
}

#[component]
fn SupProductRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::ProductRecord(port.0, slug, id)
}

#[component]
fn SupPurchaseOrderRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::PurchaseOrderRecord(port.0, slug, id)
}

#[component]
fn SupQualityHoldRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::QualityHoldRecord(port.0, slug, id)
}

#[component]
fn SupReorderPolicyRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::ReorderPolicyRecord(port.0, slug, id)
}

#[component]
fn SupSupplierRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::SupplierRecord(port.0, slug, id)
}

#[component]
fn SupWarehouseRecordView(port: SupplyPort, slug: String, id: String) -> Element {
    erpx_supply_product_ui::WarehouseRecord(port.0, slug, id)
}

#[component]
fn SupStockPositionRecordView(port: SupplyPort, slug: String, warehouse_id: String, product_id: String) -> Element {
    erpx_supply_product_ui::StockPositionRecord(port.0, slug, warehouse_id, product_id)
}

#[component]
fn SupplyPanel(port: SupplyPort, slug: String) -> Element {
    let mut screen = use_signal(|| SupplyScreen::Home);
    let mut rfq_text = use_signal(String::new);
    let mut rfq_id = use_signal(|| None::<String>);
    let mut lot_text = use_signal(String::new);
    let mut lot_id = use_signal(|| None::<String>);
    let mut landed_cost_text = use_signal(String::new);
    let mut landed_cost_id = use_signal(|| None::<String>);
    let mut movement_text = use_signal(String::new);
    let mut movement_id = use_signal(|| None::<String>);
    let mut product_text = use_signal(String::new);
    let mut product_id = use_signal(|| None::<String>);
    let mut purchase_order_text = use_signal(String::new);
    let mut purchase_order_id = use_signal(|| None::<String>);
    let mut quality_hold_text = use_signal(String::new);
    let mut quality_hold_id = use_signal(|| None::<String>);
    let mut reorder_policy_text = use_signal(String::new);
    let mut reorder_policy_id = use_signal(|| None::<String>);
    let mut supplier_text = use_signal(String::new);
    let mut supplier_id = use_signal(|| None::<String>);
    let mut warehouse_text = use_signal(String::new);
    let mut warehouse_id = use_signal(|| None::<String>);
    let mut stock_position_warehouse_text = use_signal(String::new);
    let mut stock_position_warehouse_id = use_signal(|| None::<String>);
    let mut stock_position_product_text = use_signal(String::new);
    let mut stock_position_product_id = use_signal(|| None::<String>);
    let mut rfq_act_text = use_signal(String::new);
    let mut rfq_act_id = use_signal(|| None::<String>);
    let mut bill_text = use_signal(String::new);
    let mut bill_id = use_signal(|| None::<String>);
    let mut bill_decision_text = use_signal(String::new);
    let mut bill_decision_id = use_signal(|| None::<String>);
    let mut transfer_text = use_signal(String::new);
    let mut transfer_id = use_signal(|| None::<String>);
    let mut transfer_transition_text = use_signal(String::new);
    let mut transfer_transition_id = use_signal(|| None::<String>);
    let mut count_text = use_signal(String::new);
    let mut count_id = use_signal(|| None::<String>);
    let mut count_revise_text = use_signal(String::new);
    let mut count_revise_id = use_signal(|| None::<String>);
    let mut count_transition_text = use_signal(String::new);
    let mut count_transition_id = use_signal(|| None::<String>);
    let mut transit_text = use_signal(String::new);
    let mut transit_id = use_signal(|| None::<String>);
    let mut transit_dispatch_text = use_signal(String::new);
    let mut transit_dispatch_id = use_signal(|| None::<String>);
    let mut transit_cancel_text = use_signal(String::new);
    let mut transit_cancel_id = use_signal(|| None::<String>);
    let mut transit_receive_text = use_signal(String::new);
    let mut transit_receive_id = use_signal(|| None::<String>);
    let mut transit_loss_text = use_signal(String::new);
    let mut transit_loss_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let rfq_value = rfq_text.read().clone();
    let lot_value = lot_text.read().clone();
    let landed_cost_value = landed_cost_text.read().clone();
    let movement_value = movement_text.read().clone();
    let product_value = product_text.read().clone();
    let purchase_order_value = purchase_order_text.read().clone();
    let quality_hold_value = quality_hold_text.read().clone();
    let reorder_policy_value = reorder_policy_text.read().clone();
    let supplier_value = supplier_text.read().clone();
    let warehouse_value = warehouse_text.read().clone();
    let stock_position_warehouse_value = stock_position_warehouse_text.read().clone();
    let stock_position_product_value = stock_position_product_text.read().clone();
    let rfq_act_value = rfq_act_text.read().clone();
    let bill_value = bill_text.read().clone();
    let bill_decision_value = bill_decision_text.read().clone();
    let transfer_value = transfer_text.read().clone();
    let transfer_transition_value = transfer_transition_text.read().clone();
    let count_value = count_text.read().clone();
    let count_revise_value = count_revise_text.read().clone();
    let count_transition_value = count_transition_text.read().clone();
    let transit_value = transit_text.read().clone();
    let transit_dispatch_value = transit_dispatch_text.read().clone();
    let transit_cancel_value = transit_cancel_text.read().clone();
    let transit_receive_value = transit_receive_text.read().clone();
    let transit_loss_value = transit_loss_text.read().clone();
    let rfq = rfq_id.read().clone();
    let lot = lot_id.read().clone();
    let landed_cost = landed_cost_id.read().clone();
    let movement = movement_id.read().clone();
    let product = product_id.read().clone();
    let purchase_order = purchase_order_id.read().clone();
    let quality_hold = quality_hold_id.read().clone();
    let reorder_policy = reorder_policy_id.read().clone();
    let supplier = supplier_id.read().clone();
    let warehouse = warehouse_id.read().clone();
    let stock_position_warehouse = stock_position_warehouse_id.read().clone();
    let stock_position_product = stock_position_product_id.read().clone();
    let rfq_act = rfq_act_id.read().clone();
    let bill = bill_id.read().clone();
    let bill_decision = bill_decision_id.read().clone();
    let transfer = transfer_id.read().clone();
    let transfer_transition = transfer_transition_id.read().clone();
    let count = count_id.read().clone();
    let count_revise = count_revise_id.read().clone();
    let count_transition = count_transition_id.read().clone();
    let transit = transit_id.read().clone();
    let transit_dispatch = transit_dispatch_id.read().clone();
    let transit_cancel = transit_cancel_id.read().clone();
    let transit_receive = transit_receive_id.read().clone();
    let transit_loss = transit_loss_id.read().clone();
    let rfq_created = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(supply_id(&id));
        screen.set(SupplyScreen::Rfq);
    });
    let rfq_acted = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(supply_id(&id));
        screen.set(SupplyScreen::Rfq);
    });
    let bill_captured = Callback::new(move |id: String| {
        bill_text.set(id.clone());
        bill_id.set(supply_id(&id));
        screen.set(SupplyScreen::Bill);
    });
    let bill_decided = Callback::new(move |id: String| {
        bill_text.set(id.clone());
        bill_id.set(supply_id(&id));
        screen.set(SupplyScreen::Bill);
    });
    let transfer_created = Callback::new(move |id: String| {
        transfer_text.set(id.clone());
        transfer_id.set(supply_id(&id));
        screen.set(SupplyScreen::Transfer);
    });
    let transfer_transitioned = Callback::new(move |id: String| {
        transfer_text.set(id.clone());
        transfer_id.set(supply_id(&id));
        screen.set(SupplyScreen::Transfer);
    });
    let count_saved = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(supply_id(&id));
        screen.set(SupplyScreen::Count);
    });
    let count_revised = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(supply_id(&id));
        screen.set(SupplyScreen::Count);
    });
    let count_transitioned = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(supply_id(&id));
        screen.set(SupplyScreen::Count);
    });
    let transit_done = Callback::new(move |id: String| {
        transit_text.set(id.clone());
        transit_id.set(supply_id(&id));
        screen.set(SupplyScreen::Transit);
    });
    rsx! {
        section { class: "fx-card", aria_label: "Supply",
            nav { class: "fx-tiles", aria_label: "Supply screens",
                button {
                    class: if now == SupplyScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Home { "true" } else { "false" },
                    aria_label: "Open supply home",
                    onclick: move |_| screen.set(SupplyScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Stock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Stock { "true" } else { "false" },
                    aria_label: "Open stock movements",
                    onclick: move |_| screen.set(SupplyScreen::Stock),
                    span { class: "fx-tile-label", "Stock movements" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Rfqs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Rfqs { "true" } else { "false" },
                    aria_label: "Open RFQs",
                    onclick: move |_| screen.set(SupplyScreen::Rfqs),
                    span { class: "fx-tile-label", "RFQs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::NewRfq { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::NewRfq { "true" } else { "false" },
                    aria_label: "Open new RFQ",
                    onclick: move |_| screen.set(SupplyScreen::NewRfq),
                    span { class: "fx-tile-label", "New RFQ" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Rfq { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Rfq { "true" } else { "false" },
                    aria_label: "Open RFQ record",
                    onclick: move |_| screen.set(SupplyScreen::Rfq),
                    span { class: "fx-tile-label", "RFQ record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::RfqAct { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::RfqAct { "true" } else { "false" },
                    aria_label: "Open RFQ act",
                    onclick: move |_| screen.set(SupplyScreen::RfqAct),
                    span { class: "fx-tile-label", "RFQ act" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Bills { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Bills { "true" } else { "false" },
                    aria_label: "Open supplier bills",
                    onclick: move |_| screen.set(SupplyScreen::Bills),
                    span { class: "fx-tile-label", "Supplier bills" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Bill { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Bill { "true" } else { "false" },
                    aria_label: "Open bill record",
                    onclick: move |_| screen.set(SupplyScreen::Bill),
                    span { class: "fx-tile-label", "Bill record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::BillCapture { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::BillCapture { "true" } else { "false" },
                    aria_label: "Open capture bill",
                    onclick: move |_| screen.set(SupplyScreen::BillCapture),
                    span { class: "fx-tile-label", "Capture bill" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::BillDecision { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::BillDecision { "true" } else { "false" },
                    aria_label: "Open bill decision",
                    onclick: move |_| screen.set(SupplyScreen::BillDecision),
                    span { class: "fx-tile-label", "Bill decision" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Transfers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Transfers { "true" } else { "false" },
                    aria_label: "Open transfers",
                    onclick: move |_| screen.set(SupplyScreen::Transfers),
                    span { class: "fx-tile-label", "Transfers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransferJourney { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransferJourney { "true" } else { "false" },
                    aria_label: "Open transfer journey",
                    onclick: move |_| screen.set(SupplyScreen::TransferJourney),
                    span { class: "fx-tile-label", "Transfer journey" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::NewTransfer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::NewTransfer { "true" } else { "false" },
                    aria_label: "Open new transfer",
                    onclick: move |_| screen.set(SupplyScreen::NewTransfer),
                    span { class: "fx-tile-label", "New transfer" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Transfer { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Transfer { "true" } else { "false" },
                    aria_label: "Open transfer record",
                    onclick: move |_| screen.set(SupplyScreen::Transfer),
                    span { class: "fx-tile-label", "Transfer record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransferTransition { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransferTransition { "true" } else { "false" },
                    aria_label: "Open transfer transition",
                    onclick: move |_| screen.set(SupplyScreen::TransferTransition),
                    span { class: "fx-tile-label", "Transfer transition" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Counts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Counts { "true" } else { "false" },
                    aria_label: "Open stock counts",
                    onclick: move |_| screen.set(SupplyScreen::Counts),
                    span { class: "fx-tile-label", "Stock counts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::CountJourney { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::CountJourney { "true" } else { "false" },
                    aria_label: "Open stock count journey",
                    onclick: move |_| screen.set(SupplyScreen::CountJourney),
                    span { class: "fx-tile-label", "Stock count journey" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::NewCount { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::NewCount { "true" } else { "false" },
                    aria_label: "Open new stock count",
                    onclick: move |_| screen.set(SupplyScreen::NewCount),
                    span { class: "fx-tile-label", "New stock count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Count { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Count { "true" } else { "false" },
                    aria_label: "Open stock count record",
                    onclick: move |_| screen.set(SupplyScreen::Count),
                    span { class: "fx-tile-label", "Stock count record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::CountRevise { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::CountRevise { "true" } else { "false" },
                    aria_label: "Open revise count",
                    onclick: move |_| screen.set(SupplyScreen::CountRevise),
                    span { class: "fx-tile-label", "Revise count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::CountTransition { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::CountTransition { "true" } else { "false" },
                    aria_label: "Open count transition",
                    onclick: move |_| screen.set(SupplyScreen::CountTransition),
                    span { class: "fx-tile-label", "Count transition" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Promise { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Promise { "true" } else { "false" },
                    aria_label: "Open supplier promise",
                    onclick: move |_| screen.set(SupplyScreen::Promise),
                    span { class: "fx-tile-label", "Supplier promise" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Transits { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Transits { "true" } else { "false" },
                    aria_label: "Open stock in transit",
                    onclick: move |_| screen.set(SupplyScreen::Transits),
                    span { class: "fx-tile-label", "Stock in transit" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransitJourney { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransitJourney { "true" } else { "false" },
                    aria_label: "Open transit journey",
                    onclick: move |_| screen.set(SupplyScreen::TransitJourney),
                    span { class: "fx-tile-label", "Transit journey" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Transit { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Transit { "true" } else { "false" },
                    aria_label: "Open transit record",
                    onclick: move |_| screen.set(SupplyScreen::Transit),
                    span { class: "fx-tile-label", "Transit record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransitDispatch { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransitDispatch { "true" } else { "false" },
                    aria_label: "Open transit dispatch",
                    onclick: move |_| screen.set(SupplyScreen::TransitDispatch),
                    span { class: "fx-tile-label", "Transit dispatch" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransitCancel { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransitCancel { "true" } else { "false" },
                    aria_label: "Open transit cancel",
                    onclick: move |_| screen.set(SupplyScreen::TransitCancel),
                    span { class: "fx-tile-label", "Transit cancel" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransitReceive { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransitReceive { "true" } else { "false" },
                    aria_label: "Open transit receive",
                    onclick: move |_| screen.set(SupplyScreen::TransitReceive),
                    span { class: "fx-tile-label", "Transit receive" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::TransitLoss { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::TransitLoss { "true" } else { "false" },
                    aria_label: "Open transit loss decision",
                    onclick: move |_| screen.set(SupplyScreen::TransitLoss),
                    span { class: "fx-tile-label", "Transit loss decision" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Quality { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Quality { "true" } else { "false" },
                    aria_label: "Open quality holds",
                    onclick: move |_| screen.set(SupplyScreen::Quality),
                    span { class: "fx-tile-label", "Quality holds" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Lot { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Lot { "true" } else { "false" },
                    aria_label: "Open inventory lot",
                    onclick: move |_| screen.set(SupplyScreen::Lot),
                    span { class: "fx-tile-label", "Inventory lot" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::LandedCosts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::LandedCosts { "true" } else { "false" },
                    aria_label: "Open landed costs",
                    onclick: move |_| screen.set(SupplyScreen::LandedCosts),
                    span { class: "fx-tile-label", "Landed costs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Products { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Products { "true" } else { "false" },
                    aria_label: "Open products",
                    onclick: move |_| screen.set(SupplyScreen::Products),
                    span { class: "fx-tile-label", "Products" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::PurchaseOrders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::PurchaseOrders { "true" } else { "false" },
                    aria_label: "Open purchase orders",
                    onclick: move |_| screen.set(SupplyScreen::PurchaseOrders),
                    span { class: "fx-tile-label", "Purchase orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::ReorderPolicies { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::ReorderPolicies { "true" } else { "false" },
                    aria_label: "Open reorder policies",
                    onclick: move |_| screen.set(SupplyScreen::ReorderPolicies),
                    span { class: "fx-tile-label", "Reorder policies" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::StockRegister { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::StockRegister { "true" } else { "false" },
                    aria_label: "Open stock register",
                    onclick: move |_| screen.set(SupplyScreen::StockRegister),
                    span { class: "fx-tile-label", "Stock register" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Suppliers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Suppliers { "true" } else { "false" },
                    aria_label: "Open suppliers",
                    onclick: move |_| screen.set(SupplyScreen::Suppliers),
                    span { class: "fx-tile-label", "Suppliers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Warehouses { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Warehouses { "true" } else { "false" },
                    aria_label: "Open warehouses",
                    onclick: move |_| screen.set(SupplyScreen::Warehouses),
                    span { class: "fx-tile-label", "Warehouses" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::PostingSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::PostingSetup { "true" } else { "false" },
                    aria_label: "Open posting setup",
                    onclick: move |_| screen.set(SupplyScreen::PostingSetup),
                    span { class: "fx-tile-label", "Posting setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::LandedCost { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::LandedCost { "true" } else { "false" },
                    aria_label: "Open landed cost",
                    onclick: move |_| screen.set(SupplyScreen::LandedCost),
                    span { class: "fx-tile-label", "Landed cost" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::InventoryMovement { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::InventoryMovement { "true" } else { "false" },
                    aria_label: "Open inventory movement",
                    onclick: move |_| screen.set(SupplyScreen::InventoryMovement),
                    span { class: "fx-tile-label", "Inventory movement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Product { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Product { "true" } else { "false" },
                    aria_label: "Open product",
                    onclick: move |_| screen.set(SupplyScreen::Product),
                    span { class: "fx-tile-label", "Product" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::PurchaseOrder { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::PurchaseOrder { "true" } else { "false" },
                    aria_label: "Open purchase order",
                    onclick: move |_| screen.set(SupplyScreen::PurchaseOrder),
                    span { class: "fx-tile-label", "Purchase order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::QualityHold { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::QualityHold { "true" } else { "false" },
                    aria_label: "Open quality hold",
                    onclick: move |_| screen.set(SupplyScreen::QualityHold),
                    span { class: "fx-tile-label", "Quality hold" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::ReorderPolicy { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::ReorderPolicy { "true" } else { "false" },
                    aria_label: "Open reorder policy",
                    onclick: move |_| screen.set(SupplyScreen::ReorderPolicy),
                    span { class: "fx-tile-label", "Reorder policy" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Supplier { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Supplier { "true" } else { "false" },
                    aria_label: "Open supplier",
                    onclick: move |_| screen.set(SupplyScreen::Supplier),
                    span { class: "fx-tile-label", "Supplier" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::Warehouse { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::Warehouse { "true" } else { "false" },
                    aria_label: "Open warehouse",
                    onclick: move |_| screen.set(SupplyScreen::Warehouse),
                    span { class: "fx-tile-label", "Warehouse" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == SupplyScreen::StockPosition { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SupplyScreen::StockPosition { "true" } else { "false" },
                    aria_label: "Open stock position",
                    onclick: move |_| screen.set(SupplyScreen::StockPosition),
                    span { class: "fx-tile-label", "Stock position" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                SupplyScreen::Home => rsx! {
                    SupSupplyHomeView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Stock => rsx! {
                    SupStockMovementJourneyView { port: port.clone() }
                },
                SupplyScreen::Rfqs => rsx! {
                    SupRfqListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::NewRfq => rsx! {
                    SupRfqCreateJourneyView { port: port.clone(), rfq_created: rfq_created }
                },
                SupplyScreen::Rfq => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{rfq_value}",
                            placeholder: "Request for quotation number or ID",
                            aria_label: "Request for quotation number or ID",
                            oninput: move |evt| rfq_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&rfq_value).is_none(),
                            onclick: move |_| rfq_id.set(supply_id(&rfq_text.read())),
                            "Open RFQ"
                        }
                    }
                    if let Some(id) = &rfq {
                        div { key: "sup-rfq-{id}",
                            SupRfqRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a request for quotation number or ID to open the RFQ record." }
                    }
                },
                SupplyScreen::RfqAct => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{rfq_act_value}",
                            placeholder: "Request for quotation number or ID",
                            aria_label: "Request for quotation number or ID",
                            oninput: move |evt| rfq_act_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&rfq_act_value).is_none(),
                            onclick: move |_| rfq_act_id.set(supply_id(&rfq_act_text.read())),
                            "Open RFQ"
                        }
                    }
                    if let Some(id) = &rfq_act {
                        div { key: "sup-rfq-act-{id}",
                            SupplyRfqActView { port: port.clone(), id: id.clone(), on_done: rfq_acted }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a request for quotation number or ID to act on the RFQ." }
                    }
                },
                SupplyScreen::Bills => rsx! {
                    SupBillListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Bill => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{bill_value}",
                            placeholder: "Supplier bill number or ID",
                            aria_label: "Supplier bill number or ID",
                            oninput: move |evt| bill_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&bill_value).is_none(),
                            onclick: move |_| bill_id.set(supply_id(&bill_text.read())),
                            "Open bill"
                        }
                    }
                    if let Some(id) = &bill {
                        div { key: "sup-bill-{id}",
                            SupBillRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a supplier bill number or ID to open the bill record." }
                    }
                },
                SupplyScreen::BillCapture => rsx! {
                    SupBillCaptureJourneyView { port: port.clone(), bill_captured: bill_captured }
                },
                SupplyScreen::BillDecision => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{bill_decision_value}",
                            placeholder: "Supplier bill number or ID",
                            aria_label: "Supplier bill number or ID",
                            oninput: move |evt| bill_decision_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&bill_decision_value).is_none(),
                            onclick: move |_| bill_decision_id.set(supply_id(&bill_decision_text.read())),
                            "Open bill"
                        }
                    }
                    if let Some(id) = &bill_decision {
                        div { key: "sup-bill-decision-{id}",
                            SupplyBillDecisionView { port: port.clone(), id: id.clone(), on_done: bill_decided }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a supplier bill number or ID to decide the bill." }
                    }
                },
                SupplyScreen::Transfers => rsx! {
                    SupTransferListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::TransferJourney => rsx! {
                    SupTransferJourneyView { port: port.clone() }
                },
                SupplyScreen::NewTransfer => rsx! {
                    SupTransferCreateJourneyView { port: port.clone(), transfer_created: transfer_created }
                },
                SupplyScreen::Transfer => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transfer_value}",
                            placeholder: "Warehouse transfer number or ID",
                            aria_label: "Warehouse transfer number or ID",
                            oninput: move |evt| transfer_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transfer_value).is_none(),
                            onclick: move |_| transfer_id.set(supply_id(&transfer_text.read())),
                            "Open transfer"
                        }
                    }
                    if let Some(id) = &transfer {
                        div { key: "sup-transfer-{id}",
                            SupTransferRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a warehouse transfer number or ID to open the transfer record." }
                    }
                },
                SupplyScreen::TransferTransition => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transfer_transition_value}",
                            placeholder: "Warehouse transfer number or ID",
                            aria_label: "Warehouse transfer number or ID",
                            oninput: move |evt| transfer_transition_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transfer_transition_value).is_none(),
                            onclick: move |_| transfer_transition_id.set(supply_id(&transfer_transition_text.read())),
                            "Open transfer"
                        }
                    }
                    if let Some(id) = &transfer_transition {
                        div { key: "sup-transfer-transition-{id}",
                            SupplyTransferTransitionView { port: port.clone(), id: id.clone(), on_done: transfer_transitioned }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a warehouse transfer number or ID to transition the transfer." }
                    }
                },
                SupplyScreen::Counts => rsx! {
                    SupStockCountListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::CountJourney => rsx! {
                    SupStockCountJourneyView { port: port.clone() }
                },
                SupplyScreen::NewCount => rsx! {
                    SupStockCountSaveJourneyView { port: port.clone(), count_saved: count_saved }
                },
                SupplyScreen::Count => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{count_value}",
                            placeholder: "Stock count number or ID",
                            aria_label: "Stock count number or ID",
                            oninput: move |evt| count_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&count_value).is_none(),
                            onclick: move |_| count_id.set(supply_id(&count_text.read())),
                            "Open count"
                        }
                    }
                    if let Some(id) = &count {
                        div { key: "sup-count-{id}",
                            SupStockCountRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock count number or ID to open the stock count record." }
                    }
                },
                SupplyScreen::CountRevise => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{count_revise_value}",
                            placeholder: "Stock count number or ID",
                            aria_label: "Stock count number or ID",
                            oninput: move |evt| count_revise_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&count_revise_value).is_none(),
                            onclick: move |_| count_revise_id.set(supply_id(&count_revise_text.read())),
                            "Open count"
                        }
                    }
                    if let Some(id) = &count_revise {
                        div { key: "sup-count-revise-{id}",
                            SupplyCountReviseView { port: port.clone(), id: id.clone(), on_done: count_revised }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock count number or ID to revise the count." }
                    }
                },
                SupplyScreen::CountTransition => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{count_transition_value}",
                            placeholder: "Stock count number or ID",
                            aria_label: "Stock count number or ID",
                            oninput: move |evt| count_transition_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&count_transition_value).is_none(),
                            onclick: move |_| count_transition_id.set(supply_id(&count_transition_text.read())),
                            "Open count"
                        }
                    }
                    if let Some(id) = &count_transition {
                        div { key: "sup-count-transition-{id}",
                            SupplyCountTransitionView { port: port.clone(), id: id.clone(), on_done: count_transitioned }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock count number or ID to transition the count." }
                    }
                },
                SupplyScreen::Promise => rsx! {
                    SupSupplierPromiseJourneyView { port: port.clone() }
                },
                SupplyScreen::Transits => rsx! {
                    SupTransitListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::TransitJourney => rsx! {
                    SupTransitJourneyView { port: port.clone() }
                },
                SupplyScreen::Transit => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transit_value}",
                            placeholder: "Stock in transit number or ID",
                            aria_label: "Stock in transit number or ID",
                            oninput: move |evt| transit_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transit_value).is_none(),
                            onclick: move |_| transit_id.set(supply_id(&transit_text.read())),
                            "Open transit"
                        }
                    }
                    if let Some(id) = &transit {
                        div { key: "sup-transit-{id}",
                            SupTransitRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock in transit number or ID to open the transit record." }
                    }
                },
                SupplyScreen::TransitDispatch => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transit_dispatch_value}",
                            placeholder: "Stock in transit number or ID",
                            aria_label: "Stock in transit number or ID",
                            oninput: move |evt| transit_dispatch_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transit_dispatch_value).is_none(),
                            onclick: move |_| transit_dispatch_id.set(supply_id(&transit_dispatch_text.read())),
                            "Open transit"
                        }
                    }
                    if let Some(id) = &transit_dispatch {
                        div { key: "sup-transit-dispatch-{id}",
                            SupplyTransitDispatchView { port: port.clone(), id: id.clone(), on_done: transit_done.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock in transit number or ID to dispatch the transit." }
                    }
                },
                SupplyScreen::TransitCancel => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transit_cancel_value}",
                            placeholder: "Stock in transit number or ID",
                            aria_label: "Stock in transit number or ID",
                            oninput: move |evt| transit_cancel_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transit_cancel_value).is_none(),
                            onclick: move |_| transit_cancel_id.set(supply_id(&transit_cancel_text.read())),
                            "Open transit"
                        }
                    }
                    if let Some(id) = &transit_cancel {
                        div { key: "sup-transit-cancel-{id}",
                            SupplyTransitCancelView { port: port.clone(), id: id.clone(), on_done: transit_done.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock in transit number or ID to cancel the transit." }
                    }
                },
                SupplyScreen::TransitReceive => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transit_receive_value}",
                            placeholder: "Stock in transit number or ID",
                            aria_label: "Stock in transit number or ID",
                            oninput: move |evt| transit_receive_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transit_receive_value).is_none(),
                            onclick: move |_| transit_receive_id.set(supply_id(&transit_receive_text.read())),
                            "Open transit"
                        }
                    }
                    if let Some(id) = &transit_receive {
                        div { key: "sup-transit-receive-{id}",
                            SupplyTransitReceiveView { port: port.clone(), id: id.clone(), on_done: transit_done.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock in transit number or ID to receive the transit." }
                    }
                },
                SupplyScreen::TransitLoss => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{transit_loss_value}",
                            placeholder: "Stock in transit number or ID",
                            aria_label: "Stock in transit number or ID",
                            oninput: move |evt| transit_loss_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&transit_loss_value).is_none(),
                            onclick: move |_| transit_loss_id.set(supply_id(&transit_loss_text.read())),
                            "Open transit"
                        }
                    }
                    if let Some(id) = &transit_loss {
                        div { key: "sup-transit-loss-{id}",
                            SupplyTransitLossView { port: port.clone(), id: id.clone(), on_done: transit_done }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a stock in transit number or ID to decide a transit loss." }
                    }
                },
                SupplyScreen::Quality => rsx! {
                    SupQualityHoldListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Lot => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lot_value}",
                            placeholder: "Inventory lot number or ID",
                            aria_label: "Inventory lot number or ID",
                            oninput: move |evt| lot_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&lot_value).is_none(),
                            onclick: move |_| lot_id.set(supply_id(&lot_text.read())),
                            "Open lot"
                        }
                    }
                    if let Some(id) = &lot {
                        div { key: "sup-lot-{id}",
                            SupInventoryLotRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an inventory lot number or ID to open the inventory lot record." }
                    }
                },
                SupplyScreen::LandedCosts => rsx! {
                    SupLandedCostListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Products => rsx! {
                    SupProductListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::PurchaseOrders => rsx! {
                    SupPurchaseOrderListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::ReorderPolicies => rsx! {
                    SupReorderPolicyListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::StockRegister => rsx! {
                    SupStockRegisterListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Suppliers => rsx! {
                    SupSupplierListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::Warehouses => rsx! {
                    SupWarehouseListView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::PostingSetup => rsx! {
                    SupPostingSetupPageView { port: port.clone(), slug: slug.clone() }
                },
                SupplyScreen::LandedCost => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{landed_cost_value}",
                            placeholder: "Landed cost number or ID",
                            aria_label: "Landed cost number or ID",
                            oninput: move |evt| landed_cost_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&landed_cost_value).is_none(),
                            onclick: move |_| landed_cost_id.set(supply_id(&landed_cost_text.read())),
                            "Open landed cost"
                        }
                    }
                    if let Some(id) = &landed_cost {
                        div { key: "sup-landed-cost-{id}",
                            SupLandedCostRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a landed cost number or ID to open the landed cost record." }
                    }
                },
                SupplyScreen::InventoryMovement => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{movement_value}",
                            placeholder: "Inventory movement number or ID",
                            aria_label: "Inventory movement number or ID",
                            oninput: move |evt| movement_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&movement_value).is_none(),
                            onclick: move |_| movement_id.set(supply_id(&movement_text.read())),
                            "Open movement"
                        }
                    }
                    if let Some(id) = &movement {
                        div { key: "sup-inventory-movement-{id}",
                            SupMovementRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an inventory movement number or ID to open the inventory movement record." }
                    }
                },
                SupplyScreen::Product => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{product_value}",
                            placeholder: "Product number or ID",
                            aria_label: "Product number or ID",
                            oninput: move |evt| product_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&product_value).is_none(),
                            onclick: move |_| product_id.set(supply_id(&product_text.read())),
                            "Open product"
                        }
                    }
                    if let Some(id) = &product {
                        div { key: "sup-product-{id}",
                            SupProductRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a product number or ID to open the product record." }
                    }
                },
                SupplyScreen::PurchaseOrder => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{purchase_order_value}",
                            placeholder: "Purchase order number or ID",
                            aria_label: "Purchase order number or ID",
                            oninput: move |evt| purchase_order_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&purchase_order_value).is_none(),
                            onclick: move |_| purchase_order_id.set(supply_id(&purchase_order_text.read())),
                            "Open purchase order"
                        }
                    }
                    if let Some(id) = &purchase_order {
                        div { key: "sup-purchase-order-{id}",
                            SupPurchaseOrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a purchase order number or ID to open the purchase order record." }
                    }
                },
                SupplyScreen::QualityHold => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{quality_hold_value}",
                            placeholder: "Quality hold number or ID",
                            aria_label: "Quality hold number or ID",
                            oninput: move |evt| quality_hold_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&quality_hold_value).is_none(),
                            onclick: move |_| quality_hold_id.set(supply_id(&quality_hold_text.read())),
                            "Open quality hold"
                        }
                    }
                    if let Some(id) = &quality_hold {
                        div { key: "sup-quality-hold-{id}",
                            SupQualityHoldRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a quality hold number or ID to open the quality hold record." }
                    }
                },
                SupplyScreen::ReorderPolicy => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{reorder_policy_value}",
                            placeholder: "Reorder policy number or ID",
                            aria_label: "Reorder policy number or ID",
                            oninput: move |evt| reorder_policy_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&reorder_policy_value).is_none(),
                            onclick: move |_| reorder_policy_id.set(supply_id(&reorder_policy_text.read())),
                            "Open reorder policy"
                        }
                    }
                    if let Some(id) = &reorder_policy {
                        div { key: "sup-reorder-policy-{id}",
                            SupReorderPolicyRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a reorder policy number or ID to open the reorder policy record." }
                    }
                },
                SupplyScreen::Supplier => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{supplier_value}",
                            placeholder: "Supplier number or ID",
                            aria_label: "Supplier number or ID",
                            oninput: move |evt| supplier_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&supplier_value).is_none(),
                            onclick: move |_| supplier_id.set(supply_id(&supplier_text.read())),
                            "Open supplier"
                        }
                    }
                    if let Some(id) = &supplier {
                        div { key: "sup-supplier-{id}",
                            SupSupplierRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a supplier number or ID to open the supplier record." }
                    }
                },
                SupplyScreen::Warehouse => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{warehouse_value}",
                            placeholder: "Warehouse number or ID",
                            aria_label: "Warehouse number or ID",
                            oninput: move |evt| warehouse_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&warehouse_value).is_none(),
                            onclick: move |_| warehouse_id.set(supply_id(&warehouse_text.read())),
                            "Open warehouse"
                        }
                    }
                    if let Some(id) = &warehouse {
                        div { key: "sup-warehouse-{id}",
                            SupWarehouseRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a warehouse number or ID to open the warehouse record." }
                    }
                },
                SupplyScreen::StockPosition => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_position_warehouse_value}",
                            placeholder: "Warehouse number or ID",
                            aria_label: "Warehouse number or ID",
                            oninput: move |evt| stock_position_warehouse_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&stock_position_warehouse_value).is_none(),
                            onclick: move |_| stock_position_warehouse_id.set(supply_id(&stock_position_warehouse_text.read())),
                            "Open stock position"
                        }
                    }
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_position_product_value}",
                            placeholder: "Product number or ID",
                            aria_label: "Product number or ID",
                            oninput: move |evt| stock_position_product_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: supply_id(&stock_position_product_value).is_none(),
                            onclick: move |_| stock_position_product_id.set(supply_id(&stock_position_product_text.read())),
                            "Open stock position"
                        }
                    }
                    if let (Some(warehouse_id), Some(product_id)) = (&stock_position_warehouse, &stock_position_product) {
                        div { key: "sup-stock-position-{warehouse_id}-{product_id}",
                            SupStockPositionRecordView { port: port.clone(), slug: slug.clone(), warehouse_id: warehouse_id.clone(), product_id: product_id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a warehouse number or ID and a product number or ID to open the stock position record." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct LearnPort(Arc<dyn erpx_learn_product_ui::LearnPort>);

impl PartialEq for LearnPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_learn_port(held: Option<erpx_client::Context>) -> LearnPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_learn_product_ui::HttpLearnPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    LearnPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LearnScreen {
    Home,
    Courses,
    Course,
    Assignments,
    Assignment,
    Mine,
    LearnerSettings,
    LearnerRecord,
}

fn learn_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn learn_id_trims_and_rejects_empty() {
    assert_eq!(learn_id("  course-1  "), Some("course-1".to_owned()));
    assert_eq!(learn_id(""), None);
    assert_eq!(learn_id("   "), None);
}

#[component]
fn LrnHomeView(port: LearnPort, slug: String) -> Element {
    erpx_learn_product_ui::LearnHome(port.0, slug)
}

#[component]
fn LrnListView(port: LearnPort, slug: String) -> Element {
    erpx_learn_product_ui::CourseList(port.0, slug)
}

#[component]
fn LrnCourseView(port: LearnPort, slug: String, id: String) -> Element {
    erpx_learn_product_ui::CourseRecord(port.0, slug, id)
}

#[component]
fn LrnAssignmentsView(port: LearnPort, slug: String) -> Element {
    erpx_learn_product_ui::AssignmentList(port.0, slug)
}

#[component]
fn LrnAssignmentView(port: LearnPort, slug: String, id: String) -> Element {
    erpx_learn_product_ui::AssignmentRecord(port.0, slug, id)
}

#[component]
fn LrnMineView(port: LearnPort, slug: String) -> Element {
    erpx_learn_product_ui::MineList(port.0, slug)
}

#[component]
fn LrnSettingsView(port: LearnPort, slug: String) -> Element {
    erpx_learn_product_ui::LearnerSettings(port.0, slug, None)
}

#[component]
fn LrnLearnerView(port: LearnPort, slug: String, id: String) -> Element {
    erpx_learn_product_ui::LearnerRecordPaneSection(port.0, slug, id, None)
}

#[component]
fn LearnPanel(port: LearnPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| LearnScreen::Home);
    let mut course_text = use_signal(String::new);
    let mut course_id = use_signal(|| None::<String>);
    let mut assignment_text = use_signal(String::new);
    let mut assignment_id = use_signal(|| None::<String>);
    let mut learner_text = use_signal(String::new);
    let mut learner_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let course_value = course_text.read().clone();
    let assignment_value = assignment_text.read().clone();
    let learner_value = learner_text.read().clone();
    let course = course_id.read().clone();
    let assignment = assignment_id.read().clone();
    let learner = learner_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Learn",
            nav { class: "fx-tiles", aria_label: "Learn screens",
                button {
                    class: if now == LearnScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Home { "true" } else { "false" },
                    aria_label: "Open learn home",
                    onclick: move |_| screen.set(LearnScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::Courses { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Courses { "true" } else { "false" },
                    aria_label: "Open courses",
                    onclick: move |_| screen.set(LearnScreen::Courses),
                    span { class: "fx-tile-label", "Courses" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::Course { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Course { "true" } else { "false" },
                    aria_label: "Open course record",
                    onclick: move |_| screen.set(LearnScreen::Course),
                    span { class: "fx-tile-label", "Course record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::Assignments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Assignments { "true" } else { "false" },
                    aria_label: "Open assignments",
                    onclick: move |_| screen.set(LearnScreen::Assignments),
                    span { class: "fx-tile-label", "Assignments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::Assignment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Assignment { "true" } else { "false" },
                    aria_label: "Open assignment record",
                    onclick: move |_| screen.set(LearnScreen::Assignment),
                    span { class: "fx-tile-label", "Assignment record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::Mine { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::Mine { "true" } else { "false" },
                    aria_label: "Open my learning",
                    onclick: move |_| screen.set(LearnScreen::Mine),
                    span { class: "fx-tile-label", "My learning" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::LearnerSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::LearnerSettings { "true" } else { "false" },
                    aria_label: "Open learner settings",
                    onclick: move |_| screen.set(LearnScreen::LearnerSettings),
                    span { class: "fx-tile-label", "Learner settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == LearnScreen::LearnerRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == LearnScreen::LearnerRecord { "true" } else { "false" },
                    aria_label: "Open learner record",
                    onclick: move |_| screen.set(LearnScreen::LearnerRecord),
                    span { class: "fx-tile-label", "Learner record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                LearnScreen::Home => rsx! {
                    LrnHomeView { port: LearnPort(port.clone()), slug: slug.clone() }
                },
                LearnScreen::Courses => rsx! {
                    LrnListView { port: LearnPort(port.clone()), slug: slug.clone() }
                },
                LearnScreen::Course => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{course_value}",
                            placeholder: "Course number or ID",
                            aria_label: "Course number or ID",
                            oninput: move |evt| course_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: learn_id(&course_value).is_none(),
                            onclick: move |_| course_id.set(learn_id(&course_text.read())),
                            "Open course"
                        }
                    }
                    if let Some(id) = &course {
                        div { key: "lrn-course-{id}",
                            LrnCourseView { port: LearnPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a course number or ID to open the course." }
                    }
                },
                LearnScreen::Assignments => rsx! {
                    LrnAssignmentsView { port: LearnPort(port.clone()), slug: slug.clone() }
                },
                LearnScreen::Assignment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{assignment_value}",
                            placeholder: "Assignment number or ID",
                            aria_label: "Assignment number or ID",
                            oninput: move |evt| assignment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: learn_id(&assignment_value).is_none(),
                            onclick: move |_| assignment_id.set(learn_id(&assignment_text.read())),
                            "Open assignment"
                        }
                    }
                    if let Some(id) = &assignment {
                        div { key: "lrn-assignment-{id}",
                            LrnAssignmentView { port: LearnPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an assignment number or ID to open the assignment." }
                    }
                },
                LearnScreen::Mine => rsx! {
                    LrnMineView { port: LearnPort(port.clone()), slug: slug.clone() }
                },
                LearnScreen::LearnerSettings => rsx! {
                    LrnSettingsView { port: LearnPort(port.clone()), slug: slug.clone() }
                },
                LearnScreen::LearnerRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{learner_value}",
                            placeholder: "Learner number or ID",
                            aria_label: "Learner number or ID",
                            oninput: move |evt| learner_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: learn_id(&learner_value).is_none(),
                            onclick: move |_| learner_id.set(learn_id(&learner_text.read())),
                            "Open learner"
                        }
                    }
                    if let Some(id) = &learner {
                        div { key: "lrn-learner-{id}",
                            LrnLearnerView { port: LearnPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a learner number or ID to open the learner record." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct RecruitPort(Arc<dyn erpx_recruit_product_ui::RecruitPort>);

impl PartialEq for RecruitPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_recruit_port(held: Option<erpx_client::Context>) -> RecruitPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_recruit_product_ui::HttpRecruitPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    RecruitPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecruitScreen {
    Home,
    Requisitions,
    Requisition,
    Pipeline,
    Applications,
    Application,
    Candidate,
    Privacy,
}

fn recruit_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn recruit_id_trims_and_rejects_empty() {
    assert_eq!(recruit_id("  req-1  "), Some("req-1".to_owned()));
    assert_eq!(recruit_id(""), None);
    assert_eq!(recruit_id("   "), None);
}

#[component]
fn RecRecruitHomeView(port: RecruitPort, slug: String) -> Element {
    erpx_recruit_product_ui::RecruitHome(port.0, slug)
}

#[component]
fn RecRequisitionListView(port: RecruitPort, slug: String) -> Element {
    erpx_recruit_product_ui::RequisitionList(port.0, slug)
}

#[component]
fn RecRequisitionRecordView(port: RecruitPort, slug: String, id: String) -> Element {
    erpx_recruit_product_ui::RequisitionRecord(port.0, slug, id)
}

#[component]
fn RecCandidatePipelineView(port: RecruitPort, slug: String) -> Element {
    erpx_recruit_product_ui::CandidatePipeline(port.0, slug)
}

#[component]
fn RecApplicationListView(port: RecruitPort, slug: String) -> Element {
    erpx_recruit_product_ui::ApplicationList(port.0, slug)
}

#[component]
fn RecApplicationRecordView(port: RecruitPort, slug: String, id: String) -> Element {
    erpx_recruit_product_ui::ApplicationRecord(port.0, slug, id)
}

#[component]
fn RecCandidateRecordView(port: RecruitPort, slug: String, id: String) -> Element {
    erpx_recruit_product_ui::CandidateRecord(port.0, slug, id)
}

#[component]
fn RecCandidatePrivacyRecordView(port: RecruitPort, slug: String, id: String) -> Element {
    erpx_recruit_product_ui::CandidatePrivacyRecord(port.0, slug, id)
}

#[component]
fn RecruitPanel(port: RecruitPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| RecruitScreen::Home);
    let mut req_text = use_signal(String::new);
    let mut req_id = use_signal(|| None::<String>);
    let mut app_text = use_signal(String::new);
    let mut app_id = use_signal(|| None::<String>);
    let mut cand_text = use_signal(String::new);
    let mut cand_id = use_signal(|| None::<String>);
    let mut priv_text = use_signal(String::new);
    let mut priv_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let req_value = req_text.read().clone();
    let app_value = app_text.read().clone();
    let cand_value = cand_text.read().clone();
    let priv_value = priv_text.read().clone();
    let req = req_id.read().clone();
    let app = app_id.read().clone();
    let cand = cand_id.read().clone();
    let priv_id_value = priv_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Recruit",
            nav { class: "fx-tiles", aria_label: "Recruit screens",
                button {
                    class: if now == RecruitScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Home { "true" } else { "false" },
                    aria_label: "Open home",
                    onclick: move |_| screen.set(RecruitScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Requisitions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Requisitions { "true" } else { "false" },
                    aria_label: "Open requisitions",
                    onclick: move |_| screen.set(RecruitScreen::Requisitions),
                    span { class: "fx-tile-label", "Requisitions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Requisition { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Requisition { "true" } else { "false" },
                    aria_label: "Open requisition",
                    onclick: move |_| screen.set(RecruitScreen::Requisition),
                    span { class: "fx-tile-label", "Requisition" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Pipeline { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Pipeline { "true" } else { "false" },
                    aria_label: "Open candidate pipeline",
                    onclick: move |_| screen.set(RecruitScreen::Pipeline),
                    span { class: "fx-tile-label", "Candidate pipeline" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Applications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Applications { "true" } else { "false" },
                    aria_label: "Open applications",
                    onclick: move |_| screen.set(RecruitScreen::Applications),
                    span { class: "fx-tile-label", "Applications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Application { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Application { "true" } else { "false" },
                    aria_label: "Open application",
                    onclick: move |_| screen.set(RecruitScreen::Application),
                    span { class: "fx-tile-label", "Application" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Candidate { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Candidate { "true" } else { "false" },
                    aria_label: "Open candidate",
                    onclick: move |_| screen.set(RecruitScreen::Candidate),
                    span { class: "fx-tile-label", "Candidate" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == RecruitScreen::Privacy { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == RecruitScreen::Privacy { "true" } else { "false" },
                    aria_label: "Open candidate privacy",
                    onclick: move |_| screen.set(RecruitScreen::Privacy),
                    span { class: "fx-tile-label", "Candidate privacy" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                RecruitScreen::Home => rsx! {
                    RecRecruitHomeView { port: RecruitPort(port.clone()), slug: slug.clone() }
                },
                RecruitScreen::Requisitions => rsx! {
                    RecRequisitionListView { port: RecruitPort(port.clone()), slug: slug.clone() }
                },
                RecruitScreen::Requisition => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{req_value}",
                            placeholder: "Requisition ID",
                            aria_label: "Requisition ID",
                            oninput: move |evt| req_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: recruit_id(&req_value).is_none(),
                            onclick: move |_| req_id.set(recruit_id(&req_text.read())),
                            "Open requisition"
                        }
                    }
                    if let Some(id) = &req {
                        div { key: "rec-requisition-{id}",
                            RecRequisitionRecordView { port: RecruitPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a requisition ID to open the requisition." }
                    }
                },
                RecruitScreen::Pipeline => rsx! {
                    RecCandidatePipelineView { port: RecruitPort(port.clone()), slug: slug.clone() }
                },
                RecruitScreen::Applications => rsx! {
                    RecApplicationListView { port: RecruitPort(port.clone()), slug: slug.clone() }
                },
                RecruitScreen::Application => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{app_value}",
                            placeholder: "Application ID",
                            aria_label: "Application ID",
                            oninput: move |evt| app_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: recruit_id(&app_value).is_none(),
                            onclick: move |_| app_id.set(recruit_id(&app_text.read())),
                            "Open application"
                        }
                    }
                    if let Some(id) = &app {
                        div { key: "rec-application-{id}",
                            RecApplicationRecordView { port: RecruitPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an application ID to open the application." }
                    }
                },
                RecruitScreen::Candidate => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{cand_value}",
                            placeholder: "Candidate ID",
                            aria_label: "Candidate ID",
                            oninput: move |evt| cand_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: recruit_id(&cand_value).is_none(),
                            onclick: move |_| cand_id.set(recruit_id(&cand_text.read())),
                            "Open candidate"
                        }
                    }
                    if let Some(id) = &cand {
                        div { key: "rec-candidate-{id}",
                            RecCandidateRecordView { port: RecruitPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a candidate ID to open the candidate." }
                    }
                },
                RecruitScreen::Privacy => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{priv_value}",
                            placeholder: "Candidate ID",
                            aria_label: "Candidate ID",
                            oninput: move |evt| priv_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: recruit_id(&priv_value).is_none(),
                            onclick: move |_| priv_id.set(recruit_id(&priv_text.read())),
                            "Open candidate privacy"
                        }
                    }
                    if let Some(id) = &priv_id_value {
                        div { key: "rec-privacy-{id}",
                            RecCandidatePrivacyRecordView { port: RecruitPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a candidate ID to open candidate privacy." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct ServicePort(Arc<dyn erpx_service_product_ui::ServicePort>);

impl PartialEq for ServicePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_service_port(held: Option<erpx_client::Context>) -> ServicePort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_service_product_ui::HttpServicePort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    ServicePort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServiceScreen {
    Home,
    Jobs,
    Job,
    Exceptions,
    Exception,
    SupportCase,
    Customers,
    Requests,
    Orders,
    Agreements,
    PartsSetup,
    InitialCounts,
    InitialCount,
    Collaboration,
    Inbox,
    Evidence,
    Reports,
    PartsPrerequisites,
}

fn service_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn service_id_trims_and_rejects_empty() {
    assert_eq!(service_id("  svc-1  "), Some("svc-1".to_owned()));
    assert_eq!(service_id(""), None);
    assert_eq!(service_id("   "), None);
}

#[component]
fn ServiceHomeView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::ServiceHome(port.0, slug)
}

#[component]
fn JobListView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::JobList(port.0, slug)
}

#[component]
fn JobRecordView(port: ServicePort, slug: String, id: String) -> Element {
    erpx_service_product_ui::JobRecord(port.0, slug, id)
}

#[component]
fn ExceptionListView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::ExceptionList(port.0, slug)
}

#[component]
fn ExceptionRecordView(port: ServicePort, slug: String, id: String) -> Element {
    erpx_service_product_ui::ExceptionRecord(port.0, slug, id)
}

#[component]
fn SupportRecordView(port: ServicePort, slug: String, id: String) -> Element {
    erpx_service_product_ui::SupportRecord(port.0, slug, id)
}

#[component]
fn CustomerPreparationView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::CustomerPreparationScreen(port.0, slug)
}

#[component]
fn RequestView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::RequestScreen(port.0, slug)
}

#[component]
fn OrderCreateView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::OrderCreateScreen(port.0, slug)
}

#[component]
fn AgreementView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::AgreementScreen(port.0, slug)
}

#[component]
fn PartsSetupView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::PartsSetupScreen(port.0, slug)
}

#[component]
fn InitialCountListView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::InitialCountScreen(port.0, slug)
}

#[component]
fn InitialCountRecordView(port: ServicePort, slug: String, id: String) -> Element {
    erpx_service_product_ui::InitialCountRecordScreen(port.0, slug, id)
}

#[component]
fn CollaborationListView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::CollaborationList(port.0, slug)
}

#[component]
fn InboxListView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::InboxList(port.0, slug)
}

#[component]
fn ExecutiveEvidenceView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::ExecutiveEvidenceScreen(port.0, slug)
}

#[component]
fn ExecutiveReportView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::ExecutiveScreen(port.0, slug)
}

#[component]
fn PartsPrerequisitesView(port: ServicePort, slug: String) -> Element {
    erpx_service_product_ui::PartsPrerequisitesScreen(port.0, slug)
}

#[component]
fn ServicePanel(port: ServicePort, slug: String) -> Element {
    let mut screen = use_signal(|| ServiceScreen::Home);
    let mut job_text = use_signal(String::new);
    let mut job_id = use_signal(|| None::<String>);
    let mut exc_text = use_signal(String::new);
    let mut exc_id = use_signal(|| None::<String>);
    let mut ticket_text = use_signal(String::new);
    let mut ticket_id = use_signal(|| None::<String>);
    let mut count_text = use_signal(String::new);
    let mut count_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let job_value = job_text.read().clone();
    let exc_value = exc_text.read().clone();
    let ticket_value = ticket_text.read().clone();
    let count_value = count_text.read().clone();
    let job = job_id.read().clone();
    let exc = exc_id.read().clone();
    let ticket = ticket_id.read().clone();
    let count = count_id.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Service",
            nav { class: "fx-tiles", aria_label: "Service screens",
                button {
                    class: if now == ServiceScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Home { "true" } else { "false" },
                    aria_label: "Open service home",
                    onclick: move |_| screen.set(ServiceScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Jobs { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Jobs { "true" } else { "false" },
                    aria_label: "Open jobs",
                    onclick: move |_| screen.set(ServiceScreen::Jobs),
                    span { class: "fx-tile-label", "Jobs" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Job { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Job { "true" } else { "false" },
                    aria_label: "Open job",
                    onclick: move |_| screen.set(ServiceScreen::Job),
                    span { class: "fx-tile-label", "Job" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Exceptions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Exceptions { "true" } else { "false" },
                    aria_label: "Open exceptions",
                    onclick: move |_| screen.set(ServiceScreen::Exceptions),
                    span { class: "fx-tile-label", "Exceptions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Exception { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Exception { "true" } else { "false" },
                    aria_label: "Open exception",
                    onclick: move |_| screen.set(ServiceScreen::Exception),
                    span { class: "fx-tile-label", "Exception" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::SupportCase { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::SupportCase { "true" } else { "false" },
                    aria_label: "Open support case",
                    onclick: move |_| screen.set(ServiceScreen::SupportCase),
                    span { class: "fx-tile-label", "Support case" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Customers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Customers { "true" } else { "false" },
                    aria_label: "Open customers",
                    onclick: move |_| screen.set(ServiceScreen::Customers),
                    span { class: "fx-tile-label", "Customers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Requests { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Requests { "true" } else { "false" },
                    aria_label: "Open requests",
                    onclick: move |_| screen.set(ServiceScreen::Requests),
                    span { class: "fx-tile-label", "Requests" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Orders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Orders { "true" } else { "false" },
                    aria_label: "Open create order",
                    onclick: move |_| screen.set(ServiceScreen::Orders),
                    span { class: "fx-tile-label", "Create order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Agreements { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Agreements { "true" } else { "false" },
                    aria_label: "Open agreements",
                    onclick: move |_| screen.set(ServiceScreen::Agreements),
                    span { class: "fx-tile-label", "Agreements" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::PartsSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::PartsSetup { "true" } else { "false" },
                    aria_label: "Open parts setup",
                    onclick: move |_| screen.set(ServiceScreen::PartsSetup),
                    span { class: "fx-tile-label", "Parts setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::InitialCounts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::InitialCounts { "true" } else { "false" },
                    aria_label: "Open initial counts",
                    onclick: move |_| screen.set(ServiceScreen::InitialCounts),
                    span { class: "fx-tile-label", "Initial counts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::InitialCount { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::InitialCount { "true" } else { "false" },
                    aria_label: "Open initial count",
                    onclick: move |_| screen.set(ServiceScreen::InitialCount),
                    span { class: "fx-tile-label", "Initial count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Collaboration { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Collaboration { "true" } else { "false" },
                    aria_label: "Open collaboration",
                    onclick: move |_| screen.set(ServiceScreen::Collaboration),
                    span { class: "fx-tile-label", "Collaboration" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Inbox { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Inbox { "true" } else { "false" },
                    aria_label: "Open inbox",
                    onclick: move |_| screen.set(ServiceScreen::Inbox),
                    span { class: "fx-tile-label", "Inbox" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Evidence { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Evidence { "true" } else { "false" },
                    aria_label: "Open field visit evidence",
                    onclick: move |_| screen.set(ServiceScreen::Evidence),
                    span { class: "fx-tile-label", "Field visit evidence" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::Reports { "true" } else { "false" },
                    aria_label: "Open field reports",
                    onclick: move |_| screen.set(ServiceScreen::Reports),
                    span { class: "fx-tile-label", "Field reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == ServiceScreen::PartsPrerequisites { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == ServiceScreen::PartsPrerequisites { "true" } else { "false" },
                    aria_label: "Open service parts prerequisites",
                    onclick: move |_| screen.set(ServiceScreen::PartsPrerequisites),
                    span { class: "fx-tile-label", "Service parts prerequisites" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                ServiceScreen::Home => rsx! {
                    ServiceHomeView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Jobs => rsx! {
                    JobListView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Job => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{job_value}",
                            placeholder: "Job ID",
                            aria_label: "Job ID",
                            oninput: move |evt| job_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: service_id(&job_value).is_none(),
                            onclick: move |_| job_id.set(service_id(&job_text.read())),
                            "Open job"
                        }
                    }
                    if let Some(id) = &job {
                        div { key: "{id}",
                            JobRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a job ID to open the job." }
                    }
                },
                ServiceScreen::Exceptions => rsx! {
                    ExceptionListView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Exception => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{exc_value}",
                            placeholder: "Exception ID",
                            aria_label: "Exception ID",
                            oninput: move |evt| exc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: service_id(&exc_value).is_none(),
                            onclick: move |_| exc_id.set(service_id(&exc_text.read())),
                            "Open exception"
                        }
                    }
                    if let Some(id) = &exc {
                        div { key: "{id}",
                            ExceptionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an exception ID to open the exception." }
                    }
                },
                ServiceScreen::SupportCase => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ticket_value}",
                            placeholder: "Ticket ID",
                            aria_label: "Ticket ID",
                            oninput: move |evt| ticket_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: service_id(&ticket_value).is_none(),
                            onclick: move |_| ticket_id.set(service_id(&ticket_text.read())),
                            "Open support case"
                        }
                    }
                    if let Some(id) = &ticket {
                        div { key: "{id}",
                            SupportRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a ticket ID to open the support case." }
                    }
                },
                ServiceScreen::Customers => rsx! {
                    CustomerPreparationView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Requests => rsx! {
                    RequestView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Orders => rsx! {
                    OrderCreateView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Agreements => rsx! {
                    AgreementView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::PartsSetup => rsx! {
                    PartsSetupView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::InitialCounts => rsx! {
                    InitialCountListView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::InitialCount => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{count_value}",
                            placeholder: "Initial count ID",
                            aria_label: "Initial count ID",
                            oninput: move |evt| count_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: service_id(&count_value).is_none(),
                            onclick: move |_| count_id.set(service_id(&count_text.read())),
                            "Open initial count"
                        }
                    }
                    if let Some(id) = &count {
                        div { key: "{id}",
                            InitialCountRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial count ID to open the initial count." }
                    }
                },
                ServiceScreen::Collaboration => rsx! {
                    CollaborationListView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Inbox => rsx! {
                    InboxListView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Evidence => rsx! {
                    ExecutiveEvidenceView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::Reports => rsx! {
                    ExecutiveReportView { port: port.clone(), slug: slug.clone() }
                },
                ServiceScreen::PartsPrerequisites => rsx! {
                    PartsPrerequisitesView { port: port.clone(), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct AppsPort(Arc<dyn erpx_apps_product_ui::AppsPort>);

impl PartialEq for AppsPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_apps_port(held: Option<erpx_client::Context>) -> AppsPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_apps_product_ui::HttpAppsPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    AppsPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AppsScreen {
    Home,
    Posts,
    Post,
    PostCompose,
    PostActions,
    PostComments,
    PostRevisions,
    PostRecordActions,
    Report,
    CommentActions,
    Stories,
    StoryCompose,
    TopicFollow,
    Notices,
    NoticeCompose,
    Notice,
    Notifications,
    Forms,
    Calendar,
    CalendarView,
    CalendarAt,
    Appointments,
    AppointmentCompose,
    AppointmentActions,
    Announcements,
    AnnouncementCompose,
    AnnouncementActions,
    Hierarchy,
    DailyPlan,
    Conversations,
    Conversation,
    People,
    Team,
    RoomCompose,
    TeamCompose,
    ChannelCompose,
    MessageCompose,
    RoomManage,
    TeamManage,
    Handbook,
    HandbookRecord,
    HandbookCompose,
    HandbookActions,
    HandbookUpdate,
    HandbookEditors,
    Executive,
    ExecutiveRecord,
    ExecutiveData,
}

fn apps_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn apps_id_trims_and_rejects_empty() {
    assert_eq!(apps_id("  post-1  "), Some("post-1".to_owned()));
    assert_eq!(apps_id(""), None);
    assert_eq!(apps_id("   "), None);
}

#[component]
fn AppsPostActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(post))) => rsx! {
                    { erpx_apps_product_ui::PostActions(port.0.clone(), slug.clone(), post.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Post not found" } },
            }
        }
    }
}

#[component]
fn AppsPostRecordActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_post(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(post))) => rsx! {
                    { erpx_apps_product_ui::PostRecordActions(port.0.clone(), slug.clone(), post.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Post not found" } },
            }
        }
    }
}

#[component]
fn AppsAppointmentActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.list_appointments(&erpx_apps_product_ui::CalQuery::default()).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|event| event.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(event))) => rsx! {
                    { erpx_apps_product_ui::AppointmentActions(port.0.clone(), slug.clone(), event.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Appointment not found" } },
            }
        }
    }
}

#[component]
fn AppsAnnouncementActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let page = p.list_announcements(&erpx_apps_product_ui::CalQuery::default()).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|event| event.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(event))) => rsx! {
                    { erpx_apps_product_ui::AnnouncementActions(port.0.clone(), slug.clone(), event.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Announcement not found" } },
            }
        }
    }
}

#[component]
fn AppsHandbookActionsView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match p.get_handbook_article(&want, true, None).await {
                Err(erpx_apps_product_ui::AppsError::Forbidden(_)) => {
                    p.get_handbook_article(&want, false, None).await
                }
                other => other,
            }
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_apps_product_ui::HandbookArticleActions(port.0.clone(), slug.clone(), detail.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Article not found" } },
            }
        }
    }
}

#[component]
fn AppsHandbookUpdateView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match p.get_handbook_article(&want, true, None).await {
                Err(erpx_apps_product_ui::AppsError::Forbidden(_)) => {
                    p.get_handbook_article(&want, false, None).await
                }
                other => other,
            }
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(detail))) => rsx! {
                    { erpx_apps_product_ui::HandbookUpdateForm(port.0.clone(), slug.clone(), detail.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Article not found" } },
            }
        }
    }
}

#[component]
fn AppsExecutiveDataView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_executive_report(&want).await }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(report))) => rsx! {
                    { erpx_apps_product_ui::ExecutiveDataSection(port.0.clone(), slug.clone(), id.clone(), report.filters.clone(), report.locked_filters) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Report not found" } },
            }
        }
    }
}

#[component]
fn AppsCommentActionsView(port: AppsPort, slug: String, post_id: String, comment_id: String) -> Element {
    let first = port.0.clone();
    let want_post = post_id.clone();
    let want_comment = comment_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want_post = want_post.clone();
        let want_comment = want_comment.clone();
        async move {
            let page = p.list_post_comments(&want_post, None).await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(page.items.into_iter().find(|comment| comment.id == want_comment))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(comment))) => rsx! {
                    { erpx_apps_product_ui::CommentRecordActions(port.0.clone(), slug.clone(), post_id.clone(), comment.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Comment not found" } },
            }
        }
    }
}

#[component]
fn AppsRoomManageView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let overview = p.list_conversations().await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(overview.rooms.into_iter().find(|room| room.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(room))) => rsx! {
                    { erpx_apps_product_ui::RoomManageForm(port.0.clone(), slug.clone(), room.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Room not found" } },
            }
        }
    }
}

#[component]
fn AppsTeamManageView(port: AppsPort, slug: String, id: String) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            let overview = p.list_conversations().await?;
            Ok::<_, erpx_apps_product_ui::AppsError>(overview.teams.into_iter().find(|team| team.id == want))
        }
    });
    let got = record.read();
    rsx! {
        div {
            match (*got).as_ref() {
                None => rsx! { p { class: "fx-muted", "Loading…" } },
                Some(Err(error)) => rsx! {
                    p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(error)}" }
                },
                Some(Ok(Some(team))) => rsx! {
                    { erpx_apps_product_ui::TeamManageForm(port.0.clone(), slug.clone(), team.clone()) }
                },
                Some(Ok(None)) => rsx! { p { class: "fx-muted", "Team not found" } },
            }
        }
    }
}

#[component]
fn AppsCalendarViewScreen(port: AppsPort) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => erpx_apps_product_ui::CalendarView(loaded.milestones),
        Some(Err(error)) => rsx! {
            p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(&error)}" }
        },
        None => rsx! {
            p { class: "fx-muted", "Loading…" }
        },
    }
}

#[component]
fn AppsCalendarAtScreen(port: AppsPort) -> Element {
    let first = port.0.clone();
    let page = use_resource(move || {
        let p = first.clone();
        async move { p.list_milestones(None).await }
    });
    let got = page.read().clone();
    match got {
        Some(Ok(loaded)) => erpx_apps_product_ui::CalendarViewAt(loaded.milestones, 0),
        Some(Err(error)) => rsx! {
            p { class: "fx-error", role: "alert", "{erpx_apps_product_ui::screens::error_line(&error)}" }
        },
        None => rsx! {
            p { class: "fx-muted", "Loading…" }
        },
    }
}

#[component]
fn ApsAppsHomeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AppsHome(port.0, slug)
}

#[component]
fn ApsPostListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PostList(port.0, slug)
}

#[component]
fn ApsPostRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostRecord(port.0, slug, id)
}

#[component]
fn ApsPostComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PostCompose(port.0, slug, "panel")
}

#[component]
fn ApsPostCommentsView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostComments(port.0, slug, id, "panel")
}

#[component]
fn ApsPostRevisionListView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::PostRevisionList(port.0, slug, id)
}

#[component]
fn ApsReportFormView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ReportForm(port.0, slug, id, "panel")
}

#[component]
fn ApsStoryListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::StoryList(port.0, slug)
}

#[component]
fn ApsStoryComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::StoryCompose(port.0, slug, "panel")
}

#[component]
fn ApsTopicFollowFormView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::TopicFollowForm(port.0, slug, "panel")
}

#[component]
fn ApsNoticeListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NoticeList(port.0, slug)
}

#[component]
fn ApsNoticeComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NoticeCompose(port.0, slug, "panel")
}

#[component]
fn ApsNoticeRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::NoticeRecord(port.0, slug, id)
}

#[component]
fn ApsNotificationListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::NotificationList(port.0, slug)
}

#[component]
fn ApsMenuFormView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::MenuForm(port.0, slug)
}

#[component]
fn ApsCalendarView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Calendar(port.0, slug, 0)
}

#[component]
fn ApsAppointmentsView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Appointments(port.0, slug)
}

#[component]
fn ApsAppointmentComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AppointmentCompose(port.0, slug, None, "panel")
}

#[component]
fn ApsAnnouncementsView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::Announcements(port.0, slug)
}

#[component]
fn ApsAnnouncementComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::AnnouncementCompose(port.0, slug, None, "panel")
}

#[component]
fn ApsHierarchyListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HierarchyList(port.0, slug)
}

#[component]
fn ApsDailyPlanView(port: AppsPort, slug: String, date: String) -> Element {
    erpx_apps_product_ui::DailyPlan(port.0, slug, date)
}

#[component]
fn ApsConversationListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::ConversationList(port.0, slug)
}

#[component]
fn ApsConversationView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::Conversation(port.0, slug, id)
}

#[component]
fn ApsPeopleListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::PeopleList(port.0, slug)
}

#[component]
fn ApsTeamScreenView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::TeamScreen(port.0, slug, id)
}

#[component]
fn ApsRoomComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::RoomCompose(port.0, slug, "panel")
}

#[component]
fn ApsTeamComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::TeamCompose(port.0, slug, "panel")
}

#[component]
fn ApsChannelComposeView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ChannelCompose(port.0, slug, id, "panel")
}

#[component]
fn ApsMessageComposeView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::MessageCompose(port.0, slug, id, "panel")
}

#[component]
fn ApsHandbookListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookList(port.0, slug)
}

#[component]
fn ApsHandbookRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::HandbookRecord(port.0, slug, id)
}

#[component]
fn ApsHandbookComposeView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookCompose(port.0, slug, "panel")
}

#[component]
fn ApsHandbookEditorListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::HandbookEditorList(port.0, slug)
}

#[component]
fn ApsExecutiveListView(port: AppsPort, slug: String) -> Element {
    erpx_apps_product_ui::ExecutiveList(port.0, slug)
}

#[component]
fn ApsExecutiveRecordView(port: AppsPort, slug: String, id: String) -> Element {
    erpx_apps_product_ui::ExecutiveRecord(port.0, slug, id)
}

#[component]
fn AppsPanel(port: AppsPort, slug: String) -> Element {
    let live = port.0.clone();
    let mut screen = use_signal(|| AppsScreen::Home);
    let mut post_text = use_signal(String::new);
    let mut post_id = use_signal(|| None::<String>);
    let mut pact_text = use_signal(String::new);
    let mut pact_id = use_signal(|| None::<String>);
    let mut pcom_text = use_signal(String::new);
    let mut pcom_id = use_signal(|| None::<String>);
    let mut prev_text = use_signal(String::new);
    let mut prev_id = use_signal(|| None::<String>);
    let mut prec_text = use_signal(String::new);
    let mut prec_id = use_signal(|| None::<String>);
    let mut report_text = use_signal(String::new);
    let mut report_id = use_signal(|| None::<String>);
    let mut cpost_text = use_signal(String::new);
    let mut cpost_id = use_signal(|| None::<String>);
    let mut comment_text = use_signal(String::new);
    let mut comment_id = use_signal(|| None::<String>);
    let mut notice_text = use_signal(String::new);
    let mut notice_id = use_signal(|| None::<String>);
    let mut exec_text = use_signal(String::new);
    let mut exec_id = use_signal(|| None::<String>);
    let mut edata_text = use_signal(String::new);
    let mut edata_id = use_signal(|| None::<String>);
    let mut hb_text = use_signal(String::new);
    let mut hb_id = use_signal(|| None::<String>);
    let mut hbact_text = use_signal(String::new);
    let mut hbact_id = use_signal(|| None::<String>);
    let mut hbupd_text = use_signal(String::new);
    let mut hbupd_id = use_signal(|| None::<String>);
    let mut appt_text = use_signal(String::new);
    let mut appt_id = use_signal(|| None::<String>);
    let mut ann_text = use_signal(String::new);
    let mut ann_id = use_signal(|| None::<String>);
    let mut room_text = use_signal(String::new);
    let mut room_id = use_signal(|| None::<String>);
    let mut team_text = use_signal(String::new);
    let mut team_id = use_signal(|| None::<String>);
    let mut chan_text = use_signal(String::new);
    let mut chan_id = use_signal(|| None::<String>);
    let mut msg_text = use_signal(String::new);
    let mut msg_id = use_signal(|| None::<String>);
    let mut rman_text = use_signal(String::new);
    let mut rman_id = use_signal(|| None::<String>);
    let mut tman_text = use_signal(String::new);
    let mut tman_id = use_signal(|| None::<String>);
    let mut plan_text = use_signal(String::new);
    let mut plan_date = use_signal(|| None::<String>);
    let now = *screen.read();
    let post_value = post_text.read().clone();
    let pact_value = pact_text.read().clone();
    let pcom_value = pcom_text.read().clone();
    let prev_value = prev_text.read().clone();
    let prec_value = prec_text.read().clone();
    let report_value = report_text.read().clone();
    let cpost_value = cpost_text.read().clone();
    let comment_value = comment_text.read().clone();
    let notice_value = notice_text.read().clone();
    let exec_value = exec_text.read().clone();
    let edata_value = edata_text.read().clone();
    let hb_value = hb_text.read().clone();
    let hbact_value = hbact_text.read().clone();
    let hbupd_value = hbupd_text.read().clone();
    let appt_value = appt_text.read().clone();
    let ann_value = ann_text.read().clone();
    let room_value = room_text.read().clone();
    let team_value = team_text.read().clone();
    let chan_value = chan_text.read().clone();
    let msg_value = msg_text.read().clone();
    let rman_value = rman_text.read().clone();
    let tman_value = tman_text.read().clone();
    let plan_value = plan_text.read().clone();
    let post = post_id.read().clone();
    let pact = pact_id.read().clone();
    let pcom = pcom_id.read().clone();
    let prev = prev_id.read().clone();
    let prec = prec_id.read().clone();
    let report = report_id.read().clone();
    let cpost = cpost_id.read().clone();
    let comment = comment_id.read().clone();
    let notice = notice_id.read().clone();
    let exec = exec_id.read().clone();
    let edata = edata_id.read().clone();
    let hb = hb_id.read().clone();
    let hbact = hbact_id.read().clone();
    let hbupd = hbupd_id.read().clone();
    let appt = appt_id.read().clone();
    let ann = ann_id.read().clone();
    let room = room_id.read().clone();
    let team = team_id.read().clone();
    let chan = chan_id.read().clone();
    let msg = msg_id.read().clone();
    let rman = rman_id.read().clone();
    let tman = tman_id.read().clone();
    let plan = plan_date.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Apps",
            nav { class: "fx-tiles", aria_label: "Apps screens",
                button {
                    class: if now == AppsScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Home { "true" } else { "false" },
                    aria_label: "Open apps home",
                    onclick: move |_| screen.set(AppsScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Posts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Posts { "true" } else { "false" },
                    aria_label: "Open posts",
                    onclick: move |_| screen.set(AppsScreen::Posts),
                    span { class: "fx-tile-label", "Posts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Post { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Post { "true" } else { "false" },
                    aria_label: "Open post",
                    onclick: move |_| screen.set(AppsScreen::Post),
                    span { class: "fx-tile-label", "Post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::PostCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostCompose { "true" } else { "false" },
                    aria_label: "Open new post",
                    onclick: move |_| screen.set(AppsScreen::PostCompose),
                    span { class: "fx-tile-label", "New post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::PostActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostActions { "true" } else { "false" },
                    aria_label: "Open post actions",
                    onclick: move |_| screen.set(AppsScreen::PostActions),
                    span { class: "fx-tile-label", "Post actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::PostComments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostComments { "true" } else { "false" },
                    aria_label: "Open post comments",
                    onclick: move |_| screen.set(AppsScreen::PostComments),
                    span { class: "fx-tile-label", "Post comments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::PostRevisions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostRevisions { "true" } else { "false" },
                    aria_label: "Open post revisions",
                    onclick: move |_| screen.set(AppsScreen::PostRevisions),
                    span { class: "fx-tile-label", "Post revisions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::PostRecordActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::PostRecordActions { "true" } else { "false" },
                    aria_label: "Open post record actions",
                    onclick: move |_| screen.set(AppsScreen::PostRecordActions),
                    span { class: "fx-tile-label", "Post record actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Report { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Report { "true" } else { "false" },
                    aria_label: "Open report post",
                    onclick: move |_| screen.set(AppsScreen::Report),
                    span { class: "fx-tile-label", "Report post" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::CommentActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CommentActions { "true" } else { "false" },
                    aria_label: "Open comment actions",
                    onclick: move |_| screen.set(AppsScreen::CommentActions),
                    span { class: "fx-tile-label", "Comment actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Stories { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Stories { "true" } else { "false" },
                    aria_label: "Open stories",
                    onclick: move |_| screen.set(AppsScreen::Stories),
                    span { class: "fx-tile-label", "Stories" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::StoryCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::StoryCompose { "true" } else { "false" },
                    aria_label: "Open new story",
                    onclick: move |_| screen.set(AppsScreen::StoryCompose),
                    span { class: "fx-tile-label", "New story" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::TopicFollow { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TopicFollow { "true" } else { "false" },
                    aria_label: "Open topic follow",
                    onclick: move |_| screen.set(AppsScreen::TopicFollow),
                    span { class: "fx-tile-label", "Topic follow" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Notices { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notices { "true" } else { "false" },
                    aria_label: "Open notices",
                    onclick: move |_| screen.set(AppsScreen::Notices),
                    span { class: "fx-tile-label", "Notices" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::NoticeCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::NoticeCompose { "true" } else { "false" },
                    aria_label: "Open new notice",
                    onclick: move |_| screen.set(AppsScreen::NoticeCompose),
                    span { class: "fx-tile-label", "New notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Notice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notice { "true" } else { "false" },
                    aria_label: "Open notice",
                    onclick: move |_| screen.set(AppsScreen::Notice),
                    span { class: "fx-tile-label", "Notice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open notifications",
                    onclick: move |_| screen.set(AppsScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Forms { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Forms { "true" } else { "false" },
                    aria_label: "Open forms",
                    onclick: move |_| screen.set(AppsScreen::Forms),
                    span { class: "fx-tile-label", "Forms" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Calendar { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Calendar { "true" } else { "false" },
                    aria_label: "Open calendar",
                    onclick: move |_| screen.set(AppsScreen::Calendar),
                    span { class: "fx-tile-label", "Calendar" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::CalendarView { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CalendarView { "true" } else { "false" },
                    aria_label: "Open calendar view",
                    onclick: move |_| screen.set(AppsScreen::CalendarView),
                    span { class: "fx-tile-label", "Calendar view" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::CalendarAt { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::CalendarAt { "true" } else { "false" },
                    aria_label: "Open calendar at offset",
                    onclick: move |_| screen.set(AppsScreen::CalendarAt),
                    span { class: "fx-tile-label", "Calendar at offset" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Appointments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Appointments { "true" } else { "false" },
                    aria_label: "Open appointments",
                    onclick: move |_| screen.set(AppsScreen::Appointments),
                    span { class: "fx-tile-label", "Appointments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::AppointmentCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AppointmentCompose { "true" } else { "false" },
                    aria_label: "Open new appointment",
                    onclick: move |_| screen.set(AppsScreen::AppointmentCompose),
                    span { class: "fx-tile-label", "New appointment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::AppointmentActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AppointmentActions { "true" } else { "false" },
                    aria_label: "Open appointment actions",
                    onclick: move |_| screen.set(AppsScreen::AppointmentActions),
                    span { class: "fx-tile-label", "Appointment actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Announcements { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Announcements { "true" } else { "false" },
                    aria_label: "Open announcements",
                    onclick: move |_| screen.set(AppsScreen::Announcements),
                    span { class: "fx-tile-label", "Announcements" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::AnnouncementCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AnnouncementCompose { "true" } else { "false" },
                    aria_label: "Open new announcement",
                    onclick: move |_| screen.set(AppsScreen::AnnouncementCompose),
                    span { class: "fx-tile-label", "New announcement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::AnnouncementActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::AnnouncementActions { "true" } else { "false" },
                    aria_label: "Open announcement actions",
                    onclick: move |_| screen.set(AppsScreen::AnnouncementActions),
                    span { class: "fx-tile-label", "Announcement actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Hierarchy { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Hierarchy { "true" } else { "false" },
                    aria_label: "Open hierarchy",
                    onclick: move |_| screen.set(AppsScreen::Hierarchy),
                    span { class: "fx-tile-label", "Hierarchy" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::DailyPlan { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::DailyPlan { "true" } else { "false" },
                    aria_label: "Open daily plan",
                    onclick: move |_| screen.set(AppsScreen::DailyPlan),
                    span { class: "fx-tile-label", "Daily plan" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Conversations { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Conversations { "true" } else { "false" },
                    aria_label: "Open conversations",
                    onclick: move |_| screen.set(AppsScreen::Conversations),
                    span { class: "fx-tile-label", "Conversations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Conversation { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Conversation { "true" } else { "false" },
                    aria_label: "Open conversation",
                    onclick: move |_| screen.set(AppsScreen::Conversation),
                    span { class: "fx-tile-label", "Conversation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::People { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::People { "true" } else { "false" },
                    aria_label: "Open people",
                    onclick: move |_| screen.set(AppsScreen::People),
                    span { class: "fx-tile-label", "People" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Team { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Team { "true" } else { "false" },
                    aria_label: "Open team",
                    onclick: move |_| screen.set(AppsScreen::Team),
                    span { class: "fx-tile-label", "Team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::RoomCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoomCompose { "true" } else { "false" },
                    aria_label: "Open new room",
                    onclick: move |_| screen.set(AppsScreen::RoomCompose),
                    span { class: "fx-tile-label", "New room" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::TeamCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TeamCompose { "true" } else { "false" },
                    aria_label: "Open new team",
                    onclick: move |_| screen.set(AppsScreen::TeamCompose),
                    span { class: "fx-tile-label", "New team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::ChannelCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ChannelCompose { "true" } else { "false" },
                    aria_label: "Open new channel",
                    onclick: move |_| screen.set(AppsScreen::ChannelCompose),
                    span { class: "fx-tile-label", "New channel" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::MessageCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::MessageCompose { "true" } else { "false" },
                    aria_label: "Open new message",
                    onclick: move |_| screen.set(AppsScreen::MessageCompose),
                    span { class: "fx-tile-label", "New message" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::RoomManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::RoomManage { "true" } else { "false" },
                    aria_label: "Open manage room",
                    onclick: move |_| screen.set(AppsScreen::RoomManage),
                    span { class: "fx-tile-label", "Manage room" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::TeamManage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::TeamManage { "true" } else { "false" },
                    aria_label: "Open manage team",
                    onclick: move |_| screen.set(AppsScreen::TeamManage),
                    span { class: "fx-tile-label", "Manage team" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Handbook { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Handbook { "true" } else { "false" },
                    aria_label: "Open handbook",
                    onclick: move |_| screen.set(AppsScreen::Handbook),
                    span { class: "fx-tile-label", "Handbook" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::HandbookRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookRecord { "true" } else { "false" },
                    aria_label: "Open handbook article",
                    onclick: move |_| screen.set(AppsScreen::HandbookRecord),
                    span { class: "fx-tile-label", "Handbook article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::HandbookCompose { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookCompose { "true" } else { "false" },
                    aria_label: "Open new article",
                    onclick: move |_| screen.set(AppsScreen::HandbookCompose),
                    span { class: "fx-tile-label", "New article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::HandbookActions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookActions { "true" } else { "false" },
                    aria_label: "Open article actions",
                    onclick: move |_| screen.set(AppsScreen::HandbookActions),
                    span { class: "fx-tile-label", "Article actions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::HandbookUpdate { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookUpdate { "true" } else { "false" },
                    aria_label: "Open edit article",
                    onclick: move |_| screen.set(AppsScreen::HandbookUpdate),
                    span { class: "fx-tile-label", "Edit article" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::HandbookEditors { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::HandbookEditors { "true" } else { "false" },
                    aria_label: "Open editors",
                    onclick: move |_| screen.set(AppsScreen::HandbookEditors),
                    span { class: "fx-tile-label", "Editors" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::Executive { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::Executive { "true" } else { "false" },
                    aria_label: "Open executive",
                    onclick: move |_| screen.set(AppsScreen::Executive),
                    span { class: "fx-tile-label", "Executive" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::ExecutiveRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ExecutiveRecord { "true" } else { "false" },
                    aria_label: "Open executive report",
                    onclick: move |_| screen.set(AppsScreen::ExecutiveRecord),
                    span { class: "fx-tile-label", "Executive report" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == AppsScreen::ExecutiveData { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == AppsScreen::ExecutiveData { "true" } else { "false" },
                    aria_label: "Open executive data",
                    onclick: move |_| screen.set(AppsScreen::ExecutiveData),
                    span { class: "fx-tile-label", "Executive data" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                AppsScreen::Home => rsx! {
                    ApsAppsHomeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Posts => rsx! {
                    ApsPostListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Post => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{post_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| post_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&post_value).is_none(),
                            onclick: move |_| post_id.set(apps_id(&post_text.read())),
                            "Open post"
                        }
                    }
                    if let Some(id) = &post {
                        div { key: "app-post-{id}",
                            ApsPostRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open the post." }
                    }
                },
                AppsScreen::PostCompose => rsx! {
                    ApsPostComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::PostActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{pact_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| pact_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&pact_value).is_none(),
                            onclick: move |_| pact_id.set(apps_id(&pact_text.read())),
                            "Open post actions"
                        }
                    }
                    if let Some(id) = &pact {
                        div { key: "app-post-actions-{id}",
                            AppsPostActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post actions." }
                    }
                },
                AppsScreen::PostComments => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{pcom_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| pcom_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&pcom_value).is_none(),
                            onclick: move |_| pcom_id.set(apps_id(&pcom_text.read())),
                            "Open post comments"
                        }
                    }
                    if let Some(id) = &pcom {
                        div { key: "app-post-comments-{id}",
                            ApsPostCommentsView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post comments." }
                    }
                },
                AppsScreen::PostRevisions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{prev_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| prev_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&prev_value).is_none(),
                            onclick: move |_| prev_id.set(apps_id(&prev_text.read())),
                            "Open post revisions"
                        }
                    }
                    if let Some(id) = &prev {
                        div { key: "app-post-revisions-{id}",
                            ApsPostRevisionListView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post revisions." }
                    }
                },
                AppsScreen::PostRecordActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{prec_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| prec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&prec_value).is_none(),
                            onclick: move |_| prec_id.set(apps_id(&prec_text.read())),
                            "Open post record actions"
                        }
                    }
                    if let Some(id) = &prec {
                        div { key: "app-post-record-actions-{id}",
                            AppsPostRecordActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open post record actions." }
                    }
                },
                AppsScreen::Report => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{report_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| report_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&report_value).is_none(),
                            onclick: move |_| report_id.set(apps_id(&report_text.read())),
                            "Open report post"
                        }
                    }
                    if let Some(id) = &report {
                        div { key: "app-report-{id}",
                            ApsReportFormView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID to open the report form." }
                    }
                },
                AppsScreen::CommentActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{cpost_value}",
                            placeholder: "Post ID",
                            aria_label: "Post ID",
                            oninput: move |evt| cpost_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{comment_value}",
                            placeholder: "Comment ID",
                            aria_label: "Comment ID",
                            oninput: move |evt| comment_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&cpost_value).is_none() || apps_id(&comment_value).is_none(),
                            onclick: move |_| {
                                cpost_id.set(apps_id(&cpost_text.read()));
                                comment_id.set(apps_id(&comment_text.read()));
                            },
                            "Open comment actions"
                        }
                    }
                    if let (Some(post_id), Some(comment_id)) = (&cpost, &comment) {
                        div { key: "app-comment-actions-{post_id}-{comment_id}",
                            AppsCommentActionsView { port: port.clone(), slug: slug.clone(), post_id: post_id.clone(), comment_id: comment_id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a post ID and a comment ID to open comment actions." }
                    }
                },
                AppsScreen::Stories => rsx! {
                    ApsStoryListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::StoryCompose => rsx! {
                    ApsStoryComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::TopicFollow => rsx! {
                    ApsTopicFollowFormView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Notices => rsx! {
                    ApsNoticeListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::NoticeCompose => rsx! {
                    ApsNoticeComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Notice => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notice_value}",
                            placeholder: "Notice ID",
                            aria_label: "Notice ID",
                            oninput: move |evt| notice_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&notice_value).is_none(),
                            onclick: move |_| notice_id.set(apps_id(&notice_text.read())),
                            "Open notice"
                        }
                    }
                    if let Some(id) = &notice {
                        div { key: "app-notice-{id}",
                            ApsNoticeRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a notice ID to open the notice." }
                    }
                },
                AppsScreen::Notifications => rsx! {
                    ApsNotificationListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Forms => rsx! {
                    ApsMenuFormView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Calendar => rsx! {
                    ApsCalendarView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::CalendarView => rsx! {
                    AppsCalendarViewScreen { port: port.clone() }
                },
                AppsScreen::CalendarAt => rsx! {
                    AppsCalendarAtScreen { port: port.clone() }
                },
                AppsScreen::Appointments => rsx! {
                    ApsAppointmentsView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AppointmentCompose => rsx! {
                    ApsAppointmentComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AppointmentActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{appt_value}",
                            placeholder: "Appointment ID",
                            aria_label: "Appointment ID",
                            oninput: move |evt| appt_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&appt_value).is_none(),
                            onclick: move |_| appt_id.set(apps_id(&appt_text.read())),
                            "Open appointment actions"
                        }
                    }
                    if let Some(id) = &appt {
                        div { key: "app-appointment-actions-{id}",
                            AppsAppointmentActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an appointment ID to open appointment actions." }
                    }
                },
                AppsScreen::Announcements => rsx! {
                    ApsAnnouncementsView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AnnouncementCompose => rsx! {
                    ApsAnnouncementComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::AnnouncementActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{ann_value}",
                            placeholder: "Announcement ID",
                            aria_label: "Announcement ID",
                            oninput: move |evt| ann_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&ann_value).is_none(),
                            onclick: move |_| ann_id.set(apps_id(&ann_text.read())),
                            "Open announcement actions"
                        }
                    }
                    if let Some(id) = &ann {
                        div { key: "app-announcement-actions-{id}",
                            AppsAnnouncementActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an announcement ID to open announcement actions." }
                    }
                },
                AppsScreen::Hierarchy => rsx! {
                    ApsHierarchyListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::DailyPlan => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{plan_value}",
                            placeholder: "Plan date",
                            aria_label: "Plan date",
                            oninput: move |evt| plan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: !erpx_apps_product_ui::valid_plan_date(plan_value.trim()),
                            onclick: move |_| {
                                plan_date.set(erpx_apps_product_ui::valid_plan_date(plan_text.read().trim()).then(|| plan_text.read().trim().to_owned()))
                            },
                            "Open daily plan"
                        }
                    }
                    if let Some(date) = &plan {
                        div { key: "app-plan-{date}",
                            ApsDailyPlanView { port: AppsPort(live.clone()), slug: slug.clone(), date: date.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a valid plan date to open the daily plan." }
                    }
                },
                AppsScreen::Conversations => rsx! {
                    ApsConversationListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Conversation => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{room_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| room_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&room_value).is_none(),
                            onclick: move |_| room_id.set(apps_id(&room_text.read())),
                            "Open conversation"
                        }
                    }
                    if let Some(id) = &room {
                        div { key: "app-conversation-{id}",
                            ApsConversationView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open the conversation." }
                    }
                },
                AppsScreen::People => rsx! {
                    ApsPeopleListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Team => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{team_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| team_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&team_value).is_none(),
                            onclick: move |_| team_id.set(apps_id(&team_text.read())),
                            "Open team"
                        }
                    }
                    if let Some(id) = &team {
                        div { key: "app-team-{id}",
                            ApsTeamScreenView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open the team." }
                    }
                },
                AppsScreen::RoomCompose => rsx! {
                    ApsRoomComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::TeamCompose => rsx! {
                    ApsTeamComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::ChannelCompose => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{chan_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| chan_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&chan_value).is_none(),
                            onclick: move |_| chan_id.set(apps_id(&chan_text.read())),
                            "Open new channel"
                        }
                    }
                    if let Some(id) = &chan {
                        div { key: "app-channel-{id}",
                            ApsChannelComposeView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open the new channel form." }
                    }
                },
                AppsScreen::MessageCompose => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{msg_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| msg_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&msg_value).is_none(),
                            onclick: move |_| msg_id.set(apps_id(&msg_text.read())),
                            "Open new message"
                        }
                    }
                    if let Some(id) = &msg {
                        div { key: "app-message-{id}",
                            ApsMessageComposeView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open the new message form." }
                    }
                },
                AppsScreen::RoomManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{rman_value}",
                            placeholder: "Room ID",
                            aria_label: "Room ID",
                            oninput: move |evt| rman_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&rman_value).is_none(),
                            onclick: move |_| rman_id.set(apps_id(&rman_text.read())),
                            "Open manage room"
                        }
                    }
                    if let Some(id) = &rman {
                        div { key: "app-room-manage-{id}",
                            AppsRoomManageView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a room ID to open room management." }
                    }
                },
                AppsScreen::TeamManage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{tman_value}",
                            placeholder: "Team ID",
                            aria_label: "Team ID",
                            oninput: move |evt| tman_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&tman_value).is_none(),
                            onclick: move |_| tman_id.set(apps_id(&tman_text.read())),
                            "Open manage team"
                        }
                    }
                    if let Some(id) = &tman {
                        div { key: "app-team-manage-{id}",
                            AppsTeamManageView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a team ID to open team management." }
                    }
                },
                AppsScreen::Handbook => rsx! {
                    ApsHandbookListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::HandbookRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hb_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hb_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hb_value).is_none(),
                            onclick: move |_| hb_id.set(apps_id(&hb_text.read())),
                            "Open handbook article"
                        }
                    }
                    if let Some(id) = &hb {
                        div { key: "app-handbook-{id}",
                            ApsHandbookRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open the handbook article." }
                    }
                },
                AppsScreen::HandbookCompose => rsx! {
                    ApsHandbookComposeView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::HandbookActions => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hbact_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hbact_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hbact_value).is_none(),
                            onclick: move |_| hbact_id.set(apps_id(&hbact_text.read())),
                            "Open article actions"
                        }
                    }
                    if let Some(id) = &hbact {
                        div { key: "app-handbook-actions-{id}",
                            AppsHandbookActionsView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open article actions." }
                    }
                },
                AppsScreen::HandbookUpdate => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hbupd_value}",
                            placeholder: "Article ID",
                            aria_label: "Article ID",
                            oninput: move |evt| hbupd_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&hbupd_value).is_none(),
                            onclick: move |_| hbupd_id.set(apps_id(&hbupd_text.read())),
                            "Open edit article"
                        }
                    }
                    if let Some(id) = &hbupd {
                        div { key: "app-handbook-update-{id}",
                            AppsHandbookUpdateView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an article ID to open the edit article form." }
                    }
                },
                AppsScreen::HandbookEditors => rsx! {
                    ApsHandbookEditorListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::Executive => rsx! {
                    ApsExecutiveListView { port: AppsPort(live.clone()), slug: slug.clone() }
                },
                AppsScreen::ExecutiveRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{exec_value}",
                            placeholder: "Report ID",
                            aria_label: "Report ID",
                            oninput: move |evt| exec_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&exec_value).is_none(),
                            onclick: move |_| exec_id.set(apps_id(&exec_text.read())),
                            "Open executive report"
                        }
                    }
                    if let Some(id) = &exec {
                        div { key: "app-executive-{id}",
                            ApsExecutiveRecordView { port: AppsPort(live.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a report ID to open the executive report." }
                    }
                },
                AppsScreen::ExecutiveData => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{edata_value}",
                            placeholder: "Report ID",
                            aria_label: "Report ID",
                            oninput: move |evt| edata_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: apps_id(&edata_value).is_none(),
                            onclick: move |_| edata_id.set(apps_id(&edata_text.read())),
                            "Open executive data"
                        }
                    }
                    if let Some(id) = &edata {
                        div { key: "app-executive-data-{id}",
                            AppsExecutiveDataView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a report ID to open executive data." }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
struct BookPort(Arc<dyn erpx_booking_product_ui::BookingPort>);

impl PartialEq for BookPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_booking_port(held: Option<erpx_client::Context>) -> BookPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    let slug = if slug.is_empty() {
        "holding".to_owned()
    } else {
        slug
    };
    let origin = if erpx_booking_product_ui::valid_origin(&anchor) {
        anchor.clone()
    } else if erpx_booking_product_ui::valid_origin(&base) {
        base.clone()
    } else {
        "https://localhost".to_owned()
    };
    let base = if base.is_empty() { origin.clone() } else { base };
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    match erpx_booking_product_ui::HttpBookingPort::new(base, slug, origin, headers, transport) {
        Ok(http) => BookPort(Arc::new(http)),
        Err(_) => BookPort(Arc::new(
            erpx_booking_product_ui::HttpBookingPort::new(
                "https://localhost".to_owned(),
                "holding".to_owned(),
                "https://localhost".to_owned(),
                Vec::new(),
                blocked_transport("booking unavailable".to_owned()),
            )
            .expect("booking fallback port"),
        )),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BookingScreen {
    Hotels,
    Hotel,
    Payment,
    Manage,
    Document,
    Recover,
}

fn booking_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()
        && id.chars().count() <= 128
        && !id.chars().any(|ch| ch.is_whitespace() || ch.is_control()))
    .then(|| id.to_owned())
}

fn booking_token(text: &str) -> Option<String> {
    let token = text.trim();
    (!token.is_empty()
        && token.encode_utf16().count() <= 200
        && !token.chars().any(|ch| ch.is_whitespace() || ch.is_control()))
    .then(|| token.to_owned())
}

#[cfg(test)]
#[test]
fn booking_id_trims_and_rejects_empty() {
    assert_eq!(booking_id("  hotel-1  "), Some("hotel-1".to_owned()));
    assert_eq!(booking_id(""), None);
    assert_eq!(booking_id("   "), None);
    assert_eq!(booking_id("a b"), None);
    assert_eq!(booking_id(&"x".repeat(129)), None);
    assert_eq!(booking_id(&"x".repeat(128)), Some("x".repeat(128)));
}

#[cfg(test)]
#[test]
fn booking_token_trims_and_bounds_length() {
    assert_eq!(booking_token("  tok-1.sig  "), Some("tok-1.sig".to_owned()));
    assert_eq!(booking_token(""), None);
    assert_eq!(booking_token("   "), None);
    assert_eq!(booking_token("a b"), None);
    assert_eq!(booking_token(&"x".repeat(201)), None);
    assert_eq!(booking_token(&"x".repeat(200)), Some("x".repeat(200)));
}

fn booking_search() -> erpx_booking_product_ui::SearchInput {
    erpx_booking_product_ui::SearchInput {
        arrival: String::new(),
        departure: String::new(),
        adults: 1,
        child_ages: Vec::new(),
        quantity: 1,
    }
}

#[component]
fn BokHotelListView(port: BookPort, slug: String) -> Element {
    erpx_booking_product_ui::HotelList(port.0, slug, booking_search())
}

#[component]
fn BokHotelRecordScreenView(port: BookPort, slug: String, id: String) -> Element {
    erpx_booking_product_ui::HotelRecordScreen(port.0, slug, id, booking_search())
}

#[component]
fn BokPaymentRecordView(port: BookPort, slug: String, id: String, property: Option<String>) -> Element {
    erpx_booking_product_ui::PaymentRecord(port.0, slug, id, property)
}

#[component]
fn BokManageRecordView(port: BookPort, slug: String, id: String) -> Element {
    erpx_booking_product_ui::ManageRecord(port.0, slug, id)
}

#[component]
fn BokDocumentRecordView(port: BookPort, slug: String, manage: String, id: String) -> Element {
    erpx_booking_product_ui::DocumentRecord(port.0, slug, manage, id)
}

#[component]
fn BokRecoverRecordView(port: BookPort, slug: String) -> Element {
    erpx_booking_product_ui::RecoverRecord(port.0, slug)
}

#[component]
fn BookingPanel(port: BookPort, slug: String) -> Element {
    let port = port.0.clone();
    let mut screen = use_signal(|| BookingScreen::Hotels);
    let mut hotel_text = use_signal(String::new);
    let mut hotel_pick = use_signal(|| None::<String>);
    let mut attempt_text = use_signal(String::new);
    let mut attempt_pick = use_signal(|| None::<String>);
    let mut property_text = use_signal(String::new);
    let mut property_pick = use_signal(|| None::<String>);
    let mut token_text = use_signal(String::new);
    let mut token_pick = use_signal(|| None::<String>);
    let mut doc_token_text = use_signal(String::new);
    let mut doc_token_pick = use_signal(|| None::<String>);
    let mut doc_text = use_signal(String::new);
    let mut doc_pick = use_signal(|| None::<String>);
    let now = *screen.read();
    let hotel_value = hotel_text.read().clone();
    let attempt_value = attempt_text.read().clone();
    let property_value = property_text.read().clone();
    let token_value = token_text.read().clone();
    let doc_token_value = doc_token_text.read().clone();
    let doc_value = doc_text.read().clone();
    let hotel = hotel_pick.read().clone();
    let attempt = attempt_pick.read().clone();
    let property = property_pick.read().clone();
    let token = token_pick.read().clone();
    let doc_token = doc_token_pick.read().clone();
    let doc = doc_pick.read().clone();
    rsx! {
        section { class: "fx-card", aria_label: "Booking",
            nav { class: "fx-tiles", aria_label: "Booking screens",
                button {
                    class: if now == BookingScreen::Hotels { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Hotels { "true" } else { "false" },
                    aria_label: "Open hotels",
                    onclick: move |_| screen.set(BookingScreen::Hotels),
                    span { class: "fx-tile-label", "Hotels" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == BookingScreen::Hotel { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Hotel { "true" } else { "false" },
                    aria_label: "Open hotel record",
                    onclick: move |_| screen.set(BookingScreen::Hotel),
                    span { class: "fx-tile-label", "Hotel record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == BookingScreen::Payment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Payment { "true" } else { "false" },
                    aria_label: "Open payment",
                    onclick: move |_| screen.set(BookingScreen::Payment),
                    span { class: "fx-tile-label", "Payment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == BookingScreen::Manage { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Manage { "true" } else { "false" },
                    aria_label: "Open manage booking",
                    onclick: move |_| screen.set(BookingScreen::Manage),
                    span { class: "fx-tile-label", "Manage booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == BookingScreen::Document { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Document { "true" } else { "false" },
                    aria_label: "Open booking document",
                    onclick: move |_| screen.set(BookingScreen::Document),
                    span { class: "fx-tile-label", "Booking document" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    class: if now == BookingScreen::Recover { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == BookingScreen::Recover { "true" } else { "false" },
                    aria_label: "Open find booking",
                    onclick: move |_| screen.set(BookingScreen::Recover),
                    span { class: "fx-tile-label", "Find booking" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            match now {
                BookingScreen::Hotels => rsx! {
                    BokHotelListView { port: BookPort(port.clone()), slug: slug.clone() }
                },
                BookingScreen::Hotel => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{hotel_value}",
                            placeholder: "Hotel ID",
                            aria_label: "Hotel ID",
                            oninput: move |evt| hotel_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_id(&hotel_value).is_none(),
                            onclick: move |_| hotel_pick.set(booking_id(&hotel_text.read())),
                            "Open hotel"
                        }
                    }
                    if let Some(id) = &hotel {
                        div { key: "bk-hotel-{id}",
                            BokHotelRecordScreenView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a hotel ID to open the hotel." }
                    }
                },
                BookingScreen::Payment => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{attempt_value}",
                            placeholder: "Payment attempt token",
                            aria_label: "Payment attempt token",
                            oninput: move |evt| attempt_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{property_value}",
                            placeholder: "Hotel ID (optional)",
                            aria_label: "Hotel ID (optional)",
                            oninput: move |evt| property_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&attempt_value).is_none(),
                            onclick: move |_| {
                                attempt_pick.set(booking_token(&attempt_text.read()));
                                property_pick.set(booking_id(&property_text.read()));
                            },
                            "Open payment"
                        }
                    }
                    if let Some(id) = &attempt {
                        div { key: "bk-payment-{id}",
                            BokPaymentRecordView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone(), property: property.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a payment attempt token to open the payment." }
                    }
                },
                BookingScreen::Manage => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{token_value}",
                            placeholder: "Management token",
                            aria_label: "Management token",
                            oninput: move |evt| token_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&token_value).is_none(),
                            onclick: move |_| token_pick.set(booking_token(&token_text.read())),
                            "Open booking"
                        }
                    }
                    if let Some(id) = &token {
                        div { key: "bk-manage-{id}",
                            BokManageRecordView { port: BookPort(port.clone()), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a management token to open the booking." }
                    }
                },
                BookingScreen::Document => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_token_value}",
                            placeholder: "Management token",
                            aria_label: "Management token",
                            oninput: move |evt| doc_token_text.set(evt.value()),
                        }
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{doc_value}",
                            placeholder: "Document ID",
                            aria_label: "Document ID",
                            oninput: move |evt| doc_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: booking_token(&doc_token_value).is_none() || booking_id(&doc_value).is_none(),
                            onclick: move |_| {
                                doc_token_pick.set(booking_token(&doc_token_text.read()));
                                doc_pick.set(booking_id(&doc_text.read()));
                            },
                            "Open document"
                        }
                    }
                    if let (Some(manage), Some(id)) = (&doc_token, &doc) {
                        div { key: "bk-document-{id}",
                            BokDocumentRecordView { port: BookPort(port.clone()), slug: slug.clone(), manage: manage.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a management token and document ID to open the document." }
                    }
                },
                BookingScreen::Recover => rsx! {
                    BokRecoverRecordView { port: BookPort(port.clone()), slug: slug.clone() }
                },
            }
        }
    }
}

#[derive(Clone)]
struct AgentPort(Arc<dyn erpx_agent_product_ui::MenuEditorPort>);

impl PartialEq for AgentPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn live_agent_port(held: Option<erpx_client::Context>) -> AgentPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    AgentPort(Arc::new(erpx_agent_product_ui::HttpMenuEditorPort::new(
        base, slug, headers, transport,
    )))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CatalogView {
    apps: Vec<(String, String, String)>,
    modules: Vec<String>,
    fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CatalogState {
    Denied(String),
    Unavailable,
    Ready(CatalogView),
}

fn catalog_state(
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> CatalogState {
    if let Some(term) = denied_area(Some("catalogue"), work, preference) {
        return CatalogState::Denied(term);
    }
    let Some(work) = work.filter(|work| context_live(work)) else {
        return CatalogState::Unavailable;
    };
    CatalogState::Ready(CatalogView {
        apps: ordered_sections(Some(work), preference)
            .iter()
            .map(|section| {
                (
                    section.id().to_owned(),
                    section.label().to_owned(),
                    section.permission().unwrap_or("Start page").to_owned(),
                )
            })
            .collect(),
        modules: work.modules().to_vec(),
        fields: area_tiles(Some(work))
            .iter()
            .map(|tile| (tile.label.clone(), tile.caption()))
            .collect(),
    })
}

#[component]
fn CataloguePanel(
    work: Option<erpx_client::WorkContext>,
    preference: Option<erpx_client::Preference>,
) -> Element {
    match catalog_state(work.as_ref(), preference.as_ref()) {
        CatalogState::Denied(term) => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Area not available" }
                    p { class: "fx-muted", "Area {term} isn't available for your role in this workspace. Your permitted areas are offered above instead." }
                }
            }
        },
        CatalogState::Unavailable => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                p { class: "fx-muted", "Catalogue is unavailable for this workspace." }
            }
        },
        CatalogState::Ready(view) => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                h2 { class: "fx-h2", "Catalogue" }
                if !view.apps.is_empty() {
                    h3 { "Apps" }
                    ul {
                        for (id, label, stamp) in view.apps.clone() {
                            li { key: "{id}", "{label} ({id}) · {stamp}" }
                        }
                    }
                }
                if !view.modules.is_empty() {
                    h3 { "Modules" }
                    ul {
                        for module in view.modules.clone() {
                            li { key: "{module}", "{module}" }
                        }
                    }
                }
                if !view.fields.is_empty() {
                    h3 { "Fields" }
                    ul {
                        for (label, caption) in view.fields.clone() {
                            li { key: "{label}", "{label} · {caption}" }
                        }
                    }
                }
            }
        },
    }
}

#[component]
fn AgentPanel(port: AgentPort, slug: String) -> Element {
    erpx_agent_product_ui::MenuEditor(port.0, slug)
}

#[component]
pub fn FoundationScreen() -> Element {
    let state = use_signal(live_inbox);
    screen(state)
}

fn screen<P: erpx_client::InboxPort + 'static>(
    state: Signal<(
        erpx_client::Inbox<P>,
        Option<String>,
        String,
        Option<erpx_client::Context>,
    )>,
) -> Element {
    let UrlQuery {
        filter: initial_filter,
        q: initial_q,
        task: initial_task,
        area: initial_area,
        tiles: tiles_on,
    } = parse_query(&url_search());
    let mut selected = use_signal(|| None::<u64>);
    let want = use_signal(|| initial_task.clone());
    let mut gone = use_signal(|| None::<String>);
    let mut link_pages = use_signal(|| 0usize);
    let mut link_stamp = use_signal(|| None::<LinkStamp>);
    let mut filter = use_signal(|| initial_filter);
    let mut query = use_signal(|| initial_q);
    let mut composing = use_signal(|| false);
    let mut pending = use_signal(|| None::<String>);
    let mut drawer_open = use_signal(|| false);
    let mut drawer_focus = use_signal(|| 0usize);
    let mut ctx_focus = use_signal(|| 0usize);
    let mut sum_focus = use_signal(|| 0usize);
    let mut area_focus = use_signal(|| 0usize);
    let mut sec_focus = use_signal(|| 0usize);
    let mut error = use_signal(|| None::<String>);
    let mut notice = use_signal(|| None::<String>);
    let land = landing(state.read().0.work_context(), state.read().0.preference());
    let land_rev = state
        .read()
        .0
        .preference()
        .map(|saved| saved.revision())
        .unwrap_or(0);
    let mut area = use_signal(|| initial_area.clone().or_else(|| land.clone()));
    let mut draft = use_signal(|| land.clone());
    let mut draft_origin = use_signal(|| land.clone());
    let mut draft_base = use_signal(|| land_rev);
    use_effect(move || {
        let saved = state.read().0.preference().cloned();
        let draft_now = draft.read().clone();
        let origin_now = draft_origin.read().clone();
        let base_now = *draft_base.read();
        if let Some((choice, revision)) = draft_sync(
            draft_now.as_deref(),
            origin_now.as_deref(),
            base_now,
            saved.as_ref(),
        ) {
            draft_origin.set(choice.clone());
            draft.set(choice);
            draft_base.set(revision);
        }
    });
    let choice_message = use_signal(|| None::<String>);
    let mut finance_port = use_signal(|| live_finance_port(state.read().3.clone()));
    let mut sales_port = use_signal(|| live_sales_port(state.read().3.clone()));
    let mut assets_port = use_signal(|| live_assets_port(state.read().3.clone()));
    let mut pos_port = use_signal(|| live_pos_port(state.read().3.clone()));
    let mut projects_port = use_signal(|| live_projects_port(state.read().3.clone()));
    let mut support_port = use_signal(|| live_support_port(state.read().3.clone()));
    let mut manufacturing_port = use_signal(|| live_manufacturing_port(state.read().3.clone()));
    let mut pms_port = use_signal(|| live_pms_port(state.read().3.clone()));
    let mut crm_port = use_signal(|| live_crm_port(state.read().3.clone()));
    let mut customer_port = use_signal(|| live_customer_port(state.read().3.clone()));
    let mut legal_port = use_signal(|| live_legal_port(state.read().3.clone()));
    let mut portal_port = use_signal(|| live_portal_port(state.read().3.clone()));
    let mut it_port = use_signal(|| live_it_port(state.read().3.clone()));
    let mut people_port = use_signal(|| live_people_port(state.read().3.clone()));
    let mut supply_port = use_signal(|| live_supply_port(state.read().3.clone()));
    let mut learn_port = use_signal(|| live_learn_port(state.read().3.clone()));
    let mut recruit_port = use_signal(|| live_recruit_port(state.read().3.clone()));
    let mut service_port = use_signal(|| live_service_port(state.read().3.clone()));
    let mut apps_port = use_signal(|| live_apps_port(state.read().3.clone()));
    let mut booking_port = use_signal(|| live_booking_port(state.read().3.clone()));
    let mut agent_port = use_signal(|| live_agent_port(state.read().3.clone()));
    let mut ports_bound = use_signal(|| None::<String>);
    use_effect(move || {
        let current_filter = *filter.read();
        let current_query = query.read().clone();
        let current_selected = *selected.read();
        let current_want = want.read().clone();
        let raw_area = area.read().clone();
        let (task, land_now) = {
            let guard = state.read();
            let pending_now = guard.0.pending_completions();
            let rows_now = wire_rows(&guard.0, &pending_now);
            (
                task_param(&rows_now, current_selected, current_want.as_deref()),
                landing(guard.0.work_context(), guard.0.preference()),
            )
        };
        reflect_url(
            current_filter,
            &current_query,
            task.as_deref(),
            url_area(raw_area.as_deref(), land_now.as_deref()).as_deref(),
            tiles_on,
        );
    });
    use_effect(move || {
        let wanted = want.read().clone();
        let Some(wanted) = wanted else {
            return;
        };
        let (verdict, stamp_now) = {
            let guard = state.read();
            let load_failed = guard.1.is_some();
            let expired_now = guard.0.session_expired()
                || guard.1.as_deref().is_some_and(is_expiry_message)
                || guard.0.work_error().is_some_and(is_expiry_message)
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(is_expiry_message);
            let failed_now = load_failed
                || error
                    .read()
                    .clone()
                    .as_deref()
                    .is_some_and(|message| !is_expiry_message(message));
            let more_now = guard.0.has_more();
            let pending_now = guard.0.pending_completions();
            let rows_now = wire_rows(&guard.0, &pending_now);
            (
                link(&rows_now, Some(&wanted), expired_now, failed_now, more_now),
                stamp_of(guard.0.work_context()),
            )
        };
        let bound = link_stamp.read().clone();
        if link_stale(bound.as_ref(), stamp_now.as_ref()) {
            cancel_link(want, link_pages, link_stamp);
            return;
        }
        if bound.is_none() {
            if let Some(stamp) = stamp_now.clone() {
                link_stamp.set(Some(stamp));
            }
        }
        if bound.is_some() && stamp_now.is_none() {
            return;
        }
        match verdict {
            Link::Pick(id) => {
                selected.set(Some(id));
                filter.set(Filter::All);
                query.set(String::new());
                pending.set(None);
                area.set(None);
                gone.set(None);
                cancel_link(want, link_pages, link_stamp);
            }
            Link::Gone(task) => {
                filter.set(Filter::All);
                query.set(String::new());
                pending.set(None);
                area.set(None);
                gone.set(Some(task));
                cancel_link(want, link_pages, link_stamp);
            }
            Link::Continue => {
                let mut state = state;
                let mut pages = *link_pages.read();
                loop {
                    if link_exhausted(pages) {
                        notice.set(Some(LINK_DEEP_TEXT.to_owned()));
                        cancel_link(want, link_pages, link_stamp);
                        break;
                    }
                    if let Err(message) = state.write().0.load_more() {
                        error.set(Some(message));
                        break;
                    }
                    pages += 1;
                    link_pages.set(pages);
                    let (next, stamp_next) = {
                        let guard = state.read();
                        let load_failed = guard.1.is_some();
                        let expired_now = guard.0.session_expired()
                            || guard.1.as_deref().is_some_and(is_expiry_message)
                            || guard.0.work_error().is_some_and(is_expiry_message)
                            || error
                                .read()
                                .clone()
                                .as_deref()
                                .is_some_and(is_expiry_message);
                        let failed_now = load_failed
                            || error
                                .read()
                                .clone()
                                .as_deref()
                                .is_some_and(|message| !is_expiry_message(message));
                        let more_now = guard.0.has_more();
                        let pending_now = guard.0.pending_completions();
                        let rows_now = wire_rows(&guard.0, &pending_now);
                        (
                            link(&rows_now, Some(&wanted), expired_now, failed_now, more_now),
                            stamp_of(guard.0.work_context()),
                        )
                    };
                    let effective = bound.as_ref().or(stamp_now.as_ref());
                    if link_stale(effective, stamp_next.as_ref()) {
                        cancel_link(want, link_pages, link_stamp);
                        break;
                    }
                    if effective.is_some() && stamp_next.is_none() {
                        break;
                    }
                    match next {
                        Link::Pick(id) => {
                            selected.set(Some(id));
                            filter.set(Filter::All);
                            query.set(String::new());
                            pending.set(None);
                            area.set(None);
                            gone.set(None);
                            cancel_link(want, link_pages, link_stamp);
                            break;
                        }
                        Link::Gone(task) => {
                            filter.set(Filter::All);
                            query.set(String::new());
                            pending.set(None);
                            area.set(None);
                            gone.set(Some(task));
                            cancel_link(want, link_pages, link_stamp);
                            break;
                        }
                        Link::Continue => {}
                        Link::Wait => break,
                    }
                }
            }
            Link::Wait => {}
        }
    });

    let pending_ids = state.read().0.pending_completions();
    let rows = wire_rows(&state.read().0, &pending_ids);
    let load_error = state.read().1.clone();
    let checked_line = last_checked_line(state.read().0.last_checked());
    let probe_text = probe_line(state.read().0.probe());
    let expired = state.read().0.session_expired()
        || load_error.as_deref().is_some_and(is_expiry_message)
        || state.read().0.work_error().is_some_and(is_expiry_message)
        || error
            .read()
            .clone()
            .as_deref()
            .is_some_and(is_expiry_message);
    let conflict_message = error
        .read()
        .clone()
        .filter(|message| is_context_conflict_message(message))
        .or_else(|| {
            load_error
                .clone()
                .filter(|message| is_context_conflict_message(message))
        })
        .or_else(|| {
            state
                .read()
                .0
                .work_error()
                .filter(|message| is_context_conflict_message(message))
                .map(str::to_owned)
        });
    let conflict = conflict_message.is_some();
    use_effect(move || {
        let (work_now, expired_now, denied_now, held_now) = {
            let guard = state.read();
            (
                guard.0.work_context().cloned(),
                guard.0.session_expired()
                    || guard.1.as_deref().is_some_and(is_expiry_message)
                    || guard.0.work_error().is_some_and(is_expiry_message)
                    || error
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_expiry_message)
                    || choice_message
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_expiry_message),
                guard.1.as_deref().is_some_and(is_denial_message)
                    || guard.0.work_error().is_some_and(is_denial_message)
                    || error
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_denial_message)
                    || choice_message
                        .read()
                        .clone()
                        .as_deref()
                        .is_some_and(is_denial_message),
                guard.3.clone(),
            )
        };
        apply_company_selector(work_now.as_ref(), expired_now, denied_now);
        let confirmed_now = company_selector();
        let held_now = held_for_selector(held_now, confirmed_now.as_deref());
        let bound_now = ports_bound.read().clone();
        if ports_stale(bound_now.as_deref(), confirmed_now.as_deref()) {
            ports_bound.set(confirmed_now);
            finance_port.set(live_finance_port(held_now.clone()));
            sales_port.set(live_sales_port(held_now.clone()));
            assets_port.set(live_assets_port(held_now.clone()));
            pos_port.set(live_pos_port(held_now.clone()));
            projects_port.set(live_projects_port(held_now.clone()));
            support_port.set(live_support_port(held_now.clone()));
            manufacturing_port.set(live_manufacturing_port(held_now.clone()));
            pms_port.set(live_pms_port(held_now.clone()));
            crm_port.set(live_crm_port(held_now.clone()));
            customer_port.set(live_customer_port(held_now.clone()));
            legal_port.set(live_legal_port(held_now.clone()));
            portal_port.set(live_portal_port(held_now.clone()));
            it_port.set(live_it_port(held_now.clone()));
            people_port.set(live_people_port(held_now.clone()));
            supply_port.set(live_supply_port(held_now.clone()));
            learn_port.set(live_learn_port(held_now.clone()));
            recruit_port.set(live_recruit_port(held_now.clone()));
            service_port.set(live_service_port(held_now.clone()));
            apps_port.set(live_apps_port(held_now.clone()));
            booking_port.set(live_booking_port(held_now.clone()));
            agent_port.set(live_agent_port(held_now));
        }
    });
    let work = state.read().0.work_context().cloned();
    let tiles = area_tiles(work.as_ref());
    let held_preference = state.read().0.preference().cloned();
    let sections = ordered_sections(work.as_ref(), held_preference.as_ref());
    let area_now = visible_area(
        area.read().as_deref(),
        work.as_ref(),
        held_preference.as_ref(),
    );
    let secs: Vec<(String, String, String)> = sections
        .iter()
        .map(|section| {
            (
                section.id().to_owned(),
                section.label().to_owned(),
                section.permission().unwrap_or("Start page").to_owned(),
            )
        })
        .collect();
    let areas: Vec<(String, String, String, String)> = tiles
        .iter()
        .map(|tile| {
            (
                area_term(tile),
                tile.label.clone(),
                tile.permissions.len().to_string(),
                tile.caption(),
            )
        })
        .collect();
    let fin_on = finance_active(area_now.as_deref(), &sections, &tiles);
    let finance = finance_port.read().clone();
    let sales_on = sales_active(area_now.as_deref(), &sections, &tiles);
    let sales = sales_port.read().clone();
    let assets_on = assets_active(area_now.as_deref(), &sections, &tiles);
    let assets = assets_port.read().clone();
    let pos_on = pos_active(area_now.as_deref(), &sections, &tiles);
    let pos = pos_port.read().clone();
    let projects_on = projects_active(area_now.as_deref(), &sections, &tiles);
    let projects = projects_port.read().clone();
    let support_on = support_active(area_now.as_deref(), &sections, &tiles);
    let support = support_port.read().clone();
    let mfg_on = manufacturing_active(area_now.as_deref(), &sections, &tiles);
    let manufacturing = manufacturing_port.read().clone();
    let pms_on = pms_active(area_now.as_deref(), &sections, &tiles);
    let pms = pms_port.read().clone();
    let crm_on = crm_active(area_now.as_deref(), &sections, &tiles);
    let crm = crm_port.read().clone();
    let customer_on = customer_active(area_now.as_deref(), &sections, &tiles);
    let customer = customer_port.read().clone();
    let legal_on = legal_active(area_now.as_deref(), &sections, &tiles);
    let legal = legal_port.read().clone();
    let portal_on = portal_active(area_now.as_deref(), &sections, &tiles);
    let portal = portal_port.read().clone();
    let it_on = it_active(area_now.as_deref(), &sections, &tiles);
    let it = it_port.read().clone();
    let people_on = people_active(area_now.as_deref(), &sections, &tiles);
    let people = people_port.read().clone();
    let supply_on = supply_active(area_now.as_deref(), &sections, &tiles);
    let supply = supply_port.read().clone();
    let learn_on = learn_active(area_now.as_deref(), &sections, &tiles);
    let learn = learn_port.read().clone();
    let recruit_on = recruit_active(area_now.as_deref(), &sections, &tiles);
    let recruit = recruit_port.read().clone();
    let service_on = service_active(area_now.as_deref(), &sections, &tiles);
    let service = service_port.read().clone();
    let apps_on = apps_active(area_now.as_deref(), &sections, &tiles);
    let apps = apps_port.read().clone();
    let booking_on = booking_active(area_now.as_deref(), &sections, &tiles);
    let booking = booking_port.read().clone();
    let agent_on = agent_active(area_now.as_deref(), &sections, &tiles);
    let agent = agent_port.read().clone();
    let catalog_on = catalog_active(area_now.as_deref(), &sections, &tiles);
    let draft_choice = visible_draft(
        draft.read().as_deref(),
        work.as_ref(),
        held_preference.as_ref(),
    );
    let recovery = needs_recovery(work.as_ref());
    let ctx_nav = nav_items(work.as_ref(), held_preference.as_ref());
    let denied = denied_area(area.read().as_deref(), work.as_ref(), held_preference.as_ref());
    let denied_line = denied
        .as_ref()
        .map(|term| {
            format!(
                "Area {term} isn't available for your role in this workspace. Your permitted areas are offered above instead."
            )
        })
        .unwrap_or_default();
    let start_term = landing(work.as_ref(), held_preference.as_ref());
    let start_label = start_term
        .as_ref()
        .and_then(|term| ctx_nav.iter().find(|item| &item.term == term))
        .map(|item| item.label.clone());
    let origin_error = state
        .read()
        .0
        .work_error()
        .filter(|message| is_origin_error(message))
        .map(str::to_owned);
    let denied = if recovery || expired || conflict || origin_error.is_some() {
        None
    } else {
        denied
    };
    let slug = state.read().2.clone();
    let panel_slug = slug.clone();
    let user = if slug.is_empty() {
        "ERPX Shell".to_owned()
    } else {
        slug
    };
    let workspace = workspace_label(work.as_ref());
    let total = rows.len();
    let done_count = rows.iter().filter(|row| row.done).count();
    let open_count = total - done_count;
    let pct = (done_count * 100).checked_div(total).unwrap_or_default();
    let loaded = state.read().0.counts().loaded;
    let partial = state.read().0.has_more();
    let meta = meta_line(open_count, done_count, loaded, partial);
    let all_caption = partial_caption(pct, partial);
    let progress = progress_line(done_count, total, pct, partial);
    let shown = area_rows(
        &visible(&rows, *filter.read(), &query.read()),
        area_now.as_deref(),
    );
    let current = *selected.read();
    let active = shown
        .iter()
        .find(|row| Some(row.id) == current)
        .or_else(|| shown.first());
    let active_id = active.map(|row| row.id);
    let active_title = active.map(|row| row.title.clone()).unwrap_or_default();
    let active_context = active.map(|row| row.context.clone()).unwrap_or_default();
    let active_href = active.and_then(|row| row.href.clone());
    let active_record = active.and_then(finance_record);
    let active_support_record = active.and_then(support_record);
    let active_done = active.is_none_or(|row| row.done);
    let active_pending = active.is_some_and(|row| row.pending);
    let retry_target = if active_pending && !active_done {
        active_id
    } else {
        None
    };
    let empty_title = if expired {
        "Sign-in required"
    } else if total == 0 {
        "Your inbox is clear"
    } else {
        "No tasks match this view"
    };
    let empty_text = if expired {
        SIGN_IN_TEXT
    } else if total == 0 {
        "New work will appear here as soon as it arrives."
    } else {
        "Try another filter or a different search."
    };
    let shown_ids: Vec<u64> = shown.iter().map(|row| row.id).collect();
    let ctx_ids: Vec<String> = (0..=ctx_nav.len())
        .map(|i| format!("fx-tile-ctx-{i}"))
        .collect();
    let sum_ids = ["fx-tile-sum-0", "fx-tile-sum-1", "fx-tile-sum-2"];
    let area_ids: Vec<String> = (0..areas.len())
        .map(|i| format!("fx-tile-area-{i}"))
        .collect();
    let sec_ids: Vec<String> = (0..secs.len()).map(|i| format!("fx-tile-sec-{i}")).collect();
    let query_text = query.read().clone();
    let detail_error = preserved_error(error.read().clone().as_deref());
    let load_retry = preserved_error(load_error.as_deref())
        .filter(|message| Some(message.as_str()) != conflict_message.as_deref());
    let retry: Option<EventHandler<MouseEvent>> = Some(EventHandler::new(move |_| {
        refresh_inbox_task(state, selected, error, notice)
    }));
    let context_retry: Option<EventHandler<MouseEvent>> = Some(EventHandler::new(move |_| {
        refresh_context_task(state, selected, error, notice, gone)
    }));
    let view_label: Option<String> = (total > 0).then(|| "View all tasks".to_owned());
    let view_all: Option<EventHandler<MouseEvent>> = (total > 0).then(move || {
        EventHandler::new(move |_| {
            cancel_link(want, link_pages, link_stamp);
            filter.set(Filter::All);
            query.set(String::new());
            pending.set(None);
            area.set(None);
            gone.set(None);
        })
    });

    rsx! {
        div {
            class: "fx-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    close_drawer(drawer_open);
                }
            },
            style { "{CSS}" }
            header { class: "fx-hero",
                Aurora {}
                div { class: "fx-hero-inner",
                    div { class: "fx-top",
                        strong { class: "fx-brand", i { aria_hidden: "true" } "ERPX" }
                        span { class: "fx-user", "{user}" }
                        if let Some(workspace) = &workspace {
                            span { class: "fx-user", "{workspace}" }
                        }
                    }
                    p { class: "fx-eyebrow", "Shell workspace" }
                    h1 { class: "fx-title", "My inbox" }
                }
            }
            if !ctx_nav.is_empty() {
                nav { class: "fx-tiles", aria_label: "Work context",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *ctx_focus.read();
                        if let Some(i) = rove(current, ctx_ids.len(), &key) {
                            evt.prevent_default();
                            ctx_focus.set(i);
                            focus_id(&ctx_ids[i]);
                        }
                    },
                    button {
                        id: "fx-tile-ctx-0",
                        class: if area_now.is_none() { "fx-tile fx-tile-active" } else { "fx-tile" },
                        aria_pressed: if area_now.is_none() { "true" } else { "false" },
                        aria_label: "Open area: All tasks",
                        onfocus: move |_| ctx_focus.set(0),
                        onclick: move |_| {
                            cancel_link(want, link_pages, link_stamp);
                            area.set(None);
                            focus_id(TASKS_ID);
                        },
                        span { class: "fx-tile-label", "All tasks" }
                        if let Some(label) = &workspace {
                            span { class: "fx-tile-caption", "{label}" }
                        }
                        span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                    }
                    for (i, item) in ctx_nav.clone().into_iter().enumerate() {
                        button {
                            key: "{item.term}",
                            id: format!("fx-tile-ctx-{}", i + 1),
                            class: if area_now.as_deref() == Some(item.term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(item.term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {item.label}",
                            onfocus: move |_| ctx_focus.set(i + 1),
                            onclick: move |_| {
                                cancel_link(want, link_pages, link_stamp);
                                area.set(Some(item.term.clone()));
                                focus_id(TASKS_ID);
                            },
                            span { class: "fx-tile-label", "{item.label}" }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                        }
                    }
                }
            }
            section { class: "fx-tiles", aria_label: "Task summary",
                onkeydown: move |evt| {
                    let key = evt.key();
                    let current = *sum_focus.read();
                    if let Some(i) = rove(current, sum_ids.len(), &key) {
                        evt.prevent_default();
                        sum_focus.set(i);
                        focus_id(sum_ids[i]);
                    }
                },
                button {
                    id: sum_ids[0],
                    class: if *filter.read() == Filter::Open { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Open { "true" } else { "false" },
                    onfocus: move |_| sum_focus.set(0),
                    onclick: move |_| {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::Open);
                    },
                    span { class: "fx-tile-label", "Open tasks" }
                    span { class: "fx-tile-value", "{open_count}" }
                    span { class: "fx-tile-caption", "Waiting for you" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: format!("width: {}%;", 100 - pct) } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    id: sum_ids[1],
                    class: if *filter.read() == Filter::Done { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::Done { "true" } else { "false" },
                    onfocus: move |_| sum_focus.set(1),
                    onclick: move |_| {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::Done);
                    },
                    span { class: "fx-tile-label", "Read" }
                    span { class: "fx-tile-value", "{done_count}" }
                    span { class: "fx-tile-caption", "Read so far" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-done", style: format!("width: {}%;", pct) } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
                button {
                    id: sum_ids[2],
                    class: if *filter.read() == Filter::All { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if *filter.read() == Filter::All { "true" } else { "false" },
                    onfocus: move |_| sum_focus.set(2),
                    onclick: move |_| {
                        cancel_link(want, link_pages, link_stamp);
                        filter.set(Filter::All);
                        area.set(None);
                    },
                    span { class: "fx-tile-label", "All tasks" }
                    span { class: "fx-tile-value", "{total}" }
                    span { class: "fx-tile-caption", "{all_caption}" }
                    span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-all", style: "width: 100%;" } }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                }
            }
            if recovery {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Choose a workspace" }
                    p { class: "fx-muted", "Your saved workspace is no longer valid. Choose a workspace to continue." }
                    button {
                        class: "fx-btn fx-btn-ghost",
                        onclick: move |_| refresh_task(state, selected, error, notice, gone),
                        "Try again"
                    }
                }
            }
            if denied.is_some() {
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Area not available" }
                    p { class: "fx-muted", "{denied_line}" }
                    div { class: "fx-actions",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            onclick: move |_| {
                                area.set(None);
                                gone.set(None);
                                focus_id(TASKS_ID);
                            },
                            "View all tasks"
                        }
                        if let Some(start) = start_term.clone() {
                            if let Some(label) = start_label.clone() {
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    aria_label: "Open start page: {label}",
                                    onclick: move |_| {
                                        area.set(Some(start.clone()));
                                        gone.set(None);
                                        focus_id(TASKS_ID);
                                    },
                                    "Go to {label}"
                                }
                            }
                        }
                    }
                }
            }
            if !areas.is_empty() {
                section { class: "fx-tiles", aria_label: "Work areas",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *area_focus.read();
                        if let Some(i) = rove(current, area_ids.len(), &key) {
                            evt.prevent_default();
                            area_focus.set(i);
                            focus_id(&area_ids[i]);
                        }
                    },
                    for (i, (term, label, count, caption)) in areas.clone().into_iter().enumerate() {
                        button {
                            key: "{label}",
                            id: format!("fx-tile-area-{i}"),
                            class: if area_now.as_deref() == Some(term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {label}",
                            onfocus: move |_| area_focus.set(i),
                            onclick: move |_| {
                                cancel_link(want, link_pages, link_stamp);
                                area.set(Some(term.clone()));
                                focus_id(TASKS_ID);
                            },
                            span { class: "fx-tile-label", "{label}" }
                            span { class: "fx-tile-value", "{count}" }
                            span { class: "fx-tile-caption", "{caption}" }
                            span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: "width: 100%;" } }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                        }
                    }
                }
            }
            if !secs.is_empty() {
                section { class: "fx-tiles", aria_label: "Start page sections",
                    onkeydown: move |evt| {
                        let key = evt.key();
                        let current = *sec_focus.read();
                        if let Some(i) = rove(current, sec_ids.len(), &key) {
                            evt.prevent_default();
                            sec_focus.set(i);
                            focus_id(&sec_ids[i]);
                        }
                    },
                    for (i, (term, label, caption)) in secs.clone().into_iter().enumerate() {
                        button {
                            key: "{term}",
                            id: format!("fx-tile-sec-{i}"),
                            class: if area_now.as_deref() == Some(term.as_str()) { "fx-tile fx-tile-active" } else { "fx-tile" },
                            aria_pressed: if area_now.as_deref() == Some(term.as_str()) { "true" } else { "false" },
                            aria_label: "Open area: {label}",
                            onfocus: move |_| sec_focus.set(i),
                            onclick: move |_| {
                                cancel_link(want, link_pages, link_stamp);
                                area.set(Some(term.clone()));
                                focus_id(TASKS_ID);
                            },
                            span { class: "fx-tile-label", "{label}" }
                            span { class: "fx-tile-caption", "{caption}" }
                            span { class: "fx-tile-bar", span { class: "fx-tile-fill fx-fill-open", style: "width: 100%;" } }
                            span { class: "fx-tile-arrow", aria_hidden: "true", "→" }
                        }
                    }
                }
                fieldset { class: "fx-choice",
                    legend { "Start page" }
                    label {
                        input {
                            r#type: "radio",
                            name: "fx-start-section",
                            value: "",
                            checked: draft_choice.is_none(),
                            onchange: move |evt| {
                                let value = evt.value();
                                draft.set(if value.is_empty() { None } else { Some(value) });
                            },
                        }
                        " None"
                    }
                    for section in sections.clone() {
                        label { key: "{section.id()}",
                            input {
                                r#type: "radio",
                                name: "fx-start-section",
                                value: "{section.id()}",
                                checked: draft_choice.as_deref() == Some(section.id()),
                                onchange: move |evt| {
                                    let value = evt.value();
                                    draft.set(if value.is_empty() { None } else { Some(value) });
                                },
                            }
                            " {section.label()}"
                        }
                    }
                    button {
                        class: "fx-btn",
                        onclick: move |_| save_choice(state, draft, draft_origin, draft_base, choice_message),
                        "Save start page"
                    }
                    if let Some(text) = choice_message.read().clone() {
                        p { class: "fx-notice", role: "status", aria_live: "polite", "{text}" }
                    }
                }
            }
            if let Some(message) = origin_error.clone() {
                RetryState {
                    title: "Couldn't load tasks".to_owned(),
                    message: message,
                    retry_label: "Try again".to_owned(),
                    on_retry: context_retry.clone(),
                    busy: false,
                }
            }
            if let Some(message) = notice.read().clone() {
                p { class: "fx-notice", role: "status", aria_live: "polite", "{message}" }
            }
            main { class: "fx-main",
                if fin_on {
                    FinancePanel { port: finance.clone(), slug: panel_slug.clone(), record: active_record.clone() }
                }
                if sales_on {
                    SalesPanel { port: sales.clone(), slug: panel_slug.clone() }
                }
                if assets_on {
                    AssetsPanel { port: assets.clone(), slug: panel_slug.clone() }
                }
                if pos_on {
                    PosPanel { port: pos.clone(), slug: panel_slug.clone() }
                }
                if projects_on {
                    ProjectsPanel { port: projects.clone(), slug: panel_slug.clone() }
                }
                if support_on {
                    SupportPanel { port: support.clone(), slug: panel_slug.clone(), record: active_support_record.clone() }
                }
                if mfg_on {
                    ManufacturingPanel { port: manufacturing.clone(), slug: panel_slug.clone() }
                }
                if pms_on {
                    PmsPanel { port: pms.clone(), slug: panel_slug.clone() }
                }
                if crm_on {
                    CrmPanel { port: crm.clone(), slug: panel_slug.clone() }
                }
                if customer_on {
                    CustomerPanel { port: customer.clone(), slug: panel_slug.clone() }
                }
                if legal_on {
                    LegalPanel { port: legal.clone(), slug: panel_slug.clone() }
                }
                if portal_on {
                    PortalPanel { port: portal.clone(), slug: panel_slug.clone() }
                }
                if it_on {
                    ItPanel { port: it.clone(), slug: panel_slug.clone() }
                }
                if people_on {
                    PeoplePanel { port: people.clone(), slug: panel_slug.clone() }
                }
                if supply_on {
                    SupplyPanel { port: supply.clone(), slug: panel_slug.clone() }
                }
                if learn_on {
                    LearnPanel { port: learn.clone(), slug: panel_slug.clone() }
                }
                if recruit_on {
                    RecruitPanel { port: recruit.clone(), slug: panel_slug.clone() }
                }
                if service_on {
                    ServicePanel { port: service.clone(), slug: panel_slug.clone() }
                }
                if apps_on {
                    AppsPanel { port: apps.clone(), slug: panel_slug.clone() }
                }
                if booking_on {
                    BookingPanel { port: booking.clone(), slug: panel_slug.clone() }
                }
                if agent_on {
                    AgentPanel { port: agent.clone(), slug: panel_slug.clone() }
                }
                if catalog_on {
                    CataloguePanel { work: work.clone(), preference: held_preference.clone() }
                }
                if !fin_on && !sales_on && !assets_on && !pos_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on && !catalog_on {
                section { class: "fx-card fx-inbox", aria_label: "Inbox",
                    div { class: "fx-inbox-head",
                        h2 { id: TASKS_ID, tabindex: "-1", class: "fx-h2", "Tasks" }
                        p { class: "fx-muted fx-inbox-meta", "{meta}" }
                        if let Some(line) = checked_line.clone() {
                            p { class: "fx-muted fx-last-checked", "{line}" }
                        }
                        if let Some(line) = probe_text.clone() {
                            p { class: "fx-muted fx-last-checked", "{line}" }
                        }
                        if let Some(term) = area_now.clone() {
                            p { class: "fx-muted", "Area: {term}" }
                        }
                    }
                    if expired {
                        div { class: "fx-signin", role: "alert",
                            p { class: "fx-signin-title", "Sign-in required" }
                            p { class: "fx-muted", "{SIGN_IN_TEXT}" }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                onclick: move |_| refresh_task(state, selected, error, notice, gone),
                                "Try again"
                            }
                        }
                    }
                    if conflict {
                        if let Some(message) = conflict_message.clone() {
                            RetryState {
                                title: "Couldn't load tasks".to_owned(),
                                message: message,
                                retry_label: "Try again".to_owned(),
                                on_retry: context_retry.clone(),
                                busy: false,
                            }
                        }
                    }
                    if let Some(message) = load_retry.clone() {
                        RetryState {
                            title: "Couldn't load tasks".to_owned(),
                            message: message,
                            retry_label: "Try again".to_owned(),
                            on_retry: retry.clone(),
                            busy: false,
                        }
                    }
                    if gone.read().is_some() {
                        div { class: "fx-signin", role: "alert",
                            p { class: "fx-signin-title", "Task not found" }
                            p { class: "fx-muted", "{TASK_GONE_TEXT}" }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                onclick: move |_| {
                                    filter.set(Filter::All);
                                    query.set(String::new());
                                    pending.set(None);
                                    area.set(None);
                                    gone.set(None);
                                },
                                "View all tasks"
                            }
                        }
                    }
                    div { class: "fx-search",
                        label { r#for: "fx-query", "Search tasks" }
                        input {
                            id: "fx-query",
                            class: "fx-input",
                            r#type: "search",
                            placeholder: "Title, team or reference",
                            value: "{query_text}",
                            oninput: move |evt| {
                                cancel_link(want, link_pages, link_stamp);
                                let value = evt.value();
                                pending.set(Some(value.clone()));
                                let current = query.read().clone();
                                query.set(commit_input(&current, *composing.read(), &value));
                            },
                            oncompositionstart: move |_| composing.set(true),
                            oncompositionend: move |_| {
                                composing.set(false);
                                let current = query.read().clone();
                                let saved = pending.read().clone();
                                pending.set(None);
                                query.set(commit_composed(&current, saved.as_deref()));
                            },
                        }
                    }
                    if shown.is_empty() {
                        EmptyState {
                            title: empty_title.to_owned(),
                            detail: Some(empty_text.to_owned()),
                            action_label: view_label.clone(),
                            on_action: view_all.clone(),
                        }
                    }
                    ul {
                        class: "fx-list",
                        onkeydown: move |evt| {
                            match evt.key() {
                                Key::Named(NamedKey::ArrowDown) => {
                                    evt.prevent_default();
                                    let rows_now = snapshot(state.read().0.items());
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let next = step(&vis_now, active_id, true);
                                    selected.set(next);
                                    gone.set(None);
                                    cancel_link(want, link_pages, link_stamp);
                                    if let Some(id) = next {
                                        focus_id(&row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::ArrowUp) => {
                                    evt.prevent_default();
                                    let rows_now = snapshot(state.read().0.items());
                                    let vis_now = visible(&rows_now, *filter.read(), &query.read());
                                    let next = step(&vis_now, active_id, false);
                                    selected.set(next);
                                    gone.set(None);
                                    cancel_link(want, link_pages, link_stamp);
                                    if let Some(id) = next {
                                        focus_id(&row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::Home) => {
                                    evt.prevent_default();
                                    if let Some(row) = shown_ids.first() {
                                        let id = *row;
                                        selected.set(Some(id));
                                        gone.set(None);
                                        cancel_link(want, link_pages, link_stamp);
                                        focus_id(&row_id(id));
                                    }
                                }
                                Key::Named(NamedKey::End) => {
                                    evt.prevent_default();
                                    if let Some(row) = shown_ids.last() {
                                        let id = *row;
                                        selected.set(Some(id));
                                        gone.set(None);
                                        cancel_link(want, link_pages, link_stamp);
                                        focus_id(&row_id(id));
                                    }
                                }
                                _ => {}
                            }
                        },
                        for row in shown.clone() {
                            li { key: "{row.id}",
                                button {
                                    id: row_id(row.id),
                                    class: if Some(row.id) == active_id { "fx-row fx-row-selected" } else { "fx-row" },
                                    aria_current: if Some(row.id) == active_id { "true" } else { "false" },
                                    aria_label: "{row.title}",
                                    onclick: move |_| {
                                        cancel_link(want, link_pages, link_stamp);
                                        selected.set(Some(row.id));
                                        gone.set(None);
                                    },
                                    span {
                                        class: if row.done { "fx-check fx-check-done" } else { "fx-check" },
                                        aria_hidden: "true",
                                        if row.done { "✓" } else { "" }
                                    }
                                    span { class: "fx-row-text",
                                        span { class: if row.done { "fx-row-title fx-done-text" } else { "fx-row-title" }, "{row.title}" }
                                        span { class: "fx-row-context", "{row.context}" }
                                    }
                                    span {
                                        class: if row.done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                                        if row.done { "Read" } else if row.pending { "Pending" } else { "Open" }
                                    }
                                }
                                if let Some(url) = row.href.clone() {
                                    a {
                                        class: "fx-btn fx-btn-ghost",
                                        href: "{url}",
                                        aria_label: "Open task: {row.title}",
                                        "Open task"
                                    }
                                }
                            }
                        }
                    }
                    if partial {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            onclick: move |_| {
                                let mut state = state;
                                match state.write().0.load_more() {
                                    Ok(_) => error.set(None),
                                    Err(message) => error.set(Some(message)),
                                }
                            },
                            "Load more"
                        }
                    }
                }
                }
                if !fin_on && !sales_on && !assets_on && !pos_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on && !catalog_on {
                aside { class: "fx-card fx-detail", aria_label: "Selected task",
                    p { class: "fx-eyebrow fx-eyebrow-dark", "Selected task" }
                    if active.is_none() {
                        p { class: "fx-muted", "Select a task from the inbox to see its details here." }
                    }
                    if active.is_some() {
                        h3 { class: "fx-detail-title", "{active_title}" }
                        p { class: "fx-detail-context", "{active_context}" }
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Read" } else if active_pending { "Pending" } else { "Open" }
                        }
                        div { class: "fx-progress", aria_hidden: "true",
                            span { class: "fx-progress-fill", style: format!("width: {}%;", pct) }
                        }
                        p { class: "fx-muted", "{progress}" }
                        if expired {
                            p { class: "fx-signin-required", role: "alert", "{SIGN_IN_TEXT}" }
                        }
                        if let Some(message) = detail_error.clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                        div { class: "fx-actions",
                            if let Some(url) = active_href.clone() {
                                a {
                                    class: "fx-btn fx-btn-primary",
                                    href: "{url}",
                                    aria_label: "Open task: {active_title}",
                                    "Open task"
                                }
                            }
                            button {
                                class: "fx-btn fx-btn-primary",
                                disabled: active_done || active_pending,
                                onclick: move |_| {
                                    if let Some(id) = active_id {
                                        complete_task(state, id, false, selected, drawer_open, error, notice);
                                    }
                                },
                                if active_done { "Read" } else { "Mark read" }
                            }
                            if let Some(id) = retry_target {
                                button {
                                    id: retry_id(id),
                                    class: "fx-btn fx-btn-ghost",
                                    aria_label: "Retry mark read: {active_title}",
                                    onclick: move |_| {
                                        complete_task(state, id, true, selected, drawer_open, error, notice);
                                    },
                                    "Retry"
                                }
                            }
                            button {
                                id: REVIEW_ID,
                                class: "fx-btn fx-btn-ghost",
                                disabled: active_id.is_none(),
                                onclick: move |_| {
                                    error.set(None);
                                    drawer_open.set(true);
                                    drawer_focus.set(0);
                                },
                                "Review task"
                            }
                        }
                    }
                }
                }
            }
            if *drawer_open.read() && !fin_on && !sales_on && !assets_on && !pos_on && !projects_on && !support_on && !mfg_on && !pms_on && !crm_on && !customer_on && !legal_on && !portal_on && !it_on && !people_on && !supply_on && !learn_on && !recruit_on && !service_on && !apps_on && !booking_on && !agent_on {
                div {
                    class: "fx-backdrop",
                    aria_hidden: "true",
                    onclick: move |_| close_drawer(drawer_open),
                }
                aside {
                    class: "fx-drawer",
                    role: "dialog",
                    aria_modal: "true",
                    aria_label: "Review task",
                    onkeydown: move |evt| {
                        if evt.key() == Key::Named(NamedKey::Escape) {
                            close_drawer(drawer_open);
                        }
                        if evt.key() == Key::Named(NamedKey::Tab) {
                            evt.prevent_default();
                            let targets = if active_pending {
                                drawer_targets_for(active_done, active_pending)
                            } else {
                                drawer_targets(active_done)
                            };
                            let next = trap_next(
                                *drawer_focus.read(),
                                targets.len(),
                                evt.modifiers().contains(Modifiers::SHIFT),
                            );
                            drawer_focus.set(next);
                            if let Some(id) = targets.get(next) {
                                focus_id(id);
                            }
                        }
                    },
                    div { class: "fx-drawer-head",
                        div {
                            p { class: "fx-eyebrow fx-eyebrow-dark", "Review task" }
                            h2 { class: "fx-h2", "{active_title}" }
                        }
                        button {
                            class: "fx-close",
                            id: DRAWER_CLOSE_ID,
                            aria_label: "Close review",
                            autofocus: true,
                            onfocus: move |_| drawer_focus.set(0),
                            onclick: move |_| close_drawer(drawer_open),
                            "×"
                        }
                    }
                    div { class: "fx-drawer-body",
                        p {
                            class: if active_done { "fx-chip fx-chip-done" } else { "fx-chip fx-chip-open" },
                            if active_done { "Read" } else if active_pending { "Pending" } else { "Open" }
                        }
                        div { class: "fx-field",
                            span { class: "fx-label", "Context" }
                            p { class: "fx-detail-context", "{active_context}" }
                        }
                        if expired {
                            p { class: "fx-signin-required", role: "alert", "{SIGN_IN_TEXT}" }
                        }
                        if let Some(message) = detail_error.clone() {
                            p { class: "fx-error", role: "alert", "{message}" }
                        }
                    }
                    div { class: "fx-drawer-foot",
                        button {
                            class: "fx-btn fx-btn-ghost",
                            id: DRAWER_CANCEL_ID,
                            onfocus: move |_| drawer_focus.set(1),
                            onclick: move |_| close_drawer(drawer_open),
                            "Cancel"
                        }
                        if let Some(id) = retry_target {
                            button {
                                class: "fx-btn fx-btn-ghost",
                                id: DRAWER_RETRY_ID,
                                aria_label: "Retry mark read: {active_title}",
                                onfocus: move |_| drawer_focus.set(2),
                                onclick: move |_| {
                                    complete_task(state, id, true, selected, drawer_open, error, notice);
                                },
                                "Retry"
                            }
                        }
                        button {
                            class: "fx-btn fx-btn-primary",
                            id: DRAWER_DONE_ID,
                            disabled: active_done || active_pending,
                            onfocus: move |_| drawer_focus.set(if active_pending { 3 } else { 2 }),
                            onclick: move |_| {
                                if let Some(id) = active_id {
                                    complete_task(state, id, false, selected, drawer_open, error, notice);
                                }
                            },
                            if active_done { "Read" } else { "Mark read" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::slug_for_host;

    fn ids(rows: &[Row]) -> Vec<u64> {
        rows.iter().map(|row| row.id).collect()
    }

    fn counts(rows: &[Row]) -> (usize, usize, usize) {
        let total = rows.len();
        let done = rows.iter().filter(|row| row.done).count();
        (total, total - done, done)
    }

    fn sample_rows() -> Vec<Row> {
        snapshot(erpx_client::Inbox::sample().items())
    }

    fn work_context(valid: bool, permissions: &[&str]) -> erpx_client::WorkContext {
        erpx_client::WorkContext::new(
            valid,
            permissions
                .iter()
                .map(|permission| permission.to_string())
                .collect(),
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("payroll".to_owned()),
            Some(1893456000000),
        )
    }

    fn sections_work() -> erpx_client::WorkContext {
        erpx_client::WorkContext::new(
            true,
            vec![
                "payroll.read".to_owned(),
                "records.read".to_owned(),
                "finance.read".to_owned(),
            ],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(1893456000000),
        )
        .with_sections(vec![
            erpx_client::Section::new("payroll", "Payroll", Some("payroll.read".to_owned())),
            erpx_client::Section::new("records", "Records", Some("records.read".to_owned())),
            erpx_client::Section::new("finance", "Finance", Some("finance.read".to_owned())),
            erpx_client::Section::new("admin", "Admin", Some("admin.read".to_owned())),
            erpx_client::Section::new("home", "Home", None),
        ])
    }

    fn section_ids(sections: &[erpx_client::Section]) -> Vec<String> {
        sections
            .iter()
            .map(|section| section.id().to_owned())
            .collect()
    }

    #[test]
    fn area_tiles_group_effective_permissions_and_hide_denied_areas() {
        let work = work_context(true, &["finance.read", "finance.write", "inventory.read"]);

        let tiles = area_tiles(Some(&work));

        assert_eq!(
            tiles
                .iter()
                .map(|tile| tile.label.clone())
                .collect::<Vec<_>>(),
            vec!["Finance".to_owned(), "Inventory".to_owned()]
        );
        assert_eq!(
            tiles[0].permissions,
            vec!["finance.read".to_owned(), "finance.write".to_owned()]
        );
        assert_eq!(tiles[0].caption(), "finance.read · finance.write");
        assert_eq!(tiles[1].permissions, vec!["inventory.read".to_owned()]);
        assert!(tiles.iter().all(|tile| tile.label != "Payroll"));
    }

    #[test]
    fn area_tiles_are_empty_for_a_valid_actor_with_zero_permitted_areas() {
        let work = work_context(true, &[]);

        assert!(area_tiles(Some(&work)).is_empty());
        assert!(!needs_recovery(Some(&work)));
    }

    #[test]
    fn invalid_selection_needs_recovery_and_never_shows_cached_tiles() {
        let work = work_context(false, &["finance.read"]);

        assert!(needs_recovery(Some(&work)));
        assert!(area_tiles(Some(&work)).is_empty());
    }

    #[test]
    fn workspace_label_joins_the_held_company_role_and_branch() {
        let work = work_context(true, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Corporation".to_owned()),
        );

        assert_eq!(
            workspace_label(Some(&work)).as_deref(),
            Some("Acme Corporation · payroll_approver · bangkok")
        );

        let by_slug = work_context(true, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            None,
        );

        assert_eq!(
            workspace_label(Some(&by_slug)).as_deref(),
            Some("acme · payroll_approver · bangkok")
        );

        let by_id = work_context(true, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            None,
            None,
        );

        assert_eq!(
            workspace_label(Some(&by_id)).as_deref(),
            Some("co-acme · payroll_approver · bangkok")
        );

        let only =
            erpx_client::WorkContext::new(
                true,
                Vec::new(),
                Vec::new(),
                None,
                None,
                None,
                Some(1893456000000),
            )
            .with_company(None, None, Some("Acme Corporation".to_owned()));

        assert_eq!(
            workspace_label(Some(&only)).as_deref(),
            Some("Acme Corporation")
        );
    }

    #[test]
    fn workspace_label_is_absent_without_a_valid_held_context() {
        let invalid = work_context(false, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        let bare =
            erpx_client::WorkContext::new(true, Vec::new(), Vec::new(), None, None, None, None);

        assert_eq!(workspace_label(None), None);
        assert_eq!(workspace_label(Some(&invalid)), None);
        assert_eq!(workspace_label(Some(&bare)), None);
    }

    #[test]
    fn absent_or_valid_work_context_needs_no_recovery() {
        let work = work_context(true, &["finance.read"]);

        assert!(!needs_recovery(None));
        assert!(!needs_recovery(Some(&work)));
        assert!(area_tiles(None).is_empty());
    }

    #[test]
    fn work_context_401_message_is_the_sign_in_state() {
        assert!(is_expiry_message(
            "http 401 UNAUTHENTICATED: Sign in to continue."
        ));
        assert!(!is_origin_error(
            "http 401 UNAUTHENTICATED: Sign in to continue."
        ));
    }

    #[test]
    fn work_context_403_message_is_the_origin_surface() {
        assert!(is_origin_error(
            "http 403 ORIGIN_FORBIDDEN: Use the application origin."
        ));
        assert!(!is_expiry_message(
            "http 403 ORIGIN_FORBIDDEN: Use the application origin."
        ));
        assert!(!is_origin_error("transport: connection refused"));
    }

    #[test]
    fn ordered_sections_put_the_saved_choice_first_and_hide_denied_sections() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);

        let ordered = ordered_sections(Some(&work), Some(&saved));

        assert_eq!(
            section_ids(&ordered),
            vec!["finance", "payroll", "records", "home"]
        );
    }

    #[test]
    fn ordered_sections_keep_context_order_without_a_permitted_choice() {
        let work = sections_work();
        let context_order = vec!["payroll", "records", "finance", "home"];

        assert_eq!(
            section_ids(&ordered_sections(Some(&work), None)),
            context_order
        );
        let absent = erpx_client::Preference::new(None, 2);
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), Some(&absent))),
            context_order
        );
        let denied = erpx_client::Preference::new(Some("admin".to_owned()), 2);
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), Some(&denied))),
            context_order
        );
        let unknown = erpx_client::Preference::new(Some("gone".to_owned()), 2);
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), Some(&unknown))),
            context_order
        );
    }

    #[test]
    fn ordered_sections_are_empty_without_a_valid_work_context() {
        let invalid = work_context(false, &["finance.read"]);
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 1);

        assert!(ordered_sections(None, Some(&saved)).is_empty());
        assert!(ordered_sections(Some(&invalid), Some(&saved)).is_empty());
        assert!(is_conflict_message(
            "http 409 WORKSPACE_PREFERENCE_CHANGED: Review your current workspace preference."
        ));
        assert!(!is_conflict_message(
            "http 401 UNAUTHENTICATED: Sign in to continue."
        ));
        assert!(!is_conflict_message("http 409 WORK_CONTEXT_CHANGED: changed"));
        assert!(!is_conflict_message("http 409 REVISION_CONFLICT: stale"));
        assert!(!is_conflict_message("http 409: generic conflict"));
    }

    #[test]
    fn draft_sync_follows_a_newer_saved_choice_only_when_untouched() {
        let saved = erpx_client::Preference::new(Some("payroll".to_owned()), 4);

        assert_eq!(
            draft_sync(Some("finance"), Some("finance"), 3, Some(&saved)),
            Some((Some("payroll".to_owned()), 4))
        );
        assert_eq!(draft_sync(Some("records"), Some("finance"), 3, Some(&saved)), None);
        assert_eq!(draft_sync(Some("finance"), Some("finance"), 4, Some(&saved)), None);
        assert_eq!(draft_sync(None, None, 3, None), None);
        assert!(draft_is_stale(3, Some(&saved)));
        assert!(!draft_is_stale(4, Some(&saved)));
        assert!(!draft_is_stale(3, None));
    }

    #[test]
    fn landing_honours_only_a_permitted_saved_choice() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let denied = erpx_client::Preference::new(Some("admin".to_owned()), 3);
        let absent = erpx_client::Preference::new(None, 3);

        assert_eq!(
            landing(Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(landing(Some(&work), Some(&denied)), None);
        assert_eq!(landing(Some(&work), Some(&absent)), None);
        assert_eq!(landing(Some(&work), None), None);
        assert_eq!(landing(None, Some(&saved)), None);
    }

    #[test]
    fn nav_items_offer_permitted_sections_first_then_new_tiles() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let tile_work = work_context(true, &["finance.read", "inventory.read"]);

        let items = nav_items(Some(&work), Some(&saved));
        let tile_items = nav_items(Some(&tile_work), None);

        assert_eq!(
            items.iter().map(|item| item.term.clone()).collect::<Vec<_>>(),
            vec![
                "finance".to_owned(),
                "payroll".to_owned(),
                "records".to_owned(),
                "home".to_owned()
            ]
        );
        assert_eq!(items[0].label, "Finance");
        assert_eq!(
            tile_items
                .iter()
                .map(|item| item.term.clone())
                .collect::<Vec<_>>(),
            vec!["finance".to_owned(), "inventory".to_owned()]
        );
        assert_eq!(tile_items[1].label, "Inventory");
    }

    #[test]
    fn nav_items_are_empty_without_a_valid_work_context() {
        let invalid = work_context(false, &["finance.read"]);

        assert!(nav_items(Some(&invalid), None).is_empty());
        assert!(nav_items(None, None).is_empty());
    }

    #[test]
    fn denied_area_flags_only_areas_the_role_cannot_open() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let tile_work = work_context(true, &["finance.read"]);

        assert_eq!(denied_area(Some("payroll"), Some(&work), Some(&saved)), None);
        assert_eq!(
            denied_area(Some("finance"), Some(&tile_work), None),
            None
        );
        assert_eq!(
            denied_area(Some("admin"), Some(&work), Some(&saved)),
            Some("admin".to_owned())
        );
        assert_eq!(
            denied_area(Some("gone"), Some(&work), Some(&saved)),
            Some("gone".to_owned())
        );
        assert_eq!(denied_area(None, Some(&work), Some(&saved)), None);
        assert_eq!(denied_area(Some("finance"), None, None), None);
        let invalid = work_context(false, &["finance.read"]);
        assert_eq!(denied_area(Some("finance"), Some(&invalid), None), None);
    }

    #[test]
    fn catalog_state_opens_for_a_role_with_the_catalogue_stamp() {
        let work = erpx_client::WorkContext::new(
            true,
            vec![
                "catalogue.read".to_owned(),
                "finance.read".to_owned(),
            ],
            vec!["catalogue".to_owned(), "finance".to_owned()],
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(1893456000000),
        )
        .with_sections(vec![
            erpx_client::Section::new(
                "catalogue",
                "Catalogue",
                Some("catalogue.read".to_owned()),
            ),
            erpx_client::Section::new(
                "finance",
                "Finance",
                Some("finance.read".to_owned()),
            ),
        ]);

        assert_eq!(
            visible_area(Some("catalogue"), Some(&work), None),
            Some("catalogue".to_owned())
        );
        assert!(catalog_active(
            visible_area(Some("catalogue"), Some(&work), None).as_deref(),
            &ordered_sections(Some(&work), None),
            &area_tiles(Some(&work))
        ));
        let CatalogState::Ready(view) = catalog_state(Some(&work), None) else {
            panic!("catalogue stamp must open the catalogue panel");
        };
        assert!(view.apps.iter().any(|app| {
            app == &(
                "catalogue".to_owned(),
                "Catalogue".to_owned(),
                "catalogue.read".to_owned(),
            )
        }));
        assert_eq!(
            view.modules,
            vec!["catalogue".to_owned(), "finance".to_owned()]
        );
        assert!(view
            .fields
            .iter()
            .any(|field| field == &("Catalogue".to_owned(), "catalogue.read".to_owned())));
        assert!(view
            .fields
            .iter()
            .any(|field| field == &("Finance".to_owned(), "finance.read".to_owned())));
    }

    #[test]
    fn catalog_state_mounts_denied_for_a_role_without_the_catalogue_stamp() {
        let work = sections_work();

        assert_eq!(
            catalog_state(Some(&work), None),
            CatalogState::Denied("catalogue".to_owned())
        );
        assert_eq!(
            denied_area(Some("catalogue"), Some(&work), None),
            Some("catalogue".to_owned())
        );
        assert!(!catalog_active(
            visible_area(Some("catalogue"), Some(&work), None).as_deref(),
            &ordered_sections(Some(&work), None),
            &area_tiles(Some(&work))
        ));
    }

    #[test]
    fn catalog_state_is_unavailable_without_a_live_context() {
        assert_eq!(catalog_state(None, None), CatalogState::Unavailable);
        let invalid = work_context(false, &["catalogue.read"]);
        assert_eq!(
            catalog_state(Some(&invalid), None),
            CatalogState::Unavailable
        );
        let expired = erpx_client::WorkContext::new(
            true,
            vec!["catalogue.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(1),
        );
        assert_eq!(
            catalog_state(Some(&expired), None),
            CatalogState::Unavailable
        );
    }

    #[test]
    fn visible_area_keeps_a_permitted_choice_and_falls_back_when_denied() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let denied = erpx_client::Preference::new(Some("admin".to_owned()), 3);
        let tile_work = work_context(true, &["finance.read"]);
        let invalid = work_context(false, &["finance.read"]);

        assert_eq!(
            visible_area(Some("payroll"), Some(&work), Some(&saved)),
            Some("payroll".to_owned())
        );
        assert_eq!(
            visible_area(Some("finance"), Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_area(Some("finance"), Some(&tile_work), None),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_area(Some("admin"), Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_area(Some("gone"), Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_area(Some("admin"), Some(&work), Some(&denied)),
            None
        );
        assert_eq!(visible_area(None, Some(&work), Some(&saved)), None);
        assert_eq!(visible_area(Some("finance"), None, Some(&saved)), None);
        assert_eq!(
            visible_area(Some("finance"), Some(&invalid), Some(&saved)),
            None
        );
    }

    #[test]
    fn visible_draft_keeps_a_permitted_choice_and_falls_back_when_denied() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let denied = erpx_client::Preference::new(Some("admin".to_owned()), 3);

        assert_eq!(
            visible_draft(Some("payroll"), Some(&work), Some(&saved)),
            Some("payroll".to_owned())
        );
        assert_eq!(
            visible_draft(Some("admin"), Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_draft(Some("gone"), Some(&work), Some(&saved)),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_draft(Some("admin"), Some(&work), Some(&denied)),
            None
        );
        assert_eq!(visible_draft(None, Some(&work), Some(&saved)), None);
        assert_eq!(visible_draft(Some("finance"), None, Some(&saved)), None);
    }

    #[test]
    fn finance_active_requires_the_finance_area_and_an_entitlement() {
        let work = sections_work();
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(finance_active(Some("finance"), &sections, &tiles));
        assert!(!finance_active(Some("payroll"), &sections, &tiles));
        assert!(!finance_active(None, &sections, &tiles));
    }

    #[test]
    fn finance_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["finance.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(finance_active(Some("finance"), &[], &tiles));
        assert!(!finance_active(Some("finance"), &[], &[]));
    }

    #[test]
    fn sales_active_requires_the_sales_area_and_an_entitlement() {
        let work =
            work_context(true, &["sales.orders"]).with_sections(vec![erpx_client::Section::new(
                "sales",
                "Sales",
                Some("sales.orders".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(sales_active(Some("sales"), &sections, &tiles));
        assert!(!sales_active(Some("finance"), &sections, &tiles));
        assert!(!sales_active(None, &sections, &tiles));
    }

    #[test]
    fn sales_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["sales.quotes"]);
        let tiles = area_tiles(Some(&work));

        assert!(sales_active(Some("sales"), &[], &tiles));
        assert!(!sales_active(Some("sales"), &[], &[]));
    }

    #[test]
    fn assets_active_requires_the_assets_area_and_an_entitlement() {
        let work = work_context(true, &["assets.register"]).with_sections(vec![
            erpx_client::Section::new("assets", "Assets", Some("assets.register".to_owned())),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(assets_active(Some("assets"), &sections, &tiles));
        assert!(!assets_active(Some("finance"), &sections, &tiles));
        assert!(!assets_active(None, &sections, &tiles));
    }

    #[test]
    fn assets_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["assets.maintenance"]);
        let tiles = area_tiles(Some(&work));

        assert!(assets_active(Some("assets"), &[], &tiles));
        assert!(!assets_active(Some("assets"), &[], &[]));
    }

    #[test]
    fn pos_active_requires_the_pos_area_and_an_entitlement() {
        let work =
            work_context(true, &["pos.read"]).with_sections(vec![erpx_client::Section::new(
                "pos",
                "Point of Sale",
                Some("pos.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(pos_active(Some("pos"), &sections, &tiles));
        assert!(!pos_active(Some("finance"), &sections, &tiles));
        assert!(!pos_active(None, &sections, &tiles));
    }

    #[test]
    fn pos_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["pos.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(pos_active(Some("pos"), &[], &tiles));
        assert!(!pos_active(Some("pos"), &[], &[]));
    }

    #[test]
    fn projects_active_requires_the_projects_area_and_an_entitlement() {
        let work =
            work_context(true, &["projects.wbs"]).with_sections(vec![erpx_client::Section::new(
                "projects",
                "Projects",
                Some("projects.wbs".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(projects_active(Some("projects"), &sections, &tiles));
        assert!(!projects_active(Some("finance"), &sections, &tiles));
        assert!(!projects_active(None, &sections, &tiles));
    }

    #[test]
    fn projects_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["projects.wbs"]);
        let tiles = area_tiles(Some(&work));

        assert!(projects_active(Some("projects"), &[], &tiles));
        assert!(!projects_active(Some("projects"), &[], &[]));
    }

    #[test]
    fn support_active_requires_the_support_area_and_an_entitlement() {
        let work =
            work_context(true, &["support.read"]).with_sections(vec![erpx_client::Section::new(
                "support",
                "Support",
                Some("support.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(support_active(Some("support"), &sections, &tiles));
        assert!(!support_active(Some("finance"), &sections, &tiles));
        assert!(!support_active(None, &sections, &tiles));
    }

    #[test]
    fn support_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["support.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(support_active(Some("support"), &[], &tiles));
        assert!(!support_active(Some("support"), &[], &[]));
    }

    #[test]
    fn manufacturing_active_requires_the_manufacturing_area_and_an_entitlement() {
        let work = work_context(true, &["manufacturing.bom"]).with_sections(vec![
            erpx_client::Section::new(
                "manufacturing",
                "Manufacturing",
                Some("manufacturing.bom".to_owned()),
            ),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(manufacturing_active(
            Some("manufacturing"),
            &sections,
            &tiles
        ));
        assert!(!manufacturing_active(Some("finance"), &sections, &tiles));
        assert!(!manufacturing_active(None, &sections, &tiles));
    }

    #[test]
    fn manufacturing_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["manufacturing.bom"]);
        let tiles = area_tiles(Some(&work));

        assert!(manufacturing_active(Some("manufacturing"), &[], &tiles));
        assert!(!manufacturing_active(Some("manufacturing"), &[], &[]));
    }

    #[test]
    fn pms_active_requires_the_pms_area_and_an_entitlement() {
        let work =
            work_context(true, &["pms.read"]).with_sections(vec![erpx_client::Section::new(
                "pms",
                "Hotel PMS",
                Some("pms.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(pms_active(Some("pms"), &sections, &tiles));
        assert!(!pms_active(Some("finance"), &sections, &tiles));
        assert!(!pms_active(None, &sections, &tiles));
    }

    #[test]
    fn pms_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["pms.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(pms_active(Some("pms"), &[], &tiles));
        assert!(!pms_active(Some("pms"), &[], &[]));
    }

    #[test]
    fn crm_active_requires_the_crm_area_and_an_entitlement() {
        let work = work_context(true, &["module.crm.read"]).with_sections(vec![
            erpx_client::Section::new("crm", "CRM", Some("module.crm.read".to_owned())),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(crm_active(Some("crm"), &sections, &tiles));
        assert!(!crm_active(Some("finance"), &sections, &tiles));
        assert!(!crm_active(None, &sections, &tiles));
    }

    #[test]
    fn crm_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["crm.lead.create"]);
        let tiles = area_tiles(Some(&work));

        assert!(crm_active(Some("crm"), &[], &tiles));
        assert!(!crm_active(Some("crm"), &[], &[]));
    }

    #[test]
    fn customer_active_requires_the_customer_360_area_and_an_entitlement() {
        let work = work_context(true, &["module.customer_360.read"]).with_sections(vec![
            erpx_client::Section::new(
                "customer_360",
                "Customer 360",
                Some("module.customer_360.read".to_owned()),
            ),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(customer_active(Some("customer_360"), &sections, &tiles));
        assert!(!customer_active(Some("finance"), &sections, &tiles));
        assert!(!customer_active(None, &sections, &tiles));
        assert!(!customer_active(Some("customer"), &sections, &tiles));
    }

    #[test]
    fn customer_active_ignores_the_module_tile_without_a_section() {
        let work = work_context(true, &["module.customer_360.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(!customer_active(Some("customer_360"), &[], &tiles));
        assert!(!customer_active(Some("customer_360"), &[], &[]));
    }

    #[test]
    fn legal_active_requires_the_legal_area_and_an_entitlement() {
        let work = work_context(true, &["module.legal.read"]).with_sections(vec![
            erpx_client::Section::new("legal", "Legal", Some("module.legal.read".to_owned())),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(legal_active(Some("legal"), &sections, &tiles));
        assert!(!legal_active(Some("finance"), &sections, &tiles));
        assert!(!legal_active(None, &sections, &tiles));
    }

    #[test]
    fn legal_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["legal.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(legal_active(Some("legal"), &[], &tiles));
        assert!(!legal_active(Some("legal"), &[], &[]));
        let module_work = work_context(true, &["module.legal.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!legal_active(Some("legal"), &[], &module_tiles));
    }

    #[test]
    fn portal_active_requires_the_portal_area_and_an_entitlement() {
        let work = work_context(true, &["module.portal.read"]).with_sections(vec![
            erpx_client::Section::new("portal", "Portal", Some("module.portal.read".to_owned())),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(portal_active(Some("portal"), &sections, &tiles));
        assert!(!portal_active(Some("finance"), &sections, &tiles));
        assert!(!portal_active(None, &sections, &tiles));
        assert!(!portal_active(Some("customer_portal"), &sections, &tiles));
    }

    #[test]
    fn portal_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["portal.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(portal_active(Some("portal"), &[], &tiles));
        assert!(!portal_active(Some("portal"), &[], &[]));
        let module_work = work_context(true, &["module.portal.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!portal_active(Some("portal"), &[], &module_tiles));
    }

    #[test]
    fn it_active_requires_the_identity_access_area_and_an_entitlement() {
        let work =
            work_context(true, &["iam.read"]).with_sections(vec![erpx_client::Section::new(
                "identity_access",
                "Identity & Access",
                Some("iam.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(it_active(Some("identity_access"), &sections, &tiles));
        assert!(!it_active(Some("finance"), &sections, &tiles));
        assert!(!it_active(Some("it"), &sections, &tiles));
        assert!(!it_active(Some("technology"), &sections, &tiles));
        assert!(!it_active(None, &sections, &tiles));
    }

    #[test]
    fn it_active_ignores_the_iam_tile_without_a_server_section() {
        let work = work_context(true, &["iam.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(!it_active(Some("identity_access"), &[], &tiles));
        assert!(!it_active(Some("identity_access"), &[], &[]));
    }

    #[test]
    fn people_active_requires_the_people_payroll_area_and_an_entitlement() {
        let work = work_context(true, &["module.people_payroll.read", "people.read"])
            .with_sections(vec![erpx_client::Section::new(
                "people_payroll",
                "People & Payroll",
                Some("module.people_payroll.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(people_active(Some("people_payroll"), &sections, &tiles));
        assert!(!people_active(Some("finance"), &sections, &tiles));
        assert!(!people_active(Some("people"), &sections, &tiles));
        assert!(!people_active(Some("payroll"), &sections, &tiles));
        assert!(!people_active(None, &sections, &tiles));
    }

    #[test]
    fn people_active_ignores_the_people_tiles_without_a_server_section() {
        let people_work = work_context(true, &["people.read"]);
        let people_tiles = area_tiles(Some(&people_work));
        assert!(!people_active(Some("people_payroll"), &[], &people_tiles));
        let payroll_work = work_context(true, &["payroll.read"]);
        let payroll_tiles = area_tiles(Some(&payroll_work));
        assert!(!people_active(Some("people_payroll"), &[], &payroll_tiles));
        let module_work = work_context(true, &["module.people_payroll.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!people_active(Some("people_payroll"), &[], &module_tiles));
        assert!(!people_active(Some("people_payroll"), &[], &[]));
    }

    #[test]
    fn supply_active_requires_the_procurement_area_and_an_entitlement() {
        let work = work_context(true, &["module.procurement.read", "commerce.purchase"])
            .with_sections(vec![erpx_client::Section::new(
                "procurement",
                "Procurement",
                Some("module.procurement.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(supply_active(Some("procurement"), &sections, &tiles));
        assert!(!supply_active(Some("finance"), &sections, &tiles));
        assert!(!supply_active(Some("supply"), &sections, &tiles));
        assert!(!supply_active(Some("commerce"), &sections, &tiles));
        assert!(!supply_active(None, &sections, &tiles));
    }

    #[test]
    fn supply_active_ignores_the_procurement_tiles_without_a_server_section() {
        let module_work = work_context(true, &["module.procurement.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!supply_active(Some("procurement"), &[], &module_tiles));
        let commerce_work = work_context(true, &["commerce.purchase"]);
        let commerce_tiles = area_tiles(Some(&commerce_work));
        assert!(!supply_active(Some("procurement"), &[], &commerce_tiles));
        assert!(!supply_active(Some("procurement"), &[], &[]));
    }

    #[test]
    fn learn_active_requires_the_learning_area_and_an_entitlement() {
        let work = work_context(true, &["learning.documents.read", "learn.assignments"])
            .with_sections(vec![erpx_client::Section::new(
                "learning",
                "Learning",
                Some("learning.documents.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(learn_active(Some("learning"), &sections, &tiles));
        assert!(!learn_active(Some("finance"), &sections, &tiles));
        assert!(!learn_active(Some("learn"), &sections, &tiles));
        assert!(!learn_active(None, &sections, &tiles));
    }

    #[test]
    fn learn_active_holds_for_a_learning_permission_tile_without_a_server_section() {
        let work = work_context(true, &["learning.documents.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(learn_active(Some("learning"), &[], &tiles));
        assert!(!learn_active(Some("learning"), &[], &[]));
    }

    #[test]
    fn learn_active_ignores_learn_capability_tiles_without_a_server_section() {
        let work = work_context(true, &["learn.assignments"]);
        let tiles = area_tiles(Some(&work));
        assert!(!learn_active(Some("learning"), &[], &tiles));
        assert!(!learn_active(Some("learning"), &[], &[]));
    }

    #[test]
    fn recruit_active_requires_the_talent_area_and_an_entitlement() {
        let work = work_context(true, &["talent.documents.read", "recruit.applications"])
            .with_sections(vec![erpx_client::Section::new(
                "talent",
                "Talent",
                Some("talent.documents.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(recruit_active(Some("talent"), &sections, &tiles));
        assert!(!recruit_active(Some("finance"), &sections, &tiles));
        assert!(!recruit_active(Some("recruit"), &sections, &tiles));
        assert!(!recruit_active(None, &sections, &tiles));
    }

    #[test]
    fn recruit_active_holds_for_a_talent_permission_tile_without_a_server_section() {
        let work = work_context(true, &["talent.documents.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(recruit_active(Some("talent"), &[], &tiles));
        assert!(!recruit_active(Some("talent"), &[], &[]));
    }

    #[test]
    fn recruit_active_ignores_recruit_capability_tiles_without_a_server_section() {
        let work = work_context(true, &["recruit.applications"]);
        let tiles = area_tiles(Some(&work));
        assert!(!recruit_active(Some("talent"), &[], &tiles));
        assert!(!recruit_active(Some("talent"), &[], &[]));
    }

    #[test]
    fn service_active_requires_the_field_service_area_and_an_entitlement() {
        let work = work_context(true, &["module.field_service.read", "records.read"])
            .with_sections(vec![erpx_client::Section::new(
                "field_service",
                "Field Service",
                Some("module.field_service.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(service_active(Some("field_service"), &sections, &tiles));
        assert!(!service_active(Some("finance"), &sections, &tiles));
        assert!(!service_active(Some("service"), &sections, &tiles));
        assert!(!service_active(None, &sections, &tiles));
    }

    #[test]
    fn service_active_ignores_the_module_and_records_tiles_without_a_server_section() {
        let module_work = work_context(true, &["module.field_service.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!service_active(Some("field_service"), &[], &module_tiles));
        let records_work = work_context(true, &["records.read"]);
        let records_tiles = area_tiles(Some(&records_work));
        assert!(!service_active(Some("field_service"), &[], &records_tiles));
        assert!(!service_active(Some("field_service"), &[], &[]));
    }

    #[test]
    fn apps_active_requires_the_collaboration_area_and_an_entitlement() {
        let work = work_context(true, &["module.collaboration.read", "records.read"])
            .with_sections(vec![erpx_client::Section::new(
                "collaboration",
                "Collaboration",
                Some("module.collaboration.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(apps_active(Some("collaboration"), &sections, &tiles));
        assert!(!apps_active(Some("finance"), &sections, &tiles));
        assert!(!apps_active(Some("apps"), &sections, &tiles));
        assert!(!apps_active(None, &sections, &tiles));
    }

    #[test]
    fn apps_active_ignores_the_module_and_records_tiles_without_a_server_section() {
        let module_work = work_context(true, &["module.collaboration.read"]);
        let module_tiles = area_tiles(Some(&module_work));
        assert!(!apps_active(Some("collaboration"), &[], &module_tiles));
        let records_work = work_context(true, &["records.read"]);
        let records_tiles = area_tiles(Some(&records_work));
        assert!(!apps_active(Some("collaboration"), &[], &records_tiles));
        assert!(!apps_active(Some("collaboration"), &[], &[]));
    }

    #[test]
    fn booking_active_requires_the_booking_area_and_an_entitlement() {
        let work = work_context(true, &["booking.read", "pms.frontdesk"])
            .with_sections(vec![erpx_client::Section::new(
                "booking",
                "Booking",
                Some("booking.read".to_owned()),
            )]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(booking_active(Some("booking"), &sections, &tiles));
        assert!(!booking_active(Some("finance"), &sections, &tiles));
        assert!(!booking_active(Some("pms"), &sections, &tiles));
        assert!(!booking_active(None, &sections, &tiles));
    }

    #[test]
    fn booking_active_holds_for_a_booking_permission_tile_without_a_server_section() {
        let work = work_context(true, &["booking.read"]);
        let tiles = area_tiles(Some(&work));

        assert!(booking_active(Some("booking"), &[], &tiles));
        assert!(!booking_active(Some("booking"), &[], &[]));
    }

    #[test]
    fn booking_active_ignores_pms_capability_tiles_without_a_server_section() {
        let work = work_context(true, &["pms.frontdesk"]);
        let tiles = area_tiles(Some(&work));
        assert!(!booking_active(Some("booking"), &[], &tiles));
        assert!(!booking_active(Some("booking"), &[], &[]));
    }

    #[test]
    fn agent_active_requires_the_agent_area_and_an_entitlement() {
        let work = work_context(true, &["agent.menu.publish"]).with_sections(vec![
            erpx_client::Section::new("agent", "Agent", Some("agent.menu.publish".to_owned())),
        ]);
        let sections = ordered_sections(Some(&work), None);
        let tiles = area_tiles(Some(&work));

        assert!(agent_active(Some("agent"), &sections, &tiles));
        assert!(!agent_active(Some("finance"), &sections, &tiles));
        assert!(!agent_active(None, &sections, &tiles));
    }

    #[test]
    fn agent_active_holds_for_a_permission_tile_without_a_server_section() {
        let work = work_context(true, &["agent.menu.publish"]);
        let tiles = area_tiles(Some(&work));

        assert!(agent_active(Some("agent"), &[], &tiles));
        assert!(!agent_active(Some("agent"), &[], &[]));
    }

    #[test]
    fn tile_action_lands_on_its_section_and_filters_rows_to_the_area() {
        let rows = sample_rows();
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let land = landing(Some(&work), Some(&saved));

        assert_eq!(ids(&area_rows(&rows, land.as_deref())), vec![3]);
        assert_eq!(ids(&area_rows(&rows, Some("payroll"))), vec![1]);
        assert_eq!(ids(&area_rows(&rows, Some("people_payroll"))), vec![1]);
        assert_eq!(ids(&area_rows(&rows, None)), vec![1, 2, 3, 4, 5]);
        let tile = AreaTile {
            label: "Finance".to_owned(),
            permissions: vec!["finance.read".to_owned()],
        };
        assert_eq!(area_term(&tile), "finance");
        assert_eq!(ids(&area_rows(&rows, Some(&area_term(&tile)))), vec![3]);
    }

    fn fin_item(
        id: u64,
        title: &str,
        context: &str,
        href: Option<&str>,
        source_id: Option<&str>,
    ) -> erpx_client::Item {
        erpx_client::Item {
            id,
            title: title.to_owned(),
            context: context.to_owned(),
            done: false,
            href: href.map(str::to_owned),
            source_id: source_id.map(str::to_owned),
            created_at: None,
        }
    }

    #[test]
    fn row_carries_source_id_from_the_item_read() {
        let rows = snapshot(&[fin_item(
            7,
            "Issue INV-1",
            "finance · invoice",
            Some("/finance/invoices/inv-1"),
            Some("inv-1"),
        )]);
        assert_eq!(rows[0].source_id.as_deref(), Some("inv-1"));
    }

    #[test]
    fn finance_area_reads_destination_not_title_text() {
        let rows = snapshot(&[
            fin_item(
                1,
                "Finance payroll approval",
                "work · payroll_run",
                None,
                Some("pr-1"),
            ),
            fin_item(
                2,
                "Issue INV-1",
                "finance · invoice",
                Some("/finance/invoices/inv-1"),
                Some("inv-1"),
            ),
            fin_item(3, "Finance bulletin", "", None, None),
        ]);
        assert_eq!(ids(&area_rows(&rows, Some("finance"))), vec![2, 3]);
        assert_eq!(ids(&area_rows(&rows, Some("payroll"))), vec![1]);
    }

    #[test]
    fn finance_record_reads_href_destination_only() {
        let rows = snapshot(&[
            fin_item(
                1,
                "Invoice",
                "finance · invoice",
                Some("/finance/invoices/inv-1"),
                Some("inv-1"),
            ),
            fin_item(
                2,
                "Journal",
                "finance · journal",
                Some("/finance/journals/jv-1"),
                Some("jv-1"),
            ),
            fin_item(3, "No href", "finance · invoice", None, Some("inv-2")),
            fin_item(
                4,
                "Other href",
                "finance · invoice",
                Some("/x"),
                Some("inv-1"),
            ),
            fin_item(
                5,
                "Mismatch",
                "finance · invoice",
                Some("/finance/invoices/inv-9"),
                Some("inv-1"),
            ),
            fin_item(
                6,
                "List href",
                "finance · invoice",
                Some("/finance/invoices"),
                Some("inv-1"),
            ),
            fin_item(
                7,
                "Empty id",
                "finance · invoice",
                Some("/finance/invoices/"),
                Some("inv-1"),
            ),
        ]);
        assert_eq!(
            finance_record(&rows[0]),
            Some(FinanceRecord::Invoice("inv-1".to_owned()))
        );
        assert_eq!(
            finance_record(&rows[1]),
            Some(FinanceRecord::Journal("jv-1".to_owned()))
        );
        assert_eq!(finance_record(&rows[2]), None);
        assert_eq!(finance_record(&rows[3]), None);
        assert_eq!(finance_record(&rows[4]), None);
        assert_eq!(finance_record(&rows[5]), None);
        assert_eq!(finance_record(&rows[6]), None);
        let bare = snapshot(&[fin_item(
            8,
            "Journal no source",
            "finance · journal",
            Some("/finance/journals/jv-2"),
            None,
        )]);
        assert_eq!(
            finance_record(&bare[0]),
            Some(FinanceRecord::Journal("jv-2".to_owned()))
        );
        let cash = snapshot(&[
            fin_item(
                9,
                "Payment",
                "finance · payment",
                Some("/finance/payments/pay-1"),
                Some("pay-1"),
            ),
            fin_item(
                10,
                "Refund",
                "finance · refund",
                Some("/finance/refunds/ref-1"),
                Some("ref-1"),
            ),
            fin_item(
                11,
                "Refund mismatch",
                "finance · refund",
                Some("/finance/refunds/ref-9"),
                Some("ref-1"),
            ),
        ]);
        assert_eq!(
            finance_record(&cash[0]),
            Some(FinanceRecord::Payment("pay-1".to_owned()))
        );
        assert_eq!(
            finance_record(&cash[1]),
            Some(FinanceRecord::Refund("ref-1".to_owned()))
        );
        assert_eq!(finance_record(&cash[2]), None);
    }

    #[test]
    fn support_record_reads_href_destination_only() {
        let rows = snapshot(&[
            fin_item(
                1,
                "Incident",
                "support · incident",
                Some("/support/incidents/inc-1"),
                Some("inc-1"),
            ),
            fin_item(
                2,
                "Session",
                "support · session",
                Some("/support/sessions/ses-1"),
                Some("ses-1"),
            ),
            fin_item(
                3,
                "SLA policy",
                "support · sla",
                Some("/support/sla/pol-1"),
                Some("pol-1"),
            ),
            fin_item(
                4,
                "Service team",
                "support · service team",
                Some("/support/service-teams/team-1"),
                Some("team-1"),
            ),
            fin_item(5, "No href", "support · incident", None, Some("inc-2")),
            fin_item(
                6,
                "Other href",
                "support · incident",
                Some("/x"),
                Some("inc-1"),
            ),
            fin_item(
                7,
                "Mismatch",
                "support · incident",
                Some("/support/incidents/inc-9"),
                Some("inc-1"),
            ),
            fin_item(
                8,
                "List href",
                "support · incident",
                Some("/support/incidents"),
                Some("inc-1"),
            ),
            fin_item(
                9,
                "Empty id",
                "support · sla",
                Some("/support/sla/"),
                Some("pol-1"),
            ),
            fin_item(
                10,
                "Ticket href",
                "support · ticket",
                Some("/support/tickets/t-1"),
                Some("t-1"),
            ),
        ]);
        assert_eq!(
            support_record(&rows[0]),
            Some(SupportRecord::Incident("inc-1".to_owned()))
        );
        assert_eq!(
            support_record(&rows[1]),
            Some(SupportRecord::Session("ses-1".to_owned()))
        );
        assert_eq!(
            support_record(&rows[2]),
            Some(SupportRecord::Sla("pol-1".to_owned()))
        );
        assert_eq!(
            support_record(&rows[3]),
            Some(SupportRecord::ServiceTeam("team-1".to_owned()))
        );
        assert_eq!(support_record(&rows[4]), None);
        assert_eq!(support_record(&rows[5]), None);
        assert_eq!(support_record(&rows[6]), None);
        assert_eq!(support_record(&rows[7]), None);
        assert_eq!(support_record(&rows[8]), None);
        assert_eq!(support_record(&rows[9]), None);
        let bare = snapshot(&[fin_item(
            11,
            "Service team no source",
            "support · service team",
            Some("/support/service-teams/team-2"),
            None,
        )]);
        assert_eq!(
            support_record(&bare[0]),
            Some(SupportRecord::ServiceTeam("team-2".to_owned()))
        );
    }

    #[test]
    fn no_disabled_placeholder_tile_remains_in_the_source() {
        let source = include_str!("foundation.rs");
        let more = format!("More {}", "areas");
        let soon = format!("Not available {}", "yet");
        assert!(!source.contains(&more));
        assert!(!source.contains(&soon));
        assert!(!source.contains(&format!("fx-tile-{}", "inert")));
    }

    #[test]
    fn area_label_humanizes_the_permission_prefix() {
        assert_eq!(area_label("finance.read"), "Finance");
        assert_eq!(area_label("people_payroll.read"), "People payroll");
        assert_eq!(area_label("records"), "Records");
    }

    #[test]
    fn visible_all_filter_shows_every_sample_row_in_sample_order() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "")), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn visible_open_filter_shows_every_row_before_any_completion() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::Open, "")), vec![1, 2, 3, 4, 5]);
    }

    #[test]
    fn visible_done_filter_shows_no_rows_before_any_completion() {
        let rows = sample_rows();

        assert!(visible(&rows, Filter::Done, "").is_empty());
    }

    #[test]
    fn visible_open_filter_excludes_a_completed_row() {
        let mut inbox = erpx_client::Inbox::sample();
        assert_eq!(inbox.complete(3), Ok(()));

        assert_eq!(
            ids(&visible(&snapshot(inbox.items()), Filter::Open, "")),
            vec![1, 2, 4, 5]
        );
    }

    #[test]
    fn visible_done_filter_shows_only_the_completed_row() {
        let mut inbox = erpx_client::Inbox::sample();
        assert_eq!(inbox.complete(3), Ok(()));

        assert_eq!(
            ids(&visible(&snapshot(inbox.items()), Filter::Done, "")),
            vec![3]
        );
    }

    #[test]
    fn visible_all_filter_shows_open_and_completed_rows_together() {
        let mut inbox = erpx_client::Inbox::sample();
        assert_eq!(inbox.complete(3), Ok(()));

        assert_eq!(
            ids(&visible(&snapshot(inbox.items()), Filter::All, "")),
            vec![1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn visible_search_matches_a_title_fragment() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "invoice")), vec![3]);
    }

    #[test]
    fn visible_search_matches_a_context_fragment() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "stationery")), vec![2]);
    }

    #[test]
    fn visible_search_matches_a_title_regardless_of_query_case() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "PAYROLL")), vec![1]);
        assert_eq!(ids(&visible(&rows, Filter::All, "pAyRoLl")), vec![1]);
    }

    #[test]
    fn visible_search_matches_a_context_regardless_of_query_case() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "STATIONERY")), vec![2]);
    }

    #[test]
    fn visible_search_trims_surrounding_whitespace_from_the_query() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "  invoice  ")), vec![3]);
    }

    #[test]
    fn visible_whitespace_only_query_matches_every_row_within_the_filter() {
        let rows = sample_rows();

        assert_eq!(
            ids(&visible(&rows, Filter::Open, "   ")),
            vec![1, 2, 3, 4, 5]
        );
        assert!(visible(&rows, Filter::Done, "   ").is_empty());
    }

    #[test]
    fn visible_search_with_no_match_returns_no_rows() {
        let rows = sample_rows();

        assert!(visible(&rows, Filter::All, "zzzqqq").is_empty());
    }

    #[test]
    fn visible_search_applies_within_the_selected_filter() {
        let mut inbox = erpx_client::Inbox::sample();
        assert_eq!(inbox.complete(1), Ok(()));
        let rows = snapshot(inbox.items());

        assert!(visible(&rows, Filter::Open, "payroll").is_empty());
        assert_eq!(ids(&visible(&rows, Filter::Done, "payroll")), vec![1]);
        assert_eq!(ids(&visible(&rows, Filter::All, "payroll")), vec![1]);
    }

    #[test]
    fn visible_search_matches_a_fragment_inside_a_word() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "yrol")), vec![1]);
        assert_eq!(ids(&visible(&rows, Filter::All, "ompress")), vec![5]);
    }

    #[test]
    fn visible_search_requires_the_query_text_verbatim() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "march payroll")), vec![1]);
        assert!(visible(&rows, Filter::All, "march  payroll").is_empty());
    }

    #[test]
    fn visible_search_results_keep_sample_order() {
        let rows = sample_rows();

        assert_eq!(ids(&visible(&rows, Filter::All, "the")), vec![1, 2, 4, 5]);
    }

    #[test]
    fn visible_on_empty_rows_returns_no_rows_for_every_filter() {
        for filter in [Filter::All, Filter::Open, Filter::Done] {
            assert!(visible(&[], filter, "").is_empty());
            assert!(visible(&[], filter, "the").is_empty());
        }
    }

    #[test]
    fn step_forward_from_a_middle_row_selects_the_next_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(2), true), Some(3));
    }

    #[test]
    fn step_backward_from_a_middle_row_selects_the_previous_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(3), false), Some(2));
    }

    #[test]
    fn step_forward_from_the_last_row_wraps_to_the_first_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(5), true), Some(1));
    }

    #[test]
    fn step_backward_from_the_first_row_wraps_to_the_last_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(1), false), Some(5));
    }

    #[test]
    fn step_forward_without_a_selection_selects_the_first_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, None, true), Some(1));
    }

    #[test]
    fn step_backward_without_a_selection_selects_the_first_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, None, false), Some(1));
    }

    #[test]
    fn step_forward_with_an_unknown_selection_selects_the_first_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(99), true), Some(1));
    }

    #[test]
    fn step_backward_with_an_unknown_selection_selects_the_first_row() {
        let rows = sample_rows();

        assert_eq!(step(&rows, Some(99), false), Some(1));
    }

    #[test]
    fn step_on_a_single_row_keeps_that_row_selected_in_both_directions() {
        let rows = sample_rows();
        let single = &rows[..1];

        assert_eq!(step(single, Some(1), true), Some(1));
        assert_eq!(step(single, Some(1), false), Some(1));
        assert_eq!(step(single, None, true), Some(1));
        assert_eq!(step(single, None, false), Some(1));
    }

    #[test]
    fn step_on_empty_rows_returns_none_without_a_selection() {
        assert_eq!(step(&[], None, true), None);
        assert_eq!(step(&[], None, false), None);
    }

    #[test]
    fn step_on_empty_rows_returns_none_with_a_selection() {
        assert_eq!(step(&[], Some(1), true), None);
        assert_eq!(step(&[], Some(1), false), None);
    }

    #[test]
    fn step_forward_after_the_selected_row_leaves_the_rows_selects_the_first_remaining_row() {
        let rows = visible(&sample_rows(), Filter::All, "the");
        assert_eq!(ids(&rows), vec![1, 2, 4, 5]);

        assert_eq!(step(&rows, Some(3), true), Some(1));
    }

    #[test]
    fn step_backward_after_the_selected_row_leaves_the_rows_selects_the_first_remaining_row() {
        let rows = visible(&sample_rows(), Filter::All, "the");
        assert_eq!(ids(&rows), vec![1, 2, 4, 5]);

        assert_eq!(step(&rows, Some(3), false), Some(1));
    }

    #[test]
    fn step_forward_from_the_last_of_shrunk_rows_wraps_to_their_first_row() {
        let rows = sample_rows();
        let shrunk = &rows[..3];

        assert_eq!(step(shrunk, Some(3), true), Some(1));
    }

    #[test]
    fn step_backward_from_the_first_of_shrunk_rows_wraps_to_their_last_row() {
        let rows = sample_rows();
        let shrunk = &rows[..3];

        assert_eq!(step(shrunk, Some(1), false), Some(3));
    }

    #[test]
    fn ten_thousand_row_inbox_visible_step_filter_and_search_paths_complete_within_ten_seconds() {
        let items: Vec<erpx_client::Item> = (1..=10_000u64)
            .map(|id| erpx_client::Item {
                id,
                title: if id % 500 == 0 {
                    format!("Approve payroll run {id}")
                } else {
                    format!("Review routine task {id}")
                },
                context: if id % 2 == 0 {
                    "finance · invoice".to_owned()
                } else {
                    "work · queue".to_owned()
                },
                done: id % 10 == 9,
                href: None,
                source_id: None,
                created_at: None,
            })
            .collect();
        let inbox = erpx_client::Inbox::new(erpx_client::MemoryInbox::new(items));

        let start = std::time::Instant::now();
        let rows = snapshot(inbox.items());
        let all = visible(&rows, Filter::All, "");
        let open = visible(&rows, Filter::Open, "");
        let done = visible(&rows, Filter::Done, "");
        let payroll = visible(&rows, Filter::All, "PAYROLL");
        let payroll_open = visible(&rows, Filter::Open, "payroll");
        let payroll_done = visible(&rows, Filter::Done, "payroll");
        let shown = area_rows(&visible(&rows, Filter::All, ""), Some("finance"));
        let mut walked = Some(1u64);
        for _ in 0..100 {
            walked = step(&all, walked, true);
        }
        let elapsed = start.elapsed();
        eprintln!("ten_thousand_row soak elapsed {elapsed:?}");

        assert!(
            elapsed < std::time::Duration::from_secs(10),
            "ten thousand row soak took {elapsed:?}"
        );
        assert_eq!(counts(&rows), (10_000, 9_000, 1_000));
        assert_eq!(all.len(), 10_000);
        assert!(all
            .iter()
            .enumerate()
            .all(|(index, row)| row.id == index as u64 + 1));
        assert_eq!(open.len(), 9_000);
        assert_eq!(open.first().map(|row| row.id), Some(1));
        assert_eq!(open.last().map(|row| row.id), Some(10_000));
        assert_eq!(done.len(), 1_000);
        assert!(done
            .iter()
            .enumerate()
            .all(|(index, row)| row.id == index as u64 * 10 + 9));
        assert_eq!(
            ids(&payroll),
            (1..=20u64).map(|index| index * 500).collect::<Vec<_>>()
        );
        assert_eq!(ids(&payroll_open), ids(&payroll));
        assert!(payroll_done.is_empty());
        assert_eq!(shown.len(), 5_000);
        assert_eq!(shown.first().map(|row| row.id), Some(2));
        assert_eq!(shown.last().map(|row| row.id), Some(10_000));
        assert_eq!(walked, Some(101));
        assert_eq!(step(&all, Some(9_999), true), Some(10_000));
        assert_eq!(step(&all, Some(10_000), true), Some(1));
        assert_eq!(step(&all, Some(1), false), Some(10_000));
        assert_eq!(step(&open, Some(10_000), true), Some(1));
        assert_eq!(step(&payroll, Some(9_500), true), Some(10_000));
        assert_eq!(step(&payroll, Some(10_000), true), Some(500));
    }

    #[test]
    fn snapshot_copies_the_sample_rows_in_order() {
        let rows = sample_rows();

        assert_eq!(ids(&rows), vec![1, 2, 3, 4, 5]);
        assert_eq!(
            rows.iter().map(|row| row.done).collect::<Vec<_>>(),
            vec![false, false, false, false, false]
        );
        assert_eq!(
            rows[0].title,
            "Approve the March payroll run for the Bangkok office"
        );
        assert_eq!(
            rows[4].title,
            "Schedule maintenance for compressor COMP-07 before the holiday shutdown"
        );
        assert!(rows.iter().all(|row| !row.context.is_empty()));
    }

    #[test]
    fn snapshot_counts_five_open_and_zero_done_for_the_sample() {
        assert_eq!(counts(&sample_rows()), (5, 5, 0));
    }

    #[test]
    fn counts_after_completing_one_task_are_four_open_and_one_done() {
        let mut inbox = erpx_client::Inbox::sample();
        assert_eq!(inbox.complete(3), Ok(()));
        let rows = snapshot(inbox.items());

        assert_eq!(counts(&rows), (5, 4, 1));
        assert_eq!(
            rows.iter().map(|row| row.done).collect::<Vec<_>>(),
            vec![false, false, true, false, false]
        );
    }

    #[test]
    fn counts_after_completing_every_task_are_zero_open_and_five_done() {
        let mut inbox = erpx_client::Inbox::sample();
        for id in [1, 2, 3, 4, 5] {
            assert_eq!(inbox.complete(id), Ok(()));
        }

        assert_eq!(counts(&snapshot(inbox.items())), (5, 0, 5));
    }

    #[test]
    fn snapshot_after_a_completion_keeps_every_row_in_order_with_titles_and_contexts_intact() {
        let mut inbox = erpx_client::Inbox::sample();
        let before = snapshot(inbox.items());
        assert_eq!(inbox.complete(2), Ok(()));
        let after = snapshot(inbox.items());

        assert_eq!(ids(&after), ids(&before));
        assert_eq!(
            after.iter().map(|row| &row.title).collect::<Vec<_>>(),
            before.iter().map(|row| &row.title).collect::<Vec<_>>()
        );
        assert_eq!(
            after.iter().map(|row| &row.context).collect::<Vec<_>>(),
            before.iter().map(|row| &row.context).collect::<Vec<_>>()
        );
        assert_eq!(
            after.iter().map(|row| row.done).collect::<Vec<_>>(),
            vec![false, true, false, false, false]
        );
    }

    #[test]
    fn snapshot_rows_do_not_change_when_the_inbox_is_completed_later() {
        let mut inbox = erpx_client::Inbox::sample();
        let before = snapshot(inbox.items());
        assert_eq!(inbox.complete(1), Ok(()));

        assert_eq!(counts(&before), (5, 5, 0));
        assert_eq!(counts(&snapshot(inbox.items())), (5, 4, 1));
    }

    #[test]
    fn a_fresh_sample_restores_five_open_rows_after_completions() {
        let mut inbox = erpx_client::Inbox::sample();
        let original = snapshot(inbox.items());
        assert_eq!(inbox.complete(1), Ok(()));
        assert_eq!(inbox.complete(2), Ok(()));
        assert_eq!(counts(&snapshot(inbox.items())), (5, 3, 2));

        let restored = sample_rows();

        assert_eq!(counts(&restored), (5, 5, 0));
        assert_eq!(ids(&restored), ids(&original));
        assert_eq!(
            restored.iter().map(|row| &row.title).collect::<Vec<_>>(),
            original.iter().map(|row| &row.title).collect::<Vec<_>>()
        );
    }

    #[test]
    fn row_id_names_the_row_element_for_its_task() {
        assert_eq!(row_id(1), "fx-row-1");
        assert_eq!(row_id(42), "fx-row-42");
    }

    #[test]
    fn drawer_targets_include_complete_only_while_the_task_is_open() {
        assert_eq!(
            drawer_targets(false),
            vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID, DRAWER_DONE_ID]
        );
        assert_eq!(
            drawer_targets(true),
            vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID]
        );
    }

    #[test]
    fn trap_next_moves_forward_and_wraps_from_the_last_target_to_the_first() {
        assert_eq!(trap_next(0, 3, false), 1);
        assert_eq!(trap_next(1, 3, false), 2);
        assert_eq!(trap_next(2, 3, false), 0);
    }

    #[test]
    fn trap_next_moves_backward_and_wraps_from_the_first_target_to_the_last() {
        assert_eq!(trap_next(2, 3, true), 1);
        assert_eq!(trap_next(1, 3, true), 0);
        assert_eq!(trap_next(0, 3, true), 2);
    }

    #[test]
    fn trap_next_stays_on_the_only_target_of_a_single_target_trap() {
        assert_eq!(trap_next(0, 1, false), 0);
        assert_eq!(trap_next(0, 1, true), 0);
    }

    #[test]
    fn trap_next_with_no_targets_returns_zero_in_both_directions() {
        assert_eq!(trap_next(0, 0, false), 0);
        assert_eq!(trap_next(0, 0, true), 0);
    }

    #[test]
    fn trap_next_with_a_stale_current_index_restarts_from_an_edge() {
        assert_eq!(trap_next(9, 3, false), 0);
        assert_eq!(trap_next(9, 3, true), 2);
    }

    #[test]
    fn trap_next_cycles_through_every_drawer_target_and_back() {
        let targets = drawer_targets(false);
        let mut current = 0usize;

        for expected in [1usize, 2, 0, 1] {
            current = trap_next(current, targets.len(), false);
            assert_eq!(current, expected);
        }
        for expected in [0usize, 2, 1, 0] {
            current = trap_next(current, targets.len(), true);
            assert_eq!(current, expected);
        }
    }

    #[test]
    fn rove_arrow_down_and_right_move_to_the_next_tile() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(0, 3, &down), Some(1));
        assert_eq!(rove(1, 3, &down), Some(2));
        assert_eq!(rove(0, 3, &right), Some(1));
        assert_eq!(rove(1, 3, &right), Some(2));
    }

    #[test]
    fn rove_arrow_down_and_right_wrap_from_the_last_tile_to_the_first() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(2, 3, &down), Some(0));
        assert_eq!(rove(2, 3, &right), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_move_to_the_previous_tile() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(2, 3, &up), Some(1));
        assert_eq!(rove(1, 3, &left), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_wrap_from_the_first_tile_to_the_last() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(0, 3, &up), Some(2));
        assert_eq!(rove(0, 3, &left), Some(2));
    }

    #[test]
    fn rove_home_and_end_move_to_the_first_and_last_tile() {
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(1, 3, &home), Some(0));
        assert_eq!(rove(1, 3, &end), Some(2));
        assert_eq!(rove(0, 3, &home), Some(0));
        assert_eq!(rove(2, 3, &end), Some(2));
    }

    #[test]
    fn rove_ignores_keys_that_keep_their_existing_meaning() {
        for key in [
            Key::Named(NamedKey::Tab),
            Key::Named(NamedKey::Escape),
            Key::Named(NamedKey::Enter),
        ] {
            assert_eq!(rove(1, 3, &key), None);
        }
    }

    #[test]
    fn rove_on_empty_and_single_tile_groups() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(0, 0, &down), None);
        assert_eq!(rove(0, 0, &home), None);
        assert_eq!(rove(0, 1, &down), Some(0));
        assert_eq!(rove(0, 1, &up), Some(0));
        assert_eq!(rove(0, 1, &end), Some(0));
    }

    #[test]
    fn rove_with_a_stale_current_index_restarts_from_an_edge() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);

        assert_eq!(rove(9, 3, &down), Some(0));
        assert_eq!(rove(9, 3, &up), Some(2));
    }

    #[test]
    fn rove_walks_the_finance_tab_bar_and_back() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let mut current = 0usize;

        for expected in [1usize, 2, 3, 0] {
            current = rove(current, 4, &down).unwrap();
            assert_eq!(current, expected);
        }
        for expected in [3usize, 2, 1, 0] {
            current = rove(current, 4, &up).unwrap();
            assert_eq!(current, expected);
        }
    }

    #[test]
    fn finance_tab_ids_are_unique_for_every_screen() {
        assert_eq!(FIN_IDS.len(), 21);
        let mut seen = std::collections::HashSet::new();
        for id in FIN_IDS {
            assert!(seen.insert(id), "duplicate finance tab id {id}");
        }
    }

    type HeaderLog = std::rc::Rc<std::cell::RefCell<Vec<Vec<(String, String)>>>>;

    struct Mock {
        get: std::cell::RefCell<Vec<Result<erpx_client::TransportResponse, String>>>,
        post: std::cell::RefCell<Vec<Result<erpx_client::TransportResponse, String>>>,
        calls: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
        headers: HeaderLog,
    }

    impl Mock {
        fn new(
            get: Vec<Result<erpx_client::TransportResponse, String>>,
            post: Vec<Result<erpx_client::TransportResponse, String>>,
        ) -> Self {
            Self {
                get: std::cell::RefCell::new(get),
                post: std::cell::RefCell::new(post),
                calls: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
                headers: std::rc::Rc::new(std::cell::RefCell::new(Vec::new())),
            }
        }
    }

    impl erpx_client::Transport for Mock {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            if url.ends_with("/api/health") {
                return ok(HEALTH_OK);
            }
            self.calls.borrow_mut().push(format!("GET {url}"));
            self.headers.borrow_mut().push(headers.to_vec());
            let mut queue = self.get.borrow_mut();
            if queue.is_empty() {
                return Err("no canned GET response".into());
            }
            queue.remove(0)
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.calls.borrow_mut().push(format!("POST {url}"));
            let mut queue = self.post.borrow_mut();
            if queue.is_empty() {
                return Err("no canned POST response".into());
            }
            queue.remove(0)
        }

        fn patch(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.calls.borrow_mut().push(format!("PATCH {url}"));
            let mut queue = self.post.borrow_mut();
            if queue.is_empty() {
                return Err("no canned PATCH response".into());
            }
            queue.remove(0)
        }
    }

    fn ok(body: &str) -> Result<erpx_client::TransportResponse, String> {
        Ok(erpx_client::TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    const PAGE: &str = r#"{"data":{"items":[{"id":"n-1","eventId":"e-1","category":"work","message":"Approve the March payroll run","href":null,"createdAt":1710000000,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9","source":null},{"id":"n-2","eventId":"e-2","category":"finance","message":"Issue invoice INV-1","href":"/x","createdAt":1710000001,"readAt":1710000100,"archivedAt":null,"sourceType":"invoice","sourceId":"inv-1","source":null}],"nextCursor":null,"hasMore":false}}"#;

    const HEALTH_OK: &str = r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true},"attachments":{}}"#;

    fn http_inbox(
        get: Vec<Result<erpx_client::TransportResponse, String>>,
        post: Vec<Result<erpx_client::TransportResponse, String>>,
    ) -> erpx_client::Inbox<erpx_client::HttpInbox<Mock>> {
        let mut http = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Mock::new(get, post),
        );
        let _ = http.refresh();
        erpx_client::Inbox::new(http)
    }

    #[test]
    fn load_preference_without_a_valid_work_context_makes_no_request() {
        let context_body = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","finance.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"},{"id":"finance","label":"Finance","permission":"finance.read"}]}}}"#;
        let invalid_body = context_body.replace("\"valid\":true", "\"valid\":false");
        let mock = Mock::new(vec![ok(PAGE), ok(&invalid_body)], vec![]);
        let calls = mock.calls.clone();
        let mut http =
            erpx_client::HttpInbox::new("https://acme.example.test", "acme", Vec::new(), mock);
        let _ = http.refresh();
        let _ = http.fetch_work_context();
        let mut inbox = erpx_client::Inbox::new(http);
        calls.borrow_mut().clear();

        load_preference(&mut inbox);

        assert!(calls.borrow().is_empty());
        assert_eq!(inbox.preference(), None);
    }

    #[test]
    fn load_preference_with_a_valid_work_context_fetches_the_saved_choice() {
        let context_body = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","finance.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"},{"id":"finance","label":"Finance","permission":"finance.read"}]}}}"#;
        let mock = Mock::new(
            vec![
                ok(PAGE),
                ok(context_body),
                ok(r#"{"data":{"sectionId":"finance","revision":3}}"#),
            ],
            vec![],
        );
        let calls = mock.calls.clone();
        let mut http =
            erpx_client::HttpInbox::new("https://acme.example.test", "acme", Vec::new(), mock);
        let _ = http.refresh();
        let _ = http.fetch_work_context();
        let mut inbox = erpx_client::Inbox::new(http);
        calls.borrow_mut().clear();

        load_preference(&mut inbox);

        assert_eq!(
            inbox.preference(),
            Some(&erpx_client::Preference::new(Some("finance".to_owned()), 3))
        );
        assert_eq!(
            calls
                .borrow()
                .iter()
                .filter(|call| call.contains("workspace-preference"))
                .count(),
            1
        );
        let work = inbox.work_context().cloned().unwrap();
        assert_eq!(work.company_id(), Some("co-acme"));
        assert_eq!(work.company_slug(), Some("acme"));
        assert_eq!(work.company_name(), None);
        assert_eq!(inbox.company_slug(), Some("acme"));
        assert_eq!(
            landing(Some(&work), inbox.preference()),
            Some("finance".to_owned())
        );
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), inbox.preference()))[0],
            "finance"
        );
    }

    #[test]
    fn bootstrap_fetches_the_work_context_before_the_stamped_inbox_load() {
        let context_body = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"}]}}}"#;
        let mock = Mock::new(vec![ok(context_body), ok(PAGE)], vec![]);
        let calls = mock.calls.clone();
        let headers = mock.headers.clone();
        let mut http =
            erpx_client::HttpInbox::new("https://acme.example.test", "acme", Vec::new(), mock);

        let work = http.bootstrap().unwrap().unwrap();
        assert!(work.valid());
        assert_eq!(work.company_id(), Some("co-acme"));
        http.refresh().unwrap();

        assert_eq!(calls.borrow().len(), 2);
        assert!(calls.borrow()[0].contains("work-roles/context"));
        assert!(calls.borrow()[1].contains("inbox/notifications"));
        let sent = headers.borrow();
        assert!(
            !sent[0]
                .iter()
                .any(|(name, _)| name == "x-erpx-context-company")
        );
        assert_eq!(
            sent[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-company")
                .map(|(_, value)| value.as_str()),
            Some("co-acme")
        );
        assert_eq!(
            sent[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-assignment")
                .map(|(_, value)| value.as_str()),
            Some("as-7")
        );
        drop(sent);

        assert!(http.bootstrap().unwrap().unwrap().valid());
        assert_eq!(calls.borrow().len(), 2);
    }

    #[test]
    fn standalone_finance_port_holds_context_before_its_first_fetch() {
        struct Nop;

        impl std::task::Wake for Nop {
            fn wake(self: std::sync::Arc<Self>) {}
        }

        fn run_blocking<F: std::future::Future>(future: F) -> F::Output {
            let waker = std::sync::Arc::new(Nop).into();
            let mut cx = std::task::Context::from_waker(&waker);
            let mut future = Box::pin(future);
            loop {
                match future.as_mut().poll(&mut cx) {
                    std::task::Poll::Ready(value) => return value,
                    std::task::Poll::Pending => panic!("future pending"),
                }
            }
        }

        struct SyncMock {
            get: std::sync::Arc<
                std::sync::Mutex<
                    std::collections::VecDeque<Result<erpx_client::TransportResponse, String>>,
                >,
            >,
            calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
            headers: std::sync::Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>,
        }

        impl SyncMock {
            fn new(
                get: Vec<Result<erpx_client::TransportResponse, String>>,
            ) -> Self {
                Self {
                    get: std::sync::Arc::new(std::sync::Mutex::new(get.into())),
                    calls: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                    headers: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                }
            }
        }

        impl erpx_client::Transport for SyncMock {
            fn get(
                &self,
                url: &str,
                headers: &[(String, String)],
            ) -> Result<erpx_client::TransportResponse, String> {
                if url.ends_with("/api/health") {
                    return ok(HEALTH_OK);
                }
                self.calls.lock().expect("calls").push(format!("GET {url}"));
                self.headers
                    .lock()
                    .expect("headers")
                    .push(headers.to_vec());
                self.get
                    .lock()
                    .expect("queue")
                    .pop_front()
                    .expect("canned GET response")
            }

            fn post(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<erpx_client::TransportResponse, String> {
                Err("post is not used here".into())
            }

            fn patch(
                &self,
                _url: &str,
                _headers: &[(String, String)],
                _body: &str,
            ) -> Result<erpx_client::TransportResponse, String> {
                Err("patch is not used here".into())
            }
        }

        let context_body = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"}]}}}"#;
        let inbox_mock = SyncMock::new(vec![ok(context_body)]);
        let inbox_calls = inbox_mock.calls.clone();
        let inbox =
            erpx_client::HttpInbox::new("https://acme.example.test", "acme", Vec::new(), inbox_mock);
        let finance_mock = SyncMock::new(vec![ok(r#"{"data":[]}"#)]);
        let finance_calls = finance_mock.calls.clone();
        let finance_headers = finance_mock.headers.clone();
        let finance = erpx_finance_product_ui::HttpFinancePort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            finance_mock,
        );

        let port = bootstrapped_finance_port(inbox, finance, None);

        assert_eq!(inbox_calls.lock().expect("calls").len(), 1);
        assert!(
            inbox_calls.lock().expect("calls")[0].contains("work-roles/context")
        );
        assert!(finance_calls.lock().expect("calls").is_empty());
        run_blocking(erpx_finance_product_ui::FinancePort::list_refunds(&port))
            .expect("refund page");
        assert!(
            finance_calls.lock().expect("calls")[0].contains("/finance/refunds")
        );
        let sent = finance_headers.lock().expect("headers");
        let stamp = |name: &str| {
            sent[0]
                .iter()
                .find(|(seen, _)| seen == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(stamp("x-erpx-context-company"), Some("co-acme"));
        assert_eq!(stamp("x-erpx-context-assignment"), Some("as-7"));
        assert_eq!(stamp("x-erpx-context-revision"), Some("42"));
        assert_eq!(stamp("x-erpx-context-assignment-version"), Some("3"));
    }

    #[test]
    fn saving_a_choice_updates_the_held_revision_and_the_section_order() {
        let context_body = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read","finance.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"},{"id":"finance","label":"Finance","permission":"finance.read"}]}}}"#;
        let mut http = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Mock::new(
                vec![
                    ok(PAGE),
                    ok(context_body),
                    ok(r#"{"data":{"sectionId":null,"revision":1}}"#),
                ],
                vec![ok(r#"{"data":{"sectionId":"finance","revision":2}}"#)],
            ),
        );
        let _ = http.refresh();
        let _ = http.fetch_work_context();
        let mut inbox = erpx_client::Inbox::new(http);
        inbox.fetch_preference().unwrap();
        let work = inbox.work_context().cloned().unwrap();
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), inbox.preference())),
            vec!["payroll", "finance"]
        );

        let saved = inbox.save_preference(Some("finance"), 1).unwrap();

        assert_eq!(saved.revision(), 2);
        assert_eq!(
            section_ids(&ordered_sections(Some(&work), inbox.preference())),
            vec!["finance", "payroll"]
        );
    }

    #[test]
    fn http_adapter_rows_reach_the_ui_snapshot_and_filters() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = snapshot(inbox.items());

        assert_eq!(ids(&rows), vec![1, 2]);
        assert_eq!(rows[0].title, "Approve the March payroll run");
        assert_eq!(rows[0].context, "work · payroll_run");
        assert!(!rows[0].done);
        assert_eq!(rows[1].title, "Issue invoice INV-1");
        assert!(rows[1].done);
        assert_eq!(counts(&rows), (2, 1, 1));
        assert_eq!(ids(&visible(&rows, Filter::Open, "")), vec![1]);
        assert_eq!(ids(&visible(&rows, Filter::Done, "")), vec![2]);
    }

    #[test]
    fn http_adapter_load_failure_leaves_the_ui_empty_without_sample_rows() {
        let inbox = http_inbox(vec![Err("connection refused".into())], vec![]);
        let rows = snapshot(inbox.items());

        assert!(rows.is_empty());
        assert_eq!(counts(&rows), (0, 0, 0));
        assert!(visible(&rows, Filter::All, "").is_empty());
    }

    #[test]
    fn completing_through_the_http_adapter_marks_the_ui_row_done() {
        let receipt = r#"{"data":{"id":"n-1","readAt":1710000200,"archivedAt":null}}"#;
        let mut inbox = http_inbox(vec![ok(PAGE)], vec![ok(receipt)]);

        assert_eq!(inbox.complete(1), Ok(()));

        let rows = snapshot(inbox.items());
        assert_eq!(counts(&rows), (2, 0, 2));
        assert!(rows[0].done);
        assert_eq!(ids(&visible(&rows, Filter::Open, "")), Vec::<u64>::new());
    }

    #[test]
    fn safe_link_accepts_http_https_and_same_origin_relative_links() {
        assert_eq!(safe_link("/feed"), Some("/feed"));
        assert_eq!(safe_link("/x?y=1#z"), Some("/x?y=1#z"));
        assert_eq!(
            safe_link("https://example.test/tasks/1"),
            Some("https://example.test/tasks/1")
        );
        assert_eq!(
            safe_link("http://example.test/tasks/1"),
            Some("http://example.test/tasks/1")
        );
        assert_eq!(
            safe_link("HTTPS://EXAMPLE.TEST/TASKS/1"),
            Some("HTTPS://EXAMPLE.TEST/TASKS/1")
        );
        assert_eq!(safe_link("tasks/1"), Some("tasks/1"));
        assert_eq!(safe_link("?view=all"), Some("?view=all"));
        assert_eq!(safe_link("#top"), Some("#top"));
        assert_eq!(safe_link("  /feed  "), Some("/feed"));
    }

    #[test]
    fn safe_link_rejects_unsafe_schemes_protocol_relative_and_blank_links() {
        for href in [
            "",
            "   ",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>1</b>",
            "vbscript:msgbox(1)",
            "file:///etc/passwd",
            "//evil.example/x",
            "/\\evil.example/x",
            "\\evil.example\\x",
            "https:evil.example",
            "http:///path",
            "http://?view=all",
            "java\tscript:alert(1)",
            "http://exa mple.test/x",
            "a:b",
        ] {
            assert_eq!(safe_link(href), None, "{href:?}");
        }
    }

    #[test]
    fn snapshot_carries_the_wire_href_when_present_and_none_when_null() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = snapshot(inbox.items());

        assert_eq!(rows[0].href, None);
        assert_eq!(rows[1].href.as_deref(), Some("/x"));
    }

    #[test]
    fn snapshot_drops_an_unsafe_href_and_a_safe_href_does_not_complete_the_row() {
        let page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Bad link","href":"javascript:alert(1)","createdAt":1710000000,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9"},{"id":"n-2","category":"work","message":"Good link","href":"https://example.test/tasks/2","createdAt":1710000001,"readAt":null,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-10"}],"nextCursor":null,"hasMore":false}}"#;
        let inbox = http_inbox(vec![ok(page)], vec![]);
        let rows = snapshot(inbox.items());

        assert_eq!(rows[0].href, None);
        assert!(!rows[0].done);
        assert_eq!(
            rows[1].href.as_deref(),
            Some("https://example.test/tasks/2")
        );
        assert!(!rows[1].done);
    }

    #[test]
    fn snapshot_of_sample_rows_has_no_href() {
        assert!(sample_rows().iter().all(|row| row.href.is_none()));
    }

    #[test]
    fn slug_for_host_maps_each_registered_holding_host_to_its_slug() {
        assert_eq!(slug_for_host("acme.jesadakorn.com"), Some("acme"));
        assert_eq!(slug_for_host("northstar.jesadakorn.com"), Some("northstar"));
        assert_eq!(slug_for_host("admin.jesadakorn.com"), Some("erpx"));
        assert_eq!(slug_for_host("ezze-dev.jesadakorn.com"), Some("ezze"));
    }

    #[test]
    fn slug_for_host_rejects_the_account_and_retired_console_hosts() {
        assert_eq!(slug_for_host("account-dev-erpx.jesadakorn.com"), None);
        assert_eq!(slug_for_host("console-dev-erpx.jesadakorn.com"), None);
    }

    #[test]
    fn slug_for_host_maps_loopback_hosts_to_the_local_slug() {
        assert_eq!(slug_for_host("localhost"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1"), Some("local"));
        assert_eq!(slug_for_host("::1"), Some("local"));
        assert_eq!(slug_for_host("LOCALHOST"), Some("local"));
        assert_eq!(slug_for_host("127.0.0.1:443"), Some("local"));
    }

    #[test]
    fn slug_for_host_rejects_unknown_and_empty_hosts() {
        assert_eq!(slug_for_host("example.com"), None);
        assert_eq!(slug_for_host(""), None);
        assert_eq!(slug_for_host("acme.jesadakorn.com."), None);
        assert_eq!(slug_for_host("localhost:8443"), None);
        assert_eq!(slug_for_host("[::1]"), None);
    }

    #[test]
    fn slug_for_host_ignores_host_case_and_the_default_https_port() {
        assert_eq!(slug_for_host("ACME.JESADAKORN.COM"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:443"), Some("acme"));
        assert_eq!(slug_for_host("acme.jesadakorn.com:8443"), None);
    }

    #[test]
    fn slug_from_prefers_the_env_slug_over_the_location_host() {
        assert_eq!(
            slug_from(Some("custom"), Some("acme.jesadakorn.com")),
            "custom"
        );
    }

    #[test]
    fn slug_from_derives_the_slug_from_the_host_without_an_env_slug() {
        assert_eq!(
            slug_from(None, Some("northstar.jesadakorn.com")),
            "northstar"
        );
        assert_eq!(slug_from(Some(""), Some("admin.jesadakorn.com")), "erpx");
        assert_eq!(slug_from(None, Some("localhost")), "local");
        assert_eq!(slug_from(None, Some("127.0.0.1")), "local");
    }

    #[test]
    fn slug_from_is_empty_without_an_env_slug_or_a_holding_host() {
        assert_eq!(slug_from(None, None), "");
        assert_eq!(slug_from(None, Some("account-dev-erpx.jesadakorn.com")), "");
        assert_eq!(slug_from(Some(""), None), "");
    }

    #[test]
    fn inbox_base_keeps_an_explicit_env_base() {
        assert_eq!(
            inbox_base(Some("https://gateway.example.test".to_owned())),
            "https://gateway.example.test"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn inbox_base_defaults_to_the_dev_gateway_on_native() {
        assert_eq!(inbox_base(None), "http://127.0.0.1:3100");
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn inbox_base_defaults_to_the_same_origin_on_wasm() {
        assert_eq!(inbox_base(None), "");
    }

    #[test]
    fn parse_query_seeds_filter_and_search_from_the_url() {
        assert_eq!(
            parse_query("?filter=all&q=invoice"),
            UrlQuery {
                filter: Filter::All,
                q: "invoice".to_owned(),
                task: None,
                area: None,
                tiles: false,
            }
        );
        assert_eq!(
            parse_query("?q=payroll&filter=done"),
            UrlQuery {
                filter: Filter::Done,
                q: "payroll".to_owned(),
                task: None,
                area: None,
                tiles: false,
            }
        );
        assert_eq!(
            parse_query("?filter=all&filter=done&q=one&q=two"),
            UrlQuery {
                filter: Filter::All,
                q: "one".to_owned(),
                task: None,
                area: None,
                tiles: false,
            }
        );
    }

    #[test]
    fn parse_query_reads_the_tiles_flag_only_for_value_one() {
        assert!(parse_query("?tiles=1").tiles);
        assert!(parse_query("?filter=all&tiles=1&q=x").tiles);
        assert!(!parse_query("?tiles=0").tiles);
        assert!(!parse_query("?tiles=true").tiles);
        assert!(!parse_query("?tiles").tiles);
        assert!(!parse_query("").tiles);
        assert!(parse_query("?tiles=1&tiles=0").tiles);
    }

    #[test]
    fn parse_query_falls_back_to_the_defaults_without_error() {
        for search in ["", "?", "?filter=bogus", "?other=1", "?filter=", "?q"] {
            let query = parse_query(search);
            assert_eq!(query.filter, Filter::Open, "{search:?}");
        }
        assert_eq!(parse_query("").q, "");
        assert_eq!(parse_query("?filter=ALL").filter, Filter::All);
        assert_eq!(parse_query("?filter=%20Done%20").filter, Filter::Done);
    }

    #[test]
    fn parse_query_decodes_plus_percent_and_thai_text() {
        assert_eq!(parse_query("?q=a+b%20c").q, "a b c");
        assert_eq!(parse_query("?q=%zz%2").q, "%zz%2");
        assert_eq!(
            parse_query("?q=%E0%B8%AA%E0%B8%A7%E0%B8%B1%E0%B8%AA%E0%B8%94%E0%B8%B5").q,
            "สวัสดี"
        );
    }

    #[test]
    fn build_query_omits_the_defaults_and_encodes_the_search() {
        assert_eq!(build_query(Filter::Open, "", None, None, false), "");
        assert_eq!(build_query(Filter::All, "", None, None, false), "?filter=all");
        assert_eq!(build_query(Filter::Done, "", None, None, false), "?filter=done");
        assert_eq!(build_query(Filter::Open, "x y", None, None, false), "?q=x%20y");
        assert_eq!(
            build_query(Filter::All, "a&b=c", None, None, false),
            "?filter=all&q=a%26b%3Dc"
        );
        assert_eq!(
            build_query(Filter::Open, "สวัสดี", None, None, false),
            "?q=%E0%B8%AA%E0%B8%A7%E0%B8%B1%E0%B8%AA%E0%B8%94%E0%B8%B5"
        );
        assert_eq!(build_query(Filter::Open, "", None, None, true), "?tiles=1");
        assert_eq!(
            build_query(Filter::All, "x y", None, None, true),
            "?filter=all&q=x%20y&tiles=1"
        );
    }

    #[test]
    fn built_query_parses_back_to_the_same_filter_and_search() {
        for (filter, q) in [
            (Filter::Open, ""),
            (Filter::All, "invoice"),
            (Filter::Done, "a b&c"),
            (Filter::Open, "สวัสดี"),
        ] {
            assert_eq!(
                parse_query(&build_query(filter, q, None, None, false)),
                UrlQuery {
                    filter,
                    q: q.to_owned(),
                    task: None,
                    area: None,
                    tiles: false,
                }
            );
        }
        assert_eq!(
            parse_query(&build_query(Filter::All, "invoice", None, None, true)),
            UrlQuery {
                filter: Filter::All,
                q: "invoice".to_owned(),
                task: None,
                area: None,
                tiles: true,
            }
        );
    }

    #[test]
    fn needs_replace_is_none_when_the_url_already_matches() {
        assert_eq!(needs_replace("", Filter::Open, "", None, None, false), None);
        assert_eq!(
            needs_replace("?filter=all", Filter::All, "", None, None, false),
            None
        );
        assert_eq!(
            needs_replace("?q=x%20y", Filter::Open, "x y", None, None, false),
            None
        );
        assert_eq!(
            needs_replace("?tiles=1", Filter::Open, "", None, None, true),
            None
        );
        assert_eq!(
            needs_replace("", Filter::All, "", None, None, false),
            Some("?filter=all".to_owned())
        );
        assert_eq!(
            needs_replace("?filter=open", Filter::Open, "", None, None, false),
            Some(String::new())
        );
        assert_eq!(
            needs_replace("", Filter::Open, "", None, None, true),
            Some("?tiles=1".to_owned())
        );
    }

    #[test]
    fn parse_query_reads_the_task_wire_id_first_value_only() {
        assert_eq!(parse_query("?task=n-1").task, Some("n-1".to_owned()));
        assert_eq!(
            parse_query("?filter=all&q=x&task=n-2&tiles=1").task,
            Some("n-2".to_owned())
        );
        assert_eq!(parse_query("?task=").task, None);
        assert_eq!(parse_query("?task").task, None);
        assert_eq!(parse_query("?task=%20%20").task, None);
        assert_eq!(parse_query("").task, None);
        assert_eq!(
            parse_query("?task=n-1&task=n-2").task,
            Some("n-1".to_owned())
        );
        assert_eq!(parse_query("?task=%20n-1%20").task, Some("n-1".to_owned()));
        assert_eq!(parse_query("?task=a%26b").task, Some("a&b".to_owned()));
    }

    #[test]
    fn build_query_includes_the_task_and_round_trips_it() {
        assert_eq!(
            build_query(Filter::Open, "", Some("n-1"), None, false),
            "?task=n-1"
        );
        assert_eq!(
            build_query(Filter::All, "x y", Some("n-2"), None, true),
            "?filter=all&q=x%20y&task=n-2&tiles=1"
        );
        assert_eq!(build_query(Filter::Open, "", Some(""), None, false), "");
        assert_eq!(build_query(Filter::Open, "", Some("  "), None, false), "");
        assert_eq!(
            parse_query(&build_query(Filter::Done, "payroll", Some("n-9"), None, true)),
            UrlQuery {
                filter: Filter::Done,
                q: "payroll".to_owned(),
                task: Some("n-9".to_owned()),
                area: None,
                tiles: true,
            }
        );
        assert_eq!(
            needs_replace("?task=n-1", Filter::Open, "", Some("n-1"), None, false),
            None
        );
        assert_eq!(
            needs_replace("", Filter::Open, "", Some("n-1"), None, false),
            Some("?task=n-1".to_owned())
        );
        assert_eq!(
            needs_replace("?task=n-1", Filter::Open, "", Some("n-2"), None, false),
            Some("?task=n-2".to_owned())
        );
    }

    #[test]
    fn parse_query_reads_the_area_term_first_value_only() {
        assert_eq!(parse_query("?area=payroll").area, Some("payroll".to_owned()));
        assert_eq!(
            parse_query("?filter=all&q=x&area=finance&task=n-2&tiles=1").area,
            Some("finance".to_owned())
        );
        assert_eq!(parse_query("?area=").area, None);
        assert_eq!(parse_query("?area").area, None);
        assert_eq!(parse_query("?area=%20%20").area, None);
        assert_eq!(parse_query("").area, None);
        assert_eq!(
            parse_query("?area=finance&area=payroll").area,
            Some("finance".to_owned())
        );
        assert_eq!(
            parse_query("?area=%20finance%20").area,
            Some("finance".to_owned())
        );
        assert_eq!(parse_query("?area=a%26b").area, Some("a&b".to_owned()));
    }

    #[test]
    fn build_query_includes_the_area_and_round_trips_it() {
        assert_eq!(
            build_query(Filter::Open, "", None, Some("payroll"), false),
            "?area=payroll"
        );
        assert_eq!(
            build_query(Filter::All, "x y", Some("n-2"), Some("finance"), true),
            "?filter=all&q=x%20y&task=n-2&area=finance&tiles=1"
        );
        assert_eq!(build_query(Filter::Open, "", None, Some(""), false), "");
        assert_eq!(build_query(Filter::Open, "", None, Some("  "), false), "");
        assert_eq!(
            parse_query(&build_query(
                Filter::Done,
                "payroll",
                Some("n-9"),
                Some("admin"),
                true
            )),
            UrlQuery {
                filter: Filter::Done,
                q: "payroll".to_owned(),
                task: Some("n-9".to_owned()),
                area: Some("admin".to_owned()),
                tiles: true,
            }
        );
        assert_eq!(
            needs_replace(
                "?area=admin",
                Filter::Open,
                "",
                None,
                Some("admin"),
                false
            ),
            None
        );
        assert_eq!(
            needs_replace("", Filter::Open, "", None, Some("admin"), false),
            Some("?area=admin".to_owned())
        );
        assert_eq!(
            needs_replace(
                "?area=admin",
                Filter::Open,
                "",
                None,
                Some("payroll"),
                false
            ),
            Some("?area=payroll".to_owned())
        );
    }

    #[test]
    fn query_area_mounts_the_denied_line_only_outside_the_permitted_sections() {
        let work = sections_work();
        let saved = erpx_client::Preference::new(Some("finance".to_owned()), 3);
        let denied = parse_query("?area=admin").area;
        let permitted = parse_query("?area=payroll").area;
        let garbage = parse_query("?area=garbage").area;
        let upper = parse_query("?area=FINANCE").area;
        let absent = parse_query("").area;
        let tile_work = work_context(true, &["finance.read"]);
        let tile_area = parse_query("?area=finance").area;
        let payroll_work = work_context(true, &["payroll.read"]);
        let finance_link = parse_query("?area=finance").area;
        let sections = ordered_sections(Some(&payroll_work), None);
        let tiles = area_tiles(Some(&payroll_work));

        assert_eq!(
            denied_area(denied.as_deref(), Some(&work), Some(&saved)),
            Some("admin".to_owned())
        );
        assert_eq!(
            denied_area(garbage.as_deref(), Some(&work), Some(&saved)),
            Some("garbage".to_owned())
        );
        assert_eq!(
            denied_area(upper.as_deref(), Some(&work), Some(&saved)),
            Some("FINANCE".to_owned())
        );
        assert_eq!(
            denied_area(finance_link.as_deref(), Some(&payroll_work), None),
            Some("finance".to_owned())
        );
        assert_eq!(
            visible_area(finance_link.as_deref(), Some(&payroll_work), None),
            None
        );
        assert!(!finance_active(
            visible_area(finance_link.as_deref(), Some(&payroll_work), None).as_deref(),
            &sections,
            &tiles
        ));
        assert_eq!(
            denied_area(permitted.as_deref(), Some(&work), Some(&saved)),
            None
        );
        assert_eq!(
            visible_area(permitted.as_deref(), Some(&work), Some(&saved)),
            Some("payroll".to_owned())
        );
        assert_eq!(denied_area(tile_area.as_deref(), Some(&tile_work), None), None);
        assert_eq!(
            visible_area(tile_area.as_deref(), Some(&tile_work), None),
            Some("finance".to_owned())
        );
        assert!(finance_active(
            visible_area(tile_area.as_deref(), Some(&tile_work), None).as_deref(),
            &ordered_sections(Some(&tile_work), None),
            &area_tiles(Some(&tile_work))
        ));
        assert_eq!(
            absent.clone().or_else(|| landing(Some(&work), Some(&saved))),
            Some("finance".to_owned())
        );
        assert_eq!(denied_area(absent.as_deref(), Some(&work), Some(&saved)), None);
        assert_eq!(visible_area(absent.as_deref(), Some(&work), Some(&saved)), None);
    }

    #[test]
    fn url_area_keeps_explicit_selections_and_omits_the_landing_default() {
        assert_eq!(url_area(Some("finance"), Some("finance")), None);
        assert_eq!(
            url_area(Some("payroll"), Some("finance")),
            Some("payroll".to_owned())
        );
        assert_eq!(
            url_area(Some("admin"), Some("finance")),
            Some("admin".to_owned())
        );
        assert_eq!(url_area(None, Some("finance")), None);
        assert_eq!(
            url_area(Some("finance"), None),
            Some("finance".to_owned())
        );
    }

    #[test]
    fn pick_matches_the_wire_id_exactly_not_the_local_id_or_title() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(rows[0].wire, "n-1");
        assert_eq!(rows[1].wire, "n-2");
        assert_eq!(pick(&rows, "n-2"), Some(2));
        assert_eq!(pick(&rows, "n-1"), Some(1));
        assert_eq!(pick(&rows, "2"), None);
        assert_eq!(pick(&rows, "N-2"), None);
        assert_eq!(pick(&rows, "invoice"), None);
        assert_eq!(pick(&rows, "n-"), None);
        assert_eq!(pick(&rows, ""), None);
        let sample = sample_rows();
        assert_eq!(pick(&sample, "3"), Some(3));
        assert_eq!(pick(&sample, "invoice"), None);
    }

    #[test]
    fn link_picks_a_known_wire_id_once_the_inbox_is_ready() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(link(&rows, Some("n-2"), false, false, false), Link::Pick(2));
        assert_eq!(link(&rows, Some("n-1"), false, false, false), Link::Pick(1));
        assert_eq!(link(&rows, None, false, false, false), Link::Wait);
    }

    #[test]
    fn link_unknown_or_denied_wire_id_is_gone_and_keeps_only_own_rows() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(
            link(&rows, Some("n-foreign"), false, false, false),
            Link::Gone("n-foreign".to_owned())
        );
        assert_eq!(
            link(&rows, Some("n-99"), false, false, false),
            Link::Gone("n-99".to_owned())
        );
        assert_eq!(ids(&rows), vec![1, 2]);
        assert_eq!(ids(&visible(&rows, Filter::Open, "")), vec![1]);
        assert_eq!(rows.first().map(|row| row.id), Some(1));
        assert!(!TASK_GONE_TEXT.contains("n-foreign"));
    }

    #[test]
    fn link_picks_a_loaded_row_while_more_pages_remain() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(link(&rows, Some("n-2"), false, false, true), Link::Pick(2));
        assert_eq!(link(&rows, Some("n-99"), false, false, true), Link::Continue);
        assert_eq!(
            link(&rows, Some("n-99"), false, false, false),
            Link::Gone("n-99".to_owned())
        );
    }

    #[test]
    fn link_waits_while_expired_or_failed_even_when_found_or_more_remain() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(link(&rows, Some("n-2"), true, false, false), Link::Wait);
        assert_eq!(link(&rows, Some("n-2"), false, true, false), Link::Wait);
        assert_eq!(link(&rows, Some("n-2"), true, false, true), Link::Wait);
        assert_eq!(link(&rows, Some("n-99"), false, true, true), Link::Wait);
        assert_eq!(link(&rows, Some("n-2"), false, false, false), Link::Pick(2));
    }

    #[test]
    fn link_continuation_loads_pages_until_the_linked_row_appears() {
        let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
        let second = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
        let mut inbox = http_inbox(vec![ok(first), ok(second)], vec![]);

        assert!(inbox.has_more());
        let rows = wire_rows(&inbox, &[]);
        assert_eq!(
            link(&rows, Some("n-3"), false, false, inbox.has_more()),
            Link::Continue
        );
        assert_eq!(inbox.load_more(), Ok(1));

        let rows = wire_rows(&inbox, &[]);
        assert_eq!(
            link(&rows, Some("n-3"), false, false, inbox.has_more()),
            Link::Pick(3)
        );
    }

    #[test]
    fn link_load_failure_waits_for_recovery_without_substituting() {
        let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
        let mut inbox = http_inbox(vec![ok(first), Err("connection refused".into())], vec![]);

        assert!(inbox.has_more());
        assert!(inbox.load_more().is_err());

        let rows = wire_rows(&inbox, &[]);
        assert_eq!(ids(&rows), vec![1, 2]);
        assert_eq!(
            link(&rows, Some("n-3"), false, true, inbox.has_more()),
            Link::Wait
        );
        assert_eq!(
            link(&rows, Some("n-1"), false, true, inbox.has_more()),
            Link::Wait
        );
    }

    #[test]
    fn link_stamp_binds_a_valid_context_and_rejects_a_foreign_one() {
        let work = work_context(true, &[]);
        let foreign = work_context(true, &[]).with_company(
            Some("co-other".to_owned()),
            Some("other".to_owned()),
            None,
        );
        let bound = stamp_of(Some(&work));

        assert!(bound.is_some());
        assert_eq!(stamp_of(Some(&work_context(false, &[]))), None);
        assert!(!link_stale(bound.as_ref(), stamp_of(Some(&work)).as_ref()));
        assert!(link_stale(
            bound.as_ref(),
            stamp_of(Some(&foreign)).as_ref()
        ));
        assert!(!link_stale(bound.as_ref(), None));
        assert!(!link_stale(None, bound.as_ref()));
    }

    #[test]
    fn link_continuation_budget_is_bounded() {
        assert!(!link_exhausted(LINK_PAGE_LIMIT - 1));
        assert!(link_exhausted(LINK_PAGE_LIMIT));
        assert!(link_exhausted(LINK_PAGE_LIMIT + 5));
        assert!(!LINK_DEEP_TEXT.contains("n-"));
    }

    #[test]
    fn task_param_reflects_selection_and_preserves_a_pending_want() {
        let inbox = http_inbox(vec![ok(PAGE)], vec![]);
        let rows = wire_rows(&inbox, &[]);

        assert_eq!(task_param(&rows, Some(2), None), Some("n-2".to_owned()));
        assert_eq!(task_param(&rows, Some(1), None), Some("n-1".to_owned()));
        assert_eq!(task_param(&rows, None, Some("n-2")), Some("n-2".to_owned()));
        assert_eq!(task_param(&rows, None, None), None);
        assert_eq!(
            task_param(&rows, Some(99), Some("n-1")),
            Some("n-1".to_owned())
        );
        assert_eq!(
            build_query(
                Filter::Open,
                "",
                task_param(&rows, None, Some("n-2")).as_deref(),
                None,
                false
            ),
            "?task=n-2"
        );
    }

    #[test]
    fn expired_refresh_keeps_the_snapshot_and_restores_the_pick() {
        let mut inbox = http_inbox(
            vec![
                ok(PAGE),
                Ok(erpx_client::TransportResponse {
                    status: 401,
                    body: r#"{"error":{"code":"SESSION_EXPIRED","message":"sign in"}}"#.to_owned(),
                }),
                ok(PAGE),
            ],
            vec![],
        );
        let before = wire_rows(&inbox, &[]);
        assert_eq!(pick(&before, "n-2"), Some(2));

        assert!(inbox.refresh().is_err());
        assert!(inbox.session_expired());

        let stale = wire_rows(&inbox, &[]);
        assert_eq!(ids(&stale), vec![1, 2]);
        assert_eq!(link(&stale, Some("n-2"), true, false, false), Link::Wait);
        assert_eq!(
            task_param(&stale, None, Some("n-2")),
            Some("n-2".to_owned())
        );

        assert_eq!(inbox.refresh(), Ok(()));
        assert!(!inbox.session_expired());

        let restored = wire_rows(&inbox, &[]);
        assert_eq!(
            link(&restored, Some("n-2"), false, false, false),
            Link::Pick(2)
        );
        assert_eq!(task_param(&restored, Some(2), None), Some("n-2".to_owned()));
    }

    #[test]
    fn meta_line_labels_loaded_counts_while_more_pages_exist() {
        assert_eq!(
            meta_line(3, 1, 4, true),
            "3 open · 1 read · 4 loaded, more available"
        );
        assert_eq!(meta_line(3, 1, 4, false), "3 open · 1 read");
    }

    #[test]
    fn partial_caption_and_progress_line_do_not_claim_totals() {
        assert_eq!(partial_caption(25, true), "25% of loaded");
        assert_eq!(partial_caption(25, false), "25% read");
        assert_eq!(progress_line(1, 4, 25, true), "1 of 4 loaded read (25%).");
        assert_eq!(progress_line(1, 4, 25, false), "1 of 4 tasks read (25%).");
    }

    #[test]
    fn read_state_labels_do_not_claim_completion() {
        for line in [
            meta_line(3, 1, 4, true),
            meta_line(3, 1, 4, false),
            partial_caption(25, true),
            partial_caption(25, false),
            progress_line(1, 4, 25, true),
            progress_line(1, 4, 25, false),
        ] {
            assert!(!line.contains("complete"), "{line}");
            assert!(!line.contains("completed"), "{line}");
        }
    }

    #[test]
    fn commit_input_keeps_the_committed_query_while_composing() {
        assert_eq!(commit_input("old", true, "สวัสดี"), "old");
        assert_eq!(commit_input("old", false, "new"), "new");
        assert_eq!(commit_input("old", false, ""), "");
    }

    #[test]
    fn commit_composed_applies_the_pending_text_on_composition_end() {
        assert_eq!(commit_composed("old", Some("สวัสดี")), "สวัสดี");
        assert_eq!(commit_composed("old", Some("")), "");
        assert_eq!(commit_composed("old", None), "old");
    }

    #[test]
    fn http_load_more_through_the_port_reaches_the_ui_snapshot() {
        let first = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"One","readAt":null,"archivedAt":null,"sourceType":"work"},{"id":"n-2","category":"work","message":"Two","readAt":1710000100,"archivedAt":null,"sourceType":"work"}],"nextCursor":"cur-2","hasMore":true}}"#;
        let second = r#"{"data":{"items":[{"id":"n-3","category":"work","message":"Three","readAt":null,"archivedAt":null,"sourceType":"work"}],"nextCursor":null,"hasMore":false}}"#;
        let mut inbox = http_inbox(vec![ok(first), ok(second)], vec![]);

        assert!(inbox.has_more());
        assert_eq!(inbox.counts().total_known, None);
        assert_eq!(inbox.load_more(), Ok(1));

        let rows = snapshot(inbox.items());
        assert_eq!(ids(&rows), vec![1, 2, 3]);
        assert_eq!(rows[2].title, "Three");
        assert!(!inbox.has_more());
        assert_eq!(inbox.counts().loaded, 3);
        assert_eq!(inbox.counts().total_known, Some(3));
        assert_eq!(inbox.load_more(), Ok(0));
    }

    #[test]
    fn last_checked_line_formats_utc_and_hides_none() {
        assert_eq!(last_checked_line(None), None);
        assert_eq!(
            last_checked_line(Some(0)).as_deref(),
            Some("Last checked 1970-01-01 00:00:00 UTC")
        );
        assert_eq!(
            last_checked_line(Some(1710000000000)).as_deref(),
            Some("Last checked 2024-03-09 16:00:00 UTC")
        );
        assert_eq!(
            last_checked_line(Some(1710000001999)).as_deref(),
            Some("Last checked 2024-03-09 16:00:01 UTC")
        );
    }

    #[test]
    fn confirmed_selector_persists_only_a_valid_exact_company() {
        let work = work_context(true, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            None,
        );

        assert_eq!(
            confirmed_selector(Some(&work), false, 1700000000000).as_deref(),
            Some("co-acme")
        );
        assert_eq!(confirmed_selector(Some(&work), true, 1700000000000), None);
        assert_eq!(confirmed_selector(Some(&work), false, 1893456000000), None);
        assert_eq!(confirmed_selector(None, false, 1700000000000), None);
    }

    #[test]
    fn confirmed_selector_rejects_invalid_missing_or_unverified_company() {
        let invalid = work_context(false, &[]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            None,
        );
        let slug_only = work_context(true, &[]).with_company(
            None,
            Some("acme".to_owned()),
            Some("Acme Corporation".to_owned()),
        );
        let padded = work_context(true, &[]).with_company(
            Some(" co-acme".to_owned()),
            None,
            None,
        );

        for work in [&invalid, &slug_only, &padded] {
            assert_eq!(confirmed_selector(Some(work), false, 1700000000000), None);
        }
        assert!(valid_company_selector("co-acme"));
        assert!(!valid_company_selector(""));
        assert!(!valid_company_selector("co-acme "));
        assert!(!valid_company_selector(&"a".repeat(201)));
        assert!(!valid_company_selector("café"));
    }

    #[test]
    fn confirmed_selector_uses_wire_milliseconds_for_expiry() {
        let valid_wire = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            None,
            None,
            None,
            Some(1893456000000),
        )
        .with_company(Some("co-acme".to_owned()), None, None);
        let expired_wire = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            None,
            None,
            None,
            Some(1700000000000),
        )
        .with_company(Some("co-acme".to_owned()), None, None);
        let no_expiry = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            None,
            None,
            None,
            None,
        )
        .with_company(Some("co-acme".to_owned()), None, None);
        let zero_expiry = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            None,
            None,
            None,
            Some(0),
        )
        .with_company(Some("co-acme".to_owned()), None, None);

        assert_eq!(
            confirmed_selector(Some(&valid_wire), false, 1700000000000).as_deref(),
            Some("co-acme")
        );
        assert_eq!(confirmed_selector(Some(&valid_wire), false, 1893456000000), None);
        assert_eq!(confirmed_selector(Some(&expired_wire), false, 1700000000000), None);
        assert_eq!(confirmed_selector(Some(&expired_wire), false, 1700000000001), None);
        assert_eq!(confirmed_selector(Some(&valid_wire), false, 0), None);
        assert_eq!(confirmed_selector(Some(&no_expiry), false, 1700000000000), None);
        assert_eq!(confirmed_selector(Some(&zero_expiry), false, 1700000000000), None);
    }

    #[test]
    fn selector_next_clears_on_expiry_denial_and_switch() {
        let work = work_context(true, &["finance.read"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            None,
        );
        let next = selector_next(Some(&work), false, false, 1700000000000)
            .expect("live confirmed company must select");
        assert_eq!(next.company, "co-acme");
        assert_eq!(next.expires_at, 1893456000000);
        assert_eq!(
            confirmed_live(&next, 1700000000000).as_deref(),
            Some("co-acme")
        );
        assert_eq!(confirmed_live(&next, 1893456000000), None);
        assert_eq!(confirmed_live(&next, 0), None);
        assert_eq!(selector_next(Some(&work), true, false, 1700000000000), None);
        assert_eq!(selector_next(Some(&work), false, true, 1700000000000), None);
        assert_eq!(selector_next(None, false, false, 1700000000000), None);
        let stale = Confirmed {
            company: "co-acme ".to_owned(),
            expires_at: 1893456000000,
        };
        assert_eq!(confirmed_live(&stale, 1700000000000), None);
        let switched = work_context(true, &["finance.read"]).with_company(
            Some("co-northstar".to_owned()),
            Some("northstar".to_owned()),
            None,
        );
        let next = selector_next(Some(&switched), false, false, 1700000000000)
            .expect("switched confirmed company must select");
        assert_eq!(
            confirmed_live(&next, 1700000000000).as_deref(),
            Some("co-northstar")
        );
    }

    #[test]
    fn shell_ports_rebuild_when_confirmed_company_changes() {
        let work = work_context(true, &["manufacturing.bom"]).with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            None,
        );
        let confirmed = selector_next(Some(&work), false, false, 1700000000000)
            .and_then(|next| confirmed_live(&next, 1700000000000));
        assert_eq!(confirmed.as_deref(), Some("co-acme"));
        let mut bound = None::<String>;
        let mut port = live_manufacturing_port(None);
        assert!(ports_stale(bound.as_deref(), confirmed.as_deref()));
        bound.clone_from(&confirmed);
        port = live_manufacturing_port(None);
        let held = port.clone();
        assert!(!ports_stale(bound.as_deref(), confirmed.as_deref()));
        assert!(port == held);
        let switched_work = work_context(true, &["manufacturing.bom"]).with_company(
            Some("co-northstar".to_owned()),
            Some("northstar".to_owned()),
            None,
        );
        let switched = selector_next(Some(&switched_work), false, false, 1700000000000)
            .and_then(|next| confirmed_live(&next, 1700000000000));
        assert_eq!(switched.as_deref(), Some("co-northstar"));
        assert!(ports_stale(bound.as_deref(), switched.as_deref()));
        let rebuilt = live_manufacturing_port(None);
        assert!(port != rebuilt);
        let old_context =
            erpx_client::Context::new("co-acme", "as-7", 42, 3, None, None).expect("held");
        assert_eq!(
            held_for_selector(Some(old_context.clone()), switched.as_deref()),
            None
        );
        assert!(live_finance_port(Some(old_context.clone())) != live_finance_port(None));
        assert!(live_sales_port(Some(old_context.clone())) != live_sales_port(None));
        assert!(live_people_port(Some(old_context.clone())) != live_people_port(None));
    }

    #[test]
    fn two_windows_bootstrap_with_their_own_selector_and_stamps() {
        let context_a = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"}]}}}"#;
        let context_b = context_a
            .replace("co-acme", "co-beacon")
            .replace("\"acme\"", "\"beacon\"")
            .replace("as-7", "as-9")
            .replace("\"revision\":42", "\"revision\":43")
            .replace("\"version\":3", "\"version\":5")
            .replace("\"assignmentVersion\":3", "\"assignmentVersion\":5");
        let mock_a = Mock::new(vec![ok(context_a), ok(PAGE)], vec![]);
        let headers_a = mock_a.headers.clone();
        let mut window_a = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            vec![("cookie".to_owned(), "erpx_company_h001=co-beacon".to_owned())],
            mock_a,
        )
        .with_requested_company(Some("co-acme".to_owned()));
        let mock_b = Mock::new(vec![ok(&context_b), ok(PAGE)], vec![]);
        let headers_b = mock_b.headers.clone();
        let mut window_b = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            vec![("cookie".to_owned(), "erpx_company_h001=co-acme".to_owned())],
            mock_b,
        )
        .with_requested_company(Some("co-beacon".to_owned()));

        window_a.bootstrap().unwrap();
        window_b.bootstrap().unwrap();
        let stamp_b = stamp_of(window_b.work_context());
        window_b.refresh().unwrap();
        window_a.refresh().unwrap();

        assert_eq!(stamp_of(window_b.work_context()), stamp_b);
        let sent_a = headers_a.borrow();
        assert_eq!(
            sent_a[0]
                .iter()
                .find(|(name, _)| name == "x-erpx-requested-company")
                .map(|(_, value)| value.as_str()),
            Some("co-acme")
        );
        assert!(
            !sent_a[0]
                .iter()
                .any(|(name, _)| name == "x-erpx-context-company")
        );
        assert_eq!(
            sent_a[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-company")
                .map(|(_, value)| value.as_str()),
            Some("co-acme")
        );
        drop(sent_a);
        let sent_b = headers_b.borrow();
        assert_eq!(
            sent_b[0]
                .iter()
                .find(|(name, _)| name == "x-erpx-requested-company")
                .map(|(_, value)| value.as_str()),
            Some("co-beacon")
        );
        assert!(
            !sent_b[0]
                .iter()
                .any(|(name, _)| name == "x-erpx-context-company")
        );
        assert_eq!(
            sent_b[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-company")
                .map(|(_, value)| value.as_str()),
            Some("co-beacon")
        );
        assert_eq!(
            sent_b[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-assignment")
                .map(|(_, value)| value.as_str()),
            Some("as-9")
        );
        assert_eq!(
            sent_b[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-revision")
                .map(|(_, value)| value.as_str()),
            Some("43")
        );
        assert_eq!(
            sent_b[1]
                .iter()
                .find(|(name, _)| name == "x-erpx-context-assignment-version")
                .map(|(_, value)| value.as_str()),
            Some("5")
        );
        drop(sent_b);
        assert_eq!(
            stamp_of(window_a.work_context()).map(|stamp| stamp.0),
            Some(Some("co-acme".to_owned()))
        );
        assert_eq!(
            stamp_b.map(|stamp| stamp.0),
            Some(Some("co-beacon".to_owned()))
        );
        assert_eq!(
            held_context(window_b.context().cloned())
                .map(|context| context.company().to_owned()),
            Some("co-beacon".to_owned())
        );
    }

    #[test]
    fn held_context_wins_over_the_stored_selector() {
        let held =
            erpx_client::Context::new("co-beacon", "as-9", 43, 5, None, None).expect("held context");

        assert_eq!(held_context(Some(held.clone())), Some(held.clone()));
        assert_eq!(
            with_selector_header(Vec::new(), Some(&held), Some("co-acme".to_owned())),
            vec![("x-erpx-requested-company".to_owned(), "co-beacon".to_owned())]
        );
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("co-beacon".to_owned())),
            vec![("x-erpx-requested-company".to_owned(), "co-beacon".to_owned())]
        );
    }

    #[test]
    fn no_held_state_sends_no_selector_header_so_the_cookie_is_the_fallback() {
        assert_eq!(
            with_selector_header(Vec::new(), None, None),
            Vec::<(String, String)>::new()
        );
        assert_eq!(held_for_selector(None, Some("co-beacon")), None);
    }

    #[test]
    fn held_for_selector_drops_a_switch_that_is_not_this_windows() {
        let held_b =
            erpx_client::Context::new("co-beacon", "as-9", 43, 5, None, None).expect("held context");
        let before = held_b.clone();

        assert_eq!(
            held_for_selector(Some(held_b.clone()), Some("co-beacon")),
            Some(held_b.clone())
        );
        assert_eq!(
            held_for_selector(Some(held_b.clone()), Some("co-acme")),
            None
        );
        assert_eq!(held_b, before);
        assert_eq!(held_b.company(), "co-beacon");
    }

    #[test]
    fn expired_work_context_never_reaches_visible_state() {
        let expired = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(1700000000000),
        )
        .with_sections(vec![erpx_client::Section::new(
            "finance",
            "Finance",
            Some("finance.read".to_owned()),
        )])
        .with_company(Some("co-acme".to_owned()), None, None);
        let no_expiry = erpx_client::WorkContext::new(
            true,
            vec!["finance.read".to_owned()],
            Vec::new(),
            None,
            None,
            None,
            None,
        )
        .with_sections(vec![erpx_client::Section::new(
            "finance",
            "Finance",
            Some("finance.read".to_owned()),
        )]);

        assert!(visible_sections(Some(&expired)).is_empty());
        assert!(area_tiles(Some(&expired)).is_empty());
        assert!(nav_items(Some(&expired), None).is_empty());
        assert_eq!(workspace_label(Some(&expired)), None);
        assert!(needs_recovery(Some(&expired)));
        assert!(visible_sections(Some(&no_expiry)).is_empty());
        assert!(area_tiles(Some(&no_expiry)).is_empty());
        assert!(needs_recovery(Some(&no_expiry)));
        assert!(denied_area(Some("finance"), Some(&expired), None).is_none());
    }

    #[test]
    fn expiry_message_detection_covers_session_expired_and_401_only() {
        assert!(is_expiry_message("http 401 SESSION_EXPIRED: sign in"));
        assert!(is_expiry_message("http 401 UNAUTHORIZED: no session"));
        assert!(!is_expiry_message("transport: connection refused"));
        assert!(!is_expiry_message(
            "http 403 ORIGIN_FORBIDDEN: Use the application origin."
        ));
        assert!(!is_expiry_message("http 500 INTERNAL: boom"));
    }

    #[test]
    fn auth_failure_preserves_validation_errors() {
        assert_eq!(
            auth_failure_message("http 422 VALIDATION_FAILED: pick a permitted start page"),
            None
        );
        assert_eq!(
            auth_failure_message("http 401 SESSION_EXPIRED: sign in"),
            Some(SIGN_IN_TEXT.to_owned())
        );
        assert_eq!(
            preserved_error(Some("http 422 VALIDATION_FAILED: bad choice")),
            Some("http 422 VALIDATION_FAILED: bad choice".to_owned())
        );
        assert_eq!(
            preserved_error(Some("http 409 WORK_CONTEXT_CHANGED: changed")),
            Some("http 409 WORK_CONTEXT_CHANGED: changed".to_owned())
        );
        assert_eq!(
            preserved_error(Some("http 401 UNAUTHENTICATED: sign in")),
            None
        );
        assert_eq!(preserved_error(None), None);
    }

    #[test]
    fn context_conflict_detection_covers_stale_stamp_codes_only() {
        assert!(is_context_conflict_message(
            "http 409 WORK_CONTEXT_CHANGED: changed"
        ));
        assert!(is_context_conflict_message(
            "http 409 COMPANY_REQUIRED: choose"
        ));
        assert!(is_context_conflict_message(
            "writes blocked: work context changed (WORK_CONTEXT_CHANGED): reload"
        ));
        assert!(!is_context_conflict_message(
            "http 409 REVISION_CONFLICT: stale revision"
        ));
        assert!(!is_context_conflict_message(
            "http 401 SESSION_EXPIRED: sign in"
        ));
    }

    #[test]
    fn denial_detection_covers_identity_and_context_denials_only() {
        assert!(is_denial_message(
            "http 401 UNAUTHENTICATED: Sign in to continue."
        ));
        assert!(is_denial_message("http 401 SESSION_EXPIRED: sign in"));
        assert!(is_denial_message("http 403 SESSION_EXPIRED: sign in"));
        assert!(is_denial_message("http 403 FORBIDDEN: no membership"));
        assert!(is_denial_message(
            "http 403 ORIGIN_FORBIDDEN: Use the application origin."
        ));
        assert!(is_denial_message("http 409 WORK_CONTEXT_CHANGED: changed"));
        assert!(is_denial_message("http 409 COMPANY_REQUIRED: choose"));
        assert!(!is_denial_message(
            "http 409 WORKSPACE_PREFERENCE_CHANGED: stale"
        ));
        assert!(!is_denial_message("http 409 REVISION_CONFLICT: stale"));
        assert!(!is_denial_message("http 500 INTERNAL: boom"));
        assert!(!is_denial_message("transport: connection refused"));
    }

    #[test]
    fn snapshot_with_pending_marks_only_the_pending_row() {
        let mut inbox = http_inbox(vec![ok(PAGE)], vec![Err("connection refused".into())]);
        assert_eq!(
            inbox.complete(1),
            Err("transport: connection refused".to_string())
        );

        let rows = snapshot_with_pending(inbox.items(), &inbox.pending_completions());

        assert!(rows[0].pending);
        assert!(!rows[0].done);
        assert!(!rows[1].pending);
    }

    #[test]
    fn drawer_targets_for_pending_swaps_complete_for_retry() {
        assert_eq!(
            drawer_targets_for(false, true),
            vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID, DRAWER_RETRY_ID]
        );
        assert_eq!(
            drawer_targets_for(true, true),
            vec![DRAWER_CLOSE_ID, DRAWER_CANCEL_ID]
        );
        assert_eq!(drawer_targets_for(false, false), drawer_targets(false));
        assert_eq!(retry_id(7), "fx-retry-7");
    }

    #[test]
    fn http_401_on_load_sets_wrapper_expiry_without_rows_or_last_checked() {
        let mut http = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            Mock::new(
                vec![Ok(erpx_client::TransportResponse {
                    status: 401,
                    body: r#"{"error":{"code":"SESSION_EXPIRED","message":"sign in"}}"#.to_owned(),
                })],
                vec![],
            ),
        );
        assert_eq!(
            http.refresh(),
            Err(erpx_client::HttpError::SessionExpired {
                status: 401,
                code: "SESSION_EXPIRED".into(),
                message: "sign in".into(),
            })
        );
        let inbox = erpx_client::Inbox::new(http);

        assert!(inbox.session_expired());
        assert_eq!(inbox.last_checked(), None);
        assert!(snapshot(inbox.items()).is_empty());
    }

    #[test]
    fn refresh_through_the_wrapper_flushes_a_pending_completion() {
        let read_page = r#"{"data":{"items":[{"id":"n-1","category":"work","message":"Approve the March payroll run","href":null,"createdAt":1710000000,"readAt":1710000200,"archivedAt":null,"sourceType":"payroll_run","sourceId":"pr-9","source":null},{"id":"n-2","category":"finance","message":"Issue invoice INV-1","href":"/x","createdAt":1710000001,"readAt":1710000100,"archivedAt":null,"sourceType":"invoice","sourceId":"inv-1","source":null}],"nextCursor":null,"hasMore":false}}"#;
        let receipt = r#"{"data":{"id":"n-1","readAt":1710000200,"archivedAt":null}}"#;
        let mut inbox = http_inbox(
            vec![ok(PAGE), ok(read_page)],
            vec![Err("connection refused".into()), ok(receipt)],
        );
        assert!(inbox.last_checked().is_some());
        assert!(inbox.complete(1).is_err());
        assert_eq!(inbox.pending_completions(), vec![1]);

        assert_eq!(inbox.refresh(), Ok(()));

        let rows = snapshot(inbox.items());
        assert!(rows[0].done);
        assert!(inbox.pending_completions().is_empty());
        assert!(inbox.last_checked().is_some());
    }

    #[test]
    fn wrapper_last_checked_survives_a_failed_refresh() {
        let mut inbox = http_inbox(vec![ok(PAGE), Err("connection refused".into())], vec![]);
        let checked = inbox.last_checked();
        assert!(checked.is_some());

        assert_eq!(
            inbox.refresh(),
            Err("transport: connection refused".to_string())
        );

        assert_eq!(inbox.last_checked(), checked);
        assert_eq!(snapshot(inbox.items()).len(), 2);
    }

    #[test]
    fn context_from_env_builds_the_complete_context() {
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("3".to_owned()),
                Some("bangkok".to_owned()),
                Some("payroll".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                42,
                3,
                Some("bangkok".to_owned()),
                Some("payroll".to_owned()),
            )
        );
    }

    #[test]
    fn context_from_env_is_none_when_a_required_part_is_missing() {
        assert_eq!(
            context_from_env(
                None,
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("3".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                None,
                Some("42".to_owned()),
                Some("3".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                None,
                Some("3".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                None,
                None,
                None,
            ),
            None
        );
    }

    #[test]
    fn context_from_env_rejects_invalid_values_and_keeps_slugs_optional() {
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("soon".to_owned()),
                Some("3".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("0".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("-1".to_owned()),
                Some("3".to_owned()),
                None,
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("3".to_owned()),
                Some("Bangkok".to_owned()),
                None,
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("3".to_owned()),
                None,
                Some(String::new()),
            ),
            None
        );
        assert_eq!(
            context_from_env(
                Some("co-acme".to_owned()),
                Some("as-7".to_owned()),
                Some("42".to_owned()),
                Some("3".to_owned()),
                None,
                None,
            ),
            erpx_client::Context::new("co-acme", "as-7", 42, 3, None, None)
        );
    }

    fn file_with(base: Option<&str>, slug: Option<&str>, anchor: Option<&str>) -> ClientFile {
        ClientFile {
            base: base.map(str::to_owned),
            slug: slug.map(str::to_owned),
            anchor: anchor.map(str::to_owned),
            fingerprint: None,
            account_anchor: None,
            account_fingerprint: None,
        }
    }

    #[test]
    fn build_config_holds_validated_fields_and_compiled_versions() {
        let config = build_config(
            "https://acme.example.test/",
            "acme",
            "https://acme.example.test:443",
            None,
            1,
            1,
        )
        .unwrap();

        assert_eq!(config.base, "https://acme.example.test");
        assert_eq!(config.slug, "acme");
        assert_eq!(config.anchor, "https://acme.example.test");
        assert_eq!(config.api_min, erpx_client::CLIENT_MIN_API_VERSION);
        assert_eq!(config.api_max, erpx_client::CLIENT_MAX_API_VERSION);
        #[cfg(not(target_arch = "wasm32"))]
        assert_eq!(config.kind, Kind::Native);
        #[cfg(target_arch = "wasm32")]
        assert_eq!(config.kind, Kind::Browser);
    }

    #[test]
    fn account_pin_scopes_holding_pin_to_its_authority() {
        let pin = "AB".repeat(32);
        assert_eq!(
            account_pin(
                "https://acme.example.test",
                "https://acme.example.test",
                Some(&pin),
                None,
                None
            ),
            Ok(Some(pin.clone()))
        );
        assert!(
            account_pin(
                "https://account.example.test",
                "https://acme.example.test",
                Some(&pin),
                None,
                None
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://acme.example.test:8443",
                "https://acme.example.test",
                Some(&pin),
                None,
                None
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://acme.example.test",
                "https://acme.example.test:8443",
                Some(&pin),
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn account_pin_uses_explicit_account_trust_only_for_its_authority() {
        let holding = "AB".repeat(32);
        let account = "CD".repeat(32);
        assert_eq!(
            account_pin(
                "https://account.example.test",
                "https://acme.example.test",
                Some(&holding),
                Some("https://account.example.test"),
                Some(&account)
            ),
            Ok(Some(account.clone()))
        );
        assert!(
            account_pin(
                "https://other.example.test",
                "https://acme.example.test",
                Some(&holding),
                Some("https://account.example.test"),
                Some(&account)
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://account.example.test",
                "https://acme.example.test",
                Some(&holding),
                None,
                Some(&account)
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://account.example.test",
                "https://acme.example.test",
                Some(&holding),
                Some("https://account.example.test"),
                Some("zz")
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://other.example.test",
                "https://acme.example.test",
                None,
                Some("https://account.example.test"),
                None
            )
            .is_err()
        );
    }

    #[test]
    fn account_pin_fails_closed_without_required_trust() {
        assert_eq!(
            account_pin(
                "https://account.example.test",
                "https://acme.example.test",
                None,
                None,
                None
            ),
            Ok(None)
        );
        assert_eq!(
            account_pin(
                "http://127.0.0.1:3101",
                "http://127.0.0.1:3100",
                None,
                None,
                None
            ),
            Ok(None)
        );
        assert!(
            account_pin(
                "http://account.example.test",
                "https://acme.example.test",
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            account_pin(
                "https://user@account.example.test",
                "https://acme.example.test",
                None,
                None,
                None
            )
            .is_err()
        );
        assert!(
            account_pin(
                "ftp://account.example.test",
                "https://acme.example.test",
                None,
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn account_pin_config_file_fields_stay_independent() {
        let pin = "CD".repeat(32);
        let text = format!(
            "{{\"version\":1,\"accountTrustAnchor\":\"https://account.example.test\",\"accountTrustAnchorFingerprint\":\"{pin}\"}}"
        );
        let file = parse_client_file(&text).unwrap();
        assert_eq!(
            file.account_anchor.as_deref(),
            Some("https://account.example.test")
        );
        assert_eq!(file.account_fingerprint.as_deref(), Some(pin.as_str()));
        assert_eq!(
            account_trust(
                file.account_anchor.as_deref(),
                file.account_fingerprint.as_deref()
            ),
            Ok((
                Some("https://account.example.test".to_owned()),
                Some(pin.clone())
            ))
        );
        assert!(account_trust(None, Some(&pin)).is_err());
    }

    #[test]
    fn build_config_rejects_invalid_base_urls() {
        for base in [
            "https://user@acme.example.test",
            "https://acme.example.test?x=1",
            "https://acme.example.test#frag",
            "ftp://acme.example.test",
            "acme.example.test",
            "https://",
            "https://acme.example.test:99999",
            "https://acme.example.test:port",
        ] {
            assert!(
                build_config(base, "acme", "https://acme.example.test", None, 1, 1).is_err(),
                "{base}"
            );
        }
    }

    #[test]
    fn build_config_rejects_empty_slug_anchor_mismatch_and_fingerprint() {
        assert!(
            build_config(
                "https://acme.example.test",
                "",
                "https://acme.example.test",
                None,
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "https://acme.example.test",
                "a cme",
                "https://acme.example.test",
                None,
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "https://acme.example.test",
                "acme",
                "https://other.example.test",
                None,
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "https://acme.example.test",
                "acme",
                "https://acme.example.test/path",
                None,
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "http://127.0.0.1:3100",
                "acme",
                "https://acme.example.test",
                None,
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "https://acme.example.test",
                "acme",
                "https://acme.example.test",
                Some("ab12"),
                1,
                1
            )
            .is_err()
        );
        assert!(
            build_config(
                "https://acme.example.test",
                "acme",
                "https://acme.example.test",
                None,
                2,
                1
            )
            .is_err()
        );
    }

    #[test]
    fn build_config_accepts_same_origin_empty_base_with_location_anchor() {
        let config = build_config("", "acme", "https://acme.jesadakorn.com", None, 1, 1).unwrap();

        assert_eq!(config.base, "");
        assert_eq!(config.anchor, "https://acme.jesadakorn.com");
    }

    #[test]
    fn resolve_config_prefers_env_over_file_per_field() {
        let config = resolve_config(
            Some("https://env.example.test".to_owned()),
            Some("envslug".to_owned()),
            Some(file_with(
                Some("https://file.example.test"),
                Some("fileslug"),
                Some("https://env.example.test"),
            )),
            None,
            None,
        )
        .unwrap();
        assert_eq!(config.base, "https://env.example.test");
        assert_eq!(config.slug, "envslug");
        assert_eq!(config.anchor, "https://env.example.test");

        let config = resolve_config(
            None,
            None,
            Some(file_with(
                Some("https://file.example.test"),
                Some("fileslug"),
                None,
            )),
            None,
            None,
        )
        .unwrap();
        assert_eq!(config.base, "https://file.example.test");
        assert_eq!(config.slug, "fileslug");
        assert_eq!(config.anchor, "https://file.example.test");

        assert!(
            resolve_config(
                Some("https://env.example.test".to_owned()),
                None,
                Some(file_with(None, None, Some("https://file.example.test"),)),
                None,
                None,
            )
            .is_err()
        );
    }

    #[cfg(target_arch = "wasm32")]
    #[test]
    fn resolve_config_uses_host_slug_and_location_origin_without_env_or_file() {
        let config = resolve_config(
            None,
            None,
            None,
            Some("acme.jesadakorn.com".to_owned()),
            Some("https://acme.jesadakorn.com".to_owned()),
        )
        .unwrap();

        assert_eq!(config.base, "");
        assert_eq!(config.slug, "acme");
        assert_eq!(config.anchor, "https://acme.jesadakorn.com");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resolve_config_defaults_to_the_dev_gateway_on_native() {
        let config = resolve_config(None, Some("acme".to_owned()), None, None, None).unwrap();

        assert_eq!(config.base, "http://127.0.0.1:3100");
        assert_eq!(config.anchor, "http://127.0.0.1:3100");
    }

    #[test]
    fn resolve_config_rejects_hosts_without_a_web_slug() {
        for host in [
            "unknown.example.test",
            "account-dev-erpx.jesadakorn.com",
            "console-dev-erpx.jesadakorn.com",
        ] {
            assert!(
                resolve_config(
                    None,
                    None,
                    None,
                    Some(host.to_owned()),
                    Some("https://unknown.example.test".to_owned()),
                )
                .is_err(),
                "{host}"
            );
        }
    }

    #[test]
    fn resolve_config_treats_an_empty_file_base_as_unset() {
        let config = resolve_config(
            None,
            None,
            Some(file_with(
                Some(""),
                Some("acme"),
                Some("http://127.0.0.1:3100"),
            )),
            None,
            None,
        )
        .unwrap();

        assert_eq!(config.base, default_base());
    }

    #[test]
    fn resolve_config_rejects_missing_slug_and_file_fingerprint() {
        assert!(resolve_config(None, None, None, None, None).is_err());
        let mut file = file_with(None, Some("acme"), None);
        file.fingerprint = Some("ab12".to_owned());
        assert!(
            resolve_config(
                Some("https://acme.example.test".to_owned()),
                None,
                Some(file),
                None,
                None,
            )
            .is_err()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn build_config_accepts_native_https_fingerprint_and_normalizes_it() {
        let pin = "ab".repeat(32);
        let config = build_config(
            "https://192.168.1.20:8443",
            "acme",
            "https://192.168.1.20:8443",
            Some(&pin),
            1,
            1,
        )
        .unwrap();
        assert_eq!(config.fingerprint, Some("AB".repeat(32)));
        let colon: String = pin
            .as_bytes()
            .chunks(2)
            .map(|pair| std::str::from_utf8(pair).unwrap())
            .collect::<Vec<_>>()
            .join(":");
        let config = build_config(
            "https://192.168.1.20:8443",
            "acme",
            "https://192.168.1.20:8443",
            Some(&colon),
            1,
            1,
        )
        .unwrap();
        assert_eq!(config.fingerprint, Some("AB".repeat(32)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn build_config_rejects_fingerprint_on_http_empty_base_and_bad_formats() {
        let pin = "ab".repeat(32);
        assert!(
            build_config(
                "http://192.168.1.20:8443",
                "acme",
                "http://192.168.1.20:8443",
                Some(&pin),
                1,
                1,
            )
            .is_err()
        );
        assert!(build_config("", "acme", "https://192.168.1.20:8443", Some(&pin), 1, 1).is_err());
        assert!(
            build_config(
                "http://127.0.0.1:3100",
                "acme",
                "http://127.0.0.1:3100",
                Some(&pin),
                1,
                1
            )
            .is_err()
        );
        for bad in ["ab12", &"a".repeat(63), &"g".repeat(64)] {
            assert!(
                build_config(
                    "https://192.168.1.20:8443",
                    "acme",
                    "https://192.168.1.20:8443",
                    Some(bad),
                    1,
                    1,
                )
                .is_err()
            );
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resolve_config_keeps_valid_file_fingerprint_for_loopback_https_with_file_slug() {
        let mut file = file_with(
            Some("https://127.0.0.1:8443"),
            Some("acme"),
            Some("https://127.0.0.1:8443"),
        );
        file.fingerprint = Some("cd".repeat(32));
        let config = resolve_config(None, None, Some(file), None, None).unwrap();
        assert_eq!(config.slug, "acme");
        assert_eq!(config.fingerprint, Some("CD".repeat(32)));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn url_host_port_and_pem_and_b64_helpers() {
        assert_eq!(
            url_host_port("https://192.168.1.20:8443/api/v1"),
            Some(("https".to_owned(), "192.168.1.20".to_owned(), 8443))
        );
        assert_eq!(
            url_host_port("https://acme.example.test/api"),
            Some(("https".to_owned(), "acme.example.test".to_owned(), 443))
        );
        assert_eq!(
            url_host_port("http://127.0.0.1:3100/api"),
            Some(("http".to_owned(), "127.0.0.1".to_owned(), 3100))
        );
        assert_eq!(url_host_port("ftp://acme.example.test/"), None);
        assert_eq!(
            url_host_port("https://[::1]:8443/api"),
            Some(("https".to_owned(), "::1".to_owned(), 8443))
        );
        assert_eq!(connect_target("::1", 8443), "[::1]:8443");
        assert_eq!(connect_target("192.168.1.20", 8443), "192.168.1.20:8443");
        assert_eq!(
            connect_target("acme.example.test", 443),
            "acme.example.test:443"
        );
        let shown = "junk\n-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\ntail\n-----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----\nend";
        assert_eq!(
            pem_blocks(shown),
            vec![
                "-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----".to_owned(),
                "-----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----".to_owned(),
            ]
        );
        assert_eq!(pem_blocks("no cert"), Vec::<String>::new());
        assert_eq!(b64_encode(b""), "");
        assert_eq!(b64_encode(b"f"), "Zg==");
        assert_eq!(b64_encode(b"fo"), "Zm8=");
        assert_eq!(b64_encode(b"foo"), "Zm9v");
        assert_eq!(b64_encode(b"foobar"), "Zm9vYmFy");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pinned_live_transport_accepts_matching_and_refuses_mismatched_fingerprint() {
        use erpx_client::Transport as _;
        if std::process::Command::new("openssl")
            .arg("version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("erpx-pin-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cert = dir.join("cert.pem");
        let key = dir.join("key.pem");
        let generated = std::process::Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=127.0.0.1",
                "-addext",
                "subjectAltName=IP:127.0.0.1",
                "-keyout",
            ])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .output()
            .unwrap();
        assert!(generated.status.success());
        let fp_out = std::process::Command::new("openssl")
            .args(["x509", "-noout", "-fingerprint", "-sha256", "-in"])
            .arg(&cert)
            .output()
            .unwrap();
        let fp_text = String::from_utf8_lossy(&fp_out.stdout).into_owned();
        let pin = fp_text.rsplit('=').next().unwrap().trim().to_owned();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let mut server = std::process::Command::new("openssl")
            .args([
                "s_server",
                "-accept",
                &format!("127.0.0.1:{port}"),
                "-www",
                "-naccept",
                "10",
            ])
            .arg("-cert")
            .arg(&cert)
            .arg("-key")
            .arg(&key)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let url = format!("https://127.0.0.1:{port}/");
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let matching = Live {
            fingerprint: Some(pin.clone()),
            blocked: None,
        };
        let accepted = matching.get(&url, &[]);
        let refused = Live {
            fingerprint: Some("00".repeat(32)),
            blocked: None,
        }
        .get(&url, &[]);
        let _ = server.kill();
        let _ = server.wait();
        let _ = std::fs::remove_dir_all(&dir);
        let response = accepted.expect("matching fingerprint must be accepted");
        assert_eq!(response.status, 200);
        let error = match refused {
            Ok(_) => panic!("mismatched fingerprint must be refused"),
            Err(error) => error,
        };
        assert!(error.contains("fingerprint"), "{error}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn drain_limited_keeps_small_output_and_flags_overflow() {
        use std::io::Cursor;
        let (buf, overflow) = drain_limited(Cursor::new(vec![7u8; 16]), 64);
        assert!(!overflow);
        assert_eq!(buf, vec![7u8; 16]);
        let (buf, overflow) = drain_limited(Cursor::new(vec![9u8; 65]), 64);
        assert!(overflow);
        assert!(buf.is_empty());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pinned_temp_paths_differ_between_calls() {
        assert_ne!(pinned_temp_path(7), pinned_temp_path(7));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn blocked_transport_refuses_without_network_and_client_transport_keeps_the_pin() {
        use erpx_client::Transport as _;
        let blocked = blocked_transport("client configuration invalid: bad pin".to_owned());
        assert!(blocked.fingerprint.is_none());
        let error = match blocked.get("https://127.0.0.1:9/", &[]) {
            Ok(_) => panic!("blocked transport must refuse"),
            Err(error) => error,
        };
        assert!(error.contains("bad pin"), "{error}");
        let pinned = client_transport(Some("AB".repeat(32)));
        assert_eq!(pinned.fingerprint, Some("AB".repeat(32)));
        assert!(pinned.blocked.is_none());
        let error = match pinned.get("http://127.0.0.1:9/", &[]) {
            Ok(_) => panic!("pinned transport must refuse plain http"),
            Err(error) => error,
        };
        assert!(error.contains("https"), "{error}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pinned_chain_accepts_the_leaf_despite_verify_failure_text_and_keeps_the_chain() {
        if std::process::Command::new("openssl")
            .arg("version")
            .output()
            .is_err()
        {
            return;
        }
        let dir = std::env::temp_dir().join(format!("erpx-chain-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cert = dir.join("cert.pem");
        let key = dir.join("key.pem");
        let generated = std::process::Command::new("openssl")
            .args([
                "req",
                "-x509",
                "-newkey",
                "rsa:2048",
                "-nodes",
                "-days",
                "1",
                "-subj",
                "/CN=127.0.0.1",
                "-addext",
                "subjectAltName=IP:127.0.0.1",
                "-keyout",
            ])
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .output()
            .unwrap();
        assert!(generated.status.success());
        let pem = std::fs::read_to_string(&cert).unwrap();
        let leaf = pem_blocks(&pem).into_iter().next().unwrap();
        let pin = presented_fingerprint(&leaf).unwrap();
        let shown = format!(
            "CONNECTED(00000003)\ndepth=0\n{leaf}\nVerify return code: 21 (unable to verify the first certificate)\nread:errno=0\n"
        );
        assert_eq!(pinned_chain(&shown, &pin).unwrap(), leaf);
        let chained = format!("{shown}\n{leaf}\n");
        assert_eq!(
            pinned_chain(&chained, &pin).unwrap(),
            format!("{leaf}\n{leaf}")
        );
        let refused = pinned_chain(&shown, &"00".repeat(32)).expect_err("wrong pin must refuse");
        assert!(refused.contains("fingerprint"), "{refused}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pinned_prefetch_times_out_against_a_stalling_peer() {
        if std::process::Command::new("openssl")
            .arg("version")
            .output()
            .is_err()
        {
            return;
        }
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((stream, _)) = listener.accept() {
                std::thread::sleep(std::time::Duration::from_secs(30));
                drop(stream);
            }
        });
        let url = format!("https://127.0.0.1:{port}/");
        let start = std::time::Instant::now();
        let error = match pinned_curl_args(&url, &"AB".repeat(32)) {
            Ok(_) => panic!("stall must refuse"),
            Err(error) => error,
        };
        assert!(error.contains("timed out"), "{error}");
        assert!(
            start.elapsed() < std::time::Duration::from_secs(20),
            "{:?}",
            start.elapsed()
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn curl_config_escapes_headers_and_refuses_controls() {
        let config = curl_config(&[
            ("Cookie".to_owned(), "a=1; b=\"x\\y\"".to_owned()),
            ("X-Test".to_owned(), "plain".to_owned()),
        ])
        .unwrap();

        assert!(config.contains("header = \"Cookie: a=1; b=\\\"x\\\\y\\\"\""));
        assert!(config.contains("header = \"X-Test: plain\""));
        assert!(curl_config(&[("Bad Name".to_owned(), "v".to_owned())]).is_err());
        assert!(curl_config(&[("X-Test".to_owned(), "a\nb".to_owned())]).is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn trusted_tool_candidate_refuses_relative_env_and_prefers_absolute() {
        let candidates = vec![std::path::PathBuf::from("/usr/bin/openssl")];

        assert_eq!(
            trusted_tool_candidate(Some("/usr/bin/openssl".to_owned()), &candidates),
            Some(std::path::PathBuf::from("/usr/bin/openssl"))
        );
        assert_eq!(trusted_tool_candidate(Some("openssl".to_owned()), &candidates), None);
        assert_eq!(
            trusted_tool_candidate(Some("/nonexistent/openssl".to_owned()), &candidates),
            None
        );
        assert_eq!(
            trusted_tool_candidate(None, &candidates),
            Some(std::path::PathBuf::from("/usr/bin/openssl"))
        );
    }

    #[test]
    fn probe_line_reports_blocked_and_degraded_status_only() {
        assert_eq!(probe_line(None), None);
        assert_eq!(
            probe_line(Some(&erpx_client::ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: String::new(),
            })),
            None
        );
        assert_eq!(
            probe_line(Some(&erpx_client::ClientProbe {
                compatible: true,
                writes_allowed: true,
                reason: "server degraded".into(),
            })),
            Some("server degraded".to_owned())
        );
        assert_eq!(
            probe_line(Some(&erpx_client::ClientProbe {
                compatible: false,
                writes_allowed: false,
                reason: "server unavailable: connection refused".into(),
            })),
            Some("Writes blocked: server unavailable: connection refused".to_owned())
        );
    }

    #[test]
    fn parse_client_file_accepts_the_flat_schema() {
        let file = parse_client_file(
            r#"{"version":1,"baseUrl":"http://127.0.0.1:3100","holdingSlug":"acme","trustAnchor":"http://127.0.0.1:3100"}"#,
        )
        .unwrap();

        assert_eq!(file.base.as_deref(), Some("http://127.0.0.1:3100"));
        assert_eq!(file.slug.as_deref(), Some("acme"));
        assert_eq!(file.anchor.as_deref(), Some("http://127.0.0.1:3100"));
        assert_eq!(file.fingerprint, None);
    }

    #[test]
    fn parse_client_file_rejects_unknown_cookie_and_typed_fields() {
        for text in [
            r#"{"version":1,"cookie":"session=test"}"#,
            r#"{"version":1,"database":{"url":"postgres://secret"}}"#,
            r#"{"version":1,"minApiVersion":1}"#,
            r#"{"version":1,"maxApiVersion":1}"#,
            r#"{"version":1,"transportKind":"native"}"#,
            r#"{"version":1,"baseUrl":3100}"#,
            r#"{"version":1,"holdingSlug":true}"#,
            r#"{"version":1,"holdingSlug":["acme"]}"#,
        ] {
            assert!(parse_client_file(text).is_err(), "{text}");
        }
    }

    #[test]
    fn parse_client_file_requires_version_one_without_duplicates() {
        for text in [
            r#"{"holdingSlug":"acme"}"#,
            r#"{"version":2}"#,
            r#"{"version":"1"}"#,
            r#"{"version":1.5}"#,
            r#"{"version":1,"version":1}"#,
            r#"{"version":1,"holdingSlug":"acme","holdingSlug":"other"}"#,
            r#"{"version":1} trailing"#,
            "",
            "[]",
        ] {
            assert!(parse_client_file(text).is_err(), "{text}");
        }
    }

    #[test]
    fn parse_client_file_rejects_oversize_documents() {
        let mut text = String::from(r#"{"version":1,"holdingSlug":""#);
        text.push_str(&"a".repeat(32 * 1024));
        text.push_str(r#""}"#);

        assert_eq!(
            parse_client_file(&text),
            Err("client configuration is too large".to_owned())
        );
    }

    #[cfg(unix)]
    fn temp_config_path(name: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let serial = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "erpx-client-config-{}-{serial}-{name}.json",
            std::process::id()
        ))
    }


    #[test]
    fn people_panel_tile_switches_render_each_screen() {
        let http = erpx_people_product_ui::HttpPeoplePort::new("https://localhost:57325", "local", Vec::new(), FailTransport);
        let mut live = PanelLive::start(
            people_root,
            PeopleRootProps {
                port: PeoplePort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(!live.text().is_empty());
        live.click("Open people home");
        live.click("Open people");
        live.click("Open person");
        live.click("Open new person");
        live.click("Open manage person");
        live.click("Open payroll runs");
        live.click("Open payroll run");
        live.click("Open leave");
        live.click("Open overtime");
        live.click("Open payslips");
        live.click("Open run payslips");
        live.click("Open payslip");
        live.click("Open benefits");
        live.click("Open my benefits");
        live.click("Open benefit");
        live.click("Open org drafts");
        live.click("Open org draft");
        live.click("Open org moves");
        live.click("Open org move");
        live.click("Open roster");
        live.click("Open relationships");
        live.click("Open hire handoffs");
        live.click("Open hire handoff");
        live.click("Open advances");
        live.click("Open advance");
        live.click("Open recoveries");
        live.click("Open recovery");
        live.click("Open evaluations");
        live.click("Open evaluation");
        live.click("Open HR settings");
        live.click("Open retirement");
        live.click("Open move batch");
        live.click("Open payroll dashboard");
        live.click("Open payroll settings");
        live.click("Open payroll posting");
        live.click("Open explorer");
        live.click("Open country packs");
        live.click("Open time entries");
        live.click("Open leave admin");
        live.click("Open open lifecycle");
        live.click("Open manage lifecycle");
        live.click("Open holding templates");
        live.click("Open evaluation graph");
        live.click("Open enrollments");
        live.click("Open benefit plan");
        live.click("Open clearance");
        live.click("Open payroll month");
        live.click("Open access users");
        live.click("Open access roles");
        live.click("Open access teams");
        live.click("Open access organizations");
        live.click("Open move review");
        live.click("Open engagement setup");
        live.click("Open payroll mappings");
        live.click("Open people home");
        assert!(!live.text().is_empty());
    }

    #[test]
    fn supply_panel_tile_switches_render_each_screen() {
        let http = erpx_supply_product_ui::HttpSupplyPort::new("https://localhost:57325", "local", Vec::new(), FailTransport);
        let mut live = PanelLive::start(
            supply_root,
            SupplyRootProps {
                port: SupplyPort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(!live.text().is_empty());
        live.click("Open supply home");
        live.click("Open stock movements");
        live.click("Open RFQs");
        live.click("Open new RFQ");
        live.click("Open RFQ record");
        live.click("Open RFQ act");
        live.click("Open supplier bills");
        live.click("Open bill record");
        live.click("Open capture bill");
        live.click("Open bill decision");
        live.click("Open transfers");
        live.click("Open transfer journey");
        live.click("Open new transfer");
        live.click("Open transfer record");
        live.click("Open transfer transition");
        live.click("Open stock counts");
        live.click("Open stock count journey");
        live.click("Open new stock count");
        live.click("Open stock count record");
        live.click("Open revise count");
        live.click("Open count transition");
        live.click("Open supplier promise");
        live.click("Open stock in transit");
        live.click("Open transit journey");
        live.click("Open transit record");
        live.click("Open transit dispatch");
        live.click("Open transit cancel");
        live.click("Open transit receive");
        live.click("Open transit loss decision");
        live.click("Open quality holds");
        live.click("Open inventory lot");
        live.click("Open landed costs");
        live.click("Open products");
        live.click("Open purchase orders");
        live.click("Open reorder policies");
        live.click("Open stock register");
        live.click("Open suppliers");
        live.click("Open warehouses");
        live.click("Open posting setup");
        live.click("Open landed cost");
        live.click("Open inventory movement");
        live.click("Open product");
        live.click("Open purchase order");
        live.click("Open quality hold");
        live.click("Open reorder policy");
        live.click("Open supplier");
        live.click("Open warehouse");
        live.click("Open stock position");
        live.click("Open supply home");
        assert!(!live.text().is_empty());
    }

    #[test]
    fn recruit_panel_tile_switches_render_each_screen() {
        let http = erpx_recruit_product_ui::HttpRecruitPort::new("https://localhost:57325", "local", Vec::new(), FailTransport);
        let mut live = PanelLive::start(
            recruit_root,
            RecruitRootProps {
                port: RecruitPort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(!live.text().is_empty());
        live.click("Open home");
        live.click("Open requisitions");
        live.click("Open requisition");
        live.click("Open candidate pipeline");
        live.click("Open applications");
        live.click("Open application");
        live.click("Open candidate");
        live.click("Open candidate privacy");
        live.click("Open home");
        assert!(!live.text().is_empty());
    }

    #[test]
    fn apps_panel_tile_switches_render_each_screen() {
        let http = erpx_apps_product_ui::HttpAppsPort::new("https://localhost:57325", "local", Vec::new(), FailTransport);
        let mut live = PanelLive::start(
            apps_root,
            AppsRootProps {
                port: AppsPort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(!live.text().is_empty());
        live.click("Open apps home");
        live.click("Open posts");
        live.click("Open post");
        live.click("Open new post");
        live.click("Open post actions");
        live.click("Open post comments");
        live.click("Open post revisions");
        live.click("Open post record actions");
        live.click("Open report post");
        live.click("Open comment actions");
        live.click("Open stories");
        live.click("Open new story");
        live.click("Open topic follow");
        live.click("Open notices");
        live.click("Open new notice");
        live.click("Open notice");
        live.click("Open notifications");
        live.click("Open forms");
        live.click("Open calendar");
        live.click("Open calendar view");
        live.click("Open calendar at offset");
        live.click("Open appointments");
        live.click("Open new appointment");
        live.click("Open appointment actions");
        live.click("Open announcements");
        live.click("Open new announcement");
        live.click("Open announcement actions");
        live.click("Open hierarchy");
        live.click("Open daily plan");
        live.click("Open conversations");
        live.click("Open conversation");
        live.click("Open people");
        live.click("Open team");
        live.click("Open new room");
        live.click("Open new team");
        live.click("Open new channel");
        live.click("Open new message");
        live.click("Open manage room");
        live.click("Open manage team");
        live.click("Open handbook");
        live.click("Open handbook article");
        live.click("Open new article");
        live.click("Open article actions");
        live.click("Open edit article");
        live.click("Open editors");
        live.click("Open executive");
        live.click("Open executive report");
        live.click("Open executive data");
        live.click("Open apps home");
        assert!(!live.text().is_empty());
    }

    #[test]
    fn booking_panel_tile_switches_render_each_screen() {
        let http = erpx_booking_product_ui::HttpBookingPort::new("https://localhost:57325", "local", "https://localhost:57325", Vec::new(), FailTransport).unwrap();
        let mut live = PanelLive::start(
            booking_root,
            BookingRootProps {
                port: BookPort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(!live.text().is_empty());
        live.click("Open hotels");
        live.click("Open hotel record");
        live.click("Open payment");
        live.click("Open manage booking");
        live.click("Open booking document");
        live.click("Open find booking");
        live.click("Open hotels");
        assert!(!live.text().is_empty());
    }

    #[cfg(all(unix, not(target_arch = "wasm32")))]
    #[test]
    fn read_client_file_enforces_permissions_symlink_and_relative_paths() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_config_path("strict");
        let body = r#"{"version":1,"holdingSlug":"acme"}"#;
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(read_client_file(&path).is_err());

        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            read_client_file(&path).unwrap().slug.as_deref(),
            Some("acme")
        );

        let link = temp_config_path("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(read_client_file(&link).is_err());
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_file(&path);

        assert!(read_client_file(std::path::Path::new("relative.json")).is_err());
    }

    struct StubLearn;

    impl erpx_learn_product_ui::LearnPort for StubLearn {
        fn list_courses<'a>(
            &'a self,
        ) -> erpx_learn_product_ui::port::Fut<'a, erpx_learn_product_ui::CoursePage> {
            Box::pin(async move {
                Err(erpx_learn_product_ui::LearnError::Unavailable(
                    "malformed course row".into(),
                ))
            })
        }

        fn get_course<'a>(
            &'a self,
            _id: &'a str,
        ) -> erpx_learn_product_ui::port::Fut<'a, Option<erpx_learn_product_ui::Course>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_assignments<'a>(
            &'a self,
        ) -> erpx_learn_product_ui::port::Fut<'a, erpx_learn_product_ui::AssignmentPage> {
            Box::pin(async move {
                Err(erpx_learn_product_ui::LearnError::Unavailable(
                    "malformed course row".into(),
                ))
            })
        }

        fn get_assignment<'a>(
            &'a self,
            _id: &'a str,
        ) -> erpx_learn_product_ui::port::Fut<'a, Option<erpx_learn_product_ui::Assignment>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FailTransport;

    impl erpx_client::Transport for FailTransport {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("transport down".into())
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("transport down".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("transport down".into())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct LearnRootProps {
        port: LearnPort,
        slug: String,
    }

    fn learn_root(props: LearnRootProps) -> Element {
        rsx! {
            LearnPanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct CustomerRootProps {
        port: CustomerPort,
        slug: String,
    }

    fn customer_root(props: CustomerRootProps) -> Element {
        rsx! {
            CustomerPanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct PeopleRootProps {
        port: PeoplePort,
        slug: String,
    }

    fn people_root(props: PeopleRootProps) -> Element {
        rsx! {
            PeoplePanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SupplyRootProps {
        port: SupplyPort,
        slug: String,
    }

    fn supply_root(props: SupplyRootProps) -> Element {
        rsx! {
            SupplyPanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct RecruitRootProps {
        port: RecruitPort,
        slug: String,
    }

    fn recruit_root(props: RecruitRootProps) -> Element {
        rsx! {
            RecruitPanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct AppsRootProps {
        port: AppsPort,
        slug: String,
    }

    fn apps_root(props: AppsRootProps) -> Element {
        rsx! {
            AppsPanel { port: props.port, slug: props.slug }
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct BookingRootProps {
        port: BookPort,
        slug: String,
    }

    fn booking_root(props: BookingRootProps) -> Element {
        rsx! {
            BookingPanel { port: props.port, slug: props.slug }
        }
    }


    struct El {
        tag: String,
        text: String,
        attrs: Vec<(String, String)>,
        kids: Vec<usize>,
        parent: Option<usize>,
    }

    impl El {
        fn blank(tag: &str) -> Self {
            Self {
                tag: tag.to_owned(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }
        }
    }

    struct Tree {
        els: Vec<El>,
        by_id: std::collections::HashMap<usize, usize>,
        stack: Vec<usize>,
    }

    impl Tree {
        fn new() -> Self {
            Self {
                els: vec![El::blank("#root")],
                by_id: std::collections::HashMap::from([(0, 0)]),
                stack: Vec::new(),
            }
        }

        fn top(&self) -> usize {
            *self.stack.last().expect("mutation stack")
        }

        fn detach(&mut self, idx: usize) {
            if let Some(parent) = self.els[idx].parent.take() {
                let par = &mut self.els[parent];
                par.kids.retain(|kid| *kid != idx);
            }
        }

        fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
            for (offset, item) in items.iter().enumerate() {
                self.detach(*item);
                self.els[*item].parent = Some(parent);
                self.els[parent].kids.insert(at + offset, *item);
            }
        }

        fn clone_sub(&mut self, idx: usize) -> usize {
            let src = &self.els[idx];
            let copy = El {
                tag: src.tag.clone(),
                text: src.text.clone(),
                attrs: src.attrs.clone(),
                kids: Vec::new(),
                parent: None,
            };
            let at = self.els.len();
            self.els.push(copy);
            let kids = self.els[idx].kids.clone();
            for kid in kids {
                let copy_at = self.clone_sub(kid);
                self.els[copy_at].parent = Some(at);
                self.els[at].kids.push(copy_at);
            }
            at
        }

        fn apply(&mut self, mutations: dioxus::dioxus_vdom::Mutations) {
            use dioxus::dioxus_vdom::{AttributeValue, Mutation};
            for edit in mutations.edits {
                match edit {
                    Mutation::PushId { id } => {
                        let node = self.by_id[&id.raw()];
                        self.stack.push(node);
                    }
                    Mutation::SetId { id } => {
                        let node = self.top();
                        self.by_id.insert(id.raw(), node);
                    }
                    Mutation::Child { index } => {
                        let parent = self.top();
                        let kid = self.els[parent].kids[index];
                        *self.stack.last_mut().expect("mutation stack") = kid;
                    }
                    Mutation::Pop => {
                        self.stack.pop();
                    }
                    Mutation::CreateElement { tag, .. } => {
                        let at = self.els.len();
                        self.els.push(El::blank(&tag));
                        self.stack.push(at);
                    }
                    Mutation::CreateText { value } => {
                        let at = self.els.len();
                        let mut el = El::blank("");
                        el.text = value;
                        self.els.push(el);
                        self.stack.push(at);
                    }
                    Mutation::Clone => {
                        let node = self.top();
                        let copy = self.clone_sub(node);
                        *self.stack.last_mut().expect("mutation stack") = copy;
                    }
                    Mutation::AppendChildren { m } => {
                        let parent_at = self.stack.len() - m - 1;
                        let parent = self.stack[parent_at];
                        let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                        let at = self.els[parent].kids.len();
                        self.insert(parent, at, &items);
                    }
                    Mutation::ReplaceWith { m } => {
                        let target_at = self.stack.len() - m - 1;
                        let target = self.stack[target_at];
                        let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                        self.stack.pop();
                        if let Some(parent) = self.els[target].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == target)
                                .expect("replace target");
                            self.detach(target);
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertAfter { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor")
                                + 1;
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertBefore { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self.els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor");
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::SetAttribute { name, value, .. } => {
                        let node = self.top();
                        let text = match value {
                            AttributeValue::Text(found) => Some(found),
                            AttributeValue::Int(found) => Some(found.to_string()),
                            AttributeValue::Float(found) => Some(found.to_string()),
                            AttributeValue::Bool(found) => Some(found.to_string()),
                            AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                        };
                        let el = &mut self.els[node];
                        el.attrs.retain(|(key, _)| *key != name);
                        if let Some(text) = text {
                            el.attrs.push((name, text));
                        }
                    }
                    Mutation::SetText { value } => {
                        let node = self.top();
                        self.els[node].text = value;
                        let kids = std::mem::take(&mut self.els[node].kids);
                        for kid in kids {
                            self.els[kid].parent = None;
                        }
                    }
                    Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                    Mutation::Remove => {
                        if let Some(node) = self.stack.pop() {
                            self.detach(node);
                        }
                    }
                }
            }
        }

        fn text_of(&self, idx: usize) -> String {
            let mut out = self.els[idx].text.clone();
            for kid in self.els[idx].kids.clone() {
                out.push_str(&self.text_of(kid));
            }
            out
        }

        fn attr(&self, idx: usize, name: &str) -> Option<&str> {
            self.els[idx]
                .attrs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        }

        fn id_of(&self, idx: usize) -> Option<dioxus::dioxus_vdom::ElementId> {
            self.by_id
                .iter()
                .find(|(_, node)| **node == idx)
                .map(|(raw, _)| dioxus::dioxus_vdom::ElementId::from_raw(*raw))
        }

        fn all_text(&self) -> String {
            self.text_of(0)
        }

        fn button_id(&self, label: &str) -> dioxus::dioxus_vdom::ElementId {
            fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
                out.push(idx);
                for kid in tree.els[idx].kids.clone() {
                    walk(tree, kid, out);
                }
            }
            let mut idxs = Vec::new();
            walk(self, 0, &mut idxs);
            let at = idxs
                .iter()
                .copied()
                .find(|idx| {
                    self.els[*idx].tag == "button" && self.attr(*idx, "aria-label") == Some(label)
                })
                .expect("button not found");
            self.id_of(at).expect("button element id")
        }
    }

    struct ClickData;

    impl dioxus::html::InteractionLocation for ClickData {
        fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
            dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
        }

        fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
            dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
        }

        fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
            dioxus::html::geometry::PagePoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::InteractionElementOffset for ClickData {
        fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
            dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::ModifiersInteraction for ClickData {
        fn modifiers(&self) -> dioxus::html::Modifiers {
            dioxus::html::Modifiers::empty()
        }
    }

    impl dioxus::html::PointerInteraction for ClickData {
        fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
            Some(dioxus::html::input_data::MouseButton::Primary)
        }

        fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
            dioxus::html::input_data::MouseButtonSet::new()
        }
    }

    impl dioxus::html::HasMouseData for ClickData {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    struct TestConverter;

    impl dioxus::html::HtmlEventConverter for TestConverter {
        fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
        fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
        fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
        fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
        fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
        fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
        fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
        fn convert_form_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData { panic!("unsupported") }
        fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
        fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
        fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
        fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
        fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
            let _ = e.downcast::<dioxus::html::MouseData>().expect("mouse data");
            dioxus::html::MouseData::new(ClickData)
        }
        fn convert_pointer_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData { panic!("unsupported") }
        fn convert_resize_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData { panic!("unsupported") }
        fn convert_scroll_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData { panic!("unsupported") }
        fn convert_selection_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData { panic!("unsupported") }
        fn convert_toggle_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData { panic!("unsupported") }
        fn convert_touch_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData { panic!("unsupported") }
        fn convert_transition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData { panic!("unsupported") }
        fn convert_visible_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData { panic!("unsupported") }
        fn convert_wheel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData { panic!("unsupported") }
    }

    fn install_converter() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(TestConverter)));
    }

    struct PanelLive {
        dom: dioxus::dioxus_vdom::VirtualDom,
        tree: Tree,
    }

    impl PanelLive {
        fn start<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Self {
            install_converter();
            let mut live = Self {
                dom: dioxus::dioxus_vdom::VirtualDom::new_with_props(root, props),
                tree: Tree::new(),
            };
            let mutations = live.dom.rebuild_to_vec();
            live.tree.apply(mutations);
            live.settle();
            live
        }

        fn settle(&mut self) {
            for _ in 0..64 {
                self.dom.process_events();
                let mutations = self.dom.render_immediate_to_vec();
                let done = mutations.edits.is_empty();
                self.tree.apply(mutations);
                if done {
                    break;
                }
            }
        }

        fn click(&mut self, label: &str) {
            use std::rc::Rc;
            let id = self.tree.button_id(label);
            let event = dioxus::dioxus_vdom::Event::new(
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(
                    dioxus::html::MouseData::new(ClickData),
                ))) as Rc<dyn std::any::Any>,
                true,
            );
            self.dom
                .runtime()
                .handle_event_for_target(dioxus::dioxus_vdom::RenderTargetId::ROOT, "click", event, id);
            self.settle();
        }

        fn text(&self) -> String {
            self.tree.all_text()
        }
    }

    #[test]
    fn learn_panel_tile_switches_render_each_screen() {
        let mut live = PanelLive::start(
            learn_root,
            LearnRootProps {
                port: LearnPort(Arc::new(StubLearn)),
                slug: "local".to_owned(),
            },
        );
        assert!(live.text().contains("Learn home"));
        live.click("Open courses");
        assert!(live.text().contains("Create a course"));
        assert!(!live.text().contains("Learn home"));
        live.click("Open assignments");
        assert!(live.text().contains("malformed course row"));
        assert!(!live.text().contains("Create a course"));
        live.click("Open learn home");
        assert!(live.text().contains("Learn home"));
    }

    #[test]
    fn customer_panel_tile_switches_render_each_screen() {
        let http = erpx_customer_product_ui::HttpCustomerPort::new(
            "https://localhost:57325",
            "local",
            Vec::new(),
            FailTransport,
        );
        let mut live = PanelLive::start(
            customer_root,
            CustomerRootProps {
                port: CustomerPort(Arc::new(http)),
                slug: "local".to_owned(),
            },
        );
        assert!(live.text().contains("Customer home"));
        live.click("Open customers");
        assert!(!live.text().contains("Customer home"));
        live.click("Open customer documents");
        assert!(!live.text().contains("Customer home"));
        live.click("Open customer home");
        assert!(live.text().contains("Customer home"));
    }

    #[cfg(all(unix, not(target_arch = "wasm32")))]
    #[test]
    fn read_client_file_rejects_oversize_files() {
        use std::os::unix::fs::PermissionsExt;
        let path = temp_config_path("oversize");
        let mut body = String::from(r#"{"version":1,"holdingSlug":""#);
        body.push_str(&"a".repeat(32 * 1024));
        body.push_str(r#""}"#);
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

        assert!(read_client_file(&path).is_err());
        let _ = std::fs::remove_file(&path);
    }
}
