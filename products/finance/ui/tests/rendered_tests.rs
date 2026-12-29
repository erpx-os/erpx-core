use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_finance_product_ui::port::{
    AccrualAccount, AccrualRun, AccrualRunDetail, AccrualRunDetailOutcome, AccrualSchedule,
    AccrualWorkspace, Access, AccountRef,
    AccountingProfile, AccountingProfileWorkspace, AssetPolicyWorkspace,
    BankAutomationTxn, BankAutomationWorkspace, BankCashLine, BankCsvMapping, BankMatch,
    BankMatchGroup, BankMatchGroupBank, BankMatchGroupLine, BankMatchGroupRecordData, BankPage,
    BankTransaction,
    BookAdjustmentPage, BookWorkspace, CalcLabel, CalcRun, CollectionPage,
    BusinessContract, BusinessContractWorkspace, BusinessRecognition, ChartRef, ContractAccount,
    ContractPeriod,
    CreatedJournal, DueDraftPage, EngineWorkspace, ExpensePage, ExpenseRow, FinanceError,
    FinancePort,
    FinancialReport, FixedAsset,
    FixedAssetPage, Fut,
    GroupEdition, GroupEditionPage, GroupFinanceWorkspace, InstrumentContent, InstrumentEdition,
    InstrumentSchedule, InstrumentScheduleRow, InstrumentWorkspace, IntercompanyTransaction, Invoice, InvoiceDetail, InvoicePage,
    Journal, JournalDetail,
    JournalDraftInput, JournalLine, JournalPage, Payment,
    PaymentAllocation, PaymentCandidate, PaymentDetail, PaymentPage, PeriodPage, PeriodRef,
    PmsBookingRefund, PmsBookingRefundPage, PmsRefundAccess,
    Refund, RefundDetail, RefundInstruction, RefundPage, ReportBalanceSheet, ReportProfitAndLoss,
    SalesAccountRef, SalesChartRef, SalesDefaultsEdition, SalesDefaultsWorkspaceData,
    SalesInvoiceListData, SalesInvoiceRow, SalesListFilters, SalesMoneyRow, TaxCorrection,
    TaxCorrectionDetail, TaxCorrectionEntry, TaxEntry, TaxEvidence, TaxWorkspace,
    PlanEdition, PlanningAccount, PlanningWorkspace, StatementEditionWorkspace, StatementPackage,
    Today, TodayAmount, TodayAttention, TrialBalanceRow, YearClosingAccount, YearClosingWorkspace,
    bank_match_group_record_of,
};
use erpx_finance_product_ui::screens::{
    AccrualRunRecord, AccrualRunRecordSection, AccrualScheduleRecord, AccrualScheduleRecordSection,
    Accruals, AccountingProfiles, AssetPolicies, BankReconciliation, BookAdjustments, BookMappings,
    DueDrafts, Engines, ExpenseRecordSection, FinanceApp, FinanceHome, FinanceTab, FixedAssets,
    InstrumentRecord, Instruments, InvoiceList,
    InvoiceRecord, InvoiceRecordPane, InvoiceRecordPaneSection, InvoiceRecordSection, JournalCreate,
    JournalList, JournalRecord, JournalRecordPaneSection, JournalRecordSection, PaymentList,
    PaymentRecord, PaymentRecordPane, PaymentRecordPaneSection, PaymentRecordSection, Periods,
    Accounts, RefundList, RefundRecord, RefundRecordPaneSection, RefundRecordSection, Reports,
    ContractRecord, ContractRecordSection, FinanceRecognitionRecord,
    FinanceRecognitionRecordSection, GroupEditionRecord, GroupEditionRecordPane,
    GroupEditionRecordPaneSection, GroupEditionRecordSection, HotelIndex, HotelIndexBody, Hotels,
    TodayOpen, hotel_index, Sales, SalesNew, SalesSettings,
    Setup,
    StatementPackageRecord, StatementPackageRecordPane,
    StatementPackageRecordPaneSection, StatementPackageRecordSection, TaxCorrectionRecord,
    TaxRegister,
    Today as TodayScreen, YearClosings,
    record_section,
};

#[derive(Clone)]
struct Port(Arc<dyn FinancePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
}

fn home_root(props: RootProps) -> Element {
    FinanceHome(props.port.0, props.holding_slug)
}

fn app_root(props: RootProps) -> Element {
    FinanceApp(props.port.0, props.holding_slug)
}

fn invoice_list_root(props: RootProps) -> Element {
    InvoiceList(props.port.0, props.holding_slug)
}

fn invoice_record_root(props: RootProps) -> Element {
    InvoiceRecord(props.port.0, props.holding_slug, props.id)
}

fn journal_list_root(props: RootProps) -> Element {
    JournalList(props.port.0, props.holding_slug)
}

fn journal_record_root(props: RootProps) -> Element {
    JournalRecord(props.port.0, props.holding_slug, props.id)
}

fn journal_create_root(props: RootProps) -> Element {
    JournalCreate(props.port.0, props.holding_slug)
}

fn bank_root(props: RootProps) -> Element {
    BankReconciliation(props.port.0, props.holding_slug)
}

fn refund_list_root(props: RootProps) -> Element {
    RefundList(props.port.0, props.holding_slug)
}

fn refund_record_root(props: RootProps) -> Element {
    RefundRecord(props.port.0, props.holding_slug, props.id)
}

fn payment_list_root(props: RootProps) -> Element {
    PaymentList(props.port.0, props.holding_slug)
}

fn payment_record_root(props: RootProps) -> Element {
    PaymentRecord(props.port.0, props.holding_slug, props.id)
}

fn instrument_record_root(props: RootProps) -> Element {
    InstrumentRecord(props.port.0, props.holding_slug, props.id)
}

#[derive(Clone, PartialEq, Props)]
struct SectionRootProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn invoice_section_root(props: SectionRootProps) -> Element {
    InvoiceRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn invoice_pane_root(props: RootProps) -> Element {
    InvoiceRecordPane(props.port.0, props.holding_slug, props.id)
}

fn invoice_pane_section_root(props: SectionRootProps) -> Element {
    InvoiceRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn journal_section_root(props: SectionRootProps) -> Element {
    JournalRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn journal_pane_section_root(props: SectionRootProps) -> Element {
    JournalRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn refund_section_root(props: SectionRootProps) -> Element {
    RefundRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn refund_pane_section_root(props: SectionRootProps) -> Element {
    RefundRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn payment_section_root(props: SectionRootProps) -> Element {
    PaymentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn payment_pane_root(props: RootProps) -> Element {
    PaymentRecordPane(props.port.0, props.holding_slug, props.id)
}

fn payment_pane_section_root(props: SectionRootProps) -> Element {
    PaymentRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn accrual_schedule_section_root(props: SectionRootProps) -> Element {
    AccrualScheduleRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn accrual_run_section_root(props: SectionRootProps) -> Element {
    AccrualRunRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn reports_root(props: RootProps) -> Element {
    Reports(props.port.0, props.holding_slug)
}

fn setup_root(props: RootProps) -> Element {
    Setup(props.port.0, props.holding_slug)
}

fn sales_new_root(props: RootProps) -> Element {
    SalesNew(props.port.0, props.holding_slug, "receivable".to_owned(), None)
}

fn sales_root(props: RootProps) -> Element {
    Sales(props.port.0, props.holding_slug)
}

fn sales_settings_root(props: RootProps) -> Element {
    SalesSettings(props.port.0, props.holding_slug)
}

fn accounts_root(props: RootProps) -> Element {
    Accounts(props.port.0, props.holding_slug)
}

fn today_root(props: RootProps) -> Element {
    TodayScreen(props.port.0, props.holding_slug)
}

fn books_root(props: RootProps) -> Element {
    BookMappings(props.port.0, props.holding_slug)
}

fn due_root(props: RootProps) -> Element {
    DueDrafts(props.port.0, props.holding_slug)
}

fn adjustments_root(props: RootProps) -> Element {
    BookAdjustments(props.port.0, props.holding_slug)
}

fn accruals_root(props: RootProps) -> Element {
    Accruals(props.port.0, props.holding_slug)
}

fn engines_root(props: RootProps) -> Element {
    Engines(props.port.0, props.holding_slug)
}

fn accrual_schedule_record_root(props: RootProps) -> Element {
    AccrualScheduleRecord(props.port.0, props.holding_slug, props.id)
}

fn accrual_run_record_root(props: RootProps) -> Element {
    AccrualRunRecord(props.port.0, props.holding_slug, props.id)
}

fn profiles_root(props: RootProps) -> Element {
    AccountingProfiles(props.port.0, props.holding_slug)
}

fn periods_root(props: RootProps) -> Element {
    Periods(props.port.0, props.holding_slug)
}

fn asset_policies_root(props: RootProps) -> Element {
    AssetPolicies(props.port.0, props.holding_slug)
}

fn fixed_root(props: RootProps) -> Element {
    FixedAssets(props.port.0, props.holding_slug)
}

fn instruments_root(props: RootProps) -> Element {
    Instruments(props.port.0, props.holding_slug)
}

fn tax_root(props: RootProps) -> Element {
    TaxRegister(props.port.0, props.holding_slug)
}

fn tax_correction_record_root(props: RootProps) -> Element {
    TaxCorrectionRecord(props.port.0, props.holding_slug, props.id)
}

fn year_root(props: RootProps) -> Element {
    YearClosings(props.port.0, props.holding_slug)
}

fn statement_package_root(props: RootProps) -> Element {
    StatementPackageRecord(props.port.0, props.holding_slug, props.id)
}

fn statement_package_section_root(props: SectionRootProps) -> Element {
    StatementPackageRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn statement_package_pane_root(props: RootProps) -> Element {
    StatementPackageRecordPane(props.port.0, props.holding_slug, props.id)
}

fn statement_package_pane_section_root(props: SectionRootProps) -> Element {
    StatementPackageRecordPaneSection(
        props.port.0,
        props.holding_slug,
        props.id,
        props.section,
    )
}

fn finance_recognition_record_root(props: RootProps) -> Element {
    FinanceRecognitionRecord(props.port.0, props.holding_slug, props.id)
}

fn finance_recognition_section_root(props: SectionRootProps) -> Element {
    FinanceRecognitionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn contract_record_root(props: RootProps) -> Element {
    ContractRecord(props.port.0, props.holding_slug, props.id)
}

fn contract_record_section_root(props: SectionRootProps) -> Element {
    ContractRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn group_edition_record_root(props: RootProps) -> Element {
    GroupEditionRecord(props.port.0, props.holding_slug, props.id)
}

fn group_edition_section_root(props: SectionRootProps) -> Element {
    GroupEditionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn group_edition_pane_root(props: RootProps) -> Element {
    GroupEditionRecordPane(props.port.0, props.holding_slug, props.id)
}

fn group_edition_pane_section_root(props: SectionRootProps) -> Element {
    GroupEditionRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn expense_section_root(props: SectionRootProps) -> Element {
    ExpenseRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

#[derive(Clone)]
struct ExpenseSwitchProps {
    current: Arc<std::sync::Mutex<SectionRootProps>>,
}

impl PartialEq for ExpenseSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.current, &other.current)
    }
}

fn expense_section_switch_root(props: ExpenseSwitchProps) -> Element {
    let current = props.current.lock().expect("expense switch props").clone();
    ExpenseRecordSection(
        current.port.0,
        current.holding_slug,
        current.id,
        current.section,
    )
}

#[derive(Clone)]
struct JournalSwitchProps {
    current: Arc<std::sync::Mutex<SectionRootProps>>,
}

impl PartialEq for JournalSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.current, &other.current)
    }
}

fn journal_section_switch_root(props: JournalSwitchProps) -> Element {
    let current = props.current.lock().expect("journal switch props").clone();
    JournalRecordSection(
        current.port.0,
        current.holding_slug,
        current.id,
        current.section,
    )
}

fn hotels_root(props: RootProps) -> Element {
    Hotels(props.port.0, props.holding_slug)
}

#[derive(Clone, PartialEq, Props)]
struct HotelIndexProps {
    read: bool,
    open: bool,
}

fn hotel_accounts_root(props: HotelIndexProps) -> Element {
    let access = Access {
        read: props.read,
        write: false,
        approve: false,
        pay: false,
        role: None,
    };
    let open = props.open.then(|| Callback::new(|_open: TodayOpen| {}));
    HotelIndexBody(HotelIndex::Accounts, &access, open)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

struct FormText {
    value: String,
}

impl dioxus::html::HasFileData for FormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for FormText {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
        vec![(
            "value".to_owned(),
            dioxus::html::FormValue::Text(self.value.clone()),
        )]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct Click;

impl dioxus::html::InteractionLocation for Click {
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

impl dioxus::html::InteractionElementOffset for Click {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for Click {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for Click {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for Click {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for KeyData {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct CreateGate {
    open: std::sync::Mutex<bool>,
    waker: std::sync::Mutex<Option<std::task::Waker>>,
}

impl CreateGate {
    fn new() -> Self {
        Self {
            open: std::sync::Mutex::new(false),
            waker: std::sync::Mutex::new(None),
        }
    }

    fn release(&self) {
        *self.open.lock().expect("create gate") = true;
        if let Some(waker) = self.waker.lock().expect("create gate").take() {
            waker.wake();
        }
    }

    async fn wait(&self) {
        std::future::poll_fn(|cx| {
            let open = self.open.lock().expect("create gate");
            if *open {
                std::task::Poll::Ready(())
            } else {
                *self.waker.lock().expect("create gate") = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        })
        .await;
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
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<FormText>().expect("form text events carry text");
        dioxus::html::FormData::new(FormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<KeyData>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<Click>().expect("click events carry click data");
        dioxus::html::MouseData::new(Click)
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

struct TreeEl {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<TreeEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![TreeEl {
                tag: String::new(),
                text: String::new(),
                attrs: Vec::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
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
        let copy = TreeEl {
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
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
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
                    self.els.push(TreeEl {
                        tag,
                        text: String::new(),
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(TreeEl {
                        tag: String::new(),
                        text: value,
                        attrs: Vec::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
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
                        let at = self
                            .els[parent]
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
                        let at = self
                            .els[parent]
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
                        let at = self
                            .els[parent]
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
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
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

    fn field_id(&self, html_id: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, html_id: &str, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, html_id, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, html_id, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field element id")
    }

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn buttons(&self, label: &str) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, label: &str, out: &mut Vec<usize>) {
            if tree.els[idx].tag == "button" && tree.text_of(idx).trim() == label {
                out.push(idx);
            }
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, label, out);
            }
        }
        let mut out = Vec::new();
        walk(self, 0, label, &mut out);
        out
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = *self
            .buttons(label)
            .first()
            .expect("button element");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button element id")
    }

    fn button_count(&self, label: &str) -> usize {
        self.buttons(label).len()
    }

    fn button_id_at(&self, label: &str, index: usize) -> ElementId {
        let node = self
            .buttons(label)
            .get(index)
            .copied()
            .expect("button element");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button element id")
    }
}

fn render_with_change<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
    html_id: &str,
    value: &str,
) -> Rendered {
    install_converter();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    let mut tree = Tree::new();
    let mutations = dom.rebuild_to_vec();
    collect(&mut out, &mutations);
    tree.apply(mutations);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
    let id = tree.field_id(html_id);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "change", event, id);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
    out
}

enum ClickStep<'a> {
    ById(&'a str),
    Button(&'a str),
    ButtonAt(&'a str, usize),
}

fn render_with_clicks<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
    steps: &[ClickStep],
) -> (Vec<Rendered>, Tree) {
    install_converter();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut tree = Tree::new();
    let mut legs = Vec::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut leg, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
    legs.push(leg);
    for step in steps {
        let id = match step {
            ClickStep::ById(html_id) => tree.field_id(html_id),
            ClickStep::Button(label) => tree.button_id(label),
            ClickStep::ButtonAt(label, index) => tree.button_id_at(label, *index),
        };
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        dom.runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        let mut leg = Rendered::default();
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut leg, &mutations);
            tree.apply(mutations);
            if done {
                break;
            }
        }
        legs.push(leg);
    }
    (legs, tree)
}

enum DriveStep<'a> {
    Change(&'a str, &'a str),
    Input(&'a str, &'a str),
    Enter(&'a str),
    Button(&'a str),
}

fn drive_steps<P: Clone + PartialEq + 'static>(
    root: fn(P) -> Element,
    props: P,
    steps: &[DriveStep],
    hook: &mut dyn FnMut(usize, &Tree),
) -> (Vec<Rendered>, Tree) {
    install_converter();
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut tree = Tree::new();
    let mut legs = Vec::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut leg, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
    legs.push(leg);
    for (index, step) in steps.iter().enumerate() {
        let (name, id, data): (&str, ElementId, Rc<dyn Any>) = match step {
            DriveStep::Change(html_id, value) => (
                "change",
                tree.field_id(html_id),
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                    value: (*value).to_owned(),
                }))) as Rc<dyn Any>,
            ),
            DriveStep::Input(html_id, value) => (
                "input",
                tree.field_id(html_id),
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                    value: (*value).to_owned(),
                }))) as Rc<dyn Any>,
            ),
            DriveStep::Enter(html_id) => (
                "keydown",
                tree.field_id(html_id),
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
                    key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
                    code: dioxus::html::Code::Enter,
                }))) as Rc<dyn Any>,
            ),
            DriveStep::Button(label) => (
                "click",
                tree.button_id(label),
                Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            ),
        };
        dom.runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, Event::new(data, true), id);
        let mut leg = Rendered::default();
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut leg, &mutations);
            tree.apply(mutations);
            if done {
                break;
            }
        }
        hook(index, &tree);
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut leg, &mutations);
            tree.apply(mutations);
            if done {
                break;
            }
        }
        legs.push(leg);
    }
    (legs, tree)
}

#[derive(Clone)]
struct SwitchProps {
    current: Arc<std::sync::Mutex<RootProps>>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.current, &other.current)
    }
}

fn switch_root(props: SwitchProps) -> Element {
    let current = props.current.lock().expect("switch props").clone();
    TodayScreen(current.port.0, current.holding_slug)
}

#[derive(Clone)]
struct PaymentSwitchProps {
    current: Arc<std::sync::Mutex<RootProps>>,
}

impl PartialEq for PaymentSwitchProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.current, &other.current)
    }
}

fn payment_switch_root(props: PaymentSwitchProps) -> Element {
    let current = props.current.lock().expect("payment switch props").clone();
    PaymentList(current.port.0, current.holding_slug)
}

fn settle(dom: &mut VirtualDom, tree: &mut Tree) -> Rendered {
    let mut out = Rendered::default();
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        tree.apply(mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn section_props(fake: Fake, id: &str, section: Option<&str>) -> SectionRootProps {
    SectionRootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.map(str::to_owned),
    }
}

fn run_ready<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context as TaskContext, Poll, Waker};
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn full_access() -> Access {
    Access {
        read: true,
        write: true,
        approve: true,
        pay: true,
        role: Some("accountant".to_owned()),
    }
}

fn sample_invoice_detail() -> InvoiceDetail {
    InvoiceDetail {
        invoice: Invoice {
            id: "inv1".to_owned(),
            number: "INV-901".to_owned(),
            counterparty: "Acme Co".to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "paid".to_owned(),
            due_date: None,
            outstanding_minor: None,
        },
        version: 2,
        kind: "receivable".to_owned(),
        source_type: "standalone".to_owned(),
        access: full_access(),
    }
}

fn sample_journal_detail() -> JournalDetail {
    JournalDetail {
        journal: Journal {
            id: "j1".to_owned(),
            number: "JV-901".to_owned(),
            memo: "Opening balance".to_owned(),
            total_minor: 100_000,
            currency: "THB".to_owned(),
            state: "posted".to_owned(),
        },
        lines: vec![
            JournalLine {
                account_id: "acct-cash".to_owned(),
                account_code: "1000".to_owned(),
                account_name: "Cash".to_owned(),
                description: "Cash in".to_owned(),
                debit_minor: 100_000,
                credit_minor: 0,
            },
            JournalLine {
                account_id: "acct-sales".to_owned(),
                account_code: "4000".to_owned(),
                account_name: "Sales".to_owned(),
                description: "Sales income".to_owned(),
                debit_minor: 0,
                credit_minor: 100_000,
            },
        ],
        debit_total: 100_000,
        credit_total: 100_000,
        version: Some(2),
        chart_id: Some("chart1".to_owned()),
        period_id: Some("period1".to_owned()),
        entry_date: Some("2026-01-15".to_owned()),
        source_type: Some("manual".to_owned()),
        source_id: None,
        is_opening: Some(false),
        fx_rate_micros: Some(1_000_000),
        access: full_access(),
    }
}

fn sample_refund_detail() -> RefundDetail {
    RefundDetail {
        refund: Refund {
            id: "ref1".to_owned(),
            number: "RF-901".to_owned(),
            counterparty: "Acme Co".to_owned(),
            amount_minor: 25_000,
            outstanding_minor: 25_000,
            currency: "THB".to_owned(),
            status: "pending".to_owned(),
            direction: "outbound".to_owned(),
            version: 3,
            beneficiary_name: Some("Niran".to_owned()),
            beneficiary_account: Some("123-4".to_owned()),
        },
        instructions: vec![RefundInstruction {
            id: "ri1".to_owned(),
            amount_minor: 25_000,
            planned_date: "2026-12-20".to_owned(),
            bank_account: "KBANK 123".to_owned(),
            status: "planned".to_owned(),
            version: 1,
        }],
        return_date: None,
        source_purchase: None,
        can_approve: true,
        can_pay: true,
        can_review_exception: false,
        access: full_access(),
    }
}

fn sample_payment() -> Payment {
    Payment {
        id: "pay1".to_owned(),
        number: "PAY-901".to_owned(),
        kind: "outgoing".to_owned(),
        counterparty: "Northstar".to_owned(),
        payment_date: "2026-12-18".to_owned(),
        amount_minor: 75_000,
        outstanding_minor: 75_000,
        currency: "THB".to_owned(),
        status: "draft".to_owned(),
    }
}

fn sample_payment_detail() -> PaymentDetail {
    PaymentDetail {
        payment: sample_payment(),
        withheld_minor: 0,
        bank_account: Some("KBANK 123".to_owned()),
        journal_id: Some("j1".to_owned()),
        party_id: Some("party1".to_owned()),
        party_code: Some("NS-01".to_owned()),
        settlement_invoice_id: Some("inv1".to_owned()),
        version: 2,
        created_by: "u-creator".to_owned(),
        approved_by: None,
        released_by: None,
        allocations: vec![PaymentAllocation {
            id: "alloc1".to_owned(),
            invoice_id: "inv1".to_owned(),
            invoice_number: "INV-901".to_owned(),
            status: "applied".to_owned(),
            amount_minor: 75_000,
            created_at: 1_700_000_000,
        }],
        access: full_access(),
        current_user_id: Some("u-reviewer".to_owned()),
    }
}

