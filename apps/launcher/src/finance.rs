use std::sync::Arc;

use crate::select::{Gate, gate};
use dioxus::prelude::*;
use erpx_finance_product_ui::{
    AccrualRunRecordSection, AccrualScheduleRecordSection, BankReconciliation, ExpenseNew,
    FinanceApp, FinanceHome, FinancePort, FinanceTab, HttpFinancePort, InvoiceList, InvoiceRecord,
    JournalCreate, JournalList, JournalRecord, PaymentList, PaymentRecord, RefundList,
    RefundRecord, Reports, Setup, TodayScreen, finance_tab, record_section,
};
use erpx_finance_product_ui::screens::GroupSourceRecordSection;

#[derive(Clone)]
struct Port(Arc<dyn FinancePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PortScope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> PortScope {
    PortScope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Today,
    Invoices,
    Invoice,
    Journals,
    NewJournal,
    NewExpense,
    Journal,
    Bank,
    Payments,
    Payment,
    Refunds,
    Refund,
    AccrualSchedule,
    AccrualRun,
    GroupSource,
    Reports,
    Setup,
    App,
}

impl Screen {
    fn all() -> [Screen; 19] {
        [
            Screen::Home,
            Screen::Today,
            Screen::Invoices,
            Screen::Invoice,
            Screen::Journals,
            Screen::NewJournal,
            Screen::NewExpense,
            Screen::Journal,
            Screen::Bank,
            Screen::Payments,
            Screen::Payment,
            Screen::Refunds,
            Screen::Refund,
            Screen::AccrualSchedule,
            Screen::AccrualRun,
            Screen::GroupSource,
            Screen::Reports,
            Screen::Setup,
            Screen::App,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "fin-home",
            Screen::Today => "fin-today",
            Screen::Invoices => "fin-invoices",
            Screen::Invoice => "fin-invoice",
            Screen::Journals => "fin-journals",
            Screen::NewJournal => "fin-new-journal",
            Screen::NewExpense => "fin-new-expense",
            Screen::Journal => "fin-journal",
            Screen::Bank => "fin-bank",
            Screen::Payments => "fin-payments",
            Screen::Payment => "fin-payment",
            Screen::Refunds => "fin-refunds",
            Screen::Refund => "fin-refund",
            Screen::AccrualSchedule => "fin-accrual-schedule",
            Screen::AccrualRun => "fin-accrual-run",
            Screen::GroupSource => "fin-group-source",
            Screen::Reports => "fin-reports",
            Screen::Setup => "fin-setup",
            Screen::App => "fin-app",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Today => "Today",
            Screen::Invoices => "Invoices",
            Screen::Invoice => "Invoice",
            Screen::Journals => "Journals",
            Screen::NewJournal => "New journal",
            Screen::NewExpense => "New expense",
            Screen::Journal => "Journal",
            Screen::Bank => "Bank reconciliation",
            Screen::Payments => "Payments",
            Screen::Payment => "Payment",
            Screen::Refunds => "Refunds",
            Screen::Refund => "Refund",
            Screen::AccrualSchedule => "Accrual schedule",
            Screen::AccrualRun => "Accrual run",
            Screen::GroupSource => "Retained group journal",
            Screen::Reports => "Reports",
            Screen::Setup => "Setup",
            Screen::App => "Finance app",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn detail_stamp(context: &erpx_client::Context, user: Option<&str>) -> String {
    erpx_client::ContextIdentity::stamp_with_user(&Some(context.clone()), user)
}

fn detail_key(kind: &str, id: &str, stamp: &str) -> String {
    format!("fin-{kind}-{id}-{stamp}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Invoice(String),
    Journal(String),
    Payment(String),
    Refund(String),
    AccrualSchedule(String, String),
    AccrualRun(String, String),
    GroupSource(String, String),
}

fn accrual_section(section: &str) -> Option<String> {
    record_section(Some(section))
        .filter(|_| !section.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Section(Screen),
    Link(Link),
    Unavailable,
}

fn section_screen(name: &str) -> Option<Screen> {
    let tab = finance_tab(name).or(match name {
        "accounting" => Some(FinanceTab::Journals),
        _ => None,
    })?;
    Some(match tab {
        FinanceTab::Today => Screen::Today,
        FinanceTab::Invoices => Screen::Invoices,
        FinanceTab::Journals => Screen::Journals,
        FinanceTab::Bank => Screen::Bank,
        FinanceTab::Payments => Screen::Payments,
        FinanceTab::Reports => Screen::Reports,
        FinanceTab::Setup => Screen::Setup,
        _ => return None,
    })
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        return entry_for_expense_new(path, slug)
            .or_else(|| entry_for_aging_bucket(path, slug))
            .or_else(|| entry_for_finance_group_source(path, slug))
            .or_else(|| entry_for_setup_policy(path, slug))
            .or_else(|| entry_for_setup_index(path, slug))
            .unwrap_or_else(|| entry_for_report_row(path, slug));
    }
    if !path.starts_with("/finance/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "finance" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 {
        if parts[0] != "" || parts[1] != "finance" || parts[2] != slug {
            return Entry::Unavailable;
        }
        return section_screen(parts[3]).map_or(Entry::Unavailable, Entry::Section);
    }
    if (parts.len() != 5 && parts.len() != 6)
        || parts[0] != ""
        || parts[1] != "finance"
        || parts[2] != slug
    {
        return Entry::Unavailable;
    }
    if parts[3] == "documents" {
        return match (parts[4], parts.len(), parts.get(5).copied()) {
            ("expenses", 6, Some("new")) if parts[2] == slug && !slug.is_empty() => {
                Entry::Section(Screen::NewExpense)
            }
            _ => Entry::Unavailable,
        };
    }
    if parts[3] == "setup" {
        return match (parts.len(), parts[4]) {
            (5, "policy") if !slug.is_empty() => Entry::Section(Screen::Setup),
            _ => Entry::Unavailable,
        };
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts.len() == 6 {
        accrual_section(parts[5])
    } else {
        Some("overview".to_owned())
    };
    match (parts[3], parts.len()) {
        ("invoice", 5) => Entry::Link(Link::Invoice(id.to_owned())),
        ("journal", 5) => Entry::Link(Link::Journal(id.to_owned())),
        ("payment", 5) => Entry::Link(Link::Payment(id.to_owned())),
        ("refund", 5) => Entry::Link(Link::Refund(id.to_owned())),
        ("accrual_schedule" | "accrual-schedule", _) => match section {
            Some(section) => Entry::Link(Link::AccrualSchedule(id.to_owned(), section)),
            None => Entry::Unavailable,
        },
        ("accrual_run" | "accrual-run", _) => match section {
            Some(section) => Entry::Link(Link::AccrualRun(id.to_owned(), section)),
            None => Entry::Unavailable,
        },
        _ => Entry::Unavailable,
    }
}

fn entry_for_expense_new(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 6 || parts[0] != "" || parts[1] != "holdings" {
        return None;
    }
    let workspace = parts[2];
    let finance_at = match parts[3] {
        "finance" => 3,
        "branches" => {
            if parts[5] == "finance" {
                if parts[4].is_empty() || parts[4].trim() != parts[4] {
                    return Some(Entry::Unavailable);
                }
                5
            } else if parts[5] == "departments" {
                if parts.len() < 8 || parts[7] != "finance" {
                    return None;
                }
                if parts[4].is_empty()
                    || parts[4].trim() != parts[4]
                    || parts[6].is_empty()
                    || parts[6].trim() != parts[6]
                {
                    return Some(Entry::Unavailable);
                }
                7
            } else {
                return None;
            }
        }
        "departments" => {
            if parts[5] != "finance" {
                return None;
            }
            if parts[4].is_empty() || parts[4].trim() != parts[4] {
                return Some(Entry::Unavailable);
            }
            5
        }
        _ => return None,
    };
    if parts.get(finance_at + 1) != Some(&"documents") || parts.len() <= finance_at + 2 {
        return None;
    }
    Some(
        if parts.len() == finance_at + 4
            && parts[finance_at + 2] == "expenses"
            && parts[finance_at + 3] == "new"
            && !slug.is_empty()
            && workspace == slug
        {
            Entry::Section(Screen::NewExpense)
        } else {
            Entry::Unavailable
        },
    )
}

const RET_DEFAULT: &str = "view=tracking&tracking=requests";
const RET_KEYS: [&str; 7] = [
    "view",
    "q",
    "queue",
    "type",
    "responsibility",
    "tracking",
    "offset",
];

fn pct_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn ret_value_ok(key: &str, value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    if key == "offset" {
        return value.bytes().all(|byte| byte.is_ascii_digit()) && value.len() <= 9;
    }
    if key == "q" {
        return value.trim() == value
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b' ' | b'-' | b'_' | b'.' | b',' | b':')
            });
    }
    value.len() <= 64
        && value.as_bytes()[0].is_ascii_alphanumeric()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn ret_filters(decoded: &str) -> String {
    if decoded.is_empty()
        || decoded.len() > 1024
        || decoded.chars().any(|ch| ch.is_control())
    {
        return RET_DEFAULT.to_owned();
    }
    let mut kept: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for pair in decoded.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if !RET_KEYS.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.push(key);
        if !ret_value_ok(key, value) {
            continue;
        }
        let value = value.replace(' ', "+");
        kept.push(format!("{key}={value}"));
    }
    if kept.is_empty() {
        RET_DEFAULT.to_owned()
    } else {
        kept.join("&")
    }
}

fn ret_query(raw: &str) -> String {
    let query = raw.split_once('?').map(|(_, rest)| rest).unwrap_or_default();
    let query = query.split('#').next().unwrap_or_default();
    let mut found = query.split('&').filter_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == "return").then_some(value)
    });
    let Some(first) = found.next() else {
        return RET_DEFAULT.to_owned();
    };
    if found.next().is_some() {
        return RET_DEFAULT.to_owned();
    }
    pct_decode(first).map_or_else(|| RET_DEFAULT.to_owned(), |text| ret_filters(&text))
}

