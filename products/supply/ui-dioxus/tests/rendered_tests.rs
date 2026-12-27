use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_client::{Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    Availability, AvailabilityPage, Bill, BillAccount, BillCaptureInput, BillCaptureReceipt,
    BillDecisionInput, BillDecisionReceipt, BillDetail, BillPage, CountProductOption, CountStockOption, CountWarehouseOption, Fut,
    HttpSupplyPort, LandedCost, LandedCostDetail, LandedCostEvent, LandedCostLine, LandedCostLot,
    Movement,
    MovementPage, Product, ProductPage, PromiseDetail, PromiseLine, PromiseOrder,
    PromiseReceipt, PurchaseOrder,
    PurchaseOrderPage, ReorderPage,
    ReorderPolicy,
    PromiseRecordInput, QualityCancellationCursor, QualityCancellationPage, QualityDecision,
    PostingAccount, PostingChart, PostingReceipt, PostingSetupInput, PostingSetupView,
    QualityAlertPage, QualityWorkspace,
    QualityCancelInput, QualityDetail, QualityHoldRow, QualityInspection, QualityMetric,
    QualityReceipt, Rfq, RfqActInput,
    RfqActReceipt, RfqCreateInput, RfqCurrentOffer,
    RfqDetail, RfqDetailLine, RfqPage, RfqReceipt, RfqSupplierOption, RfqSupplierOptions,
    StockCount, StockCountDecision, StockCountDetail, StockCountHistoryEntry, StockCountLine,
    StockCountLotLine, StockCountOptions, StockCountPage, StockCountPageQuery,
    StockCountSaveInput, StockCountSaveReceipt, StockCountSaveSeed, StockCountSaveSeedLine,
    StockRegister, StockRegisterCount, StockRegisterLot, StockRegisterTotals,
    StockCountTransitionInput, StockCountTransitionReceipt, SupplyError, SupplyPort, Transit,
    TransitActInput, TransitActReceipt, TransitDetail, TransitEvent, TransitLine, TransitLot,
    TransitPage, Transfer, TransferLotOption, TransferOptions, TransferPage, TransferSaveInput,
    TransferSaveReceipt, TransferStockOption, TransferTransitionInput,
    TransferTransitionReceipt, Warehouse, WarehousePage,
};
use erpx_supply_product_ui::screens::{
    BillList, BillRecord, BillRecordSection, InventoryQualityHome, LandedCostList,
    LandedCostRecord, LandedCostRecordSection, PostingSetupPage, QualityHoldList,
    MovementRecord, ProductList,
    ProductRecord,
    PurchaseOrderList, PurchasingHome, QualityHoldRecord,
    ReorderPolicyRecordSection, RfqList,
    RfqRecord, RfqRecordSection,
    StockCountList, StockCountRecord, StockCountRecordSection, StockMovementJourney,
    StockPositionRecordSection,
    StockRegisterList,
    SupplyHome, TransitList,
    TransitRecord, TransitRecordSection, TransferList, TransferRecord, WarehouseRecordSection,
};

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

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
    SupplyHome(props.port.0, props.holding_slug)
}

fn rfq_list_root(props: RootProps) -> Element {
    RfqList(props.port.0, props.holding_slug)
}

fn rfq_record_root(props: RootProps) -> Element {
    RfqRecord(props.port.0, props.holding_slug, props.id)
}