fn sample_tax_entry(id: &str, reference: &str, claim_month: &str, tax_minor: i64) -> TaxEntry {
    TaxEntry {
        id: id.to_owned(),
        source_type: "invoice".to_owned(),
        source_id: "inv-source-9".to_owned(),
        source_version: 2,
        direction: "output".to_owned(),
        document_date: "2026-02-01".to_owned(),
        accounting_date: "2026-02-01".to_owned(),
        tax_point_date: "2026-02-01".to_owned(),
        claim_month: claim_month.to_owned(),
        document_reference: reference.to_owned(),
        treatment: "standard".to_owned(),
        deductible_bps: 10_000,
        taxable_minor: 100_000,
        tax_minor,
        deductible_minor: 0,
        status: "approved".to_owned(),
        version: 2,
        prepared_by: "user-1".to_owned(),
        reviewed_by: Some("user-2".to_owned()),
        review_reason: None,
        correction_id: Some("corr1".to_owned()),
        replaces_entry_id: None,
        original_entry_id: Some("entry-root-9".to_owned()),
        evidence: TaxEvidence {
            legal_basis: "Revenue Code section 82".to_owned(),
            tax_point_evidence: "Delivered on 1 Feb".to_owned(),
            document_evidence: "Original tax invoice held".to_owned(),
        },
    }
}

fn sample_tax_correction_detail() -> TaxCorrectionDetail {
    TaxCorrectionDetail {
        correction: TaxCorrection {
            id: "corr1".to_owned(),
            root_entry_id: "entry-root-9".to_owned(),
            family_source_id: "inv-source-9".to_owned(),
            reason: "Correct the claim month".to_owned(),
            status: "approved".to_owned(),
            version: 2,
            prepared_by: "user-1".to_owned(),
            reviewed_by: Some("user-2".to_owned()),
            review_reason: None,
        },
        entries: vec![TaxCorrectionEntry {
            previous: sample_tax_entry("entry-prev-9", "TAX-901", "2026-01", 7_000),
            replacement: sample_tax_entry("entry-repl-9", "TAX-902", "2026-02", 7_500),
        }],
        access: full_access(),
        viewer_id: Some("user-9".to_owned()),
    }
}

fn sample_report() -> FinancialReport {
    FinancialReport {
        start_date: Some("2026-01-01".to_owned()),
        end_date: Some("2026-01-31".to_owned()),
        balance_sheet: ReportBalanceSheet {
            assets: "1000.00".to_owned(),
            liabilities: "250.00".to_owned(),
            equity: "750.00".to_owned(),
            recorded_equity: "700.00".to_owned(),
            unclosed_profit: "50.00".to_owned(),
        },
        profit_and_loss: ReportProfitAndLoss {
            revenue: "50.00".to_owned(),
            expenses: "0.00".to_owned(),
            other_income: "0.00".to_owned(),
            other_expenses: "0.00".to_owned(),
            net_profit: "50.00".to_owned(),
        },
        trial_balance: vec![
            TrialBalanceRow {
                id: "acct-cash".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                debit_minor: 100_000,
                credit_minor: 0,
                balance_minor: 100_000,
            },
            TrialBalanceRow {
                id: "acct-sales".to_owned(),
                code: "4000".to_owned(),
                name: "Sales".to_owned(),
                category: "revenue".to_owned(),
                debit_minor: 0,
                credit_minor: 5_000,
                balance_minor: -5_000,
            },
        ],
        access: full_access(),
    }
}

fn sample_today() -> Today {
    Today {
        can_approve: true,
        can_pay: false,
        can_prepare: true,
        currency: Some("THB".to_owned()),
        total_attention: 5,
        attention: vec![
            TodayAttention {
                id: "receivable-overdue".to_owned(),
                label: "Overdue receivables".to_owned(),
                description: "Follow up collection and record the contact evidence".to_owned(),
                count: 2,
                amount_minor: Some(10_000),
                currency: Some("THB".to_owned()),
                amounts: vec![TodayAmount {
                    currency: "THB".to_owned(),
                    amount_minor: 10_000,
                }],
                href: "finance/invoices?kind=receivable&queue=open".to_owned(),
                tone: "urgent".to_owned(),
            },
            TodayAttention {
                id: "invoice-review".to_owned(),
                label: "Documents to review".to_owned(),
                description: "Review the party, dates, tax, and accounts before approval".to_owned(),
                count: 3,
                amount_minor: None,
                currency: Some("THB".to_owned()),
                amounts: Vec::new(),
                href: "finance/invoices?status=draft".to_owned(),
                tone: "attention".to_owned(),
            },
        ],
    }
}

fn sample_sales_list() -> SalesInvoiceListData {
    SalesInvoiceListData {
        items: vec![
            SalesInvoiceRow {
                id: "inv1".to_owned(),
                number: "INV-901".to_owned(),
                party_id: "party-1".to_owned(),
                party_name: "Acme Co".to_owned(),
                invoice_date: "2026-01-10".to_owned(),
                due_date: "2026-02-09".to_owned(),
                currency: "THB".to_owned(),
                subtotal_minor: 186_400,
                tax_minor: 0,
                total_minor: 186_400,
                outstanding_minor: 0,
                status: "paid".to_owned(),
                version: 2,
            },
            SalesInvoiceRow {
                id: "inv2".to_owned(),
                number: "INV-902".to_owned(),
                party_id: "party-2".to_owned(),
                party_name: "Northstar".to_owned(),
                invoice_date: "2026-01-12".to_owned(),
                due_date: "2026-02-11".to_owned(),
                currency: "THB".to_owned(),
                subtotal_minor: 5_000,
                tax_minor: 0,
                total_minor: 5_000,
                outstanding_minor: 5_000,
                status: "draft".to_owned(),
                version: 1,
            },
        ],
        summary: vec![SalesMoneyRow {
            currency: "THB".to_owned(),
            awaiting_minor: Some(50_000),
            overdue_minor: Some(12_500),
            received_minor: None,
        }],
        received: vec![SalesMoneyRow {
            currency: "THB".to_owned(),
            awaiting_minor: None,
            overdue_minor: None,
            received_minor: Some(186_400),
        }],
        next_cursor: None,
        previous_cursor: None,
        has_more: false,
        permission_required: None,
        access: full_access(),
    }
}

fn sample_sales_defaults() -> SalesDefaultsWorkspaceData {
    SalesDefaultsWorkspaceData {
        editions: vec![SalesDefaultsEdition {
            id: "def-1".to_owned(),
            chart_id: "chart1".to_owned(),
            currency: "THB".to_owned(),
            receivable_account_id: "acct-ar".to_owned(),
            revenue_account_id: "acct-rev".to_owned(),
            tax_account_id: Some("acct-tax".to_owned()),
            status: "approved".to_owned(),
            version: 2,
            reason: "Approved company sales accounts".to_owned(),
            created_by: "preparer-1".to_owned(),
            reviewed_by: None,
            review_reason: None,
        }],
        charts: vec![SalesChartRef {
            id: "chart1".to_owned(),
            name: "Main chart".to_owned(),
            base_currency: "THB".to_owned(),
            status: "active".to_owned(),
        }],
        accounts: vec![
            SalesAccountRef {
                id: "acct-ar".to_owned(),
                chart_id: "chart1".to_owned(),
                code: "1100".to_owned(),
                name: "Receivables".to_owned(),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                status: "active".to_owned(),
                control_kind: Some("receivable".to_owned()),
            },
            SalesAccountRef {
                id: "acct-rev".to_owned(),
                chart_id: "chart1".to_owned(),
                code: "4000".to_owned(),
                name: "Revenue".to_owned(),
                category: "revenue".to_owned(),
                currency: "THB".to_owned(),
                status: "active".to_owned(),
                control_kind: None,
            },
            SalesAccountRef {
                id: "acct-tax".to_owned(),
                chart_id: "chart1".to_owned(),
                code: "2150".to_owned(),
                name: "Output VAT".to_owned(),
                category: "liability".to_owned(),
                currency: "THB".to_owned(),
                status: "active".to_owned(),
                control_kind: Some("none".to_owned()),
            },
        ],
        parties: Vec::new(),
        usable_defaults: vec!["def-1".to_owned()],
        issues: Vec::new(),
        access: full_access(),
        viewer_id: Some("reviewer-1".to_owned()),
    }
}

fn sample_bank_automation(access: Access) -> BankAutomationWorkspace {
    let page = CollectionPage {
        next_cursor: None,
        previous_cursor: None,
    };
    BankAutomationWorkspace {
        mappings: vec![BankCsvMapping {
            id: "map1".to_owned(),
            name: "KBANK CSV".to_owned(),
        }],
        groups: vec![BankMatchGroup {
            id: "grp-901".to_owned(),
            currency: "THB".to_owned(),
            status: "proposed".to_owned(),
            version: 1,
            proposed_by: "user-2".to_owned(),
            reason: Some("Exact amount and date evidence".to_owned()),
            banks: vec![BankMatchGroupBank {
                id: "bank1".to_owned(),
                external_id: "EXT-901".to_owned(),
                transaction_date: "2026-12-18".to_owned(),
                amount_minor: -50_000,
                currency: "THB".to_owned(),
            }],
            lines: vec![BankMatchGroupLine {
                id: "line1".to_owned(),
                journal_id: "j1".to_owned(),
                entry_date: "2026-12-18".to_owned(),
                debit_minor: 75_000,
                credit_minor: 0,
            }],
        }],
        suggestions: Vec::new(),
        rows: vec![BankAutomationTxn {
            id: "bank1".to_owned(),
            external_id: "EXT-901".to_owned(),
            description: "Customer receipt".to_owned(),
            transaction_date: "2026-12-18".to_owned(),
            amount_minor: -50_000,
            currency: "THB".to_owned(),
        }],
        targets: vec![BankCashLine {
            id: "line1".to_owned(),
            description: "Opening cash".to_owned(),
            debit_minor: 75_000,
            credit_minor: 0,
            journal_id: "j1".to_owned(),
            journal_number: "JV-901".to_owned(),
            currency: "THB".to_owned(),
            entry_date: "2026-12-18".to_owned(),
        }],
        suggestion_targets: Vec::new(),
        bank_page: page.clone(),
        cash_page: page.clone(),
        group_page: page,
        access,
        viewer_id: Some("user-1".to_owned()),
    }
}

#[derive(Clone)]
struct Fake {
    invoices: Vec<Invoice>,
    journals: Vec<Journal>,
    invoice_detail: Option<InvoiceDetail>,
    journal_detail: Option<JournalDetail>,
    refunds: Vec<Refund>,
    refund_detail: Option<RefundDetail>,
    payments: Vec<Payment>,
    payment_detail: Option<PaymentDetail>,
    bank: Vec<BankTransaction>,
    bank_automation: Option<BankAutomationWorkspace>,
    charts: Vec<ChartRef>,
    periods: Vec<PeriodRef>,
    accounts: Vec<AccountRef>,
    access: Access,
    fail: Option<FinanceError>,
    report: Option<FinancialReport>,
    books: Option<BookWorkspace>,
    profiles: Option<AccountingProfileWorkspace>,
    period_page: Option<PeriodPage>,
    sales_defaults: Option<SalesDefaultsWorkspaceData>,
    sales_list: Option<SalesInvoiceListData>,
    due_page: Option<DueDraftPage>,
    adjustment_page: Option<BookAdjustmentPage>,
    accruals: Option<AccrualWorkspace>,
    engines: Option<EngineWorkspace>,
    asset_policies: Option<AssetPolicyWorkspace>,
    fixed_page: Option<FixedAssetPage>,
    instruments: Option<InstrumentWorkspace>,
    tax: Option<TaxWorkspace>,
    tax_correction_detail: Option<TaxCorrectionDetail>,
    years: Option<YearClosingWorkspace>,
    statement_packages: Vec<StatementPackage>,
    stmt_workspace: Option<StatementEditionWorkspace>,
    plan_workspace: Option<PlanningWorkspace>,
    planning_enabled: bool,
    expenses: Vec<ExpenseRow>,
    expense_calls: Arc<std::sync::Mutex<usize>>,
    group_editions: Vec<GroupEdition>,
    contract_workspace: Option<BusinessContractWorkspace>,
    today: Option<Today>,
    create_keys: Arc<std::sync::Mutex<Vec<String>>>,
    create_gate: Arc<CreateGate>,
    today_gate: Option<Arc<CreateGate>>,
    today_calls: Arc<std::sync::Mutex<usize>>,
    today_errors: Arc<std::sync::Mutex<Vec<FinanceError>>>,
}

impl Fake {
    fn sample() -> Self {
        let invoice_detail = sample_invoice_detail();
        let journal_detail = sample_journal_detail();
        let refund_detail = sample_refund_detail();
        Self {
            invoices: vec![
                invoice_detail.invoice.clone(),
                Invoice {
                    id: "inv2".to_owned(),
                    number: "INV-902".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "draft".to_owned(),
                    due_date: None,
                    outstanding_minor: None,
                },
            ],
            journals: vec![journal_detail.journal.clone()],
            invoice_detail: Some(invoice_detail),
            journal_detail: Some(journal_detail),
            refunds: vec![refund_detail.refund.clone()],
            refund_detail: Some(refund_detail),
            payments: vec![sample_payment()],
            payment_detail: Some(sample_payment_detail()),
            bank: vec![BankTransaction {
                id: "bank1".to_owned(),
                external_id: "EXT-901".to_owned(),
                description: "Customer receipt".to_owned(),
                transaction_date: "2026-12-18".to_owned(),
                amount_minor: -50_000,
                currency: "THB".to_owned(),
                match_status: "unmatched".to_owned(),
                matched_type: None,
                matched_id: None,
                version: 2,
                bank_account: "KBANK 123".to_owned(),
                statement_number: "ST-1".to_owned(),
            }],
            bank_automation: Some(sample_bank_automation(full_access())),
            charts: vec![ChartRef {
                id: "chart1".to_owned(),
                name: "Main chart".to_owned(),
                base_currency: "THB".to_owned(),
                status: "active".to_owned(),
            }],
            periods: vec![PeriodRef {
                id: "period1".to_owned(),
                name: "Jan 2026".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
            }],
            accounts: vec![
                AccountRef {
                    id: "acct-cash".to_owned(),
                    code: "1000".to_owned(),
                    name: "Cash".to_owned(),
                    status: "active".to_owned(),
                    currency: Some("THB".to_owned()),
                },
                AccountRef {
                    id: "acct-sales".to_owned(),
                    code: "4000".to_owned(),
                    name: "Sales".to_owned(),
                    status: "active".to_owned(),
                    currency: Some("THB".to_owned()),
                },
            ],
            access: full_access(),
            fail: None,
            report: Some(sample_report()),
            books: Some(BookWorkspace {
                rules: Vec::new(),
                mappings: Vec::new(),
                definitions: Vec::new(),
                values: Vec::new(),
                charts: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
            profiles: Some(AccountingProfileWorkspace {
                profiles: Vec::new(),
                charts: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
            period_page: Some(PeriodPage {
                items: vec![PeriodRef {
                    id: "period1".to_owned(),
                    name: "Jan 2026".to_owned(),
                    start_date: "2026-01-01".to_owned(),
                    end_date: "2026-01-31".to_owned(),
                    state: "open".to_owned(),
                }],
                access: full_access(),
            }),
            sales_defaults: Some(sample_sales_defaults()),
            sales_list: Some(sample_sales_list()),
            due_page: Some(DueDraftPage {
                items: Vec::new(),
                access: full_access(),
            }),
            adjustment_page: Some(BookAdjustmentPage {
                items: Vec::new(),
                access: full_access(),
            }),
            accruals: Some(AccrualWorkspace {
                schedules: Vec::new(),
                runs: Vec::new(),
                accounts: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
            engines: Some(EngineWorkspace {
                runs: vec![CalcRun {
                    id: "run-1".to_owned(),
                    kind: "cash_flow".to_owned(),
                    status: "prepared".to_owned(),
                    version: 1,
                    currency: "THB".to_owned(),
                    currency_scale: 2,
                    policy_id: None,
                    policy_version: 1,
                    period_id: None,
                    source_hash: "hash-1".to_owned(),
                    prepared_by: "user-1".to_owned(),
                    reviewed_by: None,
                    approved_by: None,
                    journal_id: None,
                }],
                counts: Vec::new(),
                periods: vec![PeriodRef {
                    id: "period1".to_owned(),
                    name: "Jan 2026".to_owned(),
                    start_date: "2026-01-01".to_owned(),
                    end_date: "2026-01-31".to_owned(),
                    state: "open".to_owned(),
                }],
                labels: vec![
                    CalcLabel { kind: "allocation".to_owned(), label: "Allocation".to_owned() },
                    CalcLabel { kind: "cash_flow".to_owned(), label: "Cash flow".to_owned() },
                    CalcLabel { kind: "consolidation".to_owned(), label: "Group reporting / NCI / Goodwill".to_owned() },
                    CalcLabel { kind: "thai_statutory".to_owned(), label: "Thai statutory".to_owned() },
                    CalcLabel { kind: "manufacturing_cost".to_owned(), label: "Manufacturing cost".to_owned() },
                    CalcLabel { kind: "reconciliation".to_owned(), label: "Reconciliation".to_owned() },
                ],
                access: full_access(),
                current_user_id: Some("user-2".to_owned()),
            }),
            asset_policies: Some(AssetPolicyWorkspace {
                policies: Vec::new(),
                runs: Vec::new(),
                assets: Vec::new(),
                books: Vec::new(),
                periods: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
            fixed_page: Some(FixedAssetPage {
                items: Vec::new(),
                access: full_access(),
            }),
            instruments: Some(InstrumentWorkspace {
                editions: Vec::new(),
                runs: Vec::new(),
                accounts: Vec::new(),
                periods: Vec::new(),
                bank: Vec::new(),
                access: full_access(),
                viewer_id: Some("user-1".to_owned()),
            }),
            tax: Some(TaxWorkspace {
                chart_id: "chart1".to_owned(),
                filing_month: "2026-01".to_owned(),
                profiles: Vec::new(),
                entries: Vec::new(),
                candidates: Vec::new(),
                packages: Vec::new(),
                corrections: Vec::new(),
                reconciliation: None,
                access: full_access(),
                viewer_id: Some("user-1".to_owned()),
            }),
            tax_correction_detail: Some(sample_tax_correction_detail()),
            years: Some(YearClosingWorkspace {
                closings: Vec::new(),
                accounts: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
            stmt_workspace: None,
            plan_workspace: None,
            planning_enabled: false,
            statement_packages: vec![StatementPackage {
                id: "pkg-1".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                comparative_start_date: "2025-01-01".to_owned(),
                comparative_end_date: "2025-01-31".to_owned(),
                edition: 2,
                previous_package_id: Some("pkg-0".to_owned()),
                status: "draft".to_owned(),
                version: 3,
                prepared_by: "user-1".to_owned(),
            }],
            expenses: vec![ExpenseRow {
                id: "exp-1".to_owned(),
                claimant_name: "ClaimantZara".to_owned(),
                merchant: Some("TaxiCo".to_owned()),
                receipt_reference: Some("RCPT-902".to_owned()),
                business_purpose: "Site visit purpose".to_owned(),
                expense_date: Some("2026-01-02".to_owned()),
                amount_minor: Some(1000),
                tax_minor: 70,
                currency: Some("THB".to_owned()),
                status: "submitted".to_owned(),
                version: 3,
                current_approver_id: Some("approver-1".to_owned()),
                current_approver_name: Some("ManagerZara".to_owned()),
                approval_blocked_reason: None,
                can_decide: false,
            }],
            expense_calls: Arc::new(std::sync::Mutex::new(0)),
            group_editions: vec![GroupEdition {
                id: "edition-1".to_owned(),
                holding_id: "holding-1".to_owned(),
                company_id: "co-1".to_owned(),
                edition: 1,
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-12-31".to_owned(),
                currency: "THB".to_owned(),
                version: 2,
                status: "approved".to_owned(),
                prepared_by: Some("user-1".to_owned()),
            }],
            contract_workspace: None,
            today: Some(sample_today()),
            create_keys: Arc::new(std::sync::Mutex::new(Vec::new())),
            create_gate: Arc::new(CreateGate::new()),
            today_gate: None,
            today_calls: Arc::new(std::sync::Mutex::new(0)),
            today_errors: Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.invoices.clear();
        fake.journals.clear();
        fake.invoice_detail = None;
        fake.journal_detail = None;
        fake.refunds.clear();
        fake.refund_detail = None;
        fake.payments.clear();
        fake.payment_detail = None;
        fake.tax_correction_detail = None;
        fake.bank.clear();
        if let Some(workspace) = &mut fake.bank_automation {
            workspace.mappings.clear();
            workspace.groups.clear();
            workspace.rows.clear();
            workspace.targets.clear();
            workspace.suggestions.clear();
            workspace.suggestion_targets.clear();
        }
        fake.statement_packages.clear();
        fake.expenses.clear();
        fake.group_editions.clear();
        if let Some(list) = &mut fake.sales_list {
            list.items.clear();
            list.summary.clear();
            list.received.clear();
        }
        if let Some(today) = &mut fake.today {
            today.attention.clear();
            today.total_attention = 0;
        }
        fake
    }

    fn failing(error: FinanceError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl FinancePort for Fake {
    fn list_invoices_filtered<'a>(
        &'a self,
        _filters: &'a erpx_finance_product_ui::port::InvoiceListFilters,
        cursor: Option<&'a str>,
    ) -> Fut<'a, InvoicePage> {
        self.list_invoices(cursor)
    }

    fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        let page = InvoicePage {
            items: self.invoices.clone(),
            next_cursor: None,
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        let found = self.invoices.iter().find(|inv| inv.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        let page = JournalPage {
            items: self.journals.clone(),
            next_cursor: None,
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        let found = self.journals.iter().find(|jou| jou.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        let found = self
            .journal_detail
            .clone()
            .filter(|detail| detail.journal.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn create_journal<'a>(
        &'a self,
        _input: &'a JournalDraftInput,
        _base_currency: &'a str,
        key: &'a str,
    ) -> Fut<'a, CreatedJournal> {
        let keys = self.create_keys.clone();
        let gate = self.create_gate.clone();
        let key = key.to_owned();
        Box::pin(async move {
            keys.lock().expect("create keys").push(key);
            gate.wait().await;
            Err(FinanceError::Unavailable(
                "journal create outcome is unknown".to_owned(),
            ))
        })
    }

    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        let found = self
            .invoice_detail
            .clone()
            .filter(|detail| detail.invoice.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        let charts = self.charts.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(charts),
            }
        })
    }

    fn list_periods<'a>(&'a self) -> Fut<'a, Vec<PeriodRef>> {
        let periods = self.periods.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(periods),
            }
        })
    }

    fn list_accounts<'a>(&'a self, _chart_id: &'a str) -> Fut<'a, Vec<AccountRef>> {
        let accounts = self.accounts.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(accounts),
            }
        })
    }

    fn get_financial_report<'a>(
        &'a self,
        _chart_id: Option<&'a str>,
        _period_id: Option<&'a str>,
        _start_date: Option<&'a str>,
        _end_date: Option<&'a str>,
    ) -> Fut<'a, FinancialReport> {
        let report = self.report.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => report.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "financial report is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_today<'a>(&'a self) -> Fut<'a, Today> {
        let today = self.today.clone();
        let fail = self.fail.clone();
        let gate = self.today_gate.clone();
        let queued = {
            *self.today_calls.lock().expect("today calls") += 1;
            let mut errors = self.today_errors.lock().expect("today errors");
            if errors.is_empty() {
                None
            } else {
                Some(errors.remove(0))
            }
        };
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.wait().await;
            }
            if let Some(error) = queued {
                return Err(error);
            }
            match fail {
                Some(error) => Err(error),
                None => today.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "today is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn list_statement_packages<'a>(
        &'a self,
        _chart_id: &'a str,
    ) -> Fut<'a, Vec<StatementPackage>> {
        let packages = self.statement_packages.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(packages),
            }
        })
    }

    fn get_statement_edition_workspace<'a>(
        &'a self,
        _chart_id: &'a str,
    ) -> Fut<'a, StatementEditionWorkspace> {
        let workspace = self.stmt_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "statement edition workspace is not available on this connection"
                            .to_owned(),
                    )
                }),
            }
        })
    }

    fn get_planning_workspace<'a>(
        &'a self,
        _chart_id: &'a str,
    ) -> Fut<'a, PlanningWorkspace> {
        let workspace = self.plan_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "planning workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_planning_enabled<'a>(&'a self) -> Fut<'a, bool> {
        let enabled = self.planning_enabled;
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(enabled),
            }
        })
    }

    fn list_expenses<'a>(&'a self) -> Fut<'a, ExpensePage> {
        *self.expense_calls.lock().expect("expense calls") += 1;
        let page = ExpensePage {
            items: self.expenses.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_group_editions<'a>(&'a self) -> Fut<'a, GroupEditionPage> {
        let page = GroupEditionPage {
            items: self.group_editions.clone(),
            entities: Vec::new(),
            charts: Vec::new(),
            periods: Vec::new(),
            accounts: Vec::new(),
            documents: Vec::new(),
            pairs: Vec::new(),
            ownership: Vec::new(),
            acquisitions: Vec::new(),
            calculations: Vec::new(),
            seeds: Vec::new(),
            access: self.access.clone(),
            current_user_id: Some("user-9".to_owned()),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_book_workspace<'a>(&'a self) -> Fut<'a, BookWorkspace> {
        let books = self.books.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => books.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "book workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_accounting_profile_workspace<'a>(&'a self) -> Fut<'a, AccountingProfileWorkspace> {
        let profiles = self.profiles.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => profiles.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "accounting profiles are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn list_periods_all<'a>(&'a self) -> Fut<'a, PeriodPage> {
        let page = self.period_page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => page.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "periods are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_sales_defaults_workspace<'a>(&'a self) -> Fut<'a, SalesDefaultsWorkspaceData> {
        let defaults = self.sales_defaults.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => defaults.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "sales defaults are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_sales_invoice_list<'a>(
        &'a self,
        _filters: &'a SalesListFilters,
    ) -> Fut<'a, SalesInvoiceListData> {
        let list = self.sales_list.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => list.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "sales invoice list is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn list_bank_transactions<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, BankPage> {
        let page = BankPage {
            items: self.bank.clone(),
            next_cursor: None,
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_bank_match<'a>(&'a self, id: &'a str) -> Fut<'a, BankMatch> {
        let selected = self.bank.iter().find(|txn| txn.id == id).cloned();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match selected {
                Some(selected) => Ok(BankMatch {
                    selected,
                    payments: vec![PaymentCandidate {
                        id: "pay1".to_owned(),
                        number: "PAY-901".to_owned(),
                        kind: "outgoing".to_owned(),
                        status: "draft".to_owned(),
                        payment_date: "2026-12-18".to_owned(),
                        amount_minor: 75_000,
                        withheld_minor: 0,
                        currency: "THB".to_owned(),
                        bank_account: Some("KBANK 123".to_owned()),
                    }],
                    access,
                }),
                None => Err(FinanceError::NotFound),
            }
        })
    }

    fn get_bank_automation_workspace<'a>(
        &'a self,
        _chart: Option<&'a str>,
        _q: Option<&'a str>,
        _cash_query: Option<&'a str>,
        _bank_cursor: Option<&'a str>,
        _cash_cursor: Option<&'a str>,
        _group_cursor: Option<&'a str>,
    ) -> Fut<'a, BankAutomationWorkspace> {
        let workspace = self.bank_automation.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "bank automation workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_bank_match_group_record<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, BankMatchGroupRecordData> {
        let workspace = self.bank_automation.clone();
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match workspace {
                Some(workspace) => bank_match_group_record_of(&workspace, &id),
                None => Err(FinanceError::Unavailable(
                    "bank automation workspace is not available on this connection".to_owned(),
                )),
            }
        })
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, RefundPage> {
        let page = RefundPage {
            items: self.refunds.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_refund_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundDetail>> {
        let found = self
            .refund_detail
            .clone()
            .filter(|detail| detail.refund.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_payments<'a>(&'a self) -> Fut<'a, PaymentPage> {
        let page = PaymentPage {
            items: self.payments.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_payment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PaymentDetail>> {
        let found = self
            .payment_detail
            .clone()
            .filter(|detail| detail.payment.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_due_drafts<'a>(&'a self) -> Fut<'a, DueDraftPage> {
        let page = self.due_page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => page.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "due drafts are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn list_book_adjustments<'a>(&'a self) -> Fut<'a, BookAdjustmentPage> {
        let page = self.adjustment_page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => page.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "book adjustments are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_accrual_workspace<'a>(&'a self) -> Fut<'a, AccrualWorkspace> {
        let workspace = self.accruals.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "accrual workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_engine_workspace<'a>(&'a self) -> Fut<'a, EngineWorkspace> {
        let workspace = self.engines.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "calculation engine workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_accrual_run_detail<'a>(&'a self, id: &'a str) -> Fut<'a, AccrualRunDetailOutcome> {
        let want = id.trim().to_owned();
        let workspace = self.accruals.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            let Some(workspace) = workspace else {
                return Err(FinanceError::Unavailable(
                    "accrual run detail is not available on this connection".to_owned(),
                ));
            };
            if want.is_empty() {
                return Ok(AccrualRunDetailOutcome::Missing);
            }
            let mut runs = workspace.runs.iter().filter(|run| run.id == want);
            let run = match (runs.next(), runs.next()) {
                (None, _) => return Ok(AccrualRunDetailOutcome::Missing),
                (Some(_), Some(_)) => return Ok(AccrualRunDetailOutcome::Duplicate),
                (Some(run), None) => run.clone(),
            };
            let mut schedules = workspace
                .schedules
                .iter()
                .filter(|schedule| schedule.id == run.schedule_id);
            let schedule = match (schedules.next(), schedules.next()) {
                (None, _) => None,
                (Some(schedule), None) => Some(schedule.clone()),
                (Some(_), Some(_)) => return Ok(AccrualRunDetailOutcome::Duplicate),
            };
            Ok(AccrualRunDetailOutcome::Found(AccrualRunDetail {
                run,
                schedule,
                access: workspace.access.clone(),
                current_user_id: workspace.current_user_id.clone(),
            }))
        })
    }

    fn get_asset_policy_workspace<'a>(&'a self) -> Fut<'a, AssetPolicyWorkspace> {
        let workspace = self.asset_policies.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "asset policies are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn list_fixed_assets<'a>(&'a self) -> Fut<'a, FixedAssetPage> {
        let page = self.fixed_page.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => page.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "fixed assets are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_instrument_workspace<'a>(&'a self) -> Fut<'a, InstrumentWorkspace> {
        let workspace = self.instruments.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "instruments are not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_tax_workspace<'a>(
        &'a self,
        _chart_id: Option<&'a str>,
        _filing_month: Option<&'a str>,
    ) -> Fut<'a, TaxWorkspace> {
        let workspace = self.tax.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "tax register is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_tax_correction_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<TaxCorrectionDetail>> {
        let found = self
            .tax_correction_detail
            .clone()
            .filter(|detail| detail.correction.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_year_closing_workspace<'a>(&'a self, _chart_id: &'a str) -> Fut<'a, YearClosingWorkspace> {
        let workspace = self.years.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "year closing workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }

    fn get_business_contract_workspace<'a>(
        &'a self,
    ) -> Fut<'a, BusinessContractWorkspace> {
        let workspace = self.contract_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => workspace.ok_or_else(|| {
                    FinanceError::Unavailable(
                        "business contract workspace is not available on this connection".to_owned(),
                    )
                }),
            }
        })
    }
}