fn seg_ok(seg: &str) -> bool {
    !seg.is_empty()
        && seg.trim() == seg
        && seg != "."
        && seg != ".."
        && id_ok(seg)
}

fn expense_scope(path: &str, slug: &str) -> Option<String> {
    if slug.is_empty() || !seg_ok(slug) {
        return None;
    }
    let parts: Vec<&str> = path.split('/').collect();
    let base = format!("/holdings/{slug}");
    if parts.len() < 6 || parts.first() != Some(&"") || parts[1] != "holdings" || parts[2] != slug {
        return None;
    }
    match parts[3] {
        "finance" => Some(base),
        "departments" if seg_ok(parts[4]) && parts[5] == "finance" => {
            Some(format!("{base}/departments/{}", parts[4]))
        }
        "branches" if seg_ok(parts[4]) => match parts[5] {
            "finance" => Some(format!("{base}/branches/{}", parts[4])),
            "departments"
                if parts.len() >= 8 && seg_ok(parts[6]) && parts[7] == "finance" =>
            {
                Some(format!(
                    "{base}/branches/{}/departments/{}",
                    parts[4], parts[6]
                ))
            }
            _ => None,
        },
        _ => None,
    }
}

fn expense_ret_href(raw: &str, slug: &str) -> Option<String> {
    if entry_for(slug, Some(raw.to_owned())) != Entry::Section(Screen::NewExpense) {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let scope = if path.starts_with("/finance/") {
        format!("/holdings/{slug}")
    } else {
        expense_scope(path, slug)?
    };
    let href = format!("{scope}/work?{}", ret_query(raw));
    (erpx_ui::valid_return_path(&href) && erpx_ui::safe_nav_href(&href)).then_some(href)
}

fn entry_for_aging_bucket(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "finance" {
        return None;
    }
    if parts.len() < 7
        || parts[4] != "accounting"
        || parts[5] != "records"
        || parts[6] != "aging_bucket"
    {
        return None;
    }
    if parts[2] != slug {
        return Some(Entry::Unavailable);
    }
    if parts.len() < 8 || parts.len() > 9 {
        return Some(Entry::Unavailable);
    }
    let id = parts[7];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == 9 && accrual_section(parts[8]).is_none() {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Journals))
}

fn entry_for_setup_policy(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "finance" {
        return None;
    }
    if parts.len() < 6 || parts[4] != "setup" || parts[5] != "policy" {
        return None;
    }
    if parts[2] != slug || slug.is_empty() {
        return Some(Entry::Unavailable);
    }
    if parts.len() != 6 {
        return Some(Entry::Unavailable);
    }
    Some(Entry::Section(Screen::Setup))
}

const SETUP_SECTIONS: [&str; 13] = [
    "ai",
    "asset-policies",
    "books",
    "chart",
    "checklist",
    "expenses",
    "hospitality-settings",
    "hotel-import",
    "opening",
    "profile",
    "thai-documents",
    "thai-tax",
    "tools",
];

fn entry_for_setup_index(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts.get(1) != Some(&"holdings") {
        return None;
    }
    let mut at = 3;
    match parts.get(at).copied() {
        Some("finance") => {}
        Some("branches") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
            if parts.get(at) == Some(&"departments") {
                let seg = parts.get(at + 1).copied()?;
                if !seg_ok(seg) {
                    return (parts.get(at + 2) == Some(&"finance")
                        && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
                }
                at += 2;
            }
        }
        Some("departments") => {
            let seg = parts.get(at + 1).copied()?;
            if !seg_ok(seg) {
                return (parts.get(at + 2) == Some(&"finance")
                    && parts.get(at + 3) == Some(&"setup"))
                .then_some(Entry::Unavailable);
            }
            at += 2;
        }
        _ => return None,
    }
    if parts.get(at) != Some(&"finance") || parts.get(at + 1) != Some(&"setup") {
        return None;
    }
    if parts[2] != slug || !seg_ok(slug) {
        return Some(Entry::Unavailable);
    }
    if parts.len() == at + 2 {
        return Some(Entry::Section(Screen::Setup));
    }
    let section = parts[at + 2];
    if section.is_empty() {
        return Some(Entry::Unavailable);
    }
    if section == "policy" || SETUP_SECTIONS.contains(&section) {
        return None;
    }
    Some(Entry::Unavailable)
}

