use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AccountRef, ChartRef, CreatedJournal, FinanceError, FinancePort, Invoice, InvoiceDetail,
    InvoicePage, Journal, JournalDetail, JournalDraftInput, JournalLine, JournalLineDraft,
    JournalPage, PeriodRef, Voided, command_key, create_key, draft_totals, parse_fx_micros,
    parse_minor, valid_date, validate_journal,
};

const CSS: &str = include_str!("finance.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a FinanceError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, FinanceError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &FinanceError) -> String {
    match error {
        FinanceError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        FinanceError::NotFound => "That record was not found.".to_owned(),
        FinanceError::Unavailable(message) => message.clone(),
        FinanceError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &FinanceError) -> bool {
    matches!(
        error,
        FinanceError::Unauthorized | FinanceError::Unavailable(_)
    )
}

pub fn invoice_row(invoice: &Invoice) -> Row {
    Row {
        id: invoice.id.clone(),
        title: invoice.number.clone(),
        sub: join_bits(&[&invoice.counterparty, &invoice.state]),
        amount: money(invoice.total_minor, &invoice.currency),
    }
}

pub fn journal_row(journal: &Journal) -> Row {
    Row {
        id: journal.id.clone(),
        title: journal.number.clone(),
        sub: join_bits(&[&journal.memo, &journal.state]),
        amount: money(journal.total_minor, &journal.currency),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn invoice_rows(page: &InvoicePage) -> Vec<Row> {
    page.items.iter().map(invoice_row).collect()
}

pub fn journal_rows(page: &JournalPage) -> Vec<Row> {
    page.items.iter().map(journal_row).collect()
}

pub fn find_invoice<'a>(page: &'a InvoicePage, id: &str) -> Option<&'a Invoice> {
    page.items.iter().find(|invoice| invoice.id == id)
}

pub fn find_journal<'a>(page: &'a JournalPage, id: &str) -> Option<&'a Journal> {
    page.items.iter().find(|journal| journal.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_invoice(page: &InvoicePage, id: &str) -> Pick {
    match find_invoice(page, id) {
        Some(invoice) => Pick::Show(invoice.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_journal(page: &JournalPage, id: &str) -> Pick {
    match find_journal(page, id) {
        Some(journal) => Pick::Show(journal.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "fin-head",
            p { class: "fin-eyebrow", "Finance · {slug}" }
            h1 { class: "fin-title", "{title}" }
        }
    }
}

fn fail_block(error: &FinanceError, retry: Callback<()>) -> Element {
    if *error == FinanceError::Unauthorized {
        rsx! {
            div { class: "fin-signin", role: "alert",
                p { class: "fin-signin-title", "Sign-in required" }
                p { class: "fin-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "fin-btn fin-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "fin-load-error",
                p { class: "fin-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "fin-btn fin-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn invoice_detail(detail: &InvoiceDetail) -> Element {
    let invoice = &detail.invoice;
    let version = if detail.version >= 1 {
        detail.version.to_string()
    } else {
        "Not returned".to_owned()
    };
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{invoice.number}" } }
            div { class: "fin-field", dt { "Counterparty" } dd { "{invoice.counterparty}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(invoice.total_minor, &invoice.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{invoice.state}" } }
            div { class: "fin-field", dt { "Version" } dd { "{version}" } }
        }
    }
}

pub fn can_void(detail: &InvoiceDetail) -> bool {
    detail.invoice.state == "draft"
        && detail.version >= 1
        && detail.kind == "receivable"
        && detail.source_type == "standalone"
}

pub fn void_note(detail: &InvoiceDetail) -> Option<String> {
    if detail.invoice.state == "voided" {
        Some("This invoice was voided.".to_owned())
    } else if detail.invoice.state == "draft" && !can_void(detail) {
        Some("Only standalone draft sales invoices can be voided here.".to_owned())
    } else {
        None
    }
}

pub fn void_notice(voided: &Voided) -> String {
    format!(
        "Voided — server confirms {} (version {}).",
        voided.status, voided.version
    )
}

fn journal_detail(journal: &Journal) -> Element {
    rsx! {
        dl { class: "fin-fields",
            div { class: "fin-field", dt { "Number" } dd { "{journal.number}" } }
            div { class: "fin-field", dt { "Memo" } dd { "{journal.memo}" } }
            div { class: "fin-field", dt { "Total" } dd { "{money(journal.total_minor, &journal.currency)}" } }
            div { class: "fin-field", dt { "State" } dd { "{journal.state}" } }
        }
    }
}

pub fn line_account_label(line: &JournalLine, index: usize) -> String {
    let code = line.account_code.trim();
    let name = line.account_name.trim();
    let account_id = line.account_id.trim();
    if !code.is_empty() && !name.is_empty() {
        format!("{code} · {name}")
    } else if !code.is_empty() {
        code.to_owned()
    } else if !name.is_empty() {
        name.to_owned()
    } else if !account_id.is_empty() {
        account_id.to_owned()
    } else {
        format!("Line {}", index + 1)
    }
}

pub fn line_desc(line: &JournalLine) -> String {
    let text = line.description.trim();
    if text.is_empty() {
        "—".to_owned()
    } else {
        text.to_owned()
    }
}

pub fn balance_line(detail: &JournalDetail) -> String {
    if detail.lines.is_empty() {
        "No lines returned — balance cannot be checked.".to_owned()
    } else if detail.balanced() {
        "Balanced — debits equal credits.".to_owned()
    } else {
        format!(
            "Out of balance by {}",
            money(detail.gap_minor(), &detail.journal.currency)
        )
    }
}

pub fn review_line(reviewed: usize, total: usize, balanced: bool) -> String {
    if total == 0 {
        "Nothing to review yet.".to_owned()
    } else if reviewed == total && balanced {
        "All lines reviewed and totals balance. Review marks stay on this device and do not post anything.".to_owned()
    } else if reviewed == total {
        "All lines reviewed, but totals do not balance yet.".to_owned()
    } else {
        format!("{reviewed} of {total} lines reviewed")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineForm {
    pub account_id: String,
    pub description: String,
    pub debit: String,
    pub credit: String,
}

impl LineForm {
    pub fn blank() -> Self {
        Self {
            account_id: String::new(),
            description: String::new(),
            debit: String::new(),
            credit: String::new(),
        }
    }
}

pub fn form_totals(lines: &[LineForm]) -> Option<(i64, i64)> {
    let mut debit = 0i64;
    let mut credit = 0i64;
    for line in lines {
        let debit_amt = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit)?
        };
        let credit_amt = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit)?
        };
        debit = debit.checked_add(debit_amt)?;
        credit = credit.checked_add(credit_amt)?;
    }
    Some((debit, credit))
}

pub fn build_journal_draft(
    chart_id: &str,
    period_id: &str,
    entry_date: &str,
    currency: &str,
    fx_rate: &str,
    memo: &str,
    base_currency: &str,
    lines: &[LineForm],
) -> Result<JournalDraftInput, String> {
    if chart_id.trim().is_empty() {
        return Err("Choose a chart.".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose a period.".into());
    }
    if !valid_date(entry_date.trim()) {
        return Err("Use a valid entry date (YYYY-MM-DD).".into());
    }
    let currency_code = currency.trim().to_uppercase();
    if currency_code.len() != 3 || !currency_code.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    if memo.chars().count() > 2000 {
        return Err("Memo must be at most 2,000 characters.".into());
    }
    if !(2..=500).contains(&lines.len()) {
        return Err("A journal needs at least two lines.".into());
    }
    let base = base_currency.trim().to_uppercase();
    let fx = if currency_code == base {
        None
    } else if parse_fx_micros(fx_rate).is_none() {
        if fx_rate.trim().is_empty() {
            return Err(format!(
                "Enter the exchange rate to {base} for {currency_code}."
            ));
        }
        return Err(
            "Exchange rate must be a positive number with at most six decimal places.".into(),
        );
    } else {
        Some(fx_rate.trim().to_owned())
    };
    let mut draft_lines = Vec::with_capacity(lines.len());
    for (index, line) in lines.iter().enumerate() {
        if line.account_id.trim().is_empty() {
            return Err(format!("Line {}: choose an account.", index + 1));
        }
        if line.description.chars().count() > 500 {
            return Err(format!("Line {}: description is too long.", index + 1));
        }
        let debit = if line.debit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.debit).ok_or_else(|| {
                format!(
                    "Line {}: debit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        let credit = if line.credit.trim().is_empty() {
            0
        } else {
            parse_minor(&line.credit).ok_or_else(|| {
                format!(
                    "Line {}: credit must use at most two decimal places.",
                    index + 1
                )
            })?
        };
        if (debit > 0) == (credit > 0) {
            return Err(format!(
                "Line {}: enter exactly one of debit or credit.",
                index + 1
            ));
        }
        draft_lines.push(JournalLineDraft {
            account_id: line.account_id.trim().to_owned(),
            description: line.description.trim().to_owned(),
            debit_minor: debit,
            credit_minor: credit,
        });
    }
    let input = JournalDraftInput {
        chart_id: chart_id.trim().to_owned(),
        period_id: period_id.trim().to_owned(),
        entry_date: entry_date.trim().to_owned(),
        currency: currency_code,
        fx_rate: fx,
        memo: memo.trim().to_owned(),
        lines: draft_lines,
    };
    validate_journal(&input, base_currency)?;
    Ok(input)
}

pub fn created_notice(created: &CreatedJournal) -> String {
    format!(
        "Journal {} created — server confirms status {} (version {}), total {}.",
        created.number,
        created.status,
        created.version,
        money(created.debit_minor, &created.base_currency)
    )
}

#[component]
fn JournalDetailView(detail: JournalDetail) -> Element {
    let mut reviewed = use_signal(Vec::<usize>::new);
    let currency = detail.journal.currency.clone();
    let total = detail.lines.len();
    let done = reviewed
        .read()
        .iter()
        .filter(|index| **index < total)
        .count();
    let balanced = detail.balanced();
    let status = review_line(done, total, balanced);
    let debit_total = if detail.lines.is_empty() {
        "—".to_owned()
    } else {
        money(detail.debit_total, &currency)
    };
    let credit_total = if detail.lines.is_empty() {
        "—".to_owned()
    } else {
        money(detail.credit_total, &currency)
    };
    rsx! {
        {journal_detail(&detail.journal)}
        div { class: "fin-lines-wrap",
            table { class: "fin-lines", aria_label: "Journal lines",
                thead {
                    tr {
                        th { scope: "col", "Account" }
                        th { scope: "col", "Description" }
                        th { scope: "col", class: "fin-num", "Debit" }
                        th { scope: "col", class: "fin-num", "Credit" }
                        th { scope: "col", "Reviewed" }
                    }
                }
                tbody {
                    if detail.lines.is_empty() {
                        tr { td { colspan: "5", class: "fin-muted", "No lines were returned for this journal." } }
                    }
                    for (index, line) in detail.lines.iter().enumerate() {
                        tr { key: "{index}",
                            td { "{line_account_label(line, index)}" }
                            td { "{line_desc(line)}" }
                            td { class: "fin-num", "{money(line.debit_minor, &currency)}" }
                            td { class: "fin-num", "{money(line.credit_minor, &currency)}" }
                            td {
                                input {
                                    class: "fin-check",
                                    r#type: "checkbox",
                                    checked: reviewed.read().contains(&index),
                                    aria_label: "Mark line {index + 1} reviewed",
                                    onclick: move |_| {
                                        let mut marks = reviewed.write();
                                        if let Some(at) = marks.iter().position(|mark| *mark == index) {
                                            marks.remove(at);
                                        } else {
                                            marks.push(index);
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
                tfoot {
                    tr {
                        th { scope: "row", colspan: "2", "Totals" }
                        td { class: "fin-num", "{debit_total}" }
                        td { class: "fin-num", "{credit_total}" }
                        td {}
                    }
                }
            }
        }
        p { class: if balanced { "fin-balance-ok" } else { "fin-balance-bad" }, role: "status", "{balance_line(&detail)}" }
        p { class: "fin-muted", aria_live: "polite", "{status}" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: String,
    version: i64,
    key: String,
}

#[derive(Clone)]
struct VoidPort(Arc<dyn FinancePort>);

impl PartialEq for VoidPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn InvoiceVoidView(port: VoidPort, detail: InvoiceDetail, done: Callback<()>) -> Element {
    InvoiceVoid(port.0, detail, done)
}

#[allow(non_snake_case)]
fn InvoiceVoid(port: Arc<dyn FinancePort>, detail: InvoiceDetail, done: Callback<()>) -> Element {
    let attempt = use_signal(|| None::<Attempt>);
    let nonce = use_signal(|| 0u64);
    let failed = use_signal(|| None::<(String, FinanceError)>);
    let notice = use_signal(|| None::<(String, String)>);
    let mut confirm = use_signal(|| false);
    let third = port.clone();
    let action = use_resource(move || {
        let p = third.clone();
        async move {
            let _run = nonce.read();
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.void_invoice(&a.id, a.version, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*action.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(voided) => {
                let mut m = notice;
                m.set(Some((voided.id.clone(), void_notice(&voided))));
                let mut c = confirm;
                c.set(false);
                done.call(());
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some((current.id, error)));
            }
        }
    });
    let current_id = detail.invoice.id.clone();
    let busy = match &*attempt.read() {
        Some(a) => a.id == current_id,
        None => false,
    };
    let fail = failed
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, error)| error);
    let text = notice
        .read()
        .clone()
        .filter(|(id, _)| id == &current_id)
        .map(|(_, message)| message);
    let asking = *confirm.read();
    let version = detail.version;
    let submit = Callback::new(move |_: ()| {
        let id = current_id.clone();
        let mut a = attempt;
        a.set(Some(Attempt {
            version,
            key: command_key(&id, version),
            id,
        }));
        let mut n = nonce;
        n.set(*nonce.read() + 1);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
    });
    let refresh = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut c = confirm;
        c.set(false);
        done.call(());
    });
    if can_void(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-void-title", "Void this invoice" }
                if asking {
                    p { class: "fin-muted", "Voiding sets this draft to voided and clears its outstanding amount. The server checks your finance.write permission." }
                    div { class: "fin-void-actions",
                        button {
                            class: "fin-btn fin-btn-danger",
                            disabled: busy,
                            onclick: move |_| submit.call(()),
                            if busy { "Voiding…" } else { "Void invoice" }
                        }
                        button {
                            class: "fin-btn fin-btn-ghost",
                            disabled: busy,
                            onclick: move |_| confirm.set(false),
                            "Keep draft"
                        }
                    }
                } else {
                    button {
                        class: "fin-btn fin-btn-danger",
                        disabled: busy,
                        onclick: move |_| confirm.set(true),
                        "Void invoice"
                    }
                }
                if busy {
                    p { class: "fin-muted", role: "status", aria_live: "polite", "Sending void request…" }
                }
                if let Some(message) = &text {
                    p { class: "fin-balance-ok", role: "status", "{message}" }
                }
                if let Some(error) = &fail {
                    div { class: "fin-void-fail",
                        p { class: "fin-error", role: "alert", "{error_line(error)}" }
                        div { class: "fin-void-actions",
                            if *error == FinanceError::Unauthorized {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Try again"
                                }
                            } else {
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| submit.call(()),
                                    "Try again"
                                }
                                button {
                                    class: "fin-btn fin-btn-ghost",
                                    onclick: move |_| refresh.call(()),
                                    "Refresh invoice"
                                }
                            }
                        }
                    }
                }
            }
        }
    } else if let Some(note) = void_note(&detail) {
        rsx! {
            div { class: "fin-void",
                p { class: "fin-muted", "{note}" }
            }
        }
    } else {
        rsx! {}
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Prepared {
    input: JournalDraftInput,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CreateAttempt {
    key: String,
    input: JournalDraftInput,
    base: String,
}

fn held_uncertain(held: Option<&Prepared>, failed: Option<&(String, FinanceError)>) -> bool {
    let Some((key, FinanceError::Unavailable(_))) = failed else {
        return false;
    };
    held.is_some_and(|prepared| prepared.key.as_str() == key.as_str())
}

fn uncertain_line(held: &Prepared) -> String {
    let total = draft_totals(&held.input.lines)
        .map(|(debit, _)| money(debit, &held.input.currency))
        .unwrap_or_else(|| held.input.currency.clone());
    format!(
        "Result unknown: this attempt may already have reached the server. Try again resends exactly this journal (total {total}) under the same reference, so it cannot create a duplicate. Terms are locked until this resolves — check the journal list, or reload, to see whether it landed before changing anything."
    )
}

#[derive(Clone)]
struct CreatePort(Arc<dyn FinancePort>);

impl PartialEq for CreatePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn JournalCreateView(port: CreatePort, done: Callback<()>) -> Element {
    JournalCreateForm(port.0, done)
}

#[allow(non_snake_case)]
fn JournalCreateForm(port: Arc<dyn FinancePort>, done: Callback<()>) -> Element {
    let first = port.clone();
    let charts_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_charts().await }
    });
    let second = port.clone();
    let periods_res = use_resource(move || {
        let p = second.clone();
        async move { p.list_periods().await }
    });
    let mut chart_sel = use_signal(String::new);
    let mut period_sel = use_signal(String::new);
    let mut entry_date = use_signal(String::new);
    let mut currency_in = use_signal(String::new);
    let mut fx_in = use_signal(String::new);
    let mut memo_in = use_signal(String::new);
    let mut lines_sig = use_signal(|| vec![LineForm::blank(), LineForm::blank()]);
    let mut prepared = use_signal(|| None::<Prepared>);
    let mut prep_error = use_signal(|| None::<String>);
    let mut attempt = use_signal(|| None::<CreateAttempt>);
    let mut tick = use_signal(|| 0u64);
    let mut failed = use_signal(|| None::<(String, FinanceError)>);
    let mut latched_uncertain = use_signal(|| false);
    let mut notice = use_signal(|| None::<String>);
    let chart_sig = chart_sel;
    let third = port.clone();
    let accounts_res = use_resource(move || {
        let p = third.clone();
        async move {
            let want = chart_sig.read().clone();
            if want.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_accounts(&want).await
            }
        }
    });
    use_effect(move || {
        if !chart_sel.read().is_empty() {
            return;
        }
        if let Some(Ok(charts)) = &*charts_res.read() {
            if let Some(first) = charts.first() {
                let id = first.id.clone();
                chart_sel.set(id);
            }
        }
    });
    let create_port = port.clone();
    let create_res = use_resource(move || {
        let p = create_port.clone();
        async move {
            let _run = tick.read();
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.create_journal(&a.input, &a.base, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*create_res.read()).clone().flatten();
        let Some((came_key, result)) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        attempt.set(None);
        match result {
            Ok(created) => {
                latched_uncertain.set(false);
                notice.set(Some(created_notice(&created)));
                prepared.set(None);
                failed.set(None);
                prep_error.set(None);
                done.call(());
            }
            Err(error) => {
                if matches!(error, FinanceError::Unavailable(_)) {
                    latched_uncertain.set(true);
                }
                failed.set(Some((current.key, error)));
            }
        }
    });
    let charts_got = charts_res.read();
    let (charts_now, charts_error, charts_waiting): (Vec<ChartRef>, Option<FinanceError>, bool) =
        match view((*charts_got).as_ref()) {
            View::Ready(list) => (list.clone(), None, false),
            View::Fail(error) => (Vec::new(), Some(error.clone()), false),
            View::Wait => (Vec::new(), None, true),
        };
    let periods_got = periods_res.read();
    let (periods_now, periods_error, periods_waiting): (
        Vec<PeriodRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*periods_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let chart_now = chart_sel.read().clone();
    let effective_chart = if !chart_now.is_empty() {
        chart_now.clone()
    } else {
        charts_now
            .first()
            .map(|chart| chart.id.clone())
            .unwrap_or_default()
    };
    let base_now = charts_now
        .iter()
        .find(|chart| chart.id == effective_chart)
        .map(|chart| chart.base_currency.clone())
        .unwrap_or_default();
    let currency_typed = currency_in.read().clone();
    let currency_now = if currency_typed.trim().is_empty() {
        base_now.clone()
    } else {
        currency_typed.trim().to_uppercase()
    };
    let foreign = !base_now.is_empty() && currency_now != base_now.to_uppercase();
    let accounts_got = accounts_res.read();
    let (accounts_now, accounts_error, accounts_waiting): (
        Vec<AccountRef>,
        Option<FinanceError>,
        bool,
    ) = match view((*accounts_got).as_ref()) {
        View::Ready(list) => (list.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let entry_now = entry_date.read().clone();
    let fx_now = fx_in.read().clone();
    let memo_now = memo_in.read().clone();
    let period_now = period_sel.read().clone();
    let lines_now = lines_sig.read().clone();
    let totals = form_totals(&lines_now);
    let prepared_now = prepared.read().clone();
    let prep_error_now = prep_error.read().clone();
    let failed_now = failed.read().clone();
    let notice_now = notice.read().clone();
    let busy = attempt.read().is_some();
    let uncertain = prepared_now.is_some()
        && (*latched_uncertain.read()
            || held_uncertain(prepared_now.as_ref(), failed_now.as_ref()));
    let locked = busy || uncertain;
    let retry_charts = Callback::new(move |_: ()| {
        let mut r = charts_res;
        r.restart();
    });
    let retry_periods = Callback::new(move |_: ()| {
        let mut r = periods_res;
        r.restart();
    });
    let retry_accounts = Callback::new(move |_: ()| {
        let mut r = accounts_res;
        r.restart();
    });
    let accounts_known = accounts_now.clone();
    let base_for_prepare = base_now.clone();
    let prepare_cb = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read() || held_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            if let Some(held_item) = &held_now {
                prep_error.set(Some(uncertain_line(held_item)));
            }
            return;
        }
        let chart_v = chart_sel.read().clone();
        let period_v = period_sel.read().clone();
        let entry_v = entry_date.read().clone();
        let currency_v = currency_in.read().clone();
        let fx_v = fx_in.read().clone();
        let memo_v = memo_in.read().clone();
        let lines_v = lines_sig.read().clone();
        let effective_currency = if currency_v.trim().is_empty() {
            base_for_prepare.clone()
        } else {
            currency_v.clone()
        };
        let built = build_journal_draft(
            &chart_v,
            &period_v,
            &entry_v,
            &effective_currency,
            &fx_v,
            &memo_v,
            &base_for_prepare,
            &lines_v,
        );
        match built {
            Err(message) => {
                prep_error.set(Some(message));
                prepared.set(None);
            }
            Ok(input) => {
                let known: Vec<String> = accounts_known
                    .iter()
                    .map(|account| account.id.clone())
                    .collect();
                if input
                    .lines
                    .iter()
                    .any(|line| !known.contains(&line.account_id))
                {
                    prep_error.set(Some(
                        "Choose an active account in this chart for every line.".to_owned(),
                    ));
                    prepared.set(None);
                } else {
                    match erpx_client::new_intent_nonce().and_then(|nonce| create_key(&nonce)) {
                        Some(key) => {
                            prepared.set(Some(Prepared { input, key }));
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                        }
                        None => {
                            prep_error.set(Some(
                                "A secure reference is unavailable — reload the page, then try again."
                                    .to_owned(),
                            ));
                            prepared.set(None);
                        }
                    }
                }
            }
        }
    });
    let base_for_create = base_now.clone();
    let create_cb = Callback::new(move |_: ()| {
        if attempt.read().is_some() {
            return;
        }
        let Some(current) = prepared.read().clone() else {
            return;
        };
        attempt.set(Some(CreateAttempt {
            key: current.key.clone(),
            input: current.input.clone(),
            base: base_for_create.clone(),
        }));
        let next_tick = tick.read().saturating_add(1);
        tick.set(next_tick);
        failed.set(None);
    });
    let add_line = Callback::new(move |_: ()| {
        let held_now = prepared.read().clone();
        let failed_now = failed.read().clone();
        if held_now.is_some()
            && (*latched_uncertain.read() || held_uncertain(held_now.as_ref(), failed_now.as_ref()))
        {
            return;
        }
        let mut rows = lines_sig.write();
        if rows.len() < 500 {
            rows.push(LineForm::blank());
        }
        drop(rows);
        prepared.set(None);
        prep_error.set(None);
        failed.set(None);
    });
    rsx! {
        section { class: "fin-card", aria_label: "New manual journal",
            h2 { class: "fin-h2", "New manual journal" }
            p { class: "fin-muted", "Prepare a balanced draft, check the totals, then create it. The server checks your finance.write permission." }
            label { class: "fin-label", r#for: "fin-chart", "Chart" }
            if charts_waiting {
                p { class: "fin-muted", "Loading charts…" }
            }
            if let Some(error) = &charts_error {
                {fail_block(error, retry_charts)}
            }
            if !charts_waiting && charts_error.is_none() {
                if charts_now.is_empty() {
                    p { class: "fin-muted", "No active chart is available in this workspace." }
                } else {
                    select {
                        id: "fin-chart",
                        class: "fin-select",
                        value: "{effective_chart}",
                        disabled: locked,
                        onchange: move |event| {
                            chart_sel.set(event.value());
                            {
                                let mut rows = lines_sig.write();
                                for row in rows.iter_mut() {
                                    row.account_id = String::new();
                                }
                            }
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                        },
                        for chart in charts_now.clone() {
                            option { key: "{chart.id}", value: "{chart.id}",
                                if chart.name.is_empty() { "{chart.id} ({chart.base_currency})" } else { "{chart.name} ({chart.base_currency})" }
                            }
                        }
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-period", "Period" }
                    if periods_waiting {
                        p { class: "fin-muted", "Loading periods…" }
                    }
                    if let Some(error) = &periods_error {
                        {fail_block(error, retry_periods)}
                    }
                    if !periods_waiting && periods_error.is_none() {
                        if periods_now.is_empty() {
                            p { class: "fin-muted", "No open period is available in this workspace." }
                        } else {
                            select {
                                id: "fin-period",
                                class: "fin-select",
                                value: "{period_now}",
                                disabled: locked,
                                onchange: move |event| {
                                    period_sel.set(event.value());
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None);
                                },
                                option { value: "", "Choose a period" }
                                for period in periods_now.clone() {
                                    option { key: "{period.id}", value: "{period.id}", "{period.name} · {period.start_date} to {period.end_date}" }
                                }
                            }
                        }
                    }
                }
                div {
                    label { class: "fin-label", r#for: "fin-entry-date", "Entry date" }
                    input {
                        id: "fin-entry-date",
                        class: "fin-input",
                        r#type: "date",
                        value: "{entry_now}",
                        disabled: locked,
                        oninput: move |event| {
                            entry_date.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                        },
                    }
                }
            }
            div { class: "fin-form-row",
                div {
                    label { class: "fin-label", r#for: "fin-currency", "Currency" }
                    input {
                        id: "fin-currency",
                        class: "fin-input",
                        value: "{currency_typed}",
                        placeholder: "{base_now}",
                        disabled: locked,
                        oninput: move |event| {
                            currency_in.set(event.value());
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                        },
                    }
                    p { class: "fin-muted", "Leave empty to use {base_now}." }
                }
                if foreign {
                    div {
                        label { class: "fin-label", r#for: "fin-fx", "Exchange rate ({base_now} per {currency_now})" }
                        input {
                            id: "fin-fx",
                            class: "fin-input",
                            inputmode: "decimal",
                            value: "{fx_now}",
                            placeholder: "For example 31.25",
                            disabled: locked,
                            oninput: move |event| {
                                fx_in.set(event.value());
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                                notice.set(None);
                            },
                        }
                    }
                }
            }
            label { class: "fin-label", r#for: "fin-memo", "Memo" }
            input {
                id: "fin-memo",
                class: "fin-input",
                value: "{memo_now}",
                disabled: locked,
                oninput: move |event| {
                    memo_in.set(event.value());
                    prepared.set(None);
                    prep_error.set(None);
                    failed.set(None);
                    notice.set(None);
                },
            }
            if accounts_waiting && !effective_chart.is_empty() {
                p { class: "fin-muted", "Loading accounts…" }
            }
            if let Some(error) = &accounts_error {
                {fail_block(error, retry_accounts)}
            }
            if !accounts_waiting && accounts_error.is_none() && !effective_chart.is_empty() && accounts_now.is_empty() {
                p { class: "fin-muted", "No active accounts are available in this chart." }
            }
            for (index, line) in lines_now.clone().iter().enumerate() {
                div { class: "fin-line", key: "{index}",
                    div { class: "fin-line-head",
                        span { class: "fin-line-title", "Line {index + 1}" }
                        button {
                            class: "fin-remove",
                            disabled: locked || lines_now.len() <= 2,
                            aria_label: "Remove line {index + 1}",
                            onclick: move |_| {
                                {
                                    let mut rows = lines_sig.write();
                                    if index < rows.len() {
                                        rows.remove(index);
                                    }
                                }
                                prepared.set(None);
                                prep_error.set(None);
                                failed.set(None);
                                notice.set(None);
                            },
                            "Remove"
                        }
                    }
                    label { class: "fin-label", r#for: "fin-line-account-{index}", "Account" }
                    select {
                        id: "fin-line-account-{index}",
                        class: "fin-select",
                        value: "{line.account_id}",
                        disabled: locked || accounts_waiting,
                        onchange: move |event| {
                            {
                                let mut rows = lines_sig.write();
                                if let Some(row) = rows.get_mut(index) {
                                    row.account_id = event.value();
                                }
                            }
                            prepared.set(None);
                            prep_error.set(None);
                            failed.set(None);
                            notice.set(None);
                        },
                        option { value: "", "Choose an account" }
                        for account in accounts_now.clone() {
                            option { key: "{account.id}", value: "{account.id}",
                                if account.code.is_empty() && account.name.is_empty() { "{account.id}" }
                                else if account.code.is_empty() { "{account.name}" }
                                else if account.name.is_empty() { "{account.code}" }
                                else { "{account.code} · {account.name}" }
                            }
                        }
                    }
                    div { class: "fin-line-grid",
                        div {
                            label { class: "fin-label", r#for: "fin-line-desc-{index}", "Description" }
                            input {
                                id: "fin-line-desc-{index}",
                                class: "fin-input",
                                value: "{line.description}",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.description = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-line-debit-{index}", "Debit ({currency_now})" }
                            input {
                                id: "fin-line-debit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.debit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.debit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None);
                                },
                            }
                        }
                        div {
                            label { class: "fin-label", r#for: "fin-line-credit-{index}", "Credit ({currency_now})" }
                            input {
                                id: "fin-line-credit-{index}",
                                class: "fin-input",
                                inputmode: "decimal",
                                value: "{line.credit}",
                                placeholder: "0.00",
                                disabled: locked,
                                oninput: move |event| {
                                    {
                                        let mut rows = lines_sig.write();
                                        if let Some(row) = rows.get_mut(index) {
                                            row.credit = event.value();
                                        }
                                    }
                                    prepared.set(None);
                                    prep_error.set(None);
                                    failed.set(None);
                                    notice.set(None);
                                },
                            }
                        }
                        div {}
                    }
                }
            }
            button {
                class: "fin-btn fin-btn-ghost",
                disabled: locked || lines_now.len() >= 500,
                onclick: move |_| add_line.call(()),
                "Add line"
            }
            if let Some((debit, credit)) = totals {
                if debit > 0 && debit == credit {
                    p { class: "fin-balance-ok", role: "status", aria_live: "polite", "Debits and credits balance at {money(debit, &currency_now)}." }
                } else {
                    p { class: "fin-totals", aria_live: "polite", "Debits {money(debit, &currency_now)} · Credits {money(credit, &currency_now)}" }
                }
            } else {
                p { class: "fin-muted", "Amounts use at most two decimal places." }
            }
            if let Some(message) = &prep_error_now {
                p { class: "fin-error", role: "alert", "{message}" }
            }
            if prepared_now.is_none() {
                div { class: "fin-void-actions",
                    button {
                        class: "fin-btn",
                        disabled: busy,
                        onclick: move |_| prepare_cb.call(()),
                        "Prepare journal"
                    }
                }
            }
            if busy {
                p { class: "fin-muted", role: "status", aria_live: "polite", "Sending journal create request…" }
            }
            if let Some(message) = &notice_now {
                p { class: "fin-balance-ok", role: "status", "{message}" }
            }
            if let Some(current) = &prepared_now {
                if let Some((debit, credit)) = draft_totals(&current.input.lines) {
                    div { class: "fin-void",
                        p { class: "fin-void-title", "Prepared journal" }
                        dl { class: "fin-fields",
                            div { class: "fin-field", dt { "Chart" } dd { "{current.input.chart_id}" } }
                            div { class: "fin-field", dt { "Period" } dd { "{current.input.period_id}" } }
                            div { class: "fin-field", dt { "Entry date" } dd { "{current.input.entry_date}" } }
                            div { class: "fin-field", dt { "Currency" } dd { "{current.input.currency}" } }
                            div { class: "fin-field", dt { "Lines" } dd { "{current.input.lines.len()}" } }
                            div { class: "fin-field", dt { "Total debit" } dd { "{money(debit, &current.input.currency)}" } }
                            div { class: "fin-field", dt { "Total credit" } dd { "{money(credit, &current.input.currency)}" } }
                        }
                        p { class: "fin-muted", "Creating uses the secure reference held for this prepared draft. Editing any field discards this draft — prepare again to mint a new reference." }
                        div { class: "fin-void-actions",
                            button {
                                class: "fin-btn",
                                disabled: busy,
                                onclick: move |_| create_cb.call(()),
                                if busy { "Creating…" } else { "Create journal" }
                            }
                        }
                        if let Some((failed_key, error)) = &failed_now {
                            if *failed_key == current.key {
                                div { class: "fin-void-fail",
                                    p { class: "fin-error", role: "alert", "{error_line(error)}" }
                                    if uncertain {
                                        p { class: "fin-muted", "{uncertain_line(current)}" }
                                    } else {
                                        p { class: "fin-muted", "The server rejected this journal, so none was created. Try again resends exactly this journal under the same reference; editing any field discards this draft." }
                                    }
                                    div { class: "fin-void-actions",
                                        button {
                                            class: "fin-btn fin-btn-ghost",
                                            disabled: busy,
                                            onclick: move |_| create_cb.call(()),
                                            "Try again"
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

#[allow(non_snake_case)]
pub fn FinanceHome(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let invoices = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let second = port.clone();
    let journals = use_resource(move || {
        let p = second.clone();
        async move { p.list_journals(None).await }
    });
    let got_invoices = invoices.read();
    let (inv_value, inv_caption) = tile(view((*got_invoices).as_ref()), |page: &InvoicePage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_journals = journals.read();
    let (jou_value, jou_caption) = tile(view((*got_journals).as_ref()), |page: &JournalPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Finance home", &holding_slug)}
            section { class: "fin-tiles", aria_label: "Finance summary",
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Invoices" }
                    span { class: "fin-tile-value", "{inv_value}" }
                    span { class: "fin-tile-caption", "{inv_caption}" }
                }
                div { class: "fin-tile",
                    span { class: "fin-tile-label", "Journals" }
                    span { class: "fin-tile-value", "{jou_value}" }
                    span { class: "fin-tile-caption", "{jou_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "fin-empty",
            p { class: "fin-empty-title", "{title}" }
            p { class: "fin-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_invoices(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_invoice_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (invoice_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoices", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoices",
                h2 { class: "fin-h2", "Invoices" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No invoices yet" }
                        p { class: "fin-muted", "New invoices will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Invoice record",
                    h2 { class: "fin-h2", "Invoice {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {invoice_detail(detail)}
                            InvoiceVoidView { port: VoidPort(port.clone()), detail: detail.clone(), done: refreshed }
                        },
                        View::Ready(None) => not_found("Invoice not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InvoiceRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_invoice_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refreshed = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Invoice", &holding_slug)}
            section { class: "fin-card", aria_label: "Invoice record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {invoice_detail(detail)}
                        InvoiceVoidView { port: VoidPort(port.clone()), detail: detail.clone(), done: refreshed }
                    },
                    View::Ready(None) => not_found("Invoice not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalList(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_journals(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_journal_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (journal_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let fresh_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journals", &holding_slug)}
            section { class: "fin-card", aria_label: "Journals",
                h2 { class: "fin-h2", "Journals" }
                if waiting {
                    p { class: "fin-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "fin-empty",
                        p { class: "fin-empty-title", "No journals yet" }
                        p { class: "fin-muted", "New journals will appear here as soon as they arrive." }
                    }
                }
                div { class: "fin-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "fin-row fin-row-active" } else { "fin-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "fin-row-title", "{row.title}" }
                                span { class: "fin-row-sub", "{row.sub}" }
                            }
                            span { class: "fin-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            JournalCreateView { port: CreatePort(port.clone()), done: fresh_list }
            if let Some(id) = &want {
                section { class: "fin-card", aria_label: "Journal record",
                    h2 { class: "fin-h2", "Journal {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! { JournalDetailView { detail: detail.clone() } },
                        View::Ready(None) => not_found("Journal not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalCreate(port: Arc<dyn FinancePort>, holding_slug: String) -> Element {
    let done = Callback::new(move |_: ()| {});
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("New manual journal", &holding_slug)}
            JournalCreateView { port: CreatePort(port.clone()), done }
        }
    }
}

#[allow(non_snake_case)]
pub fn JournalRecord(port: Arc<dyn FinancePort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_journal_detail(&want).await
            }
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "fin-root",
            style { "{CSS}" }
            {head("Journal", &holding_slug)}
            section { class: "fin-card", aria_label: "Journal record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "fin-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! { JournalDetailView { detail: detail.clone() } },
                    View::Ready(None) => not_found("Journal not found"),
                }
            }
        }
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;

    fn line(code: &str, name: &str, debit: i64, credit: i64) -> JournalLine {
        JournalLine {
            account_id: "acct".to_owned(),
            account_code: code.to_owned(),
            account_name: name.to_owned(),
            description: String::new(),
            debit_minor: debit,
            credit_minor: credit,
        }
    }

    fn detail(lines: Vec<JournalLine>) -> JournalDetail {
        let debit_total = lines.iter().map(|item| item.debit_minor).sum();
        let credit_total = lines.iter().map(|item| item.credit_minor).sum();
        JournalDetail {
            journal: Journal {
                id: "j1".to_owned(),
                number: "JV-1".to_owned(),
                memo: String::new(),
                total_minor: debit_total,
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
            },
            lines,
            debit_total,
            credit_total,
        }
    }

    #[test]
    fn labels_fall_back_without_hardcoded_accounts() {
        assert_eq!(
            line_account_label(&line("1000", "Cash", 1, 0), 0),
            "1000 · Cash"
        );
        assert_eq!(line_account_label(&line("", "", 1, 0), 2), "acct");
        let bare = JournalLine {
            account_id: String::new(),
            account_code: String::new(),
            account_name: String::new(),
            description: String::new(),
            debit_minor: 1,
            credit_minor: 0,
        };
        assert_eq!(line_account_label(&bare, 2), "Line 3");
        assert_eq!(line_desc(&bare), "—");
    }

    #[test]
    fn balance_and_review_copy() {
        let shut = detail(vec![
            line("1000", "Cash", 100, 0),
            line("4000", "Sales", 0, 100),
        ]);
        assert!(shut.balanced());
        assert_eq!(balance_line(&shut), "Balanced — debits equal credits.");
        assert_eq!(review_line(1, 2, true), "1 of 2 lines reviewed");
        assert!(review_line(2, 2, true).contains("stay on this device"));
        let open = detail(vec![line("1000", "Cash", 100, 0)]);
        assert_eq!(balance_line(&open), "Out of balance by 100.00 THB");
        assert_eq!(
            review_line(1, 1, false),
            "All lines reviewed, but totals do not balance yet."
        );
        let empty = detail(Vec::new());
        assert!(!empty.balanced());
        assert_eq!(review_line(0, 0, false), "Nothing to review yet.");
    }

    fn inv_detail(state: &str, version: i64, kind: &str, source: &str) -> InvoiceDetail {
        InvoiceDetail {
            invoice: Invoice {
                id: "inv1".to_owned(),
                number: "INV-1".to_owned(),
                counterparty: "Acme".to_owned(),
                total_minor: 500,
                currency: "THB".to_owned(),
                state: state.to_owned(),
            },
            version,
            kind: kind.to_owned(),
            source_type: source.to_owned(),
        }
    }

    #[test]
    fn void_eligibility_mirrors_server_predicate() {
        let open = inv_detail("draft", 3, "receivable", "standalone");
        assert!(can_void(&open));
        assert_eq!(void_note(&open), None);
        assert!(!can_void(&inv_detail(
            "posted",
            3,
            "receivable",
            "standalone"
        )));
        assert!(!can_void(&inv_detail(
            "draft",
            0,
            "receivable",
            "standalone"
        )));
        assert!(!can_void(&inv_detail("draft", 3, "payable", "standalone")));
        assert!(!can_void(&inv_detail(
            "draft",
            3,
            "receivable",
            "opening_import"
        )));
        assert_eq!(
            void_note(&inv_detail("draft", 3, "payable", "standalone")),
            Some("Only standalone draft sales invoices can be voided here.".to_owned())
        );
        assert_eq!(
            void_note(&inv_detail("voided", 4, "receivable", "standalone")),
            Some("This invoice was voided.".to_owned())
        );
        assert_eq!(
            void_note(&inv_detail("paid", 4, "receivable", "standalone")),
            None
        );
    }

    #[test]
    fn void_notice_reports_server_status() {
        let voided = crate::port::Voided {
            id: "inv1".to_owned(),
            status: "voided".to_owned(),
            version: 4,
        };
        assert_eq!(
            void_notice(&voided),
            "Voided — server confirms voided (version 4)."
        );
    }

    fn form_line(account: &str, debit: &str, credit: &str) -> LineForm {
        LineForm {
            account_id: account.to_owned(),
            description: String::new(),
            debit: debit.to_owned(),
            credit: credit.to_owned(),
        }
    }

    #[test]
    fn build_draft_parses_exact_minor() {
        let lines = vec![
            form_line("acct-cash", "100.00", ""),
            form_line("acct-sales", "", "100"),
        ];
        let input = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "thb",
            "",
            "Memo",
            "THB",
            &lines,
        )
        .expect("draft");
        assert_eq!(input.currency, "THB");
        assert_eq!(input.lines[0].debit_minor, 10_000);
        assert_eq!(input.lines[1].credit_minor, 10_000);
        assert_eq!(form_totals(&lines), Some((10_000, 10_000)));
    }

    #[test]
    fn build_draft_fails_closed() {
        let lines = vec![
            form_line("acct-cash", "10.005", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "THB",
            "",
            "",
            "THB",
            &lines,
        )
        .expect_err("scale");
        assert!(err.contains("two decimal places"), "{err}");
        let both = vec![
            form_line("acct-cash", "10.00", "10.00"),
            form_line("acct-sales", "", "10.00"),
        ];
        assert!(
            build_journal_draft(
                "chart-1",
                "period-1",
                "2026-01-15",
                "THB",
                "",
                "",
                "THB",
                &both
            )
            .is_err()
        );
        let open = vec![
            form_line("acct-cash", "10.00", ""),
            form_line("acct-sales", "", "9.99"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "THB",
            "",
            "",
            "THB",
            &open,
        )
        .expect_err("balance");
        assert_eq!(err, "Debits and credits must balance.");
        let no_account = vec![
            form_line("", "10.00", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        assert!(
            build_journal_draft(
                "chart-1",
                "period-1",
                "2026-01-15",
                "THB",
                "",
                "",
                "THB",
                &no_account
            )
            .is_err()
        );
    }

    #[test]
    fn build_draft_requires_fx_for_foreign_currency() {
        let lines = vec![
            form_line("acct-cash", "10.00", ""),
            form_line("acct-sales", "", "10.00"),
        ];
        let err = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "USD",
            "",
            "",
            "THB",
            &lines,
        )
        .expect_err("fx required");
        assert!(err.contains("exchange rate"), "{err}");
        let input = build_journal_draft(
            "chart-1",
            "period-1",
            "2026-01-15",
            "USD",
            "31.25",
            "",
            "THB",
            &lines,
        )
        .expect("draft");
        assert_eq!(input.fx_rate.as_deref(), Some("31.25"));
    }

    #[test]
    fn uncertain_held_preserves_exact_amount() {
        let held = Prepared {
            input: JournalDraftInput {
                chart_id: "chart-1".to_owned(),
                period_id: "period-1".to_owned(),
                entry_date: "2026-01-15".to_owned(),
                currency: "THB".to_owned(),
                fx_rate: None,
                memo: String::new(),
                lines: vec![
                    JournalLineDraft {
                        account_id: "acct-cash".to_owned(),
                        description: String::new(),
                        debit_minor: 10_001,
                        credit_minor: 0,
                    },
                    JournalLineDraft {
                        account_id: "acct-sales".to_owned(),
                        description: String::new(),
                        debit_minor: 0,
                        credit_minor: 10_001,
                    },
                ],
            },
            key: "finance-journal-create-test".to_owned(),
        };
        let lost = FinanceError::Unavailable("response lost".to_owned());
        assert!(held_uncertain(
            Some(&held),
            Some(&("finance-journal-create-test".to_owned(), lost.clone()))
        ));
        assert!(!held_uncertain(
            Some(&held),
            Some(&("other-key".to_owned(), lost.clone()))
        ));
        assert!(!held_uncertain(
            Some(&held),
            Some(&(
                "finance-journal-create-test".to_owned(),
                FinanceError::Invalid("rejected".to_owned())
            ))
        ));
        assert!(!held_uncertain(
            None,
            Some(&("finance-journal-create-test".to_owned(), lost))
        ));
        let line = uncertain_line(&held);
        assert!(line.contains("100.01 THB"), "{line}");
        assert!(line.contains("cannot create a duplicate"), "{line}");
    }

    #[test]
    fn created_notice_reports_server_confirmation() {
        let created = CreatedJournal {
            id: "journal-1".to_owned(),
            number: "J-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            debit_minor: 10_000,
            credit_minor: 10_000,
            base_currency: "THB".to_owned(),
        };
        assert_eq!(
            created_notice(&created),
            "Journal J-1 created — server confirms status draft (version 1), total 100.00 THB."
        );
    }
}