#[test]
fn finance_home_renders_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "Finance home");
    assert_has(&rendered, "Invoices");
    assert_has(&rendered, "Journals");
    assert_has(&rendered, "Refunds");
    assert_has(&rendered, "Payments");
    assert_has(&rendered, "First page");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn finance_home_failure_blocks_dedupe_tile_captions() {
    let rendered = render(
        home_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Finance access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Finance access is denied for your role");
    assert_lacks(&rendered, "First page");
    let rendered = render(
        home_root,
        props(Fake::failing(FinanceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "First page");
    let rendered = render(
        home_root,
        props(
            Fake::failing(FinanceError::Conflict(
                "Create a chart of accounts first.".to_owned(),
            )),
            "",
        ),
    );
    assert_has(
        &rendered,
        "Create a chart of accounts first. Refresh the record, then try again.",
    );
    assert_has(&rendered, "First page");
}

#[test]
fn finance_app_renders_tabs_and_home() {
    let rendered = render(app_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Home");
    assert_has(&rendered, "New journal");
    assert_has(&rendered, "Bank reconciliation");
    assert_has(&rendered, "Finance home");
}

#[test]
fn finance_app_tab_buttons_carry_fx_fin_roving_ids() {
    let rendered = render(app_root, props(Fake::sample(), ""));
    for i in 0..FinanceTab::ALL.len() {
        assert_has(&rendered, &format!("fx-fin-tab-{i}"));
    }
}

#[test]
fn invoice_list_renders_rows() {
    let rendered = render(invoice_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "Acme Co · paid");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "INV-902");
    assert_has(&rendered, "Northstar · draft");
}

#[test]
fn invoice_record_renders_detail() {
    let rendered = render(invoice_record_root, props(Fake::sample(), "inv1"));
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "paid");
}

#[test]
fn journal_list_renders_rows() {
    let rendered = render(journal_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "JV-901");
    assert_has(&rendered, "Opening balance · posted");
    assert_has(&rendered, "1,000.00 THB");
    assert_has(&rendered, "New manual journal");
}

#[test]
fn journal_record_renders_detail_lines_and_balance() {
    let rendered = render(journal_record_root, props(Fake::sample(), "j1"));
    assert_has(&rendered, "JV-901");
    assert_has(&rendered, "Opening balance");
    assert_has(&rendered, "1000 · Cash");
    assert_has(&rendered, "Cash in");
    assert_has(&rendered, "4000 · Sales");
    assert_has(&rendered, "Sales income");
    assert_has(&rendered, "Balanced — debits equal credits.");
    assert_has(&rendered, "posted");
}

#[test]
fn journal_create_renders_chart_and_period_options() {
    let rendered = render(journal_create_root, props(Fake::sample(), ""));
    assert_has(&rendered, "New manual journal");
    assert_has(&rendered, "Main chart (THB)");
    assert_has(&rendered, "Jan 2026 · 2026-01-01 to 2026-01-31");
    assert_has(&rendered, "Memo");
}

#[test]
fn bank_reconciliation_renders_rows() {
    let rendered = render(bank_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Bank reconciliation");
    assert_has(&rendered, "EXT-901");
    assert_has(&rendered, "Customer receipt");
    assert_has(&rendered, "unmatched");
    assert_has(&rendered, "-500.00 THB");
    assert_has(&rendered, "CSV mappings and match review");
    assert_has(&rendered, "KBANK CSV");
    assert_has(&rendered, "grp-901");
    assert_has(
        &rendered,
        "1 saved mappings; 1 unmatched bank movements; 1 open cash lines; 1 match groups",
    );
    assert_lacks(&rendered, "Your role cannot view bank match data.");
    assert_lacks(
        &rendered,
        "bank automation workspace is not available on this connection",
    );
}

#[test]
fn bank_match_group_record_fake_found_missing_and_blank() {
    let fake = Fake::sample();
    let record = run_ready(fake.get_bank_match_group_record("grp-901")).expect("record");
    assert_eq!(record.group.id, "grp-901");
    assert_eq!(record.group.proposed_by, "user-2");
    assert_eq!(record.viewer_id.as_deref(), Some("user-1"));
    assert!(record.can_read());
    assert!(record.can_decide("confirm", Some("user-1")));
    assert!(!record.can_decide("confirm", Some("user-2")));
    assert_eq!(
        run_ready(fake.get_bank_match_group_record("grp-404")).expect_err("missing"),
        FinanceError::NotFound
    );
    assert!(matches!(
        run_ready(fake.get_bank_match_group_record("  ")).expect_err("blank"),
        FinanceError::Invalid(_)
    ));
}

#[test]
fn bank_match_group_record_fake_denied_duplicate_and_unavailable() {
    let mut denied = Fake::sample();
    if let Some(workspace) = &mut denied.bank_automation {
        workspace.access.read = false;
    }
    assert!(matches!(
        run_ready(denied.get_bank_match_group_record("grp-901")).expect_err("denied"),
        FinanceError::Forbidden(_)
    ));
    assert!(matches!(
        run_ready(denied.get_bank_match_group_record("grp-404")).expect_err("denied missing"),
        FinanceError::Forbidden(_)
    ));
    assert!(matches!(
        run_ready(denied.get_bank_match_group_record("  ")).expect_err("denied blank"),
        FinanceError::Forbidden(_)
    ));
    let mut duplicate = Fake::sample();
    if let Some(workspace) = &mut duplicate.bank_automation {
        let group = workspace.groups[0].clone();
        workspace.groups.push(group);
    }
    assert!(matches!(
        run_ready(duplicate.get_bank_match_group_record("grp-901")).expect_err("duplicate"),
        FinanceError::Unavailable(_)
    ));
    let failing = Fake::failing(FinanceError::Unavailable("boom".to_owned()));
    assert_eq!(
        run_ready(failing.get_bank_match_group_record("grp-901")).expect_err("fail"),
        FinanceError::Unavailable("boom".to_owned())
    );
    let mut missing = Fake::sample();
    missing.bank_automation = None;
    assert!(matches!(
        run_ready(missing.get_bank_match_group_record("grp-901")).expect_err("unavailable"),
        FinanceError::Unavailable(_)
    ));
}

struct PmsFake {
    inner: Fake,
    pms: PmsBookingRefundPage,
}

impl FinancePort for PmsFake {
    fn list_invoices<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        self.inner.list_invoices(cursor)
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        self.inner.get_invoice(id)
    }

    fn list_journals<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        self.inner.list_journals(cursor)
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        self.inner.get_journal(id)
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, RefundPage> {
        self.inner.list_refunds()
    }

    fn list_pms_booking_refunds<'a>(&'a self) -> Fut<'a, PmsBookingRefundPage> {
        let page = self.pms.clone();
        let fail = self.inner.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }
}

fn pms_props(inner: Fake, pms: PmsBookingRefundPage) -> RootProps {
    RootProps {
        port: Port(Arc::new(PmsFake { inner, pms })),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    }
}

fn sample_pms_booking(state: &str) -> PmsBookingRefund {
    PmsBookingRefund {
        id: "req-1234abcd".to_owned(),
        payment_id: "pay-1".to_owned(),
        property_id: "prop-1".to_owned(),
        amount_minor: 25000,
        status: "refund_review".to_owned(),
        refund_state: state.to_owned(),
        last_error: None,
        reason: "Guest cancelled".to_owned(),
        created_at: 1700000000,
        needs_receipt_recovery: false,
    }
}

#[test]
fn refund_list_renders_pms_booking_section_with_approve() {
    let rendered = render(
        refund_list_root,
        pms_props(
            Fake::sample(),
            PmsBookingRefundPage {
                items: vec![sample_pms_booking("requested")],
                access: PmsRefundAccess {
                    read: true,
                    approve: true,
                    finance_approve: false,
                },
            },
        ),
    );
    assert_has(&rendered, "Online booking refunds");
    assert_has(&rendered, "req-1234");
    assert_has(&rendered, "250.00 THB");
    assert_has(&rendered, "Approve Stripe refund");
    assert_has(&rendered, "RF-901");
}

#[test]
fn refund_list_pms_booking_empty_and_denied_states() {
    let rendered = render(
        refund_list_root,
        pms_props(
            Fake::empty(),
            PmsBookingRefundPage {
                items: Vec::new(),
                access: PmsRefundAccess {
                    read: true,
                    approve: false,
                    finance_approve: false,
                },
            },
        ),
    );
    assert_has(&rendered, "No online booking refunds require review.");
    let rendered = render(
        refund_list_root,
        pms_props(
            Fake::empty(),
            PmsBookingRefundPage {
                items: vec![sample_pms_booking("requested")],
                access: PmsRefundAccess::default(),
            },
        ),
    );
    assert_has(&rendered, "Your role cannot view online booking refunds.");
    assert_lacks(&rendered, "Approve Stripe refund");
}

#[test]
fn refund_list_renders_rows() {
    let rendered = render(refund_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "RF-901");
    assert_has(&rendered, "Acme Co · pending");
    assert_has(&rendered, "250.00 THB");
}

#[test]
fn refund_record_renders_detail() {
    let rendered = render(refund_record_root, props(Fake::sample(), "ref1"));
    assert_has(&rendered, "RF-901");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "250.00 THB");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "outbound");
    assert_has(&rendered, "Niran · 123-4");
    assert_has(&rendered, "2026-12-20");
    assert_has(&rendered, "KBANK 123");
}

#[test]
fn payment_list_renders_rows() {
    let rendered = render(payment_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "Northstar · outgoing · draft");
    assert_has(&rendered, "750.00 THB");
}

#[test]
fn payment_record_renders_detail() {
    let rendered = render(payment_record_root, props(Fake::sample(), "pay1"));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "outgoing");
    assert_has(&rendered, "2026-12-18");
    assert_has(&rendered, "750.00 THB");
    assert_has(&rendered, "KBANK 123");
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "applied");
}