fn entry_for_report_row(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "finance" {
        return Entry::Nav;
    }
    if parts.len() < 7
        || parts[4] != "accounting"
        || parts[5] != "records"
        || parts[6] != "finance_report_row"
    {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() < 8 || parts.len() > 9 {
        return Entry::Unavailable;
    }
    let id = parts[7];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == 9 && accrual_section(parts[8]).is_none() {
        return Entry::Unavailable;
    }
    Entry::Section(Screen::Reports)
}

fn entry_for_finance_group_source(path: &str, slug: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    let kind_at = parts.iter().position(|part| *part == "finance_group_source")?;
    if kind_at < 2
        || parts[kind_at - 2] != "accounting"
        || parts[kind_at - 1] != "records"
    {
        return None;
    }
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || parts.get(2) != Some(&slug)
        || !seg_ok(slug)
    {
        return Some(Entry::Unavailable);
    }
    let mut at = 3;
    if parts.get(at) == Some(&"branches") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
        if parts.get(at) == Some(&"departments") {
            if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
                return Some(Entry::Unavailable);
            }
            at += 2;
        }
    } else if parts.get(at) == Some(&"departments") {
        if !parts.get(at + 1).is_some_and(|seg| seg_ok(seg)) {
            return Some(Entry::Unavailable);
        }
        at += 2;
    }
    if parts.get(at) == Some(&"@record") {
        at += 1;
    }
    if parts.get(at) != Some(&"finance")
        || parts.get(at + 1) != Some(&"accounting")
        || parts.get(at + 2) != Some(&"records")
        || kind_at != at + 3
    {
        return Some(Entry::Unavailable);
    }
    let id_at = kind_at + 1;
    if parts.len() < id_at + 1 || parts.len() > id_at + 2 {
        return Some(Entry::Unavailable);
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Some(Entry::Unavailable);
    }
    let section = if parts.len() == id_at + 2 {
        match accrual_section(parts[id_at + 1]) {
            Some(section) => section,
            None => return Some(Entry::Unavailable),
        }
    } else {
        "overview".to_owned()
    };
    Some(Entry::Link(Link::GroupSource(id.to_owned(), section)))
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::Section(screen) => Some((*screen, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Invoice(_) => Screen::Invoice,
                Link::Journal(_) => Screen::Journal,
                Link::Payment(_) => Screen::Payment,
                Link::Refund(_) => Screen::Refund,
                Link::AccrualSchedule(..) => Screen::AccrualSchedule,
                Link::AccrualRun(..) => Screen::AccrualRun,
                Link::GroupSource(..) => Screen::GroupSource,
            },
            Some(link.clone()),
        )),
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_FINANCE_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_INVOICE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/invoice/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_JOURNAL_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/journal/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_PAYMENT_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/payment/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_ACCRUAL_SCHEDULE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/accrual_schedule/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_ACCRUAL_RUN_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/accrual_run/{id}"));
    }
    crate::select::setting("ERPX_FINANCE_REFUND_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/finance/{slug}/refund/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "fin-root",
            section { class: "fin-card", aria_label: "{title}",
                h2 { class: "fin-h2", "{title}" }
                input {
                    class: "fin-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "fin-btn fin-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value),
                    onclick: move |_| {
                        if let Some(query) = clean_id(&text.read()) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    FinanceHome(port.0, slug)
}

#[component]
fn TodayView(port: Port, slug: String) -> Element {
    TodayScreen(port.0, slug)
}

#[component]
fn InvoicesView(port: Port, slug: String) -> Element {
    InvoiceList(port.0, slug)
}

#[component]
fn InvoiceView(port: Port, slug: String, id: String) -> Element {
    InvoiceRecord(port.0, slug, id)
}

#[component]
fn JournalsView(port: Port, slug: String) -> Element {
    JournalList(port.0, slug)
}

#[component]
fn NewJournalView(port: Port, slug: String) -> Element {
    JournalCreate(port.0, slug)
}

#[component]
fn NewExpenseView(port: Port, slug: String) -> Element {
    ExpenseNew(port.0, slug)
}

#[component]
fn JournalView(port: Port, slug: String, id: String) -> Element {
    JournalRecord(port.0, slug, id)
}

#[component]
fn BankView(port: Port, slug: String) -> Element {
    BankReconciliation(port.0, slug)
}

#[component]
fn PaymentsView(port: Port, slug: String) -> Element {
    PaymentList(port.0, slug)
}

#[component]
fn PaymentView(port: Port, slug: String, id: String) -> Element {
    PaymentRecord(port.0, slug, id)
}

#[component]
fn RefundsView(port: Port, slug: String) -> Element {
    RefundList(port.0, slug)
}

#[component]
fn RefundView(port: Port, slug: String, id: String) -> Element {
    RefundRecord(port.0, slug, id)
}

#[component]
fn AccrualScheduleView(port: Port, slug: String, id: String, section: String) -> Element {
    AccrualScheduleRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn AccrualRunView(port: Port, slug: String, id: String, section: String) -> Element {
    AccrualRunRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn GroupSourceView(port: Port, slug: String, id: String, section: String) -> Element {
    GroupSourceRecordSection(port.0, slug, id, Some(section))
}

#[component]
fn ReportsView(port: Port, slug: String) -> Element {
    Reports(port.0, slug)
}

#[component]
fn SetupView(port: Port, slug: String) -> Element {
    Setup(port.0, slug)
}

#[component]
fn AppView(port: Port, slug: String) -> Element {
    FinanceApp(port.0, slug)
}

const SCREEN_TAB_IDS: [&str; 19] = [
    "fx-fin-launcher-tab-0",
    "fx-fin-launcher-tab-1",
    "fx-fin-launcher-tab-2",
    "fx-fin-launcher-tab-3",
    "fx-fin-launcher-tab-4",
    "fx-fin-launcher-tab-5",
    "fx-fin-launcher-tab-6",
    "fx-fin-launcher-tab-7",
    "fx-fin-launcher-tab-8",
    "fx-fin-launcher-tab-9",
    "fx-fin-launcher-tab-10",
    "fx-fin-launcher-tab-11",
    "fx-fin-launcher-tab-12",
    "fx-fin-launcher-tab-13",
    "fx-fin-launcher-tab-14",
    "fx-fin-launcher-tab-15",
    "fx-fin-launcher-tab-16",
    "fx-fin-launcher-tab-17",
    "fx-fin-launcher-tab-18",
];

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

#[component]
pub fn FinanceStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("FINANCE");
    let fallback = crate::select::context("FINANCE");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let resolved = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let opened = gate(resolved);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn FinancePort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance sign in required",
                    h2 { class: "fin-h2", "Sign in required" }
                    p { class: "fin-muted", "Sign in and choose a company workspace to open Finance." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let stamp = detail_stamp(&context, held_user.as_deref());
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpFinancePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(context);
        if let Some(user_id) = held_user {
            http = http.with_context_user(user_id);
        }
        let built: Arc<dyn FinancePort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port: Arc<dyn FinancePort> = memo.read().clone().1.expect("memoized finance port");
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug.clone();
    let expense_ret = raw_route(&stand.slug).and_then(|raw| expense_ret_href(&raw, &slug));
    let linked_screen = match &entry {
        Entry::Section(screen) => *screen,
        Entry::Link(Link::Invoice(_)) => Screen::Invoice,
        Entry::Link(Link::Journal(_)) => Screen::Journal,
        Entry::Link(Link::Payment(_)) => Screen::Payment,
        Entry::Link(Link::Refund(_)) => Screen::Refund,
        Entry::Link(Link::AccrualSchedule(..)) => Screen::AccrualSchedule,
        Entry::Link(Link::AccrualRun(..)) => Screen::AccrualRun,
        Entry::Link(Link::GroupSource(..)) => Screen::GroupSource,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_invoice = match &entry {
        Entry::Link(Link::Invoice(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_journal = match &entry {
        Entry::Link(Link::Journal(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payment = match &entry {
        Entry::Link(Link::Payment(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_refund = match &entry {
        Entry::Link(Link::Refund(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_accrual_schedule = match &entry {
        Entry::Link(Link::AccrualSchedule(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_accrual_run = match &entry {
        Entry::Link(Link::AccrualRun(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_group_source = match &entry {
        Entry::Link(Link::GroupSource(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut tab_focus = use_signal(|| 0usize);
    let mut invoice_text = use_signal(|| linked_invoice.clone().unwrap_or_default());
    let mut invoice_id = use_signal(|| linked_invoice.clone());
    let mut journal_text = use_signal(|| linked_journal.clone().unwrap_or_default());
    let mut journal_id = use_signal(|| linked_journal.clone());
    let mut payment_text = use_signal(|| linked_payment.clone().unwrap_or_default());
    let mut payment_id = use_signal(|| linked_payment.clone());
    let mut refund_text = use_signal(|| linked_refund.clone().unwrap_or_default());
    let mut refund_id = use_signal(|| linked_refund.clone());
    let mut accrual_schedule_text = use_signal(|| {
        linked_accrual_schedule
            .clone()
            .map(|(id, _)| id)
            .unwrap_or_default()
    });
    let mut accrual_schedule_id =
        use_signal(|| linked_accrual_schedule.clone().map(|(id, _)| id));
    let mut accrual_schedule_section =
        use_signal(|| linked_accrual_schedule.clone().map(|(_, section)| section));
    let mut accrual_run_text =
        use_signal(|| linked_accrual_run.clone().map(|(id, _)| id).unwrap_or_default());
    let mut accrual_run_id = use_signal(|| linked_accrual_run.clone().map(|(id, _)| id));
    let mut accrual_run_section =
        use_signal(|| linked_accrual_run.clone().map(|(_, section)| section));
    let mut group_source_text =
        use_signal(|| linked_group_source.clone().map(|(id, _)| id).unwrap_or_default());
    let mut group_source_id = use_signal(|| linked_group_source.clone().map(|(id, _)| id));
    let mut group_source_section =
        use_signal(|| linked_group_source.clone().map(|(_, section)| section));
    let mut seen_entry = use_signal(|| entry.clone());
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Invoice(id)) => {
                        invoice_text.set(id.clone());
                        invoice_id.set(Some(id));
                    }
                    Some(Link::Journal(id)) => {
                        journal_text.set(id.clone());
                        journal_id.set(Some(id));
                    }
                    Some(Link::Payment(id)) => {
                        payment_text.set(id.clone());
                        payment_id.set(Some(id));
                    }
                    Some(Link::Refund(id)) => {
                        refund_text.set(id.clone());
                        refund_id.set(Some(id));
                    }
                    Some(Link::AccrualSchedule(id, section)) => {
                        accrual_schedule_text.set(id.clone());
                        accrual_schedule_id.set(Some(id));
                        accrual_schedule_section.set(Some(section));
                    }
                    Some(Link::AccrualRun(id, section)) => {
                        accrual_run_text.set(id.clone());
                        accrual_run_id.set(Some(id));
                        accrual_run_section.set(Some(section));
                    }
                    Some(Link::GroupSource(id, section)) => {
                        group_source_text.set(id.clone());
                        group_source_id.set(Some(id));
                        group_source_section.set(Some(section));
                    }
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_invoice = invoice_id.read().clone();
    let open_journal = journal_id.read().clone();
    let open_payment = payment_id.read().clone();
    let open_refund = refund_id.read().clone();
    let open_accrual_schedule = accrual_schedule_id.read().clone();
    let open_accrual_schedule_section = accrual_schedule_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_accrual_run = accrual_run_id.read().clone();
    let open_accrual_run_section = accrual_run_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let open_group_source = group_source_id.read().clone();
    let open_group_source_section = group_source_section
        .read()
        .clone()
        .unwrap_or_else(|| "overview".to_owned());
    let invoice_key = detail_key(
        "invoice",
        open_invoice.as_deref().unwrap_or_default(),
        &stamp,
    );
    let journal_key = detail_key(
        "journal",
        open_journal.as_deref().unwrap_or_default(),
        &stamp,
    );
    let payment_key = detail_key(
        "payment",
        open_payment.as_deref().unwrap_or_default(),
        &stamp,
    );
    let refund_key = detail_key(
        "refund",
        open_refund.as_deref().unwrap_or_default(),
        &stamp,
    );
    let accrual_schedule_key = detail_key(
        "accrual_schedule",
        open_accrual_schedule.as_deref().unwrap_or_default(),
        &stamp,
    );
    let accrual_run_key = detail_key(
        "accrual_run",
        open_accrual_run.as_deref().unwrap_or_default(),
        &stamp,
    );
    let group_source_key = detail_key(
        "group_source",
        open_group_source.as_deref().unwrap_or_default(),
        &stamp,
    );
    let view = Port(port);
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}-{stamp}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Today => rsx! {
            div { key: "{Screen::Today.key()}-{stamp}",
                TodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoices => rsx! {
            div { key: "{Screen::Invoices.key()}-{stamp}",
                InvoicesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoice => rsx! {
            { lookup("Invoice", "Open invoice", invoice_text, invoice_id) }
            if let Some(id) = &open_invoice {
                div { key: "{invoice_key}",
                    InvoiceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Journals => rsx! {
            div { key: "{Screen::Journals.key()}-{stamp}",
                JournalsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewJournal => rsx! {
            div { key: "{Screen::NewJournal.key()}-{stamp}",
                NewJournalView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewExpense => rsx! {
            div { key: "{Screen::NewExpense.key()}-{stamp}",
                if let Some(href) = &expense_ret {
                    a { class: "fin-btn fin-btn-ghost", href: "{href}", "\u{2190} My work" }
                }
                NewExpenseView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Journal => rsx! {
            { lookup("Journal", "Open journal", journal_text, journal_id) }
            if let Some(id) = &open_journal {
                div { key: "{journal_key}",
                    JournalView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Bank => rsx! {
            div { key: "{Screen::Bank.key()}-{stamp}",
                BankView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payments => rsx! {
            div { key: "{Screen::Payments.key()}-{stamp}",
                PaymentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payment => rsx! {
            { lookup("Payment", "Open payment", payment_text, payment_id) }
            if let Some(id) = &open_payment {
                div { key: "{payment_key}",
                    PaymentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Refunds => rsx! {
            div { key: "{Screen::Refunds.key()}-{stamp}",
                RefundsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Refund => rsx! {
            { lookup("Refund", "Open refund", refund_text, refund_id) }
            if let Some(id) = &open_refund {
                div { key: "{refund_key}",
                    RefundView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::AccrualSchedule => rsx! {
            { lookup("Accrual schedule", "Open accrual schedule", accrual_schedule_text, accrual_schedule_id) }
            if let Some(id) = &open_accrual_schedule {
                div { key: "{accrual_schedule_key}",
                    AccrualScheduleView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_schedule_section.clone() }
                }
            }
        },
        Screen::AccrualRun => rsx! {
            { lookup("Accrual run", "Open accrual run", accrual_run_text, accrual_run_id) }
            if let Some(id) = &open_accrual_run {
                div { key: "{accrual_run_key}",
                    AccrualRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_run_section.clone() }
                }
            }
        },
        Screen::GroupSource => rsx! {
            { lookup("Retained group journal", "Open retained group journal", group_source_text, group_source_id) }
            if let Some(id) = &open_group_source {
                div { key: "{group_source_key}",
                    GroupSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_source_section.clone() }
                }
            }
        },
        Screen::Reports => rsx! {
            div { key: "{Screen::Reports.key()}-{stamp}",
                ReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Setup => rsx! {
            div { key: "{Screen::Setup.key()}-{stamp}",
                SetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::App => rsx! {
            div { key: "{Screen::App.key()}-{stamp}",
                AppView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "fin-tabs", aria_label: "Finance screens",
            onkeydown: move |evt| {
                let key = evt.key();
                let current = *tab_focus.read();
                if let Some(i) = rove(current, SCREEN_TAB_IDS.len(), &key) {
                    evt.prevent_default();
                    tab_focus.set(i);
                    focus_id(SCREEN_TAB_IDS[i]);
                }
            },
            for (i, tab) in Screen::all().into_iter().enumerate() {
                button {
                    key: "{tab.key()}",
                    id: SCREEN_TAB_IDS[i],
                    class: if tab == active { "fin-tab fin-tab-active" } else { "fin-tab" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onfocus: move |_| tab_focus.set(i),
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::{
        AppView, Entry, FinancePort, Gate, Link, Port, RET_DEFAULT, SCREEN_TAB_IDS, Screen,
        accrual_section, clean_id, detail_key, detail_stamp, entry_for, expense_ret_href, follow,
        gate, id_ok, pct_decode, port_scope, ret_filters, rove,
    };
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::{Element, Key, NamedKey, Props, VirtualDom, dioxus_signals, dioxus_vdom, rsx};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 19);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("INV-1"));
        assert!(id_ok("  INV-1  "));
        assert!(id_ok("journal:2026.01_1"));
        assert!(id_ok(&"x".repeat(128)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("INV\n1"));
        assert!(!id_ok("INV 1"));
        assert!(!id_ok("INV/1"));
        assert!(!id_ok(&"x".repeat(129)));
        assert_eq!(clean_id("  INV-1  ").as_deref(), Some("INV-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("INV 1"), None);
        assert_eq!(clean_id(&"x".repeat(129)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/journal/jrn-1".to_owned())),
            Entry::Link(Link::Journal("jrn-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/payment/pay-1".to_owned())),
            Entry::Link(Link::Payment("pay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/refund/ref-1".to_owned())),
            Entry::Link(Link::Refund("ref-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1?tab=pay".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn entry_links_open_accrual_records_with_overview_section() {
        let schedule = Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned());
        let run = Link::AccrualRun("run-1".to_owned(), "overview".to_owned());
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accrual_schedule/sched-1".to_owned())),
            Entry::Link(schedule.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual_schedule/sched-1/overview".to_owned())
            ),
            Entry::Link(schedule.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual-schedule/sched-1/overview".to_owned())
            ),
            Entry::Link(schedule)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accrual_run/run-1".to_owned())),
            Entry::Link(run.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual_run/run-1/overview".to_owned())
            ),
            Entry::Link(run.clone())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/finance/acme/accrual-run/run-1/overview?tab=runs".to_owned())
            ),
            Entry::Link(run)
        );
        assert_eq!(accrual_section("overview").as_deref(), Some("overview"));
        assert_eq!(accrual_section("bogus"), None);
        assert_eq!(accrual_section(""), None);
        assert_eq!(accrual_section(" overview"), None);
    }

    #[test]
    fn entry_fails_closed_on_accrual_cross_tenant_or_unknown_section() {
        for raw in [
            "/finance/other/accrual_schedule/sched-1/overview",
            "/finance/other/accrual_schedule/sched-1",
            "/finance/other/accrual_run/run-1/overview",
            "/finance/other/accrual_run/run-1",
            "/finance/acme/accrual_schedule/sched-1/bogus",
            "/finance/acme/accrual_schedule/sched-1/",
            "/finance/acme/accrual_schedule/sched-1/overview/extra",
            "/finance/acme/accrual_run/run-1/history",
            "/finance/acme/accrual_run/run-1/overview/",
            "/finance/acme/accrual_run/has space/overview",
            "/finance/acme/accrual_schedule//overview",
            "/finance/acme/invoice/inv-1/overview",
            "/finance/acme/bogus/record-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/finance/acme/accrual_run/{}/overview", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn accrual_section_navigation_switches_screens_and_fails_closed() {
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let schedule = entry_for(
            "acme",
            Some("/finance/acme/accrual_schedule/sched-1/overview".to_owned()),
        );
        let run = entry_for(
            "acme",
            Some("/finance/acme/accrual_run/run-1/overview".to_owned()),
        );
        assert_eq!(
            follow(&nav, &schedule),
            Some((
                Screen::AccrualSchedule,
                Some(Link::AccrualSchedule("sched-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&schedule, &run),
            Some((
                Screen::AccrualRun,
                Some(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&schedule, &schedule), None);
        let foreign = entry_for(
            "acme",
            Some("/finance/other/accrual_run/run-1/overview".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&schedule, &foreign), None);
        assert_eq!(
            follow(&foreign, &run),
            Some((
                Screen::AccrualRun,
                Some(Link::AccrualRun("run-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn accrual_views_render_record_sections_through_typed_port() {
        let source = include_str!("finance.rs");
        let schedule_at = source.find("fn AccrualScheduleView").expect("schedule view");
        let schedule_view = &source[schedule_at..];
        let schedule_end = schedule_view.find("fn AccrualRunView").expect("run view");
        assert!(schedule_view[..schedule_end]
            .contains("AccrualScheduleRecordSection(port.0, slug, id, Some(section))"));
        let run_at = source.find("fn AccrualRunView").expect("run view");
        let run_view = &source[run_at..];
        let run_end = run_view.find("#[cfg(test)]").expect("tests");
        assert!(
            run_view[..run_end].contains("AccrualRunRecordSection(port.0, slug, id, Some(section))")
        );
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::AccrualSchedule =>"));
        assert!(mount.contains("Screen::AccrualRun =>"));
        assert!(mount.contains("AccrualScheduleView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_schedule_section.clone() }"));
        assert!(mount.contains("AccrualRunView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_accrual_run_section.clone() }"));
        assert!(mount.contains("Entry::Link(Link::AccrualSchedule(id, section))"));
        assert!(mount.contains("Entry::Link(Link::AccrualRun(id, section))"));
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance//acme/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/finance/acme/journal/{}", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn entry_section_links_open_matching_launcher_screens() {
        assert_eq!(
            entry_for("acme", Some("/finance/acme/today".to_owned())),
            Entry::Section(Screen::Today)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoices".to_owned())),
            Entry::Section(Screen::Invoices)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoices?status=draft".to_owned())),
            Entry::Section(Screen::Invoices)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting?status=draft".to_owned())),
            Entry::Section(Screen::Journals)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/payments".to_owned())),
            Entry::Section(Screen::Payments)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bank".to_owned())),
            Entry::Section(Screen::Bank)
        );
        assert_eq!(
            entry_for("acme", Some("/finance/other/today".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/close".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice".to_owned())),
            Entry::Unavailable
        );
    }

    #[test]
    fn expense_new_deep_links_open_creation_in_the_matching_workspace() {
        let created = Entry::Section(Screen::NewExpense);
        for raw in [
            "/holdings/acme/finance/documents/expenses/new",
            "/holdings/acme/finance/documents/expenses/new?from=work",
            "/finance/acme/documents/expenses/new",
            "/finance/acme/documents/expenses/new#merchant",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                created,
                "{raw}"
            );
        }
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &created),
            Some((Screen::NewExpense, None))
        );
        assert_eq!(follow(&created, &created), None);
        assert_eq!(
            follow(&created, &nav),
            Some((Screen::Home, None))
        );
    }

    #[test]
    fn expense_new_scoped_holdings_deep_links_open_in_matching_workspace() {
        let created = Entry::Section(Screen::NewExpense);
        for raw in [
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new?from=work",
            "/holdings/acme/branches/bangkok/finance/documents/expenses/new",
            "/holdings/acme/departments/sales/finance/documents/expenses/new",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                created,
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/branches/bangkok/departments/sales/finance/documents/expenses/new",
            "/holdings/acme/branches//finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments//finance/documents/expenses/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/other/new",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new/extra",
            "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/documents/expenses/new".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//documents/expenses/new".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/bangkok/sales/documents/expenses/new".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/bangkok/departments/sales/finance/documents"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let scoped = entry_for(
            "acme",
            Some(
                "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&nav, &scoped), Some((Screen::NewExpense, None)));
    }

    #[test]
    fn expense_new_deep_link_fails_closed_on_cross_tenant_or_malformed_paths() {
        for raw in [
            "/holdings/other/finance/documents/expenses/new",
            "/finance/other/documents/expenses/new",
            "/holdings/acme/finance/documents/expenses/New",
            "/finance/acme/documents/expenses/new/",
            "/holdings/acme/finance/documents/expenses/new/",
            "/holdings/acme/finance/documents/expenses/new/extra",
            "/finance/acme/documents/expenses/new/extra",
            "/finance/acme/documents/expenses/%6eew",
            "/holdings/acme/finance/documents/expenses/%6eew",
            "/finance/acme/documents/expenses",
            "/holdings/acme/finance/documents/expenses",
            "/finance/acme/documents/expenses/e-1/overview",
            "/holdings/acme/finance/documents/expenses/e-1/overview",
            "/finance/acme/documents/other/new",
            "/holdings/acme/finance/documents/other/new",
            "/holdings//finance/documents/expenses/new",
            "/finance//acme/documents/expenses/new",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let created = entry_for(
            "acme",
            Some("/finance/acme/documents/expenses/new".to_owned()),
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/finance/documents/expenses/new".to_owned()),
        );
        assert_eq!(follow(&created, &foreign), None);
        assert_eq!(
            follow(&foreign, &created),
            Some((Screen::NewExpense, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/sales/documents/expenses/new".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/documents".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn expense_new_holdings_documents_unknown_kind_fails_closed_not_nav() {
        for raw in [
            "/holdings/acme/finance/documents/other/new",
            "/holdings/acme/finance/documents/other",
            "/holdings/acme/finance/documents/other/new/extra",
            "/holdings/acme/finance/documents/expenses2/new",
            "/holdings/other/finance/documents/other/new",
            "/holdings/acme/finance/documents//new",
            "/holdings/acme/finance/documents/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/finance/documents".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/finance/documents/expenses/new".to_owned())
            ),
            Entry::Section(Screen::NewExpense)
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/documents/other/new".to_owned())
                )
            ),
            None
        );
    }

    #[test]
    fn expense_new_view_opens_only_after_gate_with_context_and_no_write() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn NewExpenseView").expect("expense view");
        let view = &source[view_at..];
        let view_end = view.find("fn JournalView").expect("journal view");
        let view = &view[..view_end];
        assert!(view.contains("ExpenseNew(port.0, slug)"));
        assert!(!view.contains("writes nothing"));
        assert!(!view.contains("Create expense"));
        assert!(!view.contains("spawn("));
        assert!(!view.contains(".post("));
        assert!(!view.contains("HttpFinancePort"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::NewExpense =>").expect("expense screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Gate::SignInRequired"));
        assert!(mount.contains(
            "NewExpenseView { port: view.clone(), slug: slug.clone() }"
        ));
        assert!(mount.contains("{Screen::NewExpense.key()}-{stamp}"));
        assert!(mount.contains("Entry::Section(screen) => *screen"));
    }

    #[test]
    fn section_navigation_switches_screens_and_back_returns_home() {
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        let today = entry_for("acme", Some("/finance/acme/today".to_owned()));
        let bank = entry_for("acme", Some("/finance/acme/bank".to_owned()));
        assert_eq!(follow(&nav, &today), Some((Screen::Today, None)));
        assert_eq!(follow(&today, &bank), Some((Screen::Bank, None)));
        assert_eq!(follow(&bank, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&today, &today), None);
        let foreign = entry_for("acme", Some("/finance/other/bank".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&today, &foreign), None);
        let invoice = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        assert_eq!(
            follow(&today, &invoice),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned()))))
        );
    }

    #[test]
    fn canonical_report_row_links_open_reports_in_the_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/finance_report_row/row-1";
        let reports = Entry::Section(Screen::Reports);
        assert_eq!(entry_for("acme", Some(base.to_owned())), reports);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            reports
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=rows"))),
            reports
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/reports".to_owned())),
            reports
        );
        assert_eq!(
            follow(&Entry::Nav, &reports),
            Some((Screen::Reports, None))
        );
        assert_eq!(follow(&reports, &reports), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &entry_for("acme", Some(format!("{base}/overview")))),
            Some((Screen::Reports, None))
        );
    }

    #[test]
    fn canonical_report_row_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_report_row/row-1/overview",
            "/holdings/other/finance/accounting/records/finance_report_row/row-1",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/history",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/",
            "/holdings/acme/finance/accounting/records/finance_report_row/",
            "/holdings/acme/finance/accounting/records/finance_report_row",
            "/holdings/acme/finance/accounting/records/finance_report_row/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/ row-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_report_row//overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_row/row-1/over%76iew",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_report_row/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_report_row/row-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Reports, None))
        );
    }

    #[test]
    fn canonical_report_row_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/finance/other/records/finance_report_row/row-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_aging_bucket_links_open_accounting_in_the_matching_workspace() {
        let base = "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1";
        let accounting = Entry::Section(Screen::Journals);
        assert_eq!(entry_for("acme", Some(base.to_owned())), accounting);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            accounting
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=rows"))),
            accounting
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/accounting".to_owned())),
            accounting
        );
        assert_eq!(
            follow(&Entry::Nav, &accounting),
            Some((Screen::Journals, None))
        );
        assert_eq!(follow(&accounting, &accounting), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &entry_for("acme", Some(format!("{base}/overview")))),
            Some((Screen::Journals, None))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_aging_bucket(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_aging_bucket(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Journals))"));
    }

    #[test]
    fn canonical_aging_bucket_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/aging_bucket/bucket-1/overview",
            "/holdings/other/finance/accounting/records/aging_bucket/bucket-1",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/history",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/Overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview ",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview/extra",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview/",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/",
            "/holdings/acme/finance/accounting/records/aging_bucket/",
            "/holdings/acme/finance/accounting/records/aging_bucket",
            "/holdings/acme/finance/accounting/records/aging_bucket/has space/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/ bucket-1/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1 /overview",
            "/holdings/acme/finance/accounting/records/aging_bucket//overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket%2F1/overview",
            "/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/over%76iew",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/aging_bucket/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/aging_bucket/bucket-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Journals, None))
        );
    }

    #[test]
    fn canonical_aging_bucket_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_report_snapshot/snap-1/overview",
            "/holdings/acme/finance/other/records/aging_bucket/bucket-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_finance_group_source_links_open_group_source_in_all_scopes() {
        let link = Entry::Link(Link::GroupSource(
            "src-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview?tab=rows",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments/sales/finance/accounting/records/finance_group_source/src-1",
            "/holdings/acme/branches/bangkok/departments/sales/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/@record/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/@record/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/departments/sales/@record/finance/accounting/records/finance_group_source/src-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &link),
            Some((
                Screen::GroupSource,
                Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&link, &link), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(&nav, &link),
            Some((
                Screen::GroupSource,
                Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_finance_group_source(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_finance_group_source(path, slug)"));
    }

    #[test]
    fn canonical_finance_group_source_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/other/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/../finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/main%2Fevil/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/departments//finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/departments/sales/branches/bangkok/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/branches/east/finance/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/branches/bangkok/finance/accounting/records/finance_group_source/src-1/history",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/Overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview ",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview/extra",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview/",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/",
            "/holdings/acme/finance/accounting/records/finance_group_source/",
            "/holdings/acme/finance/accounting/records/finance_group_source",
            "/holdings/acme/finance/accounting/records/finance_group_source/has space/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/ src-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1 /overview",
            "/holdings/acme/finance/accounting/records/finance_group_source//overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src%2F1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_source/src-1/over%76iew",
            "/holdings/acme/finance/@record/accounting/records/finance_group_source/src-1/overview",
            "/holdings/acme/@record/@record/finance/accounting/records/finance_group_source/src-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/finance/accounting/records/finance_group_source/{}/overview",
                    "x".repeat(129)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/accounting/records/finance_group_source/src-1/overview".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/accounting/records/finance_group_source/src-1/overview".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::GroupSource,
                Some(Link::GroupSource("src-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_finance_group_source_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/accounting/records/invoice/inv-1/overview",
            "/holdings/acme/finance/accounting/records/finance_group_sources/src-1/overview",
            "/holdings/acme/finance/other/records/finance_group_source/src-1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn group_source_view_renders_actual_presenter_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn GroupSourceView").expect("group source view");
        let view = &source[view_at..];
        let end = view.find("#[cfg(test)]").expect("tests");
        assert!(
            view[..end].contains("GroupSourceRecordSection(port.0, slug, id, Some(section))")
        );
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::GroupSource =>").expect("group source screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::GroupSource =>"));
        assert!(mount.contains("GroupSourceView { port: view.clone(), slug: slug.clone(), id: id.clone(), section: open_group_source_section.clone() }"));
        assert!(mount.contains("{group_source_key}"));
        assert!(source.contains("Entry::Link(Link::GroupSource(id, section))"));
        assert!(source.contains("use erpx_finance_product_ui::screens::GroupSourceRecordSection;"));
    }

    #[test]
    fn canonical_setup_policy_links_open_setup_in_the_matching_workspace() {
        let setup = Entry::Section(Screen::Setup);
        for raw in [
            "/holdings/acme/finance/setup/policy",
            "/holdings/acme/finance/setup/policy?chart=chart-1",
            "/holdings/acme/finance/setup/policy#policy",
            "/finance/acme/setup/policy",
            "/finance/acme/setup/policy?step=policy",
            "/finance/acme/setup",
            "/finance/acme/setup?step=policy",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), setup, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &setup),
            Some((Screen::Setup, None))
        );
        assert_eq!(follow(&setup, &setup), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/setup/policy".to_owned())
                )
            ),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_policy_fails_closed_on_bad_slug_or_section() {
        for raw in [
            "/holdings/other/finance/setup/policy",
            "/holdings/acme/finance/setup/policy/extra",
            "/holdings/acme/finance/setup/policy/",
            "/holdings/acme/finance/setup/policy/overview",
            "/finance/other/setup/policy",
            "/finance/acme/setup/policy/extra",
            "/finance/acme/setup/policy/",
            "/finance/acme/setup/chart",
            "/finance/acme/setup/books",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup/policy".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/finance//setup/policy".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup/policy".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_policy_preserves_nav_for_unrelated_holdings_paths() {
        for raw in [
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/acme/finance/setup/chart",
            "/holdings/acme/finance/setup/books",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn setup_view_renders_actual_setup_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn SetupView").expect("setup view");
        let view = &source[view_at..];
        let end = view.find("fn AppView").expect("app view");
        assert!(view[..end].contains("Setup(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        let gate_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let screen_at = mount.find("Screen::Setup =>").expect("setup screen");
        assert!(gate_at < entry_at && entry_at < screen_at);
        assert!(mount.contains("Screen::Setup =>"));
        assert!(mount.contains("SetupView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Setup.key()}-{stamp}"));
        assert!(source.contains("FinanceTab::Setup => Screen::Setup"));
        assert!(source.contains("entry_for_setup_policy(path, slug)"));
    }

    #[test]
    fn canonical_setup_index_links_open_setup_in_all_valid_scopes() {
        let setup = Entry::Section(Screen::Setup);
        for raw in [
            "/holdings/acme/finance/setup",
            "/holdings/acme/finance/setup?step=checklist",
            "/holdings/acme/finance/setup?step=chart&chart=chart-1",
            "/holdings/acme/finance/setup#setup",
            "/holdings/acme/branches/bangkok/finance/setup",
            "/holdings/acme/departments/sales/finance/setup?step=policy",
            "/holdings/acme/branches/bangkok/departments/sales/finance/setup",
            "/finance/acme/setup",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), setup, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &setup),
            Some((Screen::Setup, None))
        );
        assert_eq!(follow(&setup, &setup), None);
        let nav = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(
            follow(
                &nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/finance/setup".to_owned())
                )
            ),
            Some((Screen::Setup, None))
        );
        let source = include_str!("finance.rs");
        assert!(source.contains("fn entry_for_setup_index(path: &str, slug: &str) -> Option<Entry>"));
        assert!(source.contains("entry_for_setup_index(path, slug)"));
        assert!(source.contains("Some(Entry::Section(Screen::Setup))"));
    }

    #[test]
    fn canonical_setup_index_fails_closed_on_bad_slug_scope_or_section() {
        for raw in [
            "/holdings/other/finance/setup",
            "/holdings/other/branches/bangkok/finance/setup",
            "/holdings/other/departments/sales/finance/setup",
            "/holdings/acme/branches//finance/setup",
            "/holdings/acme/branches/../finance/setup",
            "/holdings/acme/departments//finance/setup",
            "/holdings/acme/branches/bangkok/departments//finance/setup",
            "/holdings/acme/finance/setup/",
            "/holdings/acme/finance/setup/bogus",
            "/holdings/acme/finance/setup/policyx",
            "/holdings/acme/branches/bangkok/finance/setup/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings//finance/setup".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//finance/setup".to_owned())),
            Entry::Unavailable
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/finance/setup".to_owned()),
        );
        assert_eq!(follow(&valid, &Entry::Unavailable), None);
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Setup, None))
        );
    }

    #[test]
    fn canonical_setup_index_preserves_nav_for_sibling_and_unrelated_paths() {
        for raw in [
            "/holdings/acme/finance/setup/chart",
            "/holdings/acme/finance/setup/books",
            "/holdings/acme/finance/setup/profile",
            "/holdings/acme/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/@record/finance/setup/thai-documents/doc-1/overview",
            "/holdings/acme/sales/documents/quote/q1/overview",
            "/holdings/other/sales/documents/quote/q1/overview",
            "/holdings/acme/branches/bangkok/sales/documents/quote/q1/overview",
            "/holdings/acme",
            "/holdings/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
    }

    #[test]
    fn reports_view_renders_actual_reports_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn ReportsView").expect("reports view");
        let view = &source[view_at..];
        let end = view.find("fn AppView").expect("app view");
        assert!(view[..end].contains("Reports(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Reports =>"));
        assert!(mount.contains("ReportsView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Reports.key()}-{stamp}"));
        assert!(source.contains("FinanceTab::Reports => Screen::Reports"));
        assert!(source.contains("entry_for_report_row(path, slug)"));
    }

    #[test]
    fn today_view_renders_shared_today_screen_through_typed_port() {
        let source = include_str!("finance.rs");
        let view_at = source.find("fn TodayView").expect("today view");
        let view = &source[view_at..];
        let end = view.find("#[cfg(test)]").expect("tests");
        assert!(view[..end].contains("TodayScreen(port.0, slug)"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..];
        let mount_end = mount.find("#[cfg(test)]").expect("tests");
        let mount = &mount[..mount_end];
        assert!(mount.contains("Screen::Today =>"));
        assert!(mount.contains("TodayView { port: view.clone(), slug: slug.clone() }"));
        assert!(mount.contains("{Screen::Today.key()}-{stamp}"));
        assert!(mount.contains("Entry::Section(screen) => *screen"));
    }

    #[test]
    fn same_window_navigation_follows_new_entry_and_keeps_manual_picks() {
        let first = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        let journal = entry_for("acme", Some("/finance/acme/journal/jrn-1".to_owned()));
        assert_eq!(
            follow(&first, &journal),
            Some((Screen::Journal, Some(Link::Journal("jrn-1".to_owned()))))
        );
        let payment = entry_for("acme", Some("/finance/acme/payment/pay-1".to_owned()));
        assert_eq!(
            follow(&first, &payment),
            Some((Screen::Payment, Some(Link::Payment("pay-1".to_owned()))))
        );
        let refund = entry_for("acme", Some("/finance/acme/refund/ref-1".to_owned()));
        assert_eq!(
            follow(&first, &refund),
            Some((Screen::Refund, Some(Link::Refund("ref-1".to_owned()))))
        );
        let root = entry_for("acme", Some("/finance/acme".to_owned()));
        assert_eq!(follow(&journal, &root), Some((Screen::Home, None)));
        assert_eq!(follow(&first, &first), None);
        assert_eq!(follow(&Entry::Nav, &Entry::Nav), None);
        let foreign = entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&first, &foreign), None);
        let malformed = entry_for("acme", Some("/finance/acme/invoice/has space".to_owned()));
        assert_eq!(malformed, Entry::Unavailable);
        assert_eq!(follow(&first, &malformed), None);
        assert_eq!(
            follow(&foreign, &first),
            Some((Screen::Invoice, Some(Link::Invoice("inv-1".to_owned()))))
        );
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("finance.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&stand.slug, raw_route(&stand.slug))").expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        assert!(!mount.contains("watched"));
        let first = entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/finance/acme/journal/jrn-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Journal, Some(Link::Journal("jrn-2".to_owned()))))
        );
    }

    #[test]
    fn rove_arrow_down_and_right_move_to_the_next_tab() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(0, 3, &down), Some(1));
        assert_eq!(rove(1, 3, &down), Some(2));
        assert_eq!(rove(0, 3, &right), Some(1));
        assert_eq!(rove(1, 3, &right), Some(2));
    }

    #[test]
    fn rove_arrow_down_and_right_wrap_from_the_last_tab_to_the_first() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(2, 3, &down), Some(0));
        assert_eq!(rove(2, 3, &right), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_move_to_the_previous_tab() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(2, 3, &up), Some(1));
        assert_eq!(rove(1, 3, &left), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_wrap_from_the_first_tab_to_the_last() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(0, 3, &up), Some(2));
        assert_eq!(rove(0, 3, &left), Some(2));
    }

    #[test]
    fn rove_home_and_end_move_to_the_first_and_last_tab() {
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
    fn rove_on_empty_and_single_tab_groups() {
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
    fn rove_walks_the_screen_tab_bar_and_back() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let mut current = 0usize;

        for expected in (1..SCREEN_TAB_IDS.len()).chain([0]) {
            current = rove(current, SCREEN_TAB_IDS.len(), &down).unwrap();
            assert_eq!(current, expected);
        }
        for expected in (0..SCREEN_TAB_IDS.len()).rev() {
            current = rove(current, SCREEN_TAB_IDS.len(), &up).unwrap();
            assert_eq!(current, expected);
        }
    }

    #[test]
    fn standalone_mount_bootstraps_its_port_before_rendering_tiles() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(
            !mount.contains("crate::select::live_context"),
            "mount-only live snapshot must not return"
        );
        let resolved = mount.find("resolve_context").expect("resolved context");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpFinancePort::new").expect("port");
        let tiles = mount.find("HomeView").expect("tiles");
        assert!(boot < resolved && resolved < gate_at && gate_at < port_at && port_at < tiles);
        assert!(mount.contains("gate(resolved)"));
        assert!(mount.contains("HttpFinancePort::new"));
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        assert!(!mount.contains("let Some(port)"));
        assert!(!mount.contains("standalone_finance_port"));
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(mount.contains(
            "let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        let memo_at = mount.find("let mut memo = use_signal({").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        assert!(gate_at < memo_at && memo_at < gate_return_at);
        assert!(gate_return_at < build_at && build_at < port_at);
        assert_eq!(mount.matches("Arc::new(http)").count(), 1);
        assert!(mount.contains("memoized finance port"));
        assert!(mount.contains("let scope = scoped.expect(\"open gate carries a port scope\");"));
        assert!(!mount.contains("let port: Arc<dyn FinancePort> = Arc::new(http);"));
    }

    #[test]
    fn port_scope_stable_until_user_header_or_context_changes() {
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let headers = vec![("cookie".to_owned(), "session-a".to_owned())];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, Some("u-2"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &[("cookie".to_owned(), "session-b".to_owned())],
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("https://api.example.test", "acme", &headers, &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "beacon", &headers, &context, Some("u-1"))
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            context.clone().with_proof("proof-b"),
            context.clone().with_module("other"),
            context.clone().with_destination("other"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn denied_finance_session_never_falls_back_to_the_env_context() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let forbidden = Err(erpx_client::HttpError::Status {
            status: 403,
            code: "HTTP_ERROR".to_owned(),
            message: "denied".to_owned(),
        });
        let denied = crate::select::bootstrap_result_denied(&forbidden, None, false, false);
        assert!(denied);
        for live in [None, Some(fallback.clone())] {
            let resolved =
                crate::select::resolve_context(live, Some(fallback.clone()), denied);
            assert_eq!(resolved, Err(()));
            assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        }
        let offline = Err(erpx_client::HttpError::Transport(
            "connection refused".to_owned(),
        ));
        let admitted = crate::select::bootstrap_result_denied(&offline, None, false, false);
        assert!(!admitted);
        let resolved =
            crate::select::resolve_context(None, Some(fallback.clone()), admitted);
        assert_eq!(resolved, Ok(Some(fallback.clone())));
        let Gate::Open(open) = gate(resolved.ok().flatten()) else {
            panic!("admitted fallback context must open the gate");
        };
        assert_eq!(open, fallback);
        assert_eq!(
            detail_stamp(&open, Some("u-1")),
            detail_stamp(&fallback, Some("u-1"))
        );
        let Gate::Open(live_open) = gate(
            crate::select::resolve_context(Some(fallback.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten(),
        ) else {
            panic!("admitted live context must open the gate");
        };
        assert_eq!(live_open, fallback);
        assert_eq!(
            detail_stamp(&live_open, Some("u-1")),
            detail_stamp(&fallback, Some("u-1"))
        );
    }

    #[test]
    fn changed_context_stamps_fail_closed() {
        let live = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for fallback in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            ),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            ),
        ] {
            let fallback = fallback.expect("context");
            let resolved =
                crate::select::resolve_context(Some(live.clone()), Some(fallback), false);
            assert_eq!(resolved, Err(()));
            assert_eq!(gate(resolved.ok().flatten()), Gate::SignInRequired);
        }
        let resolved =
            crate::select::resolve_context(Some(live.clone()), Some(live.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(resolved) else {
            panic!("unchanged live and fallback stamps must open the gate");
        };
        assert_eq!(open, live);
        assert_eq!(
            detail_stamp(&open, Some("u-1")),
            detail_stamp(&live, Some("u-1"))
        );
    }

    #[test]
    fn screen_tab_button_ids_are_unique_for_every_tab() {
        assert_eq!(SCREEN_TAB_IDS.len(), Screen::all().len());
        let mut seen = std::collections::HashSet::new();
        for id in SCREEN_TAB_IDS {
            assert!(
                id.starts_with("fx-fin-launcher-tab-"),
                "tab id {id} lacks fx-fin-launcher-tab- prefix"
            );
            assert!(seen.insert(id), "duplicate screen tab id {id}");
        }
    }

    #[test]
    fn detail_stamp_changes_with_role_or_user_and_is_stable_otherwise() {
        let base = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let stamp = detail_stamp(&base, Some("u-1"));
        assert_eq!(stamp, detail_stamp(&base, Some("u-1")));
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                None,
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                None,
            )
            .expect("context"),
        ] {
            assert_ne!(stamp, detail_stamp(&changed, Some("u-1")));
        }
        assert_ne!(stamp, detail_stamp(&base, Some("u-2")));
        assert_ne!(stamp, detail_stamp(&base, None));
        let left = erpx_client::Context::new(
            "co-a",
            "b",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let right = erpx_client::Context::new(
            "co",
            "a-b",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        assert_ne!(
            detail_stamp(&left, Some("u-1")),
            detail_stamp(&right, Some("u-1"))
        );
        assert_ne!(
            detail_stamp(&base.clone().with_module("fin-a"), Some("u-1")),
            detail_stamp(&base.clone().with_module("fin-b"), Some("u-1"))
        );
        assert_ne!(
            detail_stamp(&base.clone().with_destination("dest-a"), Some("u-1")),
            detail_stamp(&base.clone().with_destination("dest-b"), Some("u-1"))
        );
        assert_ne!(
            stamp,
            detail_stamp(&base.clone().with_proof("proof-a"), Some("u-1"))
        );
        assert_eq!(
            detail_stamp(&base.clone().with_proof("proof-a"), Some("u-1")),
            detail_stamp(&base.clone().with_proof("proof-b"), Some("u-1"))
        );
    }

    #[test]
    fn deep_link_ledger_remounts_on_new_assignment_after_bootstrap() {
        let bootstrap = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let entry = entry_for(
            "acme",
            Some("/finance/acme/journal/jrn-1".to_owned()),
        );
        let Entry::Link(Link::Journal(id)) = &entry else {
            panic!("journal deep link must open a journal");
        };
        assert_eq!(id, "jrn-1");
        let stamp = detail_stamp(&bootstrap, Some("u-1"));
        assert_eq!(stamp, detail_stamp(&bootstrap, Some("u-1")));
        let ledger_key = format!("{}-{stamp}", Screen::Journals.key());
        let record_key = detail_key("journal", id, &stamp);
        assert_eq!(
            record_key,
            detail_key("journal", id, &detail_stamp(&bootstrap, Some("u-1")))
        );
        assert_eq!(
            ledger_key,
            format!(
                "{}-{}",
                Screen::Journals.key(),
                detail_stamp(&bootstrap, Some("u-1"))
            )
        );
        for changed in [
            erpx_client::Context::new(
                "co-other",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-9",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                5,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                3,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let next = detail_stamp(&changed, Some("u-1"));
            assert_ne!(record_key, detail_key("journal", id, &next));
            assert_ne!(ledger_key, format!("{}-{next}", Screen::Journals.key()));
        }
        assert_ne!(
            record_key,
            detail_key("journal", id, &detail_stamp(&bootstrap, Some("u-2")))
        );
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("detail_stamp(&context, held_user.as_deref())"));
        assert!(mount.contains("detail_key(\n        \"journal\""));
        assert!(mount.contains("key: \"{journal_key}\""));
        assert!(mount.contains("detail_key(\n        \"invoice\""));
        assert!(mount.contains("detail_key(\n        \"payment\""));
        assert!(mount.contains("detail_key(\n        \"refund\""));
        assert!(mount.contains("{Screen::Journals.key()}-{stamp}"));
        assert!(!mount.contains("port.read()"));
        assert!(!mount.contains("key: \"fin-journal-{id}\""));
        assert!(!mount.contains("key: \"fin-invoice-{id}\""));
    }

    struct Offline(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl erpx_client::Transport for Offline {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }

        fn post(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }

        fn patch(
            &self,
            url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().expect("urls lock").push(url.to_owned());
            Err("offline".to_owned())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SharedProps {
        port: Port,
        slug: String,
    }

    fn shared_root(props: SharedProps) -> Element {
        rsx! {
            AppView { port: props.port, slug: props.slug }
        }
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn render_shared(port: Port, slug: &str) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(
            shared_root,
            SharedProps {
                port,
                slug: slug.to_owned(),
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn shared_finance_app_route_renders_isolated_for_a_second_window() {
        let windows = [
            (
                "acme",
                erpx_client::Context::new(
                    "co-acme",
                    "as-7",
                    4,
                    2,
                    Some("main".to_owned()),
                    Some("ops".to_owned()),
                )
                .expect("context"),
                "u-1",
            ),
            (
                "northstar",
                erpx_client::Context::new(
                    "co-northstar",
                    "as-3",
                    1,
                    1,
                    Some("east".to_owned()),
                    Some("sales".to_owned()),
                )
                .expect("context"),
                "u-2",
            ),
        ];
        let mut stamps = Vec::new();
        for (slug, context, user) in windows {
            let urls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let http = erpx_finance_product_ui::HttpFinancePort::new(
                "http://127.0.0.1:3100",
                slug,
                Vec::new(),
                Offline(urls.clone()),
            )
            .with_context(context.clone())
            .with_context_user(user);
            let port: std::sync::Arc<dyn FinancePort> = std::sync::Arc::new(http);
            let texts = render_shared(Port(port), slug);
            assert!(
                texts.iter().any(|text| text.contains("fx-fin-tab-0")),
                "shared FinanceApp tab ids missing for {slug}"
            );
            assert!(
                !texts.iter().any(|text| text.contains("fx-fin-launcher-tab-0")),
                "launcher tab ids leaked into the shared route for {slug}"
            );
            assert!(
                texts.iter().any(|text| text.contains("Bank reconciliation")),
                "shared FinanceApp sections missing for {slug}"
            );
            let seen = urls.lock().expect("urls lock");
            assert!(!seen.is_empty(), "shared route made no request for {slug}");
            let scoped = format!("/holdings/{slug}/");
            assert!(
                seen.iter().all(|url| url.contains(&scoped)),
                "{slug} window leaked across workspaces: {seen:?}"
            );
            stamps.push(detail_stamp(&context, Some(user)));
        }
        assert_ne!(stamps[0], stamps[1]);
        assert_ne!(
            detail_key("invoice", "inv-1", &stamps[0]),
            detail_key("invoice", "inv-1", &stamps[1])
        );
    }

    #[test]
    fn expense_return_defaults_to_my_work_tracking() {
        let base = "/holdings/acme/finance/documents/expenses/new";
        for raw in [
            base.to_owned(),
            format!("{base}?return="),
            format!("{base}?other=view%3Dactions"),
            format!("{base}?return=view%3Dactions&return=view%3Dtracking"),
            format!("{base}?return=%zz"),
            format!("{base}?return=view%3Dhas%20space%26offset%3D-1"),
            format!("{base}?return=offset%3D9999999999"),
            format!("{base}?return=q%3D{}", "x".repeat(129)),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Section(Screen::NewExpense),
                "{raw}"
            );
            let href = expense_ret_href(&raw, "acme").expect("safe default href");
            assert_eq!(href, format!("/holdings/acme/work?{RET_DEFAULT}"), "{raw}");
            assert!(erpx_ui::safe_nav_href(&href), "{raw}");
        }
        assert_eq!(ret_filters(""), RET_DEFAULT);
        assert_eq!(
            ret_filters("view=tracking&tracking=requests"),
            "view=tracking&tracking=requests"
        );
        assert_eq!(pct_decode("%zz"), None);
        assert_eq!(pct_decode("a+b%20c").as_deref(), Some("a b c"));
    }

    #[test]
    fn expense_return_keeps_only_allowlisted_filters() {
        let raw = "/holdings/acme/finance/documents/expenses/new?return=view%3Dtracking%26tracking%3Drequests%26type%3Dexpense";
        assert_eq!(
            expense_ret_href(raw, "acme").as_deref(),
            Some("/holdings/acme/work?view=tracking&tracking=requests&type=expense")
        );
        let raw = "/holdings/acme/finance/documents/expenses/new?return=view%3Dactions%26token%3Dabc%26offset%3D20%26q%3DHarbor%20Ltd%26return%3Dhttps%3A%2F%2Fevil.example";
        let href = expense_ret_href(raw, "acme").expect("stripped href");
        assert_eq!(href, "/holdings/acme/work?view=actions&offset=20&q=Harbor+Ltd");
        assert!(!href.contains("token") && !href.contains("evil"));
        assert_eq!(
            ret_filters("q=one&q=two&queue=mine&bogus=x&view=waiting"),
            "q=one&queue=mine&view=waiting"
        );
    }

    #[test]
    fn expense_return_rejects_external_and_foreign_urls() {
        let base = "/holdings/acme/finance/documents/expenses/new";
        for evil in [
            "https%3A%2F%2Fevil.example%2Fx",
            "%2F%2Fevil.example%2Fx",
            "%2F%5Cevil.example",
            "%2Fholdings%2Fother%2Fwork%3Fview%3Dactions",
            "view%3Dtracking%00",
            "%5C%5Cevil.example",
        ] {
            let raw = format!("{base}?return={evil}");
            let href = expense_ret_href(&raw, "acme").expect("safe default href");
            assert_eq!(href, format!("/holdings/acme/work?{RET_DEFAULT}"), "{evil}");
            assert!(!href.contains("evil"), "{evil}");
        }
        assert_eq!(
            expense_ret_href("/holdings/other/finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/finance/other/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/finance/acme/today?return=view%3Dactions", "acme"),
            None
        );
        assert_eq!(expense_ret_href("/holdings/acme/finance/documents/expenses/new", ""), None);
    }

    #[test]
    fn expense_return_preserves_branch_and_department_scope() {
        let suffix = "?return=view%3Dtracking%26type%3Dexpense";
        for (raw, href) in [
            (
                format!("/holdings/acme/branches/bangkok/finance/documents/expenses/new{suffix}"),
                "/holdings/acme/branches/bangkok/work?view=tracking&type=expense",
            ),
            (
                format!("/holdings/acme/departments/sales/finance/documents/expenses/new{suffix}"),
                "/holdings/acme/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!(
                    "/holdings/acme/branches/bangkok/departments/sales/finance/documents/expenses/new{suffix}"
                ),
                "/holdings/acme/branches/bangkok/departments/sales/work?view=tracking&type=expense",
            ),
            (
                format!("/finance/acme/documents/expenses/new{suffix}"),
                "/holdings/acme/work?view=tracking&type=expense",
            ),
        ] {
            assert_eq!(expense_ret_href(&raw, "acme").as_deref(), Some(href), "{raw}");
        }
        assert_eq!(
            expense_ret_href("/holdings/acme/branches/../finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/acme/branches//finance/documents/expenses/new", "acme"),
            None
        );
        assert_eq!(
            expense_ret_href("/holdings/other/branches/bangkok/finance/documents/expenses/new", "acme"),
            None
        );
    }

    #[test]
    fn expense_return_link_renders_after_gate_only_on_new_expense() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("let Gate::Open(context) = opened else").expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        let ret_at = mount.find("expense_ret_href(&raw, &slug)").expect("return href");
        let screen_at = mount.find("Screen::NewExpense =>").expect("expense screen");
        assert!(gate_at < entry_at && entry_at < ret_at && ret_at < screen_at);
        assert!(mount.contains("a { class: \"fin-btn fin-btn-ghost\", href: \"{href}\""));
        assert!(mount.contains("My work"));
        assert!(mount.contains("NewExpenseView { port: view.clone(), slug: slug.clone() }"));
        assert!(!mount.contains("href: \"{raw}\""));
    }
}
