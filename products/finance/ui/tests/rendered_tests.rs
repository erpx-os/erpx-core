use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_finance_product_ui::port::{
    AccrualWorkspace, Access, AccountRef, AccountingProfileWorkspace, AssetPolicyWorkspace,
    BankMatch, BankPage, BankTransaction, BookAdjustmentPage, BookWorkspace, ChartRef,
    DueDraftPage, FinanceError, FinancePort, FinancialReport, FixedAssetPage, Fut, InstrumentWorkspace,
    Invoice, InvoiceDetail, InvoicePage, Journal, JournalDetail, JournalLine, JournalPage, Payment,
    PaymentAllocation, PaymentCandidate, PaymentDetail, PaymentPage, PeriodPage, PeriodRef,
    Refund, RefundDetail, RefundInstruction, RefundPage, ReportBalanceSheet, ReportProfitAndLoss,
    SalesAccountRef, SalesChartRef, SalesDefaultsEdition, SalesDefaultsWorkspaceData, TaxWorkspace,
    StatementPackage, Today, TodayAmount, TodayAttention, TrialBalanceRow, YearClosingWorkspace,
};
use erpx_finance_product_ui::screens::{
    Accruals, AccountingProfiles, AssetPolicies, BankReconciliation, BookAdjustments, BookMappings,
    DueDrafts, FinanceApp, FinanceHome, FinanceTab, FixedAssets, Instruments, InvoiceList,
    InvoiceRecord, InvoiceRecordPane, InvoiceRecordPaneSection, InvoiceRecordSection, JournalCreate,
    JournalList, JournalRecord, JournalRecordPaneSection, JournalRecordSection, PaymentList,
    PaymentRecord, PaymentRecordPane, PaymentRecordPaneSection, PaymentRecordSection, Periods,
    Accounts, RefundList, RefundRecord, RefundRecordPaneSection, RefundRecordSection, Reports,
    SalesNew, SalesSettings, Setup, TaxRegister, Today as TodayScreen, YearClosings,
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

fn reports_root(props: RootProps) -> Element {
    Reports(props.port.0, props.holding_slug)
}

fn setup_root(props: RootProps) -> Element {
    Setup(props.port.0, props.holding_slug)
}

fn sales_new_root(props: RootProps) -> Element {
    SalesNew(props.port.0, props.holding_slug)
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

fn year_root(props: RootProps) -> Element {
    YearClosings(props.port.0, props.holding_slug)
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
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData { panic!("unsupported") }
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
                Mutation::CreateElement { .. } | Mutation::CreateText { .. } => {
                    let at = self.els.len();
                    self.els.push(TreeEl {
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
                Mutation::SetText { .. } => {}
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
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                debit_minor: 100_000,
                credit_minor: 0,
                balance_minor: 100_000,
            },
            TrialBalanceRow {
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
    due_page: Option<DueDraftPage>,
    adjustment_page: Option<BookAdjustmentPage>,
    accruals: Option<AccrualWorkspace>,
    asset_policies: Option<AssetPolicyWorkspace>,
    fixed_page: Option<FixedAssetPage>,
    instruments: Option<InstrumentWorkspace>,
    tax: Option<TaxWorkspace>,
    years: Option<YearClosingWorkspace>,
    statement_packages: Vec<StatementPackage>,
    today: Option<Today>,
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
            years: Some(YearClosingWorkspace {
                closings: Vec::new(),
                accounts: Vec::new(),
                access: full_access(),
                current_user_id: Some("user-1".to_owned()),
            }),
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
            today: Some(sample_today()),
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
        fake.bank.clear();
        fake.statement_packages.clear();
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
        Box::pin(async move {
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

#[test]
fn record_section_gates() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("")), Some("overview"));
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
}

#[test]
fn invoice_record_section_ok_shows_detail() {
    for section in [None, Some(""), Some("overview")] {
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
fn refund_record_section_bad_shows_not_found() {
    let rendered = render(
        refund_section_root,
        section_props(Fake::sample(), "ref1", Some("lines")),
    );
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
    let rendered = render(
        refund_pane_section_root,
        section_props(Fake::sample(), "ref1", Some("")),
    );
    assert_has(&rendered, "RF-901");
    assert_lacks(&rendered, "Refund not found");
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
    let rendered = render(bank_root, props(viewer_fake(), ""));
    assert_has(&rendered, "EXT-901");
    assert_lacks(&rendered, "Match bank row");
    assert_lacks(&rendered, "Prepare match");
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