#[test]
fn invoice_list_empty_shows_empty_state() {
    let rendered = render(invoice_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No invoices yet");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn journal_list_empty_shows_empty_state() {
    let rendered = render(journal_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No journals yet");
    assert_lacks(&rendered, "JV-901");
}

#[test]
fn refund_list_empty_shows_empty_state() {
    let rendered = render(refund_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No refunds yet");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn payment_list_empty_shows_empty_state() {
    let rendered = render(payment_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No payments yet");
    assert_lacks(&rendered, "PAY-901");
}

#[test]
fn invoice_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        invoice_list_root,
        props(Fake::failing(FinanceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn refund_list_forbidden_shows_message() {
    let rendered = render(
        refund_list_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Finance access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Finance access is denied for your role");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn invoice_record_missing_shows_not_found() {
    let rendered = render(invoice_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn invoice_other_tenant_port_hides_acme_list_and_record() {
    let rendered = render(invoice_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "INV-902");
    let rendered = render(invoice_record_root, props(Fake::sample(), "inv1"));
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "Acme Co");
    let other = Fake::empty();
    let rendered = render(
        invoice_list_root,
        RootProps {
            port: Port(Arc::new(other.clone())),
            holding_slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "No invoices yet");
    assert_lacks(&rendered, "INV-901");
    assert_lacks(&rendered, "INV-902");
    assert_lacks(&rendered, "Acme Co");
    let rendered = render(
        invoice_record_root,
        RootProps {
            port: Port(Arc::new(other)),
            holding_slug: "northstar".to_owned(),
            id: "inv1".to_owned(),
        },
    );
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
    assert_lacks(&rendered, "INV-902");
    assert_lacks(&rendered, "Acme Co");
    assert_lacks(&rendered, "1,864.00 THB");
}

#[test]
fn payment_list_stale_rows_cleared_after_tenant_and_denial_port_switch() {
    install_converter();
    let old_port: Arc<dyn FinancePort> = Arc::new(Fake::sample());
    let shared = Arc::new(std::sync::Mutex::new(RootProps {
        port: Port(old_port.clone()),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    }));
    let mut dom = VirtualDom::new_with_props(
        payment_switch_root,
        PaymentSwitchProps {
            current: shared.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    leg.texts.extend(settle(&mut dom, &mut tree).texts);
    assert_has(&leg, "Finance · acme");
    assert_has(&leg, "PAY-901");
    assert_has(&leg, "750.00 THB");
    assert!(tree.text_of(0).contains("PAY-901"));
    fn live_nodes(tree: &Tree) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(tree, 0, &mut live);
        live
    }
    fn attrs_text(tree: &Tree) -> String {
        live_nodes(tree)
            .into_iter()
            .flat_map(|idx| {
                tree.els[idx]
                    .attrs
                    .iter()
                    .map(|(_, value)| value.clone())
                    .collect::<Vec<String>>()
            })
            .collect::<Vec<String>>()
            .join("\n")
    }
    fn field_value(tree: &Tree, html_id: &str) -> Option<String> {
        live_nodes(tree)
            .into_iter()
            .find(|idx| {
                tree.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .and_then(|idx| {
                tree.els[idx]
                    .attrs
                    .iter()
                    .find(|(key, _)| key == "value")
                    .map(|(_, value)| value.clone())
            })
    }
    fn drive(
        dom: &mut VirtualDom,
        tree: &mut Tree,
        name: &str,
        id: ElementId,
        data: Rc<dyn Any>,
    ) -> Rendered {
        dom.runtime()
            .handle_event_for_target(RenderTargetId::ROOT, name, Event::new(data, true), id);
        settle(dom, tree)
    }
    let row_node = (0..tree.els.len())
        .find(|idx| tree.els[*idx].tag == "button" && tree.text_of(*idx).contains("PAY-901"))
        .expect("payment row button");
    let row_id = tree
        .by_id
        .iter()
        .find(|(_, found)| **found == row_node)
        .map(|(raw, _)| ElementId::from_raw(*raw))
        .expect("payment row button id");
    let picked_leg = drive(
        &mut dom,
        &mut tree,
        "click",
        row_id,
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
    );
    assert_has(&picked_leg, "Payment pay1");
    assert!(tree.text_of(0).contains("Payment pay1"));
    assert!(tree.text_of(0).contains("KBANK 123"));
    let number_id = tree.field_id("fin-pay-number");
    let typed_number = drive(
        &mut dom,
        &mut tree,
        "input",
        number_id,
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "PAY-DRAFT-LEAK-9".to_owned(),
        }))) as Rc<dyn Any>,
    );
    assert_has(&typed_number, "PAY-DRAFT-LEAK-9");
    let party_id = tree.field_id("fin-pay-party");
    let typed_party = drive(
        &mut dom,
        &mut tree,
        "input",
        party_id,
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "party-leak-9".to_owned(),
        }))) as Rc<dyn Any>,
    );
    assert_has(&typed_party, "party-leak-9");
    let settlement_id = tree.field_id("fin-pay-settlement");
    drive(
        &mut dom,
        &mut tree,
        "change",
        settlement_id,
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "inv1".to_owned(),
        }))) as Rc<dyn Any>,
    );
    let correction_id = tree.field_id("fin-pay-correction");
    drive(
        &mut dom,
        &mut tree,
        "change",
        correction_id,
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "pay1".to_owned(),
        }))) as Rc<dyn Any>,
    );
    assert_eq!(
        field_value(&tree, "fin-pay-number").as_deref(),
        Some("PAY-DRAFT-LEAK-9")
    );
    assert_eq!(
        field_value(&tree, "fin-pay-party").as_deref(),
        Some("party-leak-9")
    );
    assert_eq!(
        field_value(&tree, "fin-pay-settlement").as_deref(),
        Some("inv1")
    );
    assert_eq!(
        field_value(&tree, "fin-pay-correction").as_deref(),
        Some("pay1")
    );
    assert!(tree.text_of(0).contains("INV-902"));
    assert!(attrs_text(&tree).contains("PAY-DRAFT-LEAK-9"));
    let other_port: Arc<dyn FinancePort> = Arc::new(Fake::empty());
    *shared.lock().expect("payment switch props") = RootProps {
        port: Port(other_port.clone()),
        holding_slug: "northstar".to_owned(),
        id: String::new(),
    };
    dom.mark_all_dirty();
    let switched = settle(&mut dom, &mut tree);
    assert_has(&switched, "Finance · northstar");
    assert_has(&switched, "No payments yet");
    assert_lacks(&switched, "PAY-901");
    assert_lacks(&switched, "750.00 THB");
    assert_lacks(&switched, "Finance · acme");
    assert!(tree.text_of(0).contains("Finance · northstar"));
    assert!(tree.text_of(0).contains("No payments yet"));
    assert!(!tree.text_of(0).contains("PAY-901"));
    assert!(!tree.text_of(0).contains("750.00 THB"));
    assert!(!tree.text_of(0).contains("Finance · acme"));
    assert_lacks(&switched, "Payment pay1");
    assert_lacks(&switched, "PAY-DRAFT-LEAK-9");
    assert_lacks(&switched, "party-leak-9");
    assert_lacks(&switched, "INV-901");
    assert_lacks(&switched, "INV-902");
    assert_lacks(&switched, "KBANK 123");
    assert!(!tree.text_of(0).contains("Payment pay1"));
    assert!(!tree.text_of(0).contains("INV-901"));
    assert!(!tree.text_of(0).contains("INV-902"));
    assert!(!tree.text_of(0).contains("KBANK 123"));
    assert!(!attrs_text(&tree).contains("PAY-DRAFT-LEAK-9"));
    assert!(!attrs_text(&tree).contains("party-leak-9"));
    assert!(!attrs_text(&tree).contains("inv1"));
    assert!(!attrs_text(&tree).contains("pay1"));
    assert_eq!(
        field_value(&tree, "fin-pay-number").as_deref(),
        Some("")
    );
    assert_eq!(field_value(&tree, "fin-pay-party").as_deref(), Some(""));
    assert_ne!(
        field_value(&tree, "fin-pay-settlement").as_deref(),
        Some("inv1")
    );
    assert_ne!(
        field_value(&tree, "fin-pay-correction").as_deref(),
        Some("pay1")
    );
    let mut denied = Fake::sample();
    denied.access = Access {
        read: false,
        write: true,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    denied.payments[0].number = "PAY-PRIVATE-9".to_owned();
    denied.payments[0].counterparty = "PrivateCo".to_owned();
    let denied_port: Arc<dyn FinancePort> = Arc::new(denied);
    *shared.lock().expect("payment switch props") = RootProps {
        port: Port(denied_port.clone()),
        holding_slug: "northstar".to_owned(),
        id: String::new(),
    };
    dom.mark_all_dirty();
    let denied_leg = settle(&mut dom, &mut tree);
    assert_has(&denied_leg, "Your role cannot view this payment.");
    assert_lacks(&denied_leg, "PAY-901");
    assert_lacks(&denied_leg, "PAY-PRIVATE-9");
    assert_lacks(&denied_leg, "PrivateCo");
    assert_lacks(&denied_leg, "No payments yet");
    assert!(tree.text_of(0).contains("Your role cannot view this payment."));
    assert!(!tree.text_of(0).contains("PAY-901"));
    assert!(!tree.text_of(0).contains("PAY-PRIVATE-9"));
    assert!(!tree.text_of(0).contains("PrivateCo"));
    assert!(!tree.text_of(0).contains("750.00 THB"));
    assert!(!tree.text_of(0).contains("No payments yet"));
    assert!(!tree.text_of(0).contains("New payment"));
    assert_lacks(&denied_leg, "Payment pay1");
    assert_lacks(&denied_leg, "PAY-DRAFT-LEAK-9");
    assert_lacks(&denied_leg, "party-leak-9");
    assert_lacks(&denied_leg, "INV-901");
    assert_lacks(&denied_leg, "INV-902");
    assert_lacks(&denied_leg, "KBANK 123");
    assert!(!tree.text_of(0).contains("Payment pay1"));
    assert!(!tree.text_of(0).contains("INV-901"));
    assert!(!tree.text_of(0).contains("INV-902"));
    assert!(!tree.text_of(0).contains("KBANK 123"));
    assert!(!attrs_text(&tree).contains("PAY-DRAFT-LEAK-9"));
    assert!(!attrs_text(&tree).contains("party-leak-9"));
    assert!(!attrs_text(&tree).contains("inv1"));
    assert!(!attrs_text(&tree).contains("pay1"));
    *shared.lock().expect("payment switch props") = props(Fake::sample(), "");
    dom.mark_all_dirty();
    let recovered = settle(&mut dom, &mut tree);
    assert_has(&recovered, "PAY-901");
    assert_lacks(&recovered, "Your role cannot view this payment.");
    assert_lacks(&recovered, "PAY-PRIVATE-9");
    assert!(tree.text_of(0).contains("PAY-901"));
    assert!(tree.text_of(0).contains("Finance · acme"));
    assert!(!tree.text_of(0).contains("Your role cannot view this payment."));
    assert!(!tree.text_of(0).contains("Finance · northstar"));
    assert_has(&recovered, "INV-902");
    assert_lacks(&recovered, "Payment pay1");
    assert_lacks(&recovered, "PAY-DRAFT-LEAK-9");
    assert_lacks(&recovered, "party-leak-9");
    assert!(tree.text_of(0).contains("INV-902"));
    assert!(!tree.text_of(0).contains("Payment pay1"));
    assert!(!attrs_text(&tree).contains("PAY-DRAFT-LEAK-9"));
    assert!(!attrs_text(&tree).contains("party-leak-9"));
    assert_ne!(
        field_value(&tree, "fin-pay-number").as_deref(),
        Some("PAY-DRAFT-LEAK-9")
    );
    assert_ne!(
        field_value(&tree, "fin-pay-settlement").as_deref(),
        Some("inv1")
    );
    assert_ne!(
        field_value(&tree, "fin-pay-correction").as_deref(),
        Some("pay1")
    );
    drop(old_port);
    drop(other_port);
    drop(denied_port);
}

#[test]
fn journal_record_missing_shows_not_found() {
    let rendered = render(journal_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Journal not found");
    assert_lacks(&rendered, "Opening balance");
}

#[test]
fn refund_record_missing_shows_not_found() {
    let rendered = render(refund_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn payment_record_missing_shows_not_found() {
    let rendered = render(payment_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Payment not found");
    assert_lacks(&rendered, "PAY-901");
}

fn instrument_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.instruments = Some(InstrumentWorkspace {
        editions: vec![InstrumentEdition {
            id: "inst-901".to_owned(),
            root_id: "root-901".to_owned(),
            parent_id: None,
            kind: "loan".to_owned(),
            number: "LN-901".to_owned(),
            name: "Van loan 901".to_owned(),
            chart_id: "chart1".to_owned(),
            edition: 1,
            version: 2,
            status: "draft".to_owned(),
            content: InstrumentContent {
                kind: "loan".to_owned(),
                number: "LN-901".to_owned(),
                name: "Van loan 901".to_owned(),
                chart_id: "chart1".to_owned(),
                currency: "THB".to_owned(),
                start_date: "2026-01-01".to_owned(),
                first_due_date: None,
                months: 12,
                annual_rate_bps: 600,
                payment: "100.00".to_owned(),
                principal: Some("1,100.00".to_owned()),
                bank_account_id: "acct-cash".to_owned(),
                liability_account_id: "acct-debit".to_owned(),
                interest_account_id: "acct-credit".to_owned(),
                right_of_use_account_id: None,
                accumulated_account_id: None,
                depreciation_account_id: None,
                dimensions: Vec::new(),
                reason: "Finance the delivery van".to_owned(),
            },
            schedule: InstrumentSchedule {
                principal: "1,100.00".to_owned(),
                rows: vec![InstrumentScheduleRow {
                    ordinal: 1,
                    due_date: "2026-02-01".to_owned(),
                    payment: "100.00".to_owned(),
                    interest: "5.50".to_owned(),
                    principal: "94.50".to_owned(),
                    closing: "1,005.50".to_owned(),
                    depreciation: "0.00".to_owned(),
                }],
            },
            activation_journal_id: None,
            prepared_by: "user-1".to_owned(),
            reviewed_by: None,
            reason: "Finance the delivery van".to_owned(),
        }],
        runs: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        bank: Vec::new(),
        access: full_access(),
        viewer_id: Some("user-1".to_owned()),
    });
    fake
}

#[test]
fn instrument_record_missing_and_forbidden_hide_edition() {
    let rendered = render(instrument_record_root, props(instrument_fake(), "inst-901"));
    assert_has(&rendered, "LN-901");
    assert_has(&rendered, "Van loan 901");
    assert_has(&rendered, "Retained repayment schedule");
    assert_lacks(&rendered, "Instrument not found");
    let rendered = render(instrument_record_root, props(instrument_fake(), "gone"));
    assert_has(&rendered, "Instrument not found");
    assert_lacks(&rendered, "LN-901");
    assert_lacks(&rendered, "Van loan 901");
    assert_lacks(&rendered, "Retained repayment schedule");
    let rendered = render(
        instrument_record_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Instrument record is denied for this role".to_owned(),
            )),
            "inst-901",
        ),
    );
    assert_has(&rendered, "Instrument record is denied for this role");
    assert_lacks(&rendered, "Instrument not found");
    assert_lacks(&rendered, "LN-901");
    assert_lacks(&rendered, "Van loan 901");
    assert_lacks(&rendered, "Retained repayment schedule");
}

#[test]
fn record_section_gates() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("")), None);
    assert_eq!(record_section(Some("overview")), Some("overview"));
    assert_eq!(record_section(Some("lines")), None);
    assert_eq!(record_section(Some("history")), None);
    assert_eq!(record_section(Some("Overview")), None);
    assert_eq!(record_section(Some(" overview")), None);
}

