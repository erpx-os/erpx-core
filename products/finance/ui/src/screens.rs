use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    FinanceError, FinancePort, Invoice, InvoiceDetail, InvoicePage, Journal, JournalDetail,
    JournalLine, JournalPage, Voided, command_key,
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
pub fn InvoiceRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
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
pub fn JournalRecord(
    port: Arc<dyn FinancePort>,
    holding_slug: String,
    id: String,
) -> Element {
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
        assert_eq!(line_account_label(&line("1000", "Cash", 1, 0), 0), "1000 · Cash");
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
        let shut = detail(vec![line("1000", "Cash", 100, 0), line("4000", "Sales", 0, 100)]);
        assert!(shut.balanced());
        assert_eq!(balance_line(&shut), "Balanced — debits equal credits.");
        assert_eq!(review_line(1, 2, true), "1 of 2 lines reviewed");
        assert!(review_line(2, 2, true).contains("stay on this device"));
        let open = detail(vec![line("1000", "Cash", 100, 0)]);
        assert_eq!(balance_line(&open), "Out of balance by 100.00 THB");
        assert_eq!(review_line(1, 1, false), "All lines reviewed, but totals do not balance yet.");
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
        assert!(!can_void(&inv_detail("posted", 3, "receivable", "standalone")));
        assert!(!can_void(&inv_detail("draft", 0, "receivable", "standalone")));
        assert!(!can_void(&inv_detail("draft", 3, "payable", "standalone")));
        assert!(!can_void(&inv_detail("draft", 3, "receivable", "opening_import")));
        assert_eq!(
            void_note(&inv_detail("draft", 3, "payable", "standalone")),
            Some("Only standalone draft sales invoices can be voided here.".to_owned())
        );
        assert_eq!(
            void_note(&inv_detail("voided", 4, "receivable", "standalone")),
            Some("This invoice was voided.".to_owned())
        );
        assert_eq!(void_note(&inv_detail("paid", 4, "receivable", "standalone")), None);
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
}
