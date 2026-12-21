use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_supply_product_ui::port::{
    Availability, AvailabilityPage, Bill, BillAccount, BillDecisionInput, BillDecisionReceipt,
    BillDetail, BillPage, CountProductOption, CountStockOption, CountWarehouseOption, Fut,
    LandedCost, LandedCostDetail, LandedCostLine, Movement, MovementPage, PromiseDetail,
    PromiseLine, PromiseOrder, PromiseReceipt,
    PromiseRecordInput, Rfq, RfqActInput, RfqActReceipt, RfqCreateInput, RfqCurrentOffer,
    RfqDetail, RfqDetailLine, RfqPage, RfqReceipt, RfqSupplierOption, RfqSupplierOptions,
    StockCount, StockCountDetail, StockCountLine, StockCountOptions, StockCountPage,
    StockCountSaveInput, StockCountSaveReceipt, StockCountSaveSeed, StockCountSaveSeedLine,
    StockCountTransitionInput, StockCountTransitionReceipt, SupplyError, SupplyPort, Transit,
    TransitActInput, TransitActReceipt, TransitDetail, TransitEvent, TransitLine, TransitLot,
    TransitPage, Transfer, TransferLotOption, TransferOptions, TransferPage, TransferSaveInput,
    TransferSaveReceipt, TransferStockOption, TransferTransitionInput,
    TransferTransitionReceipt,
};
use erpx_supply_product_ui::screens::{
    BillList, BillRecord, LandedCostRecord, RfqList, RfqRecord, StockCountList, StockCountRecord,
    StockMovementJourney, SupplyHome, TransitList, TransitRecord, TransferList, TransferRecord,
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

fn bill_list_root(props: RootProps) -> Element {
    BillList(props.port.0, props.holding_slug)
}

fn bill_record_root(props: RootProps) -> Element {
    BillRecord(props.port.0, props.holding_slug, props.id)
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

fn landed_record_root(props: RootProps) -> Element {
    LandedCostRecord(props.port.0, props.holding_slug, props.id)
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
        can_review: true,
        can_prepare: false,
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
        lots: Vec::new(),
        events: Vec::new(),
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
    availability: Vec<Availability>,
    movements: Vec<Movement>,
    counts: Vec<StockCount>,
    transfers: Vec<Transfer>,
    transits: Vec<Transit>,
    transit_detail: Option<TransitDetail>,
    promise: Option<PromiseDetail>,
    landed_detail: Option<LandedCostDetail>,
    fail: Option<SupplyError>,
    pending: bool,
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
            availability: sample_availability(),
            movements: sample_movements(),
            counts: sample_counts(),
            transfers: sample_transfers(),
            transits: vec![sample_transit()],
            transit_detail: Some(sample_transit_detail()),
            promise: Some(sample_promise_detail()),
            landed_detail: Some(sample_landed_detail("submitted", 1)),
            fail: None,
            pending: false,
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
            availability: Vec::new(),
            movements: Vec::new(),
            counts: Vec::new(),
            transfers: Vec::new(),
            transits: Vec::new(),
            transit_detail: None,
            promise: None,
            landed_detail: None,
            fail: None,
            pending: false,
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

    fn list_stock_counts<'a>(&'a self) -> Fut<'a, StockCountPage> {
        if self.pending {
            return Box::pin(std::future::pending());
        }
        let page = StockCountPage {
            items: self.counts.clone(),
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
        let found = self
            .counts
            .iter()
            .find(|count| count.id == id)
            .map(sample_count_detail);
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
    assert_lacks(&forbidden, "Review landed cost");
    assert_lacks(&forbidden, "Record action");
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
