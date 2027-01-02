use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::{company_snapshot, selector_stamp, stored_company_selector};
use super::focus::{focus_id, rove};
use super::{
    FinanceRecord, Live, blocked_transport, client_transport, held_context, live_transport,
    record_id_ok, upload_segment_ok, with_selector_header,
};

#[cfg(target_arch = "wasm32")]
use super::recruit_xhr_text;

#[derive(Clone)]
pub(super) struct FinPort(pub(super) Arc<dyn erpx_finance_product_ui::FinancePort>);

impl PartialEq for FinPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

struct FinanceBytes {
    inner: Live,
    base: String,
    slug: String,
}

fn finance_upload_ok(base: &str, slug: &str, url: &str) -> bool {
    let base = base.trim_end_matches('/');
    if !erpx_client::slug(slug)
        || url.is_empty()
        || url.bytes().any(|byte| {
            byte <= b' ' || byte == b'\\' || byte == b'?' || byte == b'#'
        })
    {
        return false;
    }
    let prefix = format!("{base}/api/v1/holdings/{slug}/uploads/");
    let Some(intent) = url
        .strip_prefix(&prefix)
        .and_then(|rest| rest.strip_suffix("/content"))
    else {
        return false;
    };
    let lower = intent.to_ascii_lowercase();
    !intent.is_empty()
        && !intent.contains('/')
        && !intent.contains('@')
        && intent != "."
        && intent != ".."
        && !intent.contains("..")
        && !lower.contains("%2f")
        && !lower.contains("%5c")
        && !lower.contains("%2e")
        && upload_segment_ok(intent)
}

fn finance_bytes(
    inner: Live,
    base: String,
    slug: String,
) -> Arc<dyn erpx_finance_product_ui::port::BytesTransport> {
    Arc::new(FinanceBytes { inner, base, slug })
}

#[cfg(not(target_arch = "wasm32"))]
impl erpx_finance_product_ui::port::BytesTransport for FinanceBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if !finance_upload_ok(&self.base, &self.slug, url) {
            return Err("document upload URL refused".to_owned());
        }
        self.inner.send("PUT", url, headers, Some(body))
    }
}

#[cfg(target_arch = "wasm32")]
impl erpx_finance_product_ui::port::BytesTransport for FinanceBytes {
    fn put_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<erpx_client::TransportResponse, String> {
        if let Some(error) = &self.inner.blocked {
            return Err(error.clone());
        }
        if !finance_upload_ok(&self.base, &self.slug, url) {
            return Err("document upload URL refused".to_owned());
        }
        let xhr = web_sys::XmlHttpRequest::new().map_err(recruit_xhr_text)?;
        xhr.open_with_async("PUT", url, false)
            .map_err(recruit_xhr_text)?;
        xhr.set_with_credentials(true);
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("cookie") {
                xhr.set_request_header(name, value).map_err(recruit_xhr_text)?;
            }
        }
        let array = web_sys::js_sys::Uint8Array::new_with_length(body.len() as u32);
        array.copy_from(body);
        xhr.send_with_opt_js_u8_array(Some(&array))
            .map_err(recruit_xhr_text)?;
        Ok(erpx_client::TransportResponse {
            status: xhr.status().map_err(recruit_xhr_text)?,
            body: xhr
                .response_text()
                .map_err(recruit_xhr_text)?
                .unwrap_or_default(),
        })
    }
}

pub(super) fn live_finance_port(held: Option<erpx_client::Context>) -> FinPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport, bytes) = match live_config() {
        Ok(config) => {
            let transport = client_transport(config.fingerprint.clone());
            let bytes = Some(finance_bytes(
                transport.clone(),
                config.base.clone(),
                config.slug.clone(),
            ));
            (
                config.base.clone(),
                config.slug.clone(),
                config.anchor.clone(),
                transport,
                bytes,
            )
        }
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
            None,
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
    if let Some(bytes) = bytes {
        http = http.with_document_transport(bytes);
    }
    if let Some(context) = context {
        http = http.with_context(context);
    }
    FinPort(Arc::new(http))
}

pub(super) fn bootstrapped_finance_port<I: erpx_client::Transport, F: erpx_client::Transport>(
    mut inbox: erpx_client::HttpInbox<I>,
    finance: erpx_finance_product_ui::HttpFinancePort<F>,
    fallback: Option<erpx_client::Context>,
) -> erpx_finance_product_ui::HttpFinancePort<F> {
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    let held = inbox.context().cloned().or(fallback);
    let finance = finance.with_shared_context(Arc::new(std::sync::Mutex::new(held)));
    match user_id {
        Some(user_id) => finance.with_context_user(user_id),
        None => finance,
    }
}