fn rfq_section_root(props: SectionProps) -> Element {
    RfqRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn bill_list_root(props: RootProps) -> Element {
    BillList(props.port.0, props.holding_slug)
}

fn bill_record_root(props: RootProps) -> Element {
    BillRecord(props.port.0, props.holding_slug, props.id)
}

fn bill_section_root(props: SectionProps) -> Element {
    BillRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn stock_count_list_root(props: RootProps) -> Element {
    StockCountList(props.port.0, props.holding_slug)
}

fn stock_count_record_root(props: RootProps) -> Element {
    StockCountRecord(props.port.0, props.holding_slug, props.id)
}

fn transfer_list_root(props: RootProps) -> Element {
    TransferList(props.port.0, props.holding_slug)
}

fn transfer_record_root(props: RootProps) -> Element {
    TransferRecord(props.port.0, props.holding_slug, props.id)
}

fn transit_list_root(props: RootProps) -> Element {
    TransitList(props.port.0, props.holding_slug)
}

fn transit_record_root(props: RootProps) -> Element {
    TransitRecord(props.port.0, props.holding_slug, props.id)
}

fn movement_root(props: RootProps) -> Element {
    StockMovementJourney(props.port.0)
}

fn movement_record_root(props: RootProps) -> Element {
    MovementRecord(props.port.0, props.holding_slug, props.id)
}

fn landed_record_root(props: RootProps) -> Element {
    LandedCostRecord(props.port.0, props.holding_slug, props.id)
}

fn quality_hold_list_root(props: RootProps) -> Element {
    QualityHoldList(props.port.0, props.holding_slug)
}

fn landed_cost_list_root(props: RootProps) -> Element {
    LandedCostList(props.port.0, props.holding_slug)
}

fn posting_setup_root(props: RootProps) -> Element {
    PostingSetupPage(props.port.0, props.holding_slug)
}

fn product_record_root(props: RootProps) -> Element {
    ProductRecord(props.port.0, props.holding_slug, props.id)
}

fn product_list_root(props: RootProps) -> Element {
    ProductList(props.port.0, props.holding_slug)
}

fn quality_hold_record_root(props: RootProps) -> Element {
    QualityHoldRecord(props.port.0, props.holding_slug, props.id)
}

fn purchasing_root(props: RootProps) -> Element {
    PurchasingHome(props.port.0, props.holding_slug)
}

fn inventory_quality_root(props: RootProps) -> Element {
    InventoryQualityHome(props.port.0, props.holding_slug)
}

fn purchase_order_list_root(props: RootProps) -> Element {
    PurchaseOrderList(props.port.0, props.holding_slug)
}

#[derive(Clone, PartialEq, Props)]
struct SectionProps {
    port: Port,
    holding_slug: String,
    id: String,
    section: String,
}

fn reorder_section_root(props: SectionProps) -> Element {
    ReorderPolicyRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn landed_section_root(props: SectionProps) -> Element {
    LandedCostRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn stock_count_section_root(props: SectionProps) -> Element {
    StockCountRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn warehouse_section_root(props: SectionProps) -> Element {
    WarehouseRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn transit_section_root(props: SectionProps) -> Element {
    TransitRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

#[derive(Clone, PartialEq, Props)]
struct StockPosProps {
    port: Port,
    holding_slug: String,
    warehouse_id: String,
    product_id: String,
    section: String,
}

fn stock_register_list_root(props: RootProps) -> Element {
    StockRegisterList(props.port.0, props.holding_slug)
}

fn stock_pos_root(props: StockPosProps) -> Element {
    StockPositionRecordSection(
        props.port.0,
        props.holding_slug,
        props.warehouse_id,
        props.product_id,
        props.section,
    )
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

    fn exact(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text == needle)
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

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El {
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
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }
}

impl Tree {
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
                    self.els.push(El {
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
                    self.els.push(El {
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
}

impl Tree {
    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        live
    }

    fn id_of(&self, node: usize) -> ElementId {
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("element id")
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(label))
            .expect("button element");
        self.id_of(node)
    }

    fn field_id(&self, html_id: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == html_id)
            })
            .expect("field element");
        self.id_of(node)
    }

    fn labelled_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|idx| {
                self.els[*idx].attrs.iter().any(|(key, value)| {
                    (key == "aria-label" || key == "aria_label") && value == label
                })
            })
            .expect("labelled element");
        self.id_of(node)
    }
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

struct Conv;

impl dioxus::html::HtmlEventConverter for Conv {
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
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

#[derive(Clone)]
struct RigProps {
    port: Port,
    port_new: Option<Port>,
    gate: Arc<std::sync::atomic::AtomicBool>,
    switched: Arc<std::sync::atomic::AtomicBool>,
}

impl PartialEq for RigProps {
    fn eq(&self, other: &Self) -> bool {
        let same_new = match (&self.port_new, &other.port_new) {
            (Some(a), Some(b)) => a == b,
            (None, None) => true,
            _ => false,
        };
        self.port == other.port
            && same_new
            && Arc::ptr_eq(&self.gate, &other.gate)
            && Arc::ptr_eq(&self.switched, &other.switched)
    }
}

fn rig_root(props: RigProps) -> Element {
    let id = if props.gate.load(Ordering::Relaxed) {
        "rfq2"
    } else {
        "rfq1"
    };
    let port = match &props.port_new {
        Some(new) if props.switched.load(Ordering::Relaxed) => new.clone(),
        _ => props.port.clone(),
    };
    RfqRecord(port.0, "acme".to_owned(), id.to_owned())
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    gate: Arc<std::sync::atomic::AtomicBool>,
    switched: Arc<std::sync::atomic::AtomicBool>,
}

impl Live {
    fn start(fake: Fake) -> Self {
        Self::start_pair(Port(Arc::new(fake)), None)
    }

    fn start_two(old: Fake, new: Fake) -> Self {
        Self::start_pair(Port(Arc::new(old)), Some(Port(Arc::new(new))))
    }

    fn start_pair(port: Port, port_new: Option<Port>) -> Self {
        install_converter();
        let gate = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let switched = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut live = Self {
            dom: VirtualDom::new_with_props(
                rig_root,
                RigProps {
                    port,
                    port_new,
                    gate: gate.clone(),
                    switched: switched.clone(),
                },
            ),
            tree: Tree::new(),
            gate,
            switched,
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

    fn click_raw(&mut self, label: &str) {
        let id = self.tree.button_id(label);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
    }

    fn click(&mut self, label: &str) {
        self.click_raw(label);
        self.settle();
    }

    fn fill(&mut self, html_id: &str, event_name: &'static str, value: &str) {
        let id = self.tree.field_id(html_id);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, event_name, event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }

    fn flip(&mut self) {
        self.gate.store(true, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn switch_port(&mut self) {
        self.switched.store(true, Ordering::Relaxed);
        self.gate.store(true, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }
}

fn section_props(fake: Fake, id: &str, section: &str) -> SectionProps {
    SectionProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

fn stock_pos_props(fake: Fake, warehouse_id: &str, product_id: &str) -> StockPosProps {
    StockPosProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        warehouse_id: warehouse_id.to_owned(),
        product_id: product_id.to_owned(),
        section: "overview".to_owned(),
    }
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn sample_rfqs() -> Vec<Rfq> {
    vec![
        Rfq {
            id: "rfq1".to_owned(),
            title: "Office chairs".to_owned(),
            status: "collecting".to_owned(),
            currency: "THB".to_owned(),
            needed_date: "2027-02-01".to_owned(),
        },
        Rfq {
            id: "rfq2".to_owned(),
            title: "Laptops".to_owned(),
            status: "review".to_owned(),
            currency: "THB".to_owned(),
            needed_date: "2027-03-15".to_owned(),
        },
    ]
}

fn sample_bills() -> Vec<Bill> {
    vec![Bill {
        id: "bill1".to_owned(),
        reference: "INV-900".to_owned(),
        supplier: "Acme".to_owned(),
        order_number: "PO-1".to_owned(),
        total_minor: 186_400,
        currency: "THB".to_owned(),
        state: "review".to_owned(),
    }]
}

fn sample_availability() -> Vec<Availability> {
    vec![Availability {
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        name: "Chairs".to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "none".to_owned(),
        warehouse_name: "Main".to_owned(),
        quantity_milli: 10_000,
        reserved_milli: 2_000,
        quarantined_milli: 0,
        in_transit_milli: 0,
        value_minor: 60_000,
        version: 3,
        available_milli: 8_000,
    }]
}

fn sample_stock_register() -> StockRegister {
    StockRegister {
        stock: sample_availability(),
        lots: vec![StockRegisterLot {
            id: "lot1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            manufactured_date: None,
            expiry_date: None,
            status: "active".to_owned(),
            quantity_milli: 12_000,
            value_minor: 9_900,
            version: 2,
            quality_hold_milli: 0,
            quality_status: None,
        }],
        counts: vec![StockRegisterCount {
            id: "cnt1".to_owned(),
            number: "SC-1".to_owned(),
            status: "draft".to_owned(),
            version: 2,
            count_date: "2027-01-15".to_owned(),
            reason: "Cycle count January".to_owned(),
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main".to_owned(),
            net_value_minor: -6_000,
            posted_at: None,
            journal_id: None,
            initial_physical_source: false,
            created_at: 1768003200,
            updated_at: 1768003200,
        }],
        totals: StockRegisterTotals {
            tracked_quantity_milli: 10_000,
            tracked_value_minor: 60_000,
            lot_quantity_milli: 12_000,
            lot_value_minor: 9_900,
            consistent: true,
        },
        currency: "THB".to_owned(),
    }
}

fn sample_movements() -> Vec<Movement> {
    vec![Movement {
        id: "mov1".to_owned(),
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        warehouse_name: "Main".to_owned(),
        quantity_milli: 5_000,
        value_minor: 30_000,
        movement_date: "2027-01-10".to_owned(),
        source_type: "receipt".to_owned(),
        source_id: "rcpt1".to_owned(),
        order_number: "PO-1".to_owned(),
        fulfillment_date: "2027-01-10".to_owned(),
        created_at: 1768003200,
    }]
}

fn sample_rfq_detail(rfq: &Rfq) -> RfqDetail {
    RfqDetail {
        rfq: rfq.clone(),
        version: 2,
        selected_offer_id: None,
        source_blocked: false,
        can_prepare: true,
        can_approve: false,
        can_cancel: Some(true),
        lines: vec![RfqDetailLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            quantity_milli: 10_000,
        }],
        current: vec![RfqCurrentOffer {
            id: "offer1".to_owned(),
            supplier_name: "Acme Supplies".to_owned(),
            reference: "QT-1".to_owned(),
            valid_until: "2027-02-20".to_owned(),
        }],
    }
}

fn sample_bill_detail(bill: &Bill) -> BillDetail {
    BillDetail {
        bill: bill.clone(),
        version: 2,
        quantity_matches: true,
        price_variance: true,
        can_review: true,
        can_prepare: false,
            order_id: "po1".to_owned(),
            fulfillment_id: "ful1".to_owned(),
            fulfillment_version: 2,
            invoice_date: "2027-01-20".to_owned(),
            due_date: "2027-02-19".to_owned(),
            invoice_id: None,
            receipt_count: 1,
            variance_account_id: Some("acc1".to_owned()),
        accounts: vec![BillAccount {
            id: "acc1".to_owned(),
            code: "5010".to_owned(),
            name: "Office supplies".to_owned(),
        }],
    }
}

fn sample_counts() -> Vec<StockCount> {
    vec![StockCount {
        id: "cnt1".to_owned(),
        number: "SC-1".to_owned(),
        status: "draft".to_owned(),
        version: 2,
        warehouse_name: "Main".to_owned(),
        count_date: "2027-01-15".to_owned(),
        reason: "Cycle count January".to_owned(),
        net_value_minor: -6_000,
    }]
}

fn sample_count_detail(count: &StockCount) -> StockCountDetail {
    StockCountDetail {
        count: count.clone(),
        currency: "THB".to_owned(),
        quality_hold_id: None,
        lines: vec![StockCountLine {
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            snapshot_quantity_milli: 10_000,
            counted_quantity_milli: 9_000,
            snapshot_value_minor: 60_000,
            counted_value_minor: 54_000,
            snapshot_version: 4,
            current_version: 4,
        }],
        lot_lines: vec![StockCountLotLine {
            id: "lotline1".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            source_lot_id: Some("lot1".to_owned()),
            snapshot_quantity_milli: 10_000,
            counted_quantity_milli: 9_000,
            snapshot_value_minor: 60_000,
            counted_value_minor: 54_000,
            snapshot_version: 4,
            current_version: 4,
        }],
        decisions: vec![StockCountDecision {
            id: "dec1".to_owned(),
            action: "approve".to_owned(),
            actor_name: "Bee".to_owned(),
            reason: "Verified".to_owned(),
            reviewed_version: 2,
            created_at: 1_799_971_200_000,
        }],
        history: vec![StockCountHistoryEntry {
            id: "hist1".to_owned(),
            action: "inventory.count.submit".to_owned(),
            actor_name: "Bee".to_owned(),
            created_at: 1_799_971_200_000,
        }],
    }
}

fn sample_count_options() -> StockCountOptions {
    StockCountOptions {
        warehouses: vec![
            CountWarehouseOption {
                id: "wh1".to_owned(),
                name: "Main".to_owned(),
                branch_id: None,
            },
            CountWarehouseOption {
                id: "wh2".to_owned(),
                name: "Branch".to_owned(),
                branch_id: None,
            },
        ],
        products: vec![CountProductOption {
            id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
        }],
        stock: vec![CountStockOption {
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            quantity_milli: 10_000,
            value_minor: 60_000,
            version: 3,
        }],
        currency: "THB".to_owned(),
    }
}

fn sample_transfers() -> Vec<Transfer> {
    vec![Transfer {
        id: "tr1".to_owned(),
        number: "TR-1".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        transfer_date: "2027-01-20".to_owned(),
        reason: "Restock branch shelves".to_owned(),
        total_value_minor: 120_000,
        currency: "THB".to_owned(),
        source_warehouse_id: "wh1".to_owned(),
        source_warehouse_name: "Main".to_owned(),
        target_warehouse_id: "wh2".to_owned(),
        target_warehouse_name: "Branch".to_owned(),
        delivery_mode: "handover".to_owned(),
    }]
}

fn sample_transit() -> Transit {
    Transit {
        id: "transit1".to_owned(),
        number: "TNT-1".to_owned(),
        status: "in_transit".to_owned(),
        version: 3,
        transfer_id: "tr1".to_owned(),
        source_name: "Main".to_owned(),
        target_name: "Branch".to_owned(),
        due_date: "2027-01-27".to_owned(),
        currency: "THB".to_owned(),
        dispatch_date: Some("2027-01-21".to_owned()),
        tracking_reference: Some("TRK-1".to_owned()),
        pending_losses: 1,
        receivable_count: 1,
    }
}

fn sample_transit_detail() -> TransitDetail {
    TransitDetail {
        transit: sample_transit(),
        lines: vec![TransitLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Widget".to_owned(),
            tracking_mode: "lot".to_owned(),
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
            value_minor: 50_000,
            settled_value_minor: 0,
        }],
        lots: vec![TransitLot {
            id: "tlot1".to_owned(),
            transit_line_id: "line1".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            expiry_date: Some("2027-06-01".to_owned()),
            quantity_milli: 10_000,
            received_milli: 0,
            lost_milli: 0,
            pending_loss_milli: 0,
        }],
        events: vec![TransitEvent {
            id: "evt1".to_owned(),
            kind: "loss_requested".to_owned(),
            line_id: Some("line1".to_owned()),
            quantity_milli: 2_000,
            movement_date: "2027-01-28".to_owned(),
            evidence: "Seal broken on arrival.".to_owned(),
            actor_id: "user3".to_owned(),
            proposal_id: None,
            resolution: None,
        }],
    }
}

fn sample_transfer_options() -> TransferOptions {
    TransferOptions {
        warehouses: vec![
            CountWarehouseOption {
                id: "wh1".to_owned(),
                name: "Main".to_owned(),
                branch_id: None,
            },
            CountWarehouseOption {
                id: "wh2".to_owned(),
                name: "Branch".to_owned(),
                branch_id: None,
            },
        ],
        sources: vec![CountWarehouseOption {
            id: "wh1".to_owned(),
            name: "Main".to_owned(),
            branch_id: None,
        }],
        stock: vec![TransferStockOption {
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            quantity_milli: 10_000,
            available_milli: 8_000,
            value_minor: 60_000,
            version: 3,
        }],
        lots: vec![TransferLotOption {
            id: "lot1".to_owned(),
            product_id: "prod1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            tracking_mode: "lot".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            expiry_date: Some("2027-12-31".to_owned()),
            quantity_milli: 10_000,
            value_minor: 60_000,
            quality_held: false,
        }],
    }
}

fn sample_promise_detail() -> PromiseDetail {
    PromiseDetail {
        order: PromiseOrder {
            id: "po1".to_owned(),
            number: "PO-1".to_owned(),
            supplier_name: "Acme".to_owned(),
            state: "issued".to_owned(),
            currency: "THB".to_owned(),
            due_date: "2027-02-10".to_owned(),
            version: 2,
        },
        lines: vec![PromiseLine {
            id: "pol1".to_owned(),
            product_id: "prod1".to_owned(),
            description: "Chairs".to_owned(),
            sku: "SKU-1".to_owned(),
            quantity_milli: 10_000,
            fulfilled_milli: 2_000,
            outstanding_milli: 8_000,
            unconfirmed_milli: 8_000,
        }],
        can_record: true,
    }
}

fn sample_landed_detail(status: &str, version: i64) -> LandedCostDetail {
    LandedCostDetail {
        cost: LandedCost {
            id: "cost-1".to_owned(),
            number: "LC-1".to_owned(),
            status: status.to_owned(),
            version,
            fulfillment_id: "receipt-1".to_owned(),
            fulfillment_number: "GR-1".to_owned(),
            order_id: "order-1".to_owned(),
            order_number: "PO-1".to_owned(),
            cost_date: "2026-12-20".to_owned(),
            description: "Freight for receipt".to_owned(),
            allocation_method: "quantity".to_owned(),
            amount_minor: 1_250,
            currency: "THB".to_owned(),
            credit_account_id: "acct-1".to_owned(),
            warehouse_name: "Main".to_owned(),
        },
        lines: vec![LandedCostLine {
            id: "line1".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "SKU-1".to_owned(),
            name: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            quantity_milli: 10_000,
            receipt_value_minor: 60_000,
            allocated_minor: 1_250,
        }],
        lots: vec![LandedCostLot {
            id: "lotrow1".to_owned(),
            lot_id: "lot-1".to_owned(),
            lot_code: "L-7".to_owned(),
            serial_number: "SN-9".to_owned(),
            quantity_milli: 10_000,
            receipt_value_minor: 45_000,
            allocated_minor: 1_250,
        }],
        events: vec![LandedCostEvent {
            id: "ev1".to_owned(),
            action: "cost_submitted".to_owned(),
            actor_id: "user1".to_owned(),
            reason: "Freight received".to_owned(),
            created_at: 1766000000000,
        }],
    }
}

fn sample_quality_detail() -> QualityDetail {
    QualityDetail {
        hold: QualityHoldRow {
            id: "hold-1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            product_name: "Quality widget".to_owned(),
            product_unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main warehouse".to_owned(),
            lot_id: Some("lot-1".to_owned()),
            lot_code: "LOT-Q1".to_owned(),
            serial_number: String::new(),
            expiry_date: "2028-01-31".to_owned(),
            reason: "Damaged packaging".to_owned(),
            due_date: "2027-03-04".to_owned(),
            status: "held".to_owned(),
            version: 2,
            last_result: Some("pass".to_owned()),
            held_quantity_milli: Some(5_000),
            quantity_scope: "lot".to_owned(),
            spec_id: Some("spec-1".to_owned()),
            eligible_count: 1,
            decision: QualityDecision {
                can_inspect: true,
                can_release: false,
                can_cancel: true,
                can_review_cancellation: false,
                can_disposition: false,
            },
            next_action: "Inspect the held stock".to_owned(),
        },
        inspections: vec![QualityInspection {
            id: "insp-1".to_owned(),
            result: "fail".to_owned(),
            evidence: "Crushed corner found".to_owned(),
            inspected_by: "user1".to_owned(),
            spec_id: Some("spec-1".to_owned()),
        }],
        spec_metrics: vec![QualityMetric {
            id: "metric-1".to_owned(),
            spec_id: "spec-1".to_owned(),
            code: "temp".to_owned(),
            label: "Temperature".to_owned(),
            unit: "C".to_owned(),
            minimum: Some("2".to_owned()),
            maximum: Some("8".to_owned()),
            ordinal: 1,
        }],
    }
}

fn sample_reorder_policy() -> ReorderPolicy {
    ReorderPolicy {
        id: "reorder-1".to_owned(),
        warehouse_id: "wh1".to_owned(),
        warehouse_name: "Main".to_owned(),
        branch_id: "br1".to_owned(),
        product_id: "prod1".to_owned(),
        sku: "SKU-1".to_owned(),
        product_name: "Chairs".to_owned(),
        unit: "pcs".to_owned(),
        current_reorder_point_milli: Some(5_000),
        proposed_reorder_point_milli: Some(8_000),
        requested_by: "user1".to_owned(),
        approved_by: None,
        retired_at: None,
        version: 1,
        last_decision: None,
        last_review_reason: Some("Monthly review".to_owned()),
    }
}

fn sample_purchase_orders() -> Vec<PurchaseOrder> {
    vec![PurchaseOrder {
        id: "po1".to_owned(),
        number: "PO-900".to_owned(),
        state: "open".to_owned(),
        version: 1,
        party_name: "Acme Supplies".to_owned(),
        warehouse_id: "wh1".to_owned(),
        currency: "THB".to_owned(),
        order_date: "2026-12-01".to_owned(),
        due_date: "2026-12-20".to_owned(),
        subtotal_minor: 170_000,
        tax_minor: 16_400,
    }]
}

fn sample_warehouses() -> Vec<Warehouse> {
    vec![Warehouse {
        id: "wh1".to_owned(),
        branch_id: "branch-1".to_owned(),
        code: "WH1".to_owned(),
        name: "Central warehouse".to_owned(),
        status: "active".to_owned(),
        version: 2,
    }]
}

fn sample_products() -> Vec<Product> {
    vec![Product {
        id: "prod-1".to_owned(),
        sku: "SKU-P1".to_owned(),
        name: "Inspection gauge".to_owned(),
        unit: "pcs".to_owned(),
        tracking_mode: "lot".to_owned(),
        item_type: "goods".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
        status: "active".to_owned(),
        version: 3,
    }]
}


fn sample_quality_workspace() -> QualityWorkspace {
    QualityWorkspace {
        holds: vec![sample_quality_detail().hold],
        stock: Vec::new(),
        lots: Vec::new(),
        products: Vec::new(),
        specifications: Vec::new(),
        spec_metrics: Vec::new(),
        can_hold: false,
        can_manage_specs: false,
    }
}

fn sample_posting_view() -> PostingSetupView {
    let account = |id: &str, category: &str, control: &str| PostingAccount {
        id: id.to_owned(),
        chart_id: "chart-1".to_owned(),
        code: id.to_owned(),
        name: id.to_owned(),
        category: category.to_owned(),
        currency: "THB".to_owned(),
        control_kind: control.to_owned(),
    };
    PostingSetupView {
        company_id: "company-1".to_owned(),
        available: true,
        configured: Some(false),
        version: Some(0),
        can_configure: true,
        context_key: Some("a".repeat(64)),
        configuration: None,
        charts: vec![PostingChart {
            id: "chart-1".to_owned(),
            name: "Main".to_owned(),
            base_currency: "THB".to_owned(),
        }],
        accounts: vec![
            account("recv", "asset", "receivable"),
            account("pay", "liability", "payable"),
            account("rev", "revenue", "none"),
            account("inv", "asset", "none"),
            account("clear", "liability", "none"),
            account("cogs", "expense", "none"),
            account("vat-in", "asset", "none"),
            account("vat-out", "liability", "none"),
            account("cash", "asset", "bank"),
        ],
        unavailable_reason: None,
    }
}

struct Gate {
    done: AtomicBool,
    waker: Mutex<Option<std::task::Waker>>,
}

impl Gate {
    fn new() -> Self {
        Self {
            done: AtomicBool::new(false),
            waker: Mutex::new(None),
        }
    }

    fn release(&self) {
        self.done.store(true, Ordering::Relaxed);
        if let Some(waker) = self.waker.lock().unwrap().take() {
            waker.wake();
        }
    }
}

struct DeferredAct {
    gate: Arc<Gate>,
    error: Option<SupplyError>,
}

#[derive(Clone)]
struct Fake {
    rfqs: Vec<Rfq>,
    bills: Vec<Bill>,
    bill_detail: Option<BillDetail>,
    bill_calls: Arc<AtomicUsize>,
    availability: Vec<Availability>,
    movements: Vec<Movement>,
    counts: Vec<StockCount>,
    transfers: Vec<Transfer>,
    transits: Vec<Transit>,
    transit_detail: Option<TransitDetail>,
    transit_calls: Arc<AtomicUsize>,
    promise: Option<PromiseDetail>,
    landed_detail: Option<LandedCostDetail>,
    quality_workspace: Option<QualityWorkspace>,
    landed_costs: Vec<LandedCost>,
    posting_view: Option<PostingSetupView>,
    quality_calls: Arc<AtomicUsize>,
    landed_calls: Arc<AtomicUsize>,
    posting_calls: Arc<AtomicUsize>,
    posting_init_calls: Arc<AtomicUsize>,
    capture_calls: Arc<AtomicUsize>,
    quality_cancel_calls: Arc<AtomicUsize>,
    quality_detail: Option<QualityDetail>,
    purchase_orders: Vec<PurchaseOrder>,
    reorder_policies: Vec<ReorderPolicy>,
    warehouses: Vec<Warehouse>,
    warehouse_calls: Arc<AtomicUsize>,
    products: Vec<Product>,
    product_calls: Arc<AtomicUsize>,
    reorder_calls: Arc<AtomicUsize>,
    avail_calls: Arc<AtomicUsize>,
    register: StockRegister,
    register_calls: Arc<AtomicUsize>,
    fail: Option<SupplyError>,
    pending: bool,
    held: bool,
    act_calls: Arc<AtomicUsize>,
    act_ids: Arc<Mutex<Vec<String>>>,
    act_keys: Arc<Mutex<Vec<String>>>,
    act_kinds: Arc<Mutex<Vec<String>>>,
    act_hang: bool,
    act_error: Option<SupplyError>,
    act_deferred: Arc<Mutex<Option<DeferredAct>>>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            rfqs: sample_rfqs(),
            bills: sample_bills(),
            bill_detail: None,
            bill_calls: Arc::new(AtomicUsize::new(0)),
            availability: sample_availability(),
            movements: sample_movements(),
            counts: sample_counts(),
            transfers: sample_transfers(),
            transits: vec![sample_transit()],
            transit_detail: Some(sample_transit_detail()),
            transit_calls: Arc::new(AtomicUsize::new(0)),
            promise: Some(sample_promise_detail()),
            landed_detail: Some(sample_landed_detail("submitted", 1)),
            quality_workspace: Some(sample_quality_workspace()),
            landed_costs: vec![sample_landed_detail("submitted", 1).cost],
            posting_view: Some(sample_posting_view()),
            quality_calls: Arc::new(AtomicUsize::new(0)),
            landed_calls: Arc::new(AtomicUsize::new(0)),
            posting_calls: Arc::new(AtomicUsize::new(0)),
            posting_init_calls: Arc::new(AtomicUsize::new(0)),
            capture_calls: Arc::new(AtomicUsize::new(0)),
            quality_cancel_calls: Arc::new(AtomicUsize::new(0)),
            quality_detail: Some(sample_quality_detail()),
            purchase_orders: sample_purchase_orders(),
            reorder_policies: vec![sample_reorder_policy()],
            warehouses: sample_warehouses(),
            warehouse_calls: Arc::new(AtomicUsize::new(0)),
            products: sample_products(),
            product_calls: Arc::new(AtomicUsize::new(0)),
            reorder_calls: Arc::new(AtomicUsize::new(0)),
            avail_calls: Arc::new(AtomicUsize::new(0)),
            register: sample_stock_register(),
            register_calls: Arc::new(AtomicUsize::new(0)),
            fail: None,
            pending: false,
            held: false,
            act_calls: Arc::new(AtomicUsize::new(0)),
            act_ids: Arc::new(Mutex::new(Vec::new())),
            act_keys: Arc::new(Mutex::new(Vec::new())),
            act_kinds: Arc::new(Mutex::new(Vec::new())),
            act_hang: false,
            act_error: None,
            act_deferred: Arc::new(Mutex::new(None)),
        }
    }

    fn failing(error: SupplyError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn empty() -> Self {
        Self {
            rfqs: Vec::new(),
            bills: Vec::new(),
            bill_detail: None,
            bill_calls: Arc::new(AtomicUsize::new(0)),
            availability: Vec::new(),
            movements: Vec::new(),
            counts: Vec::new(),
            transfers: Vec::new(),
            transits: Vec::new(),
            transit_detail: None,
            transit_calls: Arc::new(AtomicUsize::new(0)),
            promise: None,
            landed_detail: None,
            quality_workspace: None,
            landed_costs: Vec::new(),
            posting_view: None,
            quality_calls: Arc::new(AtomicUsize::new(0)),
            landed_calls: Arc::new(AtomicUsize::new(0)),
            posting_calls: Arc::new(AtomicUsize::new(0)),
            posting_init_calls: Arc::new(AtomicUsize::new(0)),
            capture_calls: Arc::new(AtomicUsize::new(0)),
            quality_cancel_calls: Arc::new(AtomicUsize::new(0)),
            quality_detail: None,
            purchase_orders: Vec::new(),
            reorder_policies: Vec::new(),
            warehouses: Vec::new(),
            warehouse_calls: Arc::new(AtomicUsize::new(0)),
            products: Vec::new(),
            product_calls: Arc::new(AtomicUsize::new(0)),
            reorder_calls: Arc::new(AtomicUsize::new(0)),
            avail_calls: Arc::new(AtomicUsize::new(0)),
            register: StockRegister {
                stock: Vec::new(),
                lots: Vec::new(),
                counts: Vec::new(),
                totals: StockRegisterTotals {
                    tracked_quantity_milli: 0,
                    tracked_value_minor: 0,
                    lot_quantity_milli: 0,
                    lot_value_minor: 0,
                    consistent: true,
                },
                currency: "THB".to_owned(),
            },
            register_calls: Arc::new(AtomicUsize::new(0)),
            fail: None,
            pending: false,
            held: false,
            act_calls: Arc::new(AtomicUsize::new(0)),
            act_ids: Arc::new(Mutex::new(Vec::new())),
            act_keys: Arc::new(Mutex::new(Vec::new())),
            act_kinds: Arc::new(Mutex::new(Vec::new())),
            act_hang: false,
            act_error: None,
            act_deferred: Arc::new(Mutex::new(None)),
        }
    }

    fn hanging() -> Self {
        let mut fake = Self::sample();
        fake.pending = true;
        fake
    }
}

impl SupplyPort for Fake {
    fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = RfqPage {
            items: self.rfqs.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_rfq<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Rfq>> {
        let found = self.rfqs.iter().find(|rfq| rfq.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = BillPage {
            items: self.bills.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_bill<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Bill>> {
        let found = self.bills.iter().find(|bill| bill.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_availability<'a>(&'a self) -> Fut<'a, AvailabilityPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = AvailabilityPage {
            items: self.availability.clone(),
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_stock_register<'a>(&'a self) -> Fut<'a, StockRegister> {
        self.register_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let register = self.register.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(register),
            }
        })
    }

    fn get_availability_detail<'a>(
        &'a self,
        warehouse_id: &'a str,
        product_id: &'a str,
    ) -> Fut<'a, Option<Availability>> {
        self.avail_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .availability
            .iter()
            .find(|item| item.warehouse_id == warehouse_id && item.product_id == product_id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_movements<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, MovementPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = MovementPage {
            items: self.movements.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_movement<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Movement>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self.movements.iter().find(|item| item.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn create_rfq<'a>(&'a self, _input: &'a RfqCreateInput, _key: &'a str) -> Fut<'a, RfqReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RfqReceipt {
                    id: "rfq-new".to_owned(),
                    version: 1,
                }),
            }
        })
    }

    fn get_rfq_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RfqDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .rfqs
            .iter()
            .find(|rfq| rfq.id == id)
            .map(sample_rfq_detail);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_rfq_suppliers<'a>(&'a self) -> Fut<'a, RfqSupplierOptions> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let options = RfqSupplierOptions {
            items: vec![RfqSupplierOption {
                id: "sup1".to_owned(),
                name: "Acme Supplies".to_owned(),
            }],
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(options),
            }
        })
    }

    fn act_rfq<'a>(
        &'a self,
        id: &'a str,
        input: &'a RfqActInput,
        key: &'a str,
    ) -> Fut<'a, RfqActReceipt> {
        self.act_calls.fetch_add(1, Ordering::Relaxed);
        self.act_ids.lock().unwrap().push(id.to_owned());
        self.act_keys.lock().unwrap().push(key.to_owned());
        self.act_kinds.lock().unwrap().push(
            match input {
                RfqActInput::Offer(_) => "offer",
                RfqActInput::Transition(_) => "transition",
            }
            .to_owned(),
        );
        if self.act_hang {
            return Box::pin(std::future::pending());
        }
        let deferred = self.act_deferred.lock().unwrap().take();
        if let Some(deferred) = deferred {
            let id = id.to_owned();
            let gate = deferred.gate;
            let error = deferred.error;
            return Box::pin(async move {
                std::future::poll_fn(move |cx| {
                    if gate.done.load(Ordering::Relaxed) {
                        return std::task::Poll::Ready(());
                    }
                    *gate.waker.lock().unwrap() = Some(cx.waker().clone());
                    if gate.done.load(Ordering::Relaxed) {
                        std::task::Poll::Ready(())
                    } else {
                        std::task::Poll::Pending
                    }
                })
                .await;
                match error {
                    Some(error) => Err(error),
                    None => Ok(RfqActReceipt {
                        id,
                        version: 3,
                        status: "review".to_owned(),
                    }),
                }
            });
        }
        let id = id.to_owned();
        let fail = self.act_error.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RfqActReceipt {
                    id,
                    version: 3,
                    status: "review".to_owned(),
                }),
            }
        })
    }

    fn get_bill_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<BillDetail>> {
        self.bill_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .bill_detail
            .clone()
            .filter(|detail| detail.bill.id == id)
            .or_else(|| {
                self.bills
                    .iter()
                    .find(|bill| bill.id == id)
                    .map(sample_bill_detail)
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn decide_bill<'a>(
        &'a self,
        id: &'a str,
        _input: &'a BillDecisionInput,
        _key: &'a str,
    ) -> Fut<'a, BillDecisionReceipt> {
        let id = id.to_owned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(BillDecisionReceipt {
                    id,
                    version: 3,
                    status: "approved".to_owned(),
                }),
            }
        })
    }

    fn list_stock_counts<'a>(
        &'a self,
        _query: &'a StockCountPageQuery,
    ) -> Fut<'a, StockCountPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = StockCountPage {
            items: self.counts.clone(),
            next_cursor: None,
            previous_cursor: None,
            has_more: false,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_stock_count_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<StockCountDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let held = self.held;
        let found = self
            .counts
            .iter()
            .find(|count| count.id == id)
            .map(|count| {
                let mut detail = sample_count_detail(count);
                if held {
                    detail.quality_hold_id = Some("hold-1".to_owned());
                }
                detail
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn transition_stock_count<'a>(
        &'a self,
        id: &'a str,
        _input: &'a StockCountTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, StockCountTransitionReceipt> {
        let id = id.to_owned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(StockCountTransitionReceipt {
                    id,
                    status: "submitted".to_owned(),
                    version: 3,
                }),
            }
        })
    }

    fn list_stock_count_options<'a>(&'a self) -> Fut<'a, StockCountOptions> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let options = sample_count_options();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(options),
            }
        })
    }

    fn save_stock_count<'a>(
        &'a self,
        id: Option<&'a str>,
        _input: &'a StockCountSaveInput,
        _key: &'a str,
    ) -> Fut<'a, StockCountSaveReceipt> {
        let id = id.unwrap_or("cnt-new").to_owned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(StockCountSaveReceipt {
                    id,
                    status: "draft".to_owned(),
                    version: 1,
                }),
            }
        })
    }

    fn get_stock_count_save_seed<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<StockCountSaveSeed>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = if self.counts.iter().any(|count| count.id == id) {
            Some(StockCountSaveSeed {
                warehouse_id: "wh1".to_owned(),
                lines: vec![StockCountSaveSeedLine {
                    product_id: "prod1".to_owned(),
                    counted_quantity_milli: 9_000,
                    unit_cost_minor: Some(6_000),
                    lots: Vec::new(),
                }],
            })
        } else {
            None
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_promise_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PromiseDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .promise
            .clone()
            .filter(|promise| promise.order.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn record_promise<'a>(
        &'a self,
        id: &'a str,
        _input: &'a PromiseRecordInput,
        _key: &'a str,
    ) -> Fut<'a, PromiseReceipt> {
        let id = id.to_owned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PromiseReceipt {
                    id,
                    promise_id: "pr1".to_owned(),
                    version: 3,
                }),
            }
        })
    }

    fn list_transfers<'a>(&'a self) -> Fut<'a, TransferPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = TransferPage {
            items: self.transfers.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_transfer<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Transfer>> {
        let found = self
            .transfers
            .iter()
            .find(|transfer| transfer.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn transition_transfer<'a>(
        &'a self,
        id: &'a str,
        _input: &'a TransferTransitionInput,
        _key: &'a str,
    ) -> Fut<'a, TransferTransitionReceipt> {
        let id = id.to_owned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(TransferTransitionReceipt {
                    id,
                    status: "submitted".to_owned(),
                    version: 2,
                }),
            }
        })
    }

    fn list_transfer_options<'a>(&'a self) -> Fut<'a, TransferOptions> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let options = sample_transfer_options();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(options),
            }
        })
    }

    fn create_transfer<'a>(
        &'a self,
        _input: &'a TransferSaveInput,
        _key: &'a str,
    ) -> Fut<'a, TransferSaveReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(TransferSaveReceipt {
                    id: "tr-new".to_owned(),
                    status: "draft".to_owned(),
                    version: 1,
                }),
            }
        })
    }

    fn list_transits<'a>(&'a self) -> Fut<'a, TransitPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = TransitPage {
            items: self.transits.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_transit_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TransitDetail>> {
        self.transit_calls.fetch_add(1, Ordering::Relaxed);
        let found = self
            .transit_detail
            .clone()
            .filter(|detail| detail.transit.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_landed_cost_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LandedCostDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .landed_detail
            .clone()
            .filter(|detail| detail.cost.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_quality_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<QualityDetail>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let found = self
            .quality_detail
            .clone()
            .filter(|detail| detail.hold.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_quality_cancellations<'a>(
        &'a self,
        id: &'a str,
        _cursor: Option<&'a QualityCancellationCursor>,
    ) -> Fut<'a, Option<QualityCancellationPage>> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let head_version = self
            .quality_detail
            .as_ref()
            .filter(|detail| detail.hold.id == id)
            .map(|detail| detail.hold.version)
            .unwrap_or(1);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(Some(QualityCancellationPage {
                    items: Vec::new(),
                    next_before: None,
                    head_version,
                    history_revision: format!("qch1:{}", "a".repeat(64)),
                })),
            }
        })
    }

    fn list_reorder_policies<'a>(&'a self) -> Fut<'a, ReorderPage> {
        self.reorder_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = ReorderPage {
            items: self.reorder_policies.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_purchase_orders<'a>(&'a self) -> Fut<'a, PurchaseOrderPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = PurchaseOrderPage {
            items: self.purchase_orders.clone(),
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_warehouses<'a>(&'a self) -> Fut<'a, WarehousePage> {
        self.warehouse_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = WarehousePage {
            items: self.warehouses.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_products<'a>(&'a self) -> Fut<'a, ProductPage> {
        self.product_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = ProductPage {
            items: self.products.clone(),
            currency: "THB".to_owned(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_quality_workspace<'a>(&'a self) -> Fut<'a, QualityWorkspace> {
        self.quality_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let workspace = self.quality_workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(workspace.unwrap_or(QualityWorkspace {
                    holds: Vec::new(),
                    stock: Vec::new(),
                    lots: Vec::new(),
                    products: Vec::new(),
                    specifications: Vec::new(),
                    spec_metrics: Vec::new(),
                    can_hold: false,
                    can_manage_specs: false,
                })),
            }
        })
    }

    fn list_quality_alerts<'a>(&'a self) -> Fut<'a, QualityAlertPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(QualityAlertPage { items: Vec::new() }),
            }
        })
    }

    fn list_landed_for_order<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<LandedCost>> {
        self.landed_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let items = self
            .landed_costs
            .iter()
            .filter(|cost| cost.order_id.as_str() == id || cost.order_number.as_str() == id)
            .cloned()
            .collect();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(items),
            }
        })
    }

    fn get_posting_setup<'a>(&'a self) -> Fut<'a, PostingSetupView> {
        self.posting_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let view = self.posting_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(view.unwrap_or(PostingSetupView {
                    company_id: String::new(),
                    available: false,
                    configured: None,
                    version: None,
                    can_configure: false,
                    context_key: None,
                    configuration: None,
                    charts: Vec::new(),
                    accounts: Vec::new(),
                    unavailable_reason: Some(
                        "posting setup is not supported by this port".to_owned(),
                    ),
                })),
            }
        })
    }

    fn initialize_posting_setup<'a>(
        &'a self,
        _input: &'a PostingSetupInput,
        _key: &'a str,
    ) -> Fut<'a, PostingReceipt> {
        self.posting_init_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let company_id = self
            .posting_view
            .as_ref()
            .map(|view| view.company_id.clone())
            .unwrap_or_default();
        let fail = self.act_error.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostingReceipt {
                    id: company_id,
                    status: "configured".to_owned(),
                    version: 1,
                }),
            }
        })
    }

    fn capture_bill<'a>(
        &'a self,
        input: &'a BillCaptureInput,
        _key: &'a str,
    ) -> Fut<'a, BillCaptureReceipt> {
        self.capture_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let receipt_count = input.receipts.len() as i64;
        let fail = self.act_error.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(BillCaptureReceipt {
                    id: "bill-1".to_owned(),
                    version: 1,
                    receipt_count,
                }),
            }
        })
    }

    fn cancel_quality_hold<'a>(
        &'a self,
        id: &'a str,
        input: &'a QualityCancelInput,
        _key: &'a str,
    ) -> Fut<'a, QualityReceipt> {
        self.quality_cancel_calls.fetch_add(1, Ordering::Relaxed);
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let id = id.to_owned();
        let status = match input.action.as_str() {
            "approve" => "cancelled",
            "reject" => "held",
            _ => "cancel_pending",
        }
        .to_owned();
        let version = input.expected_version + 1;
        let fail = self.act_error.clone().or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(QualityReceipt {
                    id: id.clone(),
                    status,
                    version,
                    result: None,
                    hold_id: Some(id),
                    cancellation_id: None,
                }),
            }
        })
    }

    fn act_transit<'a>(
        &'a self,
        id: &'a str,
        input: &'a TransitActInput,
        _key: &'a str,
    ) -> Fut<'a, TransitActReceipt> {
        let id = id.to_owned();
        let (status, proposal_id) = match input {
            TransitActInput::Dispatch(_) => (Some("in_transit".to_owned()), None),
            TransitActInput::Cancel(_) => (Some("cancelled".to_owned()), None),
            TransitActInput::Loss(_) => (None, Some("loss-1".to_owned())),
            _ => (None, None),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(TransitActReceipt {
                    id,
                    version: 4,
                    status,
                    proposal_id,
                    journal_id: None,
                }),
            }
        })
    }
}

