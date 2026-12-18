use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_supply_product_ui::port::{
    Availability, AvailabilityPage, Bill, BillAccount, BillDecisionInput, BillDecisionReceipt,
    BillDetail, BillPage, CountProductOption, CountStockOption, CountWarehouseOption, Fut,
    Movement, MovementPage, PromiseDetail, PromiseLine, PromiseOrder, PromiseReceipt,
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
    BillList, BillRecord, RfqList, RfqRecord, StockCountList, StockCountRecord,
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

#[derive(Clone)]
struct Fake {
    rfqs: Vec<Rfq>,
    bills: Vec<Bill>,
    availability: Vec<Availability>,
    movements: Vec<Movement>,
    counts: Vec<StockCount>,
    transfers: Vec<Transfer>,
    transits: Vec<Transit>,
    transit_detail: Option<TransitDetail>,
    promise: Option<PromiseDetail>,
    fail: Option<SupplyError>,
    pending: bool,
}

impl Fake {
    fn sample() -> Self {
        Self {
            rfqs: sample_rfqs(),
            bills: sample_bills(),
            availability: sample_availability(),
            movements: sample_movements(),
            counts: sample_counts(),
            transfers: sample_transfers(),
            transits: vec![sample_transit()],
            transit_detail: Some(sample_transit_detail()),
            promise: Some(sample_promise_detail()),
            fail: None,
            pending: false,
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
            availability: Vec::new(),
            movements: Vec::new(),
            counts: Vec::new(),
            transfers: Vec::new(),
            transits: Vec::new(),
            transit_detail: None,
            promise: None,
            fail: None,
            pending: false,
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
        _input: &'a RfqActInput,
        _key: &'a str,
    ) -> Fut<'a, RfqActReceipt> {
        let id = id.to_owned();
        let fail = self.fail.clone();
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
            .bills
            .iter()
            .find(|bill| bill.id == id)
            .map(sample_bill_detail);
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