pub fn standalone_finance_port(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    fallback: Option<erpx_client::Context>,
) -> Arc<dyn erpx_finance_product_ui::FinancePort> {
    let transport = live_transport();
    let inbox = erpx_client::HttpInbox::new(
        base.clone(),
        slug.clone(),
        headers.clone(),
        transport.clone(),
    )
    .with_requested_company(stored_company_selector());
    let bytes = transport.clone().finance_upload_transport(&base, &slug);
    let mut finance =
        erpx_finance_product_ui::HttpFinancePort::new(base, slug, headers, transport);
    if let Some(bytes) = bytes {
        finance = finance.with_document_transport(bytes);
    }
    Arc::new(bootstrapped_finance_port(inbox, finance, fallback))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FinanceScreen {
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
    TaxRegister,
    FixedAssets,
    Instruments,
    Sales,
    SalesSettings,
    SalesReceipt,
    Reports,
    Setup,
    Collections,
    Accounts,
    Today,
    App,
    Contracts,
    GroupFinance,
    GroupEditions,
    ThaiTax,
    ExpenseSetup,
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

fn finance_screen(tab: erpx_finance_product_ui::FinanceTab) -> Option<FinanceScreen> {
    match tab {
        erpx_finance_product_ui::FinanceTab::Invoices => Some(FinanceScreen::Invoices),
        erpx_finance_product_ui::FinanceTab::Journals => Some(FinanceScreen::Journals),
        erpx_finance_product_ui::FinanceTab::Payments => Some(FinanceScreen::Payments),
        erpx_finance_product_ui::FinanceTab::Bank => Some(FinanceScreen::Bank),
        erpx_finance_product_ui::FinanceTab::Periods => Some(FinanceScreen::Periods),
        erpx_finance_product_ui::FinanceTab::Collections => Some(FinanceScreen::Collections),
        erpx_finance_product_ui::FinanceTab::Setup => Some(FinanceScreen::Setup),
        _ => None,
    }
}

fn today_dest(
    item: &erpx_finance_product_ui::TodayAttention,
) -> Option<erpx_finance_product_ui::screens::TodayOpen> {
    erpx_finance_product_ui::screens::today_open(item)
        .filter(|open| finance_screen(open.tab).is_some())
}

#[cfg(test)]
#[test]
fn today_open_tab_maps_only_approved_destinations() {
    use erpx_finance_product_ui::screens::{TodayFilter, TodayOpen};
    use erpx_finance_product_ui::{FinanceTab, TodayAttention};
    let item = |href: &str| TodayAttention {
        id: "x".to_owned(),
        label: "x".to_owned(),
        description: String::new(),
        count: 1,
        amount_minor: None,
        currency: None,
        amounts: Vec::new(),
        href: href.to_owned(),
        tone: "urgent".to_owned(),
    };
    let open = |tab: FinanceTab, filter: TodayFilter| Some(TodayOpen { tab, filter, create: false });
    assert_eq!(
        today_dest(&item("finance/invoices?status=draft")),
        open(FinanceTab::Invoices, TodayFilter::InvoiceDraft)
    );
    assert_eq!(
        today_dest(&item("finance/invoices?kind=receivable&queue=open")),
        open(FinanceTab::Invoices, TodayFilter::InvoiceReceivableOpen)
    );
    assert_eq!(
        today_dest(&item("finance/invoices?queue=open&kind=payable")),
        open(FinanceTab::Invoices, TodayFilter::InvoicePayableOpen)
    );
    assert_eq!(
        today_dest(&item("finance/accounting?status=draft")),
        open(FinanceTab::Journals, TodayFilter::JournalDraft)
    );
    assert_eq!(
        today_dest(&item("finance/payments")),
        open(FinanceTab::Payments, TodayFilter::All)
    );
    assert_eq!(today_dest(&item("finance/bank")), open(FinanceTab::Bank, TodayFilter::All));
    assert_eq!(
        today_dest(&item("finance/close")),
        open(FinanceTab::Periods, TodayFilter::All)
    );
    assert_eq!(today_dest(&item("expenses")), None);
    assert_eq!(
        today_dest(&item("https://example.com/finance/invoices")),
        None
    );
    assert_eq!(today_dest(&item("")), None);
    assert_eq!(today_dest(&item("finance/unknown")), None);
    assert_eq!(
        today_dest(&item("finance/setup")),
        open(FinanceTab::Setup, TodayFilter::All)
    );
    assert_eq!(today_dest(&item("finance/collections")), None);
    assert_eq!(finance_screen(FinanceTab::Today), None);
    assert_eq!(
        finance_screen(FinanceTab::Collections),
        Some(FinanceScreen::Collections)
    );
    assert_eq!(finance_screen(FinanceTab::Setup), Some(FinanceScreen::Setup));
}

#[component]
pub(super) fn FinanceHomeView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::FinanceHome(port.0, slug)
}

#[component]
pub(super) fn InvoiceListView(
    port: FinPort,
    slug: String,
    filter: erpx_finance_product_ui::screens::TodayFilter,
) -> Element {
    erpx_finance_product_ui::screens::InvoiceListFiltered(port.0, slug, filter)
}

#[component]
pub(super) fn InvoiceSectionView(port: FinPort, slug: String, id: String, section: String) -> Element {
    erpx_finance_product_ui::InvoiceRecordPaneSection(port.0, slug, id, Some(section))
}

#[component]
pub(super) fn InvoiceRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::InvoiceRecordPane(port.0, slug, id)
}