#[test]
fn supply_home_renders_tiles_and_journeys() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Supply home");
    assert_has(&rendered, "Requests for quotation");
    assert_has(&rendered, "Supplier bills");
    assert_has(&rendered, "Loaded");
    assert!(rendered.exact("2"), "rfq tile missing: {:?}", rendered.texts);
    assert!(rendered.exact("1"), "bill tile missing: {:?}", rendered.texts);
    assert_has(&rendered, "Stock on hand");
    assert_has(&rendered, "Chairs");
    assert_has(&rendered, "8 pcs");
    assert_has(&rendered, "Stock movements");
    assert_has(&rendered, "Main · receipt");
    assert_has(&rendered, "Warehouse transfers");
    assert_has(&rendered, "TR-1");
    assert_has(&rendered, "Stock counts");
    assert_has(&rendered, "SC-1");
    assert_has(&rendered, "Supplier promises");
    assert_has(&rendered, "No purchase order loaded yet.");
}

#[test]
fn supply_home_pending_shows_loading_tiles() {
    let rendered = render(home_root, props(Fake::hanging(), ""));
    assert_has(&rendered, "Supply home");
    assert_has(&rendered, "Loading");
    assert_lacks(&rendered, "Loaded");
    assert_lacks(&rendered, "Chairs");
    assert_lacks(&rendered, "TR-1");
}