#[test]
fn invoice_record_section_bad_shows_not_found() {
    let rendered = render(
        invoice_section_root,
        section_props(Fake::sample(), "inv1", Some("lines")),
    );
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
    let rendered = render(
        invoice_section_root,
        section_props(Fake::sample(), "inv1", Some("")),
    );
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn invoice_record_section_ok_shows_detail() {
    for section in [None, Some("overview")] {
        let rendered = render(
            invoice_section_root,
            section_props(Fake::sample(), "inv1", section),
        );
        assert_has(&rendered, "INV-901");
        assert_lacks(&rendered, "Invoice not found");
    }
    let rendered = render(invoice_pane_root, props(Fake::sample(), "inv1"));
    assert_has(&rendered, "INV-901");
    let rendered = render(
        invoice_pane_section_root,
        section_props(Fake::sample(), "inv1", Some("overview")),
    );
    assert_has(&rendered, "INV-901");
}

#[test]
fn invoice_record_section_allowed_and_wrong_id_and_tenant() {
    for section in [None, Some("overview")] {
        let rendered = render(
            invoice_section_root,
            section_props(Fake::sample(), "inv1", section),
        );
        assert_has(&rendered, "INV-901");
        assert_has(&rendered, "Acme Co");
        assert_has(&rendered, "1,864.00 THB");
        assert_lacks(&rendered, "Invoice not found");
    }
    for id in ["gone", "inv-404"] {
        let rendered = render(
            invoice_section_root,
            section_props(Fake::sample(), id, Some("overview")),
        );
        assert_has(&rendered, "Invoice not found");
        assert_lacks(&rendered, "INV-901");
        assert_lacks(&rendered, "Acme Co");
        assert_lacks(&rendered, "1,864.00 THB");
    }
    let rendered = render(
        invoice_section_root,
        SectionRootProps {
            port: Port(Arc::new(Fake::empty())),
            holding_slug: "northstar".to_owned(),
            id: "inv1".to_owned(),
            section: Some("overview".to_owned()),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
    assert_lacks(&rendered, "INV-902");
    assert_lacks(&rendered, "Acme Co");
    assert_lacks(&rendered, "1,864.00 THB");
}

#[test]
fn journal_record_section_bad_shows_not_found() {
    let rendered = render(
        journal_section_root,
        section_props(Fake::sample(), "j1", Some("history")),
    );
    assert_has(&rendered, "Journal not found");
    assert_lacks(&rendered, "JV-901");
    let rendered = render(
        journal_pane_section_root,
        section_props(Fake::sample(), "j1", Some("overview")),
    );
    assert_has(&rendered, "JV-901");
    assert_lacks(&rendered, "Journal not found");
}

#[test]
fn journal_record_section_allowed_denied_wrong_id_and_tenant() {
    for section in [None, Some("overview")] {
        let rendered = render(
            journal_section_root,
            section_props(Fake::sample(), "j1", section),
        );
        assert_has(&rendered, "JV-901");
        assert_has(&rendered, "Opening balance");
        assert_has(&rendered, "1000 · Cash");
        assert_has(&rendered, "Cash in");
        assert_has(&rendered, "4000 · Sales");
        assert_has(&rendered, "Sales income");
        assert_has(&rendered, "Balanced — debits equal credits.");
        assert_has(&rendered, "posted");
        assert_lacks(&rendered, "Journal not found");
        assert_lacks(&rendered, "Your role cannot view this journal.");
    }
    let mut denied = Fake::sample();
    if let Some(detail) = &mut denied.journal_detail {
        detail.access = Access {
            read: false,
            write: true,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        };
        detail.journal.number = "JV-PRIVATE-9".to_owned();
        detail.journal.memo = "Private journal memo".to_owned();
        detail.journal.total_minor = 999_900;
    }
    let rendered = render(
        journal_section_root,
        section_props(denied, "j1", Some("overview")),
    );
    assert_has(&rendered, "Your role cannot view this journal.");
    assert_lacks(&rendered, "Journal not found");
    assert_lacks(&rendered, "JV-PRIVATE-9");
    assert_lacks(&rendered, "Private journal memo");
    assert_lacks(&rendered, "9,999.00 THB");
    assert_lacks(&rendered, "Cash in");
    assert_lacks(&rendered, "Sales income");
    let rendered = render(
        journal_section_root,
        section_props(
            Fake::failing(FinanceError::Forbidden(
                "Journal record is denied for this role".to_owned(),
            )),
            "j1",
            Some("overview"),
        ),
    );
    assert_has(&rendered, "Journal record is denied for this role");
    assert_lacks(&rendered, "Journal not found");
    assert_lacks(&rendered, "JV-901");
    assert_lacks(&rendered, "Opening balance");
    assert_lacks(&rendered, "Cash in");
    assert_lacks(&rendered, "Sales income");
    for id in ["gone", "j-404"] {
        let rendered = render(
            journal_section_root,
            section_props(Fake::sample(), id, Some("overview")),
        );
        assert_has(&rendered, "Journal not found");
        assert_lacks(&rendered, "JV-901");
        assert_lacks(&rendered, "Opening balance");
        assert_lacks(&rendered, "Cash in");
        assert_lacks(&rendered, "Sales income");
        assert_lacks(&rendered, "Balanced — debits equal credits.");
    }
    let rendered = render(
        journal_section_root,
        SectionRootProps {
            port: Port(Arc::new(Fake::empty())),
            holding_slug: "northstar".to_owned(),
            id: "j1".to_owned(),
            section: Some("overview".to_owned()),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "Journal not found");
    assert_lacks(&rendered, "JV-901");
    assert_lacks(&rendered, "Opening balance");
    assert_lacks(&rendered, "1,000.00 THB");
    assert_lacks(&rendered, "Cash in");
    assert_lacks(&rendered, "Sales income");
}

#[test]
fn journal_record_section_stale_detail_cleared_after_denial_switch_and_recovery() {
    install_converter();
    let shared = Arc::new(std::sync::Mutex::new(section_props(
        Fake::sample(),
        "j1",
        Some("overview"),
    )));
    let mut dom = VirtualDom::new_with_props(
        journal_section_switch_root,
        JournalSwitchProps {
            current: shared.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    leg.texts.extend(settle(&mut dom, &mut tree).texts);
    assert_has(&leg, "JV-901");
    assert_has(&leg, "Opening balance");
    assert_has(&leg, "Cash in");
    assert_has(&leg, "Sales income");
    assert_has(&leg, "Balanced — debits equal credits.");
    assert_has(&leg, "already posted");
    assert_lacks(&leg, "Your role cannot view this journal.");
    assert_lacks(&leg, "Journal not found");
    assert!(tree.text_of(0).contains("JV-901"));
    assert_eq!(tree.button_count("Prepare reversal"), 1);
    assert_eq!(tree.button_count("Prepare correction"), 0);
    assert_eq!(tree.button_count("Post journal"), 0);
    let mut denied = Fake::sample();
    if let Some(detail) = &mut denied.journal_detail {
        detail.access = Access {
            read: false,
            write: true,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        };
        detail.journal.number = "JV-PRIVATE-9".to_owned();
        detail.journal.memo = "Private journal memo".to_owned();
        detail.journal.total_minor = 999_900;
    }
    *shared.lock().expect("journal switch props") =
        section_props(denied, "j1", Some("overview"));
    dom.mark_all_dirty();
    let switched = settle(&mut dom, &mut tree);
    assert_has(&switched, "Your role cannot view this journal.");
    assert_lacks(&switched, "Journal not found");
    assert_lacks(&switched, "JV-901");
    assert_lacks(&switched, "Opening balance");
    assert_lacks(&switched, "Cash in");
    assert_lacks(&switched, "Sales income");
    assert_lacks(&switched, "Balanced — debits equal credits.");
    assert_lacks(&switched, "already posted");
    assert_lacks(&switched, "1,000.00 THB");
    assert_lacks(&switched, "JV-PRIVATE-9");
    assert_lacks(&switched, "Private journal memo");
    assert_lacks(&switched, "9,999.00 THB");
    assert_lacks(&switched, "Prepare reversal");
    assert_lacks(&switched, "Prepare correction");
    assert_lacks(&switched, "Post journal");
    assert!(tree.text_of(0).contains("Your role cannot view this journal."));
    assert!(!tree.text_of(0).contains("JV-901"));
    assert!(!tree.text_of(0).contains("Opening balance"));
    assert!(!tree.text_of(0).contains("Cash in"));
    assert!(!tree.text_of(0).contains("JV-PRIVATE-9"));
    assert!(!tree.text_of(0).contains("Prepare reversal"));
    assert_eq!(tree.button_count("Prepare reversal"), 0);
    assert_eq!(tree.button_count("Prepare correction"), 0);
    assert_eq!(tree.button_count("Post journal"), 0);
    *shared.lock().expect("journal switch props") =
        section_props(Fake::sample(), "j1", Some("overview"));
    dom.mark_all_dirty();
    let recovered = settle(&mut dom, &mut tree);
    assert_has(&recovered, "JV-901");
    assert_has(&recovered, "Opening balance");
    assert_has(&recovered, "Cash in");
    assert_has(&recovered, "Sales income");
    assert_lacks(&recovered, "Your role cannot view this journal.");
    assert_lacks(&recovered, "Journal not found");
    assert_lacks(&recovered, "JV-PRIVATE-9");
    assert_lacks(&recovered, "Private journal memo");
    assert!(tree.text_of(0).contains("JV-901"));
    assert!(!tree.text_of(0).contains("Your role cannot view this journal."));
    assert!(!tree.text_of(0).contains("JV-PRIVATE-9"));
    assert_eq!(tree.button_count("Prepare reversal"), 1);
    *shared.lock().expect("journal switch props") =
        section_props(Fake::sample(), "gone", Some("overview"));
    dom.mark_all_dirty();
    let wrong = settle(&mut dom, &mut tree);
    assert_has(&wrong, "Journal not found");
    assert_lacks(&wrong, "JV-901");
    assert_lacks(&wrong, "Opening balance");
    assert_lacks(&wrong, "Cash in");
    assert_lacks(&wrong, "Prepare reversal");
    assert!(tree.text_of(0).contains("Journal not found"));
    assert!(!tree.text_of(0).contains("JV-901"));
    assert_eq!(tree.button_count("Prepare reversal"), 0);
    assert_eq!(tree.button_count("Prepare correction"), 0);
    assert_eq!(tree.button_count("Post journal"), 0);
}

#[test]
fn refund_record_section_bad_shows_not_found() {
    let rendered = render(
        refund_section_root,
        section_props(Fake::sample(), "ref1", Some("lines")),
    );
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
    let rendered = render(
        refund_pane_section_root,
        section_props(Fake::sample(), "ref1", Some("overview")),
    );
    assert_has(&rendered, "RF-901");
    assert_lacks(&rendered, "Refund not found");
    let rendered = render(
        refund_pane_section_root,
        section_props(Fake::sample(), "ref1", Some("")),
    );
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn refund_record_section_ok_and_wrong_id_and_tenant() {
    for section in [None, Some("overview")] {
        let rendered = render(
            refund_section_root,
            section_props(Fake::sample(), "ref1", section),
        );
        assert_has(&rendered, "RF-901");
        assert_has(&rendered, "250.00 THB");
        assert_lacks(&rendered, "Refund not found");
    }
    let rendered = render(
        refund_section_root,
        section_props(Fake::sample(), "gone", Some("overview")),
    );
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
    assert_lacks(&rendered, "Acme Co");
    let rendered = render(
        refund_section_root,
        SectionRootProps {
            port: Port(Arc::new(Fake::empty())),
            holding_slug: "northstar".to_owned(),
            id: "ref1".to_owned(),
            section: Some("overview".to_owned()),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
    assert_lacks(&rendered, "Acme Co");
    assert_lacks(&rendered, "250.00 THB");
}

#[test]
fn payment_record_section_bad_shows_not_found() {
    let rendered = render(
        payment_section_root,
        section_props(Fake::sample(), "pay1", Some("history")),
    );
    assert_has(&rendered, "Payment not found");
    assert_lacks(&rendered, "PAY-901");
    let rendered = render(
        payment_pane_section_root,
        section_props(Fake::sample(), "pay1", Some("history")),
    );
    assert_has(&rendered, "Payment not found");
    assert_lacks(&rendered, "PAY-901");
}

#[test]
fn payment_record_section_ok_shows_detail() {
    let rendered = render(
        payment_pane_section_root,
        section_props(Fake::sample(), "pay1", Some("overview")),
    );
    assert_has(&rendered, "PAY-901");
    assert_lacks(&rendered, "Payment not found");
    let rendered = render(payment_pane_root, props(Fake::sample(), "pay1"));
    assert_has(&rendered, "PAY-901");
}

#[test]
fn payment_record_allowed_and_wrong_id_rejected() {
    let rendered = render(payment_record_root, props(Fake::sample(), "pay1"));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "750.00 THB");
    assert_has(&rendered, "KBANK 123");
    assert_has(&rendered, "INV-901");
    assert_lacks(&rendered, "Payment not found");
    for id in ["gone", "pay-404"] {
        let rendered = render(payment_record_root, props(Fake::sample(), id));
        assert_has(&rendered, "Payment not found");
        assert_lacks(&rendered, "PAY-901");
        assert_lacks(&rendered, "750.00 THB");
        assert_lacks(&rendered, "KBANK 123");
        assert_lacks(&rendered, "INV-901");
        let rendered = render(
            payment_section_root,
            section_props(Fake::sample(), id, Some("overview")),
        );
        assert_has(&rendered, "Payment not found");
        assert_lacks(&rendered, "PAY-901");
        assert_lacks(&rendered, "KBANK 123");
    }
    let mut other = Fake::sample();
    other.payments.clear();
    other.payment_detail = None;
    let rendered = render(
        payment_list_root,
        RootProps {
            port: Port(Arc::new(other.clone())),
            holding_slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "No payments yet");
    assert_lacks(&rendered, "PAY-901");
    let rendered = render(
        payment_section_root,
        SectionRootProps {
            port: Port(Arc::new(other)),
            holding_slug: "northstar".to_owned(),
            id: "pay1".to_owned(),
            section: Some("overview".to_owned()),
        },
    );
    assert_has(&rendered, "Payment not found");
    assert_lacks(&rendered, "PAY-901");
    assert_lacks(&rendered, "750.00 THB");
    assert_lacks(&rendered, "KBANK 123");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn tax_correction_record_allowed_and_wrong_id_and_tenant() {
    let rendered = render(tax_correction_record_root, props(Fake::sample(), "corr1"));
    assert_has(&rendered, "VAT correction");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "Correct the claim month");
    assert_has(&rendered, "entry-root-9");
    assert_has(&rendered, "inv-source-9");
    assert_has(&rendered, "TAX-901");
    assert_has(&rendered, "TAX-902");
    assert_has(&rendered, "2026-01");
    assert_has(&rendered, "2026-02");
    assert_lacks(&rendered, "VAT correction not found");
    for id in ["gone", "corr-404"] {
        let rendered = render(tax_correction_record_root, props(Fake::sample(), id));
        assert_has(&rendered, "VAT correction not found");
        assert_lacks(&rendered, "Correct the claim month");
        assert_lacks(&rendered, "entry-root-9");
        assert_lacks(&rendered, "TAX-901");
        assert_lacks(&rendered, "TAX-902");
    }
    let rendered = render(
        tax_correction_record_root,
        RootProps {
            port: Port(Arc::new(Fake::empty())),
            holding_slug: "northstar".to_owned(),
            id: "corr1".to_owned(),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "VAT correction not found");
    assert_lacks(&rendered, "Correct the claim month");
    assert_lacks(&rendered, "entry-root-9");
    assert_lacks(&rendered, "TAX-901");
    assert_lacks(&rendered, "TAX-902");
}

#[test]
fn tax_correction_record_mounted_title_and_forbidden_hide_detail() {
    let rendered = render(tax_correction_record_root, props(Fake::sample(), "corr1"));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "VAT correction");
    assert_lacks(&rendered, "Finance home");
    let rendered = render(
        tax_correction_record_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "VAT corrections are denied for this holding".to_owned(),
            )),
            "corr1",
        ),
    );
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "VAT correction");
    assert_has(&rendered, "VAT corrections are denied for this holding");
    assert_lacks(&rendered, "Finance home");
    assert_lacks(&rendered, "VAT correction not found");
    assert_lacks(&rendered, "Correct the claim month");
    assert_lacks(&rendered, "entry-root-9");
    assert_lacks(&rendered, "inv-source-9");
    assert_lacks(&rendered, "TAX-901");
    assert_lacks(&rendered, "TAX-902");
}

fn accrual_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.accruals = Some(AccrualWorkspace {
        schedules: vec![
            AccrualSchedule {
                id: "sched-1".to_owned(),
                description: "Monthly rent accrual".to_owned(),
                debit_account_id: "acct-debit".to_owned(),
                credit_account_id: "acct-credit".to_owned(),
                debit_code: "6100".to_owned(),
                debit_name: "Rent expense".to_owned(),
                credit_code: "2100".to_owned(),
                credit_name: "Accrued liabilities".to_owned(),
                currency: "THB".to_owned(),
                total_minor: 120_050,
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-12-01".to_owned(),
                next_run_date: "2026-01-01".to_owned(),
                frequency: "monthly".to_owned(),
                status: "active".to_owned(),
                version: 3,
                created_by: "user-1".to_owned(),
            },
            AccrualSchedule {
                id: "sched-2".to_owned(),
                description: "Substitute schedule leak".to_owned(),
                debit_account_id: "acct-debit".to_owned(),
                credit_account_id: "acct-credit".to_owned(),
                debit_code: "6100".to_owned(),
                debit_name: "Rent expense".to_owned(),
                credit_code: "2100".to_owned(),
                credit_name: "Accrued liabilities".to_owned(),
                currency: "THB".to_owned(),
                total_minor: 999_900,
                start_date: "2027-02-01".to_owned(),
                end_date: "2027-02-28".to_owned(),
                next_run_date: "2027-02-01".to_owned(),
                frequency: "quarterly".to_owned(),
                status: "draft".to_owned(),
                version: 7,
                created_by: "user-2".to_owned(),
            },
        ],
        runs: vec![
            AccrualRun {
                id: "run-1".to_owned(),
                schedule_id: "sched-1".to_owned(),
                description: "Monthly rent accrual".to_owned(),
                period_start: "2026-01-01".to_owned(),
                period_end: "2026-01-31".to_owned(),
                amount_minor: 10_004,
                currency: "THB".to_owned(),
                journal_id: "journal-1".to_owned(),
                schedule_version: 3,
                status: "posted".to_owned(),
                version: 2,
                prepared_by: "user-1".to_owned(),
            },
            AccrualRun {
                id: "run-2".to_owned(),
                schedule_id: "sched-2".to_owned(),
                description: "Substitute schedule leak".to_owned(),
                period_start: "2027-02-01".to_owned(),
                period_end: "2027-02-28".to_owned(),
                amount_minor: 777_700,
                currency: "THB".to_owned(),
                journal_id: "journal-secret".to_owned(),
                schedule_version: 7,
                status: "prepared".to_owned(),
                version: 5,
                prepared_by: "user-2".to_owned(),
            },
        ],
        accounts: vec![
            AccrualAccount {
                id: "acct-debit".to_owned(),
                code: "6100".to_owned(),
                name: "Rent expense".to_owned(),
                currency: "THB".to_owned(),
            },
            AccrualAccount {
                id: "acct-credit".to_owned(),
                code: "2100".to_owned(),
                name: "Accrued liabilities".to_owned(),
                currency: "THB".to_owned(),
            },
        ],
        access: full_access(),
        current_user_id: Some("user-1".to_owned()),
    });
    fake
}

#[test]
fn accrual_schedule_record_renders_matching_schedule_and_runs() {
    let rendered = render(accrual_schedule_record_root, props(accrual_fake(), "sched-1"));
    assert_has(&rendered, "Monthly rent accrual");
    assert_has(&rendered, "6100 · Rent expense");
    assert_has(&rendered, "2100 · Accrued liabilities");
    assert_has(&rendered, "1,200.50 THB");
    assert_has(&rendered, "2026-01-01 to 2026-12-01");
    assert_has(&rendered, "Monthly");
    assert_has(&rendered, "active");
    assert_has(&rendered, "Accrual run 2026-01-01 to 2026-01-31");
    assert_has(&rendered, "100.04 THB");
    assert_has(&rendered, "journal-1");
    assert_lacks(&rendered, "Accrual schedule not found");
    assert_lacks(&rendered, "Substitute schedule leak");
    assert_lacks(&rendered, "9,999.00 THB");
    assert_lacks(&rendered, "journal-secret");
    assert_lacks(&rendered, "2027-02-01 to 2027-02-28");
    assert_lacks(&rendered, "7,777.00 THB");
}

#[test]
fn accrual_run_record_renders_matching_run() {
    let rendered = render(accrual_run_record_root, props(accrual_fake(), "run-1"));
    assert_has(&rendered, "Accrual run 2026-01-01 to 2026-01-31");
    assert_has(&rendered, "100.04 THB");
    assert_has(&rendered, "journal-1");
    assert_has(&rendered, "posted");
    assert_lacks(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-secret");
    assert_lacks(&rendered, "7,777.00 THB");
    assert_lacks(&rendered, "2027-02-01 to 2027-02-28");
    assert_lacks(&rendered, "1,200.50 THB");
}

#[test]
fn accrual_schedule_record_missing_shows_not_found_without_leak() {
    let rendered = render(accrual_schedule_record_root, props(accrual_fake(), "gone"));
    assert_has(&rendered, "Accrual schedule not found");
    assert_lacks(&rendered, "Monthly rent accrual");
    assert_lacks(&rendered, "Substitute schedule leak");
    assert_lacks(&rendered, "journal-1");
}

#[test]
fn accrual_run_record_missing_shows_not_found_without_leak() {
    let rendered = render(accrual_run_record_root, props(accrual_fake(), "gone"));
    assert_has(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "journal-secret");
    assert_lacks(&rendered, "100.04 THB");
}

#[test]
fn accrual_records_substituted_id_shows_not_found_without_leak() {
    let rendered = render(accrual_schedule_record_root, props(accrual_fake(), "run-1"));
    assert_has(&rendered, "Accrual schedule not found");
    assert_lacks(&rendered, "Monthly rent accrual");
    assert_lacks(&rendered, "journal-1");
    let rendered = render(accrual_run_record_root, props(accrual_fake(), "sched-1"));
    assert_has(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "100.04 THB");
}

#[test]
fn accrual_schedule_record_denied_shows_sign_in_without_leak() {
    let mut fake = accrual_fake();
    fake.fail = Some(FinanceError::Unauthorized);
    let rendered = render(accrual_schedule_record_root, props(fake, "sched-1"));
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Monthly rent accrual");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "100.04 THB");
    assert_lacks(&rendered, "Accrual schedule not found");
}

#[test]
fn accrual_run_record_forbidden_shows_message_without_leak() {
    let mut fake = accrual_fake();
    fake.fail = Some(FinanceError::Forbidden(
        "Finance access is denied for your role".to_owned(),
    ));
    let rendered = render(accrual_run_record_root, props(fake, "run-1"));
    assert_has(&rendered, "Finance access is denied for your role");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "100.04 THB");
    assert_lacks(&rendered, "Accrual run not found");
}

#[test]
fn accrual_schedule_record_denied_read_hides_detail_and_runs() {
    let mut fake = accrual_fake();
    fake.accruals
        .as_mut()
        .expect("accrual workspace")
        .access
        .read = false;
    let rendered = render(accrual_schedule_record_root, props(fake, "sched-1"));
    assert_has(&rendered, "Your role cannot view this accrual schedule.");
    assert_lacks(&rendered, "Monthly rent accrual");
    assert_lacks(&rendered, "1,200.50 THB");
    assert_lacks(&rendered, "Accrual run 2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "100.04 THB");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "Accrual schedule not found");
}

#[test]
fn accrual_run_record_denied_read_hides_detail_and_title() {
    let mut fake = accrual_fake();
    fake.accruals
        .as_mut()
        .expect("accrual workspace")
        .access
        .read = false;
    let rendered = render(accrual_run_record_root, props(fake, "run-1"));
    assert_has(&rendered, "Your role cannot view this accrual run.");
    assert_lacks(&rendered, "Accrual run 2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "100.04 THB");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "posted");
    assert_lacks(&rendered, "Accrual run not found");
}

#[test]
fn accrual_schedule_record_section_gates() {
    let rendered = render(
        accrual_schedule_section_root,
        section_props(accrual_fake(), "sched-1", Some("lines")),
    );
    assert_has(&rendered, "Accrual schedule not found");
    assert_lacks(&rendered, "Monthly rent accrual");
    let rendered = render(
        accrual_schedule_section_root,
        section_props(accrual_fake(), "sched-1", Some("")),
    );
    assert_has(&rendered, "Accrual schedule not found");
    assert_lacks(&rendered, "Monthly rent accrual");
    for section in [None, Some("overview")] {
        let rendered = render(
            accrual_schedule_section_root,
            section_props(accrual_fake(), "sched-1", section),
        );
        assert_has(&rendered, "Monthly rent accrual");
        assert_lacks(&rendered, "Accrual schedule not found");
    }
}

#[test]
fn accrual_run_record_section_gates() {
    let rendered = render(
        accrual_run_section_root,
        section_props(accrual_fake(), "run-1", Some("history")),
    );
    assert_has(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-1");
    let rendered = render(
        accrual_run_section_root,
        section_props(accrual_fake(), "run-1", Some("")),
    );
    assert_has(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-1");
    for section in [None, Some("overview")] {
        let rendered = render(
            accrual_run_section_root,
            section_props(accrual_fake(), "run-1", section),
        );
        assert_has(&rendered, "journal-1");
        assert_lacks(&rendered, "Accrual run not found");
    }
}

#[test]
fn accrual_run_record_section_allowed_and_wrong_id_rejected() {
    let rendered = render(
        accrual_run_section_root,
        section_props(accrual_fake(), "run-1", Some("overview")),
    );
    assert_has(&rendered, "Accrual run 2026-01-01 to 2026-01-31");
    assert_has(&rendered, "100.04 THB");
    assert_has(&rendered, "journal-1");
    assert_has(&rendered, "posted");
    assert_lacks(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-secret");
    for id in ["gone", "sched-1"] {
        let rendered = render(
            accrual_run_section_root,
            section_props(accrual_fake(), id, Some("overview")),
        );
        assert_has(&rendered, "Accrual run not found");
        assert_lacks(&rendered, "journal-1");
        assert_lacks(&rendered, "journal-secret");
        assert_lacks(&rendered, "100.04 THB");
    }
    let mut other = accrual_fake();
    other
        .accruals
        .as_mut()
        .expect("accrual workspace")
        .runs
        .retain(|run| run.id != "run-1");
    let rendered = render(
        accrual_run_section_root,
        SectionRootProps {
            port: Port(Arc::new(other)),
            holding_slug: "northstar".to_owned(),
            id: "run-1".to_owned(),
            section: Some("overview".to_owned()),
        },
    );
    assert_has(&rendered, "Accrual run not found");
    assert_lacks(&rendered, "journal-1");
    assert_lacks(&rendered, "journal-secret");
    assert_lacks(&rendered, "100.04 THB");
    assert_lacks(&rendered, "7,777.00 THB");
}

#[test]
fn reports_render_trial_rows_and_amounts() {
    let rendered = render(reports_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Financial statements");
    assert_has(&rendered, "Balance sheet");
    assert_has(&rendered, "Assets 1000.00");
    assert_has(&rendered, "Net profit 50.00");
    assert_has(&rendered, "1000 · Cash");
    assert_has(&rendered, "1,000.00");
    assert_has(&rendered, "4000 · Sales");
    assert_has(&rendered, "-50.00");
    assert_has(&rendered, "2026-01-01 to 2026-01-31");
}

#[test]
fn reports_empty_trial_shows_empty_state() {
    let mut fake = Fake::sample();
    fake.report = Some(FinancialReport {
        trial_balance: Vec::new(),
        ..sample_report()
    });
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "No trial balance rows for this scope");
    assert_lacks(&rendered, "1000 · Cash");
}

#[test]
fn reports_forbidden_shows_server_message() {
    let rendered = render(
        reports_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Reports are denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Reports are denied for this role");
    assert_lacks(&rendered, "Net profit");
}

#[test]
fn reports_render_statement_editions() {
    let rendered = render(reports_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Statement editions");
    assert_has(&rendered, "edition 2");
    assert_has(&rendered, "draft · v3");
    assert_has(&rendered, "prepared by user-1");
    assert_lacks(&rendered, "No statement editions yet");
}

#[test]
fn reports_empty_statement_editions_shows_empty_state() {
    let mut fake = Fake::sample();
    fake.statement_packages.clear();
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "Statement editions");
    assert_has(&rendered, "No statement editions yet");
    assert_lacks(&rendered, "edition 2");
}

fn reports_stmt_fake(access: Access) -> Fake {
    let mut fake = Fake::sample();
    fake.stmt_workspace = Some(StatementEditionWorkspace {
        packages: fake.statement_packages.clone(),
        accounts: vec![YearClosingAccount {
            id: "acct-cash".to_owned(),
            code: "1000".to_owned(),
            name: "Cash".to_owned(),
            category: "asset".to_owned(),
            status: "active".to_owned(),
        }],
        access,
        current_user_id: Some("user-2".to_owned()),
    });
    fake
}

#[test]
fn reports_writer_sees_statement_prepare_form() {
    let rendered = render(reports_root, props(reports_stmt_fake(full_access()), ""));
    assert_has(&rendered, "Current start date");
    assert_has(&rendered, "Account presentation");
    assert_has(&rendered, "Basis of preparation");
    assert_has(&rendered, "Prepare statement edition");
}

#[test]
fn reports_reader_sees_no_statement_prepare_form() {
    let read_only = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(reports_root, props(reports_stmt_fake(read_only), ""));
    assert_has(&rendered, "cannot prepare one");
    assert_lacks(&rendered, "Current start date");
    assert_lacks(&rendered, "Submit prepared edition");
}

#[test]
fn reports_writer_sees_planning_prepare_forms() {
    let mut fake = Fake::sample();
    fake.planning_enabled = true;
    fake.plan_workspace = Some(PlanningWorkspace {
        accounts: vec![PlanningAccount {
            id: "acct-sales".to_owned(),
            code: "4000".to_owned(),
            name: "Sales".to_owned(),
            category: "revenue".to_owned(),
        }],
        editions: vec![PlanEdition {
            id: "plan-1".to_owned(),
            kind: "budget".to_owned(),
            name: "Budget 2026".to_owned(),
            parent_id: None,
            edition: 1,
            status: "draft".to_owned(),
            version: 1,
            content_json: "{}".to_owned(),
            prepared_by: "user-1".to_owned(),
        }],
        snapshots: Vec::new(),
        access: full_access(),
        current_user_id: Some("user-2".to_owned()),
    });
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "Budgets, forecasts and saved reports");
    assert_has(&rendered, "Budget 2026");
    assert_has(&rendered, "Prepare a plan edition");
    assert_has(&rendered, "CSV: account, month");
}

#[test]
fn reports_planning_disabled_hides_prepare_forms() {
    let mut fake = Fake::sample();
    fake.planning_enabled = false;
    fake.plan_workspace = Some(PlanningWorkspace {
        accounts: Vec::new(),
        editions: vec![PlanEdition {
            id: "plan-1".to_owned(),
            kind: "budget".to_owned(),
            name: "Budget 2026".to_owned(),
            parent_id: None,
            edition: 1,
            status: "approved".to_owned(),
            version: 2,
            content_json: "{}".to_owned(),
            prepared_by: "user-1".to_owned(),
        }],
        snapshots: Vec::new(),
        access: full_access(),
        current_user_id: Some("user-2".to_owned()),
    });
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "Budget 2026");
    assert_has(&rendered, "not enabled for this Company");
    assert_lacks(&rendered, "CSV: account, month");
}

#[test]
fn reports_forbidden_hides_all_write_sections() {
    let mut fake = reports_stmt_fake(full_access());
    fake.fail = Some(FinanceError::Forbidden(
        "Company Finance assignment required".to_owned(),
    ));
    let rendered = render(reports_root, props(fake, ""));
    assert_lacks(&rendered, "Current start date");
    assert_lacks(&rendered, "Prepare a plan edition");
    assert_lacks(&rendered, "New fiscal closing");
    assert_lacks(&rendered, "Submit prepared edition");
}

#[test]
fn statement_package_record_renders_matching_package_with_unavailable_snapshot() {
    let rendered = render(statement_package_root, props(Fake::sample(), "pkg-1"));
    assert_has(&rendered, "Loading…");
    assert_has(&rendered, "Financial statement edition 2");
    assert_has(&rendered, "2026-01-01 to 2026-01-31");
    assert_has(&rendered, "2025-01-01 to 2025-01-31");
    assert_has(&rendered, "draft · v3");
    assert_has(&rendered, "user-1");
    assert_has(&rendered, "Earlier issued edition: pkg-0");
    assert_has(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "This edition is issued.");
    assert_lacks(&rendered, "Financial statement edition not found");
    let rendered = render(statement_package_pane_root, props(Fake::sample(), " pkg-1 "));
    assert_has(&rendered, "Financial statement edition 2");
    assert_lacks(&rendered, "Financial statement edition not found");
    let mut fake = Fake::sample();
    fake.statement_packages[0].status = "issued".to_owned();
    let rendered = render(statement_package_root, props(fake, "pkg-1"));
    assert_has(
        &rendered,
        "This edition is issued. Download the retained statement from the workspace app.",
    );
    assert_has(&rendered, "issued · v3");
}

#[test]
fn statement_package_record_denied_missing_and_bad_section_hide_package() {
    let mut fake = Fake::sample();
    fake.access = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(statement_package_root, props(fake, "pkg-1"));
    assert_has(
        &rendered,
        "Your role cannot view financial statement editions.",
    );
    assert_lacks(&rendered, "Financial statement edition not found");
    assert_lacks(&rendered, "2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "Earlier issued edition: pkg-0");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(
        statement_package_root,
        props(Fake::failing(FinanceError::Unauthorized), "pkg-1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "Nothing was loaded");
    for id in ["gone", "  "] {
        let rendered = render(statement_package_root, props(Fake::sample(), id));
        assert_has(&rendered, "Financial statement edition not found");
        assert_lacks(&rendered, "2026-01-01 to 2026-01-31");
        assert_lacks(&rendered, "Earlier issued edition: pkg-0");
        assert_lacks(&rendered, "Nothing was loaded");
    }
    let rendered = render(
        statement_package_section_root,
        section_props(Fake::sample(), "pkg-1", Some("history")),
    );
    assert_has(&rendered, "Financial statement edition not found");
    assert_lacks(&rendered, "2026-01-01 to 2026-01-31");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(
        statement_package_pane_section_root,
        section_props(Fake::sample(), "pkg-1", Some("lines")),
    );
    assert_has(&rendered, "Financial statement edition not found");
    assert_lacks(&rendered, "Financial statement edition 2");
    let rendered = render(
        statement_package_section_root,
        section_props(Fake::sample(), "pkg-1", Some("")),
    );
    assert_has(&rendered, "Financial statement edition not found");
    assert_lacks(&rendered, "Financial statement edition 2");
    for section in [None, Some("overview")] {
        let rendered = render(
            statement_package_section_root,
            section_props(Fake::sample(), "pkg-1", section),
        );
        assert_has(&rendered, "Financial statement edition 2");
        assert_lacks(&rendered, "Financial statement edition not found");
    }
    let rendered = render(
        statement_package_pane_section_root,
        section_props(Fake::sample(), "pkg-1", Some("overview")),
    );
    assert_has(&rendered, "Financial statement edition 2");
}

fn recognition_fake(access: Access) -> Fake {
    let mut fake = Fake::sample();
    fake.contract_workspace = Some(BusinessContractWorkspace {
        contracts: Vec::new(),
        bills: Vec::new(),
        recognitions: vec![BusinessRecognition {
            id: "recognition-1".to_owned(),
            billing_run_id: "bill-1".to_owned(),
            item_key: "support:2026-09-30".to_owned(),
            due_date: "2026-09-30".to_owned(),
            entry_date: "2026-09-30".to_owned(),
            period_id: "period-1".to_owned(),
            amount_minor: 3751,
            account_id: "account-1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            prepared_by: "user-1".to_owned(),
            reviewed_by: None,
            reason: "September service allocation".to_owned(),
            journal_id: None,
            reversal_journal_id: None,
        }],
        accounts: vec![ContractAccount {
            id: "account-1".to_owned(),
            chart_id: "chart1".to_owned(),
            code: "4000".to_owned(),
            name: "Sales".to_owned(),
            category: "revenue".to_owned(),
            currency: "THB".to_owned(),
            control_kind: None,
        }],
        parties: Vec::new(),
        charts: Vec::new(),
        periods: vec![ContractPeriod {
            id: "period-1".to_owned(),
            name: "Sep 2026".to_owned(),
            start_date: "2026-09-01".to_owned(),
            end_date: "2026-09-30".to_owned(),
        }],
        corrections: Vec::new(),
        access,
        viewer_id: Some("user-1".to_owned()),
    });
    fake
}

#[test]
fn finance_recognition_record_denied_missing_and_bad_section_hide_recognition() {
    let denied = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(
        finance_recognition_record_root,
        props(recognition_fake(denied.clone()), "recognition-1"),
    );
    assert_has(&rendered, "Your role cannot view this finance recognition.");
    assert_lacks(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "support:2026-09-30");
    assert_lacks(&rendered, "37.51 THB");
    assert_lacks(&rendered, "4000 Sales");
    assert_lacks(&rendered, "Sep 2026");
    assert_lacks(&rendered, "bill-1");
    assert_lacks(&rendered, "September service allocation");
    let rendered = render(
        finance_recognition_section_root,
        section_props(recognition_fake(denied), "recognition-1", Some("overview")),
    );
    assert_has(&rendered, "Your role cannot view this finance recognition.");
    assert_lacks(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "support:2026-09-30");
    let mut fake = recognition_fake(full_access());
    fake.fail = Some(FinanceError::Unauthorized);
    let rendered = render(finance_recognition_record_root, props(fake, "recognition-1"));
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Your role cannot view this finance recognition.");
    assert_lacks(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "support:2026-09-30");
    let rendered = render(
        finance_recognition_record_root,
        props(recognition_fake(full_access()), "recognition-1"),
    );
    assert_has(&rendered, "Recognition support:2026-09-30");
    assert_has(&rendered, "4000 Sales");
    assert_has(&rendered, "37.51 THB");
    assert_has(&rendered, "Sep 2026 (2026-09-01 to 2026-09-30)");
    assert_has(&rendered, "bill-1");
    assert_has(&rendered, "September service allocation");
    assert_has(&rendered, "user-1");
    assert_lacks(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "Your role cannot view this finance recognition.");
    for id in ["gone", "recognition-2"] {
        let rendered = render(
            finance_recognition_record_root,
            props(recognition_fake(full_access()), id),
        );
        assert_has(&rendered, "Finance recognition not found");
        assert_lacks(&rendered, "support:2026-09-30");
        assert_lacks(&rendered, "37.51 THB");
        assert_lacks(&rendered, "Your role cannot view this finance recognition.");
    }
    let rendered = render(
        finance_recognition_section_root,
        section_props(
            recognition_fake(full_access()),
            "recognition-1",
            Some("history"),
        ),
    );
    assert_has(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "support:2026-09-30");
    assert_lacks(&rendered, "37.51 THB");
    let rendered = render(
        finance_recognition_section_root,
        section_props(recognition_fake(full_access()), "recognition-1", Some("")),
    );
    assert_has(&rendered, "Finance recognition not found");
    assert_lacks(&rendered, "support:2026-09-30");
    assert_lacks(&rendered, "37.51 THB");
    for section in [None, Some("overview")] {
        let rendered = render(
            finance_recognition_section_root,
            section_props(recognition_fake(full_access()), "recognition-1", section),
        );
        assert_has(&rendered, "Recognition support:2026-09-30");
        assert_lacks(&rendered, "Finance recognition not found");
    }
}

fn contract_fake(access: Access) -> Fake {
    let mut fake = Fake::sample();
    fake.contract_workspace = Some(BusinessContractWorkspace {
        contracts: vec![BusinessContract {
            id: "contract-1".to_owned(),
            root_id: "contract-1".to_owned(),
            parent_id: None,
            number: "BC-1001".to_owned(),
            name: "Managed support agreement".to_owned(),
            chart_id: "chart1".to_owned(),
            party_id: "party-1".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-12-31".to_owned(),
            edition: 1,
            version: 2,
            status: "draft".to_owned(),
            content_json: "{}".to_owned(),
            currency: "THB".to_owned(),
            cycle: "monthly".to_owned(),
            source_hash: "evidence-hash-1".to_owned(),
            prepared_by: "user-1".to_owned(),
            reviewed_by: None,
            reason: "Signed order form filed".to_owned(),
        }],
        bills: Vec::new(),
        recognitions: Vec::new(),
        accounts: Vec::new(),
        parties: Vec::new(),
        charts: Vec::new(),
        periods: Vec::new(),
        corrections: Vec::new(),
        access,
        viewer_id: Some("user-1".to_owned()),
    });
    fake
}

#[test]
fn business_contract_record_denied_missing_and_bad_section_hide_contract() {
    let denied = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(contract_record_root, props(contract_fake(denied.clone()), "contract-1"));
    assert_has(&rendered, "Your role cannot view this business contract.");
    assert_lacks(&rendered, "Business contract not found");
    assert_lacks(&rendered, "BC-1001");
    assert_lacks(&rendered, "Managed support agreement");
    assert_lacks(&rendered, "evidence-hash-1");
    assert_lacks(&rendered, "Signed order form filed");
    let rendered = render(
        contract_record_section_root,
        section_props(contract_fake(denied), "contract-1", Some("overview")),
    );
    assert_has(&rendered, "Your role cannot view this business contract.");
    assert_lacks(&rendered, "Business contract not found");
    assert_lacks(&rendered, "BC-1001");
    let mut fake = contract_fake(full_access());
    fake.fail = Some(FinanceError::Unauthorized);
    let rendered = render(contract_record_root, props(fake, "contract-1"));
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Your role cannot view this business contract.");
    assert_lacks(&rendered, "Business contract not found");
    assert_lacks(&rendered, "BC-1001");
    let rendered = render(contract_record_root, props(contract_fake(full_access()), "contract-1"));
    assert_has(&rendered, "BC-1001 · Managed support agreement");
    assert_has(
        &rendered,
        "2026-01-01 to 2026-12-31 · draft · edition 1 · version 2 · monthly · THB",
    );
    assert_has(&rendered, "Prepared by user-1");
    assert_has(&rendered, "Agreement evidence: Signed order form filed");
    assert_has(&rendered, "Evidence evidence-hash-1");
    assert_lacks(&rendered, "Business contract not found");
    assert_lacks(&rendered, "Your role cannot view this business contract.");
    for id in ["gone", "contract-2", ""] {
        let rendered = render(contract_record_root, props(contract_fake(full_access()), id));
        assert_has(&rendered, "Business contract not found");
        assert_lacks(&rendered, "BC-1001");
        assert_lacks(&rendered, "evidence-hash-1");
        assert_lacks(&rendered, "Your role cannot view this business contract.");
    }
    for section in [Some("history"), Some("")] {
        let rendered = render(
            contract_record_section_root,
            section_props(contract_fake(full_access()), "contract-1", section),
        );
        assert_has(&rendered, "Business contract not found");
        assert_lacks(&rendered, "BC-1001");
        assert_lacks(&rendered, "evidence-hash-1");
    }
    for section in [None, Some("overview")] {
        let rendered = render(
            contract_record_section_root,
            section_props(contract_fake(full_access()), "contract-1", section),
        );
        assert_has(&rendered, "BC-1001 · Managed support agreement");
        assert_lacks(&rendered, "Business contract not found");
    }
}

fn expense_fake(access: Access) -> Fake {
    let mut fake = Fake::sample();
    fake.access = access;
    fake
}

#[test]
fn expense_record_section_denied_missing_and_bad_section_hide_expense() {
    let denied = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let fake = expense_fake(full_access());
    let calls = fake.expense_calls.clone();
    let rendered = render(
        expense_section_root,
        section_props(fake, "exp-1", Some("overview")),
    );
    assert_has(&rendered, "TaxiCo");
    assert_has(&rendered, "ManagerZara");
    assert_has(&rendered, "ClaimantZara");
    assert_has(&rendered, "RCPT-902");
    assert_has(&rendered, "Site visit purpose");
    assert_has(&rendered, "2026-01-02");
    assert_has(&rendered, "submitted");
    assert_has(&rendered, "10.00 THB");
    assert_has(&rendered, "10.70 THB");
    assert_lacks(&rendered, "Expense not found");
    assert_lacks(&rendered, "Your role cannot view this expense.");
    assert_eq!(*calls.lock().expect("expense calls"), 1);
    for (id, section) in [("exp-1", None), (" exp-1 ", Some("overview"))] {
        let rendered = render(
            expense_section_root,
            section_props(expense_fake(full_access()), id, section),
        );
        assert_has(&rendered, "TaxiCo");
        assert_has(&rendered, "10.70 THB");
        assert_lacks(&rendered, "Expense not found");
        assert_lacks(&rendered, "Your role cannot view this expense.");
    }
    for id in ["exp-1", "gone"] {
        let rendered = render(
            expense_section_root,
            section_props(expense_fake(denied.clone()), id, Some("overview")),
        );
        assert_has(&rendered, "Your role cannot view this expense.");
        assert_lacks(&rendered, "Expense not found");
        assert_lacks(&rendered, "TaxiCo");
        assert_lacks(&rendered, "ManagerZara");
        assert_lacks(&rendered, "ClaimantZara");
        assert_lacks(&rendered, "RCPT-902");
        assert_lacks(&rendered, "Site visit purpose");
        assert_lacks(&rendered, "2026-01-02");
        assert_lacks(&rendered, "10.00 THB");
        assert_lacks(&rendered, "10.70 THB");
    }
    let rendered = render(
        expense_section_root,
        section_props(
            Fake::failing(FinanceError::Forbidden(
                "Expenses are denied for this role".to_owned(),
            )),
            "exp-1",
            Some("overview"),
        ),
    );
    assert_has(&rendered, "Expenses are denied for this role");
    assert_lacks(&rendered, "TaxiCo");
    assert_lacks(&rendered, "ClaimantZara");
    assert_lacks(&rendered, "Your role cannot view this expense.");
    assert_lacks(&rendered, "Expense not found");
    let rendered = render(
        expense_section_root,
        section_props(
            Fake::failing(FinanceError::Unauthorized),
            "exp-1",
            Some("overview"),
        ),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "TaxiCo");
    assert_lacks(&rendered, "Your role cannot view this expense.");
    assert_lacks(&rendered, "Expense not found");
    for id in ["gone", "exp-2", "", "  "] {
        let rendered = render(
            expense_section_root,
            section_props(expense_fake(full_access()), id, Some("overview")),
        );
        assert_has(&rendered, "Expense not found");
        assert_lacks(&rendered, "TaxiCo");
        assert_lacks(&rendered, "ClaimantZara");
        assert_lacks(&rendered, "Your role cannot view this expense.");
    }
    for section in [Some("history"), Some("evidence"), Some("")] {
        let fake = expense_fake(full_access());
        let calls = fake.expense_calls.clone();
        let rendered = render(
            expense_section_root,
            section_props(fake, "exp-1", section),
        );
        assert_has(&rendered, "Expense not found");
        assert_lacks(&rendered, "TaxiCo");
        assert_lacks(&rendered, "ClaimantZara");
        assert_lacks(&rendered, "Your role cannot view this expense.");
        assert_eq!(*calls.lock().expect("expense calls"), 0);
        let rendered = render(
            expense_section_root,
            section_props(expense_fake(denied.clone()), "exp-1", section),
        );
        assert_has(&rendered, "Expense not found");
        assert_lacks(&rendered, "TaxiCo");
        assert_lacks(&rendered, "Your role cannot view this expense.");
    }
    let rendered = render(
        expense_section_root,
        section_props(
            Fake::failing(FinanceError::Unauthorized),
            "exp-1",
            Some("history"),
        ),
    );
    assert_has(&rendered, "Expense not found");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "TaxiCo");
}

#[test]
fn expense_record_section_stale_detail_cleared_after_denial_switch() {
    install_converter();
    let permitted = expense_fake(full_access());
    let old_calls = permitted.expense_calls.clone();
    let shared = Arc::new(std::sync::Mutex::new(section_props(
        permitted,
        "exp-1",
        Some("overview"),
    )));
    let mut dom = VirtualDom::new_with_props(
        expense_section_switch_root,
        ExpenseSwitchProps {
            current: shared.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    leg.texts.extend(settle(&mut dom, &mut tree).texts);
    assert_has(&leg, "TaxiCo");
    assert_has(&leg, "ClaimantZara");
    assert!(tree.text_of(0).contains("TaxiCo"));
    assert!(tree.text_of(0).contains("RCPT-902"));
    assert_eq!(*old_calls.lock().expect("expense calls"), 1);
    let denied_fake = expense_fake(Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    });
    let new_calls = denied_fake.expense_calls.clone();
    *shared.lock().expect("expense switch props") =
        section_props(denied_fake, "exp-1", Some("overview"));
    dom.mark_all_dirty();
    let switched = settle(&mut dom, &mut tree);
    assert_has(&switched, "Your role cannot view this expense.");
    assert_lacks(&switched, "TaxiCo");
    assert_lacks(&switched, "ClaimantZara");
    assert_lacks(&switched, "RCPT-902");
    assert_lacks(&switched, "Site visit purpose");
    assert_lacks(&switched, "10.70 THB");
    assert_lacks(&switched, "Expense not found");
    assert!(tree.text_of(0).contains("Your role cannot view this expense."));
    assert!(!tree.text_of(0).contains("TaxiCo"));
    assert!(!tree.text_of(0).contains("ClaimantZara"));
    assert!(!tree.text_of(0).contains("RCPT-902"));
    assert!(!tree.text_of(0).contains("Site visit purpose"));
    assert!(!tree.text_of(0).contains("10.70 THB"));
    assert_eq!(*old_calls.lock().expect("expense calls"), 1);
    assert_eq!(*new_calls.lock().expect("expense calls"), 1);
}

#[test]
fn group_edition_record_denied_missing_and_bad_section_hide_edition() {
    let denied = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let mut fake = Fake::sample();
    fake.access = denied.clone();
    let rendered = render(group_edition_record_root, props(fake, "edition-1"));
    assert_has(&rendered, "Your role cannot view group reporting editions.");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
    assert_lacks(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "Group reporting edition edition-1");
    assert_lacks(&rendered, "2026-01-01 to 2026-12-31");
    assert_lacks(&rendered, "approved");
    assert_lacks(&rendered, "co-1");
    let mut fake = Fake::sample();
    fake.access = denied;
    let rendered = render(
        group_edition_section_root,
        section_props(fake, "edition-1", Some("overview")),
    );
    assert_has(&rendered, "Your role cannot view group reporting editions.");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(
        group_edition_record_root,
        props(Fake::failing(FinanceError::Unauthorized), "edition-1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(group_edition_record_root, props(Fake::sample(), "edition-1"));
    assert_has(&rendered, "Loading…");
    assert_has(&rendered, "Group reporting edition edition-1");
    assert_has(&rendered, "2026-01-01 to 2026-12-31");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "co-1");
    assert_lacks(
        &rendered,
        "Group reporting edition detail is not available on this connection.",
    );
    assert_lacks(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    let rendered = render(group_edition_pane_root, props(Fake::sample(), " edition-1 "));
    assert_has(&rendered, "Group reporting edition edition-1");
    assert_has(&rendered, "2026-01-01 to 2026-12-31");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "co-1");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
    assert_lacks(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "Group reporting edition not found");
    for id in ["", "  "] {
        let rendered = render(group_edition_record_root, props(Fake::sample(), id));
        assert_has(&rendered, "Group reporting edition not found");
        assert_lacks(&rendered, "Group reporting edition detail is not available");
        assert_lacks(&rendered, "Nothing was loaded");
        assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    }
    for section in [Some("history"), Some("")] {
        let rendered = render(
            group_edition_section_root,
            section_props(Fake::sample(), "edition-1", section),
        );
        assert_has(&rendered, "Group reporting edition not found");
        assert_lacks(&rendered, "Group reporting edition detail is not available");
        assert_lacks(&rendered, "Nothing was loaded");
    }
    let rendered = render(
        group_edition_pane_section_root,
        section_props(Fake::sample(), "edition-1", Some("lines")),
    );
    assert_has(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Nothing was loaded");
    for section in [None, Some("overview")] {
        let rendered = render(
            group_edition_section_root,
            section_props(Fake::sample(), "edition-1", section),
        );
        assert_has(&rendered, "Group reporting edition edition-1");
        assert_has(&rendered, "2026-01-01 to 2026-12-31");
        assert_has(&rendered, "co-1");
        assert_lacks(&rendered, "Group reporting edition detail is not available");
        assert_lacks(&rendered, "Nothing was loaded");
        assert_lacks(&rendered, "Group reporting edition not found");
    }
    let rendered = render(
        group_edition_pane_section_root,
        section_props(Fake::sample(), "edition-1", Some("overview")),
    );
    assert_has(&rendered, "Group reporting edition edition-1");
    assert_has(&rendered, "2026-01-01 to 2026-12-31");
    assert_has(&rendered, "co-1");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
    assert_lacks(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "Group reporting edition not found");
}

#[test]
fn group_edition_record_allowed_and_wrong_id_rejected() {
    let rendered = render(group_edition_record_root, props(Fake::sample(), "edition-1"));
    assert_has(&rendered, "Group reporting edition edition-1");
    assert_has(&rendered, "2026-01-01 to 2026-12-31");
    assert_has(&rendered, "approved");
    assert_has(&rendered, "co-1");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
    assert_lacks(&rendered, "Nothing was loaded");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    for id in ["edition-404", "gone"] {
        let rendered = render(group_edition_record_root, props(Fake::sample(), id));
        assert_has(&rendered, "Group reporting edition not found");
        assert_lacks(&rendered, "Group reporting edition detail is not available");
        assert_lacks(&rendered, "Nothing was loaded");
        assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    }
    let rendered = render(
        group_edition_section_root,
        section_props(Fake::sample(), "edition-404", Some("overview")),
    );
    assert_has(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
    let rendered = render(
        group_edition_pane_section_root,
        section_props(Fake::sample(), "edition-404", Some("overview")),
    );
    assert_has(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Group reporting edition detail is not available");
}

#[test]
fn group_edition_bad_section_precedes_denied_and_failure() {
    let denied = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    for section in [Some("history"), Some("lines"), Some("")] {
        let mut fake = Fake::sample();
        fake.access = denied.clone();
        let rendered = render(
            group_edition_section_root,
            section_props(fake, "edition-1", section),
        );
        assert_has(&rendered, "Group reporting edition not found");
        assert_lacks(&rendered, "Your role cannot view group reporting editions.");
        assert_lacks(&rendered, "Group reporting edition edition-1");
        assert_lacks(&rendered, "2026-01-01 to 2026-12-31");
        assert_lacks(&rendered, "approved");
        assert_lacks(&rendered, "co-1");
        assert_lacks(&rendered, "Nothing was loaded");
        let mut fake = Fake::sample();
        fake.access = denied.clone();
        let rendered = render(
            group_edition_pane_section_root,
            section_props(fake, "edition-1", section),
        );
        assert_has(&rendered, "Group reporting edition not found");
        assert_lacks(&rendered, "Your role cannot view group reporting editions.");
        assert_lacks(&rendered, "Group reporting edition edition-1");
        assert_lacks(&rendered, "Nothing was loaded");
    }
    let rendered = render(
        group_edition_section_root,
        section_props(
            Fake::failing(FinanceError::Unauthorized),
            "edition-1",
            Some("history"),
        ),
    );
    assert_has(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "session has expired");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(
        group_edition_section_root,
        section_props(Fake::sample(), " edition-1 ", Some("overview")),
    );
    assert_has(&rendered, "Group reporting edition edition-1");
    assert_has(&rendered, "2026-01-01 to 2026-12-31");
    assert_has(&rendered, "co-1");
    assert_lacks(&rendered, "Group reporting edition not found");
    let rendered = render(
        group_edition_record_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Group editions denied for this role".to_owned(),
            )),
            "edition-1",
        ),
    );
    assert_has(&rendered, "Group editions denied for this role");
    assert_lacks(&rendered, "Group reporting edition edition-1");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Your role cannot view group reporting editions.");
    assert_lacks(&rendered, "Nothing was loaded");
    let rendered = render(
        group_edition_record_root,
        props(
            Fake::failing(FinanceError::Unavailable(
                "Group edition detail unavailable".to_owned(),
            )),
            "edition-1",
        ),
    );
    assert_has(&rendered, "Group edition detail unavailable");
    assert_lacks(&rendered, "Group reporting edition edition-1");
    assert_lacks(&rendered, "Group reporting edition not found");
    assert_lacks(&rendered, "Nothing was loaded");
}

#[test]
fn today_renders_attention_rows_and_total() {
    let rendered = render(today_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance today");
    assert_has(
        &rendered,
        "Decisions and exceptions blocking posting or period close",
    );
    assert_has(&rendered, "Needs attention 5");
    assert_has(&rendered, "Overdue receivables");
    assert_has(&rendered, "2 100.00 THB");
    assert_has(&rendered, "Documents to review");
    assert_has(&rendered, "3 Open records");
    assert_has(&rendered, "Invoice-to-bank workflow");
    assert_has(&rendered, "Let AI prepare; let people decide");
}

#[test]
fn today_empty_attention_shows_empty_state() {
    let rendered = render(today_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No pending Finance actions");
    assert_lacks(&rendered, "Overdue receivables");
}

#[test]
fn today_forbidden_shows_server_message() {
    let rendered = render(
        today_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Today is denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Today is denied for this role");
    assert_lacks(&rendered, "Needs attention");
}

fn today_tab_id() -> String {
    format!(
        "fx-fin-tab-{}",
        FinanceTab::ALL
            .iter()
            .position(|tab| *tab == FinanceTab::Today)
            .expect("today tab")
    )
}

#[test]
fn today_open_button_navigates_to_invoices() {
    let today_tab = today_tab_id();
    let mut fake = Fake::sample();
    fake.invoices[0].state = "posted".to_owned();
    let (legs, _tree) = render_with_clicks(
        app_root,
        props(fake, ""),
        &[ClickStep::ById(&today_tab), ClickStep::Button("Open")],
    );
    assert_has(&legs[1], "Overdue receivables");
    assert!(legs[1].texts.iter().any(|text| text == "Open"));
    assert_has(&legs[2], "Showing open invoices (posted or partially paid)");
    assert_has(&legs[2], "INV-901");
    assert_lacks(&legs[2], "INV-902");
    assert_lacks(&legs[2], "Overdue receivables");
}

#[test]
fn today_unmappable_href_suppresses_open_button() {
    let mut fake = Fake::sample();
    fake.today
        .as_mut()
        .expect("today")
        .attention[1]
        .href = "expenses".to_owned();
    let today_tab = today_tab_id();
    let (legs, tree) = render_with_clicks(
        app_root,
        props(fake, ""),
        &[ClickStep::ById(&today_tab)],
    );
    assert_has(&legs[1], "Documents to review");
    assert_eq!(tree.button_count("Open"), 1);
    let rendered = render(today_root, props(Fake::sample(), ""));
    assert!(rendered.texts.iter().all(|text| text != "Open"));
}

#[test]
fn today_denied_suppresses_open_button() {
    let today_tab = today_tab_id();
    let (legs, tree) = render_with_clicks(
        app_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Today is denied for this role".to_owned(),
            )),
            "",
        ),
        &[ClickStep::ById(&today_tab)],
    );
    assert_has(&legs[1], "Today is denied for this role");
    assert_lacks(&legs[1], "Overdue receivables");
    assert_eq!(tree.button_count("Open"), 0);
}

#[test]
fn today_draft_open_filters_invoices_and_denied_clears_rows() {
    let today_tab = today_tab_id();
    let (legs, tree) = render_with_clicks(
        app_root,
        props(Fake::sample(), ""),
        &[
            ClickStep::ById(&today_tab),
            ClickStep::ButtonAt("Open", 1),
        ],
    );
    assert_has(&legs[1], "Documents to review");
    assert_eq!(tree.button_count("Open"), 0);
    assert_has(&legs[2], "Showing draft invoices filtered from Today.");
    assert_has(&legs[2], "INV-902");
    assert_lacks(&legs[2], "INV-901");
    assert_lacks(&legs[2], "Overdue receivables");
    assert_lacks(&legs[2], "Documents to review");
    let rendered = render(
        invoice_list_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Invoices are denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Invoices are denied for this role");
    assert_lacks(&rendered, "INV-901");
    assert_lacks(&rendered, "INV-902");
    assert_lacks(&rendered, "Showing draft invoices filtered from Today.");
}

#[test]
fn accounts_render_rows() {
    let rendered = render(accounts_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Chart of accounts");
    assert_has(&rendered, "1000 · Cash");
    assert_has(&rendered, "4000 · Sales");
    assert_has(&rendered, "active");
    assert_lacks(&rendered, "No accounts in this ledger");
}

#[test]
fn accounts_empty_shows_empty_state() {
    let mut fake = Fake::sample();
    fake.accounts.clear();
    let rendered = render(accounts_root, props(fake, ""));
    assert_has(&rendered, "No accounts in this ledger");
    assert_lacks(&rendered, "1000 · Cash");
}

#[test]
fn accounts_forbidden_shows_server_message() {
    let rendered = render(
        accounts_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Accounts are denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Accounts are denied for this role");
    assert_lacks(&rendered, "1000 · Cash");
}

#[test]
fn setup_renders_tiles() {
    let rendered = render(setup_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Setup areas");
    assert_has(&rendered, "Charts");
    assert_has(&rendered, "Book rules");
    assert_has(&rendered, "Accounting profiles");
    assert_has(&rendered, "Periods");
}

#[test]
fn setup_checklist_allowed_and_wrong_tenant_rejected() {
    let rendered = render(setup_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "Getting-started checklist");
    assert_has(&rendered, "2/4");
    assert_has(&rendered, "Setup still required");
    assert_has(&rendered, "✓ Chart of accounts");
    assert_has(&rendered, "Main chart · THB");
    assert_has(&rendered, "· Book rules");
    assert_has(&rendered, "No book rules yet — define secondary-book rules under Books.");
    assert_has(&rendered, "· Accounting profiles");
    assert_has(&rendered, "No accounting profile yet — set the fiscal year under Accounting profiles.");
    assert_has(&rendered, "✓ Periods");
    assert_has(&rendered, "1 periods configured");
    assert_lacks(&rendered, "Ready to test the workflow");
    let mut other = Fake::sample();
    other.charts.clear();
    if let Some(page) = &mut other.period_page {
        page.items.clear();
    }
    let rendered = render(
        setup_root,
        RootProps {
            port: Port(Arc::new(other)),
            holding_slug: "northstar".to_owned(),
            id: String::new(),
        },
    );
    assert_has(&rendered, "Finance · northstar");
    assert_has(&rendered, "Getting-started checklist");
    assert_has(&rendered, "0/4");
    assert_has(&rendered, "Setup still required");
    assert_has(&rendered, "· Chart of accounts");
    assert_has(&rendered, "No chart of accounts yet — create ledgers and accounts under Books.");
    assert_has(&rendered, "· Periods");
    assert_has(&rendered, "No periods yet — open the first period under Periods.");
    assert_lacks(&rendered, "Main chart");
    assert_lacks(&rendered, "1 periods configured");
    assert_lacks(&rendered, "Ready to test the workflow");
    let rendered = render(
        setup_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Setup denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Getting-started checklist");
    assert_lacks(&rendered, "0/4");
    assert_has(&rendered, "Setup denied for this role");
    assert_lacks(&rendered, "Main chart");
    assert_lacks(&rendered, "1 periods configured");
    assert_lacks(&rendered, "Ready to test the workflow");
}

#[test]
fn setup_denied_access_hides_readiness_and_checklist() {
    let mut fake = Fake::sample();
    fake.access = Access {
        read: false,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(setup_root, props(fake, ""));
    assert_has(&rendered, "Your role cannot view finance setup.");
    assert_has(&rendered, "Getting-started checklist");
    assert_lacks(&rendered, "Setup still required");
    assert_lacks(&rendered, "Ready to test the workflow");
    assert_lacks(&rendered, "Main chart · THB");
    assert_lacks(&rendered, "✓ Chart of accounts");
    assert_lacks(&rendered, "✓ Periods");
    assert_lacks(&rendered, "No book rules yet");
    assert_lacks(&rendered, "1 periods configured");
}

#[test]
fn setup_starter_form_writer_sees_reader_does_not() {
    let mut writer = Fake::sample();
    writer.charts.clear();
    let rendered = render(setup_root, props(writer, ""));
    assert_has(&rendered, "Start with a Thai service ledger");
    assert_has(&rendered, "Ledger name");
    assert_has(&rendered, "First accounting month");
    assert_has(&rendered, "Setup reason");
    assert_has(&rendered, "Prepare starter ledger");
    assert_lacks(
        &rendered,
        "Starter ledger creation is not available on this connection yet.",
    );
    let mut reader = Fake::sample();
    reader.charts.clear();
    reader.access = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    let rendered = render(setup_root, props(reader, ""));
    assert_lacks(&rendered, "Start with a Thai service ledger");
    assert_lacks(&rendered, "Ledger name");
    assert_lacks(&rendered, "Prepare starter ledger");
    let holder = Fake::sample();
    let rendered = render(setup_root, props(holder, ""));
    assert_lacks(&rendered, "Start with a Thai service ledger");
    assert_lacks(&rendered, "Ledger name");
}

#[test]
fn sales_new_renders_create_form() {
    let rendered = render(sales_new_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Invoice completed services");
    assert_has(&rendered, "Customer");
    assert_lacks(&rendered, "sales defaults are not available");
}

#[test]
fn sales_new_forbidden_shows_server_message() {
    let rendered = render(
        sales_new_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Sales defaults denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Sales defaults denied for this role");
    assert_lacks(&rendered, "Customer");
}

#[test]
fn sales_list_renders_rows_metrics_and_permission_gate() {
    let rendered = render(sales_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Sales & collections");
    assert_has(&rendered, "2 invoices on this page");
    assert_has(&rendered, "Search customer or document number");
    assert_has(&rendered, "All statuses");
    assert_has(&rendered, "All documents");
    assert_has(&rendered, "Awaiting payment & overdue");
    assert_has(&rendered, "THB awaiting 500.00 THB · overdue 125.00 THB");
    assert_has(&rendered, "THB received 1,864.00 THB");
    assert_has(
        &rendered,
        "INV-901 | Acme Co | 2026-01-10 | paid | total 1,864.00 THB | outstanding 0.00 THB",
    );
    assert_has(
        &rendered,
        "INV-902 | Northstar | 2026-01-12 | draft | total 50.00 THB | outstanding 50.00 THB",
    );
    assert_lacks(&rendered, "No invoices match these filters.");
    assert_lacks(
        &rendered,
        "A Commerce read assignment is required to view quotations and sales orders.",
    );
    let rendered = render(sales_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Sales & collections");
    assert_has(&rendered, "0 invoices on this page");
    assert_has(&rendered, "No invoices match these filters.");
    assert_lacks(&rendered, "INV-901 |");
    assert_lacks(&rendered, "THB awaiting");
    let mut fake = Fake::sample();
    if let Some(list) = &mut fake.sales_list {
        list.permission_required = Some("commerce.read".to_owned());
    }
    let rendered = render(sales_root, props(fake, ""));
    assert_has(
        &rendered,
        "A Commerce read assignment is required to view quotations and sales orders.",
    );
    assert_lacks(&rendered, "INV-901 |");
    assert_lacks(&rendered, "2 invoices on this page");
    assert_lacks(&rendered, "Awaiting payment & overdue");
    assert_lacks(&rendered, "THB awaiting");
    let rendered = render(
        sales_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Sales list denied for this role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Sales list denied for this role");
    assert_lacks(&rendered, "INV-901 |");
    assert_lacks(&rendered, "2 invoices on this page");
    assert_lacks(&rendered, "Sales invoices");
    let rendered = render(
        sales_root,
        props(
            Fake::failing(FinanceError::Unavailable(
                "Sales list unavailable on this connection".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Sales list unavailable on this connection");
    assert_lacks(&rendered, "INV-901 |");
    assert_lacks(&rendered, "No invoices match these filters.");
}

#[test]
fn sales_settings_renders_prepare_form() {
    let rendered = render(sales_settings_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Configure sales accounts");
    assert_has(&rendered, "Defaults editions");
}

fn viewer_access() -> Access {
    Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    }
}

fn viewer_fake() -> Fake {
    let viewer = viewer_access();
    let mut fake = Fake::sample();
    fake.access = viewer.clone();
    if let Some(detail) = &mut fake.invoice_detail {
        detail.access = viewer.clone();
        detail.invoice.state = "draft".to_owned();
        detail.version = 2;
    }
    if let Some(detail) = &mut fake.journal_detail {
        detail.access = viewer.clone();
        detail.journal.state = "draft".to_owned();
    }
    if let Some(detail) = &mut fake.refund_detail {
        detail.access = viewer.clone();
    }
    if let Some(detail) = &mut fake.payment_detail {
        detail.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.books {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.profiles {
        workspace.access = viewer.clone();
    }
    if let Some(page) = &mut fake.period_page {
        page.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.sales_defaults {
        workspace.access = viewer.clone();
    }
    if let Some(page) = &mut fake.due_page {
        page.access = viewer.clone();
    }
    if let Some(page) = &mut fake.adjustment_page {
        page.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.accruals {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.engines {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.asset_policies {
        workspace.access = viewer.clone();
    }
    if let Some(page) = &mut fake.fixed_page {
        page.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.instruments {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.tax {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.years {
        workspace.access = viewer.clone();
    }
    if let Some(workspace) = &mut fake.bank_automation {
        workspace.access = viewer.clone();
    }
    fake
}

#[test]
fn viewer_journal_create_hides_form_shows_note() {
    let rendered = render(journal_create_root, props(viewer_fake(), ""));
    assert_has(&rendered, "cannot create them");
    assert_lacks(&rendered, "Prepare journal");
}

#[test]
fn viewer_invoice_record_hides_void_shows_note() {
    let rendered = render(invoice_record_root, props(viewer_fake(), "inv1"));
    assert_has(&rendered, "cannot void it");
    assert_lacks(&rendered, "Void invoice");
}

fn denied_invoice_fake(write: bool) -> Fake {
    let mut fake = Fake::sample();
    if let Some(detail) = &mut fake.invoice_detail {
        detail.access = Access {
            read: false,
            write,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        };
        detail.invoice.number = "INV-PRIVATE-9".to_owned();
        detail.invoice.counterparty = "Private Party".to_owned();
        detail.invoice.total_minor = 999_900;
        detail.invoice.state = "draft".to_owned();
        detail.version = 2;
    }
    fake
}

#[test]
fn invoice_record_denied_read_hides_detail_and_void() {
    let mut allowed = denied_invoice_fake(true);
    if let Some(detail) = &mut allowed.invoice_detail {
        detail.access.read = true;
    }
    let rendered = render(invoice_record_root, props(allowed, "inv1"));
    assert_has(&rendered, "INV-PRIVATE-9");
    assert_has(&rendered, "Void invoice");
    for write in [false, true] {
        let rendered = render(invoice_record_root, props(denied_invoice_fake(write), "inv1"));
        assert_has(&rendered, "Your role cannot view this invoice.");
        assert_lacks(&rendered, "INV-PRIVATE-9");
        assert_lacks(&rendered, "Private Party");
        assert_lacks(&rendered, "9,999.00 THB");
        assert_lacks(&rendered, "Counterparty");
        assert_lacks(&rendered, "Void invoice");
        assert_lacks(&rendered, "Void this invoice");
        assert_lacks(&rendered, "cannot void it");
    }
}

#[test]
fn invoice_list_denied_read_hides_detail_and_void() {
    let (legs, tree) = render_with_clicks(
        invoice_list_root,
        props(denied_invoice_fake(true), ""),
        &[ClickStep::Button("INV-901Acme Co · paid1,864.00 THB")],
    );
    assert_has(&legs[0], "INV-901");
    assert_has(&legs[1], "Your role cannot view this invoice.");
    assert_lacks(&legs[1], "INV-PRIVATE-9");
    assert_lacks(&legs[1], "Private Party");
    assert_lacks(&legs[1], "9,999.00 THB");
    assert_lacks(&legs[1], "Counterparty");
    assert_lacks(&legs[1], "Void invoice");
    assert_lacks(&legs[1], "Void this invoice");
    assert_lacks(&legs[1], "cannot void it");
    assert_eq!(tree.button_count("Void invoice"), 0);
}

#[test]
fn viewer_journal_record_hides_post_reverse_correct() {
    let rendered = render(journal_record_root, props(viewer_fake(), "j1"));
    assert_has(&rendered, "cannot post it");
    assert_lacks(&rendered, "Post journal");
    assert_lacks(&rendered, "Prepare reversal");
    assert_lacks(&rendered, "Prepare correction");
}

#[test]
fn viewer_bank_hides_match_until_pick() {
    let (legs, tree) = render_with_clicks(bank_root, props(viewer_fake(), ""), &[]);
    assert_has(&legs[0], "EXT-901");
    assert_lacks(&legs[0], "Match bank row");
    assert_eq!(tree.button_count("Prepare match"), 0);
    assert_eq!(tree.button_count("Prepare match group"), 0);
}

fn denied_bank_automation_fake(read: bool) -> Fake {
    let mut fake = Fake::sample();
    let access = Access {
        read,
        write: true,
        approve: true,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    if let Some(workspace) = &mut fake.bank_automation {
        workspace.access = access;
        workspace.mappings[0].name = "Private Map".to_owned();
        workspace.rows[0].external_id = "EXT-PRIVATE-9".to_owned();
        workspace.groups[0].id = "grp-private-9".to_owned();
    }
    fake
}

#[test]
fn bank_automation_denied_read_hides_workspace_and_group() {
    let (legs, tree) = render_with_clicks(
        bank_root,
        props(denied_bank_automation_fake(false), ""),
        &[],
    );
    assert_has(&legs[0], "Your role cannot view bank match data.");
    let settled = tree.text_of(0);
    assert!(settled.contains("Your role cannot view bank match data."));
    assert!(!settled.contains("CSV mappings and match review"));
    assert!(!settled.contains("EXT-PRIVATE-9"));
    assert!(!settled.contains("Private Map"));
    assert!(!settled.contains("grp-private-9"));
    assert!(!settled.contains("Save CSV mapping"));
    assert!(!settled.contains("Prepare match group"));
    assert_eq!(tree.button_count("Prepare match group"), 0);
    let (_legs, tree) = render_with_clicks(
        bank_root,
        props(denied_bank_automation_fake(true), ""),
        &[],
    );
    let settled = tree.text_of(0);
    assert!(settled.contains("CSV mappings and match review"));
    assert!(settled.contains("EXT-PRIVATE-9"));
    assert!(settled.contains("Private Map"));
    assert!(settled.contains("grp-private-9"));
    assert!(!settled.contains("Your role cannot view bank match data."));
}

#[test]
fn bank_match_propose_unavailable_shows_outcome_unknown() {
    let steps = [
        DriveStep::Button("bank movement | 2026-12-18 | EXT-901 | Customer receipt | -500.00 THB"),
        DriveStep::Button("cash line | 2026-12-18 | Opening cash | net 750.00 THB | journal JV-901"),
        DriveStep::Input("fin-bank-match-reason", "Exact amount and date evidence"),
        DriveStep::Button("Prepare match group"),
        DriveStep::Button("Confirm proposal"),
    ];
    let (legs, _tree) = drive_steps(bank_root, props(Fake::sample(), ""), &steps, &mut |_, _| {});
    assert_has(
        &legs[4],
        "Prepared match of 1 bank movement(s) to 1 cash line(s)",
    );
    assert_lacks(&legs[4], "Outcome unknown for key");
    assert_has(&legs[5], "bank match proposal is not available on this connection");
    assert_has(&legs[5], "Outcome unknown for key");
    assert_has(&legs[5], "re-read the workspace before resubmitting");
}

#[test]
fn bank_match_decide_unavailable_shows_outcome_unknown() {
    let steps = [
        DriveStep::Button("grp-901 · THB · proposed · v1 · proposed by user-2"),
        DriveStep::Input(
            "fin-bank-match-decide-reason",
            "Reviewed exact amount evidence",
        ),
        DriveStep::Button("Prepare review"),
        DriveStep::Button("Confirm review"),
    ];
    let (legs, _tree) = drive_steps(bank_root, props(Fake::sample(), ""), &steps, &mut |_, _| {});
    assert_has(&legs[3], "Prepared confirm for group grp-901 at version 1");
    assert_lacks(&legs[3], "Outcome unknown for key");
    assert_has(&legs[4], "bank match decision is not available on this connection");
    assert_has(&legs[4], "Outcome unknown for key");
    assert_has(&legs[4], "re-read the workspace before resubmitting");
}

#[test]
fn viewer_refund_record_hides_approve() {
    let rendered = render(refund_record_root, props(viewer_fake(), "ref1"));
    assert_has(&rendered, "cannot approve it");
    assert_lacks(&rendered, "Prepare approval");
}

#[test]
fn viewer_payment_record_hides_decision() {
    let rendered = render(payment_record_root, props(viewer_fake(), "pay1"));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "cannot approve it");
    assert_lacks(&rendered, "Prepare approval");
    assert_lacks(&rendered, "Prepare release");
}

#[test]
fn viewer_journal_post_shows_form_for_writer() {
    let mut writer = Fake::sample();
    if let Some(detail) = &mut writer.journal_detail {
        detail.journal.state = "draft".to_owned();
    }
    let rendered = render(journal_record_root, props(writer, "j1"));
    assert_has(&rendered, "Post journal");
    assert_lacks(&rendered, "cannot post it");
    assert_lacks(&rendered, "Refresh periods");
}

#[test]
fn writer_journal_post_blocked_when_period_closed() {
    let mut writer = Fake::sample();
    if let Some(detail) = &mut writer.journal_detail {
        detail.journal.state = "draft".to_owned();
    }
    if let Some(page) = &mut writer.period_page {
        for period in &mut page.items {
            period.state = "closed".to_owned();
        }
    }
    let rendered = render(journal_record_root, props(writer, "j1"));
    assert_has(&rendered, "covered by a closed or closing period");
    assert_has(&rendered, "Refresh periods");
    assert_has(&rendered, "Post journal");
}

#[test]
fn viewer_books_hides_prepare_and_dimension() {
    let rendered = render(books_root, props(viewer_fake(), ""));
    assert_has(&rendered, "cannot create a book rule");
    assert_has(&rendered, "cannot create a dimension");
    assert_lacks(&rendered, "Prepare book rule");
    assert_lacks(&rendered, "Prepare dimension");
    let rendered = render(books_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare book rule");
    assert_has(&rendered, "Prepare dimension");
}

#[test]
fn viewer_profiles_hides_prepare() {
    let rendered = render(profiles_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view accounting profiles but cannot prepare");
    assert_lacks(&rendered, "Prepare profile");
    let rendered = render(profiles_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare profile");
}

fn approved_profiles_fake() -> Fake {
    let mut fake = Fake::sample();
    fake.profiles = Some(AccountingProfileWorkspace {
        profiles: vec![AccountingProfile {
            id: "profile-1".to_owned(),
            statutory_chart_id: "chart1".to_owned(),
            chart_name: "Main chart".to_owned(),
            base_currency: "THB".to_owned(),
            standard: "TFRS for NPAEs".to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            eligibility_evidence: "Thai NPAEs eligibility confirmed".to_owned(),
            policy_evidence: "Company accounting policies approved.".to_owned(),
            tax_basis: "current_tax".to_owned(),
            inventory_policy: "moving_average".to_owned(),
            depreciation_policy: "straight_line".to_owned(),
            status: "approved".to_owned(),
            version: 2,
            prepared_by: "user-1".to_owned(),
            reviewed_by: None,
            review_reason: None,
        }],
        charts: vec![ChartRef {
            id: "chart1".to_owned(),
            name: "Main chart".to_owned(),
            base_currency: "THB".to_owned(),
            status: "active".to_owned(),
        }],
        access: full_access(),
        current_user_id: Some("user-2".to_owned()),
    });
    fake
}

#[test]
fn approved_profile_hides_prepare_on_profiles_and_setup() {
    let rendered = render(profiles_root, props(approved_profiles_fake(), ""));
    assert_has(&rendered, "1 approved");
    assert_lacks(&rendered, "Prepare profile");
    assert_lacks(&rendered, "New accounting profile");
    let rendered = render(setup_root, props(approved_profiles_fake(), ""));
    assert_has(
        &rendered,
        "Statutory chart and Company accounting policy. A different reviewer approves the evidence.",
    );
    assert_has(&rendered, "1 approved");
    assert_has(&rendered, "Main chart (THB)");
    assert_has(&rendered, "This accounting profile is already approved.");
    assert_lacks(&rendered, "Prepare profile");
}

#[test]
fn viewer_periods_hides_create() {
    let rendered = render(periods_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view periods but cannot create one");
    assert_lacks(&rendered, "Prepare period");
    let rendered = render(periods_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare period");
}

#[test]
fn viewer_due_hides_schedule() {
    let rendered = render(due_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view due drafts but cannot schedule");
    assert_lacks(&rendered, "Prepare due draft");
    let rendered = render(due_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare due draft");
}

#[test]
fn viewer_adjustments_hides_prepare() {
    let rendered = render(adjustments_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view book adjustments but cannot prepare");
    assert_lacks(&rendered, "Prepare book adjustment");
    let rendered = render(adjustments_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare book adjustment");
}

#[test]
fn viewer_accruals_hides_create() {
    let rendered = render(accruals_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view accrual schedules but cannot prepare");
    assert_lacks(&rendered, "Prepare schedule");
    let rendered = render(accruals_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare schedule");
}

#[test]
fn viewer_engines_hides_calc_prepare_but_embeds_accruals() {
    let rendered = render(engines_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view calculation runs but cannot prepare one");
    assert_lacks(&rendered, "Prepare calculation");
    assert_has(&rendered, "Recurring accrual schedules");
    assert_has(&rendered, "view accrual schedules but cannot prepare");
    let rendered = render(engines_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare a calculation run");
    assert_has(&rendered, "Prepare calculation");
    assert_has(&rendered, "Opening cash");
    assert_has(&rendered, "Recurring accrual schedules");
    assert_has(&rendered, "No recurring accrual schedules.");
    assert_has(&rendered, "Prepare schedule");
    assert_has(&rendered, "Calculation runs");
}

#[test]
fn viewer_asset_policies_hides_prepare() {
    let rendered = render(asset_policies_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view asset policies but cannot prepare");
    assert_lacks(&rendered, "Prepare policy");
    let rendered = render(asset_policies_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare policy");
}

#[test]
fn viewer_fixed_assets_hides_create() {
    let rendered = render(fixed_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view fixed assets but cannot prepare or change");
    assert_lacks(&rendered, "Prepare asset");
    let rendered = render(fixed_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare asset");
}

#[test]
fn fixed_assets_forbidden_hides_record() {
    let mut allowed = Fake::sample();
    allowed.fixed_page = Some(FixedAssetPage {
        items: vec![FixedAsset {
            id: "asset-901".to_owned(),
            asset_number: "FA-901".to_owned(),
            name: "Delivery van".to_owned(),
            account_id: "acct-cash".to_owned(),
            depreciation_account_id: None,
            depreciation_expense_account_id: None,
            currency: "THB".to_owned(),
            cost_minor: 12_500_000,
            residual_minor: 0,
            useful_life_months: 60,
            in_service_date: "2026-01-15".to_owned(),
            accumulated_depreciation_minor: 0,
            activation_journal_id: None,
            status: "in_service".to_owned(),
            created_by: Some("user-1".to_owned()),
            version: 2,
        }],
        access: full_access(),
    });
    let rendered = render(fixed_root, props(allowed, ""));
    assert_has(&rendered, "FA-901");
    assert_has(&rendered, "Delivery van");
    assert_has(&rendered, "1 fixed assets");
    let rendered = render(
        fixed_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Fixed assets are denied for this holding".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Fixed assets are denied for this holding");
    assert_lacks(&rendered, "FA-901");
    assert_lacks(&rendered, "Delivery van");
    assert_lacks(&rendered, "125,000.00 THB");
    assert_lacks(&rendered, "Prepare asset");
}

#[test]
fn viewer_instruments_hides_prepare() {
    let rendered = render(instruments_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view financed instruments but cannot prepare them");
    assert_lacks(&rendered, "Prepare instrument");
    assert_lacks(&rendered, "Prepare amendment");
    let rendered = render(instruments_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare instrument");
}

#[test]
fn viewer_tax_hides_prepare() {
    let rendered = render(tax_root, props(viewer_fake(), ""));
    assert_has(&rendered, "view the VAT register but cannot prepare tax facts");
    assert_lacks(&rendered, "Prepare entry");
    assert_lacks(&rendered, "Prepare workpaper package");
    let rendered = render(tax_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare entry");
    assert_has(&rendered, "Prepare workpaper package");
}

#[test]
fn viewer_sales_settings_hides_prepare_form() {
    let rendered = render(sales_settings_root, props(viewer_fake(), ""));
    assert_has(&rendered, "cannot prepare sales defaults");
    assert_lacks(&rendered, "Prepare for independent review");
    let rendered = render(sales_settings_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prepare for independent review");
}

#[test]
fn viewer_year_hides_prepare_after_chart_pick() {
    let rendered = render_with_change(year_root, props(viewer_fake(), ""), "fin-year-chart", "chart1");
    assert_has(&rendered, "view fiscal closings but cannot prepare one");
    assert_lacks(&rendered, "Prepare closing");
    let rendered = render_with_change(year_root, props(Fake::sample(), ""), "fin-year-chart", "chart1");
    assert_has(&rendered, "Prepare closing");
    assert_lacks(&rendered, "view fiscal closings but cannot prepare one");
}

#[test]
fn refund_record_forbidden_hides_beneficiary_and_approval() {
    let rendered = render(
        refund_record_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Refund record is denied for this role".to_owned(),
            )),
            "ref1",
        ),
    );
    assert_has(&rendered, "Refund record is denied for this role");
    assert_lacks(&rendered, "RF-901");
    assert_lacks(&rendered, "Niran");
    assert_lacks(&rendered, "123-4");
    assert_lacks(&rendered, "KBANK 123");
    assert_lacks(&rendered, "Prepare approval");
    let rendered = render(refund_record_root, props(Fake::sample(), "ref1"));
    assert_has(&rendered, "Prepare approval");
    assert_lacks(&rendered, "Refund record is denied for this role");
}

#[test]
fn payment_record_forbidden_hides_bank_and_approval() {
    let rendered = render(
        payment_record_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Payment record is denied for this role".to_owned(),
            )),
            "pay1",
        ),
    );
    assert_has(&rendered, "Payment record is denied for this role");
    assert_lacks(&rendered, "PAY-901");
    assert_lacks(&rendered, "KBANK 123");
    assert_lacks(&rendered, "u-creator");
    assert_lacks(&rendered, "Prepare approval");
    assert_lacks(&rendered, "Prepare release");
    let rendered = render(payment_record_root, props(Fake::sample(), "pay1"));
    assert_has(&rendered, "Prepare approval");
    assert_lacks(&rendered, "Payment record is denied for this role");
}

fn journal_fill_steps() -> [DriveStep<'static>; 6] {
    [
        DriveStep::Change("fin-period", "period1"),
        DriveStep::Input("fin-entry-date", "2026-01-15"),
        DriveStep::Change("fin-line-account-0", "acct-cash"),
        DriveStep::Input("fin-line-debit-0", "100.00"),
        DriveStep::Change("fin-line-account-1", "acct-sales"),
        DriveStep::Input("fin-line-credit-1", "100.00"),
    ]
}

#[test]
fn journal_create_pending_resubmit_and_unknown_retry_reuse_one_key() {
    let fake = Fake::sample();
    let keys = fake.create_keys.clone();
    let gate = fake.create_gate.clone();
    let mut steps = Vec::new();
    steps.extend(journal_fill_steps());
    steps.push(DriveStep::Enter("fin-line-credit-1"));
    steps.push(DriveStep::Enter("fin-line-credit-1"));
    steps.push(DriveStep::Button("Create journal"));
    steps.push(DriveStep::Button("Creating…"));
    steps.push(DriveStep::Enter("fin-line-credit-1"));
    steps.push(DriveStep::Button("Try again"));
    let mut hook = |index: usize, tree: &Tree| match index {
        6 | 7 => {
            assert_eq!(
                tree.button_count("Create journal"),
                1,
                "Enter prepares exactly one draft"
            );
            assert!(
                keys.lock().expect("create keys").is_empty(),
                "Enter alone never creates"
            );
        }
        8 => {
            assert_eq!(tree.button_count("Creating…"), 1, "create is in flight");
            assert_eq!(keys.lock().expect("create keys").len(), 1);
        }
        9 => {
            assert_eq!(
                keys.lock().expect("create keys").len(),
                1,
                "second click while pending is ignored"
            );
        }
        10 => {
            assert_eq!(
                keys.lock().expect("create keys").len(),
                1,
                "Enter while pending is ignored"
            );
            gate.release();
        }
        _ => {}
    };
    let (legs, _tree) = drive_steps(
        journal_create_root,
        props(fake, ""),
        &steps,
        &mut hook,
    );
    assert_has(&legs[11], "Result unknown: this attempt may already have reached the server");
    assert_has(&legs[12], "Result unknown: this attempt may already have reached the server");
    let recorded = keys.lock().expect("create keys").clone();
    assert_eq!(recorded.len(), 2, "unknown retry resubmits once");
    assert_eq!(recorded[0], recorded[1], "retry reuses the held reference");
}

#[test]
fn journal_create_stale_prepared_draft_is_discarded_before_submit() {
    let fake = Fake::sample();
    let keys = fake.create_keys.clone();
    let gate = fake.create_gate.clone();
    let mut steps = Vec::new();
    steps.extend(journal_fill_steps());
    steps.push(DriveStep::Enter("fin-line-credit-1"));
    steps.push(DriveStep::Input("fin-memo", "Edited after prepare"));
    steps.push(DriveStep::Enter("fin-line-credit-1"));
    steps.push(DriveStep::Button("Create journal"));
    let mut hook = |index: usize, tree: &Tree| match index {
        6 => {
            assert_eq!(tree.button_count("Create journal"), 1);
            assert!(keys.lock().expect("create keys").is_empty());
        }
        7 => {
            assert_eq!(
                tree.button_count("Create journal"),
                0,
                "editing after prepare discards the stale draft"
            );
            assert_eq!(tree.button_count("Prepare journal"), 1);
            assert!(keys.lock().expect("create keys").is_empty());
        }
        8 => {
            assert_eq!(tree.button_count("Create journal"), 1);
            assert!(keys.lock().expect("create keys").is_empty());
        }
        9 => {
            assert_eq!(keys.lock().expect("create keys").len(), 1);
            gate.release();
        }
        _ => {}
    };
    let (legs, _tree) = drive_steps(
        journal_create_root,
        props(fake, ""),
        &steps,
        &mut hook,
    );
    assert_lacks(&legs[8], "Prepared journal");
    assert_has(&legs[10], "Result unknown: this attempt may already have reached the server");
    assert_eq!(keys.lock().expect("create keys").len(), 1);
}

#[test]
fn today_stale_session_error_never_presented_after_port_switch_and_retry_keeps_new_scope() {
    install_converter();
    let mut old_fake = Fake::sample();
    let old_gate = Arc::new(CreateGate::new());
    old_fake.today_gate = Some(old_gate.clone());
    old_fake.today_errors = Arc::new(std::sync::Mutex::new(vec![FinanceError::Unavailable(
        "OLD-SESSION-ERROR".to_owned(),
    )]));
    let old_calls = old_fake.today_calls.clone();
    let old_port: Arc<dyn FinancePort> = Arc::new(old_fake);
    let shared = Arc::new(std::sync::Mutex::new(RootProps {
        port: Port(old_port.clone()),
        holding_slug: "acme".to_owned(),
        id: String::new(),
    }));
    let mut new_fake = Fake::sample();
    new_fake.today_errors = Arc::new(std::sync::Mutex::new(vec![FinanceError::Unavailable(
        "NEW-SCOPE-FIRST-ERROR".to_owned(),
    )]));
    if let Some(today) = &mut new_fake.today {
        today.attention[0].label = "NEW-SCOPE-ITEM".to_owned();
    }
    let new_calls = new_fake.today_calls.clone();
    let mut dom = VirtualDom::new_with_props(
        switch_root,
        SwitchProps {
            current: shared.clone(),
        },
    );
    let mut tree = Tree::new();
    let mut leg = Rendered::default();
    let mutations = dom.rebuild_to_vec();
    collect(&mut leg, &mutations);
    tree.apply(mutations);
    leg.texts.extend(settle(&mut dom, &mut tree).texts);
    assert_has(&leg, "Finance · acme");
    assert_lacks(&leg, "OLD-SESSION-ERROR");
    assert_lacks(&leg, "NEW-SCOPE-FIRST-ERROR");
    assert_eq!(*old_calls.lock().expect("today calls"), 1);
    assert_eq!(*new_calls.lock().expect("today calls"), 0);
    *shared.lock().expect("switch props") = RootProps {
        port: Port(Arc::new(new_fake)),
        holding_slug: "northstar".to_owned(),
        id: String::new(),
    };
    dom.mark_all_dirty();
    let switched = settle(&mut dom, &mut tree);
    assert_has(&switched, "Finance · northstar");
    assert_has(&switched, "NEW-SCOPE-FIRST-ERROR");
    assert_lacks(&switched, "OLD-SESSION-ERROR");
    assert!(tree.text_of(0).contains("NEW-SCOPE-FIRST-ERROR"));
    assert!(!tree.text_of(0).contains("OLD-SESSION-ERROR"));
    assert_eq!(*old_calls.lock().expect("today calls"), 1);
    assert_eq!(*new_calls.lock().expect("today calls"), 1);
    old_gate.release();
    let released = settle(&mut dom, &mut tree);
    assert_lacks(&released, "OLD-SESSION-ERROR");
    assert!(!tree.text_of(0).contains("OLD-SESSION-ERROR"));
    assert!(tree.text_of(0).contains("NEW-SCOPE-FIRST-ERROR"));
    assert_eq!(*old_calls.lock().expect("today calls"), 1);
    assert_eq!(*new_calls.lock().expect("today calls"), 1);
    assert_eq!(tree.button_count("Try again"), 1);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, tree.button_id("Try again"));
    let retried = settle(&mut dom, &mut tree);
    assert_has(&retried, "NEW-SCOPE-ITEM");
    assert_lacks(&retried, "OLD-SESSION-ERROR");
    assert_lacks(&retried, "NEW-SCOPE-FIRST-ERROR");
    assert!(tree.text_of(0).contains("NEW-SCOPE-ITEM"));
    assert!(!tree.text_of(0).contains("OLD-SESSION-ERROR"));
    assert_eq!(*new_calls.lock().expect("today calls"), 2);
    assert_eq!(*old_calls.lock().expect("today calls"), 1);
    drop(old_port);
}

#[test]
fn hotel_accounts_screen_allow_deny_and_failure_hide_guest_data() {
    let rendered = render(hotels_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Loading…");
    assert_has(
        &rendered,
        "Hotel source reconciliation data is not available on this connection yet.",
    );
    assert_has(&rendered, "No accessible hotels.");
    assert_lacks(&rendered, "Your role cannot view hotel source reconciliation.");
    let mut fake = Fake::sample();
    fake.access = Access::none();
    let rendered = render(hotels_root, props(fake, ""));
    assert_has(
        &rendered,
        "Your role cannot view hotel source reconciliation.",
    );
    assert_lacks(
        &rendered,
        "Hotel source reconciliation data is not available on this connection yet.",
    );
    assert_lacks(&rendered, "No accessible hotels.");
    assert_lacks(&rendered, "PMS to general ledger");
    let rendered = render(
        hotels_root,
        props(Fake::failing(FinanceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(
        &rendered,
        "Your role cannot view hotel source reconciliation.",
    );
    assert_lacks(
        &rendered,
        "Hotel source reconciliation data is not available on this connection yet.",
    );
    assert_lacks(&rendered, "No accessible hotels.");
}

#[test]
fn hotel_accounts_index_renders_and_detail_path_is_rejected() {
    let rendered = render(
        hotel_accounts_root,
        HotelIndexProps { read: true, open: true },
    );
    assert_has(&rendered, "Accounts");
    assert_has(&rendered, "Hotel Accounts open in the accounting ledger.");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
    assert_lacks(
        &rendered,
        "Your role cannot view hotel source reconciliation.",
    );
    let rendered = render(
        hotel_accounts_root,
        HotelIndexProps {
            read: true,
            open: false,
        },
    );
    assert_has(
        &rendered,
        "No pages are available for your selected work role.",
    );
    assert_lacks(&rendered, "Open journals");
    assert_lacks(&rendered, "Hotel Accounts open in the accounting ledger.");
    let rendered = render(
        hotel_accounts_root,
        HotelIndexProps {
            read: false,
            open: true,
        },
    );
    assert_has(
        &rendered,
        "Your role cannot view hotel source reconciliation.",
    );
    assert_lacks(&rendered, "Open journals");
    assert_lacks(&rendered, "Hotel Accounts open in the accounting ledger.");
    assert_eq!(
        hotel_index("finance/accounting/hotels/accounts"),
        Some(HotelIndex::Accounts)
    );
    for path in [
        "finance/accounting/hotels/accounts/guest-1",
        "finance/accounting/hotels/accounts/extra",
        "/holdings/acme/finance/accounting/hotels/accounts",
    ] {
        assert_eq!(hotel_index(path), None, "{path}");
    }
}

#[test]
fn intercompany_section_gate_and_workspace_accessors_match_row_identity() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("overview")), Some("overview"));
    for section in [Some("history"), Some("lines"), Some("")] {
        assert_eq!(record_section(section), None, "{section:?}");
    }
    let workspace = GroupFinanceWorkspace {
        company_id: "co-1".to_owned(),
        runs: Vec::new(),
        eliminations: Vec::new(),
        accounts: Vec::new(),
        transactions: vec![IntercompanyTransaction {
            id: "ic-1".to_owned(),
            source_company_id: "co-1".to_owned(),
            target_company_id: "co-2".to_owned(),
            reference: "IC-2026-001".to_owned(),
            currency: "THB".to_owned(),
            amount_minor: 12_500,
            status: "unmatched".to_owned(),
            version: 1,
            source_journal_id: String::new(),
            target_journal_id: String::new(),
            created_by: "user-1".to_owned(),
            created_at: 1,
        }],
        entities: Vec::new(),
        available_companies: Vec::new(),
        status_counts: vec![("unmatched".to_owned(), 1)],
        access: full_access(),
        current_user_id: Some("user-1".to_owned()),
    };
    assert!(workspace.can_read());
    assert!(workspace.can_write());
    assert!(workspace.can_approve());
    assert!(workspace.can_pay());
    assert_eq!(workspace.status_count("unmatched"), 1);
    assert_eq!(workspace.status_count("settled"), 0);
    let row = &workspace.transactions[0];
    assert_eq!(row.id, "ic-1");
    assert_eq!(row.reference, "IC-2026-001");
    assert_eq!(row.source_company_id, "co-1");
    assert_eq!(row.target_company_id, "co-2");
    assert_eq!(row.status, "unmatched");
    assert_eq!(row.amount_minor, 12_500);
    let mut denied = workspace;
    denied.access = Access::none();
    assert!(!denied.can_read());
    assert!(!denied.can_write());
    assert!(!denied.can_approve());
    assert!(!denied.can_pay());
}