#[component]
pub(super) fn JournalListView(
    port: FinPort,
    slug: String,
    filter: erpx_finance_product_ui::screens::TodayFilter,
) -> Element {
    erpx_finance_product_ui::screens::JournalListFiltered(port.0, slug, filter)
}

#[component]
pub(super) fn NewJournalView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::JournalCreate(port.0, slug)
}

#[component]
pub(super) fn JournalRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::JournalRecord(port.0, slug, id)
}

#[component]
pub(super) fn BankReconciliationView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BankReconciliation(port.0, slug)
}

#[component]
pub(super) fn PaymentListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::PaymentList(port.0, slug)
}

#[component]
pub(super) fn PaymentRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::PaymentRecord(port.0, slug, id)
}

#[component]
pub(super) fn RefundListView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::RefundList(port.0, slug)
}

#[component]
pub(super) fn RefundRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::RefundRecord(port.0, slug, id)
}

#[component]
pub(super) fn SalesReceiptView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::SalesReceiptRecord(port.0, slug, id)
}

#[component]
pub(super) fn BookMappingsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BookMappings(port.0, slug)
}

#[component]
pub(super) fn DueDraftsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::DueDrafts(port.0, slug)
}

#[component]
pub(super) fn BookAdjustmentsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::BookAdjustments(port.0, slug)
}

#[component]
pub(super) fn AccrualsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Accruals(port.0, slug)
}

#[component]
pub(super) fn YearClosingsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::YearClosings(port.0, slug)
}

#[component]
pub(super) fn PeriodsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Periods(port.0, slug)
}

#[component]
pub(super) fn EnginesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Engines(port.0, slug)
}

#[component]
pub(super) fn AssetPoliciesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::AssetPolicies(port.0, slug)
}

#[component]
pub(super) fn AccountingProfilesView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::AccountingProfiles(port.0, slug)
}

#[component]
pub(super) fn TaxRegisterView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::TaxRegister(port.0, slug)
}

#[component]
pub(super) fn FixedAssetsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::FixedAssets(port.0, slug)
}

#[component]
pub(super) fn FixedAssetRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::FixedAssetRecord(port.0, slug, id)
}

#[component]
pub(super) fn InstrumentsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Instruments(port.0, slug)
}

#[component]
pub(super) fn InstrumentRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::InstrumentRecord(port.0, slug, id)
}

#[component]
pub(super) fn InstrumentRunRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::InstrumentRunRecord(port.0, slug, id)
}

#[component]
pub(super) fn TaxEntryRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::TaxEntryRecord(port.0, slug, id)
}

#[component]
pub(super) fn TaxCorrectionRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::TaxCorrectionRecord(port.0, slug, id)
}

#[component]
pub(super) fn TaxPackageRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::TaxPackageRecord(port.0, slug, id)
}

#[component]
pub(super) fn BusinessBillRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::BusinessBillRecord(port.0, slug, id)
}

#[component]
pub(super) fn BusinessContractRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::ContractRecord(port.0, slug, id)
}

#[component]
pub(super) fn FinanceRecognitionRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::FinanceRecognitionRecordSection(
        port.0, slug, id, None,
    )
}

#[component]
pub(super) fn AssetPolicyRunRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::AssetPolicyRunRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn CalculationRunRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::CalculationRunRecordPaneSection(port.0, slug, id, None)
}

#[component]
pub(super) fn AccrualRunRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::AccrualRunRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn AccrualScheduleRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::AccrualScheduleRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn StatementPackageRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::StatementPackageRecordPaneSection(port.0, slug, id, None)
}

#[component]
pub(super) fn CollectionCaseRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::CollectionCaseRecord(port.0, slug, id)
}

#[component]
pub(super) fn BankProfileRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::BankProfileRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn GroupEditionRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::GroupEditionRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn ExpenseRecordView(port: FinPort, slug: String, id: String) -> Element {
    erpx_finance_product_ui::screens::ExpenseRecordSection(port.0, slug, id, None)
}

#[component]
pub(super) fn ContractsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Contracts(port.0, slug)
}

#[component]
pub(super) fn GroupFinanceView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::GroupFinance(port.0, slug)
}

#[component]
pub(super) fn GroupEditionsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::GroupEditions(port.0, slug)
}

#[component]
pub(super) fn ThaiTaxView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::ThaiTax(port.0, slug)
}

#[component]
pub(super) fn ExpenseSetupView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::ExpenseSetup(port.0, slug)
}

#[component]
pub(super) fn SalesView(
    port: FinPort,
    slug: String,
    tab: String,
    on_tab: Callback<String>,
    on_receipt: Option<Callback<String>>,
) -> Element {
    erpx_finance_product_ui::screens::SalesWithTab(port.0, slug, tab, on_tab, on_receipt)
}

#[component]
pub(super) fn SalesSettingsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::SalesSettings(port.0, slug)
}

#[component]
pub(super) fn FinanceReportsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Reports(port.0, slug)
}

#[component]
pub(super) fn SetupView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Setup(port.0, slug)
}

#[component]
pub(super) fn CollectionsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Collections(port.0, slug)
}

#[component]
pub(super) fn AccountsView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::Accounts(port.0, slug)
}