#[test]
fn supply_home_unauthorized_shows_sign_in_and_no_tiles() {
    let rendered = render(
        home_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Loaded");
    assert_lacks(&rendered, "Chairs");
}

#[test]
fn supply_home_empty_shows_zero_tiles_and_empty_journeys() {
    let rendered = render(home_root, props(Fake::empty(), ""));
    assert_has(&rendered, "Supply home");
    assert_has(&rendered, "Loaded");
    assert!(rendered.exact("0"), "zero tile missing: {:?}", rendered.texts);
    assert_has(&rendered, "No stock recorded");
    assert_has(&rendered, "No movements yet");
    assert_has(&rendered, "No warehouse transfers yet");
    assert_has(&rendered, "No stock counts yet");
}

#[test]
fn supply_home_retry_tiles_follow_retryable_failures() {
    let unavailable = render(
        home_root,
        props(
            Fake::failing(SupplyError::Unavailable("summary unavailable".to_owned())),
            "",
        ),
    );
    assert_has(&unavailable, "Requests for quotation");
    assert_has(&unavailable, "Supplier bills");
    assert_has(&unavailable, "summary unavailable");
    assert_has(&unavailable, "Try again");
    assert!(unavailable.exact("!"), "{:?}", unavailable.texts);

    let invalid = render(
        home_root,
        props(
            Fake::failing(SupplyError::Invalid("bad summary input".to_owned())),
            "",
        ),
    );
    assert_has(&invalid, "bad summary input");
    assert_lacks(&invalid, "Loaded");
    assert_lacks(&invalid, "Try again");
    assert!(invalid.exact("!"), "{:?}", invalid.texts);

    let pending = render(home_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading");
    assert_lacks(&pending, "Loaded");
    assert_lacks(&pending, "Try again");
}

#[test]
fn purchasing_home_allowed_renders_workspace_and_denied_gate_hides_it() {
    let allowed = render(purchasing_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Purchasing");
    assert_has(&allowed, "Purchase orders");
    assert_has(&allowed, "PO-900");
    assert_has(&allowed, "Acme Supplies");
    assert_has(&allowed, "Office chairs");
    assert_has(&allowed, "INV-900");

    let forbidden = render(
        purchasing_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "permission to do this in this workspace");
    assert_lacks(&forbidden, "Purchase orders");
    assert_lacks(&forbidden, "PO-900");
    assert_lacks(&forbidden, "Office chairs");
    assert_lacks(&forbidden, "INV-900");

    let pending = render(purchasing_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "PO-900");
    assert_lacks(&pending, "Office chairs");
    assert_lacks(&pending, "INV-900");
}

#[test]
fn inventory_quality_home_allowed_renders_workspace_and_denied_gate_hides_it() {
    let allowed = render(inventory_quality_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Inventory & quality");
    assert_has(&allowed, "Stock on hand");
    assert_has(&allowed, "Chairs");
    assert_has(&allowed, "Stock movements");
    assert_has(&allowed, "Quality holds");
    assert_lacks(&allowed, "No permission");
    assert_lacks(&allowed, "Sign-in required");

    let forbidden = render(
        inventory_quality_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "permission to do this in this workspace");
    assert_lacks(&forbidden, "Stock on hand");
    assert_lacks(&forbidden, "Chairs");
    assert_lacks(&forbidden, "Stock movements");
    assert_lacks(&forbidden, "Quality holds");

    let pending = render(inventory_quality_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Stock on hand");
    assert_lacks(&pending, "Chairs");
    assert_lacks(&pending, "Stock movements");
    assert_lacks(&pending, "Quality holds");
}

#[test]
fn purchase_order_list_rendered_allowed_and_wrong_tenant_rejected() {
    let allowed = render(purchase_order_list_root, props(Fake::sample(), ""));
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Purchase orders");
    assert_has(&allowed, "PO-900");
    assert_has(&allowed, "Acme Supplies · open");
    assert_has(&allowed, "1,864.00 THB");
    assert_lacks(&allowed, "No purchase orders yet");
    assert_lacks(&allowed, "No permission");

    let forbidden = render(
        purchase_order_list_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "permission");
    assert_lacks(&forbidden, "PO-900");
    assert_lacks(&forbidden, "Acme Supplies · open");
    assert_lacks(&forbidden, "1,864.00 THB");

    let empty = render(purchase_order_list_root, props(Fake::empty(), ""));
    assert_has(&empty, "Purchase orders");
    assert_has(&empty, "No purchase orders yet");
    assert_lacks(&empty, "PO-900");
    assert_lacks(&empty, "Acme Supplies · open");
    assert_lacks(&empty, "1,864.00 THB");
}

#[test]
fn stock_movement_renders_stock_and_movement_rows() {
    let rendered = render(movement_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Stock on hand");
    assert_has(&rendered, "Search stock");
    assert_has(&rendered, "Chairs");
    assert_has(&rendered, "Main · SKU-1");
    assert_has(&rendered, "8 pcs");
    assert_has(&rendered, "Stock movements");
    assert_has(&rendered, "SKU-1");
    assert_has(&rendered, "Main · receipt");
    assert!(rendered.exact("5"), "movement qty missing: {:?}", rendered.texts);
}

#[test]
fn stock_movement_empty_shows_empty_states() {
    let rendered = render(movement_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No stock recorded");
    assert_has(&rendered, "No movements yet");
    assert_lacks(&rendered, "Chairs");
}

#[test]
fn stock_movement_unauthorized_shows_sign_in() {
    let rendered = render(
        movement_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Chairs");
}

#[test]
fn movement_record_renders_detail() {
    let rendered = render(movement_record_root, props(Fake::sample(), "mov1"));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Inventory movement");
    assert_has(&rendered, "SKU-1");
    assert_has(&rendered, "Main");
    assert_has(&rendered, "receipt");
    assert_has(&rendered, "rcpt1");
    assert_has(&rendered, "PO-1");
    assert_has(&rendered, "2027-01-10");
    assert!(rendered.exact("5"), "movement qty missing: {:?}", rendered.texts);
    assert_lacks(&rendered, "Inventory movement not found");
}

#[test]
fn movement_record_denied_and_cross_scope_suppress_detail() {
    let allowed = render(movement_record_root, props(Fake::sample(), "mov1"));
    assert_has(&allowed, "SKU-1");
    assert_has(&allowed, "rcpt1");

    let denied = render(
        movement_record_root,
        props(Fake::failing(SupplyError::Forbidden), "mov1"),
    );
    assert_has(&denied, "No permission");
    assert_lacks(&denied, "SKU-1");
    assert_lacks(&denied, "rcpt1");
    assert_lacks(&denied, "2027-01-10");

    let cross_scope = render(movement_record_root, props(Fake::empty(), "mov1"));
    assert_has(&cross_scope, "Inventory movement not found");
    assert_has(&cross_scope, "It may belong to another workspace");
    assert_lacks(&cross_scope, "SKU-1");
    assert_lacks(&cross_scope, "rcpt1");

    let wrong_id = render(movement_record_root, props(Fake::sample(), "gone"));
    assert_has(&wrong_id, "Inventory movement not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "SKU-1");
    assert_lacks(&wrong_id, "rcpt1");
}

#[test]
fn movement_record_unauthorized_shows_sign_in() {
    let rendered = render(
        movement_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "mov1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "SKU-1");
    assert_lacks(&rendered, "rcpt1");
}

#[test]
fn rfq_list_renders_rows() {
    let rendered = render(rfq_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Requests for quotation");
    assert_has(&rendered, "New quotation request");
    assert_has(&rendered, "Office chairs");
    assert_has(&rendered, "collecting · THB");
    assert_has(&rendered, "2027-02-01");
    assert_has(&rendered, "Laptops");
    assert_has(&rendered, "review · THB");
    assert_has(&rendered, "2027-03-15");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn rfq_list_empty_shows_empty_state() {
    let rendered = render(rfq_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No requests yet");
    assert_lacks(&rendered, "Office chairs");
}

#[test]
fn rfq_list_unauthorized_shows_sign_in() {
    let rendered = render(
        rfq_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Office chairs");
}

#[test]
fn rfq_record_renders_detail() {
    let rendered = render(rfq_record_root, props(Fake::sample(), "rfq1"));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Request for quotation");
    assert_has(&rendered, "Office chairs");
    assert_has(&rendered, "collecting");
    assert_has(&rendered, "THB");
    assert_has(&rendered, "2027-02-01");
}

#[test]
fn rfq_record_missing_shows_not_found() {
    let rendered = render(rfq_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Request not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "Office chairs");
}

#[test]
fn rfq_record_unauthorized_shows_sign_in() {
    let rendered = render(
        rfq_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "rfq1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Office chairs");
}

#[test]
fn rfq_record_denied_and_cross_scope_suppress_detail() {
    let allowed = render(rfq_record_root, props(Fake::sample(), "rfq1"));
    assert_has(&allowed, "Office chairs");

    let denied = render(
        rfq_record_root,
        props(Fake::failing(SupplyError::Forbidden), "rfq1"),
    );
    assert_has(&denied, "No permission");
    assert_lacks(&denied, "Office chairs");
    assert_lacks(&denied, "2027-02-01");

    let cross_scope = render(rfq_record_root, props(Fake::empty(), "rfq1"));
    assert_has(&cross_scope, "Request not found");
    assert_has(&cross_scope, "It may belong to another workspace");
    assert_lacks(&cross_scope, "Office chairs");
    assert_lacks(&cross_scope, "2027-02-01");
}

#[test]
fn rfq_record_section_missing_and_forbidden_suppress_detail_and_actions() {
    let allowed = render(
        rfq_section_root,
        section_props(Fake::sample(), "rfq1", "overview"),
    );
    assert_has(&allowed, "Office chairs");
    assert_has(&allowed, "Record decision");

    let missing = render(
        rfq_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&missing, "Request not found");
    assert_has(&missing, "It may belong to another workspace");
    assert_lacks(&missing, "Office chairs");
    assert_lacks(&missing, "Record decision");
    assert_lacks(&missing, "Record quotation");

    let forbidden = render(
        rfq_section_root,
        section_props(
            Fake::failing(SupplyError::Forbidden),
            "rfq1",
            "overview",
        ),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Office chairs");
    assert_lacks(&forbidden, "Record decision");
    assert_lacks(&forbidden, "Record quotation");

    let unknown = render(
        rfq_section_root,
        section_props(Fake::sample(), "rfq1", "bogus"),
    );
    assert_has(&unknown, "Request for quotation section not found");
    assert_lacks(&unknown, "Office chairs");
    assert_lacks(&unknown, "Record decision");
}

#[test]
fn bill_list_renders_rows() {
    let rendered = render(bill_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Supplier bills");
    assert_has(&rendered, "INV-900");
    assert_has(&rendered, "Acme · review");
    assert_has(&rendered, "1,864.00 THB");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn bill_list_empty_shows_empty_state() {
    let rendered = render(bill_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No supplier bills yet");
    assert_lacks(&rendered, "INV-900");
}

#[test]
fn bill_list_unauthorized_shows_sign_in() {
    let rendered = render(
        bill_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "INV-900");
}

#[test]
fn bill_list_forbidden_shows_no_permission() {
    let rendered = render(
        bill_list_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&rendered, "No permission");
    assert_has(&rendered, "permission");
    assert_lacks(&rendered, "Sign-in required");
    assert_lacks(&rendered, "INV-900");
}

#[test]
fn bill_record_renders_detail() {
    let rendered = render(bill_record_root, props(Fake::sample(), "bill1"));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Supplier bill");
    assert_has(&rendered, "INV-900");
    assert_has(&rendered, "Acme");
    assert_has(&rendered, "PO-1");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "review");
}

#[test]
fn bill_record_missing_shows_not_found() {
    let rendered = render(bill_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Bill not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "INV-900");
}

#[test]
fn bill_record_unauthorized_shows_sign_in() {
    let rendered = render(
        bill_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "bill1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "INV-900");
}

#[test]
fn bill_record_denied_and_stale_roles_suppress_decision() {
    let authorized = render(bill_record_root, props(Fake::sample(), "bill1"));
    assert_has(&authorized, "INV-900");
    assert_has(&authorized, "Review this bill");
    assert_has(&authorized, "Record decision");
    assert_has(&authorized, "Return for correction");
    assert_has(&authorized, "Office supplies");

    let mut denied = Fake::sample();
    let mut detail = sample_bill_detail(&sample_bills()[0]);
    detail.can_review = false;
    denied.bill_detail = Some(detail);
    let rendered = render(bill_record_root, props(denied, "bill1"));
    assert_has(&rendered, "INV-900");
    assert_has(&rendered, "You cannot review this bill");
    assert_lacks(&rendered, "Record decision");
    assert_lacks(&rendered, "Return for correction");
    assert_lacks(&rendered, "Office supplies");

    let mut stale = Fake::sample();
    let mut detail = sample_bill_detail(&sample_bills()[0]);
    detail.version = 0;
    stale.bill_detail = Some(detail);
    let rendered = render(bill_record_root, props(stale, "bill1"));
    assert_has(&rendered, "INV-900");
    assert_has(&rendered, "You cannot review this bill");
    assert_lacks(&rendered, "Record decision");

    let forbidden = render(
        bill_record_root,
        props(Fake::failing(SupplyError::Forbidden), "bill1"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "INV-900");
    assert_lacks(&forbidden, "Review this bill");
    assert_lacks(&forbidden, "Record decision");

    let pending = render(bill_record_root, props(Fake::hanging(), "bill1"));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "INV-900");
    assert_lacks(&pending, "Record decision");

    let unavailable = render(
        bill_record_root,
        props(
            Fake::failing(SupplyError::Unavailable(
                "bill detail unavailable".to_owned(),
            )),
            "bill1",
        ),
    );
    assert_has(&unavailable, "bill detail unavailable");
    assert_has(&unavailable, "Try again");
    assert_lacks(&unavailable, "INV-900");
    assert_lacks(&unavailable, "Record decision");
}

struct WireRec {
    body: String,
}

impl Transport for WireRec {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
        })
    }
}

fn bill_wire_props(
    quantity_matches: bool,
    price_variance: bool,
    invoiced_milli: i64,
    invoiced_subtotal_minor: i64,
) -> RootProps {
    let body = format!(
        r#"{{"data":{{"bill":{{"id":"bill1","reference":"INV-900","status":"review","currency":"THB","subtotal_minor":{invoiced_subtotal_minor},"expected_subtotal_minor":170000,"tax_minor":16400,"supplier_name":"Acme","order_number":"PO-1","version":3,"order_id":"po1","fulfillment_id":"ful1","fulfillment_version":2,"invoice_date":"2027-01-20","due_date":"2027-02-19","invoice_id":null,"receipt_count":1,"variance_account_id":null,"quantity_matches":{quantity_matches},"price_variance":{price_variance}}},"lines":[{{"id":"line1","expected_quantity_milli":10000,"quantity_milli":{invoiced_milli},"expected_subtotal_minor":170000,"subtotal_minor":{invoiced_subtotal_minor},"tax_minor":16400}}],"receipts":[],"events":[],"accounts":[{{"id":"acc1","code":"5010","name":"Office supplies"}}],"canReview":true,"canPrepare":false}}}}"#
    );
    RootProps {
        port: Port(Arc::new(HttpSupplyPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            WireRec { body },
        ))),
        holding_slug: "acme".to_owned(),
        id: "bill1".to_owned(),
    }
}

fn bill_wire_text_after_approve(props: RootProps) -> String {
    install_converter();
    let mut dom = VirtualDom::new_with_props(bill_record_root, props);
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
    let id = tree.field_id("sup-bill-action");
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: "approve".to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "change", event, id);
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
    tree.text_of(0)
}

#[test]
fn bill_record_quantity_mismatch_hides_approval() {
    let matched = render(bill_record_root, bill_wire_props(true, false, 10_000, 170_000));
    assert_has(&matched, "INV-900");
    assert_has(&matched, "Review this bill");
    assert_has(&matched, "Approve");
    assert_has(&matched, "Return for correction");

    let mismatched = render(bill_record_root, bill_wire_props(false, false, 5_000, 170_000));
    assert_has(&mismatched, "INV-900");
    assert_has(&mismatched, "Review this bill");
    assert_has(&mismatched, "Record decision");
    assert_has(&mismatched, "Return for correction");
    assert_lacks(&mismatched, "Approve");

    let contradictory_denied =
        render(bill_record_root, bill_wire_props(false, false, 10_000, 170_000));
    assert_has(&contradictory_denied, "INV-900");
    assert_has(&contradictory_denied, "Return for correction");
    assert_lacks(&contradictory_denied, "Approve");

    let server_flag_short_line_denied =
        render(bill_record_root, bill_wire_props(true, false, 5_000, 170_000));
    assert_has(&server_flag_short_line_denied, "INV-900");
    assert_has(&server_flag_short_line_denied, "Return for correction");
    assert_lacks(&server_flag_short_line_denied, "Approve");
}

#[test]
fn bill_record_price_variance_keeps_approval_and_shows_variance_account() {
    let with_variance = render(bill_record_root, bill_wire_props(true, true, 10_000, 175_000));
    assert_has(&with_variance, "INV-900");
    assert_has(&with_variance, "Review this bill");
    assert_has(&with_variance, "Approve");
    assert_has(&with_variance, "Return for correction");
    let after_approve = bill_wire_text_after_approve(bill_wire_props(true, true, 10_000, 175_000));
    assert!(
        after_approve.contains("Variance account"),
        "missing variance account after approve in {after_approve:?}"
    );
    assert!(after_approve.contains("Office supplies"));

    let without_variance =
        bill_wire_text_after_approve(bill_wire_props(true, false, 10_000, 170_000));
    assert!(!without_variance.contains("Variance account"));
    assert!(!without_variance.contains("Office supplies"));
}

#[test]
fn stock_count_list_renders_rows() {
    let rendered = render(stock_count_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Stock counts");
    assert_has(&rendered, "SC-1");
    assert_has(&rendered, "Main · draft");
    assert_has(&rendered, "2027-01-15");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn stock_count_list_empty_shows_empty_state() {
    let rendered = render(stock_count_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No stock counts yet");
    assert_lacks(&rendered, "SC-1");
}

#[test]
fn stock_count_list_unauthorized_shows_sign_in() {
    let rendered = render(
        stock_count_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "SC-1");
}

#[test]
fn stock_count_record_renders_detail_and_lines() {
    let rendered = render(
        stock_count_record_root,
        props(Fake::sample(), "cnt1"),
    );
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Stock count");
    assert_has(&rendered, "SC-1");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "Main");
    assert_has(&rendered, "2027-01-15");
    assert_has(&rendered, "Cycle count January");
    assert_has(&rendered, "-60.00 THB");
    assert_has(&rendered, "Counted lines");
    assert_has(&rendered, "Chairs");
    assert_has(&rendered, "10 pcs on hand · 9 pcs counted");
    assert_has(&rendered, "Lot and serial count evidence");
    assert_has(&rendered, "LOT-1");
    assert_has(&rendered, "10 recorded · 9 counted · Adjusted");
    assert_has(&rendered, "Review decisions");
    assert_has(&rendered, "approve · Bee");
    assert_has(&rendered, "Verified · Reviewed version 2");
    assert_has(&rendered, "2027-01-15 00:00");
    assert_has(&rendered, "Activity");
    assert_has(&rendered, "inventory count submit");
    assert!(rendered.texts.iter().filter(|text| text.as_str() == "-60.00 THB").count() >= 2);
}

#[test]
fn stock_count_record_missing_shows_not_found() {
    let rendered = render(stock_count_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Stock count not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "SC-1");
}

#[test]
fn stock_count_record_unauthorized_shows_sign_in() {
    let rendered = render(
        stock_count_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "cnt1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "SC-1");
}

#[test]
fn stock_count_record_denied_and_cross_scope_overlay_suppress_data() {
    let authorized = render(
        stock_count_record_root,
        props(Fake::sample(), "cnt1"),
    );
    assert_has(&authorized, "SC-1");
    assert_has(&authorized, "Counted lines");
    assert_has(&authorized, "Chairs");
    assert_has(&authorized, "Count actions");
    assert_has(&authorized, "Record action");

    let denied = render(
        stock_count_record_root,
        props(Fake::failing(SupplyError::Forbidden), "cnt1"),
    );
    assert_has(&denied, "No permission");
    assert_lacks(&denied, "SC-1");
    assert_lacks(&denied, "Counted lines");
    assert_lacks(&denied, "Chairs");
    assert_lacks(&denied, "Count actions");
    assert_lacks(&denied, "Record action");

    let cross_scope = render(
        stock_count_record_root,
        props(Fake::empty(), "cnt1"),
    );
    assert_has(&cross_scope, "Stock count not found");
    assert_has(&cross_scope, "It may belong to another workspace");
    assert_lacks(&cross_scope, "SC-1");
    assert_lacks(&cross_scope, "Counted lines");
    assert_lacks(&cross_scope, "Chairs");
    assert_lacks(&cross_scope, "Count actions");
    assert_lacks(&cross_scope, "Record action");
}

#[test]
fn transfer_list_renders_rows() {
    let rendered = render(transfer_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Warehouse transfers");
    assert_has(&rendered, "TR-1");
    assert_has(&rendered, "Main · Branch · draft");
    assert_has(&rendered, "1,200.00 THB");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn transfer_list_empty_shows_empty_state() {
    let rendered = render(transfer_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No warehouse transfers yet");
    assert_lacks(&rendered, "TR-1");
}

#[test]
fn transfer_list_unauthorized_shows_sign_in() {
    let rendered = render(
        transfer_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "TR-1");
}

#[test]
fn transfer_record_renders_detail() {
    let rendered = render(transfer_record_root, props(Fake::sample(), "tr1"));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Warehouse transfer");
    assert_has(&rendered, "TR-1");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "Main");
    assert_has(&rendered, "Branch");
    assert_has(&rendered, "2027-01-20");
    assert_has(&rendered, "Restock branch shelves");
    assert_has(&rendered, "handover");
    assert_has(&rendered, "1,200.00 THB");
}

#[test]
fn transfer_record_missing_shows_not_found() {
    let rendered = render(transfer_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Warehouse transfer not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "TR-1");
}

#[test]
fn transfer_record_unauthorized_shows_sign_in() {
    let rendered = render(
        transfer_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "tr1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "TR-1");
}

#[test]
fn transit_list_renders_rows() {
    let rendered = render(transit_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Stock in transit");
    assert_has(&rendered, "TNT-1");
    assert_has(&rendered, "Main · Branch · in_transit");
    assert_has(&rendered, "2027-01-27");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn transit_list_empty_shows_empty_state() {
    let rendered = render(transit_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No staged transport records yet");
    assert_lacks(&rendered, "TNT-1");
}

#[test]
fn transit_list_unauthorized_shows_sign_in() {
    let rendered = render(
        transit_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "TNT-1");
}

#[test]
fn transit_record_renders_detail_and_outcome_forms() {
    let rendered = render(transit_record_root, props(Fake::sample(), "transit1"));
    assert_has(&rendered, "Supply · acme");
    assert_has(&rendered, "Transport");
    assert_has(&rendered, "TNT-1");
    assert_has(&rendered, "in_transit");
    assert_has(&rendered, "Main → Branch");
    assert_has(&rendered, "TRK-1");
    assert_has(&rendered, "SKU-1 · Widget");
    assert_has(&rendered, "LOT-1");
    assert_has(&rendered, "loss_requested");
    assert_has(&rendered, "Record receiving outcome");
    assert_has(&rendered, "Independent discrepancy review");
    assert_lacks(&rendered, "Confirm physical dispatch");
}

#[test]
fn transit_record_missing_shows_not_found() {
    let rendered = render(transit_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Transport record not found");
    assert_has(&rendered, "It may belong to another workspace");
    assert_lacks(&rendered, "TNT-1");
}

#[test]
fn transit_record_unauthorized_shows_sign_in() {
    let rendered = render(
        transit_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "transit1"),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "TNT-1");
}

#[test]
fn landed_record_authorized_detail_and_denied_states_suppress_action() {
    let authorized = render(landed_record_root, props(Fake::sample(), "cost-1"));
    assert_has(&authorized, "Landed cost");
    assert_has(&authorized, "LC-1");
    assert_has(&authorized, "PO-1");
    assert_has(&authorized, "GR-1");
    assert_has(&authorized, "submitted");
    assert_has(&authorized, "12.50 THB");
    assert_has(&authorized, "2026-12-20");
    assert_has(&authorized, "Allocation");
    assert_has(&authorized, "Freight for receipt");
    assert_has(&authorized, "quantity");
    assert_has(&authorized, "600.00 THB");
    assert_has(&authorized, "Lot and serial allocation");
    assert_has(&authorized, "Serial SN-9");
    assert_has(&authorized, "450.00 THB");
    assert_has(&authorized, "Audit history");
    assert_has(&authorized, "cost submitted");
    assert_has(&authorized, "2025-12-17 19:33");
    assert_lacks(&authorized, "1970-01-21 10:33");
    assert_has(&authorized, "Freight received");
    assert_has(&authorized, "Chairs");
    assert_has(&authorized, "Review landed cost");
    assert_has(&authorized, "Record action");
    assert_has(&authorized, "Approve");
    assert_has(&authorized, "Reject");
    assert_has(&authorized, "Cancel");

    let mut finished = Fake::sample();
    finished.landed_detail = Some(sample_landed_detail("posted", 2));
    let rendered = render(landed_record_root, props(finished, "cost-1"));
    assert_has(&rendered, "LC-1");
    assert_has(&rendered, "posted");
    assert_has(&rendered, "This landed cost is finished and cannot change state.");
    assert_lacks(&rendered, "Record action");
    assert_lacks(&rendered, "Approve");
    assert_lacks(&rendered, "Reject");
    assert_lacks(&rendered, "Cancel");

    let missing = render(landed_record_root, props(Fake::sample(), "gone"));
    assert_has(&missing, "Landed cost not found");
    assert_has(&missing, "It may belong to another workspace");
    assert_lacks(&missing, "LC-1");
    assert_lacks(&missing, "Record action");

    let forbidden = render(
        landed_record_root,
        props(Fake::failing(SupplyError::Forbidden), "cost-1"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "LC-1");
    assert_lacks(&forbidden, "Freight for receipt");
    assert_lacks(&forbidden, "Lot and serial allocation");
    assert_lacks(&forbidden, "Serial SN-9");
    assert_lacks(&forbidden, "450.00 THB");
    assert_lacks(&forbidden, "Audit history");
    assert_lacks(&forbidden, "Freight received");
    assert_lacks(&forbidden, "Review landed cost");
    assert_lacks(&forbidden, "Record action");

    let unauthorized = render(
        landed_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "cost-1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "LC-1");
    assert_lacks(&unauthorized, "Lot and serial allocation");
    assert_lacks(&unauthorized, "Audit history");

    let pending = render(landed_record_root, props(Fake::hanging(), "cost-1"));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "LC-1");
    assert_lacks(&pending, "Lot and serial allocation");
    assert_lacks(&pending, "Audit history");
    assert_lacks(&pending, "Record action");
}

#[test]
fn reorder_record_section_rendered_denied_loading_unknown_and_missing_suppress_policy() {
    let found_fake = Fake::sample();
    let found_calls = found_fake.reorder_calls.clone();
    let found = render(
        reorder_section_root,
        section_props(found_fake, "reorder-1", "overview"),
    );
    assert!(
        found_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        found.texts
    );
    assert_has(&found, "Reorder policy");
    assert_has(&found, "SKU-1");
    assert_has(&found, "Chairs");
    assert_has(&found, "Main");
    assert_has(&found, "pending");
    assert_has(&found, "5 pcs");
    assert_has(&found, "8 pcs");
    assert_has(&found, "user1");
    assert_has(&found, "Last review: Monthly review");

    let history_fake = Fake::sample();
    let history_calls = history_fake.reorder_calls.clone();
    let history = render(
        reorder_section_root,
        section_props(history_fake, "reorder-1", "history"),
    );
    assert_eq!(history_calls.load(Ordering::Relaxed), 0);
    assert_has(&history, "Reorder policy section not found");
    assert_lacks(&history, "SKU-1");
    assert_lacks(&history, "Chairs");
    assert_lacks(&history, "Current point");

    let missing = render(
        reorder_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&missing, "Reorder policy not found");
    assert_lacks(&missing, "SKU-1");
    assert_lacks(&missing, "Chairs");
    assert_lacks(&missing, "Current point");

    let forbidden = render(
        reorder_section_root,
        section_props(Fake::failing(SupplyError::Forbidden), "reorder-1", "overview"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "SKU-1");
    assert_lacks(&forbidden, "Chairs");
    assert_lacks(&forbidden, "Current point");

    let unauthorized = render(
        reorder_section_root,
        section_props(
            Fake::failing(SupplyError::Unauthorized),
            "reorder-1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "Chairs");
    assert_lacks(&unauthorized, "Current point");

    let pending = render(
        reorder_section_root,
        section_props(Fake::hanging(), "reorder-1", "overview"),
    );
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Chairs");
    assert_lacks(&pending, "Current point");
}

#[test]
fn transfer_record_authorized_action_and_stale_finished_suppress_transition() {
    let authorized = render(transfer_record_root, props(Fake::sample(), "tr1"));
    assert_has(&authorized, "TR-1");
    assert_has(&authorized, "Transfer actions");
    assert_has(&authorized, "Submit for review");
    assert_has(&authorized, "Cancel transfer");
    assert_has(&authorized, "Record action");

    let mut stale = Fake::sample();
    stale.transfers[0].version = 0;
    let rendered = render(transfer_record_root, props(stale, "tr1"));
    assert_has(&rendered, "TR-1");
    assert_has(&rendered, "draft");
    assert_has(&rendered, "This transfer is finished and cannot change state.");
    assert_lacks(&rendered, "Submit for review");
    assert_lacks(&rendered, "Cancel transfer");
    assert_lacks(&rendered, "Record action");

    let mut finished = Fake::sample();
    finished.transfers[0].status = "posted".to_owned();
    let rendered = render(transfer_record_root, props(finished, "tr1"));
    assert_has(&rendered, "TR-1");
    assert_has(&rendered, "posted");
    assert_has(&rendered, "This transfer is finished and cannot change state.");
    assert_lacks(&rendered, "Record action");

    let forbidden = render(
        transfer_record_root,
        props(Fake::failing(SupplyError::Forbidden), "tr1"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "TR-1");
    assert_lacks(&forbidden, "Transfer actions");
    assert_lacks(&forbidden, "Record action");
}

#[test]
fn rfq_act_rendered_pending_same_frame_cross_action_and_stale_single_transition() {
    let mut fake = Fake::sample();
    fake.act_hang = true;
    let calls = fake.act_calls.clone();
    let ids = fake.act_ids.clone();
    let kinds = fake.act_kinds.clone();
    let keys = fake.act_keys.clone();
    let mut live = Live::start(fake);
    assert!(live.showing("Record decision"));
    assert!(live.showing("Record quotation"));
    live.fill("sup-rfq-act-reason", "input", "Submit award for review");
    live.fill("sup-rfq-offer-supplier", "change", "sup1");
    live.fill("sup-rfq-offer-reference", "input", "QT-2027-1");
    live.fill("sup-rfq-offer-evidence", "input", "Terms and evidence notes");
    live.fill("sup-rfq-offer-arrival", "change", "2027-02-01");
    live.fill("sup-rfq-offer-valid", "change", "2027-02-20");
    live.fill("sup-rfq-offer-price-0", "input", "10.00");
    live.click_raw("Record decision");
    live.click_raw("Record quotation");
    live.click_raw("Record decision");
    live.settle();
    assert!(live.showing("Recording…"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(ids.lock().unwrap().clone(), vec!["rfq1".to_owned()]);
    assert_eq!(kinds.lock().unwrap().clone(), vec!["transition".to_owned()]);
    assert_eq!(keys.lock().unwrap().len(), 1);
    live.click("Recording…");
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    live.flip();
    assert!(live.showing("Laptops"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(live.showing("Record decision"));
    live.fill("sup-rfq-act-reason", "input", "Submit award for review");
    live.click("Record decision");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    assert_eq!(
        ids.lock().unwrap().clone(),
        vec!["rfq1".to_owned(), "rfq2".to_owned()]
    );
    assert_eq!(
        kinds.lock().unwrap().clone(),
        vec!["transition".to_owned(), "transition".to_owned()]
    );
    let recorded_keys = keys.lock().unwrap().clone();
    assert_eq!(recorded_keys.len(), 2);
    assert_ne!(recorded_keys[0], recorded_keys[1]);
}

#[test]
fn rfq_act_rendered_unknown_outcome_replays_held_key_without_new_side_effect() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Unavailable(
        "Network outcome unknown".to_owned(),
    ));
    let calls = fake.act_calls.clone();
    let ids = fake.act_ids.clone();
    let kinds = fake.act_kinds.clone();
    let keys = fake.act_keys.clone();
    let mut live = Live::start(fake);
    live.fill("sup-rfq-act-reason", "input", "Submit award for review");
    live.click("Record decision");
    assert!(live.showing("Network outcome unknown"));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    live.click("Record quotation");
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    live.click("Record decision");
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(
        ids.lock().unwrap().clone(),
        vec![
            "rfq1".to_owned(),
            "rfq1".to_owned(),
            "rfq1".to_owned()
        ]
    );
    assert_eq!(
        kinds.lock().unwrap().clone(),
        vec![
            "transition".to_owned(),
            "transition".to_owned(),
            "transition".to_owned()
        ]
    );
    let recorded_keys = keys.lock().unwrap().clone();
    assert_eq!(recorded_keys.len(), 3);
    assert!(recorded_keys.iter().all(|key| key == &recorded_keys[0]));
    assert!(live.showing("Network outcome unknown"));
}

#[test]
fn rfq_act_deferred_resolution_after_port_switch_never_presents_old_error_and_new_action_stays_scoped() {
    let gate = Arc::new(Gate::new());
    let mut old = Fake::sample();
    old.act_deferred.lock().unwrap().replace(DeferredAct {
        gate: gate.clone(),
        error: Some(SupplyError::Unavailable(
            "Old session outcome unknown".to_owned(),
        )),
    });
    let old_calls = old.act_calls.clone();
    let old_ids = old.act_ids.clone();
    let old_keys = old.act_keys.clone();
    let mut new = Fake::sample();
    new.rfqs[1].title = "Port B laptops".to_owned();
    let new_calls = new.act_calls.clone();
    let new_ids = new.act_ids.clone();
    let new_kinds = new.act_kinds.clone();
    let new_keys = new.act_keys.clone();
    let mut live = Live::start_two(old, new);
    assert!(live.showing("Office chairs"));
    assert!(live.showing("Record decision"));
    live.fill("sup-rfq-act-reason", "input", "Submit award for review");
    live.click("Record decision");
    assert!(live.showing("Recording…"));
    assert_eq!(old_calls.load(Ordering::Relaxed), 1);
    assert_eq!(old_ids.lock().unwrap().clone(), vec!["rfq1".to_owned()]);
    live.switch_port();
    assert!(live.showing("Port B laptops"));
    assert!(!live.showing("Office chairs"));
    assert!(live.showing("Record decision"));
    gate.release();
    live.settle();
    assert!(live.showing("Port B laptops"));
    assert!(!live.showing("Office chairs"));
    assert!(!live.showing("Old session outcome unknown"));
    assert!(!live.showing("Sign-in required"));
    assert!(!live.showing("Recording…"));
    live.fill("sup-rfq-act-reason", "input", "Submit award for review");
    live.click("Record decision");
    assert!(live.showing("Request updated"));
    assert_eq!(old_calls.load(Ordering::Relaxed), 1);
    assert_eq!(old_ids.lock().unwrap().clone(), vec!["rfq1".to_owned()]);
    assert_eq!(new_calls.load(Ordering::Relaxed), 1);
    assert_eq!(new_ids.lock().unwrap().clone(), vec!["rfq2".to_owned()]);
    assert_eq!(
        new_kinds.lock().unwrap().clone(),
        vec!["transition".to_owned()]
    );
    let held_old = old_keys.lock().unwrap().clone();
    let held_new = new_keys.lock().unwrap().clone();
    assert_eq!(held_old.len(), 1);
    assert_eq!(held_new.len(), 1);
    assert_ne!(held_old[0], held_new[0]);
}

#[test]
fn stock_position_record_rendered_allowed_detail_and_wrong_id_rejected() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.avail_calls.clone();
    let allowed = render(stock_pos_root, stock_pos_props(allowed_fake, "wh1", "prod1"));
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Stock position");
    assert_has(&allowed, "SKU-1");
    assert_has(&allowed, "Chairs");
    assert_has(&allowed, "Main");
    assert_has(&allowed, "10 pcs");
    assert_has(&allowed, "2 pcs");
    assert_has(&allowed, "8 pcs");
    assert!(allowed.exact("600"), "{:?}", allowed.texts);
    assert_lacks(&allowed, "Stock position not found");
    assert_lacks(&allowed, "Stock position section not found");

    let wrong_product = render(
        stock_pos_root,
        stock_pos_props(Fake::sample(), "wh1", "prod-gone"),
    );
    assert_has(&wrong_product, "Stock position not found");
    assert_lacks(&wrong_product, "SKU-1");
    assert_lacks(&wrong_product, "Chairs");
    assert_lacks(&wrong_product, "8 pcs");

    let wrong_warehouse = render(
        stock_pos_root,
        stock_pos_props(Fake::sample(), "wh-gone", "prod1"),
    );
    assert_has(&wrong_warehouse, "Stock position not found");
    assert_lacks(&wrong_warehouse, "SKU-1");
    assert_lacks(&wrong_warehouse, "Chairs");
    assert_lacks(&wrong_warehouse, "8 pcs");
}

#[test]
fn stock_register_list_rendered_allowed_and_wrong_tenant_rejected() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.register_calls.clone();
    let allowed = render(stock_register_list_root, props(allowed_fake, ""));
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Stock register");
    assert_has(
        &allowed,
        "THB · tracked 10 · lots 12 · tracked value 600.00 THB · lot value 99.00 THB · Reconciled",
    );
    assert_has(&allowed, "Stock");
    assert_has(&allowed, "Chairs");
    assert_has(&allowed, "Main · SKU-1");
    assert_has(&allowed, "8 pcs");
    assert_has(&allowed, "Lots");
    assert_has(&allowed, "LOT-1");
    assert_has(&allowed, "SKU-1 · Main · active");
    assert_has(&allowed, "Counts");
    assert_has(&allowed, "SC-1");
    assert_has(&allowed, "Main · draft · 2027-01-15");
    assert_has(&allowed, "-60.00 THB");
    assert_lacks(&allowed, "No stock register entries");
    assert_lacks(&allowed, "No permission");
    assert_lacks(&allowed, "Sign-in required");

    let forbidden = render(
        stock_register_list_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "permission");
    assert_lacks(&forbidden, "Chairs");
    assert_lacks(&forbidden, "LOT-1");
    assert_lacks(&forbidden, "SC-1");
    assert_lacks(&forbidden, "Reconciled");

    let unauthorized = render(
        stock_register_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "Chairs");
    assert_lacks(&unauthorized, "LOT-1");
    assert_lacks(&unauthorized, "SC-1");

    let empty = render(stock_register_list_root, props(Fake::empty(), ""));
    assert_has(&empty, "Stock register");
    assert_has(&empty, "No stock register entries");
    assert_lacks(&empty, "Chairs");
    assert_lacks(&empty, "LOT-1");
    assert_lacks(&empty, "SC-1");

    let pending = render(stock_register_list_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Chairs");
    assert_lacks(&pending, "LOT-1");
    assert_lacks(&pending, "SC-1");
}

#[test]
fn warehouse_record_section_rendered_allowed_detail_and_rejections() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.warehouse_calls.clone();
    let allowed = render(
        warehouse_section_root,
        section_props(allowed_fake, "wh1", "overview"),
    );
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Warehouse wh1");
    assert_has(&allowed, "WH1");
    assert_has(&allowed, "Central warehouse");
    assert_has(&allowed, "branch-1");
    assert!(allowed.exact("active"), "{:?}", allowed.texts);
    assert!(allowed.exact("2"), "{:?}", allowed.texts);
    assert_lacks(&allowed, "Warehouse not found");
    assert_lacks(&allowed, "Warehouse section not found");

    let wrong_id = render(
        warehouse_section_root,
        section_props(Fake::sample(), "wh-gone", "overview"),
    );
    assert_has(&wrong_id, "Warehouse not found");
    assert_lacks(&wrong_id, "WH1");
    assert_lacks(&wrong_id, "Central warehouse");
    assert_lacks(&wrong_id, "branch-1");
    assert_lacks(&wrong_id, "Warehouse section not found");

    let bogus_fake = Fake::sample();
    let bogus_calls = bogus_fake.warehouse_calls.clone();
    let bogus = render(
        warehouse_section_root,
        section_props(bogus_fake, "wh1", "history"),
    );
    assert_eq!(bogus_calls.load(Ordering::Relaxed), 0, "{:?}", bogus.texts);
    assert_has(&bogus, "Warehouse section not found");
    assert_lacks(&bogus, "Warehouse not found");
    assert_lacks(&bogus, "WH1");
    assert_lacks(&bogus, "Central warehouse");
    assert_lacks(&bogus, "branch-1");

    let forbidden = render(
        warehouse_section_root,
        section_props(Fake::failing(SupplyError::Forbidden), "wh1", "overview"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Warehouse not found");
    assert_lacks(&forbidden, "Warehouse section not found");
    assert_lacks(&forbidden, "WH1");
    assert_lacks(&forbidden, "Central warehouse");
    assert_lacks(&forbidden, "branch-1");

    let unauthorized = render(
        warehouse_section_root,
        section_props(
            Fake::failing(SupplyError::Unauthorized),
            "wh1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "Warehouse not found");
    assert_lacks(&unauthorized, "WH1");
    assert_lacks(&unauthorized, "Central warehouse");
    assert_lacks(&unauthorized, "branch-1");
}

#[test]
fn product_record_rendered_allowed_detail_and_rejections() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.product_calls.clone();
    let allowed = render(
        product_record_root,
        props(allowed_fake, "prod-1"),
    );
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Product prod-1");
    assert_has(&allowed, "SKU-P1");
    assert_has(&allowed, "Inspection gauge");
    assert_has(&allowed, "pcs");
    assert_has(&allowed, "lot");
    assert_has(&allowed, "goods");
    assert_lacks(&allowed, "Product not found");
    assert_lacks(&allowed, "No permission");
    assert_lacks(&allowed, "Sign-in required");

    let wrong_id = render(
        product_record_root,
        props(Fake::sample(), "prod-gone"),
    );
    assert_has(&wrong_id, "Product prod-gone");
    assert_has(&wrong_id, "Product not found");
    assert_lacks(&wrong_id, "SKU-P1");
    assert_lacks(&wrong_id, "Inspection gauge");

    let forbidden = render(
        product_record_root,
        props(Fake::failing(SupplyError::Forbidden), "prod-1"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Product not found");
    assert_lacks(&forbidden, "SKU-P1");
    assert_lacks(&forbidden, "Inspection gauge");

    let unauthorized = render(
        product_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "prod-1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "Product not found");
    assert_lacks(&unauthorized, "SKU-P1");
    assert_lacks(&unauthorized, "Inspection gauge");

    let pending = render(
        product_record_root,
        props(Fake::hanging(), "prod-1"),
    );
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Product not found");
    assert_lacks(&pending, "SKU-P1");
    assert_lacks(&pending, "Inspection gauge");
}

#[test]
fn product_list_rendered_allowed_record_and_rejections() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.product_calls.clone();
    let allowed = render(product_list_root, props(allowed_fake, ""));
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Products");
    assert_has(&allowed, "Inspection gauge");
    assert_has(&allowed, "SKU-P1 · active");
    assert_has(&allowed, "12.50 THB");
    assert_lacks(&allowed, "No products yet");
    assert_lacks(&allowed, "Product not found");
    assert_lacks(&allowed, "No permission");
    assert_lacks(&allowed, "Sign-in required");

    let wrong_tenant = render(product_list_root, props(Fake::empty(), ""));
    assert_has(&wrong_tenant, "Products");
    assert_has(&wrong_tenant, "No products yet");
    assert_lacks(&wrong_tenant, "Inspection gauge");
    assert_lacks(&wrong_tenant, "SKU-P1 · active");
    assert_lacks(&wrong_tenant, "12.50 THB");

    let forbidden = render(
        product_list_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_has(&forbidden, "permission to do this in this workspace");
    assert_lacks(&forbidden, "No products yet");
    assert_lacks(&forbidden, "Inspection gauge");
    assert_lacks(&forbidden, "SKU-P1 · active");
    assert_lacks(&forbidden, "12.50 THB");

    let unauthorized = render(
        product_list_root,
        props(Fake::failing(SupplyError::Unauthorized), ""),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "No products yet");
    assert_lacks(&unauthorized, "Inspection gauge");
    assert_lacks(&unauthorized, "SKU-P1 · active");
    assert_lacks(&unauthorized, "12.50 THB");

    let pending = render(product_list_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "No products yet");
    assert_lacks(&pending, "Inspection gauge");
    assert_lacks(&pending, "SKU-P1 · active");
    assert_lacks(&pending, "12.50 THB");
}

#[test]
fn quality_hold_record_rendered_allowed_detail_and_rejections() {
    let allowed = render(
        quality_hold_record_root,
        props(Fake::sample(), "hold-1"),
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "Quality hold");
    assert_has(&allowed, "Quality widget");
    assert_has(&allowed, "Main warehouse");
    assert_has(&allowed, "held");
    assert_has(&allowed, "2027-03-04");
    assert_has(&allowed, "Damaged packaging");
    assert_has(&allowed, "Inspect the held stock");
    assert_has(&allowed, "Inspections");
    assert_has(&allowed, "Crushed corner found");
    assert_has(&allowed, "user1");
    assert_has(&allowed, "Cancellation history");
    assert_has(&allowed, "No cancellation history for this hold yet");
    assert_lacks(&allowed, "Quality hold not found");
    assert_lacks(&allowed, "No permission");
    assert_lacks(&allowed, "Sign-in required");

    let wrong_id = render(
        quality_hold_record_root,
        props(Fake::sample(), "hold-gone"),
    );
    assert_has(&wrong_id, "Quality hold not found");
    assert_has(&wrong_id, "It may belong to another workspace");
    assert_lacks(&wrong_id, "Quality widget");
    assert_lacks(&wrong_id, "Damaged packaging");
    assert_lacks(&wrong_id, "Crushed corner found");
    assert_lacks(&wrong_id, "2027-03-04");
    assert_lacks(&wrong_id, "Inspect the held stock");

    let wrong_tenant = render(
        quality_hold_record_root,
        props(Fake::empty(), "hold-1"),
    );
    assert_has(&wrong_tenant, "Quality hold not found");
    assert_has(&wrong_tenant, "It may belong to another workspace");
    assert_lacks(&wrong_tenant, "Quality widget");
    assert_lacks(&wrong_tenant, "Damaged packaging");
    assert_lacks(&wrong_tenant, "Crushed corner found");
    assert_lacks(&wrong_tenant, "2027-03-04");
    assert_lacks(&wrong_tenant, "Inspect the held stock");

    let forbidden = render(
        quality_hold_record_root,
        props(Fake::failing(SupplyError::Forbidden), "hold-1"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Quality hold not found");
    assert_lacks(&forbidden, "Quality widget");
    assert_lacks(&forbidden, "Damaged packaging");
    assert_lacks(&forbidden, "Crushed corner found");

    let unauthorized = render(
        quality_hold_record_root,
        props(Fake::failing(SupplyError::Unauthorized), "hold-1"),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "Quality hold not found");
    assert_lacks(&unauthorized, "Quality widget");
    assert_lacks(&unauthorized, "Damaged packaging");
    assert_lacks(&unauthorized, "Crushed corner found");

    let pending = render(
        quality_hold_record_root,
        props(Fake::hanging(), "hold-1"),
    );
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "Quality hold not found");
    assert_lacks(&pending, "Quality widget");
    assert_lacks(&pending, "Damaged packaging");
    assert_lacks(&pending, "Crushed corner found");
}

#[test]
fn landed_cost_section_route_allow_deny_failure_t_d428635137a8() {
    let allowed = render(
        landed_section_root,
        section_props(Fake::sample(), "cost-1", "overview"),
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "LC-1");
    assert_has(&allowed, "Allocation");
    assert_has(&allowed, "Lot and serial allocation");
    assert_has(&allowed, "Serial SN-9");
    assert_has(&allowed, "Audit history");
    assert_has(&allowed, "Review landed cost");
    assert_has(&allowed, "Record action");

    let unknown = render(
        landed_section_root,
        section_props(Fake::sample(), "cost-1", "history"),
    );
    assert_has(&unknown, "Landed cost section not found");
    assert_lacks(&unknown, "LC-1");
    assert_lacks(&unknown, "Allocation");
    assert_lacks(&unknown, "Review landed cost");
    assert_lacks(&unknown, "Record action");

    let forbidden = render(
        landed_section_root,
        section_props(Fake::failing(SupplyError::Forbidden), "cost-1", "overview"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "LC-1");
    assert_lacks(&forbidden, "Lot and serial allocation");
    assert_lacks(&forbidden, "Audit history");
    assert_lacks(&forbidden, "Record action");

    let failed = render(
        landed_section_root,
        section_props(
            Fake::failing(SupplyError::Unavailable(
                "landed cost service unavailable".to_owned(),
            )),
            "cost-1",
            "overview",
        ),
    );
    assert_has(&failed, "landed cost service unavailable");
    assert_lacks(&failed, "LC-1");
    assert_lacks(&failed, "Lot and serial allocation");
    assert_lacks(&failed, "Audit history");
    assert_lacks(&failed, "Record action");
}

#[test]
fn landed_cost_record_pane_default_section_t_27ee1c95b299() {
    let pane = render(
        landed_section_root,
        section_props(Fake::sample(), "cost-1", ""),
    );
    assert_has(&pane, "Supply · acme");
    assert_has(&pane, "LC-1");
    assert_has(&pane, "Allocation");
    assert_has(&pane, "Audit history");
    assert_has(&pane, "Review landed cost");

    let denied = render(
        landed_section_root,
        section_props(
            Fake::failing(SupplyError::Unauthorized),
            "cost-1",
            "",
        ),
    );
    assert_has(&denied, "Sign-in required");
    assert_lacks(&denied, "LC-1");
    assert_lacks(&denied, "Allocation");
    assert_lacks(&denied, "Audit history");
    assert_lacks(&denied, "Record action");
}

#[test]
fn transfer_list_deny_and_failure_t_cca7c10baae2() {
    let forbidden = render(
        transfer_list_root,
        props(Fake::failing(SupplyError::Forbidden), ""),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "TR-1");
    assert_lacks(&forbidden, "No warehouse transfers yet");

    let failed = render(
        transfer_list_root,
        props(
            Fake::failing(SupplyError::Unavailable(
                "transfer service unavailable".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&failed, "transfer service unavailable");
    assert_lacks(&failed, "TR-1");
    assert_lacks(&failed, "No warehouse transfers yet");

    let pending = render(transfer_list_root, props(Fake::hanging(), ""));
    assert_has(&pending, "Loading…");
    assert_lacks(&pending, "TR-1");
    assert_lacks(&pending, "No warehouse transfers yet");
}

#[test]
fn quality_hold_record_load_failure_t_a2414aa59140() {
    let failed = render(
        quality_hold_record_root,
        props(
            Fake::failing(SupplyError::Unavailable(
                "quality service unavailable".to_owned(),
            )),
            "hold-1",
        ),
    );
    assert_has(&failed, "quality service unavailable");
    assert_lacks(&failed, "Quality hold not found");
    assert_lacks(&failed, "Quality widget");
    assert_lacks(&failed, "Damaged packaging");
    assert_lacks(&failed, "Crushed corner found");
    assert_lacks(&failed, "Inspections");

    let missing = render(
        quality_hold_record_root,
        props(Fake::failing(SupplyError::NotFound), "hold-1"),
    );
    assert_has(&missing, "That record was not found.");
    assert_lacks(&missing, "Quality widget");
    assert_lacks(&missing, "Damaged packaging");
    assert_lacks(&missing, "Crushed corner found");
    assert_lacks(&missing, "Inspections");
}

#[test]
fn reorder_record_cross_holding_and_failure_t_689fbff467b0() {
    let cross_holding = render(
        reorder_section_root,
        section_props(Fake::empty(), "reorder-1", "overview"),
    );
    assert_has(&cross_holding, "Reorder policy not found");
    assert_lacks(&cross_holding, "SKU-1");
    assert_lacks(&cross_holding, "Chairs");
    assert_lacks(&cross_holding, "Current point");

    let failed = render(
        reorder_section_root,
        section_props(
            Fake::failing(SupplyError::Unavailable(
                "reorder service unavailable".to_owned(),
            )),
            "reorder-1",
            "overview",
        ),
    );
    assert_has(&failed, "reorder service unavailable");
    assert_lacks(&failed, "No permission");
    assert_lacks(&failed, "Sign-in required");
    assert_lacks(&failed, "SKU-1");
    assert_lacks(&failed, "Chairs");
    assert_lacks(&failed, "Current point");

    let default_section = render(
        reorder_section_root,
        section_props(Fake::sample(), "reorder-1", ""),
    );
    assert_has(&default_section, "Reorder policy");
    assert_has(&default_section, "SKU-1");
    assert_has(&default_section, "Chairs");
    assert_has(&default_section, "Current point");
}

#[test]
fn stock_count_section_route_allow_and_failure_t_d6b9c6206604() {
    let allowed = render(
        stock_count_section_root,
        section_props(Fake::sample(), "cnt1", ""),
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "SC-1");
    assert_has(&allowed, "Counted lines");
    assert_has(&allowed, "Chairs");
    assert_has(&allowed, "Count actions");
    assert_has(&allowed, "Record action");

    let unknown = render(
        stock_count_section_root,
        section_props(Fake::sample(), "cnt1", "history"),
    );
    assert_has(&unknown, "Stock count section not found");
    assert_lacks(&unknown, "SC-1");
    assert_lacks(&unknown, "Chairs");
    assert_lacks(&unknown, "Counted lines");
    assert_lacks(&unknown, "Record action");

    let failed = render(
        stock_count_section_root,
        section_props(
            Fake::failing(SupplyError::Unavailable(
                "stock count service unavailable".to_owned(),
            )),
            "cnt1",
            "overview",
        ),
    );
    assert_has(&failed, "stock count service unavailable");
    assert_lacks(&failed, "SC-1");
    assert_lacks(&failed, "Chairs");
    assert_lacks(&failed, "Counted lines");
    assert_lacks(&failed, "Record action");

    let mut held_fake = Fake::sample();
    held_fake.held = true;
    let held = render(
        stock_count_section_root,
        section_props(held_fake, "cnt1", "overview"),
    );
    assert_has(&held, "SC-1");
    assert_has(&held, "Chairs");
    assert_has(
        &held,
        "This count is under a quality hold. Use the quality disposition workflow for controlled stock.",
    );
}

#[derive(Clone)]
struct TransitNavProps {
    port: Port,
    gate: Arc<AtomicBool>,
}

impl PartialEq for TransitNavProps {
    fn eq(&self, other: &Self) -> bool {
        self.port == other.port && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn transit_nav_root(props: TransitNavProps) -> Element {
    let section = if props.gate.load(Ordering::Relaxed) {
        "history"
    } else {
        "overview"
    };
    TransitRecordSection(
        props.port.0,
        "acme".to_owned(),
        "transit1".to_owned(),
        section.to_owned(),
    )
}

fn settle_transit_nav(dom: &mut VirtualDom, tree: &mut Tree) {
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

#[test]
fn transit_record_section_rendered_unknown_fails_closed_without_stale_record_after_navigation() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.transit_calls.clone();
    let allowed = render(
        transit_section_root,
        section_props(allowed_fake, "transit1", "overview"),
    );
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supply · acme");
    assert_has(&allowed, "TNT-1");
    assert_has(&allowed, "TRK-1");
    assert_has(&allowed, "SKU-1 · Widget");
    assert_has(&allowed, "LOT-1");
    assert_has(&allowed, "loss_requested");
    assert_has(&allowed, "Record receiving outcome");
    assert_lacks(&allowed, "Stock in transit section not found");
    assert_lacks(&allowed, "Transport record not found");

    let default_section = render(
        transit_section_root,
        section_props(Fake::sample(), "transit1", ""),
    );
    assert_has(&default_section, "TNT-1");
    assert_has(&default_section, "Record receiving outcome");
    assert_lacks(&default_section, "Stock in transit section not found");

    let unknown_fake = Fake::sample();
    let unknown_calls = unknown_fake.transit_calls.clone();
    let unknown = render(
        transit_section_root,
        section_props(unknown_fake, "transit1", "history"),
    );
    assert_eq!(unknown_calls.load(Ordering::Relaxed), 0, "{:?}", unknown.texts);
    assert_has(&unknown, "Stock in transit section not found");
    assert_lacks(&unknown, "Transport record not found");
    assert_lacks(&unknown, "No permission");
    assert_lacks(&unknown, "TNT-1");
    assert_lacks(&unknown, "TRK-1");
    assert_lacks(&unknown, "Widget");
    assert_lacks(&unknown, "LOT-1");
    assert_lacks(&unknown, "loss_requested");
    assert_lacks(&unknown, "Record receiving outcome");

    let denied_fake = Fake::failing(SupplyError::Forbidden);
    let denied_calls = denied_fake.transit_calls.clone();
    let denied_unknown = render(
        transit_section_root,
        section_props(denied_fake, "transit1", "bogus"),
    );
    assert_eq!(
        denied_calls.load(Ordering::Relaxed),
        0,
        "{:?}",
        denied_unknown.texts
    );
    assert_has(&denied_unknown, "Stock in transit section not found");
    assert_lacks(&denied_unknown, "No permission");
    assert_lacks(&denied_unknown, "TNT-1");

    let missing = render(
        transit_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&missing, "Transport record not found");
    assert_lacks(&missing, "Stock in transit section not found");
    assert_lacks(&missing, "TNT-1");

    let nav_fake = Fake::sample();
    let nav_calls = nav_fake.transit_calls.clone();
    let gate = Arc::new(AtomicBool::new(false));
    install_converter();
    let mut dom = VirtualDom::new_with_props(
        transit_nav_root,
        TransitNavProps {
            port: Port(Arc::new(nav_fake)),
            gate: gate.clone(),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    settle_transit_nav(&mut dom, &mut tree);
    let before = tree.text_of(0);
    assert!(before.contains("TNT-1"), "{before:?}");
    assert!(before.contains("Record receiving outcome"), "{before:?}");
    let calls_before = nav_calls.load(Ordering::Relaxed);
    assert!(calls_before >= 1, "{before:?}");

    gate.store(true, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_transit_nav(&mut dom, &mut tree);
    let after = tree.text_of(0);
    assert!(after.contains("Stock in transit section not found"), "{after:?}");
    assert!(!after.contains("TNT-1"), "{after:?}");
    assert!(!after.contains("TRK-1"), "{after:?}");
    assert!(!after.contains("Widget"), "{after:?}");
    assert!(!after.contains("LOT-1"), "{after:?}");
    assert!(!after.contains("loss_requested"), "{after:?}");
    assert!(!after.contains("Record receiving outcome"), "{after:?}");
    assert_eq!(nav_calls.load(Ordering::Relaxed), calls_before, "{after:?}");

    gate.store(false, Ordering::Relaxed);
    dom.mark_all_dirty();
    settle_transit_nav(&mut dom, &mut tree);
    let back = tree.text_of(0);
    assert!(back.contains("TNT-1"), "{back:?}");
    assert!(back.contains("Record receiving outcome"), "{back:?}");
    assert!(!back.contains("Stock in transit section not found"), "{back:?}");
    assert!(nav_calls.load(Ordering::Relaxed) > calls_before, "{back:?}");
}

#[test]
fn bill_record_section_rendered_allowed_detail_and_denied_scope() {
    let allowed_fake = Fake::sample();
    let allowed_calls = allowed_fake.bill_calls.clone();
    let allowed = render(
        bill_section_root,
        section_props(allowed_fake, "bill1", "overview"),
    );
    assert!(
        allowed_calls.load(Ordering::Relaxed) >= 1,
        "{:?}",
        allowed.texts
    );
    assert_has(&allowed, "Supplier bill");
    assert_has(&allowed, "INV-900");
    assert_has(&allowed, "Acme");
    assert_has(&allowed, "PO-1");
    assert_has(&allowed, "Office supplies");
    assert_has(&allowed, "Review this bill");
    assert_has(&allowed, "Record decision");
    assert_has(&allowed, "Return for correction");
    assert_lacks(&allowed, "Supplier bill section not found");
    assert_lacks(&allowed, "Bill not found");
    assert_lacks(&allowed, "No permission");

    let default_section = render(
        bill_section_root,
        section_props(Fake::sample(), "bill1", ""),
    );
    assert_has(&default_section, "INV-900");
    assert_has(&default_section, "Record decision");
    assert_lacks(&default_section, "Supplier bill section not found");

    let unknown_fake = Fake::sample();
    let unknown_calls = unknown_fake.bill_calls.clone();
    let unknown = render(
        bill_section_root,
        section_props(unknown_fake, "bill1", "history"),
    );
    assert_eq!(unknown_calls.load(Ordering::Relaxed), 0, "{:?}", unknown.texts);
    assert_has(&unknown, "Supplier bill section not found");
    assert_lacks(&unknown, "Bill not found");
    assert_lacks(&unknown, "No permission");
    assert_lacks(&unknown, "INV-900");
    assert_lacks(&unknown, "Office supplies");
    assert_lacks(&unknown, "Record decision");

    let denied_unknown_fake = Fake::failing(SupplyError::Forbidden);
    let denied_unknown_calls = denied_unknown_fake.bill_calls.clone();
    let denied_unknown = render(
        bill_section_root,
        section_props(denied_unknown_fake, "bill1", "bogus"),
    );
    assert_eq!(
        denied_unknown_calls.load(Ordering::Relaxed),
        0,
        "{:?}",
        denied_unknown.texts
    );
    assert_has(&denied_unknown, "Supplier bill section not found");
    assert_lacks(&denied_unknown, "No permission");
    assert_lacks(&denied_unknown, "INV-900");

    let forbidden = render(
        bill_section_root,
        section_props(Fake::failing(SupplyError::Forbidden), "bill1", "overview"),
    );
    assert_has(&forbidden, "No permission");
    assert_lacks(&forbidden, "Supplier bill section not found");
    assert_lacks(&forbidden, "Bill not found");
    assert_lacks(&forbidden, "INV-900");
    assert_lacks(&forbidden, "Office supplies");
    assert_lacks(&forbidden, "Record decision");
    assert_lacks(&forbidden, "Return for correction");

    let unauthorized = render(
        bill_section_root,
        section_props(
            Fake::failing(SupplyError::Unauthorized),
            "bill1",
            "overview",
        ),
    );
    assert_has(&unauthorized, "Sign-in required");
    assert_lacks(&unauthorized, "INV-900");
    assert_lacks(&unauthorized, "Record decision");

    let mut role_denied = Fake::sample();
    let mut detail = sample_bill_detail(&sample_bills()[0]);
    detail.can_review = false;
    role_denied.bill_detail = Some(detail);
    let role_rendered = render(
        bill_section_root,
        section_props(role_denied, "bill1", "overview"),
    );
    assert_has(&role_rendered, "INV-900");
    assert_has(&role_rendered, "You cannot review this bill");
    assert_lacks(&role_rendered, "Record decision");
    assert_lacks(&role_rendered, "Return for correction");
    assert_lacks(&role_rendered, "Office supplies");

    let missing = render(
        bill_section_root,
        section_props(Fake::sample(), "gone", "overview"),
    );
    assert_has(&missing, "Bill not found");
    assert_lacks(&missing, "Supplier bill section not found");
    assert_lacks(&missing, "INV-900");
    assert_lacks(&missing, "Record decision");
}

struct RootLive {
    dom: VirtualDom,
    tree: Tree,
}

impl RootLive {
    fn start(root: fn(RootProps) -> Element, fake: Fake) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props(fake, "")),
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
        let id = self.tree.button_id(label);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn fill(&mut self, html_id: &str, event_name: &'static str, value: &str) {
        let id = self.tree.field_id(html_id);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, event_name, event, id);
        self.settle();
    }

    fn fill_labelled(&mut self, label: &str, value: &str) {
        let id = self.tree.labelled_id(label);
        let event = Event::new(
            Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
                value: value.to_owned(),
            }))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn quality_hold_list_rendered_search_and_row_click_opens_detail() {
    let fake = Fake::sample();
    let calls = fake.quality_calls.clone();
    let mut live = RootLive::start(quality_hold_list_root, fake);
    assert!(
        calls.load(Ordering::Relaxed) >= 1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Supply · acme"), "{}", live.tree.text_of(0));
    assert!(live.showing("Quality holds"), "{}", live.tree.text_of(0));
    assert!(live.showing("Quality widget"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Main warehouse · held"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("2027-03-04"), "{}", live.tree.text_of(0));
    assert!(!live.showing("No quality holds"), "{}", live.tree.text_of(0));
    assert!(!live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Sign-in required"), "{}", live.tree.text_of(0));

    live.fill("sup-quality-search", "input", "no-match-xyz");
    assert!(
        live.showing("No quality holds match your search."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("Quality widget"), "{}", live.tree.text_of(0));

    live.fill("sup-quality-search", "input", "");
    assert!(live.showing("Quality widget"), "{}", live.tree.text_of(0));

    live.click("Quality widget");
    assert!(live.showing("Hold hold-1"), "{}", live.tree.text_of(0));
    assert!(live.showing("Damaged packaging"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Inspect the held stock"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Inspections"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Crushed corner found"),
        "{}",
        live.tree.text_of(0)
    );

    let denied = RootLive::start(
        quality_hold_list_root,
        Fake::failing(SupplyError::Forbidden),
    );
    assert!(denied.showing("No permission"), "{}", denied.tree.text_of(0));
    assert!(
        !denied.showing("Quality widget"),
        "{}",
        denied.tree.text_of(0)
    );

    let pending = RootLive::start(quality_hold_list_root, Fake::hanging());
    assert!(pending.showing("Loading…"), "{}", pending.tree.text_of(0));
    assert!(
        !pending.showing("Quality widget"),
        "{}",
        pending.tree.text_of(0)
    );
}

#[test]
fn landed_cost_list_rendered_load_order_and_row_click_opens_detail() {
    let fake = Fake::sample();
    let calls = fake.landed_calls.clone();
    let mut live = RootLive::start(landed_cost_list_root, fake);
    assert!(live.showing("Supply · acme"), "{}", live.tree.text_of(0));
    assert!(live.showing("Landed costs"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Load landed costs for a purchase order."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Load a landed cost to review it."),
        "{}",
        live.tree.text_of(0)
    );
    assert!(!live.showing("LC-1"), "{}", live.tree.text_of(0));

    live.fill("sup-landed-order", "input", "order-1");
    live.click("Load landed costs");
    assert!(
        calls.load(Ordering::Relaxed) >= 1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("LC-1"), "{}", live.tree.text_of(0));
    assert!(live.showing("PO-1 · submitted"), "{}", live.tree.text_of(0));
    assert!(live.showing("12.50 THB"), "{}", live.tree.text_of(0));

    live.click("LC-1");
    assert!(
        live.showing("Freight for receipt"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Review landed cost"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("Record action"), "{}", live.tree.text_of(0));

    let mut denied = RootLive::start(
        landed_cost_list_root,
        Fake::failing(SupplyError::Forbidden),
    );
    denied.fill("sup-landed-order", "input", "order-1");
    denied.click("Load landed costs");
    assert!(denied.showing("No permission"), "{}", denied.tree.text_of(0));
    assert!(!denied.showing("LC-1"), "{}", denied.tree.text_of(0));

    let mut pending = RootLive::start(landed_cost_list_root, Fake::hanging());
    pending.fill("sup-landed-order", "input", "order-1");
    pending.click("Load landed costs");
    assert!(pending.showing("Loading…"), "{}", pending.tree.text_of(0));
    assert!(!pending.showing("LC-1"), "{}", pending.tree.text_of(0));
}

#[test]
fn posting_setup_rendered_submit_validation_then_configure_succeeds() {
    let fake = Fake::sample();
    let init_calls = fake.posting_init_calls.clone();
    let mut live = RootLive::start(posting_setup_root, fake);
    assert!(live.showing("Supply · acme"), "{}", live.tree.text_of(0));
    assert!(live.showing("Posting setup"), "{}", live.tree.text_of(0));
    assert!(live.showing("Select chart"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Configure posting accounts"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        !live.showing("Posting accounts configured —"),
        "{}",
        live.tree.text_of(0)
    );

    live.click("Configure posting accounts");
    assert!(live.showing("Choose a chart."), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Enter a setup reason between 3 and 1000 characters."),
        "{}",
        live.tree.text_of(0)
    );
    assert_eq!(
        init_calls.load(Ordering::Relaxed),
        0,
        "{}",
        live.tree.text_of(0)
    );

    live.fill("sup-posting-chart", "change", "chart-1");
    assert!(live.showing("Currency THB."), "{}", live.tree.text_of(0));
    live.fill("sup-posting-receivable", "change", "recv");
    live.fill("sup-posting-payable", "change", "pay");
    live.fill("sup-posting-revenue", "change", "rev");
    live.fill("sup-posting-inventory", "change", "inv");
    live.fill("sup-posting-clearing", "change", "clear");
    live.fill("sup-posting-cogs", "change", "cogs");
    live.fill("sup-posting-inputTax", "change", "vat-in");
    live.fill("sup-posting-outputTax", "change", "vat-out");
    live.fill("sup-posting-cash", "change", "cash");
    live.fill("sup-posting-reason", "input", "Initial company setup");
    live.click("Configure posting accounts");
    assert!(
        init_calls.load(Ordering::Relaxed) >= 1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        live.showing("Posting accounts configured — configured (version 1)."),
        "{}",
        live.tree.text_of(0)
    );

    let denied = RootLive::start(
        posting_setup_root,
        Fake::failing(SupplyError::Forbidden),
    );
    assert!(denied.showing("No permission"), "{}", denied.tree.text_of(0));
    assert!(
        !denied.showing("Configure posting accounts"),
        "{}",
        denied.tree.text_of(0)
    );

    let pending = RootLive::start(posting_setup_root, Fake::hanging());
    assert!(pending.showing("Loading…"), "{}", pending.tree.text_of(0));
    assert!(
        !pending.showing("Configure posting accounts"),
        "{}",
        pending.tree.text_of(0)
    );
}

#[test]
fn bill_capture_rendered_forbidden_shows_no_permission_and_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let calls = fake.capture_calls.clone();
    let mut live = RootLive::start(bill_list_root, fake);
    assert!(
        live.showing("Capture supplier bill"),
        "{}",
        live.tree.text_of(0)
    );
    live.click("New bill");
    live.fill("sup-capture-reference", "input", "INV-900");
    live.fill("sup-capture-invoice-date", "input", "2027-01-20");
    live.fill("sup-capture-due-date", "input", "2027-02-19");
    live.fill(
        "sup-capture-evidence",
        "input",
        "Verified against the goods receipts.",
    );
    live.fill_labelled("Goods receipt", "ful1");
    live.fill_labelled("Goods receipt version", "2");
    live.fill_labelled("Receipt line", "fline1");
    live.fill_labelled("Quantity", "12.5");
    live.fill_labelled("Price", "100.00");
    live.fill_labelled("Tax basis points", "700");
    live.click("Capture bill");
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Supplier bill captured —"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn posting_setup_rendered_write_forbidden_shows_no_permission_and_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let init_calls = fake.posting_init_calls.clone();
    let mut live = RootLive::start(posting_setup_root, fake);
    assert!(
        live.showing("Configure posting accounts"),
        "{}",
        live.tree.text_of(0)
    );
    live.fill("sup-posting-chart", "change", "chart-1");
    live.fill("sup-posting-receivable", "change", "recv");
    live.fill("sup-posting-payable", "change", "pay");
    live.fill("sup-posting-revenue", "change", "rev");
    live.fill("sup-posting-inventory", "change", "inv");
    live.fill("sup-posting-clearing", "change", "clear");
    live.fill("sup-posting-cogs", "change", "cogs");
    live.fill("sup-posting-inputTax", "change", "vat-in");
    live.fill("sup-posting-outputTax", "change", "vat-out");
    live.fill("sup-posting-cash", "change", "cash");
    live.fill("sup-posting-reason", "input", "Initial company setup");
    live.click("Configure posting accounts");
    assert_eq!(
        init_calls.load(Ordering::Relaxed),
        1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Posting accounts configured —"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn quality_cancel_rendered_request_forbidden_shows_no_permission_and_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let calls = fake.quality_cancel_calls.clone();
    let mut live = RootLive::start(quality_hold_list_root, fake);
    live.click("Quality widget");
    assert!(live.showing("Cancel hold"), "{}", live.tree.text_of(0));
    assert!(
        live.showing("Request cancellation"),
        "{}",
        live.tree.text_of(0)
    );
    assert!(
        !live.showing("Approve cancellation"),
        "{}",
        live.tree.text_of(0)
    );
    live.fill(
        "sup-quality-cancel-reason",
        "input",
        "Incorrect hold created in error.",
    );
    live.click("Record cancellation");
    assert_eq!(
        calls.load(Ordering::Relaxed),
        1,
        "{}",
        live.tree.text_of(0)
    );
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(
        !live.showing("Cancellation recorded —"),
        "{}",
        live.tree.text_of(0)
    );
}

#[test]
fn quality_cancel_rendered_approve_and_reject_forbidden_show_no_permission_and_no_success() {
    for action in ["approve", "reject"] {
        let mut fake = Fake::sample();
        fake.act_error = Some(SupplyError::Forbidden);
        let mut detail = sample_quality_detail();
        detail.hold.decision.can_cancel = false;
        detail.hold.decision.can_review_cancellation = true;
        fake.quality_detail = Some(detail);
        let calls = fake.quality_cancel_calls.clone();
        let mut live = RootLive::start(quality_hold_list_root, fake);
        live.click("Quality widget");
        assert!(
            live.showing("Approve cancellation"),
            "{action} {}",
            live.tree.text_of(0)
        );
        assert!(
            live.showing("Reject cancellation"),
            "{action} {}",
            live.tree.text_of(0)
        );
        if action == "reject" {
            live.fill("sup-quality-cancel-action", "change", "reject");
        }
        live.fill(
            "sup-quality-cancel-reason",
            "input",
            "Incorrect hold created in error.",
        );
        live.click("Record cancellation");
        assert_eq!(
            calls.load(Ordering::Relaxed),
            1,
            "{action} {}",
            live.tree.text_of(0)
        );
        assert!(
            live.showing("No permission"),
            "{action} {}",
            live.tree.text_of(0)
        );
        assert!(
            !live.showing("Cancellation recorded —"),
            "{action} {}",
            live.tree.text_of(0)
        );
    }
}

// ===== SECTION R: rendered (paste into rendered_tests.rs ONLY) =====
// Pattern: Fake::sample() + fake.act_error + RootLive::start(root, fake)
// + live.click/fill + AtomicUsize call counters + showing("No permission").
// Requires in rendered_tests.rs scope: Fake, RootLive, bill_list_root,
// posting_setup_root, quality_hold_list_root, sample_quality_detail,
// SupplyError, Ordering. Mirrors :4890/:4931/:4968/:5006 verbatim shape.

#[test]
fn matrix_r_a6_bill_capture_rendered_forbidden_no_permission_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let calls = fake.capture_calls.clone();
    let mut live = RootLive::start(bill_list_root, fake);
    live.click("New bill");
    live.fill("sup-capture-reference", "input", "INV-900");
    live.fill("sup-capture-invoice-date", "input", "2027-01-20");
    live.fill("sup-capture-due-date", "input", "2027-02-19");
    live.fill("sup-capture-evidence", "input", "Verified against the goods receipts.");
    live.fill_labelled("Goods receipt", "ful1");
    live.fill_labelled("Goods receipt version", "2");
    live.fill_labelled("Receipt line", "fline1");
    live.fill_labelled("Quantity", "12.5");
    live.fill_labelled("Price", "100.00");
    live.fill_labelled("Tax basis points", "700");
    live.click("Capture bill");
    assert_eq!(calls.load(Ordering::Relaxed), 1, "{}", live.tree.text_of(0));
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Supplier bill captured —"), "{}", live.tree.text_of(0));
}

#[test]
fn matrix_r_b7_posting_setup_rendered_forbidden_no_permission_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let init_calls = fake.posting_init_calls.clone();
    let mut live = RootLive::start(posting_setup_root, fake);
    live.fill("sup-posting-chart", "change", "chart-1");
    live.fill("sup-posting-receivable", "change", "recv");
    live.fill("sup-posting-payable", "change", "pay");
    live.fill("sup-posting-revenue", "change", "rev");
    live.fill("sup-posting-inventory", "change", "inv");
    live.fill("sup-posting-clearing", "change", "clear");
    live.fill("sup-posting-cogs", "change", "cogs");
    live.fill("sup-posting-inputTax", "change", "vat-in");
    live.fill("sup-posting-outputTax", "change", "vat-out");
    live.fill("sup-posting-cash", "change", "cash");
    live.fill("sup-posting-reason", "input", "Initial company setup");
    live.click("Configure posting accounts");
    assert_eq!(init_calls.load(Ordering::Relaxed), 1, "{}", live.tree.text_of(0));
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Posting accounts configured —"), "{}", live.tree.text_of(0));
}

#[test]
fn matrix_r_c5_quality_request_rendered_forbidden_no_permission_no_success() {
    let mut fake = Fake::sample();
    fake.act_error = Some(SupplyError::Forbidden);
    let calls = fake.quality_cancel_calls.clone();
    let mut live = RootLive::start(quality_hold_list_root, fake);
    live.click("Quality widget");
    live.fill("sup-quality-cancel-reason", "input", "Incorrect hold created in error.");
    live.click("Record cancellation");
    assert_eq!(calls.load(Ordering::Relaxed), 1, "{}", live.tree.text_of(0));
    assert!(live.showing("No permission"), "{}", live.tree.text_of(0));
    assert!(!live.showing("Cancellation recorded —"), "{}", live.tree.text_of(0));
}

#[test]
fn matrix_r_c1_quality_request_rendered_allow_without_finance_write() {
    let fake = Fake::sample();
    let calls = fake.quality_cancel_calls.clone();
    let mut live = RootLive::start(quality_hold_list_root, fake);
    live.click("Quality widget");
    live.fill("sup-quality-cancel-reason", "input", "Incorrect hold created in error.");
    live.click("Record cancellation");
    assert_eq!(calls.load(Ordering::Relaxed), 1, "{}", live.tree.text_of(0));
    assert!(!live.showing("No permission"), "{}", live.tree.text_of(0));
}

#[test]
fn matrix_r_d8_quality_approve_reject_rendered_forbidden_no_permission() {
    for action in ["approve", "reject"] {
        let mut fake = Fake::sample();
        fake.act_error = Some(SupplyError::Forbidden);
        let mut detail = sample_quality_detail();
        detail.hold.decision.can_cancel = false;
        detail.hold.decision.can_review_cancellation = true;
        fake.quality_detail = Some(detail);
        let calls = fake.quality_cancel_calls.clone();
        let mut live = RootLive::start(quality_hold_list_root, fake);
        live.click("Quality widget");
        if action == "reject" {
            live.fill("sup-quality-cancel-action", "change", "reject");
        }
        live.fill("sup-quality-cancel-reason", "input", "Incorrect hold created in error.");
        live.click("Record cancellation");
        assert_eq!(calls.load(Ordering::Relaxed), 1, "{action} {}", live.tree.text_of(0));
        assert!(live.showing("No permission"), "{action} {}", live.tree.text_of(0));
        assert!(!live.showing("Cancellation recorded —"), "{action} {}", live.tree.text_of(0));
    }
}