#[component]
pub(super) fn FinanceTodayView(
    port: FinPort,
    slug: String,
    open_tab: Callback<erpx_finance_product_ui::screens::TodayOpen>,
) -> Element {
    let first = port.0.clone();
    let today_doc = use_resource(move || {
        let p = first.clone();
        async move { p.get_today().await }
    });
    let got = today_doc.read();
    rsx! {
        div {
            p { class: "fx-eyebrow", "Finance · {slug}" }
            section { class: "fx-card", aria_label: "Finance today",
                h2 { class: "fx-h2", "Finance today" }
                match (*got).as_ref() {
                    None => rsx! {
                        p { class: "fx-muted", "Loading…" }
                    },
                    Some(Err(error)) => rsx! {
                        div { class: "fx-load-error",
                            p { class: "fx-error", role: "alert", "{erpx_finance_product_ui::screens::error_line(error)}" }
                            if erpx_finance_product_ui::screens::retryable(error) {
                                button {
                                    class: "fx-btn fx-btn-ghost",
                                    r#type: "button",
                                    onclick: move |_| {
                                        let mut r = today_doc;
                                        r.restart();
                                    },
                                    "Try again"
                                }
                            }
                        }
                    },
                    Some(Ok(today)) => rsx! {
                        p { class: "fx-muted", "{erpx_finance_product_ui::today_role_line(today)}" }
                        p { class: "fx-muted", "Needs attention {today.total_attention}" }
                        p { class: "fx-muted", "Current queue ordered by cash impact and period-close impact" }
                        p { class: "fx-muted", "Company currency {today.currency.as_deref().unwrap_or(\"Currency not configured\")}" }
                    },
                }
            }
            section { class: "fx-card", aria_label: "Next actions",
                h2 { class: "fx-h2", "Next actions" }
                p { class: "fx-muted", "Select a card to open the records that need attention" }
                match (*got).as_ref() {
                    Some(Ok(today)) => rsx! {
                        if today.attention.is_empty() {
                            div { class: "fx-empty",
                                p { class: "fx-empty-title", "No pending Finance actions" }
                                p { class: "fx-muted", "Use Documents, Cash or Accounting to review Company records." }
                            }
                        }
                        div {
                            for (item, row) in today.attention.iter().zip(erpx_finance_product_ui::today_rows(today)) {
                                div { key: "{item.id}",
                                    span { "{row.title}" }
                                    span { "{row.sub}" }
                                    if let Some(open) = today_dest(item) {
                                        button {
                                            class: "fx-btn fx-btn-ghost",
                                            r#type: "button",
                                            onclick: move |_| open_tab.call(open),
                                            "Open"
                                        }
                                    }
                                    span { "{row.amount}" }
                                }
                            }
                        }
                    },
                    _ => rsx! {},
                }
            }
            section { class: "fx-card", aria_label: "Invoice-to-bank workflow",
                h2 { class: "fx-h2", "Invoice-to-bank workflow" }
                p { class: "fx-muted", "Capture document — Record the source, party, dates, tax, and amount" }
                p { class: "fx-muted", "Review and approve — Review the proposal and posting result before confirming" }
                p { class: "fx-muted", "Schedule payment — Group approved obligations, export the file, and record the bank result" }
                p { class: "fx-muted", "Reconcile and close — Match bank evidence, resolve differences, and lock the period" }
            }
            section { class: "fx-card", aria_label: "Auditable AI",
                h2 { class: "fx-h2", "Let AI prepare; let people decide" }
                p { class: "fx-muted", "Receipt proposals pin the source version and evidence that was actually read. A changed document invalidates the old proposal. AI cannot approve, post, pay, reconcile, or close a period, and the normal workflow remains available when AI is unavailable." }
            }
        }
    }
}

#[component]
pub(super) fn FinanceAppView(port: FinPort, slug: String) -> Element {
    erpx_finance_product_ui::FinanceApp(port.0, slug)
}

pub(super) const FIN_IDS: [&str; 36] = [
    "fx-fin-0", "fx-fin-1", "fx-fin-2", "fx-fin-3", "fx-fin-4", "fx-fin-5", "fx-fin-6",
    "fx-fin-7", "fx-fin-8", "fx-fin-9", "fx-fin-10", "fx-fin-11", "fx-fin-12", "fx-fin-13",
    "fx-fin-14", "fx-fin-15", "fx-fin-16", "fx-fin-17", "fx-fin-18", "fx-fin-19", "fx-fin-20",
    "fx-fin-21", "fx-fin-22", "fx-fin-23", "fx-fin-24", "fx-fin-25", "fx-fin-26",
    "fx-fin-27", "fx-fin-28", "fx-fin-29", "fx-fin-30", "fx-fin-31", "fx-fin-32",
    "fx-fin-33", "fx-fin-34", "fx-fin-35",
];

#[component]
pub(super) fn FinancePanel(port: FinPort, slug: String, record: Option<FinanceRecord>) -> Element {
    let mut screen = use_signal(|| match &record {
        Some(FinanceRecord::Bank) => FinanceScreen::Bank,
        Some(FinanceRecord::YearClosings) => FinanceScreen::YearClosings,
        Some(FinanceRecord::Reports) => FinanceScreen::Reports,
        _ => FinanceScreen::Home,
    });
    let filter_slug = slug.clone();
    let mut fin_filter =
        use_signal(move || (filter_slug, erpx_finance_product_ui::screens::TodayFilter::All));
    let sales_scope = format!(
        "{}/{}/{}",
        slug,
        Arc::as_ptr(&port.0) as *const () as usize,
        selector_stamp(company_snapshot().as_ref())
    );
    let sales_scope_for_signal = sales_scope.clone();
    let mut sales_tab = use_signal(move || (sales_scope_for_signal, "invoices".to_owned()));
    let (sales_stamp, stored_sales_tab) = sales_tab.read().clone();
    let sales_initial = if sales_stamp == sales_scope {
        erpx_finance_product_ui::screens::sales_tab_for_tail(&stored_sales_tab)
            .unwrap_or("invoices")
            .to_owned()
    } else {
        "invoices".to_owned()
    };
    let sales_scope_for_tab = sales_scope.clone();
    let on_sales_tab = Callback::new(move |tab: String| {
        if let Some(tab) = erpx_finance_product_ui::screens::sales_tab_for_tail(&tab) {
            sales_tab.set((sales_scope_for_tab.clone(), tab.to_owned()));
        }
    });
    let sales_receipt_for_signal = sales_scope.clone();
    let mut sales_receipt_id =
        use_signal(move || (sales_receipt_for_signal, None::<String>));
    let sales_closed_for_signal = sales_scope.clone();
    let mut sales_receipt_closed =
        use_signal(move || (sales_closed_for_signal, None::<String>));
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
    let (sales_receipt_stamp, stored_sales_receipt) = sales_receipt_id.read().clone();
    let sales_receipt = if sales_receipt_stamp == sales_scope {
        stored_sales_receipt
    } else {
        None
    };
    let (closed_stamp, stored_closed) = sales_receipt_closed.read().clone();
    let closed_receipt = if closed_stamp == sales_scope {
        stored_closed
    } else {
        None
    };
    let (filter_stamp, stored_filter) = fin_filter.read().clone();
    let today_filter = if filter_stamp == slug {
        stored_filter
    } else {
        erpx_finance_product_ui::screens::TodayFilter::All
    };
    let go_slug = slug.clone();
    let go = Callback::new(move |next: FinanceScreen| {
        fin_filter.set((go_slug.clone(), erpx_finance_product_ui::screens::TodayFilter::All));
        screen.set(next);
    });
    let open_slug = slug.clone();
    let open_fin_tab = Callback::new(move |open: erpx_finance_product_ui::screens::TodayOpen| {
        if let Some(next) = finance_screen(open.tab) {
            fin_filter.set((open_slug.clone(), open.filter));
            screen.set(next);
        }
    });
    let sales_receipt_slug = slug.clone();
    let sales_receipt_scope = sales_scope.clone();
    let on_sales_receipt = Callback::new(move |id: String| {
        if !sales_receipt_slug.is_empty() {
            if let Some(id) =
                finance_id(&id).filter(|id| record_id_ok(id) && !id.contains('%'))
            {
                sales_receipt_id.set((sales_receipt_scope.clone(), Some(id)));
                screen.set(FinanceScreen::SalesReceipt);
            }
        }
    });
    let sales_receipt_back_scope = sales_scope.clone();
    let deep_receipt = match &record {
        Some(FinanceRecord::SalesReceipt(id)) => Some(id.clone()),
        _ => None,
    };
    let on_sales_receipt_back = Callback::new(move |_: ()| {
        let target = match deep_receipt.clone() {
            Some(id) => Some(id),
            None => {
                let (stamp, stored) = sales_receipt_id.read().clone();
                if stamp == sales_receipt_back_scope { stored } else { None }
            }
        };
        sales_receipt_closed.set((sales_receipt_back_scope.clone(), target));
        sales_receipt_id.set((sales_receipt_back_scope.clone(), None));
        sales_tab.set((sales_receipt_back_scope.clone(), "receipts".to_owned()));
        go.call(FinanceScreen::Sales);
    });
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
                    onclick: move |_| go.call(FinanceScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Invoices { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Invoices { "true" } else { "false" },
                    id: FIN_IDS[1],
                    aria_label: "Open invoices",
                    onfocus: move |_| fin_focus.set(1),
                    onclick: move |_| go.call(FinanceScreen::Invoices),
                    span { class: "fx-tile-label", "Invoices" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Invoice { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Invoice { "true" } else { "false" },
                    id: FIN_IDS[2],
                    aria_label: "Open invoice",
                    onfocus: move |_| fin_focus.set(2),
                    onclick: move |_| go.call(FinanceScreen::Invoice),
                    span { class: "fx-tile-label", "Invoice" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Journals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Journals { "true" } else { "false" },
                    id: FIN_IDS[3],
                    aria_label: "Open journals",
                    onfocus: move |_| fin_focus.set(3),
                    onclick: move |_| go.call(FinanceScreen::Journals),
                    span { class: "fx-tile-label", "Journals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::NewJournal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::NewJournal { "true" } else { "false" },
                    id: FIN_IDS[4],
                    aria_label: "Open new journal",
                    onfocus: move |_| fin_focus.set(4),
                    onclick: move |_| go.call(FinanceScreen::NewJournal),
                    span { class: "fx-tile-label", "New journal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Journal { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Journal { "true" } else { "false" },
                    id: FIN_IDS[5],
                    aria_label: "Open journal",
                    onfocus: move |_| fin_focus.set(5),
                    onclick: move |_| go.call(FinanceScreen::Journal),
                    span { class: "fx-tile-label", "Journal" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Bank { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Bank { "true" } else { "false" },
                    id: FIN_IDS[6],
                    aria_label: "Open bank reconciliation",
                    onfocus: move |_| fin_focus.set(6),
                    onclick: move |_| go.call(FinanceScreen::Bank),
                    span { class: "fx-tile-label", "Bank reconciliation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Payments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Payments { "true" } else { "false" },
                    id: FIN_IDS[7],
                    aria_label: "Open payments",
                    onfocus: move |_| fin_focus.set(7),
                    onclick: move |_| go.call(FinanceScreen::Payments),
                    span { class: "fx-tile-label", "Payments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Payment { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Payment { "true" } else { "false" },
                    id: FIN_IDS[8],
                    aria_label: "Open payment",
                    onfocus: move |_| fin_focus.set(8),
                    onclick: move |_| go.call(FinanceScreen::Payment),
                    span { class: "fx-tile-label", "Payment" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Refunds { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Refunds { "true" } else { "false" },
                    id: FIN_IDS[9],
                    aria_label: "Open refunds",
                    onfocus: move |_| fin_focus.set(9),
                    onclick: move |_| go.call(FinanceScreen::Refunds),
                    span { class: "fx-tile-label", "Refunds" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Refund { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Refund { "true" } else { "false" },
                    id: FIN_IDS[10],
                    aria_label: "Open refund",
                    onfocus: move |_| fin_focus.set(10),
                    onclick: move |_| go.call(FinanceScreen::Refund),
                    span { class: "fx-tile-label", "Refund" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Books { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Books { "true" } else { "false" },
                    id: FIN_IDS[11],
                    aria_label: "Open books",
                    onfocus: move |_| fin_focus.set(11),
                    onclick: move |_| go.call(FinanceScreen::Books),
                    span { class: "fx-tile-label", "Books" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::DueDrafts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::DueDrafts { "true" } else { "false" },
                    id: FIN_IDS[12],
                    aria_label: "Open due drafts",
                    onfocus: move |_| fin_focus.set(12),
                    onclick: move |_| go.call(FinanceScreen::DueDrafts),
                    span { class: "fx-tile-label", "Due drafts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::BookAdjustments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::BookAdjustments { "true" } else { "false" },
                    id: FIN_IDS[13],
                    aria_label: "Open book adjustments",
                    onfocus: move |_| fin_focus.set(13),
                    onclick: move |_| go.call(FinanceScreen::BookAdjustments),
                    span { class: "fx-tile-label", "Book adjustments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Accruals { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Accruals { "true" } else { "false" },
                    id: FIN_IDS[14],
                    aria_label: "Open accruals",
                    onfocus: move |_| fin_focus.set(14),
                    onclick: move |_| go.call(FinanceScreen::Accruals),
                    span { class: "fx-tile-label", "Accruals" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::YearClosings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::YearClosings { "true" } else { "false" },
                    id: FIN_IDS[15],
                    aria_label: "Open fiscal closings",
                    onfocus: move |_| fin_focus.set(15),
                    onclick: move |_| go.call(FinanceScreen::YearClosings),
                    span { class: "fx-tile-label", "Fiscal closings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Periods { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Periods { "true" } else { "false" },
                    id: FIN_IDS[16],
                    aria_label: "Open periods",
                    onfocus: move |_| fin_focus.set(16),
                    onclick: move |_| go.call(FinanceScreen::Periods),
                    span { class: "fx-tile-label", "Periods" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Engines { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Engines { "true" } else { "false" },
                    id: FIN_IDS[17],
                    aria_label: "Open calculations",
                    onfocus: move |_| fin_focus.set(17),
                    onclick: move |_| go.call(FinanceScreen::Engines),
                    span { class: "fx-tile-label", "Calculations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::AssetPolicies { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::AssetPolicies { "true" } else { "false" },
                    id: FIN_IDS[18],
                    aria_label: "Open asset policies",
                    onfocus: move |_| fin_focus.set(18),
                    onclick: move |_| go.call(FinanceScreen::AssetPolicies),
                    span { class: "fx-tile-label", "Asset policies" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::AccountingProfiles { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::AccountingProfiles { "true" } else { "false" },
                    id: FIN_IDS[19],
                    aria_label: "Open accounting profiles",
                    onfocus: move |_| fin_focus.set(19),
                    onclick: move |_| go.call(FinanceScreen::AccountingProfiles),
                    span { class: "fx-tile-label", "Accounting profiles" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::App { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::App { "true" } else { "false" },
                    id: FIN_IDS[20],
                    aria_label: "Open finance app",
                    onfocus: move |_| fin_focus.set(20),
                    onclick: move |_| go.call(FinanceScreen::App),
                    span { class: "fx-tile-label", "Finance app" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::TaxRegister { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::TaxRegister { "true" } else { "false" },
                    id: FIN_IDS[21],
                    aria_label: "Open VAT register",
                    onfocus: move |_| fin_focus.set(21),
                    onclick: move |_| go.call(FinanceScreen::TaxRegister),
                    span { class: "fx-tile-label", "VAT register" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::FixedAssets { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::FixedAssets { "true" } else { "false" },
                    id: FIN_IDS[22],
                    aria_label: "Open fixed assets",
                    onfocus: move |_| fin_focus.set(22),
                    onclick: move |_| go.call(FinanceScreen::FixedAssets),
                    span { class: "fx-tile-label", "Fixed assets" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Instruments { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Instruments { "true" } else { "false" },
                    id: FIN_IDS[23],
                    aria_label: "Open instruments",
                    onfocus: move |_| fin_focus.set(23),
                    onclick: move |_| go.call(FinanceScreen::Instruments),
                    span { class: "fx-tile-label", "Instruments" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Sales { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Sales { "true" } else { "false" },
                    id: FIN_IDS[24],
                    aria_label: "Open sales",
                    onfocus: move |_| fin_focus.set(24),
                    onclick: move |_| go.call(FinanceScreen::Sales),
                    span { class: "fx-tile-label", "Sales" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Reports { "true" } else { "false" },
                    id: FIN_IDS[25],
                    aria_label: "Open reports",
                    onfocus: move |_| fin_focus.set(25),
                    onclick: move |_| go.call(FinanceScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Setup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Setup { "true" } else { "false" },
                    id: FIN_IDS[26],
                    aria_label: "Open setup",
                    onfocus: move |_| fin_focus.set(26),
                    onclick: move |_| go.call(FinanceScreen::Setup),
                    span { class: "fx-tile-label", "Setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Accounts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Accounts { "true" } else { "false" },
                    id: FIN_IDS[27],
                    aria_label: "Open accounts",
                    onfocus: move |_| fin_focus.set(27),
                    onclick: move |_| go.call(FinanceScreen::Accounts),
                    span { class: "fx-tile-label", "Accounts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Today { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Today { "true" } else { "false" },
                    id: FIN_IDS[28],
                    aria_label: "Open today",
                    onfocus: move |_| fin_focus.set(28),
                    onclick: move |_| go.call(FinanceScreen::Today),
                    span { class: "fx-tile-label", "Today" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Collections { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Collections { "true" } else { "false" },
                    id: FIN_IDS[29],
                    aria_label: "Open collections",
                    onfocus: move |_| fin_focus.set(29),
                    onclick: move |_| go.call(FinanceScreen::Collections),
                    span { class: "fx-tile-label", "Collections" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::SalesSettings { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::SalesSettings { "true" } else { "false" },
                    id: FIN_IDS[30],
                    aria_label: "Open sales settings",
                    onfocus: move |_| fin_focus.set(30),
                    onclick: move |_| go.call(FinanceScreen::SalesSettings),
                    span { class: "fx-tile-label", "Sales settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::Contracts { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::Contracts { "true" } else { "false" },
                    id: FIN_IDS[31],
                    aria_label: "Open contracts",
                    onfocus: move |_| fin_focus.set(31),
                    onclick: move |_| go.call(FinanceScreen::Contracts),
                    span { class: "fx-tile-label", "Contracts" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::GroupFinance { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::GroupFinance { "true" } else { "false" },
                    id: FIN_IDS[32],
                    aria_label: "Open group finance",
                    onfocus: move |_| fin_focus.set(32),
                    onclick: move |_| go.call(FinanceScreen::GroupFinance),
                    span { class: "fx-tile-label", "Group finance" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::GroupEditions { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::GroupEditions { "true" } else { "false" },
                    id: FIN_IDS[33],
                    aria_label: "Open group editions",
                    onfocus: move |_| fin_focus.set(33),
                    onclick: move |_| go.call(FinanceScreen::GroupEditions),
                    span { class: "fx-tile-label", "Group editions" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::ThaiTax { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::ThaiTax { "true" } else { "false" },
                    id: FIN_IDS[34],
                    aria_label: "Open Thai tax",
                    onfocus: move |_| fin_focus.set(34),
                    onclick: move |_| go.call(FinanceScreen::ThaiTax),
                    span { class: "fx-tile-label", "Thai tax" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == FinanceScreen::ExpenseSetup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == FinanceScreen::ExpenseSetup { "true" } else { "false" },
                    id: FIN_IDS[35],
                    aria_label: "Open expense setup",
                    onfocus: move |_| fin_focus.set(35),
                    onclick: move |_| go.call(FinanceScreen::ExpenseSetup),
                    span { class: "fx-tile-label", "Expense setup" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                FinanceScreen::Home => rsx! {
                    FinanceHomeView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Invoices => rsx! {
                    InvoiceListView { port: port.clone(), slug: slug.clone(), filter: today_filter }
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
                    JournalListView { port: port.clone(), slug: slug.clone(), filter: today_filter }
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
                FinanceScreen::TaxRegister => rsx! {
                    TaxRegisterView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::FixedAssets => rsx! {
                    FixedAssetsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Instruments => rsx! {
                    InstrumentsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Sales => rsx! {
                    SalesView { key: "{sales_scope}", port: port.clone(), slug: slug.clone(), tab: sales_initial.clone(), on_tab: on_sales_tab, on_receipt: Some(on_sales_receipt) }
                },
                FinanceScreen::SalesReceipt => rsx! {
                    div {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| on_sales_receipt_back.call(()),
                            "Back to sales receipts"
                        }
                    }
                    if let Some(id) = &sales_receipt {
                        div { key: "{id}",
                            SalesReceiptView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Open a receipt from Sales receipts." }
                    }
                },
                FinanceScreen::SalesSettings => rsx! {
                    SalesSettingsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Reports => rsx! {
                    FinanceReportsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Setup => rsx! {
                    SetupView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Collections => rsx! {
                    CollectionsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Accounts => rsx! {
                    AccountsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Today => rsx! {
                    FinanceTodayView { port: port.clone(), slug: slug.clone(), open_tab: open_fin_tab }
                },
                FinanceScreen::App => rsx! {
                    FinanceAppView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::Contracts => rsx! {
                    ContractsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::GroupFinance => rsx! {
                    GroupFinanceView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::GroupEditions => rsx! {
                    GroupEditionsView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::ThaiTax => rsx! {
                    ThaiTaxView { port: port.clone(), slug: slug.clone() }
                },
                FinanceScreen::ExpenseSetup => rsx! {
                    ExpenseSetupView { port: port.clone(), slug: slug.clone() }
                },
            }
            match &record {
                Some(FinanceRecord::InvoiceSection(id, section)) => rsx! {
                    InvoiceSectionView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: section.to_string() }
                },
                Some(FinanceRecord::Invoice(id)) if !(now == FinanceScreen::Invoice && invoice.as_ref() == Some(id)) => rsx! {
                    InvoiceRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Journal(id)) if !(now == FinanceScreen::Journal && journal.as_ref() == Some(id)) => rsx! {
                    JournalRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::FixedAsset(id)) => rsx! {
                    FixedAssetRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Payment(id)) if !(now == FinanceScreen::Payment && payment.as_ref() == Some(id)) => rsx! {
                    PaymentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Refund(id)) if !(now == FinanceScreen::Refund && refund.as_ref() == Some(id)) => rsx! {
                    RefundRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::SalesReceipt(id)) if !(now == FinanceScreen::SalesReceipt && sales_receipt.as_ref() == Some(id)) && closed_receipt.as_ref() != Some(id) => rsx! {
                    div {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| on_sales_receipt_back.call(()),
                            "Back to sales receipts"
                        }
                        SalesReceiptView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(FinanceRecord::Instrument(id)) => rsx! {
                    InstrumentRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::InstrumentRun(id)) => rsx! {
                    InstrumentRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::TaxEntry(id)) => rsx! {
                    TaxEntryRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::TaxCorrection(id)) => rsx! {
                    TaxCorrectionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::TaxPackage(id)) => rsx! {
                    TaxPackageRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::BusinessBill(id)) => rsx! {
                    BusinessBillRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::BusinessContract(id)) => rsx! {
                    BusinessContractRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::FinanceRecognition(id)) => rsx! {
                    FinanceRecognitionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::AssetPolicyRun(id)) => rsx! {
                    AssetPolicyRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::CalculationRun(id)) => rsx! {
                    CalculationRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::AccrualRun(id)) => rsx! {
                    AccrualRunRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::AccrualSchedule(id)) => rsx! {
                    AccrualScheduleRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::StatementPackage(id)) => rsx! {
                    StatementPackageRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::CollectionCase(id)) => rsx! {
                    CollectionCaseRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::BankProfile(id)) => rsx! {
                    BankProfileRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::GroupEdition(id)) => rsx! {
                    GroupEditionRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::Expense(id)) => rsx! {
                    ExpenseRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                },
                Some(FinanceRecord::SetupPolicy) if now != FinanceScreen::Setup => rsx! {
                    SetupView { port: port.clone(), slug: slug.clone() }
                },
                Some(FinanceRecord::Books) if now != FinanceScreen::Books => rsx! {
                    BookMappingsView { port: port.clone(), slug: slug.clone() }
                },
                Some(FinanceRecord::SalesSettings) if now != FinanceScreen::SalesSettings => rsx! {
                    SalesSettingsView { port: port.clone(), slug: slug.clone() }
                },
                _ => rsx! {},
            }
        }
    }
}

impl Live {
    pub fn finance_upload_transport(
        self,
        base: &str,
        slug: &str,
    ) -> Option<Arc<dyn erpx_finance_product_ui::port::BytesTransport>> {
        let base = base.trim_end_matches('/');
        (self.blocked.is_none() && erpx_client::slug(slug))
            .then(|| finance_bytes(self, base.to_owned(), slug.to_owned()))
    }
}
