use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::prelude::dioxus_vdom::Mutation;
use dioxus::prelude::dioxus_vdom::{AttributeValue, ElementId, Event, Mutations, RenderTargetId};
use dioxus::prelude::*;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_sales_product_ui::port::{
    Action, CuCustomer, CuView, CustomerTimeline, Detail, Doc, DocInput, DocLineIn, DocPage, EcCart, EcChannel, EcLine, EcListing, FuAct, FuChange, FuCreate, FuDetail,
    FuEvent, FuItem,
    FuRecipient, FuSource, FuView, Fut, GdConfig, GdDefaultRef, GdIn, GdView, HttpSalesPort,
    IsAct, IsBranch, IsDecision, IsLot, IsProduct, IsProductIn, IsRecord, IsSeedIn,
    IsSelection, IsTransitionIn, IsView, IsWarehouse, IsWarehouseIn,
    Line, NotesView, NtAct, NtChange, NtCreate, NtCustomer, NtHistory, NtNote, NtOrder, PlFilters,
    PlRow, PlView, PriceAct,
    PriceInput, PriceItem, PriceItemIn, PriceList, PriceWorkspace, PsAccount, PsAccountIn,
    PsChart, PsChartIn, PsDecide, PsDecideIn, PsDefault, PsDefaultsIn, PsPeriod, PsPeriodIn,
    PsRate, PsRateIn, PsView, RepAccess, RepBreak, RepDef, RepFilters, RepMetric, RepOption,
    RepOutcome, RepValue, RepView, ReserveAction, SalesError, SalesPort, SvcInput, SvcProduct,
    SvcView, TdFilters, TdItem, TdView, TlCustomer, TlItem,
};
use erpx_sales_product_ui::screens::{
    DocDraftLine, DocEditorForm, DocumentNotes, DraftItem, EcommerceCartRecord, EcommerceChannelRecord, EcommerceListingRecord, FollowupList, FollowupRecord,
    OrderList, OrderRecord, doc_can_edit, doc_create_key, doc_form_input, doc_form_of,
    doc_lines_of, doc_new_form, doc_update_key, dl_key,
    PostingSettings, PricingList, PricingRecord, QuoteList, QuoteRecord, SalesCampaignSourcesRecord,
    SalesCustomerAccessRecord, SalesCustomerContacts, SalesCustomerDuplicateRecord, SalesCustomerRecord, SalesCustomers,
    SalesHome, SalesOrderRecord, SalesQuoteRecord, QT_RECORD_SECTIONS, qt_record_ok,
    SalesPipeline, SalesPipelineRecord, SalesReports,
    SalesToday, ServiceCatalogue, InitialStockRecord, InitialStockSettings, approve_reason_ok, bps_text,
    doc_rows, draft_items_of, error_line, fu_actions, is_action_key, is_act_text, is_actions,
    is_branch_row, is_can_seed, is_decimal_ok, is_decision_rows, is_form_input, is_lot_rows,
    is_notice, is_product_row, is_record_row, is_seed_key, is_selection_input, is_status_text,
    is_transition_input, is_warehouse_row,
    fu_can_create, fu_change_input, fu_change_key, fu_create_key, fu_event_text, fu_form_input,
    fu_row, fu_status_text, gd_can_configure, gd_config_rows, gd_form_input, gd_init_key,
    gd_notice, held_retry, outcome_applies, outcome_keeps_attempt, money, nt_can_change, nt_can_create, nt_change_input, nt_change_key,
    nt_channel_text, nt_create_input, nt_create_key, nt_event_text, nt_history_of, nt_local_text,
    nt_note_row, nt_occurred_text, nt_parse_local_ms, nt_status_text, parse_bps, parse_price_minor,
    parse_tax_percent, price_actions, price_create_key, price_filter, price_form_input,
    price_item_row, price_items_of, price_key, price_reason_ok, price_rows, price_status_ok,
    price_status_text, price_text, ps_account_input, ps_account_key, ps_account_row, ps_can_account,
    ps_can_chart, ps_can_defaults, ps_can_period, ps_can_rate, ps_chart_input, ps_chart_key,
    ps_chart_row, ps_decide_input, ps_decide_key, ps_default_actions, ps_default_row, ps_defaults_input,
    ps_defaults_key, ps_notice, ps_period_input, ps_period_key, ps_period_row, ps_rate_input,
    ps_rate_key, ps_rate_row, ps_status_text, rep_access_text, rep_break_row, rep_count_text,
    rep_filters_input, rep_outcome_row, rep_rows, rep_value_text, retryable, same_selection,
    svc_can_create, svc_form_input, svc_notice, svc_row, svc_rows, svc_status_text,
    cx_can_cancel, cx_key, cu_contact_visible_rows, next_actions, td_can_create,
    td_filters_input, td_overdue, td_row,
    transition_key,
    td_rows, td_type_text,
};

fn run<T>(future: impl Future<Output = T>) -> T {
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

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

#[derive(Clone)]
struct KeyedRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    fallback: Arc<(u16, String)>,
    hits: Arc<Vec<(String, u16, String)>>,
}

impl KeyedRec {
    fn new(status: u16, body: &str, hits: Vec<(&str, u16, &str)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            fallback: Arc::new((status, body.to_owned())),
            hits: Arc::new(
                hits.into_iter()
                    .map(|(suffix, held_status, held_body)| {
                        (suffix.to_owned(), held_status, held_body.to_owned())
                    })
                    .collect(),
            ),
        }
    }
}

impl Transport for KeyedRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let (status, body) = match self
            .hits
            .iter()
            .find(|(suffix, _, _)| url.ends_with(suffix.as_str()))
        {
            Some((_, status, body)) => (*status, body.clone()),
            None => (self.fallback.0, self.fallback.1.clone()),
        };
        Ok(TransportResponse { status, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<(u16, String)>,
    get_reply: Arc<Option<(u16, String)>>,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new((status, body.to_owned())),
            get_reply: Arc::new(None),
        }
    }

    fn with_readback(body: &str, readback: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new((200, body.to_owned())),
            get_reply: Arc::new(Some((200, readback.to_owned()))),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        match self.get_reply.as_ref() {
            Some((status, body)) => {
                self.log.lock().expect("log lock").push((
                    "GET".to_owned(),
                    url.to_owned(),
                    headers.to_vec(),
                ));
                Ok(TransportResponse {
                    status: *status,
                    body: body.clone(),
                })
            }
            None => Err("get is not used by commands".to_owned()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: self.reply.0,
            body: self.reply.1.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by commands".to_owned())
    }
}

struct Mock {
    quotes: Vec<Doc>,
    orders: Vec<Doc>,
    fail: Option<SalesError>,
    quote_detail: Option<Detail>,
    order_detail: Option<Detail>,
    workspace: Option<PriceWorkspace>,
    svc: Option<SvcView>,
    fu_view: Option<FuView>,
    fu_detail: Option<FuDetail>,
    notes_view: Option<NotesView>,
    report_view: Option<RepView>,
    ps_view: Option<PsView>,
    gd_view: Option<GdView>,
    is_view: Option<IsView>,
    today_view: Option<TdView>,
    ec_listing: Option<EcListing>,
    ec_cart: Option<EcCart>,
    ec_channel: Option<EcChannel>,
    cu_view: Option<CuView>,
    cu_timeline: Option<CustomerTimeline>,
    pl_view: Option<PlView>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            quotes: vec![Doc {
                id: "q1".to_owned(),
                number: "QT-1".to_owned(),
                counterparty: "Acme".to_owned(),
                total_minor: 186_400,
                currency: "THB".to_owned(),
                state: "draft".to_owned(),
            }],
            orders: vec![
                Doc {
                    id: "o1".to_owned(),
                    number: "SO-1".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "confirmed".to_owned(),
                },
                Doc {
                    id: "o2".to_owned(),
                    number: "SO-2".to_owned(),
                    counterparty: "Acme".to_owned(),
                    total_minor: 12_345,
                    currency: "THB".to_owned(),
                    state: "submitted".to_owned(),
                },
            ],
            fail: None,
            quote_detail: None,
            order_detail: None,
            workspace: None,
            svc: None,
            fu_view: None,
            fu_detail: None,
            notes_view: None,
            report_view: None,
            ps_view: None,
            gd_view: None,
            is_view: None,
            today_view: None,
            ec_listing: None,
            ec_cart: None,
            ec_channel: None,
            cu_view: None,
            cu_timeline: None,
            pl_view: None,
        }
    }
}

fn filtered_page(docs: &[Doc], cursor: Option<&str>, search: &str, status: Option<&str>) -> DocPage {
    let needle = search.trim().to_lowercase();
    let items = docs
        .iter()
        .filter(|doc| {
            status.is_none_or(|want| doc.state == want)
                && (needle.is_empty()
                    || doc.number.to_lowercase().contains(&needle)
                    || doc.counterparty.to_lowercase().contains(&needle)
                    || doc.state.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect();
    let _ = cursor;
    DocPage {
        items,
        next_cursor: None,
    }
}

impl SalesPort for Mock {
    fn list_quotes<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.quotes.clone(),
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

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.quotes.iter().find(|doc| doc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_orders<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        let page = DocPage {
            items: self.orders.clone(),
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

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        let found = self.orders.iter().find(|doc| doc.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_quotes_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        let page = filtered_page(&self.quotes, cursor, search, status);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn list_orders_filtered<'a>(
        &'a self,
        cursor: Option<&'a str>,
        search: &'a str,
        status: Option<&'a str>,
    ) -> Fut<'a, DocPage> {
        let page = filtered_page(&self.orders, cursor, search, status);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_quote_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        let found = self
            .quote_detail
            .as_ref()
            .filter(|detail| detail.doc.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_order_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Detail>> {
        let found = self
            .order_detail
            .as_ref()
            .filter(|detail| detail.doc.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn pricing_workspace<'a>(&'a self) -> Fut<'a, PriceWorkspace> {
        let held = self.workspace.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "price-list workspace is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn service_view<'a>(&'a self) -> Fut<'a, SvcView> {
        let held = self.svc.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "service catalogue is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn followup_workspace<'a>(&'a self, order_id: Option<&'a str>) -> Fut<'a, FuView> {
        let mut held = self.fu_view.clone();
        if let (Some(view), Some(want)) = (&mut held, order_id) {
            view.items.retain(|item| item.order_id == want);
        }
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(held) => Ok(held),
                    None => Err(SalesError::Unavailable(
                        "follow-up workspace is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn followup_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FuDetail>> {
        let held = self.fu_detail.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(detail) if detail.item.id == id => Ok(Some(detail)),
                    Some(_) => Ok(None),
                    None => Err(SalesError::Unavailable(
                        "follow-up detail is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn order_notes<'a>(&'a self, order_id: &'a str) -> Fut<'a, NotesView> {
        let held = self
            .notes_view
            .as_ref()
            .filter(|view| view.order.id == order_id)
            .cloned();
        let foreign = self.notes_view.is_some() && held.is_none();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None if foreign => Err(SalesError::NotFound),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "document notes are not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn sales_report<'a>(&'a self, _filters: &'a RepFilters) -> Fut<'a, RepView> {
        let held = self.report_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "sales report is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn sales_today<'a>(&'a self, _filters: &'a TdFilters) -> Fut<'a, TdView> {
        let held = self.today_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "sales today is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn sales_pipeline<'a>(&'a self, _filters: &'a PlFilters) -> Fut<'a, PlView> {
        let held = self.pl_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "sales pipeline is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn posting_view<'a>(&'a self) -> Fut<'a, PsView> {
        let held = self.ps_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "sales posting setup is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn goods_posting_view<'a>(&'a self) -> Fut<'a, GdView> {
        let held = self.gd_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "goods posting setup is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn initial_view<'a>(
        &'a self,
        _warehouse_id: Option<&'a str>,
        _product_id: Option<&'a str>,
        _count_date: Option<&'a str>,
    ) -> Fut<'a, IsView> {
        let held = self.is_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "initial stock setup is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn initial_record<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IsView>> {
        let held = self.is_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view)
                        if view
                            .record
                            .as_ref()
                            .is_some_and(|record| record.id == id) =>
                    {
                        Ok(Some(view))
                    }
                    Some(_) => Ok(None),
                    None => Err(SalesError::Unavailable(
                        "initial stock setup is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn ecommerce_listing<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EcListing>> {
        let held = self.ec_listing.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(held),
            }
        })
    }

    fn ecommerce_cart<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: Option<i64>,
    ) -> Fut<'a, Option<EcCart>> {
        let held = self.ec_cart.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(held),
            }
        })
    }

    fn ecommerce_channel<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<EcChannel>> {
        let held = self.ec_channel.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(held),
            }
        })
    }

    fn customer_workspace<'a>(&'a self) -> Fut<'a, CuView> {
        let held = self.cu_view.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(view) => Ok(view),
                    None => Err(SalesError::Unavailable(
                        "sales customers are not available from this source".to_owned(),
                    )),
                },
            }
        })
    }

    fn customer_timeline<'a>(
        &'a self,
        _id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, CustomerTimeline> {
        let held = self.cu_timeline.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match held {
                    Some(page) => Ok(page),
                    None => Err(SalesError::Unavailable(
                        "customer timeline is not available from this source".to_owned(),
                    )),
                },
            }
        })
    }
}

#[test]
fn mock_quote_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_quotes(None)).expect("quote page");
    let rows = doc_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "QT-1");
    assert_eq!(rows[0].sub, "Acme · draft");
    assert_eq!(rows[0].amount, "1,864.00 THB");
    let found = run(mock.get_quote("q1")).expect("quote read");
    assert_eq!(found.map(|doc| doc.number), Some("QT-1".to_owned()));
    let absent = run(mock.get_quote("gone")).expect("missing read");
    assert_eq!(absent, None);
    let wrong_kind = run(mock.get_order("q1")).expect("wrong-kind read");
    assert_eq!(wrong_kind, None);
}

#[test]
fn mock_order_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_orders(None)).expect("order page");
    let rows = doc_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "SO-1");
    assert_eq!(rows[0].sub, "Northstar · confirmed");
    assert_eq!(rows[0].amount, "50.00 THB");
    assert_eq!(rows[1].amount, "123.45 THB");
    let found = run(mock.get_order("o1")).expect("order read");
    assert_eq!(
        found.map(|doc| doc.counterparty),
        Some("Northstar".to_owned())
    );
    let absent = run(mock.get_order("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let page = DocPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(doc_rows(&page).is_empty());
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(186_400, "THB"), "1,864.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&SalesError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&SalesError::Unauthorized));
    assert!(error_line(&SalesError::Forbidden).contains("permission"));
    assert!(!error_line(&SalesError::Forbidden).contains("Sign-in"));
    assert!(retryable(&SalesError::Forbidden));
    assert!(!held_retry(&SalesError::Forbidden));
    assert!(held_retry(&SalesError::Unauthorized));
    assert_eq!(
        error_line(&SalesError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&SalesError::NotFound));
    assert_eq!(
        error_line(&SalesError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&SalesError::Unavailable("down".to_owned())));
    assert!(!retryable(&SalesError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Unavailable("down".to_owned()));
    let err = run(mock.list_orders(None)).expect_err("page must fail");
    assert_eq!(err, SalesError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http<T: Transport>(transport: T) -> HttpSalesPort<T> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        transport,
    )
    .with_context(ctx())
}

const QUOTE_DETAIL: &str = r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","company_id":"co1","branch_id":"bkk","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","order_date":"2026-01-01","due_date":"2026-01-15","note":"","version":2,"subtotal_minor":170000,"tax_minor":16400,"discount_approval_required":0},"lines":[{"id":"l1","order_id":"q1","product_id":"prod1","sku":"SKU1","description":"Widget","quantity_milli":1000,"fulfilled_milli":0,"price_minor":170000,"tax_bps":965,"subtotal_minor":170000,"tax_minor":16400,"ordinal":0,"item_type":"stock","unit":"pcs"}]},"context":{}}"##;

const ORDER_DETAIL: &str = r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","company_id":"co1","branch_id":"bkk","party_id":"p1","party_name":"Northstar","state":"confirmed","currency":"THB","order_date":"2026-01-02","due_date":"2026-01-20","note":"Handle with care","version":3,"subtotal_minor":4000,"tax_minor":1000,"discount_approval_required":1},"lines":[{"id":"l1","order_id":"o1","product_id":"prod1","sku":"SKU1","description":"Widget","quantity_milli":2000,"fulfilled_milli":500,"price_minor":2000,"tax_bps":2500,"subtotal_minor":4000,"tax_minor":1000,"ordinal":0,"item_type":"stock","unit":"pcs"}]},"context":{}}"##;

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_quotes_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_quotes(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/documents?kind=quote&cursor=cur%2F1"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_window_switch_isolates_company_and_user() {
    let rec_a = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port_a = http(rec_a.clone());
    run(port_a.list_quotes(None)).expect("window a page");
    let calls_a = rec_a.calls();
    assert_eq!(calls_a.len(), 1);
    assert_eq!(header(&calls_a[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(
        Context::new("co2", "asg2", 9, 4, Some("Bad Branch".to_owned()), None).is_none()
    );
    assert!(Context::new("co2", "asg2", 9, 0, None, None).is_none());
    let rec_b = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let ctx_b = Context::new(
        "co2",
        "asg2",
        9,
        4,
        Some("chi".to_owned()),
        Some("sales".to_owned()),
    )
    .expect("window b context");
    let port_b = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("x-erpx-context-assignment".to_owned(), "asg1".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "bkk".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-a".to_owned()),
        ],
        rec_b.clone(),
    )
    .with_context(ctx_b)
    .with_context_user("user-b");
    run(port_b.list_orders(None)).expect("window b page");
    let calls = rec_b.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/sales/documents?kind=sales"
    );
    for (name, want) in [
        ("x-erpx-context-company", "co2"),
        ("x-erpx-context-assignment", "asg2"),
        ("x-erpx-context-revision", "9"),
        ("x-erpx-context-assignment-version", "4"),
        ("x-erpx-workspace-branch", "chi"),
        ("x-erpx-workspace-department", "sales"),
        ("x-erpx-context-user", "user-b"),
    ] {
        assert_eq!(header(&calls[0].2, name), Some(want), "{name}");
        assert_eq!(
            calls[0]
                .2
                .iter()
                .filter(|(key, _)| key.eq_ignore_ascii_case(name))
                .count(),
            1,
            "{name}"
        );
    }
    for (_, value) in &calls[0].2 {
        assert!(
            !["co1", "asg1", "bkk", "user-a"].contains(&value.as_str()),
            "stale window value {value}"
        );
    }
    let rec_bad = Rec::new(200, "{}");
    let port_bad = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "../northstar",
        vec![],
        rec_bad.clone(),
    )
    .with_context(
        Context::new("co2", "asg2", 9, 4, None, None).expect("window b context"),
    );
    assert_eq!(
        run(port_bad.list_quotes(None)).expect_err("invalid window slug must fail"),
        SalesError::Invalid("holding slug is invalid".to_owned())
    );
    assert!(rec_bad.calls().is_empty());
}

#[test]
fn http_mixed_case_stale_context_user_never_sent() {
    fn user_values(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn stale_port(rec: Rec) -> HttpSalesPort<Rec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("X-ErpX-ConText-User".to_owned(), "stale-user".to_owned())],
            rec,
        )
        .with_context(ctx())
    }
    for replacement in [
        None,
        Some(String::new()),
        Some("bad\nuser".to_owned()),
        Some("usér-1".to_owned()),
        Some("a".repeat(257)),
    ] {
        let rec = Rec::new(
            200,
            r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
        );
        let mut port = stale_port(rec.clone());
        if let Some(user) = replacement {
            port = port.with_context_user(user);
        }
        run(port.list_quotes(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            user_values(&calls[0].2).is_empty(),
            "stale context user transmitted: {:?}",
            user_values(&calls[0].2)
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = stale_port(rec.clone()).with_context_user("user-valid");
    run(port.list_orders(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), vec!["user-valid"]);
}

#[test]
fn http_list_orders_parse_page() {
    let rec = Rec::new(
        200,
        r##"{"data":{"items":[{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","party_name":"Northstar","state":"confirmed","currency":"THB","subtotal_minor":4000,"tax_minor":1000,"total_minor":5000}],"nextCursor":"cur2","hasMore":true},"context":{}}"##,
    );
    let port = http(rec.clone());
    let page = run(port.list_orders(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let doc = &page.items[0];
    assert_eq!(doc.id, "o1");
    assert_eq!(doc.number, "SO-1");
    assert_eq!(doc.counterparty, "Northstar");
    assert_eq!(doc.total_minor, 5_000);
    assert_eq!(doc.currency, "THB");
    assert_eq!(doc.state, "confirmed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/documents?kind=sales"
    );
}

#[test]
fn http_get_quote_parse_detail() {
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec.clone());
    let got = run(port.get_quote("q1")).expect("quote");
    let doc = got.expect("some quote");
    assert_eq!(doc.number, "QT-1");
    assert_eq!(doc.counterparty, "Acme");
    assert_eq!(doc.total_minor, 186_400);
    assert_eq!(doc.state, "draft");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1"
    );
}

#[test]
fn http_get_order_parse_detail() {
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let got = run(port.get_order("o1")).expect("order");
    let doc = got.expect("some order");
    assert_eq!(doc.total_minor, 5_000);
    assert_eq!(doc.counterparty, "Northstar");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1"
    );
}

#[test]
fn http_kind_mismatch_detail_is_none() {
    let rec = Rec::new(
        200,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
    );
    let port = http(rec);
    assert_eq!(run(port.get_order("q1")).expect("read"), None);
    let rec = Rec::new(
        200,
        r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","party_id":"p1","state":"confirmed","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
    );
    let port = http(rec);
    assert_eq!(run(port.get_quote("o1")).expect("read"), None);
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_quotes(None)).expect_err("must be unauthorized");
    assert_eq!(err, SalesError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_order("o1")).expect_err("must be forbidden");
    assert_eq!(err, SalesError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_quote("q9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_order("o9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_orders(None)).expect_err("list 404 must fail");
    assert_eq!(err, SalesError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_quotes(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SALES_UNAVAILABLE","message":"The Sales workspace is unavailable."}}"#,
    ));
    let err = run(port.list_orders(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        SalesError::Unavailable("The Sales workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpSalesPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_quotes(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        SalesError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_quote("")).expect_err("empty id must fail");
    assert_eq!(err, SalesError::Invalid("quote id is required".to_owned()));
    let err = run(port.get_order("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        SalesError::Invalid("sales order id is required".to_owned())
    );
}

#[test]
fn http_list_malformed_bodies_are_unavailable() {
    let bodies = [
        r#"{"data":{"nextCursor":null},"context":{}}"#,
        r#"{"data":{"items":{},"nextCursor":null},"context":{}}"#,
        r#"{"data":{"items":[],"nextCursor":5},"context":{}}"#,
        r#"{"data":{"items":[]},"context":{}}"#,
        r#"{"context":{}}"#,
        r#"{"data":null,"context":{}}"#,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"sales","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0,"total_minor":999}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":"100","tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.list_quotes(None)).expect_err("malformed list must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
    }
    let port = http(Rec::new(
        200,
        r##"{"data":{"items":[{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}],"nextCursor":null},"context":{}}"##,
    ));
    let err = run(port.list_orders(None)).expect_err("quote row in sales list must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
}

#[test]
fn http_detail_malformed_bodies_are_unavailable() {
    let bodies = [
        r##"{"data":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0}},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":{}},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":7,"number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r##"{"data":{"order":{"id":"q2","kind":"quote","number":"QT-1","party_id":"p1","state":"draft","currency":"THB","subtotal_minor":100,"tax_minor":0},"lines":[{"id":"l1"}]},"context":{}}"##,
        r#"{"context":{}}"#,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        let err = run(port.get_quote("q1")).expect_err("malformed detail must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
    }
}

#[test]
fn http_detail_generic_404_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_quote("q9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_order("o9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_quote("q9")).expect_err("codeless 404 must fail"),
        SalesError::NotFound
    );
}

#[test]
fn http_detail_denied_and_transport_are_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_quote("q1")).expect_err("denied detail must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_order("o1")).expect_err("denied detail must fail"),
        SalesError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SALES_PERMISSION_REQUIRED","message":"No sales read"}}"#,
    ));
    assert_eq!(
        run(port.list_quotes(None)).expect_err("denied list must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_quote("q1")).expect_err("transport detail must fail"),
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        500,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.get_order("o1")).expect_err("server detail must fail");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
}

#[test]
fn http_quote_detail_read_is_by_id_only() {
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_quote_detail("q1"))
        .expect("quote detail")
        .expect("some detail");
    assert_eq!(detail.doc.number, "QT-1");
    assert_eq!(detail.doc.counterparty, "Acme");
    assert_eq!(detail.version, 2);
    assert_eq!(detail.party_id, "p1");
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].sku, "SKU1");
    assert!(!detail.discount_approval_required);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1"
    );
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec);
    assert_eq!(
        run(port.get_order_detail("q1")).expect("wrong-kind detail"),
        None
    );
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.get_order_detail("o1"))
        .expect("order detail")
        .expect("some detail");
    assert_eq!(detail.doc.number, "SO-1");
    assert_eq!(detail.doc.counterparty, "Northstar");
    assert_eq!(detail.version, 3);
    assert_eq!(detail.note, "Handle with care");
    assert!(detail.discount_approval_required);
    assert_eq!(rec.calls().len(), 1);
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec);
    assert_eq!(
        run(port.get_quote_detail("o1")).expect("wrong-kind detail"),
        None
    );
}

#[test]
fn http_detail_missing_fields_are_unavailable() {
    let variants = [
        QUOTE_DETAIL.replace("\"party_name\":\"Acme\",", ""),
        QUOTE_DETAIL.replace("\"discount_approval_required\":0}", "}"),
        QUOTE_DETAIL.replace("\"discount_approval_required\":0", "\"discount_approval_required\":2"),
        QUOTE_DETAIL.replace("\"note\":\"\",", ""),
        QUOTE_DETAIL.replace("\"order_date\":\"2026-01-01\",", ""),
    ];
    for body in &variants {
        let rec = Rec::new(200, body);
        let port = http(rec.clone());
        let err = run(port.get_quote_detail("q1")).expect_err("detail must fail");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "expected unavailable for {body}, got {err:?}"
        );
        assert_eq!(rec.calls().len(), 1);
        let port = http(Rec::new(200, body));
        let err = run(port.get_quote("q1")).expect_err("doc read must fail");
        assert!(matches!(err, SalesError::Unavailable(_)));
    }
}

#[test]
fn http_get_doc_incomplete_lines_are_unavailable() {
    let body = r##"{"data":{"order":{"id":"q1","kind":"quote","number":"QT-1","company_id":"co1","branch_id":"bkk","party_id":"p1","party_name":"Acme","state":"draft","currency":"THB","order_date":"2026-01-01","due_date":"2026-01-15","note":"","version":2,"subtotal_minor":170000,"tax_minor":16400,"discount_approval_required":0},"lines":[{"id":"l1"}]},"context":{}}"##;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let err = run(port.get_quote("q1")).expect_err("incomplete lines must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(200, body));
    let err = run(port.get_quote_detail("q1")).expect_err("incomplete lines must fail");
    assert!(matches!(err, SalesError::Unavailable(_)));
}

#[test]
fn http_detail_not_found_denied_and_transport_semantics() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q9")).expect("read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    ));
    assert_eq!(run(port.get_order_detail("o9")).expect("read"), None);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q1")).expect_err("denied detail must fail"),
        SalesError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_order_detail("o1")).expect_err("transport detail must fail"),
        SalesError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_quote_detail("q9")).expect_err("generic 404 must fail"),
        SalesError::NotFound
    );
}

fn http_post(transport: PostRec) -> HttpSalesPort<PostRec> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn http_reservation_reason_counts_scalars() {
    let receipt = r#"{"data":{"id":"o1","version":3},"context":{}}"#;
    let rec = PostRec::with_readback(receipt, &order_readback("confirmed", 3));
    let port = http_post(rec.clone());
    let reason = "é".repeat(500);
    let got = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        &reason,
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect("reservation");
    assert_eq!(got.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/o1"),
        "reservation readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/reservations"
    );
    let rec = PostRec::new(200, receipt);
    let port = http_post(rec.clone());
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        &"é".repeat(501),
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("overlong reason must fail locally");
    assert_eq!(
        err,
        SalesError::Invalid("Add a reservation reason of 3 to 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = PostRec::new(200, receipt);
    let port = http_post(rec.clone());
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "éé",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        SalesError::Invalid("Add a reservation reason of 3 to 500 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens() {
    let css = include_str!("../src/sales.css");
    for token in [
        "--ui-font-sans",
        "--ui-ink-strong",
        "--ui-muted",
        "--ui-card",
        "--ui-line",
        "--ui-line-strong",
        "--ui-brand",
        "--ui-brand-strong",
        "--ui-brand-soft",
        "--ui-on-brand",
        "--ui-red",
        "--ui-green",
        "--ui-radius-lg",
        "--ui-radius-md",
        "--ui-control-height",
        "--ui-motion-fast",
        "--ui-ease-standard",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    for hex in ["#17202b", "#62748a", "#d8e0ea", "#b9cbdf", "#1d5fb8"] {
        assert!(
            css.contains(&format!("var(--ui-")),
            "hex {hex} has no token fallback context"
        );
        assert!(!css.contains(&format!(":{hex}")), "bare hex {hex} after colon");
        assert!(!css.contains(&format!(" {hex}")), "bare hex {hex} after space");
    }
}

#[test]
fn css_keyboard_focus_and_reduced_motion_hold() {
    let css = include_str!("../src/sales.css");
    assert!(css.contains(":focus-visible"));
    assert!(css.contains(".sal-input:focus-visible"));
    assert!(css.contains(".sal-row:focus-visible"));
    assert!(css.contains(".sal-btn:focus-visible"));
    assert!(css.contains("@media (prefers-reduced-motion: reduce)"));
    assert!(css.contains("transition:none"));
    assert!(css.contains("animation:none"));
}

#[test]
fn approve_reason_counts_code_points() {
    assert!(approve_reason_ok(true, "abcde"));
    assert!(approve_reason_ok(true, "  abcde  "));
    assert!(!approve_reason_ok(true, "abcd"));
    assert!(!approve_reason_ok(true, "😀😀😀"));
    assert!(approve_reason_ok(true, &"😀".repeat(5)));
    assert!(approve_reason_ok(true, &"a".repeat(1000)));
    assert!(!approve_reason_ok(true, &"a".repeat(1001)));
    assert!(approve_reason_ok(false, ""));
}

fn without_tests(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    let mut lines = src.lines();
    while let Some(line) = lines.next() {
        if line == "#[cfg(test)]" {
            match lines.next() {
                Some(next) if next.starts_with("mod ") && next.trim_end().ends_with('{') => {
                    for inner in lines.by_ref() {
                        if inner == "}" {
                            break;
                        }
                    }
                    continue;
                }
                Some(next) => {
                    out.push_str(next);
                    out.push('\n');
                    continue;
                }
                None => break,
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[test]
fn screens_source_has_no_mock_rows() {
    let src = without_tests(include_str!("../src/screens.rs"));
    let port = without_tests(include_str!("../src/port.rs"));
    let docs = without_tests(include_str!("../src/port/documents.rs"));
    for banned in ["Mock::", "sample()", "QT-1", "SO-1", "Acme"] {
        assert!(!src.contains(banned), "screens.rs contains {banned}");
        assert!(!port.contains(banned), "port.rs contains {banned}");
        assert!(!docs.contains(banned), "port/documents.rs contains {banned}");
    }
}

fn plist_draft() -> PriceList {
    PriceList {
        id: "pl1".to_owned(),
        company_id: "co1".to_owned(),
        name: "Standard THB".to_owned(),
        currency: "THB".to_owned(),
        customer_id: None,
        customer_name: None,
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 500,
        status: "draft".to_owned(),
        version: 2,
        created_by: "u1".to_owned(),
        approved_by: None,
        approval_reason: None,
        activated_at: None,
    }
}

fn plist_active() -> PriceList {
    PriceList {
        id: "pl2".to_owned(),
        company_id: "co1".to_owned(),
        name: "VIP".to_owned(),
        currency: "THB".to_owned(),
        customer_id: Some("c1".to_owned()),
        customer_name: Some("Acme".to_owned()),
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 1000,
        status: "active".to_owned(),
        version: 3,
        created_by: "u1".to_owned(),
        approved_by: Some("u2".to_owned()),
        approval_reason: Some("Approved pricing".to_owned()),
        activated_at: Some(300),
    }
}

fn price_input() -> PriceInput {
    PriceInput {
        name: "Standard THB".to_owned(),
        currency: "thb".to_owned(),
        customer_id: None,
        valid_from: "2026-01-01".to_owned(),
        valid_until: "2026-12-31".to_owned(),
        max_bps: 500,
        items: vec![PriceItemIn {
            product_id: "prod1".to_owned(),
            price_minor: 19_900,
            tax_bps: 700,
        }],
    }
}

fn draft_item() -> DraftItem {
    DraftItem {
        key: "row-0".to_owned(),
        product: "prod1".to_owned(),
        price: "199.00".to_owned(),
        tax: "700".to_owned(),
    }
}

const WS_BODY: &str = r##"{"lists":[{"id":"pl1","company_id":"co1","name":"Standard THB","currency":"THB","customer_id":null,"valid_from":"2026-01-01","valid_until":"2026-12-31","max_auto_discount_bps":500,"status":"draft","version":2,"created_by":"u1","approved_by":null,"approval_reason":null,"activated_at":null,"created_at":100,"updated_at":200,"customer_name":null},{"id":"pl2","company_id":"co1","name":"VIP","currency":"THB","customer_id":"c1","valid_from":"2026-01-01","valid_until":"2026-12-31","max_auto_discount_bps":1000,"status":"active","version":3,"created_by":"u1","approved_by":"u2","approval_reason":"Approved pricing","activated_at":300,"created_at":100,"updated_at":300,"customer_name":"Acme"}],"items":[{"id":"i1","price_list_id":"pl1","product_id":"prod1","price_minor":19900,"tax_bps":700,"ordinal":1,"sku":"SKU1","product_name":"Widget"},{"id":"i3","price_list_id":"pl1","product_id":"prod3","price_minor":500,"tax_bps":0,"ordinal":0,"sku":"SKU3","product_name":"Gadget"},{"id":"i2","price_list_id":"pl2","product_id":"prod2","price_minor":250,"tax_bps":700,"ordinal":0,"sku":"SKU2","product_name":"Cable"}]}"##;

fn post_http(transport: PostRec) -> HttpSalesPort<PostRec> {
    HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn price_helpers_format_and_parse() {
    assert_eq!(price_text(19_900), "199.00");
    assert_eq!(price_text(0), "0.00");
    assert_eq!(price_text(5), "0.05");
    assert_eq!(price_text(-500), "-5.00");
    assert_eq!(parse_price_minor("199"), Some(19_900));
    assert_eq!(parse_price_minor("199.5"), Some(19_950));
    assert_eq!(parse_price_minor("0.05"), Some(5));
    assert_eq!(parse_price_minor(" 12.3 "), Some(1_230));
    assert_eq!(parse_price_minor("1.234"), None);
    assert_eq!(parse_price_minor("1."), None);
    assert_eq!(parse_price_minor(".5"), None);
    assert_eq!(parse_price_minor("-1"), None);
    assert_eq!(parse_price_minor("1.2.3"), None);
    assert_eq!(parse_price_minor(""), None);
    assert_eq!(parse_bps("500"), Some(500));
    assert_eq!(parse_bps("0"), Some(0));
    assert_eq!(parse_bps("10001"), None);
    assert_eq!(parse_bps("-1"), None);
    assert_eq!(parse_bps("5.0"), None);
    assert_eq!(bps_text(500), "5.00%");
    assert_eq!(bps_text(5), "0.05%");
    assert_eq!(bps_text(10_000), "100.00%");
    assert!(price_status_ok(""));
    assert!(price_status_ok("active"));
    assert!(!price_status_ok("paused"));
    assert_eq!(price_status_text("superseded"), "Superseded");
    assert_eq!(price_actions("draft"), vec![PriceAct::Activate, PriceAct::Cancel]);
    assert!(price_actions("active").is_empty());
    assert!(price_actions("cancelled").is_empty());
    assert!(!price_reason_ok("abc"));
    assert!(price_reason_ok("abcde"));
    assert!(price_reason_ok("ab\ncde"));
    assert!(!price_reason_ok("abcd\u{1}"));
    let key = price_key("pl1", "activate", 2, "abcdef0123456789abcdef0123456789");
    assert!(key.len() <= 100);
    assert!(key.contains("activate"));
    assert!(price_create_key("abcdef0123456789abcdef0123456789").len() <= 100);
}

#[test]
fn price_form_input_builds_and_rejects() {
    let ok = price_form_input(
        "  Standard THB ",
        "thb",
        "",
        "2026-01-01",
        "2026-12-31",
        "500",
        &[draft_item()],
    )
    .expect("valid form");
    assert_eq!(ok.name, "Standard THB");
    assert_eq!(ok.currency, "THB");
    assert_eq!(ok.customer_id, None);
    assert_eq!(ok.max_bps, 500);
    assert_eq!(ok.items[0].product_id, "prod1");
    assert_eq!(ok.items[0].price_minor, 19_900);
    assert_eq!(ok.items[0].tax_bps, 700);
    let scoped = price_form_input(
        "VIP list",
        "USD",
        "c1",
        "2026-01-01",
        "2026-01-01",
        "0",
        &[draft_item()],
    )
    .expect("scoped form");
    assert_eq!(scoped.customer_id.as_deref(), Some("c1"));
    assert_eq!(
        price_form_input("ab", "THB", "", "2026-01-01", "2026-12-31", "0", &[draft_item()])
            .expect_err("short name"),
        "Use a price-list name of 3 to 160 characters."
    );
    assert!(price_form_input(
        "Valid name",
        "THB",
        "",
        "2026-12-31",
        "2026-01-01",
        "0",
        &[draft_item()]
    )
    .is_err());
    assert!(price_form_input(
        "Valid name",
        "THB",
        "",
        "2026-01-01",
        "2026-12-31",
        "10001",
        &[draft_item()]
    )
    .is_err());
    let mut dup = draft_item();
    dup.key = "row-1".to_owned();
    assert_eq!(
        price_form_input(
            "Valid name",
            "THB",
            "",
            "2026-01-01",
            "2026-12-31",
            "0",
            &[draft_item(), dup]
        )
        .expect_err("duplicate product"),
        "Each product may appear once."
    );
    let mut bad_price = draft_item();
    bad_price.price = "1.234".to_owned();
    assert_eq!(
        price_form_input(
            "Valid name",
            "THB",
            "",
            "2026-01-01",
            "2026-12-31",
            "0",
            &[bad_price]
        )
        .expect_err("bad price"),
        "Enter each price with up to two decimals."
    );
    assert!(price_form_input("Valid name", "THB", "", "2026-01-01", "2026-12-31", "0", &[])
        .is_err());
}

#[test]
fn price_rows_filter_and_items() {
    let lists = vec![plist_draft(), plist_active()];
    let rows = price_rows(&lists);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Standard THB");
    assert!(rows[0].sub.contains("draft"));
    assert!(rows[0].sub.contains("All customers"));
    assert_eq!(rows[0].amount, "THB · max 5.00%");
    assert_eq!(rows[1].amount, "THB · max 10.00%");
    assert_eq!(price_filter(&lists, "vip", "").len(), 1);
    assert_eq!(price_filter(&lists, "acme", "")[0].id, "pl2");
    assert_eq!(price_filter(&lists, "", "draft")[0].id, "pl1");
    assert_eq!(price_filter(&lists, "", "").len(), 2);
    assert!(price_filter(&lists, "missing", "").is_empty());
    let ws = PriceWorkspace {
        lists: lists.clone(),
        items: vec![
            PriceItem {
                id: "i1".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU1".to_owned(),
                product_name: "Widget".to_owned(),
                price_minor: 19_900,
                tax_bps: 700,
                ordinal: 1,
            },
            PriceItem {
                id: "i3".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod3".to_owned(),
                sku: "SKU3".to_owned(),
                product_name: "Gadget".to_owned(),
                price_minor: 500,
                tax_bps: 0,
                ordinal: 0,
            },
        ],
    };
    let items = price_items_of(&ws, "pl1");
    assert_eq!(items[0].id, "i3");
    assert_eq!(items[1].id, "i1");
    let drafts = draft_items_of(&items);
    assert_eq!(drafts[1].product, "prod1");
    assert_eq!(drafts[1].price, "199.00");
    assert_eq!(drafts[1].tax, "700");
    let row = price_item_row(&items[1], "THB");
    assert_eq!(row.title, "Widget");
    assert_eq!(row.amount, "199.00 THB");
    assert!(price_items_of(&ws, "pl2").is_empty());
}

#[test]
fn http_pricing_workspace_parse() {
    let rec = Rec::new(200, WS_BODY);
    let port = http(rec.clone());
    let ws = run(port.pricing_workspace()).expect("workspace");
    assert_eq!(ws.lists.len(), 2);
    assert_eq!(ws.items.len(), 3);
    assert_eq!(ws.lists[0].name, "Standard THB");
    assert_eq!(ws.lists[0].status, "draft");
    assert_eq!(ws.lists[0].customer_id, None);
    assert_eq!(ws.lists[1].approved_by.as_deref(), Some("u2"));
    assert_eq!(ws.lists[1].activated_at, Some(300));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/price-list-workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let enveloped = format!(r#"{{"data":{WS_BODY},"context":{{}}}}"#);
    let port = http(Rec::new(200, &enveloped));
    let ws = run(port.pricing_workspace()).expect("enveloped workspace");
    assert_eq!(ws.lists.len(), 2);
}

#[test]
fn http_pricing_workspace_rejects_malformed() {
    let cases = [
        WS_BODY.replace("\"company_id\":\"co1\"", "\"company_id\":\"other\""),
        WS_BODY.replace("\"approved_by\":\"u2\"", "\"approved_by\":null"),
        WS_BODY.replace("\"status\":\"active\"", "\"status\":\"paused\""),
        WS_BODY.replace("\"price_list_id\":\"pl2\"", "\"price_list_id\":\"pl9\""),
        WS_BODY.replace("\"id\":\"pl2\"", "\"id\":\"pl1\""),
        WS_BODY.replace("\"name\":\"Standard THB\"", "\"name\":\"Ab\""),
        format!("{{\"extra\":1,{}", &WS_BODY[1..]),
    ];
    for body in cases {
        let port = http(Rec::new(200, &body));
        let err = run(port.pricing_workspace()).expect_err("must be unavailable");
        assert!(
            matches!(err, SalesError::Unavailable(_)),
            "unexpected error {err:?}"
        );
    }
}

#[test]
fn http_pricing_workspace_errors() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.pricing_workspace()).expect_err("401"),
        SalesError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"COMPANY_PRICING_SCOPE_REQUIRED","message":"Use a Company sales assignment."}}"#,
    ));
    assert_eq!(
        run(port.pricing_workspace()).expect_err("403"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_WORKSPACE_UNAVAILABLE","message":"unavailable"}}"#,
    ));
    assert!(matches!(
        run(port.pricing_workspace()).expect_err("503"),
        SalesError::Unavailable(_)
    ));
    let rec = Rec::new(200, WS_BODY);
    let port = HttpSalesPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.pricing_workspace()).expect_err("empty slug"),
        SalesError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.pricing_workspace()).expect_err("mock has no workspace"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_create_price_list_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"price-list-test-key-1","status":"draft","version":1},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.create_price_list(&price_input(), "test-key-1")).expect("create");
    assert_eq!(receipt.id, "price-list-test-key-1");
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("test-key-1"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"name\":\"Standard THB\""));
    assert!(body.contains("\"currency\":\"THB\""));
    assert!(body.contains("\"customerId\":null"));
    assert!(body.contains("\"maxAutoDiscountBps\":500"));
    assert!(body.contains("\"productId\":\"prod1\""));
    assert!(body.contains("\"price\":\"199.00\""));
    assert!(body.contains("\"taxBps\":700"));
    let wrong = PostRec::new(
        200,
        r#"{"data":{"id":"price-list-other","status":"draft","version":1},"context":{}}"#,
    );
    let port = post_http(wrong);
    assert!(matches!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_update_and_decide_shapes() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"draft","version":3},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2"))
        .expect("update");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing/pl1/edit"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"active","version":3},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "  Approved pricing  ",
        "test-key-3",
    ))
    .expect("activate");
    assert_eq!(receipt.status, "active");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/pricing/pl1"
    );
    assert!(calls[0].0.contains("\"action\":\"activate\""));
    assert!(calls[0].0.contains("\"reason\":\"Approved pricing\""));
    assert!(calls[0].0.contains("\"expectedVersion\":2"));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"pl1","status":"cancelled","version":3},"context":{}}"#,
    ));
    let receipt = run(port.decide_price_list(
        "pl1",
        PriceAct::Cancel,
        2,
        "No longer needed",
        "test-key-4",
    ))
    .expect("cancel");
    assert_eq!(receipt.status, "cancelled");
}

#[test]
fn http_pricing_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let mut bad = price_input();
    bad.name = "ab".to_owned();
    assert!(matches!(
        run(port.create_price_list(&bad, "test-key-1")).expect_err("short name"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.decide_price_list("pl1", PriceAct::Activate, 2, "abc", "test-key-3"))
            .expect_err("short reason"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_price_list("pl1", &price_input(), 0, "test-key-2"))
            .expect_err("zero version"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_price_list(&price_input(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    let long_key = "a".repeat(101);
    assert!(matches!(
        run(port.create_price_list(&price_input(), &long_key)).expect_err("long key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_pricing_command_errors() {
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    assert_eq!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        409,
        r#"{"error":{"code":"PRICE_LIST_CHANGED","message":"The price list changed. Reload and try again."}}"#,
    ));
    assert_eq!(
        run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("409"),
        SalesError::Conflict("The price list changed. Reload and try again.".to_owned())
    );
    let port = post_http(PostRec::new(
        422,
        r#"{"error":{"code":"PRICE_LIST_PRODUCT_INVALID","message":"Every price-list product must be active."}}"#,
    ));
    assert_eq!(
        run(port.create_price_list(&price_input(), "test-key-1")).expect_err("422"),
        SalesError::Invalid("Every price-list product must be active.".to_owned())
    );
    let port = post_http(PostRec::new(
        404,
        r#"{"error":{"code":"PRICE_LIST_NOT_FOUND","message":"Price list not found in this workspace."}}"#,
    ));
    assert_eq!(
        run(port.decide_price_list("pl9", PriceAct::Cancel, 1, "No longer needed", "test-key-9"))
            .expect_err("404"),
        SalesError::NotFound
    );
}

fn svc_product() -> SvcProduct {
    SvcProduct {
        id: "p1".to_owned(),
        sku: "SVC-1".to_owned(),
        name: "Support".to_owned(),
        unit: "each".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
        status: "active".to_owned(),
        version: 1,
    }
}

fn svc_view() -> SvcView {
    SvcView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some("ctx-1".to_owned()),
        currency: Some("THB".to_owned()),
        can_create: true,
        products: vec![svc_product()],
        unavailable_reason: None,
    }
}

fn svc_input() -> SvcInput {
    SvcInput {
        sku: "SVC-9".to_owned(),
        name: "New service".to_owned(),
        unit: "each".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
    }
}

fn doc_line_in() -> DocLineIn {
    DocLineIn {
        product_id: "prod-1".to_owned(),
        quantity_milli: 2000,
        price_minor: 1250,
        tax_bps: 700,
    }
}

fn doc_input() -> DocInput {
    DocInput {
        kind: "quote".to_owned(),
        party_id: "party-1".to_owned(),
        warehouse_id: None,
        order_date: "2026-01-10".to_owned(),
        due_date: "2026-01-20".to_owned(),
        note: String::new(),
        price_list_id: None,
        discount_reason: None,
        lines: vec![doc_line_in()],
    }
}

fn doc_form() -> DocEditorForm {
    DocEditorForm {
        source: "new".to_owned(),
        party: " party-1 ".to_owned(),
        warehouse: " wh-1 ".to_owned(),
        order_date: "2026-01-10".to_owned(),
        due_date: "2026-01-20".to_owned(),
        note: " handle with care ".to_owned(),
        price_list: "pl-1".to_owned(),
        discount: "Reviewed".to_owned(),
        lines: vec![DocDraftLine {
            key: "row-1".to_owned(),
            product: " prod-1 ".to_owned(),
            quantity: "2.5".to_owned(),
            price: "12.5".to_owned(),
            tax: "700".to_owned(),
        }],
        next: 1,
    }
}

const SVC_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":1250,"taxBps":700,"status":"active","version":1},{"id":"p2","sku":"SVC-2","name":"Old service","unit":"hour","priceMinor":0,"taxBps":0,"status":"archived","version":3}],"unavailableReason":null},"context":{}}"##;

#[test]
fn http_service_view_request_and_parse() {
    let rec = Rec::new(200, SVC_BODY);
    let port = http(rec.clone());
    let view = run(port.service_view()).expect("service view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert_eq!(view.context_key.as_deref(), Some("ctx-1"));
    assert_eq!(view.currency.as_deref(), Some("THB"));
    assert!(view.can_create);
    assert_eq!(view.unavailable_reason, None);
    assert_eq!(view.products.len(), 2);
    assert_eq!(view.products[0].sku, "SVC-1");
    assert_eq!(view.products[0].price_minor, 1250);
    assert_eq!(view.products[0].tax_bps, 700);
    assert_eq!(view.products[1].status, "archived");
    assert_eq!(view.products[1].version, 3);
    let rows = svc_rows(&view);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Support");
    assert_eq!(rows[0].sub, "SVC-1 · each · Active");
    assert_eq!(rows[0].amount, "12.50 THB");
    assert_eq!(rows[1].sub, "SVC-2 · hour · Archived");
    assert_eq!(rows[1].amount, "0.00 THB");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-service-products"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_service_view_unavailable_reasons_gate_create() {
    let cases: [(&str, &str, bool); 3] = [
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":false,"products":[],"unavailableReason":"authority-required"}}"##,
            "Use a current authorized Sales work role.",
            false,
        ),
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":false,"products":[],"unavailableReason":"purchase-required"}}"##,
            "Current Sales purchase history access is required.",
            false,
        ),
        (
            r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":false,"products":[],"unavailableReason":"sales-posting-required"}}"##,
            "Prepare and independently review Sales posting before adding services.",
            true,
        ),
    ];
    for (body, notice, available) in cases {
        let port = http(Rec::new(200, body));
        let view = run(port.service_view()).expect("view");
        assert_eq!(view.available, available);
        assert_eq!(svc_notice(&view), vec![notice.to_owned()]);
        assert!(!svc_can_create(&view));
    }
    let port = http(Rec::new(200, SVC_BODY));
    let view = run(port.service_view()).expect("view");
    assert!(svc_can_create(&view));
    assert_eq!(svc_notice(&view), Vec::<String>::new());
}

#[test]
fn http_service_view_malformed_bodies_are_unavailable() {
    let bodies: [&str; 8] = [
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[],"unavailableReason":null,"extra":1}}"##,
        r##"{"data":{"companyId":"other","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"currency":null,"canCreate":true,"products":[],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":false,"products":[],"unavailableReason":"unknown-reason"}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":-1,"taxBps":700,"status":"active","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":10001,"status":"active","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":0,"status":"draft","version":1}],"unavailableReason":null}}"##,
        r##"{"data":{"companyId":"co1","available":true,"contextKey":"ctx-1","currency":"THB","canCreate":true,"products":[{"id":"p1","sku":"SVC-1","name":"Support","unit":"each","priceMinor":100,"taxBps":0,"status":"active","version":1},{"id":"p1","sku":"SVC-2","name":"Again","unit":"each","priceMinor":100,"taxBps":0,"status":"active","version":1}],"unavailableReason":null}}"##,
    ];
    for body in bodies {
        let port = http(Rec::new(200, body));
        assert!(matches!(
            run(port.service_view()).expect_err("malformed view"),
            SalesError::Unavailable(_)
        ));
    }
}

#[test]
fn http_create_service_product_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-1","version":1},"context":{}}"#,
    );
    let port = post_http(rec.clone());
    let receipt = run(
        port.create_service_product(&svc_input(), "test-key-1"),
    )
    .expect("create");
    assert_eq!(receipt.id, "products-test-key-1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-service-products"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("test-key-1")
    );
    assert!(calls[0].0.contains("\"itemType\":\"service\""));
    assert!(calls[0].0.contains("\"trackingMode\":\"none\""));
    assert!(calls[0].0.contains("\"sku\":\"SVC-9\""));
    assert!(calls[0].0.contains("\"name\":\"New service\""));
    assert!(calls[0].0.contains("\"unit\":\"each\""));
    assert!(calls[0].0.contains("\"price\":\"12.50\""));
    assert!(calls[0].0.contains("\"taxBps\":700"));
    assert!(calls[0].0.contains("\"status\":\"active\""));
}

#[test]
fn http_create_service_product_defaults_unit() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-2","version":1}}"#,
    );
    let port = post_http(rec.clone());
    let mut input = svc_input();
    input.unit = "  ".to_owned();
    let receipt = run(port.create_service_product(&input, "test-key-2")).expect("create");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert!(calls[0].0.contains("\"unit\":\"each\""));
}

#[test]
fn http_create_service_product_receipt_and_errors() {
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"products-other","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"products-test-key-1","version":2}}"#,
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("wrong version"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        422,
        r#"{"error":{"code":"COMMERCE_SALES_SERVICE_PRODUCT_INVALID","message":"Use a valid service product."}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("422"),
        SalesError::Invalid("Use a valid service product.".to_owned())
    );
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_SERVICE_PRODUCT_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("401"),
        SalesError::Unauthorized
    );
}

#[test]
fn http_create_service_product_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let mut short_sku = svc_input();
    short_sku.sku = "S".to_owned();
    assert!(matches!(
        run(port.create_service_product(&short_sku, "test-key-1")).expect_err("short sku"),
        SalesError::Invalid(_)
    ));
    let mut short_name = svc_input();
    short_name.name = "N".to_owned();
    assert!(matches!(
        run(port.create_service_product(&short_name, "test-key-1")).expect_err("short name"),
        SalesError::Invalid(_)
    ));
    let mut negative = svc_input();
    negative.price_minor = -1;
    assert!(matches!(
        run(port.create_service_product(&negative, "test-key-1")).expect_err("negative price"),
        SalesError::Invalid(_)
    ));
    let mut bad_tax = svc_input();
    bad_tax.tax_bps = 10_001;
    assert!(matches!(
        run(port.create_service_product(&bad_tax, "test-key-1")).expect_err("tax range"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_service_product(&svc_input(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn svc_helpers_format_parse_and_gate() {
    assert_eq!(svc_status_text("active"), "Active");
    assert_eq!(svc_status_text("archived"), "Archived");
    assert_eq!(svc_status_text("other"), "other");
    let row = svc_row(&svc_product(), "THB");
    assert_eq!(row.id, "p1");
    assert_eq!(row.title, "Support");
    assert_eq!(row.sub, "SVC-1 · each · Active");
    assert_eq!(row.amount, "12.50 THB");
    assert_eq!(svc_row(&svc_product(), "").amount, "12.50");
    assert_eq!(parse_tax_percent("7"), Some(700));
    assert_eq!(parse_tax_percent("7.5"), Some(750));
    assert_eq!(parse_tax_percent("0.05"), Some(5));
    assert_eq!(parse_tax_percent("100"), Some(10_000));
    assert_eq!(parse_tax_percent("100.01"), None);
    assert_eq!(parse_tax_percent("7.555"), None);
    assert_eq!(parse_tax_percent("-1"), None);
    assert_eq!(parse_tax_percent(""), None);
    let mut view = svc_view();
    assert!(svc_can_create(&view));
    view.can_create = false;
    assert!(!svc_can_create(&view));
    view.can_create = true;
    view.available = false;
    assert!(!svc_can_create(&view));
}

#[test]
fn svc_form_input_validates_fields() {
    let input = svc_form_input(" SVC-9 ", " New service ", " ", "12.5", "7.5").expect("input");
    assert_eq!(input.sku, "SVC-9");
    assert_eq!(input.name, "New service");
    assert_eq!(input.unit, "each");
    assert_eq!(input.price_minor, 1250);
    assert_eq!(input.tax_bps, 750);
    assert!(svc_form_input("S", "New service", "each", "1", "0").is_err());
    assert!(svc_form_input("SVC-9", "N", "each", "1", "0").is_err());
    assert!(
        svc_form_input("SVC-9", "New service", &"u".repeat(31), "1", "0").is_err()
    );
    assert!(svc_form_input("SVC-9", "New service", "each", "1.234", "0").is_err());
    assert!(svc_form_input("SVC-9", "New service", "each", "1", "100.01").is_err());
    assert!(svc_form_input("SVC-9", "New service", "each", "", "0").is_err());
}

fn fu_item() -> FuItem {
    FuItem {
        id: "f1".to_owned(),
        order_id: "o1".to_owned(),
        order_number: "SO-1".to_owned(),
        customer_name: "Northstar".to_owned(),
        owner_id: "owner".to_owned(),
        owner_name: "Ada Owner".to_owned(),
        owner_eligible: true,
        due_date: "2026-10-01".to_owned(),
        next_action: "Call customer".to_owned(),
        status: "open".to_owned(),
        version: 2,
    }
}

fn fu_view() -> FuView {
    FuView {
        order: Some(FuSource {
            id: "o1".to_owned(),
            kind: "sales".to_owned(),
            number: "SO-1".to_owned(),
            party_name: "Northstar".to_owned(),
            state: "confirmed".to_owned(),
        }),
        items: vec![fu_item()],
        recipients: vec![FuRecipient {
            id: "owner".to_owned(),
            name: "Ada Owner".to_owned(),
        }],
        can_create: true,
        can_manage: false,
        user_id: "owner".to_owned(),
    }
}

fn fu_create() -> FuCreate {
    FuCreate {
        order_id: "o1".to_owned(),
        owner_id: "owner".to_owned(),
        due_date: "2026-10-01".to_owned(),
        next_action: "Call customer".to_owned(),
    }
}

fn nt_note() -> NtNote {
    NtNote {
        id: "n1".to_owned(),
        company_id: "co1".to_owned(),
        customer_id: "p1".to_owned(),
        order_id: Some("o1".to_owned()),
        channel: "phone".to_owned(),
        occurred_at: 1_768_473_000_000,
        body: "Called Northstar about delivery".to_owned(),
        status: "active".to_owned(),
        version: 2,
        created_by: "owner".to_owned(),
        created_at: 1_768_473_000_000,
        updated_at: 1_768_480_000_000,
        can_change: true,
    }
}

fn nt_view() -> NotesView {
    NotesView {
        customer: NtCustomer {
            id: "p1".to_owned(),
            name: "Northstar Co".to_owned(),
            code: "C-1".to_owned(),
            version: 4,
        },
        order: NtOrder {
            id: "o1".to_owned(),
            party_id: "p1".to_owned(),
            party_name: "Northstar".to_owned(),
            number: "SO-1".to_owned(),
            version: 3,
        },
        notes: vec![nt_note()],
        history: vec![
            NtHistory {
                id: "e1".to_owned(),
                note_id: "n1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                body: "Called Northstar about delivery".to_owned(),
                reason: "Initial contact record".to_owned(),
                actor_id: "owner".to_owned(),
                created_at: 1_768_473_000_000,
            },
            NtHistory {
                id: "e2".to_owned(),
                note_id: "n1".to_owned(),
                version: 2,
                action: "correct".to_owned(),
                body: "Called Northstar about delivery".to_owned(),
                reason: "Fixed the delivery date".to_owned(),
                actor_id: "owner".to_owned(),
                created_at: 1_768_480_000_000,
            },
        ],
        can_create: true,
    }
}

fn nt_create() -> NtCreate {
    NtCreate {
        order_id: "o1".to_owned(),
        expected_version: 3,
        channel: "phone".to_owned(),
        occurred_at: 1_768_473_000_000,
        body: "Called Northstar about delivery".to_owned(),
    }
}

const NOTES_VIEW: &str = r##"{"data":{"customer":{"id":"p1","name":"Northstar Co","code":"C-1","version":4},"order":{"id":"o1","party_id":"p1","party_name":"Northstar","number":"SO-1","version":3},"notes":[{"id":"n1","company_id":"co1","customer_id":"p1","order_id":"o1","channel":"phone","occurred_at":1768473000000,"body":"Called Northstar about delivery","status":"active","version":2,"created_by":"owner","created_at":1768473000000,"updated_at":1768480000000,"canChange":true}],"history":[{"id":"e1","note_id":"n1","version":1,"action":"create","body":"Called Northstar about delivery","reason":"Initial contact record","actor_id":"owner","created_at":1768473000000},{"id":"e2","note_id":"n1","version":2,"action":"correct","body":"Called Northstar about delivery","reason":"Fixed the delivery date","actor_id":"owner","created_at":1768480000000}],"canCreate":true},"context":{}}"##;

const FU_WORKSPACE: &str = r##"{"data":{"order":{"id":"o1","kind":"sales","number":"SO-1","party_name":"Northstar","state":"confirmed"},"items":[{"id":"f1","order_id":"o1","order_number":"SO-1","customer_name":"Northstar","owner_id":"owner","owner_name":"Ada Owner","owner_eligible":1,"due_date":"2026-10-01","next_action":"Call customer","status":"open","version":2}],"recipients":[{"id":"owner","name":"Ada Owner"}],"canCreate":true,"canManage":false,"userId":"owner"},"context":{}}"##;

const FU_DETAIL: &str = r##"{"data":{"row":{"id":"f1","order_id":"o1","order_number":"SO-1","customer_name":"Northstar","owner_id":"owner","owner_name":"Ada Owner","owner_eligible":1,"due_date":"2026-10-01","next_action":"Call customer","status":"open","version":2},"history":[{"id":"e1","version":1,"action":"create","due_date":"2026-10-01","reason":"Call customer"},{"id":"e2","version":2,"action":"reassign","due_date":"2026-10-01","reason":"Cover leave"}],"recipients":[{"id":"owner","name":"Ada Owner"}],"canComplete":true,"canManage":true},"context":{}}"##;

#[test]
fn http_followup_workspace_shape() {
    let rec = Rec::new(200, FU_WORKSPACE);
    let port = http(rec.clone());
    let view = run(port.followup_workspace(Some("o1"))).expect("workspace");
    assert_eq!(view.user_id, "owner");
    assert!(view.can_create);
    assert!(!view.can_manage);
    let source = view.order.expect("source");
    assert_eq!(source.number, "SO-1");
    assert_eq!(source.party_name, "Northstar");
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].order_number, "SO-1");
    assert_eq!(view.items[0].customer_name, "Northstar");
    assert!(view.items[0].owner_eligible);
    assert_eq!(view.items[0].version, 2);
    assert_eq!(view.recipients.len(), 1);
    assert_eq!(view.recipients[0].name, "Ada Owner");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups?orderId=o1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::new(200, FU_WORKSPACE);
    let port = http(rec.clone());
    run(port.followup_workspace(None)).expect("team workspace");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups"
    );
}

#[test]
fn http_followup_detail_and_not_found() {
    let rec = Rec::new(200, FU_DETAIL);
    let port = http(rec.clone());
    let detail = run(port.followup_detail("f1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.item.id, "f1");
    assert!(detail.can_complete);
    assert!(detail.can_manage);
    assert_eq!(detail.history.len(), 2);
    assert_eq!(detail.history[1].action, "reassign");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups/f1"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(run(port.followup_detail("gone")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    assert_eq!(
        run(port.followup_detail("f9")).expect_err("generic 404"),
        SalesError::NotFound
    );
    let wrong = FU_DETAIL.replace("\"id\":\"f1\"", "\"id\":\"other\"");
    let port = http(Rec::new(200, &wrong));
    assert!(matches!(
        run(port.followup_detail("f1")).expect_err("id mismatch"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_followup_workspace_malformed_and_denied() {
    let broken = FU_WORKSPACE.replace(",\"owner_eligible\":1", "");
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.followup_workspace(Some("o1"))).expect_err("malformed item"),
        SalesError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.followup_workspace(None)).expect_err("denied"),
        SalesError::Forbidden
    );
}

#[test]
fn mock_has_no_service_catalogue() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.service_view()).expect_err("mock has no view"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.create_service_product(&svc_input(), "test-key-1"))
            .expect_err("mock has no create"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_create_followup_shape() {
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let want_id = format!("followup-{key}");
    let body = serde_json::json!({"data": {"id": want_id.clone(), "version": 1, "status": "open"}, "context": {}}).to_string();
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let mut input = fu_create();
    input.next_action = "  Call customer  ".to_owned();
    let receipt = run(port.create_followup(&input, &key)).expect("create");
    assert_eq!(receipt.id, want_id);
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "open");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"orderId\":\"o1\""));
    assert!(body.contains("\"expectedVersion\":1"));
    assert!(body.contains("\"ownerId\":\"owner\""));
    assert!(body.contains("\"dueDate\":\"2026-10-01\""));
    assert!(body.contains("\"nextAction\":\"Call customer\""));
    let wrong_body = serde_json::json!({"data": {"id": want_id.clone(), "version": 1, "status": "completed"}, "context": {}}).to_string();
    let wrong = PostRec::new(200, &wrong_body);
    let port = http_post(wrong);
    assert!(matches!(
        run(port.create_followup(&fu_create(), &key)).expect_err("wrong status"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_change_followup_shapes() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"completed"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let change = FuChange {
        action: FuAct::Complete,
        owner_id: None,
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789abcdef0123456789");
    let receipt = run(port.change_followup("f1", 2, &change, &key)).expect("complete");
    assert_eq!(receipt.status, "completed");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups/f1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"complete\""));
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(body.contains("\"reason\":\"Customer confirmed\""));
    assert!(!body.contains("\"ownerId\""));
    assert!(!body.contains("\"dueDate\""));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"open"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let reassign = FuChange {
        action: FuAct::Reassign,
        owner_id: Some("owner2".to_owned()),
        due_date: Some("2026-11-02".to_owned()),
        reason: "Cover leave".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Reassign, 2, "abcdef0123456789abcdef0123456789");
    let receipt = run(port.change_followup("f1", 2, &reassign, &key)).expect("reassign");
    assert_eq!(receipt.status, "open");
    let body = rec.calls()[0]
        .0
        .strip_prefix("POST ")
        .expect("post body")
        .to_owned();
    assert!(body.contains("\"action\":\"reassign\""));
    assert!(body.contains("\"ownerId\":\"owner2\""));
    assert!(body.contains("\"dueDate\":\"2026-11-02\""));
}

#[test]
fn followup_validation_stays_local() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":1,"status":"open"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let mut bad_due = fu_create();
    bad_due.due_date = "2026-02-30".to_owned();
    assert!(matches!(
        run(port.create_followup(&bad_due, &key)).expect_err("bad due date"),
        SalesError::Invalid(_)
    ));
    let mut short = fu_create();
    short.next_action = "Go".to_owned();
    assert!(matches!(
        run(port.create_followup(&short, &key)).expect_err("short next action"),
        SalesError::Invalid(_)
    ));
    let mut bad_owner = fu_create();
    bad_owner.owner_id = "a/b".to_owned();
    assert!(matches!(
        run(port.create_followup(&bad_owner, &key)).expect_err("bad owner"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_followup(&fu_create(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    let complete_with_owner = FuChange {
        action: FuAct::Complete,
        owner_id: Some("owner".to_owned()),
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    assert!(matches!(
        run(port.change_followup("f1", 2, &complete_with_owner, &key))
            .expect_err("complete carries no owner"),
        SalesError::Invalid(_)
    ));
    let reassign_no_due = FuChange {
        action: FuAct::Reassign,
        owner_id: Some("owner2".to_owned()),
        due_date: None,
        reason: "Cover leave".to_owned(),
    };
    assert!(matches!(
        run(port.change_followup("f1", 2, &reassign_no_due, &key))
            .expect_err("reassign needs due date"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.change_followup(
            "f1",
            0,
            &FuChange {
                action: FuAct::Cancel,
                owner_id: None,
                due_date: None,
                reason: "Customer asked".to_owned(),
            },
            &key,
        ))
        .expect_err("version required"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn fu_helpers_gate_actions() {
    assert_eq!(fu_status_text("open"), "Open");
    assert_eq!(fu_status_text("completed"), "Completed");
    assert_eq!(fu_status_text("cancelled"), "Cancelled");
    assert_eq!(fu_status_text("other"), "other");
    let row = fu_row(&fu_item());
    assert_eq!(row.id, "f1");
    assert_eq!(row.title, "SO-1");
    assert_eq!(row.sub, "Northstar · Ada Owner · Call customer · Open");
    assert_eq!(row.amount, "Due 2026-10-01");
    let event = FuEvent {
        id: "e1".to_owned(),
        version: 1,
        action: "create".to_owned(),
        due_date: "2026-10-01".to_owned(),
        reason: "Call customer".to_owned(),
    };
    assert_eq!(
        fu_event_text(&event),
        "v1 create — Call customer (due 2026-10-01)"
    );
    assert_eq!(fu_actions(&fu_item(), "owner", false), vec![FuAct::Complete]);
    assert_eq!(
        fu_actions(&fu_item(), "owner", true),
        vec![FuAct::Complete, FuAct::Reassign, FuAct::Cancel]
    );
    assert_eq!(fu_actions(&fu_item(), "manager", false), Vec::<FuAct>::new());
    assert_eq!(
        fu_actions(&fu_item(), "manager", true),
        vec![FuAct::Reassign, FuAct::Cancel]
    );
    let mut closed = fu_item();
    closed.status = "completed".to_owned();
    assert_eq!(fu_actions(&closed, "owner", true), Vec::<FuAct>::new());
    let mut ineligible = fu_item();
    ineligible.owner_eligible = false;
    assert_eq!(
        fu_actions(&ineligible, "owner", false),
        Vec::<FuAct>::new()
    );
    let mut view = fu_view();
    assert!(fu_can_create(&view));
    view.can_create = false;
    assert!(!fu_can_create(&view));
    view.can_create = true;
    view.order = None;
    assert!(!fu_can_create(&view));
    let input = fu_form_input(" o1 ", " owner ", "2026-10-01", " Call customer ")
        .expect("valid create input");
    assert_eq!(input.order_id, "o1");
    assert_eq!(input.owner_id, "owner");
    assert_eq!(input.due_date, "2026-10-01");
    assert_eq!(input.next_action, "Call customer");
    assert!(fu_form_input("", "owner", "2026-10-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "", "2026-10-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "owner", "2026-13-01", "Call customer").is_err());
    assert!(fu_form_input("o1", "owner", "2026-10-01", "Go").is_err());
    let change = fu_change_input(FuAct::Complete, "", "", " Customer confirmed ")
        .expect("valid complete");
    assert_eq!(change.reason, "Customer confirmed");
    assert!(change.owner_id.is_none() && change.due_date.is_none());
    let reassign = fu_change_input(FuAct::Reassign, "owner2", "2026-11-02", "Cover leave")
        .expect("valid reassign");
    assert_eq!(reassign.owner_id.as_deref(), Some("owner2"));
    assert_eq!(reassign.due_date.as_deref(), Some("2026-11-02"));
    assert!(fu_change_input(FuAct::Reassign, "", "2026-11-02", "Cover leave").is_err());
    assert!(fu_change_input(FuAct::Cancel, "", "", "Go").is_err());
    let create_key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    assert!(create_key.starts_with("sales-fu-new-o1-"));
    assert!(create_key.len() <= 180);
    let change_key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789");
    assert!(change_key.starts_with("sales-fu-f1-complete-v2-"));
    assert!(change_key.len() <= 180);
    assert_eq!(FuAct::Complete.status(), "completed");
    assert_eq!(FuAct::Reassign.status(), "open");
    assert_eq!(FuAct::Cancel.as_str(), "cancel");
}

#[test]
fn mock_has_no_followups() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.followup_workspace(None)).expect_err("mock has no workspace"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.followup_detail("f1")).expect_err("mock has no detail"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.create_followup(&fu_create(), "test-key-1")).expect_err("mock has no create"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.change_followup(
            "f1",
            2,
            &FuChange {
                action: FuAct::Cancel,
                owner_id: None,
                due_date: None,
                reason: "Customer asked".to_owned(),
            },
            "test-key-1",
        ))
        .expect_err("mock has no change"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn mock_has_no_notes() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.order_notes("o1")).expect_err("mock has no notes"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.create_note(&nt_create(), "test-key-1")).expect_err("mock has no create"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.change_note(
            &NtChange {
                id: "n1".to_owned(),
                expected_version: 2,
                action: NtAct::Archive,
                body: "Called Northstar about delivery".to_owned(),
                reason: "Customer asked to remove it".to_owned(),
            },
            "test-key-1",
        ))
        .expect_err("mock has no change"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_order_notes_shape() {
    let rec = Rec::new(200, NOTES_VIEW);
    let port = http(rec.clone());
    let view = run(port.order_notes("o1")).expect("notes view");
    assert_eq!(view.customer.id, "p1");
    assert_eq!(view.customer.name, "Northstar Co");
    assert_eq!(view.order.id, "o1");
    assert_eq!(view.order.party_name, "Northstar");
    assert_eq!(view.order.number, "SO-1");
    assert_eq!(view.order.version, 3);
    assert!(view.can_create);
    assert_eq!(view.notes.len(), 1);
    assert_eq!(view.notes[0].channel, "phone");
    assert_eq!(view.notes[0].occurred_at, 1_768_473_000_000);
    assert_eq!(view.notes[0].body, "Called Northstar about delivery");
    assert_eq!(view.notes[0].status, "active");
    assert_eq!(view.notes[0].version, 2);
    assert!(view.notes[0].can_change);
    assert_eq!(view.history.len(), 2);
    assert_eq!(view.history[1].action, "correct");
    assert_eq!(view.history[1].reason, "Fixed the delivery date");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes?orderId=o1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_order_notes_malformed_and_denied() {
    let broken = NOTES_VIEW.replace(",\"canChange\":true", "");
    let port = http(Rec::new(200, &broken));
    assert!(matches!(
        run(port.order_notes("o1")).expect_err("missing canChange"),
        SalesError::Unavailable(_)
    ));
    let wrong_order = NOTES_VIEW.replace("\"order\":{\"id\":\"o1\"", "\"order\":{\"id\":\"o9\"");
    let port = http(Rec::new(200, &wrong_order));
    assert!(matches!(
        run(port.order_notes("o1")).expect_err("view order mismatch"),
        SalesError::Unavailable(_)
    ));
    let wrong_customer = NOTES_VIEW.replace("\"customer_id\":\"p1\"", "\"customer_id\":\"p9\"");
    let port = http(Rec::new(200, &wrong_customer));
    assert!(matches!(
        run(port.order_notes("o1")).expect_err("note customer mismatch"),
        SalesError::Unavailable(_)
    ));
    let archived_changeable = NOTES_VIEW
        .replace("\"status\":\"active\"", "\"status\":\"archived\"");
    let port = http(Rec::new(200, &archived_changeable));
    assert!(matches!(
        run(port.order_notes("o1")).expect_err("archived note cannot be changeable"),
        SalesError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.order_notes("o1")).expect_err("denied"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.order_notes("o1")).expect_err("signed out"),
        SalesError::Unauthorized
    );
}

#[test]
fn http_create_note_shape() {
    let key = nt_create_key("o1", 3, "abcdef0123456789abcdef0123456789");
    let body = format!(
        r#"{{"data":{{"id":"contact-{key}","version":1,"status":"active"}},"context":{{}}}}"#
    );
    let rec = PostRec::new(200, &body);
    let port = http_post(rec.clone());
    let mut input = nt_create();
    input.body = "  Called Northstar about delivery  ".to_owned();
    let receipt = run(port.create_note(&input, &key)).expect("create note");
    assert_eq!(receipt.id, format!("contact-{key}"));
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "active");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains("\"orderId\":\"o1\""));
    assert!(sent.contains("\"expectedVersion\":3"));
    assert!(sent.contains("\"channel\":\"phone\""));
    assert!(sent.contains("\"occurredAt\":1768473000000"));
    assert!(sent.contains("\"body\":\"Called Northstar about delivery\""));
    assert!(!sent.contains("\"customerId\""));
    let wrong_id = PostRec::new(
        200,
        r#"{"data":{"id":"n9","version":1,"status":"active"},"context":{}}"#,
    );
    let port = http_post(wrong_id);
    assert!(matches!(
        run(port.create_note(&nt_create(), &key)).expect_err("receipt id must derive from key"),
        SalesError::Unavailable(_)
    ));
    let wrong_status = PostRec::new(
        200,
        &format!(
            r#"{{"data":{{"id":"contact-{key}","version":1,"status":"archived"}},"context":{{}}}}"#
        ),
    );
    let port = http_post(wrong_status);
    assert!(matches!(
        run(port.create_note(&nt_create(), &key)).expect_err("create must be active"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_change_note_shapes() {
    let correct = NtChange {
        id: "n1".to_owned(),
        expected_version: 2,
        action: NtAct::Correct,
        body: "Called Northstar about the revised delivery date".to_owned(),
        reason: "Fixed the delivery date".to_owned(),
    };
    let key = nt_change_key("n1", NtAct::Correct, 2, "abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"n1","version":3,"status":"active"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_note(&correct, &key)).expect("correct note");
    assert_eq!(receipt.id, "n1");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.status, "active");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-notes"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(sent.contains("\"id\":\"n1\""));
    assert!(sent.contains("\"expectedVersion\":2"));
    assert!(sent.contains("\"action\":\"correct\""));
    assert!(sent.contains("\"reason\":\"Fixed the delivery date\""));
    assert!(!sent.contains("\"orderId\""));
    let archive = NtChange {
        action: NtAct::Archive,
        body: "Called Northstar about delivery".to_owned(),
        ..correct.clone()
    };
    let key = nt_change_key("n1", NtAct::Archive, 2, "abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"n1","version":3,"status":"archived"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_note(&archive, &key)).expect("archive note");
    assert_eq!(receipt.status, "archived");
    assert_eq!(receipt.version, 3);
    let sent = rec.calls()[0]
        .0
        .strip_prefix("POST ")
        .expect("post body")
        .to_owned();
    assert!(sent.contains("\"action\":\"archive\""));
}

#[test]
fn note_validation_stays_local() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"contact-x","version":1,"status":"active"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = nt_create_key("o1", 3, "abcdef0123456789abcdef0123456789");
    let mut bad_channel = nt_create();
    bad_channel.channel = "fax".to_owned();
    assert!(matches!(
        run(port.create_note(&bad_channel, &key)).expect_err("bad channel"),
        SalesError::Invalid(_)
    ));
    let mut short_body = nt_create();
    short_body.body = "Go".to_owned();
    assert!(matches!(
        run(port.create_note(&short_body, &key)).expect_err("short body"),
        SalesError::Invalid(_)
    ));
    let mut stale = nt_create();
    stale.expected_version = 0;
    assert!(matches!(
        run(port.create_note(&stale, &key)).expect_err("version required"),
        SalesError::Invalid(_)
    ));
    let mut future = nt_create();
    future.occurred_at = -1;
    assert!(matches!(
        run(port.create_note(&future, &key)).expect_err("negative contact time"),
        SalesError::Invalid(_)
    ));
    let mut bad_order = nt_create();
    bad_order.order_id = "a/b".to_owned();
    assert!(matches!(
        run(port.create_note(&bad_order, &key)).expect_err("bad order id"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_note(&nt_create(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    let short_reason = NtChange {
        id: "n1".to_owned(),
        expected_version: 2,
        action: NtAct::Correct,
        body: "Called Northstar about delivery".to_owned(),
        reason: "Go".to_owned(),
    };
    assert!(matches!(
        run(port.change_note(&short_reason, &key)).expect_err("short reason"),
        SalesError::Invalid(_)
    ));
    let mut no_version = short_reason.clone();
    no_version.expected_version = 0;
    no_version.reason = "Fixed the delivery date".to_owned();
    assert!(matches!(
        run(port.change_note(&no_version, &key)).expect_err("change version required"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn nt_helpers_gate_and_format() {
    assert_eq!(nt_channel_text("phone"), "Phone");
    assert_eq!(nt_channel_text("email"), "Email");
    assert_eq!(nt_channel_text("meeting"), "Meeting");
    assert_eq!(nt_channel_text("other"), "Other");
    assert_eq!(nt_channel_text("fax"), "Other");
    assert_eq!(nt_status_text("active"), "Active");
    assert_eq!(nt_status_text("archived"), "Archived");
    assert_eq!(nt_status_text("other"), "other");
    assert_eq!(nt_occurred_text(1_768_473_000_000), "2026-01-15 10:30");
    assert_eq!(nt_occurred_text(-1), "");
    assert_eq!(nt_local_text(1_768_473_000_000).as_deref(), Some("2026-01-15T10:30"));
    assert_eq!(nt_parse_local_ms("2026-01-15T10:30"), Some(1_768_473_000_000));
    assert_eq!(nt_parse_local_ms("2026-01-15T10:30:00"), Some(1_768_473_000_000));
    assert_eq!(nt_parse_local_ms("2026-02-30T10:30"), None);
    assert_eq!(nt_parse_local_ms("2026-01-15T24:00"), None);
    assert_eq!(nt_parse_local_ms("2026-01-15 10:30"), None);
    assert_eq!(nt_parse_local_ms(""), None);
    let row = nt_note_row(&nt_note());
    assert_eq!(row.id, "n1");
    assert_eq!(row.title, "Phone");
    assert_eq!(row.sub, "Active · 2026-01-15 10:30");
    assert_eq!(row.amount, "Version 2");
    let mut view = nt_view();
    assert!(nt_can_create(&view));
    view.can_create = false;
    assert!(!nt_can_create(&view));
    let mut note = nt_note();
    assert!(nt_can_change(&note));
    note.status = "archived".to_owned();
    assert!(!nt_can_change(&note));
    note.status = "active".to_owned();
    note.can_change = false;
    assert!(!nt_can_change(&note));
    let view = nt_view();
    assert_eq!(nt_history_of(&view, "n1").len(), 2);
    assert!(nt_history_of(&view, "gone").is_empty());
    assert_eq!(
        nt_event_text(&view.history[1]),
        "v2 correct by owner — Fixed the delivery date"
    );
    let now = 1_768_473_000_000;
    let input = nt_create_input(
        " o1 ",
        3,
        " phone ",
        "2026-01-15T10:30",
        " Called Northstar about delivery ",
        now,
    )
    .expect("valid note input");
    assert_eq!(input.order_id, "o1");
    assert_eq!(input.expected_version, 3);
    assert_eq!(input.channel, "phone");
    assert_eq!(input.occurred_at, 1_768_473_000_000);
    assert_eq!(input.body, "Called Northstar about delivery");
    assert!(nt_create_input("", 3, "phone", "2026-01-15T10:30", "Called Northstar", now).is_err());
    assert!(nt_create_input("o1", 0, "phone", "2026-01-15T10:30", "Called Northstar", now).is_err());
    assert!(nt_create_input("o1", 3, "fax", "2026-01-15T10:30", "Called Northstar", now).is_err());
    assert!(nt_create_input("o1", 3, "phone", "2026-01-16T10:30", "Called Northstar", now).is_err());
    assert!(nt_create_input("o1", 3, "phone", "2026-01-15T10:30", "Go", now).is_err());
    let change = nt_change_input(
        " n1 ",
        2,
        NtAct::Archive,
        " Called Northstar about delivery ",
        " Customer asked to remove it ",
    )
    .expect("valid change input");
    assert_eq!(change.id, "n1");
    assert_eq!(change.action, NtAct::Archive);
    assert_eq!(change.body, "Called Northstar about delivery");
    assert_eq!(change.reason, "Customer asked to remove it");
    assert!(nt_change_input("n1", 0, NtAct::Correct, "Called Northstar", "Fixed the date").is_err());
    assert!(nt_change_input("n1", 2, NtAct::Correct, "Go", "Fixed the date").is_err());
    assert!(nt_change_input("n1", 2, NtAct::Correct, "Called Northstar", "Go").is_err());
    let create_key = nt_create_key("o1", 3, "abcdef0123456789abcdef0123456789");
    assert!(create_key.starts_with("sales-note-o1-v3-"));
    assert!(create_key.len() <= 180);
    assert!(create_key.len() >= 8);
    let change_key = nt_change_key("n1", NtAct::Correct, 2, "abcdef0123456789");
    assert!(change_key.starts_with("sales-note-n1-correct-v2-"));
    assert!(change_key.len() <= 180);
    assert_eq!(NtAct::Correct.as_str(), "correct");
    assert_eq!(NtAct::Correct.status(), "active");
    assert_eq!(NtAct::Archive.status(), "archived");
}

fn rep_access() -> RepAccess {
    RepAccess {
        crm: true,
        marketing: false,
        hotel: false,
        sales_revenue: true,
        hotel_revenue: false,
        costs: false,
        revision: "rev-1".to_owned(),
    }
}

fn rep_view() -> RepView {
    RepView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: Some("br1".to_owned()),
        property_id: None,
        campaign_id: None,
        owner_id: Some("u1".to_owned()),
        access: rep_access(),
        metrics: vec![
            RepMetric {
                id: "received".to_owned(),
                label: "Leads received".to_owned(),
                value: RepValue::Int(3),
                unit: "count".to_owned(),
                formula: "Distinct leads created in the selected dates".to_owned(),
                source: "crm_leads".to_owned(),
                drilldown: vec!["l1".to_owned(), "l2".to_owned(), "l3".to_owned()],
            },
            RepMetric {
                id: "conversion".to_owned(),
                label: "Lead to won conversion".to_owned(),
                value: RepValue::Float(0.5),
                unit: "ratio".to_owned(),
                formula: "Won cohort leads / received cohort leads".to_owned(),
                source: "crm_leads".to_owned(),
                drilldown: vec![],
            },
            RepMetric {
                id: "booked".to_owned(),
                label: "Confirmed booked value".to_owned(),
                value: RepValue::Int(125000),
                unit: "minor THB".to_owned(),
                formula: "Sum confirmed THB values".to_owned(),
                source: "commerce_orders".to_owned(),
                drilldown: vec!["l1".to_owned()],
            },
            RepMetric {
                id: "repeat".to_owned(),
                label: "Repeat customers".to_owned(),
                value: RepValue::None,
                unit: "count".to_owned(),
                formula: "Restricted".to_owned(),
                source: "crm_accounts".to_owned(),
                drilldown: vec![],
            },
        ],
        definitions: vec![RepDef {
            id: "transitions".to_owned(),
            unit: "count".to_owned(),
            formula: "One opportunity event per stage change".to_owned(),
            source: "crm_case_events".to_owned(),
        }],
        transitions: vec![RepBreak {
            name: "qualify".to_owned(),
            count: 2,
            lead_ids: vec!["l1".to_owned(), "l2".to_owned()],
        }],
        loss_reasons: vec![RepBreak {
            name: "price".to_owned(),
            count: 1,
            lead_ids: vec!["l3".to_owned()],
        }],
        outcomes: vec![RepOutcome {
            lead_id: "l1".to_owned(),
            source: "sales".to_owned(),
            source_id: "o1".to_owned(),
            state: "confirmed".to_owned(),
            available: true,
        }],
        branches: vec![RepOption {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        properties: vec![],
        campaigns: vec![],
        owners: vec![RepOption {
            id: "u1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

fn rep_filters() -> RepFilters {
    RepFilters {
        from: Some("2026-01-01".to_owned()),
        to: Some("2026-01-31".to_owned()),
        branch_id: Some("br1".to_owned()),
        property_id: None,
        campaign_id: None,
        owner_id: Some("u1".to_owned()),
    }
}

const REP_BODY: &str = r##"{"data":{"filters":{"from":"2026-01-01","to":"2026-01-31","branchId":"br1","ownerId":"u1"},"access":{"crm":true,"marketing":false,"hotel":false,"salesRevenue":true,"hotelRevenue":false,"costs":false,"revision":"rev-1"},"metrics":[{"id":"received","unit":"count","formula":"Distinct leads created in the selected dates","source":"crm_leads","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Leads received","value":3,"drilldown":["l1","l2","l3"]},{"id":"conversion","unit":"ratio","formula":"Won cohort leads / received cohort leads","source":"crm_leads","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Lead to won conversion","value":0.5,"drilldown":[]},{"id":"booked","unit":"minor THB","formula":"Sum confirmed THB values","source":"commerce_orders","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Confirmed booked value","value":125000,"drilldown":["l1"]},{"id":"repeat","unit":"count","formula":"Restricted","source":"crm_accounts","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok","label":"Repeat customers","value":null,"drilldown":[]}],"definitions":[{"id":"transitions","unit":"count","formula":"One opportunity event per stage change","source":"crm_case_events","from":"2026-01-01","to":"2026-01-31","timezone":"Asia/Bangkok"}],"transitions":[{"action":"qualify","count":2,"leadIds":["l1","l2"]}],"lossReasons":[{"reason":"price","count":1,"leadIds":["l3"]}],"outcomes":[{"leadId":"l1","source":"sales","sourceId":"o1","currentSourceState":"confirmed","sourceAvailable":true}]},"options":{"branches":[{"id":"br1","name":"Bangkok"}],"properties":[],"campaigns":[],"owners":[{"id":"u1","name":"Ada"}],"access":{"crm":true,"marketing":false,"hotel":false,"salesRevenue":true,"hotelRevenue":false,"costs":false,"revision":"rev-1"}},"context":{}}"##;

#[test]
fn http_sales_report_shape() {
    let rec = Rec::new(200, REP_BODY);
    let port = http(rec.clone());
    let view = run(port.sales_report(&rep_filters())).expect("sales report");
    assert_eq!(view.from, "2026-01-01");
    assert_eq!(view.to, "2026-01-31");
    assert_eq!(view.branch_id.as_deref(), Some("br1"));
    assert_eq!(view.property_id, None);
    assert_eq!(view.owner_id.as_deref(), Some("u1"));
    assert!(view.access.crm);
    assert!(!view.access.marketing);
    assert_eq!(view.access.revision, "rev-1");
    assert_eq!(view.metrics.len(), 4);
    assert_eq!(view.metrics[0].value, RepValue::Int(3));
    assert_eq!(view.metrics[0].drilldown.len(), 3);
    assert_eq!(view.metrics[1].value, RepValue::Float(0.5));
    assert_eq!(view.metrics[2].value, RepValue::Int(125000));
    assert_eq!(view.metrics[3].value, RepValue::None);
    assert_eq!(view.definitions.len(), 1);
    assert_eq!(view.transitions[0].name, "qualify");
    assert_eq!(view.transitions[0].count, 2);
    assert_eq!(view.loss_reasons[0].name, "price");
    assert_eq!(view.outcomes[0].lead_id, "l1");
    assert_eq!(view.outcomes[0].source_id, "o1");
    assert!(view.outcomes[0].available);
    assert_eq!(view.branches[0].name, "Bangkok");
    assert_eq!(view.owners[0].id, "u1");
    assert!(view.properties.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/reports/sales-crm?from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_sales_report_malformed_and_denied() {
    let cases = [
        REP_BODY.replace("\"timezone\":\"Asia/Bangkok\"", "\"timezone\":\"UTC\""),
        REP_BODY.replace("\"from\":\"2026-01-01\",\"to\":\"2026-01-31\",\"timezone\":\"Asia/Bangkok\",\"label\":\"Leads received\"", "\"from\":\"2026-01-02\",\"to\":\"2026-01-31\",\"timezone\":\"Asia/Bangkok\",\"label\":\"Leads received\""),
        REP_BODY.replace("\"value\":3", "\"value\":\"3\""),
        REP_BODY.replace("\"leadId\":\"l1\"", "\"leadId\":\"\""),
    ];
    for body in cases.iter() {
        let port = http(Rec::new(200, body));
        assert!(matches!(
            run(port.sales_report(&rep_filters())).expect_err("malformed report"),
            SalesError::Unavailable(_)
        ));
    }
    let mismatched_access = REP_BODY.replace(
        "\"options\":{\"branches\":[{\"id\":\"br1\",\"name\":\"Bangkok\"}],\"properties\":[],\"campaigns\":[],\"owners\":[{\"id\":\"u1\",\"name\":\"Ada\"}],\"access\":{\"crm\":true",
        "\"options\":{\"branches\":[{\"id\":\"br1\",\"name\":\"Bangkok\"}],\"properties\":[],\"campaigns\":[],\"owners\":[{\"id\":\"u1\",\"name\":\"Ada\"}],\"access\":{\"crm\":false",
    );
    let port = http(Rec::new(200, &mismatched_access));
    assert!(matches!(
        run(port.sales_report(&rep_filters())).expect_err("options access mismatch"),
        SalesError::Unavailable(_)
    ));
    let duplicate = REP_BODY.replace("\"id\":\"conversion\"", "\"id\":\"received\"");
    let port = http(Rec::new(200, &duplicate));
    assert!(matches!(
        run(port.sales_report(&rep_filters())).expect_err("duplicate metric id"),
        SalesError::Unavailable(_)
    ));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"REPORT_ACCESS_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.sales_report(&rep_filters())).expect_err("denied"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.sales_report(&rep_filters())).expect_err("signed out"),
        SalesError::Unauthorized
    );
}

#[test]
fn report_validation_stays_local() {
    let rec = Rec::new(200, REP_BODY);
    let port = http(rec.clone());
    let mut bad_date = rep_filters();
    bad_date.from = Some("2026-13-01".to_owned());
    assert!(matches!(
        run(port.sales_report(&bad_date)).expect_err("bad month"),
        SalesError::Invalid(_)
    ));
    let mut short_date = rep_filters();
    short_date.to = Some("2026-1-31".to_owned());
    assert!(matches!(
        run(port.sales_report(&short_date)).expect_err("short date"),
        SalesError::Invalid(_)
    ));
    let mut long_id = rep_filters();
    long_id.branch_id = Some("x".repeat(201));
    assert!(matches!(
        run(port.sales_report(&long_id)).expect_err("long branch id"),
        SalesError::Invalid(_)
    ));
    let mut control_id = rep_filters();
    control_id.owner_id = Some("u\u{0001}".to_owned());
    assert!(matches!(
        run(port.sales_report(&control_id)).expect_err("control owner id"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let blank = RepFilters {
        from: Some("  ".to_owned()),
        to: None,
        branch_id: Some(String::new()),
        property_id: None,
        campaign_id: None,
        owner_id: None,
    };
    let blank_body = REP_BODY.replace(",\"branchId\":\"br1\",\"ownerId\":\"u1\"", "");
    let rec = Rec::new(200, &blank_body);
    let port = http(rec.clone());
    let view = run(port.sales_report(&blank)).expect("blank filters omitted");
    assert_eq!(view.from, "2026-01-01");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/reports/sales-crm"
    );
}

#[test]
fn rep_helpers_format_and_gate() {
    let view = rep_view();
    let rows = rep_rows(&view);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0].title, "Leads received");
    assert_eq!(rows[0].amount, "3");
    assert!(rows[0].sub.contains("3 records"), "row sub: {}", rows[0].sub);
    assert_eq!(rows[1].amount, "50.0%");
    assert_eq!(rows[2].amount, "1,250.00 THB");
    assert_eq!(rows[3].amount, "—");
    assert_eq!(rep_value_text(&view.metrics[0]), "3");
    assert_eq!(rep_count_text(125000), "125,000");
    assert_eq!(rep_count_text(-5), "-5");
    let break_row = rep_break_row(&view.transitions[0]);
    assert_eq!(break_row.title, "qualify");
    assert_eq!(break_row.sub, "2 leads");
    assert_eq!(break_row.amount, "2");
    let outcome_row = rep_outcome_row(&view.outcomes[0]);
    assert_eq!(outcome_row.title, "l1");
    assert!(outcome_row.sub.contains("sales"), "outcome sub: {}", outcome_row.sub);
    assert_eq!(outcome_row.amount, "Available");
    let mut restricted = view.outcomes[0].clone();
    restricted.available = false;
    restricted.state = "Restricted".to_owned();
    restricted.source_id = String::new();
    assert_eq!(rep_outcome_row(&restricted).amount, "Restricted");
    assert_eq!(
        rep_access_text(&view.access),
        "Available sources: CRM · Sales revenue"
    );
    assert_eq!(
        rep_access_text(&RepAccess {
            crm: false,
            marketing: false,
            hotel: false,
            sales_revenue: false,
            hotel_revenue: false,
            costs: false,
            revision: String::new(),
        }),
        "No report sources are available in this workspace."
    );
    let built = rep_filters_input("2026-01-01", "2026-01-31", " br1 ", "", "", "u1").expect("filters");
    assert_eq!(built.branch_id.as_deref(), Some("br1"));
    assert_eq!(built.property_id, None);
    assert_eq!(built.owner_id.as_deref(), Some("u1"));
    assert!(rep_filters_input("2026-02-30", "", "", "", "", "").is_err());
    assert!(rep_filters_input("", "", &"x".repeat(201), "", "", "").is_err());
}

#[test]
fn mock_has_no_sales_report() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.sales_report(&rep_filters())).expect_err("mock has no report"),
        SalesError::Unavailable(_)
    ));
}

fn td_view() -> TdView {
    TdView {
        items: vec![
            TdItem {
                id: "o1".to_owned(),
                kind: "order".to_owned(),
                title: "SO-1 · Northstar".to_owned(),
                detail: "Review sales document".to_owned(),
                href: "/commerce/orders/o1?view=sales".to_owned(),
                status: "submitted".to_owned(),
                queue: "todo".to_owned(),
                responsible_queue: Some("Sales team".to_owned()),
                next_action: Some("Review sales document".to_owned()),
                due_at: Some(100),
                blocker: None,
                updated_at: 300,
                relationships: vec!["assigned".to_owned()],
            },
            TdItem {
                id: "f1".to_owned(),
                kind: "customer_followup".to_owned(),
                title: "Northstar follow-up".to_owned(),
                detail: "Call customer".to_owned(),
                href: "/customers/followups/f1".to_owned(),
                status: "open".to_owned(),
                queue: "todo".to_owned(),
                responsible_queue: None,
                next_action: Some("Call customer".to_owned()),
                due_at: None,
                blocker: Some("Waiting on customer".to_owned()),
                updated_at: 200,
                relationships: vec!["team".to_owned(), "requested".to_owned()],
            },
        ],
        unavailable: vec!["CRM activities".to_owned()],
        observed_at: 250,
        can_create_followup: true,
        can_read_crm: true,
        can_read_documents: true,
    }
}

fn td_filters() -> TdFilters {
    TdFilters {
        kind: "all".to_owned(),
        owner: "team".to_owned(),
        status: "open".to_owned(),
        search: "north".to_owned(),
        order_id: Some("o1".to_owned()),
    }
}

const TD_BODY: &str = r##"{"data":{"items":[{"id":"o1","type":"order","title":"SO-1 · Northstar","detail":"Review sales document","href":"/commerce/orders/o1?view=sales","status":"submitted","updatedAt":300,"queue":"todo","responsibleQueue":"Sales team","nextAction":"Review sales document","dueAt":100,"blocker":null,"relationships":["assigned"]},{"id":"f1","type":"customer_followup","title":"Northstar follow-up","detail":"Call customer","href":"/customers/followups/f1","status":"open","updatedAt":200,"queue":"todo","responsibleQueue":null,"nextAction":"Call customer","dueAt":null,"blocker":"Waiting on customer","relationships":["team","requested"]}],"unavailable":["CRM activities"],"observedAt":250,"canCreateFollowup":true,"canReadCrm":true,"canReadDocuments":true},"context":{}}"##;

#[test]
fn http_sales_today_shape() {
    let rec = Rec::new(200, TD_BODY);
    let port = http(rec.clone());
    let view = run(port.sales_today(&td_filters())).expect("sales today");
    assert_eq!(view.items.len(), 2);
    assert_eq!(view.items[0].kind, "order");
    assert_eq!(view.items[0].title, "SO-1 · Northstar");
    assert_eq!(view.items[0].due_at, Some(100));
    assert_eq!(view.items[0].blocker, None);
    assert_eq!(view.items[0].relationships, vec!["assigned".to_owned()]);
    assert_eq!(view.items[1].kind, "customer_followup");
    assert_eq!(view.items[1].responsible_queue, None);
    assert_eq!(view.items[1].due_at, None);
    assert_eq!(
        view.items[1].blocker.as_deref(),
        Some("Waiting on customer")
    );
    assert_eq!(view.unavailable, vec!["CRM activities".to_owned()]);
    assert_eq!(view.observed_at, 250);
    assert!(view.can_create_followup);
    assert!(view.can_read_crm);
    assert!(view.can_read_documents);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/today?kind=all&owner=team&status=open&q=north&orderId=o1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_sales_today_malformed_and_denied() {
    let cases = [
        TD_BODY.replace("\"type\":\"order\"", "\"type\":\"invoice\""),
        TD_BODY.replace("\"queue\":\"todo\"", "\"queue\":\"done\""),
        TD_BODY.replace("\"canReadCrm\":true", "\"canReadCrm\":\"yes\""),
        TD_BODY.replace("\"observedAt\":250", "\"observedAt\":-1"),
        TD_BODY.replace("\"dueAt\":100", "\"dueAt\":\"100\""),
        TD_BODY.replace("\"items\":[", "\"itemz\":["),
        TD_BODY.replace(
            "\"id\":\"f1\",\"type\":\"customer_followup\"",
            "\"id\":\"o1\",\"type\":\"order\"",
        ),
        TD_BODY.replace("\"href\":\"/commerce/orders/o1?view=sales\"", "\"href\":\"commerce/orders/o1\""),
    ];
    for body in cases.iter() {
        let port = http(Rec::new(200, body));
        assert!(matches!(
            run(port.sales_today(&td_filters())).expect_err("malformed today"),
            SalesError::Unavailable(_)
        ));
    }
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SALES_TASK_ACCESS_DENIED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.sales_today(&td_filters())).expect_err("denied"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.sales_today(&td_filters())).expect_err("signed out"),
        SalesError::Unauthorized
    );
}

#[test]
fn stamped_probes_wrong_holding_deny_no_data() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let today = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(today.sales_today(&td_filters())).expect_err("wrong holding today"),
        SalesError::NotFound
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/sales/today?kind=all&owner=team&status=open&q=north&orderId=o1"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let reports = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(reports.sales_report(&rep_filters())).expect_err("wrong holding reports"),
        SalesError::NotFound
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/reports/sales-crm?from=2026-01-01&to=2026-01-31&branchId=br1&ownerId=u1"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let editor = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(editor.editor_options()).expect_err("wrong holding editor options"),
        SalesError::NotFound
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/commerce/editor-options"
    );
}

#[test]
fn today_validation_stays_local() {
    let rec = Rec::new(200, TD_BODY);
    let port = http(rec.clone());
    let mut bad_kind = td_filters();
    bad_kind.kind = "pipeline".to_owned();
    assert!(matches!(
        run(port.sales_today(&bad_kind)).expect_err("bad kind"),
        SalesError::Invalid(_)
    ));
    let mut bad_owner = td_filters();
    bad_owner.owner = "everyone".to_owned();
    assert!(matches!(
        run(port.sales_today(&bad_owner)).expect_err("bad owner"),
        SalesError::Invalid(_)
    ));
    let mut bad_status = td_filters();
    bad_status.status = "closed".to_owned();
    assert!(matches!(
        run(port.sales_today(&bad_status)).expect_err("bad status"),
        SalesError::Invalid(_)
    ));
    let mut long_search = td_filters();
    long_search.search = "x".repeat(201);
    assert!(matches!(
        run(port.sales_today(&long_search)).expect_err("long search"),
        SalesError::Invalid(_)
    ));
    let mut control_search = td_filters();
    control_search.search = "a\u{0001}b".to_owned();
    assert!(matches!(
        run(port.sales_today(&control_search)).expect_err("control search"),
        SalesError::Invalid(_)
    ));
    let mut bad_order = td_filters();
    bad_order.order_id = Some("bad/id".to_owned());
    assert!(matches!(
        run(port.sales_today(&bad_order)).expect_err("bad linked order"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let blank = TdFilters {
        kind: " documents ".to_owned(),
        owner: "mine".to_owned(),
        status: "all".to_owned(),
        search: "  ".to_owned(),
        order_id: None,
    };
    let rec = Rec::new(200, TD_BODY);
    let port = http(rec.clone());
    let view = run(port.sales_today(&blank)).expect("blank search omitted");
    assert_eq!(view.items.len(), 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/today?kind=documents&owner=mine&status=all"
    );
}

#[test]
fn td_helpers_format_and_gate() {
    let view = td_view();
    let rows = td_rows(&view);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "order:o1");
    assert_eq!(rows[0].title, "SO-1 · Northstar");
    assert_eq!(rows[0].amount, "Sales team");
    assert!(rows[0].sub.contains("Sales document"), "row sub: {}", rows[0].sub);
    assert!(rows[0].sub.contains("submitted"), "row sub: {}", rows[0].sub);
    assert!(rows[0].sub.contains("Overdue"), "row sub: {}", rows[0].sub);
    assert_eq!(rows[1].id, "customer_followup:f1");
    assert_eq!(rows[1].amount, "Unassigned");
    assert!(rows[1].sub.contains("Follow-up"), "row sub: {}", rows[1].sub);
    assert!(
        rows[1].sub.contains("Waiting on customer"),
        "row sub: {}",
        rows[1].sub
    );
    assert!(!rows[1].sub.contains("Overdue"), "row sub: {}", rows[1].sub);
    assert!(td_overdue(&view.items[0], view.observed_at));
    assert!(!td_overdue(&view.items[1], view.observed_at));
    let mut not_due = view.items[0].clone();
    not_due.due_at = Some(0);
    assert!(!td_overdue(&not_due, view.observed_at));
    assert_eq!(td_type_text("crm_lead"), "CRM lead");
    assert_eq!(td_type_text("crm_activity"), "CRM activity");
    assert_eq!(td_type_text("order"), "Sales document");
    assert_eq!(td_type_text("unknown"), "Task");
    assert!(td_can_create(&view));
    let mut no_create = view.clone();
    no_create.can_create_followup = false;
    assert!(!td_can_create(&no_create));
    let row = td_row(&view.items[1], view.observed_at);
    assert_eq!(row.title, "Northstar follow-up");
    let built = td_filters_input("all", "team", "open", " north ").expect("filters");
    assert_eq!(built.kind, "all");
    assert_eq!(built.owner, "team");
    assert_eq!(built.status, "open");
    assert_eq!(built.search, "north");
    assert_eq!(built.order_id, None);
    assert!(td_filters_input("pipeline", "mine", "open", "").is_err());
    assert!(td_filters_input("all", "everyone", "open", "").is_err());
    assert!(td_filters_input("all", "mine", "closed", "").is_err());
    assert!(td_filters_input("all", "mine", "open", &"x".repeat(201)).is_err());
}

#[test]
fn mock_has_no_sales_today() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.sales_today(&td_filters())).expect_err("mock has no today"),
        SalesError::Unavailable(_)
    ));
}

fn quote_readback(state: &str, version: i64) -> String {
    QUOTE_DETAIL
        .replace("\"state\":\"draft\"", &format!("\"state\":\"{state}\""))
        .replace("\"version\":2", &format!("\"version\":{version}"))
}

fn order_readback(state: &str, version: i64) -> String {
    ORDER_DETAIL
        .replace("\"state\":\"confirmed\"", &format!("\"state\":\"{state}\""))
        .replace("\"version\":3", &format!("\"version\":{version}"))
}

fn created_quote_readback(id: &str, version: i64) -> String {
    QUOTE_DETAIL
        .replace("\"id\":\"q1\"", &format!("\"id\":\"{id}\""))
        .replace("\"order_id\":\"q1\"", &format!("\"order_id\":\"{id}\""))
        .replace("\"version\":2", &format!("\"version\":{version}"))
}

fn updated_order_readback(id: &str, version: i64) -> String {
    ORDER_DETAIL
        .replace("\"id\":\"o1\"", &format!("\"id\":\"{id}\""))
        .replace("\"order_id\":\"o1\"", &format!("\"order_id\":\"{id}\""))
        .replace("\"version\":3", &format!("\"version\":{version}"))
}

#[test]
fn http_transition_shape_and_receipts() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"q1","state":"submitted","version":3,"salesId":null},"context":{}}"#,
        &quote_readback("submitted", 3),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.transition(
        "q1",
        Action::Submit,
        2,
        None,
        "sales-transition-submit-1",
    ))
    .expect("submit");
    assert_eq!(receipt.id, "q1");
    assert_eq!(receipt.state, "submitted");
    assert_eq!(receipt.version, 3);
    assert_eq!(receipt.sales_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/q1"),
        "submit readback calls: {calls:?}"
    );
    assert_eq!(calls[2].0, "GET");
    assert!(
        calls[2].1.ends_with("/commerce/orders/q1"),
        "submit readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/q1/transition"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-transition-submit-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"submit\""));
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(!body.contains("\"reason\""));
    let rec = PostRec::with_readback(
        r##"{"data":{"id":"q1","state":"converted","version":4,"salesId":"order-sales-transition-convert-1"},"context":{}}"##,
        &quote_readback("converted", 4),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("  Customer accepted  "),
        "sales-transition-convert-1",
    ))
    .expect("convert");
    assert_eq!(receipt.state, "converted");
    assert_eq!(receipt.version, 4);
    assert_eq!(
        receipt.sales_id.as_deref(),
        Some("order-sales-transition-convert-1")
    );
    let calls = rec.calls();
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"convert\""));
    assert!(body.contains("\"reason\":\"Customer accepted\""));
}

#[test]
fn http_transition_convert_replay_binds_sales_id_to_key() {
    let foreign = http_post(PostRec::new(
        200,
        r##"{"data":{"id":"q1","state":"converted","version":4,"salesId":"order-sales-transition-convert-2"},"context":{}}"##,
    ));
    let err = run(foreign.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        "sales-transition-convert-1",
    ))
    .expect_err("foreign sales id");
    assert_eq!(
        err,
        SalesError::Unavailable("transition receipt sales id mismatch".to_owned())
    );
    assert!(held_retry(&err));
    let rec = PostRec::with_readback(
        r##"{"data":{"id":"q1","state":"converted","version":4,"salesId":"order-sales-transition-convert-1"},"context":{}}"##,
        &quote_readback("converted", 4),
    );
    let port = http_post(rec.clone());
    let first = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        "sales-transition-convert-1",
    ))
    .expect("first convert");
    let second = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        "sales-transition-convert-1",
    ))
    .expect("replayed convert");
    assert_eq!(first, second);
    assert_eq!(
        first.sales_id.as_deref(),
        Some("order-sales-transition-convert-1")
    );
    let calls = rec.calls();
    let posts: Vec<_> = calls
        .iter()
        .filter(|held| held.0.starts_with("POST "))
        .collect();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].0, posts[1].0);
    assert_eq!(posts[0].1, posts[1].1);
    assert_eq!(
        header(&posts[0].2, "idempotency-key"),
        header(&posts[1].2, "idempotency-key")
    );
    assert_eq!(
        header(&posts[0].2, "idempotency-key"),
        Some("sales-transition-convert-1")
    );
    let gets: Vec<_> = calls.iter().filter(|held| held.0 == "GET").collect();
    assert_eq!(gets.len(), 4);
    assert!(
        gets.iter()
            .all(|held| held.1.ends_with("/commerce/orders/q1")),
        "replay readback calls: {calls:?}"
    );
}

#[test]
fn transition_key_is_nonce_scoped_and_deterministic() {
    let nonce = "abcdef0123456789abcdef0123456789";
    let key = transition_key("q1", Action::Convert, 3, nonce);
    assert_eq!(key, transition_key("q1", Action::Convert, 3, nonce));
    assert!(key.contains("convert"), "key: {key}");
    assert!(key.contains("v3-"), "key: {key}");
    assert!(key.ends_with(nonce), "key: {key}");
    assert!(erpx_client::wire::valid_command_key(&key), "key: {key}");
    let other = transition_key(
        "q1",
        Action::Convert,
        3,
        "0123456789abcdef0123456789abcdef",
    );
    assert_ne!(key, other);
    assert_ne!(
        key,
        transition_key("q1", Action::Cancel, 3, nonce)
    );
    let long_id = "q".repeat(300);
    let long_key = transition_key(&long_id, Action::Convert, 3, nonce);
    assert!(long_key.len() <= 180, "key: {long_key}");
    assert!(long_key.ends_with(nonce), "key: {long_key}");
    assert!(erpx_client::wire::valid_command_key(&long_key));
    assert!(!next_actions("quote", "converted").contains(&Action::Convert));
    assert!(next_actions("quote", "confirmed").contains(&Action::Convert));
    assert!(!next_actions("sales", "confirmed").contains(&Action::Convert));
}

#[test]
fn http_transition_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.transition("", Action::Submit, 1, None, "sales-transition-submit-1"))
            .expect_err("empty id"),
        SalesError::Invalid("sales order id is required".to_owned())
    );
    assert_eq!(
        run(port.transition(
            "a/b",
            Action::Submit,
            1,
            None,
            "sales-transition-submit-1"
        ))
        .expect_err("bad id"),
        SalesError::Invalid("invalid sales order id".to_owned())
    );
    assert_eq!(
        run(port.transition(
            "q1",
            Action::Submit,
            0,
            None,
            "sales-transition-submit-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.transition("q1", Action::Submit, 1, None, "short")).expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    let long_reason = "a".repeat(1001);
    assert_eq!(
        run(port.transition(
            "q1",
            Action::Cancel,
            1,
            Some(&long_reason),
            "sales-transition-cancel-1"
        ))
        .expect_err("long reason"),
        SalesError::Invalid("reason is too long".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_ORDER_PERMISSION_REQUIRED","message":"No transition access"}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    assert!(error_line(&err).contains("permission"));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"q9","state":"submitted","version":3,"salesId":null},"context":{}}"#,
    ));
    let err = run(port.transition(
        "q1",
        Action::Approve,
        2,
        Some("Looks correct"),
        "sales-transition-approve-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("transition receipt id mismatch".to_owned())
    );
    assert!(held_retry(&err));
    let port = http(Rec::new(200, "{}"));
    let err = run(port.transition(
        "q1",
        Action::Submit,
        2,
        None,
        "sales-transition-submit-1",
    ))
    .expect_err("transport down");
    assert!(matches!(err, SalesError::Unavailable(_)));
    assert!(held_retry(&err));
}

#[test]
fn http_complete_service_shape_and_receipt() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-service-complete-1","version":4,"state":"fulfilled"},"context":{}}"#,
        &order_readback("fulfilled", 4),
    );
    let port = http_post(rec.clone());
    let lines = vec![("l1".to_owned(), 1500), ("l2".to_owned(), 2000)];
    let receipt = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "  Delivered and confirmed by customer  ",
        &lines,
        "sales-service-complete-1",
    ))
    .expect("complete");
    assert_eq!(receipt.id, "o1");
    assert_eq!(receipt.fulfillment_id, "delivery-sales-service-complete-1");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.state, "fulfilled");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/o1"),
        "complete readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/fulfill"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-service-complete-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"completionMode\":\"service\""));
    assert!(body.contains("\"expectedVersion\":3"));
    assert!(body.contains("\"date\":\"2026-01-10\""));
    assert!(body.contains("\"evidenceNote\":\"Delivered and confirmed by customer\""));
    assert!(body.contains("\"lineId\":\"l1\""));
    assert!(body.contains("\"quantity\":\"1.5\""));
    assert!(body.contains("\"quantity\":\"2\""));
}

#[test]
fn http_complete_service_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    let lines = vec![("l1".to_owned(), 1000)];
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-02-30",
            "Delivered and confirmed",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("bad date"),
        SalesError::Invalid("Use a completion date (YYYY-MM-DD).".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "ab",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("short note"),
        SalesError::Invalid(
            "Describe the service completed and who confirmed it (3 to 1,000 characters)."
                .to_owned()
        )
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &[],
            "sales-service-complete-1"
        ))
        .expect_err("no lines"),
        SalesError::Invalid("complete at least one service line".to_owned())
    );
    let zero = vec![("l1".to_owned(), 0)];
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &zero,
            "sales-service-complete-1"
        ))
        .expect_err("zero quantity"),
        SalesError::Invalid("invalid service line quantity".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            0,
            "2026-01-10",
            "Delivered and confirmed",
            &lines,
            "sales-service-complete-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.complete_service(
            "o1",
            3,
            "2026-01-10",
            "Delivered and confirmed",
            &lines,
            "short"
        ))
        .expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_complete_service_forbidden_and_unknown_lock() {
    let lines = vec![("l1".to_owned(), 1000)];
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_FULFILLMENT_PERMISSION_REQUIRED","message":"No completion access"}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"o1","fulfillmentId":"delivery-sales-service-complete-1","version":9,"state":"fulfilled"},"context":{}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("fulfillment receipt version mismatch".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"o1","fulfillmentId":"f1","version":4,"state":"fulfilled"},"context":{}}"#,
    ));
    let err = run(port.complete_service(
        "o1",
        3,
        "2026-01-10",
        "Delivered and confirmed",
        &lines,
        "sales-service-complete-1",
    ))
    .expect_err("delivery id mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("fulfillment receipt delivery id mismatch".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_invoice_fulfillment_shape_and_receipt() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"inv1","invoiceId":"invoice-sales-invoice-test-1"},"context":{}}"#,
        r#"{"data":{"id":"invoice-sales-invoice-test-1","invoice_number":"INV-9","party_name":"Party A","currency":"THB","status":"open","version":1,"invoice_date":"2026-01-10","outstanding_minor":1100,"total_minor":1100},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect("invoice");
    assert_eq!(receipt.id, "inv1");
    assert_eq!(receipt.invoice_id, "invoice-sales-invoice-test-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/finance/invoices/invoice-sales-invoice-test-1"),
        "invoice readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/fulfillments/ful1/invoice"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-invoice-test-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"expectedVersion\":2"));
    assert!(body.contains("\"date\":\"2026-01-10\""));
    assert!(body.contains("\"dueDate\":\"2026-02-10\""));
}

#[test]
fn http_invoice_fulfillment_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.invoice_fulfillment("", 1, "2026-01-10", "2026-02-10", "sales-invoice-test-1"))
            .expect_err("empty id"),
        SalesError::Invalid("fulfillment id is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "a/b",
            1,
            "2026-01-10",
            "2026-02-10",
            "sales-invoice-test-1"
        ))
        .expect_err("bad id"),
        SalesError::Invalid("invalid fulfillment id".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            0,
            "2026-01-10",
            "2026-02-10",
            "sales-invoice-test-1"
        ))
        .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment("ful1", 1, "2026-01-10", "2026-02-10", "short"))
            .expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            1,
            "2026-02-30",
            "2026-03-10",
            "sales-invoice-test-1"
        ))
        .expect_err("bad date"),
        SalesError::Invalid("Use an invoice date (YYYY-MM-DD).".to_owned())
    );
    assert_eq!(
        run(port.invoice_fulfillment(
            "ful1",
            1,
            "2026-02-01",
            "2026-01-01",
            "sales-invoice-test-1"
        ))
        .expect_err("due before date"),
        SalesError::Invalid("Use a due date on or after the invoice date.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_invoice_fulfillment_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_INVOICE_PERMISSION_REQUIRED","message":"No invoice access"}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"inv1","invoiceId":"invoice-other"},"context":{}}"#,
    ));
    let err = run(port.invoice_fulfillment(
        "ful1",
        2,
        "2026-01-10",
        "2026-02-10",
        "sales-invoice-test-1",
    ))
    .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("invoice receipt id mismatch".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_reservation_release_forbidden_and_unknown_lock() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"o1","version":3},"context":{}}"#,
        &order_readback("confirmed", 3),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.change_reservation(
        "o1",
        ReserveAction::Release,
        2,
        "l1",
        1000,
        None,
        "Customer cancelled the hold",
        "sales-stock-o1-release-v2-abcdef0123456789",
    ))
    .expect("release");
    assert_eq!(receipt.id, "o1");
    assert_eq!(receipt.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/o1"),
        "release readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/o1/reservations"
    );
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"action\":\"release\""));
    assert!(body.contains("\"quantity\":\"1\""));
    assert!(!body.contains("\"expiresAt\""));
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            1000,
            None,
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("reserve needs expiry"),
        SalesError::Invalid("reservation expiry is required".to_owned())
    );
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            0,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("zero quantity"),
        SalesError::Invalid("quantity is required".to_owned())
    );
    assert_eq!(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "",
            1000,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("empty line"),
        SalesError::Invalid("order line is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_RESERVATION_PERMISSION_REQUIRED","message":"No reservation access"}}"#,
    ));
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "Hold stock for delivery",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.change_reservation(
        "o1",
        ReserveAction::Reserve,
        2,
        "l1",
        1000,
        Some(1_767_225_600_000),
        "Hold stock for delivery",
        "sales-stock-o1-reserve-v2-abcdef0123456789",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_reservation_readback_failure_is_unknown_outcome() {
    let ack = r#"{"data":{"id":"o1","version":3},"context":{}}"#;
    let assert_unknown = |err: SalesError| {
        assert!(
            matches!(&err, SalesError::Unavailable(message)
                if message.contains("readback outcome unknown")
                    && message.contains("same idempotency key")),
            "{err:?}"
        );
        assert!(held_retry(&err));
    };
    let rec = PostRec::new(200, ack);
    let port = http_post(rec.clone());
    assert_unknown(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            1000,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("failed readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
    let rec = PostRec::with_readback(ack, &order_readback("confirmed", 2));
    let port = http_post(rec.clone());
    assert_unknown(
        run(port.change_reservation(
            "o1",
            ReserveAction::Reserve,
            2,
            "l1",
            1000,
            Some(1_767_225_600_000),
            "Hold stock for delivery",
            "sales-stock-o1-reserve-v2-abcdef0123456789",
        ))
        .expect_err("stale readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
}

#[test]
fn http_create_price_list_unknown_lock() {
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.create_price_list(&price_input(), "test-key-1")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.create_price_list(&price_input(), "test-key-1")).expect_err("401");
    assert_eq!(err, SalesError::Unauthorized);
    assert!(held_retry(&err));
}

#[test]
fn http_update_price_list_forbidden_and_unknown_lock() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.update_price_list("", &price_input(), 2, "test-key-2")).expect_err("empty id"),
        SalesError::Invalid("price list id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    let err = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.update_price_list("pl1", &price_input(), 2, "test-key-2")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_decide_price_list_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_PRICING_PERMISSION_REQUIRED","message":"No pricing access"}}"#,
    ));
    let err = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "Approved pricing",
        "test-key-3",
    ))
    .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_PRICE_LIST_UNAVAILABLE","message":"The price-list workspace is unavailable."}}"#,
    ));
    let err = run(port.decide_price_list(
        "pl1",
        PriceAct::Activate,
        2,
        "Approved pricing",
        "test-key-3",
    ))
    .expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The price-list workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_create_service_product_unknown_lock() {
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#,
    ));
    let err = run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The Commerce workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.create_service_product(&svc_input(), "test-key-1")).expect_err("401");
    assert_eq!(err, SalesError::Unauthorized);
    assert!(held_retry(&err));
}

#[test]
fn http_create_followup_forbidden_and_unknown_lock() {
    let key = fu_create_key("o1", "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_PERMISSION_REQUIRED","message":"No follow-up access"}}"#,
    ));
    let err = run(port.create_followup(&fu_create(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_UNAVAILABLE","message":"The follow-up workspace is unavailable."}}"#,
    ));
    let err = run(port.create_followup(&fu_create(), &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The follow-up workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let rec = PostRec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_SOURCE_NOT_FOUND","message":"Source not found"}}"#,
    );
    let port = http_post(rec.clone());
    let err = run(port.create_followup(&fu_create(), &key)).expect_err("out of scope source");
    assert_eq!(err, SalesError::NotFound);
    assert_eq!(error_line(&err), "That record was not found.");
    assert!(!held_retry(&err));
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/customer-followups"
    );
}

#[test]
fn http_change_followup_forbidden_and_unknown_lock() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"f1","version":3,"status":"cancelled"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = fu_change_key("f1", FuAct::Cancel, 2, "abcdef0123456789abcdef0123456789");
    let cancel = FuChange {
        action: FuAct::Cancel,
        owner_id: None,
        due_date: None,
        reason: "Customer asked".to_owned(),
    };
    let receipt = run(port.change_followup("f1", 2, &cancel, &key)).expect("cancel");
    assert_eq!(receipt.id, "f1");
    assert_eq!(receipt.status, "cancelled");
    assert_eq!(receipt.version, 3);
    let body = rec.calls()[0]
        .0
        .strip_prefix("POST ")
        .expect("post body")
        .to_owned();
    assert!(body.contains("\"action\":\"cancel\""));
    let complete = FuChange {
        action: FuAct::Complete,
        owner_id: None,
        due_date: None,
        reason: "Customer confirmed".to_owned(),
    };
    let key = fu_change_key("f1", FuAct::Complete, 2, "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_PERMISSION_REQUIRED","message":"No follow-up access"}}"#,
    ));
    let err = run(port.change_followup("f1", 2, &complete, &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_FOLLOWUP_UNAVAILABLE","message":"The follow-up workspace is unavailable."}}"#,
    ));
    let err = run(port.change_followup("f1", 2, &complete, &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The follow-up workspace is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
}

#[test]
fn http_create_note_forbidden_and_unknown_lock() {
    let key = nt_create_key("o1", 3, "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_NOTE_PERMISSION_REQUIRED","message":"No note access"}}"#,
    ));
    let err = run(port.create_note(&nt_create(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_NOTE_UNAVAILABLE","message":"The contact note is unavailable."}}"#,
    ));
    let err = run(port.create_note(&nt_create(), &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The contact note is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let replay = PostRec::new(
        200,
        &format!(
            r#"{{"data":{{"id":"contact-{key}","version":1,"status":"active"}},"context":{{}}}}"#
        ),
    );
    let port = http_post(replay.clone());
    let first = run(port.create_note(&nt_create(), &key)).expect("first send");
    let second = run(port.create_note(&nt_create(), &key)).expect("replayed send");
    assert_eq!(first.id, second.id);
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(
        header(&replay.calls()[1].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_change_note_forbidden_and_unknown_lock() {
    let change = NtChange {
        id: "n1".to_owned(),
        expected_version: 2,
        action: NtAct::Archive,
        body: "Called Northstar about delivery".to_owned(),
        reason: "Customer asked to remove it".to_owned(),
    };
    let key = nt_change_key("n1", NtAct::Archive, 2, "abcdef0123456789abcdef0123456789");
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"CUSTOMER_NOTE_OWNER_REQUIRED","message":"The author or a sales manager must correct this contact record."}}"#,
    ));
    let err = run(port.change_note(&change, &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        503,
        r#"{"error":{"code":"CUSTOMER_NOTE_UNAVAILABLE","message":"The contact note is unavailable."}}"#,
    ));
    let err = run(port.change_note(&change, &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The contact note is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let port = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CUSTOMER_SOURCE_CHANGED","message":"Refresh the Customer 360 record before recording a note."}}"#,
    ));
    let err = run(port.change_note(&change, &key)).expect_err("409");
    assert_eq!(
        err,
        SalesError::Conflict(
            "Refresh the Customer 360 record before recording a note.".to_owned()
        )
    );
    assert!(!held_retry(&err));
}

fn ps_ctx() -> String {
    "a".repeat(64)
}

fn ps_body(template: &str) -> String {
    template.replace("{CTX}", &ps_ctx())
}

fn ps_chart() -> PsChart {
    PsChart {
        id: "chart-1".to_owned(),
        name: "Main chart".to_owned(),
        base_currency: "THB".to_owned(),
    }
}

fn ps_account() -> PsAccount {
    PsAccount {
        id: "acc-1".to_owned(),
        chart_id: "chart-1".to_owned(),
        code: "1100".to_owned(),
        name: "Receivables".to_owned(),
        category: "asset".to_owned(),
        currency: "THB".to_owned(),
        control_kind: "receivable".to_owned(),
    }
}

fn ps_period() -> PsPeriod {
    PsPeriod {
        id: "per-1".to_owned(),
        name: "2026".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
        state: "open".to_owned(),
        version: 0,
    }
}

fn ps_rate() -> PsRate {
    PsRate {
        id: "rate-1".to_owned(),
        currency: "THB".to_owned(),
        effective_date: "2026-01-02".to_owned(),
        currency_per_usd: "36.5".to_owned(),
        confirmed_at: 1_767_225_600,
    }
}

fn ps_default() -> PsDefault {
    PsDefault {
        id: "def-1".to_owned(),
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "acc-1".to_owned(),
        revenue_account_id: "acc-2".to_owned(),
        tax_account_id: Some("acc-3".to_owned()),
        status: "draft".to_owned(),
        version: 1,
        reason: "Initial sales posting defaults".to_owned(),
        review_reason: None,
        can_review: true,
        can_approve: true,
        can_reject: true,
        usable: false,
    }
}

fn ps_view() -> PsView {
    PsView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some(ps_ctx()),
        unavailable_reason: None,
        can_create_chart: true,
        can_create_account: true,
        can_create_period: true,
        can_confirm_rate: true,
        can_prepare_defaults: true,
        charts: vec![ps_chart()],
        accounts: vec![ps_account()],
        periods: vec![ps_period()],
        rates: vec![ps_rate()],
        defaults: vec![ps_default()],
    }
}

fn gd_config() -> GdConfig {
    GdConfig {
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "acc-1".to_owned(),
        payable_account_id: "acc-2".to_owned(),
        revenue_account_id: "acc-3".to_owned(),
        inventory_account_id: "acc-4".to_owned(),
        clearing_account_id: "acc-5".to_owned(),
        cogs_account_id: "acc-6".to_owned(),
        input_tax_account_id: "acc-7".to_owned(),
        output_tax_account_id: "acc-8".to_owned(),
        cash_account_id: "acc-9".to_owned(),
    }
}

fn gd_view() -> GdView {
    GdView {
        company_id: "co1".to_owned(),
        available: true,
        configured: Some(false),
        version: Some(0),
        can_configure: true,
        context_key: Some(ps_ctx()),
        configuration: None,
        charts: vec![ps_chart()],
        accounts: vec![ps_account()],
        expected_sales_defaults: Some(GdDefaultRef {
            id: "def-1".to_owned(),
            version: 2,
        }),
        requires_approved_defaults: true,
        unavailable_reason: None,
    }
}

fn ps_chart_in() -> PsChartIn {
    PsChartIn {
        context_key: ps_ctx(),
        name: " Main chart ".to_owned(),
        base_currency: "thb".to_owned(),
        accounting_basis: String::new(),
    }
}

fn ps_account_in() -> PsAccountIn {
    PsAccountIn {
        context_key: ps_ctx(),
        chart_id: "chart-1".to_owned(),
        code: " 1100 ".to_owned(),
        name: "Receivables".to_owned(),
        category: "asset".to_owned(),
        currency: "thb".to_owned(),
        is_control: true,
        control_kind: "receivable".to_owned(),
    }
}

fn ps_period_in() -> PsPeriodIn {
    PsPeriodIn {
        context_key: ps_ctx(),
        name: "2026".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
    }
}

fn ps_rate_in() -> PsRateIn {
    PsRateIn {
        context_key: ps_ctx(),
        currency: "THB".to_owned(),
        effective_date: "2026-01-02".to_owned(),
        currency_per_usd: "36.5".to_owned(),
        note: "Opening rate".to_owned(),
    }
}

fn ps_defaults_in() -> PsDefaultsIn {
    PsDefaultsIn {
        context_key: ps_ctx(),
        chart_id: "chart-1".to_owned(),
        currency: "thb".to_owned(),
        receivable_account_id: "acc-1".to_owned(),
        revenue_account_id: "acc-2".to_owned(),
        tax_account_id: None,
        reason: "Initial sales posting defaults".to_owned(),
    }
}

fn ps_decide_in() -> PsDecideIn {
    PsDecideIn {
        context_key: ps_ctx(),
        expected_version: 1,
        action: PsDecide::Approve,
        reason: "Verified against the chart of accounts".to_owned(),
    }
}

fn gd_in() -> GdIn {
    GdIn {
        context_key: ps_ctx(),
        reason: "Initial goods posting setup".to_owned(),
        chart_id: "chart-1".to_owned(),
        currency: "THB".to_owned(),
        receivable_account_id: "acc-1".to_owned(),
        payable_account_id: "acc-2".to_owned(),
        revenue_account_id: "acc-3".to_owned(),
        inventory_account_id: "acc-4".to_owned(),
        clearing_account_id: "acc-5".to_owned(),
        cogs_account_id: "acc-6".to_owned(),
        input_tax_account_id: "acc-7".to_owned(),
        output_tax_account_id: "acc-8".to_owned(),
        cash_account_id: "acc-9".to_owned(),
        expected_sales_defaults: Some(GdDefaultRef {
            id: "def-1".to_owned(),
            version: 2,
        }),
    }
}

const PS_VIEW_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[{"id":"chart-1","name":"Main chart","baseCurrency":"THB"}],"accounts":[{"id":"acc-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","controlKind":"receivable"}],"periods":[{"id":"per-1","name":"2026","startDate":"2026-01-01","endDate":"2026-12-31","state":"open","version":0}],"rates":[{"id":"rate-1","currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5","confirmedAt":1767225600}],"defaults":[{"id":"def-1","chartId":"chart-1","currency":"THB","receivableAccountId":"acc-1","revenueAccountId":"acc-2","taxAccountId":"acc-3","status":"draft","version":1,"reason":"Initial sales posting defaults","reviewReason":null,"canReview":true,"canApprove":true,"canReject":true,"usable":false}]},"context":{}}"##;

const GD_VIEW_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{CTX}","configuration":null,"charts":[{"id":"chart-1","name":"Main chart","baseCurrency":"THB"}],"accounts":[{"id":"acc-1","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","controlKind":"receivable"}],"expectedSalesDefaults":{"id":"def-1","version":2},"requiresApprovedDefaults":true,"unavailableReason":null},"context":{}}"##;

const GD_CONFIGURED_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"configured":true,"version":1,"canConfigure":false,"contextKey":"{CTX}","configuration":{"chartId":"chart-1","currency":"THB","receivableAccountId":"acc-1","payableAccountId":"acc-2","revenueAccountId":"acc-3","inventoryAccountId":"acc-4","clearingAccountId":"acc-5","cogsAccountId":"acc-6","inputTaxAccountId":"acc-7","outputTaxAccountId":"acc-8","cashAccountId":"acc-9"},"charts":[],"accounts":[],"expectedSalesDefaults":{"id":"def-1","version":2},"requiresApprovedDefaults":true,"unavailableReason":null}}"##;

#[test]
fn http_posting_view_request_and_parse() {
    let rec = Rec::new(200, &ps_body(PS_VIEW_BODY));
    let port = http(rec.clone());
    let view = run(port.posting_view()).expect("posting view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert_eq!(view.context_key.as_deref(), Some(ps_ctx().as_str()));
    assert!(view.can_create_chart);
    assert!(view.can_create_account);
    assert!(view.can_create_period);
    assert!(view.can_confirm_rate);
    assert!(view.can_prepare_defaults);
    assert_eq!(view.charts.len(), 1);
    assert_eq!(view.charts[0].name, "Main chart");
    assert_eq!(view.charts[0].base_currency, "THB");
    assert_eq!(view.accounts[0].code, "1100");
    assert_eq!(view.accounts[0].control_kind, "receivable");
    assert_eq!(view.periods[0].state, "open");
    assert_eq!(view.periods[0].version, 0);
    assert_eq!(view.rates[0].currency_per_usd, "36.5");
    assert_eq!(view.rates[0].confirmed_at, 1_767_225_600);
    assert_eq!(view.defaults[0].status, "draft");
    assert_eq!(view.defaults[0].tax_account_id.as_deref(), Some("acc-3"));
    assert!(view.defaults[0].can_approve);
    assert!(!view.defaults[0].usable);
    assert!(ps_can_chart(&view));
    assert!(ps_can_account(&view));
    assert!(ps_can_period(&view));
    assert!(ps_can_rate(&view));
    assert!(ps_can_defaults(&view));
    assert_eq!(ps_notice(&view), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_posting_view_unavailable_reasons_gate_create() {
    let cases: [(&str, &str, bool); 2] = [
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"unavailableReason":"authority-required","canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"canPrepareDefaults":false,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##,
            "Use a current Company Finance preparer with read and write authority.",
            false,
        ),
        (
            r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"unavailableReason":"purchase-required","canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"canPrepareDefaults":false,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##,
            "The Sales posting purchase is required.",
            false,
        ),
    ];
    for (body, notice, available) in cases {
        let port = http(Rec::new(200, body));
        let view = run(port.posting_view()).expect("view");
        assert_eq!(view.available, available);
        assert_eq!(ps_notice(&view).as_deref(), Some(notice));
        assert!(!ps_can_chart(&view));
        assert!(!ps_can_account(&view));
        assert!(!ps_can_period(&view));
        assert!(!ps_can_rate(&view));
        assert!(!ps_can_defaults(&view));
    }
}

#[test]
fn http_posting_view_malformed_are_unavailable() {
    let bodies: Vec<String> = vec![
        ps_body(r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[],"extra":1}}"##),
        ps_body(r##"{"data":{"companyId":"other","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##),
        r##"{"data":{"companyId":"co1","available":true,"contextKey":null,"unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##.to_owned(),
        r##"{"data":{"companyId":"co1","available":false,"contextKey":null,"unavailableReason":"authority-required","canCreateChart":true,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"canPrepareDefaults":false,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##.to_owned(),
        ps_body(r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":"authority-required","canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##),
        ps_body(r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[{"id":"chart-1","name":"Main","baseCurrency":"thb"}],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##),
        ps_body(r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[],"accounts":[],"periods":[],"rates":[],"defaults":[{"id":"def-1","chartId":"chart-1","currency":"THB","receivableAccountId":"acc-1","revenueAccountId":"acc-2","taxAccountId":null,"status":"pending","version":1,"reason":"Initial sales posting defaults","reviewReason":null,"canReview":true,"canApprove":true,"canReject":true,"usable":false}]}}"##),
        ps_body(r##"{"data":{"companyId":"co1","available":true,"contextKey":"{CTX}","unavailableReason":null,"canCreateChart":true,"canCreateAccount":true,"canCreatePeriod":true,"canConfirmRate":true,"canPrepareDefaults":true,"charts":[{"id":"chart-1","name":"Main chart","baseCurrency":"THB"},{"id":"chart-1","name":"Again","baseCurrency":"THB"}],"accounts":[],"periods":[],"rates":[],"defaults":[]}}"##),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.posting_view()).expect_err("malformed view"),
            SalesError::Unavailable(_)
        ));
    }
}

#[test]
fn http_goods_view_request_and_parse() {
    let rec = Rec::new(200, &ps_body(GD_VIEW_BODY));
    let port = http(rec.clone());
    let view = run(port.goods_posting_view()).expect("goods view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert_eq!(view.configured, Some(false));
    assert_eq!(view.version, Some(0));
    assert!(view.can_configure);
    assert!(gd_can_configure(&view));
    assert_eq!(view.context_key.as_deref(), Some(ps_ctx().as_str()));
    assert!(view.configuration.is_none());
    assert_eq!(view.charts.len(), 1);
    assert_eq!(view.accounts[0].id, "acc-1");
    assert_eq!(
        view.expected_sales_defaults,
        Some(GdDefaultRef {
            id: "def-1".to_owned(),
            version: 2,
        })
    );
    assert!(view.requires_approved_defaults);
    assert_eq!(gd_notice(&view), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-goods-posting-setup"
    );
}

#[test]
fn http_goods_view_states_and_malformed() {
    let port = http(Rec::new(200, &ps_body(GD_CONFIGURED_BODY)));
    let view = run(port.goods_posting_view()).expect("configured view");
    assert_eq!(view.configured, Some(true));
    assert_eq!(view.version, Some(1));
    assert!(!view.can_configure);
    assert!(!gd_can_configure(&view));
    let config = view.configuration.clone().expect("configuration");
    assert_eq!(config.chart_id, "chart-1");
    assert_eq!(config.cash_account_id, "acc-9");
    let rows = gd_config_rows(&config);
    assert_eq!(rows.len(), 11);
    assert_eq!(rows[0].title, "Chart");
    assert_eq!(rows[0].sub, "chart-1");
    assert_eq!(rows[10].title, "Cash");
    let unavailable: [(&str, &str); 4] = [
        (
            r##"{"data":{"companyId":"co1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":"authority-required"}}"##,
            "Use a current Company Finance preparer with read and write authority.",
        ),
        (
            r##"{"data":{"companyId":"co1","available":false,"configured":null,"version":null,"canConfigure":false,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":"purchase-required"}}"##,
            "Sales orders, included Stock and Sales posting purchases are required.",
        ),
        (
            r##"{"data":{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":false,"contextKey":"{CTX}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":"goods-history-requires-review"}}"##,
            "Existing Goods history requires owner review. This page cannot reconstruct or rebind its posting accounts.",
        ),
        (
            r##"{"data":{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":false,"contextKey":"{CTX}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":true,"unavailableReason":"sales-defaults-required"}}"##,
            "Existing Sales history requires current independently approved Sales defaults above. Then reload Goods posting status.",
        ),
    ];
    for (body, notice) in unavailable {
        let port = http(Rec::new(200, &ps_body(body)));
        let view = run(port.goods_posting_view()).expect("view");
        assert_eq!(gd_notice(&view).as_deref(), Some(notice));
        assert!(!gd_can_configure(&view));
    }
    let malformed: Vec<String> = vec![
        ps_body(r##"{"data":{"companyId":"co1","available":true,"configured":true,"version":0,"canConfigure":false,"contextKey":"{CTX}","configuration":{"chartId":"chart-1","currency":"THB","receivableAccountId":"acc-1","payableAccountId":"acc-2","revenueAccountId":"acc-3","inventoryAccountId":"acc-4","clearingAccountId":"acc-5","cogsAccountId":"acc-6","inputTaxAccountId":"acc-7","outputTaxAccountId":"acc-8","cashAccountId":"acc-9"},"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":null}}"##),
        ps_body(r##"{"data":{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{CTX}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":true,"unavailableReason":null}}"##),
        r##"{"data":{"companyId":"co1","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":null,"configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":null}}"##.to_owned(),
        ps_body(r##"{"data":{"companyId":"other","available":true,"configured":false,"version":0,"canConfigure":true,"contextKey":"{CTX}","configuration":null,"charts":[],"accounts":[],"expectedSalesDefaults":null,"requiresApprovedDefaults":false,"unavailableReason":null}}"##),
    ];
    for body in malformed {
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.goods_posting_view()).expect_err("malformed goods view"),
            SalesError::Unavailable(_)
        ));
    }
}

#[test]
fn http_create_ps_chart_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"chart-9","name":"Main chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1}}"#,
    );
    let port = post_http(rec.clone());
    let key = ps_chart_key("abcdef0123456789abcdef0123456789");
    let receipt = run(port.create_ps_chart(&ps_chart_in(), &key)).expect("chart");
    assert_eq!(receipt.id, "chart-9");
    assert_eq!(receipt.version, Some(1));
    assert_eq!(receipt.status, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/charts"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains(&format!("\"contextKey\":\"{}\"", ps_ctx())));
    assert!(calls[0].0.contains("\"name\":\"Main chart\""));
    assert!(calls[0].0.contains("\"baseCurrency\":\"THB\""));
    assert!(calls[0].0.contains("\"accountingBasis\":\"IFRS\""));
}

#[test]
fn http_create_ps_account_shape_and_receipt_mismatch() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"acc-9","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","isControl":true,"controlKind":"receivable","companyId":"co1","version":1}}"#,
    );
    let port = post_http(rec.clone());
    let key = ps_account_key("abcdef0123456789abcdef0123456789");
    let receipt = run(port.create_ps_account(&ps_account_in(), &key)).expect("account");
    assert_eq!(receipt.id, "acc-9");
    assert_eq!(receipt.version, Some(1));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/accounts"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains("\"chartId\":\"chart-1\""));
    assert!(calls[0].0.contains("\"code\":\"1100\""));
    assert!(calls[0].0.contains("\"currency\":\"THB\""));
    assert!(calls[0].0.contains("\"isControl\":true"));
    assert!(calls[0].0.contains("\"controlKind\":\"receivable\""));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"acc-9","chartId":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","isControl":true,"controlKind":"receivable","companyId":"other","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_ps_account(&ps_account_in(), &key)).expect_err("wrong company"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"acc-9","chartId":"chart-1","code":"9999","name":"Receivables","category":"asset","currency":"THB","isControl":true,"controlKind":"receivable","companyId":"co1","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_ps_account(&ps_account_in(), &key)).expect_err("wrong code"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_create_ps_period_and_rate_shapes() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"per-9","name":"2026","startDate":"2026-01-01","endDate":"2026-12-31","state":"open","companyId":"co1","version":0}}"#,
    );
    let port = post_http(rec.clone());
    let key = ps_period_key("abcdef0123456789abcdef0123456789");
    let receipt = run(port.create_ps_period(&ps_period_in(), &key)).expect("period");
    assert_eq!(receipt.id, "per-9");
    assert_eq!(receipt.status.as_deref(), Some("open"));
    assert_eq!(receipt.version, Some(0));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/periods"
    );
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains("\"startDate\":\"2026-01-01\""));
    assert!(calls[0].0.contains("\"endDate\":\"2026-12-31\""));
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rate-9","currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.5","confirmedAt":1767225600}}"#,
    );
    let port = post_http(rec.clone());
    let key = ps_rate_key("abcdef0123456789abcdef0123456789");
    let receipt = run(port.confirm_ps_rate(&ps_rate_in(), &key)).expect("rate");
    assert_eq!(receipt.id, "rate-9");
    assert_eq!(receipt.version, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/rates"
    );
    assert!(calls[0].0.contains("\"currency\":\"THB\""));
    assert!(calls[0].0.contains("\"currencyPerUsd\":\"36.5\""));
    assert!(calls[0].0.contains("\"note\":\"Opening rate\""));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"rate-9","currency":"THB","effectiveDate":"2026-01-02","currencyPerUsd":"36.50","confirmedAt":1767225600}}"#,
    ));
    assert!(matches!(
        run(port.confirm_ps_rate(&ps_rate_in(), &key)).expect_err("quote echo"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_prepare_ps_defaults_shape() {
    let key = ps_defaults_key("abcdef0123456789abcdef0123456789");
    let body = format!(
        r#"{{"data":{{"id":"sales-defaults-{key}","status":"draft","version":1}}}}"#
    );
    let rec = PostRec::new(200, &body);
    let port = post_http(rec.clone());
    let receipt = run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect("defaults");
    assert_eq!(receipt.id, format!("sales-defaults-{key}"));
    assert_eq!(receipt.status.as_deref(), Some("draft"));
    assert_eq!(receipt.version, Some(1));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/defaults"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains("\"chartId\":\"chart-1\""));
    assert!(calls[0].0.contains("\"currency\":\"THB\""));
    assert!(calls[0].0.contains("\"receivableAccountId\":\"acc-1\""));
    assert!(calls[0].0.contains("\"revenueAccountId\":\"acc-2\""));
    assert!(!calls[0].0.contains("taxAccountId"));
    assert!(calls[0].0.contains("\"reason\":\"Initial sales posting defaults\""));
    let mut with_tax = ps_defaults_in();
    with_tax.tax_account_id = Some(" acc-3 ".to_owned());
    let rec = PostRec::new(200, &body);
    let port = post_http(rec.clone());
    run(port.prepare_ps_defaults(&with_tax, &key)).expect("defaults with tax");
    assert!(rec.calls()[0].0.contains("\"taxAccountId\":\"acc-3\""));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"def-9","status":"draft","version":1}}"#,
    ));
    assert!(matches!(
        run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_decide_ps_default_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"def-1","status":"approved","version":2}}"#,
    );
    let port = post_http(rec.clone());
    let key = ps_decide_key("def-1", PsDecide::Approve, 1, "abcdef0123456789abcdef0123456789");
    let receipt = run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect("decide");
    assert_eq!(receipt.id, "def-1");
    assert_eq!(receipt.status.as_deref(), Some("approved"));
    assert_eq!(receipt.version, Some(2));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-posting-setup/defaults/def-1/decide"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains(&format!("\"contextKey\":\"{}\"", ps_ctx())));
    assert!(calls[0].0.contains("\"expectedVersion\":1"));
    assert!(!calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains("\"action\":\"approve\""));
    assert!(calls[0].0.contains("\"reason\":\"Verified against the chart of accounts\""));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"def-1","status":"approved","version":1}}"#,
    ));
    assert!(matches!(
        run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect_err("stale echo"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_init_goods_posting_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"co1","status":"configured","version":1}}"#,
    );
    let port = post_http(rec.clone());
    let key = gd_init_key("abcdef0123456789abcdef0123456789");
    let receipt = run(port.init_goods_posting(&gd_in(), &key)).expect("goods init");
    assert_eq!(receipt.id, "co1");
    assert_eq!(receipt.status.as_deref(), Some("configured"));
    assert_eq!(receipt.version, Some(1));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/sales-goods-posting-setup"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains(&format!("\"contextKey\":\"{}\"", ps_ctx())));
    assert!(calls[0].0.contains("\"chartId\":\"chart-1\""));
    assert!(calls[0].0.contains("\"currency\":\"THB\""));
    assert!(calls[0].0.contains("\"receivableAccountId\":\"acc-1\""));
    assert!(calls[0].0.contains("\"payableAccountId\":\"acc-2\""));
    assert!(calls[0].0.contains("\"revenueAccountId\":\"acc-3\""));
    assert!(calls[0].0.contains("\"inventoryAccountId\":\"acc-4\""));
    assert!(calls[0].0.contains("\"clearingAccountId\":\"acc-5\""));
    assert!(calls[0].0.contains("\"cogsAccountId\":\"acc-6\""));
    assert!(calls[0].0.contains("\"inputTaxAccountId\":\"acc-7\""));
    assert!(calls[0].0.contains("\"outputTaxAccountId\":\"acc-8\""));
    assert!(calls[0].0.contains("\"cashAccountId\":\"acc-9\""));
    assert!(calls[0].0.contains("\"expectedSalesDefaults\":{\"id\":\"def-1\",\"version\":2}"));
    let mut no_ref = gd_in();
    no_ref.expected_sales_defaults = None;
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"co1","status":"configured","version":1}}"#,
    );
    let port = post_http(rec.clone());
    run(port.init_goods_posting(&no_ref, &key)).expect("goods init null ref");
    assert!(rec.calls()[0].0.contains("\"expectedSalesDefaults\":null"));
}

#[test]
fn http_posting_command_errors() {
    let key = ps_chart_key("abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_POSTING_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("401"),
        SalesError::Unauthorized
    );
    let port = post_http(PostRec::new(
        409,
        r#"{"error":{"code":"SALES_POSTING_CONTEXT_CHANGED","message":"Context changed"}}"#,
    ));
    assert_eq!(
        run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("409"),
        SalesError::Conflict("Context changed".to_owned())
    );
    let port = post_http(PostRec::new(
        422,
        r#"{"error":{"code":"COMMERCE_POSTING_SETUP_INVALID","message":"Use a valid posting setup."}}"#,
    ));
    assert_eq!(
        run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("422"),
        SalesError::Invalid("Use a valid posting setup.".to_owned())
    );
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"chart-9","name":"Main chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":2}}"#,
    ));
    assert!(matches!(
        run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("wrong version"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn posting_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let key = ps_chart_key("abcdef0123456789abcdef0123456789");
    let mut bad_ctx = ps_chart_in();
    bad_ctx.context_key = "short".to_owned();
    assert!(matches!(
        run(port.create_ps_chart(&bad_ctx, &key)).expect_err("ctx"),
        SalesError::Invalid(_)
    ));
    let mut long_name = ps_chart_in();
    long_name.name = "n".repeat(161);
    assert!(matches!(
        run(port.create_ps_chart(&long_name, &key)).expect_err("name"),
        SalesError::Invalid(_)
    ));
    let mut bad_base = ps_chart_in();
    bad_base.base_currency = "TH".to_owned();
    assert!(matches!(
        run(port.create_ps_chart(&bad_base, &key)).expect_err("base"),
        SalesError::Invalid(_)
    ));
    let mut bad_account = ps_account_in();
    bad_account.category = "unknown".to_owned();
    assert!(matches!(
        run(port.create_ps_account(&bad_account, &key)).expect_err("category"),
        SalesError::Invalid(_)
    ));
    let mut bad_period = ps_period_in();
    bad_period.end_date = "2026-02-29".to_owned();
    assert!(matches!(
        run(port.create_ps_period(&bad_period, &key)).expect_err("date"),
        SalesError::Invalid(_)
    ));
    let mut usd = ps_rate_in();
    usd.currency = "USD".to_owned();
    assert!(matches!(
        run(port.confirm_ps_rate(&usd, &key)).expect_err("usd"),
        SalesError::Invalid(_)
    ));
    let mut bad_quote = ps_rate_in();
    bad_quote.currency_per_usd = "36.5.1".to_owned();
    assert!(matches!(
        run(port.confirm_ps_rate(&bad_quote, &key)).expect_err("quote"),
        SalesError::Invalid(_)
    ));
    let mut short_reason = ps_defaults_in();
    short_reason.reason = "short".to_owned();
    assert!(matches!(
        run(port.prepare_ps_defaults(&short_reason, &key)).expect_err("reason"),
        SalesError::Invalid(_)
    ));
    let mut empty_tax = ps_defaults_in();
    empty_tax.tax_account_id = Some("  ".to_owned());
    assert!(matches!(
        run(port.prepare_ps_defaults(&empty_tax, &key)).expect_err("tax"),
        SalesError::Invalid(_)
    ));
    let mut stale = ps_decide_in();
    stale.expected_version = 0;
    assert!(matches!(
        run(port.decide_ps_default("def-1", &stale, &key)).expect_err("version"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.decide_ps_default(" ", &ps_decide_in(), &key)).expect_err("id"),
        SalesError::Invalid(_)
    ));
    let mut bad_goods = gd_in();
    bad_goods.cash_account_id = String::new();
    assert!(matches!(
        run(port.init_goods_posting(&bad_goods, &key)).expect_err("goods field"),
        SalesError::Invalid(_)
    ));
    let mut bad_goods_cur = gd_in();
    bad_goods_cur.currency = "thb".to_owned();
    assert!(matches!(
        run(port.init_goods_posting(&bad_goods_cur, &key)).expect_err("goods currency"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_ps_chart(&ps_chart_in(), "short")).expect_err("key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_ps_chart_forbidden_and_unknown_lock() {
    let key = ps_chart_key("abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_POSTING_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = post_http(PostRec::new(
        503,
        r#"{"error":{"code":"SALES_POSTING_UNAVAILABLE","message":"The sales posting setup is unavailable."}}"#,
    ));
    let err = run(port.create_ps_chart(&ps_chart_in(), &key)).expect_err("503");
    assert_eq!(
        err,
        SalesError::Unavailable("The sales posting setup is unavailable.".to_owned())
    );
    assert!(held_retry(&err));
    let replay = PostRec::new(
        200,
        r#"{"data":{"id":"chart-9","name":"Main chart","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1}}"#,
    );
    let port = post_http(replay.clone());
    let first = run(port.create_ps_chart(&ps_chart_in(), &key)).expect("first send");
    let second = run(port.create_ps_chart(&ps_chart_in(), &key)).expect("replayed send");
    assert_eq!(first.id, second.id);
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(replay.calls()[0].0, replay.calls()[1].0);
    assert_eq!(
        header(&replay.calls()[1].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_prepare_ps_defaults_forbidden_and_unknown_lock() {
    let key = ps_defaults_key("abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_POSTING_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let body = format!(
        r#"{{"data":{{"id":"sales-defaults-{key}","status":"draft","version":1}}}}"#
    );
    let replay = PostRec::new(503, r#"{"error":{"code":"SALES_POSTING_UNAVAILABLE","message":"The sales posting setup is unavailable."}}"#);
    let port = post_http(replay);
    let err = run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect_err("503");
    assert!(held_retry(&err));
    let replay = PostRec::new(200, &body);
    let port = post_http(replay.clone());
    let first = run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect("first send");
    let second = run(port.prepare_ps_defaults(&ps_defaults_in(), &key)).expect("replayed send");
    assert_eq!(first.id, second.id);
    assert_eq!(first.id, format!("sales-defaults-{key}"));
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(replay.calls()[0].0, replay.calls()[1].0);
}

#[test]
fn http_decide_ps_default_forbidden_and_unknown_lock() {
    let key = ps_decide_key("def-1", PsDecide::Approve, 1, "abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_DEFAULTS_REVIEW_REQUIRED","message":"A different authorized person must review this draft."}}"#,
    ));
    let err = run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = post_http(PostRec::new(
        409,
        r#"{"error":{"code":"SALES_DEFAULTS_CHANGED","message":"The prepared defaults changed. Refresh and review again."}}"#,
    ));
    let err = run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect_err("409");
    assert_eq!(
        err,
        SalesError::Conflict("The prepared defaults changed. Refresh and review again.".to_owned())
    );
    assert!(!held_retry(&err));
    let replay = PostRec::new(
        200,
        r#"{"data":{"id":"def-1","status":"approved","version":2}}"#,
    );
    let port = post_http(replay.clone());
    let first = run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect("first send");
    let second = run(port.decide_ps_default("def-1", &ps_decide_in(), &key)).expect("replayed send");
    assert_eq!(first.id, second.id);
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(replay.calls()[0].0, replay.calls()[1].0);
    assert_eq!(
        header(&replay.calls()[1].2, "idempotency-key"),
        Some(key.as_str())
    );
}

#[test]
fn http_init_goods_posting_forbidden_and_unknown_lock() {
    let key = gd_init_key("abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"SALES_GOODS_POSTING_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.init_goods_posting(&gd_in(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = post_http(PostRec::new(
        503,
        r#"{"error":{"code":"COMMERCE_SALES_GOODS_POSTING_SETUP_UNAVAILABLE","message":"The goods posting setup is unavailable."}}"#,
    ));
    let err = run(port.init_goods_posting(&gd_in(), &key)).expect_err("503");
    assert!(held_retry(&err));
    let replay = PostRec::new(
        200,
        r#"{"data":{"id":"co1","status":"configured","version":1}}"#,
    );
    let port = post_http(replay.clone());
    let first = run(port.init_goods_posting(&gd_in(), &key)).expect("first send");
    let second = run(port.init_goods_posting(&gd_in(), &key)).expect("replayed send");
    assert_eq!(first.id, second.id);
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(replay.calls()[0].0, replay.calls()[1].0);
}

#[test]
fn mock_has_no_posting() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.posting_view()).expect_err("posting"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.goods_posting_view()).expect_err("goods"),
        SalesError::Unavailable(_)
    ));
    let key = ps_chart_key("abcdef0123456789abcdef0123456789");
    assert!(matches!(
        run(mock.create_ps_chart(&ps_chart_in(), &key)).expect_err("chart"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.init_goods_posting(&gd_in(), &key)).expect_err("goods init"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn ps_helpers_format_and_gate() {
    assert_eq!(ps_status_text("draft"), "Draft");
    assert_eq!(ps_status_text("approved"), "Approved");
    assert_eq!(ps_status_text("rejected"), "Rejected");
    assert_eq!(ps_status_text("superseded"), "Superseded");
    assert_eq!(ps_status_text("open"), "Open");
    assert_eq!(ps_status_text("other"), "other");
    let chart_row = ps_chart_row(&ps_chart());
    assert_eq!(chart_row.id, "chart-1");
    assert_eq!(chart_row.title, "Main chart");
    assert_eq!(chart_row.sub, "THB");
    let account_row = ps_account_row(&ps_account());
    assert_eq!(account_row.title, "1100 Receivables");
    assert_eq!(account_row.sub, "chart-1 · asset · THB · receivable");
    let period_row = ps_period_row(&ps_period());
    assert_eq!(period_row.sub, "2026-01-01 · 2026-12-31 · Open");
    assert_eq!(period_row.amount, "Version 0");
    let rate_row = ps_rate_row(&ps_rate());
    assert_eq!(rate_row.title, "THB");
    assert_eq!(rate_row.sub, "2026-01-02 · 36.5");
    let default_row = ps_default_row(&ps_default());
    assert_eq!(default_row.title, "Draft");
    assert_eq!(default_row.sub, "THB · Draft · acc-1 · acc-2 · VAT acc-3");
    assert_eq!(default_row.amount, "Version 1");
    let mut view = ps_view();
    assert!(ps_can_chart(&view));
    assert!(ps_can_account(&view));
    assert!(ps_can_period(&view));
    assert!(ps_can_rate(&view));
    assert!(ps_can_defaults(&view));
    view.can_create_chart = false;
    assert!(!ps_can_chart(&view));
    view.can_create_chart = true;
    view.context_key = None;
    assert!(!ps_can_chart(&view));
    assert!(!ps_can_defaults(&view));
    let mut decided = ps_default();
    decided.can_approve = false;
    assert_eq!(ps_default_actions(&decided), vec![PsDecide::Reject]);
    decided.can_reject = false;
    assert!(ps_default_actions(&decided).is_empty());
    let mut goods = gd_view();
    assert!(gd_can_configure(&goods));
    goods.can_configure = false;
    assert!(!gd_can_configure(&goods));
    assert!(erpx_client::wire::valid_command_key(
        &ps_chart_key("abcdef0123456789abcdef0123456789")
    ));
    assert!(erpx_client::wire::valid_command_key(
        &ps_decide_key("def-1", PsDecide::Reject, 3, "abcdef0123456789abcdef0123456789")
    ));
    assert!(erpx_client::wire::valid_command_key(
        &gd_init_key("abcdef0123456789abcdef0123456789")
    ));
}

#[test]
fn ps_form_inputs_validate() {
    let ctx = ps_ctx();
    let chart = ps_chart_input(Some(&ctx), " Main chart ", "thb", " ").expect("chart");
    assert_eq!(chart.name, "Main chart");
    assert_eq!(chart.base_currency, "thb");
    assert!(ps_chart_input(None, "Main chart", "THB", "IFRS").is_err());
    assert!(ps_chart_input(Some(&ctx), " ", "THB", "IFRS").is_err());
    assert!(ps_chart_input(Some(&ctx), "Main", "TH", "IFRS").is_err());
    assert!(ps_chart_input(Some(&ctx), "Main", "THB", &"b".repeat(41)).is_err());
    let account = ps_account_input(
        Some(&ctx),
        "chart-1",
        " 1100 ",
        "Receivables",
        "asset",
        "thb",
        "true",
        "receivable",
    )
    .expect("account");
    assert_eq!(account.code, "1100");
    assert!(account.is_control);
    assert!(ps_account_input(
        Some(&ctx), "", "1100", "Receivables", "asset", "THB", "false", "none"
    )
    .is_err());
    assert!(ps_account_input(
        Some(&ctx),
        "chart-1",
        "1100",
        "Receivables",
        "unknown",
        "THB",
        "false",
        "none"
    )
    .is_err());
    assert!(ps_account_input(
        Some(&ctx),
        "chart-1",
        "1100",
        "Receivables",
        "asset",
        "THB",
        "maybe",
        "none"
    )
    .is_err());
    let period = ps_period_input(Some(&ctx), "2026", "2026-01-01", "2026-12-31").expect("period");
    assert_eq!(period.start_date, "2026-01-01");
    assert!(ps_period_input(Some(&ctx), "2026", "2026-02-29", "2026-12-31").is_err());
    let rate = ps_rate_input(Some(&ctx), "THB", "2026-01-02", "36.5", " Opening rate ").expect("rate");
    assert_eq!(rate.note, "Opening rate");
    assert!(ps_rate_input(Some(&ctx), "USD", "2026-01-02", "1", "").is_err());
    assert!(ps_rate_input(Some(&ctx), "thb", "2026-01-02", "36.5", "").is_err());
    assert!(ps_rate_input(Some(&ctx), "THB", "2026-01-02", "36.5.1", "").is_err());
    assert!(ps_rate_input(Some(&ctx), "THB", "2026-01-02", "-1", "").is_err());
    let defaults = ps_defaults_input(
        Some(&ctx),
        "chart-1",
        "thb",
        "acc-1",
        "acc-2",
        " ",
        "Initial sales posting defaults",
    )
    .expect("defaults");
    assert_eq!(defaults.tax_account_id, None);
    let defaults = ps_defaults_input(
        Some(&ctx),
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "Initial sales posting defaults",
    )
    .expect("defaults with tax");
    assert_eq!(defaults.tax_account_id.as_deref(), Some("acc-3"));
    assert!(ps_defaults_input(
        Some(&ctx), "chart-1", "THB", "", "acc-2", "", "Initial sales posting defaults"
    )
    .is_err());
    assert!(ps_defaults_input(
        Some(&ctx), "chart-1", "THB", "acc-1", "acc-2", "", "short"
    )
    .is_err());
    let decide = ps_decide_input(
        Some(&ctx),
        2,
        PsDecide::Reject,
        "Verified against the chart of accounts",
    )
    .expect("decide");
    assert_eq!(decide.action.status(), "rejected");
    assert!(ps_decide_input(
        Some(&ctx),
        0,
        PsDecide::Approve,
        "Verified against the chart of accounts"
    )
    .is_err());
    assert!(ps_decide_input(Some(&ctx), 1, PsDecide::Approve, "short").is_err());
}

#[test]
fn gd_form_input_validates() {
    let ctx = ps_ctx();
    let expected = Some(GdDefaultRef {
        id: "def-1".to_owned(),
        version: 2,
    });
    let input = gd_form_input(
        Some(&ctx),
        "Initial goods posting setup",
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "acc-9",
        expected.clone(),
    )
    .expect("goods");
    assert_eq!(input.cash_account_id, "acc-9");
    assert_eq!(input.expected_sales_defaults, expected);
    assert!(gd_form_input(
        None,
        "Initial goods posting setup",
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "acc-9",
        None,
    )
    .is_err());
    assert!(gd_form_input(
        Some(&ctx),
        "ab",
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "acc-9",
        None,
    )
    .is_err());
    assert!(gd_form_input(
        Some(&ctx),
        "Initial goods posting setup",
        "chart-1",
        "thb",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "acc-9",
        None,
    )
    .is_err());
    assert!(gd_form_input(
        Some(&ctx),
        "Initial goods posting setup",
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "",
        None,
    )
    .is_err());
    assert!(gd_form_input(
        Some(&ctx),
        "Initial goods posting setup",
        "chart-1",
        "THB",
        "acc-1",
        "acc-2",
        "acc-3",
        "acc-4",
        "acc-5",
        "acc-6",
        "acc-7",
        "acc-8",
        "acc-9",
        Some(GdDefaultRef {
            id: "def-1".to_owned(),
            version: 0,
        }),
    )
    .is_err());
}

#[derive(Clone)]
struct Root {
    port: Arc<dyn SalesPort>,
    slug: String,
    id: String,
    section: String,
}

fn home_root(root: Root) -> Element {
    SalesHome(root.port, root.slug)
}

fn quote_list_root(root: Root) -> Element {
    QuoteList(root.port, root.slug)
}

fn initial_settings_root(root: Root) -> Element {
    InitialStockSettings(root.port, root.slug)
}

fn initial_record_root(root: Root) -> Element {
    InitialStockRecord(root.port, root.slug, root.id)
}

fn order_list_root(root: Root) -> Element {
    OrderList(root.port, root.slug)
}

fn quote_record_root(root: Root) -> Element {
    QuoteRecord(root.port, root.slug, root.id)
}

fn order_record_root(root: Root) -> Element {
    OrderRecord(root.port, root.slug, root.id)
}

fn sales_order_record_root(root: Root) -> Element {
    SalesOrderRecord(root.port, root.slug, root.id, root.section)
}

fn pricing_list_root(root: Root) -> Element {
    PricingList(root.port, root.slug)
}

fn pricing_record_root(root: Root) -> Element {
    PricingRecord(root.port, root.slug, root.id)
}

fn service_root(root: Root) -> Element {
    ServiceCatalogue(root.port, root.slug)
}

fn followup_list_root(root: Root) -> Element {
    FollowupList(root.port, root.slug)
}

fn followup_record_root(root: Root) -> Element {
    FollowupRecord(root.port, root.slug, root.id)
}

fn notes_root(root: Root) -> Element {
    DocumentNotes(root.port, root.slug, root.id)
}

fn reports_root(root: Root) -> Element {
    SalesReports(root.port, root.slug)
}

fn today_root(root: Root) -> Element {
    SalesToday(root.port, root.slug)
}

fn pipeline_root(root: Root) -> Element {
    SalesPipeline(root.port, root.slug)
}

fn posting_root(root: Root) -> Element {
    PostingSettings(root.port, root.slug)
}

fn ecommerce_listing_record_root(root: Root) -> Element {
    EcommerceListingRecord(root.port, root.slug, root.id)
}

fn ecommerce_cart_record_root(root: Root) -> Element {
    EcommerceCartRecord(root.port, root.slug, root.id)
}

fn ecommerce_channel_record_root(root: Root) -> Element {
    EcommerceChannelRecord(root.port, root.slug, root.id)
}

fn customer_record_root(root: Root) -> Element {
    SalesCustomerRecord(root.port, root.slug, root.id, root.section)
}

fn customer_duplicate_record_root(root: Root) -> Element {
    SalesCustomerDuplicateRecord(root.port, root.slug, root.id, root.section)
}

fn customer_access_record_root(root: Root) -> Element {
    SalesCustomerAccessRecord(root.port, root.slug, root.id, root.section)
}

fn customers_root(root: Root) -> Element {
    SalesCustomers(root.port, root.slug)
}

fn contacts_root(root: Root) -> Element {
    SalesCustomerContacts(root.port, root.slug)
}

fn rich_mock() -> Mock {
    let mut mock = Mock::sample();
    mock.quote_detail = Some(Detail {
        doc: Doc {
            id: "q1".to_owned(),
            number: "QT-1".to_owned(),
            counterparty: "Acme".to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "draft".to_owned(),
        },
        party_id: "p1".to_owned(),
        warehouse_id: Some("wh-1".to_owned()),
        price_list_id: Some("pl-1".to_owned()),
        discount_reason: None,
        version: 2,
        order_date: "2026-01-01".to_owned(),
        due_date: "2026-01-15".to_owned(),
        note: String::new(),
        subtotal_minor: 170_000,
        tax_minor: 16_400,
        discount_approval_required: false,
        approved_by: None,
        discount_approved_by: None,
        discount_approved_at: None,
        lines: vec![Line {
            id: "l1".to_owned(),
            product_id: "prod-1".to_owned(),
            tax_bps: 700,
            sku: "SKU1".to_owned(),
            description: "Widget".to_owned(),
            quantity_milli: 1000,
            fulfilled_milli: 0,
            price_minor: 170_000,
            subtotal_minor: 170_000,
            tax_minor: 16_400,
            ordinal: 0,
            item_type: "stock".to_owned(),
            unit: "pcs".to_owned(),
        }],
    });
    mock.order_detail = Some(Detail {
        doc: Doc {
            id: "o1".to_owned(),
            number: "SO-1".to_owned(),
            counterparty: "Northstar".to_owned(),
            total_minor: 5_000,
            currency: "THB".to_owned(),
            state: "confirmed".to_owned(),
        },
        party_id: "p1".to_owned(),
        warehouse_id: None,
        price_list_id: None,
        discount_reason: None,
        version: 3,
        order_date: "2026-01-02".to_owned(),
        due_date: "2026-01-20".to_owned(),
        note: "Handle with care".to_owned(),
        subtotal_minor: 4_000,
        tax_minor: 1_000,
        discount_approval_required: true,
        approved_by: None,
        discount_approved_by: None,
        discount_approved_at: None,
        lines: vec![Line {
            id: "l1".to_owned(),
            product_id: "prod-1".to_owned(),
            tax_bps: 700,
            sku: "SKU1".to_owned(),
            description: "Widget".to_owned(),
            quantity_milli: 2000,
            fulfilled_milli: 500,
            price_minor: 2000,
            subtotal_minor: 4000,
            tax_minor: 1000,
            ordinal: 0,
            item_type: "stock".to_owned(),
            unit: "pcs".to_owned(),
        }],
    });
    mock.workspace = Some(PriceWorkspace {
        lists: vec![plist_draft(), plist_active()],
        items: vec![
            PriceItem {
                id: "i3".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod3".to_owned(),
                sku: "SKU3".to_owned(),
                product_name: "Gadget".to_owned(),
                price_minor: 500,
                tax_bps: 0,
                ordinal: 0,
            },
            PriceItem {
                id: "i1".to_owned(),
                price_list_id: "pl1".to_owned(),
                product_id: "prod1".to_owned(),
                sku: "SKU1".to_owned(),
                product_name: "Widget".to_owned(),
                price_minor: 19_900,
                tax_bps: 700,
                ordinal: 1,
            },
            PriceItem {
                id: "i2".to_owned(),
                price_list_id: "pl2".to_owned(),
                product_id: "prod2".to_owned(),
                sku: "SKU2".to_owned(),
                product_name: "Cable".to_owned(),
                price_minor: 250,
                tax_bps: 700,
                ordinal: 0,
            },
        ],
    });
    mock.svc = Some(svc_view());
    mock.fu_view = Some(fu_view());
    mock.fu_detail = Some(FuDetail {
        item: fu_item(),
        history: vec![
            FuEvent {
                id: "e1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                due_date: "2026-10-01".to_owned(),
                reason: "Call customer".to_owned(),
            },
            FuEvent {
                id: "e2".to_owned(),
                version: 2,
                action: "reassign".to_owned(),
                due_date: "2026-10-01".to_owned(),
                reason: "Cover leave".to_owned(),
            },
        ],
        recipients: vec![FuRecipient {
            id: "owner".to_owned(),
            name: "Ada Owner".to_owned(),
        }],
        can_complete: true,
        can_manage: true,
    });
    mock.notes_view = Some(nt_view());
    mock.report_view = Some(rep_view());
    mock.today_view = Some(td_view());
    mock.ps_view = Some(ps_view());
    mock.gd_view = Some(gd_view());
    mock
}

fn collect_texts(mutations: &dioxus::prelude::dioxus_vdom::Mutations, out: &mut Vec<String>) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            _ => {}
        }
    }
}

fn rendered_text(dom: &mut VirtualDom) -> String {
    let mut out: Vec<String> = Vec::new();
    collect_texts(&dom.rebuild_to_vec(), &mut out);
    for _ in 0..8 {
        let mutations = dom.render_immediate_to_vec();
        if mutations.edits.is_empty() {
            break;
        }
        collect_texts(&mutations, &mut out);
    }
    out.join("\n")
}

fn dom_for(root_fn: fn(Root) -> Element, mock: Mock, id: &str) -> String {
    let root = Root {
        port: Arc::new(mock),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(root_fn, root);
    rendered_text(&mut dom)
}

fn dom_for_port(root_fn: fn(Root) -> Element, port: Arc<dyn SalesPort>, id: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(root_fn, root);
    rendered_text(&mut dom)
}

fn dom_for_section(mock: Mock, id: &str, section: &str) -> String {
    let root = Root {
        port: Arc::new(mock),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(customer_record_root, root);
    rendered_text(&mut dom)
}

fn dom_for_sales_order(port: Arc<dyn SalesPort>, id: &str, section: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(sales_order_record_root, root);
    rendered_text(&mut dom)
}

fn dom_for_customer_record(port: Arc<dyn SalesPort>, id: &str, section: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(customer_record_root, root);
    rendered_text(&mut dom)
}

fn dom_for_customer_duplicate(port: Arc<dyn SalesPort>, id: &str, section: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(customer_duplicate_record_root, root);
    rendered_text(&mut dom)
}

fn dom_for_customer_access(port: Arc<dyn SalesPort>, id: &str, section: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(customer_access_record_root, root);
    rendered_text(&mut dom)
}

#[test]
fn rendered_sales_home_shows_tiles() {
    let text = dom_for(home_root, Mock::sample(), "");
    assert!(text.contains("Sales home"), "home text:\n{text}");
    assert!(text.contains("Quotations"), "home text:\n{text}");
    assert!(text.contains("Sales orders"), "home text:\n{text}");
    assert!(text.contains("All shown"), "home text:\n{text}");
}

#[test]
fn rendered_sales_home_error_shows_sign_in() {
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Unauthorized);
    let text = dom_for(home_root, mock, "");
    assert!(text.contains("Sign-in required"), "home error text:\n{text}");
    assert!(!text.contains("All shown"), "home error text:\n{text}");
}

#[test]
fn rendered_quote_list_shows_rows_and_filter() {
    let text = dom_for(quote_list_root, rich_mock(), "");
    assert!(text.contains("Quotations"), "quote list text:\n{text}");
    assert!(text.contains("QT-1"), "quote list text:\n{text}");
    assert!(text.contains("Acme · draft"), "quote list text:\n{text}");
    assert!(text.contains("1,864.00 THB"), "quote list text:\n{text}");
    assert!(text.contains("Apply filter"), "quote list text:\n{text}");
    assert!(text.contains("All statuses"), "quote list text:\n{text}");
    assert!(!text.contains("SO-1"), "quote list text:\n{text}");
    assert!(!text.contains("No quotations yet"), "quote list text:\n{text}");
}

#[test]
fn rendered_order_list_shows_rows() {
    let text = dom_for(order_list_root, rich_mock(), "");
    assert!(text.contains("Sales orders"), "order list text:\n{text}");
    assert!(text.contains("SO-1"), "order list text:\n{text}");
    assert!(text.contains("Northstar · confirmed"), "order list text:\n{text}");
    assert!(text.contains("50.00 THB"), "order list text:\n{text}");
    assert!(text.contains("SO-2"), "order list text:\n{text}");
    assert!(text.contains("123.45 THB"), "order list text:\n{text}");
    assert!(!text.contains("QT-1"), "order list text:\n{text}");
}

#[test]
fn rendered_quote_list_empty_shows_empty_state() {
    let mut mock = rich_mock();
    mock.quotes = Vec::new();
    let text = dom_for(quote_list_root, mock, "");
    assert!(text.contains("No quotations yet"), "empty quote text:\n{text}");
    assert!(
        text.contains("New records will appear here as soon as they arrive."),
        "empty quote text:\n{text}"
    );
}

#[test]
fn rendered_quote_list_error_shows_no_permission() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(quote_list_root, mock, "");
    assert!(text.contains("No permission"), "quote error text:\n{text}");
    assert!(text.contains("permission"), "quote error text:\n{text}");
    assert!(!text.contains("QT-1"), "quote error text:\n{text}");
}

#[test]
fn rendered_quote_record_shows_detail_and_actions() {
    let text = dom_for(quote_record_root, rich_mock(), "q1");
    assert!(text.contains("QT-1"), "quote record text:\n{text}");
    assert!(text.contains("Acme"), "quote record text:\n{text}");
    assert!(text.contains("draft"), "quote record text:\n{text}");
    assert!(text.contains("2026-01-01"), "quote record text:\n{text}");
    assert!(text.contains("2026-01-15"), "quote record text:\n{text}");
    assert!(text.contains("1,700.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("164.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("1,864.00 THB"), "quote record text:\n{text}");
    assert!(text.contains("Widget"), "quote record text:\n{text}");
    assert!(text.contains("SKU1 · 1 pcs"), "quote record text:\n{text}");
    assert!(text.contains("Submit for review"), "quote record text:\n{text}");
    assert!(text.contains("Cancel quotation"), "quote record text:\n{text}");
    assert!(!text.contains("Stock reservation"), "quote record text:\n{text}");
}

#[test]
fn rendered_order_record_shows_detail_and_stock() {
    let text = dom_for(order_record_root, rich_mock(), "o1");
    assert!(text.contains("SO-1"), "order record text:\n{text}");
    assert!(text.contains("Northstar"), "order record text:\n{text}");
    assert!(text.contains("confirmed"), "order record text:\n{text}");
    assert!(text.contains("Handle with care"), "order record text:\n{text}");
    assert!(text.contains("40.00 THB"), "order record text:\n{text}");
    assert!(text.contains("10.00 THB"), "order record text:\n{text}");
    assert!(text.contains("50.00 THB"), "order record text:\n{text}");
    assert!(text.contains("Widget"), "order record text:\n{text}");
    assert!(text.contains("Stock reservation"), "order record text:\n{text}");
    assert!(text.contains("Cancel sales order"), "order record text:\n{text}");
    assert!(!text.contains("Submit for review"), "order record text:\n{text}");
    assert!(!text.contains("Quotation not found"), "order record text:\n{text}");
}

#[test]
fn rendered_quote_record_not_found() {
    let text = dom_for(quote_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Quotation not found"),
        "quote missing text:\n{text}"
    );
    assert!(
        text.contains("It may belong to another workspace"),
        "quote missing text:\n{text}"
    );
}

fn assert_quote_detail_hidden(text: &str) {
    for protected in [
        "QT-1",
        "Acme",
        "Widget",
        "SKU1",
        "1,864.00 THB",
        "2026-01-01",
        "2026-01-15",
        "Submit for review",
        "Edit draft quotation",
        "Cancel quotation",
    ] {
        assert!(!text.contains(protected), "quote record text:\n{text}");
    }
}

#[test]
fn rendered_quote_record_id_mismatch_hides_detail() {
    let body = QUOTE_DETAIL.replace("\"id\":\"q1\"", "\"id\":\"q-other\"");
    let port = http(Rec::new(200, &body));
    let text = dom_for_port(quote_record_root, Arc::new(port), "q1");
    assert!(
        text.contains("sales document id mismatch"),
        "quote record text:\n{text}"
    );
    assert_quote_detail_hidden(&text);
}

#[test]
fn rendered_quote_record_forbidden_hides_detail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let text = dom_for_port(quote_record_root, Arc::new(port), "q1");
    assert!(
        text.contains("No permission"),
        "quote record text:\n{text}"
    );
    assert!(text.contains("permission"), "quote record text:\n{text}");
    assert_quote_detail_hidden(&text);
}

#[test]
fn rendered_quote_record_http_allowed_and_wrong_workspace() {
    let rec = Rec::new(200, QUOTE_DETAIL);
    let port = http(rec.clone());
    let text = dom_for_port(quote_record_root, Arc::new(port), "q1");
    assert!(text.contains("QT-1"), "quote record text:\n{text}");
    assert!(text.contains("Acme"), "quote record text:\n{text}");
    assert!(text.contains("Widget"), "quote record text:\n{text}");
    assert!(text.contains("1,864.00 THB"), "quote record text:\n{text}");
    assert!(!text.contains("Quotation not found"), "quote record text:\n{text}");
    assert!(
        rec.calls()
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce/orders/q1")),
        "quote record calls: {:?}",
        rec.calls()
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    );
    let port = http(rec.clone());
    let text = dom_for_port(quote_record_root, Arc::new(port), "q-other");
    assert!(
        text.contains("Quotation not found"),
        "quote record text:\n{text}"
    );
    assert!(
        text.contains("It may belong to another workspace"),
        "quote record text:\n{text}"
    );
    assert_quote_detail_hidden(&text);
    assert!(
        rec.calls()
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce/orders/q-other")),
        "quote record calls: {:?}",
        rec.calls()
    );
}

#[test]
fn rendered_order_record_not_found() {
    let text = dom_for(order_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Sales order not found"),
        "order missing text:\n{text}"
    );
}

#[test]
fn rendered_sales_order_record_http_allowed_wrong_tenant_wrong_id() {
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let text = dom_for_sales_order(Arc::new(port), "o1", "overview");
    assert!(text.contains("SO-1"), "sales order record text:\n{text}");
    assert!(text.contains("Northstar"), "sales order record text:\n{text}");
    assert!(
        text.contains("Handle with care"),
        "sales order record text:\n{text}"
    );
    assert!(text.contains("Widget"), "sales order record text:\n{text}");
    assert!(
        text.contains("Cancel sales order"),
        "sales order record text:\n{text}"
    );
    assert!(
        !text.contains("Sales order not found"),
        "sales order record text:\n{text}"
    );
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "sales order record text:\n{text}"
    );
    assert!(
        rec.calls()
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce/orders/o1")),
        "sales order record calls: {:?}",
        rec.calls()
    );
    let foreign = ORDER_DETAIL.replace("\"company_id\":\"co1\"", "\"company_id\":\"other\"");
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_sales_order(Arc::new(port), "o1", "overview");
    assert!(
        text.contains("sales document company mismatch"),
        "foreign sales order text:\n{text}"
    );
    for protected in ["SO-1", "Northstar", "Handle with care", "Widget", "Cancel sales order"] {
        assert!(!text.contains(protected), "foreign sales order text:\n{text}");
    }
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"ORDER_NOT_FOUND","message":"Order not found in this workspace."}}"#,
    );
    let port = http(rec.clone());
    let text = dom_for_sales_order(Arc::new(port), "o-other", "overview");
    assert!(
        text.contains("Sales order not found"),
        "missing sales order text:\n{text}"
    );
    assert!(
        text.contains("It may belong to another workspace"),
        "missing sales order text:\n{text}"
    );
    for protected in ["SO-1", "Northstar", "Handle with care", "Widget", "Cancel sales order"] {
        assert!(!text.contains(protected), "missing sales order text:\n{text}");
    }
    assert!(
        rec.calls().iter().any(|(_, url, _)| {
            url.ends_with("/api/v1/holdings/acme/commerce/orders/o-other")
        }),
        "missing sales order calls: {:?}",
        rec.calls()
    );
    let rec = Rec::new(200, ORDER_DETAIL);
    let port = http(rec.clone());
    let text = dom_for_sales_order(Arc::new(port), "o1", "bogus");
    assert!(
        text.contains("Sales order unavailable"),
        "denied sales order text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "denied sales order text:\n{text}"
    );
    assert!(!text.contains("SO-1"), "denied sales order text:\n{text}");
    assert!(
        rec.calls().is_empty(),
        "denied sales order calls: {:?}",
        rec.calls()
    );
}

fn cu_customer() -> CuCustomer {
    CuCustomer {
        id: "party-1".to_owned(),
        code: "CUS-1".to_owned(),
        name: "Buyer One".to_owned(),
        currency: "THB".to_owned(),
        status: "active".to_owned(),
        version: 3,
        payment_terms_days: 45,
        credit_limit_minor: 250000,
        notification_email: "buyer@example.test".to_owned(),
        notification_consent: "granted".to_owned(),
    }
}

fn cu_timeline_page(customer_id: &str, title: &str) -> CustomerTimeline {
    CustomerTimeline {
        customer: TlCustomer {
            id: customer_id.to_owned(),
            name: "Buyer One".to_owned(),
            code: "CUS-1".to_owned(),
        },
        items: vec![TlItem {
            id: "order:order-1".to_owned(),
            source_id: "order-1".to_owned(),
            source_type: "order".to_owned(),
            title: title.to_owned(),
            status: "confirmed".to_owned(),
            version: 2,
            at: 0,
            href: "/orders/order-1".to_owned(),
        }],
        has_more: false,
        coverage: vec!["sales".to_owned()],
        limitations: "bounded".to_owned(),
        next_cursor: None,
    }
}

fn cu_mock() -> Mock {
    let mut mock = Mock::sample();
    mock.cu_view = Some(CuView {
        currency: "THB".to_owned(),
        customers: vec![cu_customer()],
    });
    mock.cu_timeline = Some(cu_timeline_page("party-1", "Order confirmed"));
    mock
}

#[test]
fn rendered_customer_record_overview_selects_scoped_customer() {
    let text = dom_for_section(cu_mock(), "party-1", "overview");
    assert!(
        text.contains("Editing Buyer One (CUS-1)"),
        "customer overview text:\n{text}"
    );
    assert!(text.contains("Revise customer"), "customer overview text:\n{text}");
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "customer overview text:\n{text}"
    );
}

#[test]
fn rendered_customer_record_history_selects_timeline() {
    let text = dom_for_section(cu_mock(), "party-1", "history");
    assert!(text.contains("Customer history"), "customer history text:\n{text}");
    assert!(text.contains("Buyer One — CUS-1"), "customer history text:\n{text}");
    assert!(text.contains("Order confirmed"), "customer history text:\n{text}");
    assert!(!text.contains("Revise customer"), "customer history text:\n{text}");
    assert!(!text.contains("Editing Buyer One"), "customer history text:\n{text}");
}

#[test]
fn rendered_customer_record_foreign_selection_fails_closed() {
    for section in ["overview", "history"] {
        let text = dom_for_section(cu_mock(), "party-foreign", section);
        assert!(
            text.contains("Customer unavailable"),
            "foreign {section} text:\n{text}"
        );
        assert!(
            text.contains("This record is unavailable in your current work scope."),
            "foreign {section} text:\n{text}"
        );
        assert!(!text.contains("Editing Buyer One"), "foreign {section} text:\n{text}");
        assert!(!text.contains("Customer history"), "foreign {section} text:\n{text}");
        assert!(!text.contains("Order confirmed"), "foreign {section} text:\n{text}");
    }
    let text = dom_for_section(cu_mock(), "party-1", "bogus");
    assert!(text.contains("Customer unavailable"), "bad section text:\n{text}");
    assert!(!text.contains("Editing Buyer One"), "bad section text:\n{text}");
}

#[test]
fn rendered_customer_record_load_failure_shows_error_without_partial_data() {
    let mut mock = cu_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for_section(mock, "party-1", "overview");
    assert!(text.contains("No permission"), "customer failure text:\n{text}");
    assert!(!text.contains("Buyer One"), "customer failure text:\n{text}");
    assert!(!text.contains("CUS-1"), "customer failure text:\n{text}");
    assert!(!text.contains("Editing Buyer One"), "customer failure text:\n{text}");
}

#[test]
fn rendered_customer_history_mismatched_timeline_fails_closed() {
    let mut mock = cu_mock();
    mock.cu_timeline = Some(cu_timeline_page("party-foreign", "Foreign timeline marker"));
    let text = dom_for_section(mock, "party-1", "history");
    assert!(text.contains("Customer history"), "mismatched timeline text:\n{text}");
    assert!(text.contains("No history yet"), "mismatched timeline text:\n{text}");
    assert!(
        !text.contains("Foreign timeline marker"),
        "mismatched timeline text:\n{text}"
    );
}

const CU_DIRECTORY_BODY: &str = r##"{"data":{"currency":"THB","parties":[{"id":"party-1","company_id":"co1","kind":"customer","code":"CUS-1","name":"Buyer One","currency":"THB","status":"active","version":3,"payment_terms_days":45,"credit_limit_minor":250000,"notification_email":"buyer@example.test","notification_consent":"granted","person_id":null}]},"context":{}}"##;

#[test]
fn rendered_customers_directory_http_allowed_and_rejections() {
    let rec = Rec::new(200, CU_DIRECTORY_BODY);
    let port = http(rec.clone());
    let text = dom_for_port(customers_root, Arc::new(port), "");
    assert!(text.contains("Sales customers"), "directory text:\n{text}");
    assert!(text.contains("Buyer One"), "directory text:\n{text}");
    assert!(text.contains("CUS-1"), "directory text:\n{text}");
    assert!(
        text.contains("Document currency: THB"),
        "directory text:\n{text}"
    );
    assert!(!text.contains("No customers yet"), "directory text:\n{text}");
    assert!(
        !text.contains("malformed sales customers"),
        "directory text:\n{text}"
    );
    let calls = rec.calls();
    assert!(
        calls
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce")),
        "directory calls: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(_, _, headers)| header(headers, "x-erpx-context-company") == Some("co1")),
        "directory calls: {calls:?}"
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    let text = dom_for_port(customers_root, Arc::new(port), "");
    assert!(
        text.contains("No permission"),
        "foreign directory text:\n{text}"
    );
    assert!(!text.contains("Buyer One"), "foreign directory text:\n{text}");
    assert!(!text.contains("CUS-1"), "foreign directory text:\n{text}");
    let foreign = CU_DIRECTORY_BODY.replace(
        "\"name\":\"Buyer One\",\"currency\":\"THB\"",
        "\"name\":\"Buyer One\",\"currency\":\"USD\"",
    );
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_port(customers_root, Arc::new(port), "");
    assert!(
        text.contains("malformed sales customers"),
        "foreign currency directory text:\n{text}"
    );
    assert!(
        !text.contains("Buyer One"),
        "foreign currency directory text:\n{text}"
    );
    assert!(
        !text.contains("CUS-1"),
        "foreign currency directory text:\n{text}"
    );
}

fn contacts_mock() -> Mock {
    let mut linked = pipeline_lead_row("lead-2", "co1", "Linked buyer");
    linked.customer_id = Some("party-1".to_owned());
    linked.customer_name = Some("Buyer One".to_owned());
    linked.contact_name = "Linked contact".to_owned();
    let mut mock = Mock::sample();
    mock.pl_view = Some(PlView {
        items: vec![
            pipeline_lead_row("lead-1", "co1", "Office inquiry"),
            linked,
        ],
        forecast: Vec::new(),
        can_create: false,
        purchase: None,
        next_cursor: None,
        has_more: false,
    });
    mock
}

#[test]
fn rendered_prospects_allow_deny_and_failure_scope_records() {
    let text = dom_for(contacts_root, contacts_mock(), "");
    assert!(
        text.contains("Prospects and contacts"),
        "prospects text:\n{text}"
    );
    assert!(text.contains("Somchai"), "prospects text:\n{text}");
    assert!(text.contains("Prospect"), "prospects text:\n{text}");
    assert!(!text.contains("Linked buyer"), "prospects text:\n{text}");
    assert!(!text.contains("Linked contact"), "prospects text:\n{text}");
    assert!(!text.contains("Buyer One"), "prospects text:\n{text}");
    let mut mock = contacts_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(contacts_root, mock, "");
    assert!(text.contains("No permission"), "prospects denied text:\n{text}");
    assert!(!text.contains("Somchai"), "prospects denied text:\n{text}");
    assert!(!text.contains("Office inquiry"), "prospects denied text:\n{text}");
    let mut mock = contacts_mock();
    mock.fail = Some(SalesError::Unavailable(
        "prospects source unavailable".to_owned(),
    ));
    let text = dom_for(contacts_root, mock, "");
    assert!(
        text.contains("prospects source unavailable"),
        "prospects failure text:\n{text}"
    );
    assert!(!text.contains("Somchai"), "prospects failure text:\n{text}");
    let port = http(Rec::new(200, PIPELINE_FOREIGN_PAGE));
    let text = dom_for_port(contacts_root, Arc::new(port), "");
    assert!(
        text.contains("malformed sales pipeline"),
        "prospects foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign pipeline marker"),
        "prospects foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign contact"),
        "prospects foreign text:\n{text}"
    );
}

#[test]
fn rendered_customer_record_http_allowed_wrong_tenant_wrong_id() {
    let rec = Rec::new(200, CU_DIRECTORY_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_record(Arc::new(port), "party-1", "overview");
    assert!(
        text.contains("Editing Buyer One (CUS-1)"),
        "customer record text:\n{text}"
    );
    assert!(text.contains("Revise customer"), "customer record text:\n{text}");
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "customer record text:\n{text}"
    );
    let calls = rec.calls();
    assert!(
        calls
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce")),
        "customer record calls: {calls:?}"
    );
    assert!(
        calls
            .iter()
            .any(|(_, _, headers)| header(headers, "x-erpx-context-company") == Some("co1")),
        "customer record calls: {calls:?}"
    );
    let rec = Rec::new(200, CU_DIRECTORY_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_record(Arc::new(port), "party-foreign", "overview");
    assert!(
        text.contains("Customer unavailable"),
        "foreign customer record text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "foreign customer record text:\n{text}"
    );
    assert!(
        !text.contains("Editing Buyer One"),
        "foreign customer record text:\n{text}"
    );
    assert!(
        !text.contains("Customer history"),
        "foreign customer record text:\n{text}"
    );
    assert!(
        rec.calls()
            .iter()
            .any(|(_, url, _)| url.ends_with("/api/v1/holdings/acme/commerce")),
        "foreign customer record calls: {:?}",
        rec.calls()
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    let text = dom_for_customer_record(Arc::new(port), "party-1", "overview");
    assert!(
        text.contains("No permission"),
        "wrong-tenant customer record text:\n{text}"
    );
    assert!(
        !text.contains("Buyer One"),
        "wrong-tenant customer record text:\n{text}"
    );
    assert!(
        !text.contains("CUS-1"),
        "wrong-tenant customer record text:\n{text}"
    );
    assert!(
        !text.contains("Editing Buyer One"),
        "wrong-tenant customer record text:\n{text}"
    );
    let rec = Rec::new(200, CU_DIRECTORY_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_record(Arc::new(port), "party-1", "bogus");
    assert!(
        text.contains("Customer unavailable"),
        "bogus-section customer record text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "bogus-section customer record text:\n{text}"
    );
    assert!(
        !text.contains("Editing Buyer One"),
        "bogus-section customer record text:\n{text}"
    );
    assert!(
        rec.calls().is_empty(),
        "bogus-section customer record calls: {:?}",
        rec.calls()
    );
}

#[test]
fn rendered_pricing_list_shows_rows() {
    let text = dom_for(pricing_list_root, rich_mock(), "");
    assert!(text.contains("Price lists"), "pricing list text:\n{text}");
    assert!(text.contains("Standard THB"), "pricing list text:\n{text}");
    assert!(
        text.contains("draft · All customers · 2026-01-01 to 2026-12-31"),
        "pricing list text:\n{text}"
    );
    assert!(text.contains("THB · max 5.00%"), "pricing list text:\n{text}");
    assert!(text.contains("VIP"), "pricing list text:\n{text}");
    assert!(text.contains("Acme"), "pricing list text:\n{text}");
    assert!(text.contains("New price list"), "pricing list text:\n{text}");
    assert!(!text.contains("No price lists yet"), "pricing list text:\n{text}");
}

#[test]
fn rendered_pricing_record_shows_detail_and_items() {
    let text = dom_for(pricing_record_root, rich_mock(), "pl1");
    assert!(text.contains("Standard THB"), "pricing record text:\n{text}");
    assert!(text.contains("draft"), "pricing record text:\n{text}");
    assert!(text.contains("All customers"), "pricing record text:\n{text}");
    assert!(text.contains("Items"), "pricing record text:\n{text}");
    assert!(text.contains("Widget"), "pricing record text:\n{text}");
    assert!(text.contains("Gadget"), "pricing record text:\n{text}");
    assert!(text.contains("199.00 THB"), "pricing record text:\n{text}");
    assert!(text.contains("Edit draft price list"), "pricing record text:\n{text}");
    assert!(text.contains("Activate price list"), "pricing record text:\n{text}");
    assert!(text.contains("Cancel price list"), "pricing record text:\n{text}");
    assert!(
        !text.contains("Price list not found"),
        "pricing record text:\n{text}"
    );
}

#[test]
fn rendered_pricing_record_not_found() {
    let text = dom_for(pricing_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Price list not found"),
        "pricing missing text:\n{text}"
    );
}

#[test]
fn rendered_pricing_record_http_allowed_wrong_tenant_wrong_id() {
    let port = http(Rec::new(200, WS_BODY));
    let text = dom_for_port(pricing_record_root, Arc::new(port), "pl1");
    assert!(text.contains("Standard THB"), "pricing record text:\n{text}");
    assert!(text.contains("Widget"), "pricing record text:\n{text}");
    assert!(text.contains("199.00 THB"), "pricing record text:\n{text}");
    assert!(
        text.contains("Edit draft price list"),
        "pricing record text:\n{text}"
    );
    assert!(
        !text.contains("Price list not found"),
        "pricing record text:\n{text}"
    );
    assert!(
        !text.contains("malformed price-list workspace"),
        "pricing record text:\n{text}"
    );
    let foreign = WS_BODY.replace("\"company_id\":\"co1\"", "\"company_id\":\"other\"");
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_port(pricing_record_root, Arc::new(port), "pl1");
    assert!(
        text.contains("malformed price-list workspace"),
        "foreign pricing text:\n{text}"
    );
    assert!(!text.contains("Standard THB"), "foreign pricing text:\n{text}");
    assert!(!text.contains("VIP"), "foreign pricing text:\n{text}");
    assert!(!text.contains("Widget"), "foreign pricing text:\n{text}");
    assert!(!text.contains("Gadget"), "foreign pricing text:\n{text}");
    assert!(!text.contains("199.00 THB"), "foreign pricing text:\n{text}");
    assert!(
        !text.contains("Edit draft price list"),
        "foreign pricing text:\n{text}"
    );
    assert!(
        !text.contains("Price list not found"),
        "foreign pricing text:\n{text}"
    );
    let port = http(Rec::new(200, WS_BODY));
    let text = dom_for_port(pricing_record_root, Arc::new(port), "gone");
    assert!(
        text.contains("Price list not found"),
        "missing pricing text:\n{text}"
    );
    assert!(!text.contains("Standard THB"), "missing pricing text:\n{text}");
    assert!(!text.contains("Widget"), "missing pricing text:\n{text}");
    assert!(
        !text.contains("Edit draft price list"),
        "missing pricing text:\n{text}"
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let text = dom_for_port(pricing_record_root, Arc::new(port), "pl1");
    assert!(
        text.contains("Sign-in required"),
        "signed-out pricing text:\n{text}"
    );
    assert!(!text.contains("Standard THB"), "signed-out pricing text:\n{text}");
    assert!(!text.contains("Widget"), "signed-out pricing text:\n{text}");
    assert!(
        !text.contains("Edit draft price list"),
        "signed-out pricing text:\n{text}"
    );
}

#[test]
fn rendered_service_catalogue_shows_products_and_create() {
    let text = dom_for(service_root, rich_mock(), "");
    assert!(
        text.contains("Sales service catalogue"),
        "service text:\n{text}"
    );
    assert!(text.contains("Support"), "service text:\n{text}");
    assert!(text.contains("SVC-1 · each · Active"), "service text:\n{text}");
    assert!(text.contains("12.50 THB"), "service text:\n{text}");
    assert!(text.contains("Add service item"), "service text:\n{text}");
    assert!(text.contains("Save service item"), "service text:\n{text}");
    assert!(!text.contains("No service items yet"), "service text:\n{text}");
}

#[test]
fn rendered_service_catalogue_rows_show_saved_items_in_order() {
    let mut second = svc_product();
    second.id = "p2".to_owned();
    second.sku = "SVC-2".to_owned();
    second.name = "Training".to_owned();
    second.price_minor = 2500;
    let mut view = svc_view();
    view.products.push(second);
    let rows = svc_rows(&view);
    assert_eq!(
        rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
        ["p1", "p2"]
    );
    assert_eq!(rows[0].title, "Support");
    assert_eq!(rows[1].title, "Training");
    assert_eq!(rows[1].sub, "SVC-2 · each · Active");
    assert_eq!(rows[1].amount, "25.00 THB");
    let mut mock = Mock::sample();
    mock.svc = Some(view);
    let text = dom_for(service_root, mock, "");
    assert!(text.contains("Support"), "service rows text:\n{text}");
    assert!(text.contains("Training"), "service rows text:\n{text}");
    assert!(
        text.contains("SVC-2 · each · Active"),
        "service rows text:\n{text}"
    );
    assert!(text.contains("25.00 THB"), "service rows text:\n{text}");
    assert!(
        !text.contains("No service items yet"),
        "service rows text:\n{text}"
    );
}

#[test]
fn rendered_followup_list_shows_rows() {
    let text = dom_for(followup_list_root, rich_mock(), "");
    assert!(text.contains("Customer follow-ups"), "followup list text:\n{text}");
    assert!(text.contains("SO-1"), "followup list text:\n{text}");
    assert!(
        text.contains("Northstar · Ada Owner · Call customer · Open"),
        "followup list text:\n{text}"
    );
    assert!(text.contains("Due 2026-10-01"), "followup list text:\n{text}");
    assert!(!text.contains("No follow-ups yet"), "followup list text:\n{text}");
}

#[test]
fn rendered_followup_record_shows_history_and_actions() {
    let text = dom_for(followup_record_root, rich_mock(), "f1");
    assert!(text.contains("Customer follow-up"), "followup record text:\n{text}");
    assert!(text.contains("SO-1"), "followup record text:\n{text}");
    assert!(text.contains("Northstar"), "followup record text:\n{text}");
    assert!(
        text.contains("v1 create — Call customer (due 2026-10-01)"),
        "followup record text:\n{text}"
    );
    assert!(
        text.contains("v2 reassign — Cover leave (due 2026-10-01)"),
        "followup record text:\n{text}"
    );
    assert!(text.contains("Complete follow-up"), "followup record text:\n{text}");
    assert!(text.contains("Cancel follow-up"), "followup record text:\n{text}");
    assert!(
        text.contains("Ada Owner (owner)"),
        "followup record text:\n{text}"
    );
    assert!(
        !text.contains("Follow-up not found"),
        "followup record text:\n{text}"
    );
}

#[test]
fn rendered_followup_record_not_found() {
    let text = dom_for(followup_record_root, rich_mock(), "gone");
    assert!(
        text.contains("Follow-up not found"),
        "followup missing text:\n{text}"
    );
}

#[test]
fn rendered_document_notes_shows_notes_and_create() {
    let text = dom_for(notes_root, rich_mock(), "o1");
    assert!(text.contains("Document notes"), "notes text:\n{text}");
    assert!(text.contains("Northstar · SO-1"), "notes text:\n{text}");
    assert!(text.contains("Phone · Active · 2026-01-15 10:30"), "notes text:\n{text}");
    assert!(
        text.contains("Called Northstar about delivery"),
        "notes text:\n{text}"
    );
    assert!(
        text.contains("v2 correct by owner — Fixed the delivery date"),
        "notes text:\n{text}"
    );
    assert!(text.contains("Version 2"), "notes text:\n{text}");
    assert!(text.contains("Correct or archive"), "notes text:\n{text}");
    assert!(text.contains("Record contact"), "notes text:\n{text}");
    assert!(text.contains("Save internal note"), "notes text:\n{text}");
    assert!(
        !text.contains("No contact notes for this customer or order."),
        "notes text:\n{text}"
    );
    assert!(!text.contains("No permission"), "notes text:\n{text}");
}

#[test]
fn rendered_document_notes_without_permissions() {
    let mut mock = rich_mock();
    let mut held = nt_view();
    held.can_create = false;
    held.notes[0].can_change = false;
    mock.notes_view = Some(held);
    let text = dom_for(notes_root, mock, "o1");
    assert!(
        text.contains("Called Northstar about delivery"),
        "notes read-only text:\n{text}"
    );
    assert!(
        !text.contains("Save internal note"),
        "notes read-only text:\n{text}"
    );
    assert!(
        !text.contains("Correct or archive"),
        "notes read-only text:\n{text}"
    );
}

#[test]
fn rendered_document_notes_forbidden() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(notes_root, mock, "o1");
    assert!(text.contains("No permission"), "notes denied text:\n{text}");
    assert!(
        !text.contains("Called Northstar about delivery"),
        "notes denied text:\n{text}"
    );
    assert!(!text.contains("Save internal note"), "notes denied text:\n{text}");
}

#[test]
fn rendered_document_notes_not_found() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::NotFound);
    let text = dom_for(notes_root, mock, "gone");
    assert!(
        text.contains("That record was not found."),
        "notes missing text:\n{text}"
    );
    assert!(!text.contains("Save internal note"), "notes missing text:\n{text}");
}

#[test]
fn rendered_sales_reports_shows_metrics() {
    let text = dom_for(reports_root, rich_mock(), "");
    assert!(text.contains("Sales reports"), "report text:\n{text}");
    assert!(text.contains("Apply filters"), "report text:\n{text}");
    assert!(
        text.contains("2026-01-01 — 2026-01-31 · Asia/Bangkok"),
        "report text:\n{text}"
    );
    assert!(
        text.contains("Available sources: CRM · Sales revenue"),
        "report text:\n{text}"
    );
    assert!(text.contains("Leads received"), "report text:\n{text}");
    assert!(text.contains("50.0%"), "report text:\n{text}");
    assert!(text.contains("1,250.00 THB"), "report text:\n{text}");
    assert!(text.contains("Transitions"), "report text:\n{text}");
    assert!(text.contains("qualify"), "report text:\n{text}");
    assert!(text.contains("Loss reasons"), "report text:\n{text}");
    assert!(text.contains("Outcomes"), "report text:\n{text}");
    assert!(text.contains("Available"), "report text:\n{text}");
    assert!(text.contains("Bangkok"), "report text:\n{text}");
    assert!(
        !text.contains("No report metrics for these filters."),
        "report text:\n{text}"
    );
    assert!(!text.contains("No permission"), "report text:\n{text}");
}

#[test]
fn rendered_sales_reports_forbidden() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(reports_root, mock, "");
    assert!(text.contains("No permission"), "report denied text:\n{text}");
    assert!(
        !text.contains("Leads received"),
        "report denied text:\n{text}"
    );
    assert!(
        !text.contains("2026-01-01 — 2026-01-31"),
        "report denied text:\n{text}"
    );
}

#[test]
fn rendered_sales_reports_empty_metrics() {
    let mut mock = rich_mock();
    let mut held = rep_view();
    held.metrics.clear();
    mock.report_view = Some(held);
    let text = dom_for(reports_root, mock, "");
    assert!(
        text.contains("No report metrics for these filters."),
        "report empty text:\n{text}"
    );
}

#[test]
fn rendered_sales_today_shows_tasks() {
    let text = dom_for(today_root, rich_mock(), "");
    assert!(text.contains("Sales today"), "today text:\n{text}");
    assert!(text.contains("Apply filters"), "today text:\n{text}");
    assert!(text.contains("All tasks"), "today text:\n{text}");
    assert!(text.contains("CRM & activities"), "today text:\n{text}");
    assert!(text.contains("Sales documents"), "today text:\n{text}");
    assert!(text.contains("My work"), "today text:\n{text}");
    assert!(text.contains("Open tasks"), "today text:\n{text}");
    assert!(
        text.contains("Unable to load CRM activities. Refresh to retry; the available tasks remain below."),
        "today text:\n{text}"
    );
    assert!(
        text.contains("You can create a follow-up from a quotation or order."),
        "today text:\n{text}"
    );
    assert!(text.contains("SO-1 · Northstar"), "today text:\n{text}");
    assert!(text.contains("Overdue"), "today text:\n{text}");
    assert!(text.contains("Sales team"), "today text:\n{text}");
    assert!(text.contains("Northstar follow-up"), "today text:\n{text}");
    assert!(text.contains("Waiting on customer"), "today text:\n{text}");
    assert!(text.contains("Unassigned"), "today text:\n{text}");
    assert!(!text.contains("No tasks in this view"), "today text:\n{text}");
    assert!(
        !text.contains("Some tasks are unavailable"),
        "today text:\n{text}"
    );
    assert!(!text.contains("No permission"), "today text:\n{text}");
}

#[test]
fn rendered_sales_today_forbidden() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(today_root, mock, "");
    assert!(text.contains("No permission"), "today denied text:\n{text}");
    assert!(
        !text.contains("SO-1 · Northstar"),
        "today denied text:\n{text}"
    );
    assert!(
        !text.contains("You can create a follow-up"),
        "today denied text:\n{text}"
    );
}

#[test]
fn rendered_sales_today_empty_no_tasks() {
    let mut mock = rich_mock();
    let mut held = td_view();
    held.items.clear();
    held.unavailable.clear();
    held.can_create_followup = false;
    mock.today_view = Some(held);
    let text = dom_for(today_root, mock, "");
    assert!(
        text.contains("No tasks in this view"),
        "today empty text:\n{text}"
    );
    assert!(
        text.contains("Try Team or adjust the filters."),
        "today empty text:\n{text}"
    );
    assert!(
        !text.contains("You can create a follow-up"),
        "today empty text:\n{text}"
    );
}

#[test]
fn rendered_sales_today_empty_unavailable() {
    let mut mock = rich_mock();
    let mut held = td_view();
    held.items.clear();
    mock.today_view = Some(held);
    let text = dom_for(today_root, mock, "");
    assert!(
        text.contains("Some tasks are unavailable"),
        "today unavailable text:\n{text}"
    );
    assert!(
        text.contains("Unable to load CRM activities"),
        "today unavailable text:\n{text}"
    );
    assert!(
        !text.contains("No tasks in this view"),
        "today unavailable text:\n{text}"
    );
}

#[test]
fn rendered_sales_today_kind_options_follow_role() {
    let mut mock = rich_mock();
    let mut held = td_view();
    held.can_read_crm = false;
    held.can_read_documents = false;
    held.can_create_followup = false;
    mock.today_view = Some(held);
    let text = dom_for(today_root, mock, "");
    assert!(text.contains("All tasks"), "today role text:\n{text}");
    assert!(!text.contains("CRM & activities"), "today role text:\n{text}");
    assert!(!text.contains("Sales documents"), "today role text:\n{text}");
    assert!(
        !text.contains("You can create a follow-up"),
        "today role text:\n{text}"
    );
    assert!(text.contains("SO-1 · Northstar"), "today role text:\n{text}");
}

#[test]
fn rendered_posting_settings_shows_setup() {
    let text = dom_for(posting_root, rich_mock(), "");
    assert!(text.contains("Sales posting settings"), "posting text:\n{text}");
    assert!(text.contains("Service Sales posting"), "posting text:\n{text}");
    assert!(text.contains("Main chart"), "posting text:\n{text}");
    assert!(text.contains("1100 Receivables"), "posting text:\n{text}");
    assert!(text.contains("2026"), "posting text:\n{text}");
    assert!(text.contains("Draft"), "posting text:\n{text}");
    assert!(text.contains("Approve defaults"), "posting text:\n{text}");
    assert!(text.contains("Save chart"), "posting text:\n{text}");
    assert!(text.contains("Save account"), "posting text:\n{text}");
    assert!(text.contains("Save period"), "posting text:\n{text}");
    assert!(text.contains("Confirm rate"), "posting text:\n{text}");
    assert!(text.contains("Prepare defaults"), "posting text:\n{text}");
    assert!(text.contains("Goods Sales posting"), "posting text:\n{text}");
    assert!(
        text.contains("Save goods posting setup"),
        "posting text:\n{text}"
    );
    assert!(!text.contains("No permission"), "posting text:\n{text}");
}

#[test]
fn rendered_posting_settings_forbidden() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(posting_root, mock, "");
    assert!(text.contains("No permission"), "posting denied text:\n{text}");
    assert!(!text.contains("Main chart"), "posting denied text:\n{text}");
    assert!(!text.contains("Save chart"), "posting denied text:\n{text}");
    assert!(!text.contains("VAT acc-3"), "posting denied text:\n{text}");
}

#[test]
fn rendered_posting_settings_unavailable_hides_forms() {
    let mut mock = rich_mock();
    mock.ps_view = Some(PsView {
        company_id: "co1".to_owned(),
        available: false,
        context_key: None,
        unavailable_reason: Some("authority-required".to_owned()),
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
        can_prepare_defaults: false,
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: Vec::new(),
        defaults: Vec::new(),
    });
    mock.gd_view = Some(GdView {
        company_id: "co1".to_owned(),
        available: false,
        configured: None,
        version: None,
        can_configure: false,
        context_key: None,
        configuration: None,
        charts: Vec::new(),
        accounts: Vec::new(),
        expected_sales_defaults: None,
        requires_approved_defaults: false,
        unavailable_reason: Some("authority-required".to_owned()),
    });
    let text = dom_for(posting_root, mock, "");
    assert!(
        text.contains("Use a current Company Finance preparer with read and write authority."),
        "posting gate text:\n{text}"
    );
    assert!(!text.contains("Save chart"), "posting gate text:\n{text}");
    assert!(!text.contains("Save account"), "posting gate text:\n{text}");
    assert!(!text.contains("Prepare defaults"), "posting gate text:\n{text}");
    assert!(!text.contains("Main chart"), "posting gate text:\n{text}");
}

#[test]
fn rendered_posting_settings_goods_configured() {
    let mut mock = rich_mock();
    let mut held = gd_view();
    held.configured = Some(true);
    held.version = Some(1);
    held.can_configure = false;
    held.configuration = Some(gd_config());
    mock.gd_view = Some(held);
    let text = dom_for(posting_root, mock, "");
    assert!(
        text.contains("Goods posting is configured."),
        "goods configured text:\n{text}"
    );
    assert!(text.contains("Receivable"), "goods configured text:\n{text}");
    assert!(text.contains("acc-9"), "goods configured text:\n{text}");
    assert!(
        !text.contains("Save goods posting setup"),
        "goods configured text:\n{text}"
    );
}

#[test]
fn http_create_document_shape_and_receipt() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"order-test-key-1","version":1},"context":{}}"#,
        &created_quote_readback("order-test-key-1", 1),
    );
    let port = post_http(rec.clone());
    let mut input = doc_input();
    input.warehouse_id = Some(" wh-1 ".to_owned());
    input.price_list_id = Some("pl-1".to_owned());
    input.discount_reason = Some(" Reviewed ".to_owned());
    let receipt = run(port.create_document(&input, "test-key-1")).expect("create document");
    assert_eq!(receipt.id, "order-test-key-1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/order-test-key-1"),
        "create readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("test-key-1")
    );
    assert!(calls[0].0.contains("\"kind\":\"quote\""));
    assert!(calls[0].0.contains("\"partyId\":\"party-1\""));
    assert!(calls[0].0.contains("\"warehouseId\":\"wh-1\""));
    assert!(calls[0].0.contains("\"orderDate\":\"2026-01-10\""));
    assert!(calls[0].0.contains("\"dueDate\":\"2026-01-20\""));
    assert!(calls[0].0.contains("\"priceListId\":\"pl-1\""));
    assert!(calls[0].0.contains("\"discountReason\":\"Reviewed\""));
    assert!(calls[0].0.contains("\"productId\":\"prod-1\""));
    assert!(calls[0].0.contains("\"quantity\":\"2\""));
    assert!(calls[0].0.contains("\"price\":\"12.50\""));
    assert!(calls[0].0.contains("\"taxBps\":700"));
    assert!(!calls[0].0.contains("expectedVersion"));
}

#[test]
fn http_create_document_replay_same_key_same_body() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"order-test-key-1","version":1}}"#,
        &created_quote_readback("order-test-key-1", 1),
    );
    let port = post_http(rec.clone());
    let first = run(port.create_document(&doc_input(), "test-key-1")).expect("first create");
    let second = run(port.create_document(&doc_input(), "test-key-1")).expect("replay create");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0], calls[2]);
    assert_eq!(calls[1], calls[3]);
}

#[test]
fn http_document_readback_failure_is_unknown_outcome() {
    let assert_unknown = |err: SalesError| {
        assert!(
            matches!(&err, SalesError::Unavailable(message)
                if message.contains("document acknowledged but readback outcome unknown")
                    && message.contains("same idempotency key")),
            "{err:?}"
        );
        assert!(held_retry(&err));
    };
    let create_ack = r#"{"data":{"id":"order-test-key-1","version":1},"context":{}}"#;
    let rec = PostRec::new(200, create_ack);
    let port = post_http(rec.clone());
    assert_unknown(
        run(port.create_document(&doc_input(), "test-key-1"))
            .expect_err("failed create readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
    let rec = PostRec::with_readback(create_ack, &created_quote_readback("order-test-key-1", 2));
    let port = post_http(rec.clone());
    assert_unknown(
        run(port.create_document(&doc_input(), "test-key-1"))
            .expect_err("stale create readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
    let mut sales_input = doc_input();
    sales_input.kind = "sales".to_owned();
    let update_ack = r#"{"data":{"id":"order-9","version":4},"context":{}}"#;
    let rec = PostRec::new(200, update_ack);
    let port = post_http(rec.clone());
    assert_unknown(
        run(port.update_document("order-9", &sales_input, 3, "test-key-9"))
            .expect_err("failed update readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
    let rec = PostRec::with_readback(update_ack, &updated_order_readback("order-9", 3));
    let port = post_http(rec.clone());
    assert_unknown(
        run(port.update_document("order-9", &sales_input, 3, "test-key-9"))
            .expect_err("stale update readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
}

#[test]
fn http_create_document_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    let mut bad_kind = doc_input();
    bad_kind.kind = "purchase".to_owned();
    assert!(matches!(
        run(port.create_document(&bad_kind, "test-key-1")).expect_err("kind"),
        SalesError::Invalid(_)
    ));
    let mut blank_party = doc_input();
    blank_party.party_id = "  ".to_owned();
    assert!(matches!(
        run(port.create_document(&blank_party, "test-key-1")).expect_err("party"),
        SalesError::Invalid(_)
    ));
    let mut slash_party = doc_input();
    slash_party.party_id = "a/b".to_owned();
    assert!(matches!(
        run(port.create_document(&slash_party, "test-key-1")).expect_err("party slash"),
        SalesError::Invalid(_)
    ));
    let mut bad_date = doc_input();
    bad_date.order_date = "2026-02-30".to_owned();
    assert!(matches!(
        run(port.create_document(&bad_date, "test-key-1")).expect_err("date"),
        SalesError::Invalid(_)
    ));
    let mut early_due = doc_input();
    early_due.due_date = "2026-01-01".to_owned();
    assert!(matches!(
        run(port.create_document(&early_due, "test-key-1")).expect_err("due before order"),
        SalesError::Invalid(_)
    ));
    let mut no_lines = doc_input();
    no_lines.lines = Vec::new();
    assert!(matches!(
        run(port.create_document(&no_lines, "test-key-1")).expect_err("no lines"),
        SalesError::Invalid(_)
    ));
    let mut zero_qty = doc_input();
    zero_qty.lines[0].quantity_milli = 0;
    assert!(matches!(
        run(port.create_document(&zero_qty, "test-key-1")).expect_err("zero quantity"),
        SalesError::Invalid(_)
    ));
    let mut negative_price = doc_input();
    negative_price.lines[0].price_minor = -1;
    assert!(matches!(
        run(port.create_document(&negative_price, "test-key-1")).expect_err("negative price"),
        SalesError::Invalid(_)
    ));
    let mut bad_tax = doc_input();
    bad_tax.lines[0].tax_bps = 10_001;
    assert!(matches!(
        run(port.create_document(&bad_tax, "test-key-1")).expect_err("tax range"),
        SalesError::Invalid(_)
    ));
    let mut duplicate = doc_input();
    duplicate.lines.push(doc_line_in());
    assert!(matches!(
        run(port.create_document(&duplicate, "test-key-1")).expect_err("duplicate product"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.create_document(&doc_input(), "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_document_forbidden_and_receipt_mismatch() {
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"COMMERCE_ORDER_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.create_document(&doc_input(), "test-key-1")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_document(&doc_input(), "test-key-1")).expect_err("401"),
        SalesError::Unauthorized
    );
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"order-other","version":1}}"#,
    ));
    assert!(matches!(
        run(port.create_document(&doc_input(), "test-key-1")).expect_err("wrong id"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"order-test-key-1","version":2}}"#,
    ));
    assert!(matches!(
        run(port.create_document(&doc_input(), "test-key-1")).expect_err("wrong version"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"order-test-key-1","version":1,"state":"draft"}}"#,
    ));
    assert!(matches!(
        run(port.create_document(&doc_input(), "test-key-1")).expect_err("extra key"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_update_document_shape_and_receipt() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"order-9","version":4},"context":{}}"#,
        &updated_order_readback("order-9", 4),
    );
    let port = post_http(rec.clone());
    let mut input = doc_input();
    input.kind = "sales".to_owned();
    let receipt = run(port.update_document("order-9", &input, 3, "test-key-9")).expect("update");
    assert_eq!(receipt.id, "order-9");
    assert_eq!(receipt.version, 4);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/order-9"),
        "update readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/orders/order-9"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("test-key-9")
    );
    assert!(calls[0].0.contains("\"kind\":\"sales\""));
    assert!(calls[0].0.contains("\"expectedVersion\":3"));
    assert!(!calls[0].0.contains("warehouseId"));
    assert!(!calls[0].0.contains("priceListId"));
    assert!(!calls[0].0.contains("discountReason"));
}

#[test]
fn http_update_document_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    assert!(matches!(
        run(port.update_document("", &doc_input(), 3, "test-key-9")).expect_err("empty id"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_document("a/b", &doc_input(), 3, "test-key-9")).expect_err("slash id"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 0, "test-key-9"))
            .expect_err("zero version"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_document(
            "order-9",
            &doc_input(),
            9_007_199_254_740_992,
            "test-key-9"
        ))
        .expect_err("version too large"),
        SalesError::Invalid(_)
    ));
    let mut blank_party = doc_input();
    blank_party.party_id = String::new();
    assert!(matches!(
        run(port.update_document("order-9", &blank_party, 3, "test-key-9"))
            .expect_err("blank party"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 3, "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_update_document_forbidden_conflict_and_unknown_lock() {
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"COMMERCE_ORDER_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.update_document("order-9", &doc_input(), 3, "test-key-9")).expect_err("403"),
        SalesError::Forbidden
    );
    let port = post_http(PostRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"The record changed. Refresh and review again."}}"#,
    ));
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 3, "test-key-9")).expect_err("409"),
        SalesError::Conflict(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"order-9","version":3}}"#,
    ));
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 3, "test-key-9"))
            .expect_err("stale receipt version"),
        SalesError::Unavailable(_)
    ));
    let port = post_http(PostRec::new(
        200,
        r#"{"data":{"id":"order-8","version":4}}"#,
    ));
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 3, "test-key-9"))
            .expect_err("wrong receipt id"),
        SalesError::Unavailable(_)
    ));
    let rec = PostRec::new(200, "{}");
    let port = post_http(rec.clone());
    assert!(matches!(
        run(port.update_document("order-9", &doc_input(), 3, "short")).expect_err("short key"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn doc_form_input_builds_and_rejects() {
    let input = doc_form_input("quote", &doc_form()).expect("form input");
    assert_eq!(input.kind, "quote");
    assert_eq!(input.party_id, "party-1");
    assert_eq!(input.warehouse_id.as_deref(), Some("wh-1"));
    assert_eq!(input.price_list_id.as_deref(), Some("pl-1"));
    assert_eq!(input.discount_reason.as_deref(), Some("Reviewed"));
    assert_eq!(input.note, "handle with care");
    assert_eq!(input.lines.len(), 1);
    assert_eq!(input.lines[0].product_id, "prod-1");
    assert_eq!(input.lines[0].quantity_milli, 2500);
    assert_eq!(input.lines[0].price_minor, 1250);
    assert_eq!(input.lines[0].tax_bps, 700);
    let mut bad_kind = doc_form();
    assert!(doc_form_input("purchase", &bad_kind).is_err());
    bad_kind.party = " ".to_owned();
    assert!(doc_form_input("quote", &bad_kind).is_err());
    let mut early_due = doc_form();
    early_due.due_date = "2026-01-01".to_owned();
    assert!(doc_form_input("quote", &early_due).is_err());
    let mut bad_date = doc_form();
    bad_date.order_date = "10/01/2026".to_owned();
    assert!(doc_form_input("quote", &bad_date).is_err());
    let mut zero_qty = doc_form();
    zero_qty.lines[0].quantity = "0".to_owned();
    assert!(doc_form_input("quote", &zero_qty).is_err());
    let mut fine_qty = doc_form();
    fine_qty.lines[0].quantity = "1.0001".to_owned();
    assert!(doc_form_input("quote", &fine_qty).is_err());
    let mut bad_price = doc_form();
    bad_price.lines[0].price = "12.555".to_owned();
    assert!(doc_form_input("quote", &bad_price).is_err());
    let mut bad_tax = doc_form();
    bad_tax.lines[0].tax = "10001".to_owned();
    assert!(doc_form_input("quote", &bad_tax).is_err());
    let mut no_product = doc_form();
    no_product.lines[0].product = " ".to_owned();
    assert!(doc_form_input("quote", &no_product).is_err());
    let mut duplicate = doc_form();
    let mut second = duplicate.lines[0].clone();
    second.key = "row-2".to_owned();
    duplicate.lines.push(second);
    assert!(doc_form_input("quote", &duplicate).is_err());
    let mut no_lines = doc_form();
    no_lines.lines = Vec::new();
    assert!(doc_form_input("quote", &no_lines).is_err());
}

#[test]
fn doc_helpers_seed_forms_and_keys() {
    let mock = rich_mock();
    let quote = mock.quote_detail.as_ref().expect("quote detail");
    let order = mock.order_detail.as_ref().expect("order detail");
    assert!(doc_can_edit(quote));
    assert!(!doc_can_edit(order));
    let form = doc_form_of(quote);
    assert_eq!(form.source, "q1:2");
    assert_eq!(form.party, "p1");
    assert_eq!(form.warehouse, "wh-1");
    assert_eq!(form.price_list, "pl-1");
    assert_eq!(form.order_date, "2026-01-01");
    assert_eq!(form.due_date, "2026-01-15");
    assert_eq!(form.lines.len(), 1);
    assert_eq!(form.lines[0].product, "prod-1");
    assert_eq!(form.lines[0].quantity, "1");
    assert_eq!(form.lines[0].price, "1700.00");
    assert_eq!(form.lines[0].tax, "700");
    assert_eq!(doc_lines_of(order).len(), 1);
    let fresh = doc_new_form();
    assert_eq!(fresh.source, "new");
    assert_eq!(fresh.lines.len(), 1);
    assert_eq!(doc_create_key("abc123"), "sales-doc-new-abc123");
    assert_eq!(
        doc_update_key("order-9", 3, "nonce1"),
        "sal-doc-order-9-v3-nonce1"
    );
}

#[test]
fn mock_has_no_document_editor() {
    let mock = Mock::sample();
    let input = doc_input();
    assert!(matches!(
        run(mock.create_document(&input, "test-key-1")).expect_err("create"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.update_document("order-9", &input, 3, "test-key-9")).expect_err("update"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn rendered_quote_list_shows_create_form() {
    let text = dom_for(quote_list_root, rich_mock(), "");
    assert!(text.contains("New quotation"), "quote list text:\n{text}");
    assert!(text.contains("Save draft"), "quote list text:\n{text}");
    assert!(text.contains("Customer"), "quote list text:\n{text}");
}

#[test]
fn rendered_quote_list_forbidden_hides_create_form() {
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(quote_list_root, mock, "");
    assert!(!text.contains("New quotation"), "quote list text:\n{text}");
    assert!(!text.contains("Save draft"), "quote list text:\n{text}");
}

#[test]
fn rendered_quote_record_shows_edit_draft() {
    let text = dom_for(quote_record_root, rich_mock(), "q1");
    assert!(
        text.contains("Edit draft quotation"),
        "quote record text:\n{text}"
    );
    assert!(text.contains("Save draft"), "quote record text:\n{text}");
}

#[test]
fn rendered_order_record_hides_edit_draft() {
    let text = dom_for(order_record_root, rich_mock(), "o1");
    assert!(
        !text.contains("Edit draft sales order"),
        "order record text:\n{text}"
    );
    assert!(!text.contains("Save draft"), "order record text:\n{text}");
}

fn is_record() -> IsRecord {
    IsRecord {
        id: "cnt-1".to_owned(),
        number: "CNT-1".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        count_date: "2026-01-15".to_owned(),
        reason: "Opening stock count".to_owned(),
        warehouse_id: "wh-1".to_owned(),
        warehouse_name: "Main warehouse".to_owned(),
        product_id: "prod-1".to_owned(),
        sku: "SKU-1".to_owned(),
        product_name: "Widget".to_owned(),
        unit: "each".to_owned(),
        tracking_mode: "none".to_owned(),
        counted_quantity: "12.500".to_owned(),
        counted_value: "125.00".to_owned(),
        unit_cost: Some("10.00".to_owned()),
        journal_id: None,
        can_submit: true,
        can_approve: false,
        can_post: false,
        can_reject: false,
        can_cancel: true,
        lots: vec![IsLot {
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            manufactured_date: None,
            expiry_date: None,
            counted_quantity: "12.500".to_owned(),
            unit_cost: Some("10.00".to_owned()),
        }],
        decisions: vec![IsDecision {
            action: "created".to_owned(),
            reason: None,
            actor_name: "Nok".to_owned(),
            created_at: 1768435200000,
        }],
    }
}

fn is_choices() -> (Vec<IsWarehouse>, Vec<IsBranch>, Vec<IsProduct>) {
    (
        vec![IsWarehouse {
            id: Some("wh-1".to_owned()),
            name: Some("Main warehouse".to_owned()),
            branch_id: Some("br-1".to_owned()),
        }],
        vec![IsBranch {
            id: Some("br-1".to_owned()),
            name: Some("Bangkok".to_owned()),
        }],
        vec![IsProduct {
            id: Some("prod-1".to_owned()),
            sku: Some("SKU-1".to_owned()),
            name: Some("Widget".to_owned()),
            unit: Some("each".to_owned()),
            tracking_mode: Some("none".to_owned()),
        }],
    )
}

fn is_view_ready() -> IsView {
    let (warehouses, branches, products) = is_choices();
    IsView {
        company_id: "co1".to_owned(),
        available: true,
        currency: Some("THB".to_owned()),
        document_currency: Some("THB".to_owned()),
        context_key: Some(ps_ctx()),
        unavailable_reason: None,
        can_prepare: true,
        can_create_warehouse: true,
        can_create_product: true,
        selection: IsSelection {
            warehouse_id: Some("wh-1".to_owned()),
            product_id: Some("prod-1".to_owned()),
            count_date: Some("2026-01-15".to_owned()),
        },
        goods_configured: true,
        variance_account_available: true,
        posting_period_available: true,
        warehouses,
        branches,
        products,
        record: None,
    }
}

fn is_view_record() -> IsView {
    IsView {
        record: Some(is_record()),
        context_key: None,
        can_prepare: false,
        can_create_warehouse: false,
        can_create_product: false,
        ..is_view_ready()
    }
}

fn is_seed_in() -> IsSeedIn {
    IsSeedIn {
        context_key: ps_ctx(),
        warehouse_id: "wh-1".to_owned(),
        product_id: "prod-1".to_owned(),
        count_date: "2026-01-15".to_owned(),
        reason: "Opening stock count".to_owned(),
        counted_quantity: "12.500".to_owned(),
        unit_cost: None,
    }
}

const IS_READY_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":"{CTX}","unavailableReason":null,"canPrepare":true,"canCreateWarehouse":true,"canCreateProduct":true,"selection":{"warehouseId":"wh-1","productId":"prod-1","countDate":"2026-01-15"},"readiness":{"goodsConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"warehouses":[{"id":"wh-1","name":"Main warehouse","branchId":"br-1"}],"branches":[{"id":"br-1","name":"Bangkok"}],"products":[{"id":"prod-1","sku":"SKU-1","name":"Widget","unit":"each","trackingMode":"none"}],"record":null}}"##;

const IS_RECORD_BODY: &str = r##"{"data":{"companyId":"co1","available":true,"currency":"THB","documentCurrency":"THB","contextKey":null,"unavailableReason":null,"canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"goodsConfigured":true,"varianceAccountAvailable":true,"postingPeriodAvailable":true},"warehouses":[],"branches":[],"products":[],"record":{"sourceKind":"initial-physical-stock-count","id":"cnt-1","number":"CNT-1","status":"draft","version":1,"countDate":"2026-01-15","reason":"Opening stock count","warehouseId":"wh-1","warehouseName":"Main warehouse","productId":"prod-1","sku":"SKU-1","productName":"Widget","unit":"each","trackingMode":"none","countedQuantity":"12.500","countedValue":"125.00","unitCost":"10.00","lots":[{"lotCode":"LOT-1","serialNumber":null,"manufacturedDate":null,"expiryDate":null,"countedQuantity":"12.500","unitCost":"10.00"}],"journalId":null,"canSubmit":true,"canApprove":false,"canPost":false,"canReject":false,"canCancel":true,"decisions":[{"action":"created","reason":null,"actorName":"Nok","createdAt":1768435200000}]}}}"##;

#[test]
fn http_initial_view_request_and_parse() {
    let rec = Rec::new(200, &ps_body(IS_READY_BODY));
    let port = http(rec.clone());
    let view = run(port.initial_view(
        Some("wh-1"),
        Some("prod-1"),
        Some("2026-01-15"),
    ))
    .expect("initial view");
    assert_eq!(view.company_id, "co1");
    assert!(view.available);
    assert!(view.can_prepare);
    assert!(is_can_seed(&view));
    assert_eq!(view.context_key.as_deref(), Some(ps_ctx().as_str()));
    assert_eq!(view.warehouses.len(), 1);
    assert_eq!(view.warehouses[0].name.as_deref(), Some("Main warehouse"));
    assert_eq!(view.products[0].sku.as_deref(), Some("SKU-1"));
    assert_eq!(view.branches[0].name.as_deref(), Some("Bangkok"));
    assert_eq!(is_notice(&view), None);
    assert_eq!(is_warehouse_row(&view.warehouses[0]).title, "Main warehouse");
    assert_eq!(is_product_row(&view.products[0]).id, "prod-1");
    assert_eq!(is_branch_row(&view.branches[0]).title, "Bangkok");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/initial-physical?warehouseId=wh-1&productId=prod-1&countDate=2026-01-15"
    );
}

#[test]
fn http_initial_view_states_and_malformed() {
    let empty = r##"{"data":{"companyId":"co1","available":false,"currency":null,"documentCurrency":null,"contextKey":null,"unavailableReason":"stock-authority-required","canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"goodsConfigured":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":null}}"##;
    let port = http(Rec::new(200, empty));
    let view = run(port.initial_view(None, None, None)).expect("empty view");
    assert!(!view.available);
    assert!(!is_can_seed(&view));
    assert_eq!(
        is_notice(&view).as_deref(),
        Some("Use a current Stock preparer with read authority.")
    );
    let goods = ps_body(
        r##"{"data":{"companyId":"co1","available":true,"currency":null,"documentCurrency":null,"contextKey":null,"unavailableReason":"goods-posting-required","canPrepare":false,"canCreateWarehouse":false,"canCreateProduct":false,"selection":{"warehouseId":null,"productId":null,"countDate":null},"readiness":{"goodsConfigured":false,"varianceAccountAvailable":false,"postingPeriodAvailable":false},"warehouses":[],"branches":[],"products":[],"record":null}}"##,
    );
    let port = http(Rec::new(200, &goods));
    let view = run(port.initial_view(None, None, None)).expect("goods view");
    assert_eq!(
        is_notice(&view).as_deref(),
        Some("Configure Sales Goods posting first, then reload this page.")
    );
    let malformed: Vec<String> = vec![
        ps_body(IS_READY_BODY).replace("\"co1\"", "\"other\""),
        ps_body(IS_READY_BODY).replace(
            &format!("\"contextKey\":\"{}\"", ps_ctx()),
            "\"contextKey\":null",
        ),
        ps_body(IS_READY_BODY).replace(
            "\"unavailableReason\":null",
            "\"unavailableReason\":\"mystery\"",
        ),
        ps_body(IS_READY_BODY).replace(
            "\"name\":\"Main warehouse\"",
            "\"name\":\"Main warehouse\",\"extra\":1",
        ),
        ps_body(IS_READY_BODY).replace(
            "\"warehouses\":[{\"id\":\"wh-1\"",
            "\"warehouses\":[{\"id\":\"wh-1\"",
        )
        .replace(
            "\"trackingMode\":\"none\"}],\"record\"",
            "\"trackingMode\":\"none\"},{\"id\":\"prod-1\",\"sku\":\"SKU-2\",\"name\":\"Again\",\"unit\":\"each\",\"trackingMode\":\"none\"}],\"record\"",
        ),
        ps_body(IS_RECORD_BODY).replace(
            "initial-physical-stock-count",
            "pos-initial-physical-stock-count",
        ),
    ];
    for body in malformed {
        let port = http(Rec::new(200, &body));
        assert!(matches!(
            run(port.initial_view(None, None, None)).expect_err("malformed initial view"),
            SalesError::Unavailable(_)
        ));
    }
}

#[test]
fn http_initial_record_parse_and_not_found() {
    let rec = Rec::new(200, IS_RECORD_BODY);
    let port = http(rec.clone());
    let view = run(port.initial_record("cnt-1"))
        .expect("record view")
        .expect("record present");
    let record = view.record.clone().expect("record");
    assert_eq!(record.id, "cnt-1");
    assert_eq!(record.status, "draft");
    assert_eq!(record.counted_quantity, "12.500");
    assert_eq!(record.lots.len(), 1);
    assert_eq!(record.decisions.len(), 1);
    assert_eq!(is_actions(&record), vec![IsAct::Submit, IsAct::Cancel]);
    assert_eq!(is_record_row(&record).title, "CNT-1");
    assert_eq!(is_lot_rows(&record)[0].title, "LOT-1");
    assert_eq!(is_decision_rows(&record)[0].title, "created");
    assert_eq!(rec.calls()[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/initial-physical/cnt-1");
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"COUNT_NOT_FOUND","message":"Stock count not found in your workspace."}}"#,
    ));
    assert!(run(port.initial_record("cnt-9")).expect("missing record").is_none());
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.initial_record("cnt-9")).expect_err("generic 404"),
        SalesError::NotFound
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"SALES_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.initial_record("cnt-1")).expect_err("403"),
        SalesError::Forbidden
    );
}

fn is_seed_body_for(key: &str) -> String {
    let template = r##"{"data":{"input":{"warehouseId":"wh-1","countDate":"2026-01-15","reason":"Opening stock count","lines":[{"productId":"prod-1","countedQuantity":"12.500","unitCost":null}]},"seed":{"kind":"initial","proof":{"kind":"initial-physical-stock-count","countId":"count-__KEY__","companyId":"co1","warehouseId":"wh-1","branchId":"br-1","productId":"prod-1","countCommandId":"__KEY__","goodsSetupCommandId":"setup-1","goodsSetupRequestHash":"abc123","chartId":"chart-1","inventoryAccountId":"acc-inv","varianceAccountId":"acc-var","currency":"THB"}}}}"##;
    template.replace("__KEY__", key)
}

#[test]
fn http_capture_seed_shape_and_receipt() {
    let key = is_seed_key("abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(201, &is_seed_body_for(&key));
    let port = post_http(rec.clone());
    let receipt = run(port.capture_initial_seed(&is_seed_in(), &key)).expect("seed capture");
    assert_eq!(receipt.count_id, format!("count-{key}"));
    assert_eq!(receipt.company_id, "co1");
    assert_eq!(receipt.warehouse_id, "wh-1");
    assert_eq!(receipt.branch_id, "br-1");
    assert_eq!(receipt.product_id, "prod-1");
    assert_eq!(receipt.currency, "THB");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/initial-physical"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains("\"expectedVersion\":0"));
    assert!(calls[0].0.contains(&format!("\"contextKey\":\"{}\"", ps_ctx())));
    assert!(calls[0].0.contains("\"warehouseId\":\"wh-1\""));
    assert!(calls[0].0.contains("\"countDate\":\"2026-01-15\""));
    assert!(calls[0].0.contains("\"productId\":\"prod-1\""));
    assert!(calls[0].0.contains("\"countedQuantity\":\"12.500\""));
    assert!(calls[0].0.contains("\"unitCost\":null"));
    let mut costed = is_seed_in();
    costed.unit_cost = Some("10.00".to_owned());
    let rec = PostRec::new(201, &is_seed_body_for(&key));
    let port = post_http(rec.clone());
    run(port.capture_initial_seed(&costed, &key)).expect("seed capture with cost");
    assert!(rec.calls()[0].0.contains("\"unitCost\":\"10.00\""));
}

#[test]
fn http_capture_seed_receipt_mismatch() {
    let key = is_seed_key("abcdef0123456789abcdef0123456789");
    let wrong_count = is_seed_body_for(&key).replace(
        &format!("\"countId\":\"count-{key}\""),
        "\"countId\":\"count-other\"",
    );
    let port = post_http(PostRec::new(201, &wrong_count));
    assert!(matches!(
        run(port.capture_initial_seed(&is_seed_in(), &key)).expect_err("wrong count id"),
        SalesError::Unavailable(_)
    ));
    let wrong_kind = is_seed_body_for(&key).replace("\"kind\":\"initial\"", "\"kind\":\"pos\"");
    let port = post_http(PostRec::new(201, &wrong_kind));
    assert!(matches!(
        run(port.capture_initial_seed(&is_seed_in(), &key)).expect_err("wrong seed kind"),
        SalesError::Unavailable(_)
    ));
    let other_company = is_seed_body_for(&key).replace("\"companyId\":\"co1\"", "\"companyId\":\"other\"");
    let port = post_http(PostRec::new(201, &other_company));
    assert!(matches!(
        run(port.capture_initial_seed(&is_seed_in(), &key)).expect_err("wrong company"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn http_transition_initial_shape_and_receipt() {
    let key = is_action_key("cnt-1", IsAct::Submit, 1, "abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"cnt-1","status":"submitted","version":2}}"#,
    );
    let port = post_http(rec.clone());
    let input = IsTransitionIn {
        expected_version: 1,
        reason: None,
    };
    let receipt = run(port.transition_initial("cnt-1", IsAct::Submit, &input, &key))
        .expect("submit receipt");
    assert_eq!(receipt.id, "cnt-1");
    assert_eq!(receipt.status, "submitted");
    assert_eq!(receipt.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/initial-physical/cnt-1/submit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].0.contains("\"expectedVersion\":1"));
    assert!(!calls[0].0.contains("\"reason\""));
    let key2 = is_action_key("cnt-1", IsAct::Approve, 2, "abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"cnt-1","status":"approved","version":3,"journalId":null}}"#,
    );
    let port = post_http(rec.clone());
    let input = IsTransitionIn {
        expected_version: 2,
        reason: Some("Checked against the shelf".to_owned()),
    };
    let receipt = run(port.transition_initial("cnt-1", IsAct::Approve, &input, &key2))
        .expect("approve receipt");
    assert_eq!(receipt.status, "approved");
    assert_eq!(receipt.version, 3);
    assert!(rec.calls()[0].0.contains("\"reason\":\"Checked against the shelf\""));
    let stale = PostRec::new(
        200,
        r#"{"data":{"id":"cnt-1","status":"approved","version":2}}"#,
    );
    let port = post_http(stale);
    let err = run(port.transition_initial("cnt-1", IsAct::Approve, &input, &key2))
        .expect_err("stale version receipt");
    assert!(matches!(err, SalesError::Unavailable(_)));
}

#[test]
fn http_initial_validation_stays_local() {
    let key = is_seed_key("abcdef0123456789abcdef0123456789");
    let rec = PostRec::new(201, &is_seed_body_for(&key));
    let port = post_http(rec.clone());
    let mut bad_ctx = is_seed_in();
    bad_ctx.context_key = "short".to_owned();
    assert!(matches!(
        run(port.capture_initial_seed(&bad_ctx, &key)).expect_err("ctx"),
        SalesError::Invalid(_)
    ));
    let mut bad_date = is_seed_in();
    bad_date.count_date = "2026-02-30".to_owned();
    assert!(matches!(
        run(port.capture_initial_seed(&bad_date, &key)).expect_err("date"),
        SalesError::Invalid(_)
    ));
    let mut short_reason = is_seed_in();
    short_reason.reason = "open".to_owned();
    assert!(matches!(
        run(port.capture_initial_seed(&short_reason, &key)).expect_err("reason"),
        SalesError::Invalid(_)
    ));
    let mut bad_qty = is_seed_in();
    bad_qty.counted_quantity = "1.2345".to_owned();
    assert!(matches!(
        run(port.capture_initial_seed(&bad_qty, &key)).expect_err("qty"),
        SalesError::Invalid(_)
    ));
    let mut bad_cost = is_seed_in();
    bad_cost.unit_cost = Some("1.234".to_owned());
    assert!(matches!(
        run(port.capture_initial_seed(&bad_cost, &key)).expect_err("cost"),
        SalesError::Invalid(_)
    ));
    let mut no_warehouse = is_seed_in();
    no_warehouse.warehouse_id = String::new();
    assert!(matches!(
        run(port.capture_initial_seed(&no_warehouse, &key)).expect_err("warehouse"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(port.capture_initial_seed(&is_seed_in(), "short")).expect_err("key"),
        SalesError::Invalid(_)
    ));
    let stale = IsTransitionIn {
        expected_version: 0,
        reason: None,
    };
    assert!(matches!(
        run(port.transition_initial("cnt-1", IsAct::Submit, &stale, &key)).expect_err("version"),
        SalesError::Invalid(_)
    ));
    let short_reason_in = IsTransitionIn {
        expected_version: 1,
        reason: Some("ab".to_owned()),
    };
    assert!(matches!(
        run(port.transition_initial("cnt-1", IsAct::Approve, &short_reason_in, &key))
            .expect_err("transition reason"),
        SalesError::Invalid(_)
    ));
    let ok_in = IsTransitionIn {
        expected_version: 1,
        reason: None,
    };
    assert!(matches!(
        run(port.transition_initial(" ", IsAct::Submit, &ok_in, &key)).expect_err("id"),
        SalesError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let get_rec = Rec::new(200, &ps_body(IS_READY_BODY));
    let get_port = http(get_rec.clone());
    assert!(matches!(
        run(get_port.initial_view(Some("wh-1"), None, Some("2026-13-01"))).expect_err("view date"),
        SalesError::Invalid(_)
    ));
    assert!(matches!(
        run(get_port.initial_record("a/b")).expect_err("record id"),
        SalesError::Invalid(_)
    ));
    assert!(get_rec.calls().is_empty());
}

#[test]
fn http_initial_commands_forbidden_and_replay() {
    let key = is_seed_key("abcdef0123456789abcdef0123456789");
    let port = post_http(PostRec::new(
        403,
        r#"{"error":{"code":"INVENTORY_PERMISSION_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.capture_initial_seed(&is_seed_in(), &key)).expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    let port = post_http(PostRec::new(
        503,
        r#"{"error":{"code":"INVENTORY_INITIAL_PHYSICAL_READ_UNAVAILABLE","message":"Unavailable"}}"#,
    ));
    let err = run(port.capture_initial_seed(&is_seed_in(), &key)).expect_err("503");
    assert!(held_retry(&err));
    let replay = PostRec::new(
        200,
        r#"{"data":{"id":"cnt-1","status":"submitted","version":2}}"#,
    );
    let port = post_http(replay.clone());
    let input = IsTransitionIn {
        expected_version: 1,
        reason: None,
    };
    let act_key = is_action_key("cnt-1", IsAct::Submit, 1, "abcdef0123456789abcdef0123456789");
    let first = run(port.transition_initial("cnt-1", IsAct::Submit, &input, &act_key))
        .expect("first send");
    let second = run(port.transition_initial("cnt-1", IsAct::Submit, &input, &act_key))
        .expect("replayed send");
    assert_eq!(first, second);
    assert_eq!(replay.calls().len(), 2);
    assert_eq!(replay.calls()[0].0, replay.calls()[1].0);
    let seed_replay = PostRec::new(201, &is_seed_body_for(&key));
    let port = post_http(seed_replay.clone());
    let first = run(port.capture_initial_seed(&is_seed_in(), &key)).expect("seed first send");
    let second = run(port.capture_initial_seed(&is_seed_in(), &key)).expect("seed replayed send");
    assert_eq!(first.count_id, second.count_id);
    assert_eq!(seed_replay.calls().len(), 2);
    assert_eq!(seed_replay.calls()[0].0, seed_replay.calls()[1].0);
}

#[test]
fn is_helpers_format_and_gate() {
    assert_eq!(is_status_text("draft"), "Draft");
    assert_eq!(is_status_text("posted"), "Posted");
    assert_eq!(is_status_text("other"), "other");
    assert_eq!(is_act_text(IsAct::Submit), "Submit count");
    assert_eq!(is_act_text(IsAct::Post), "Post count");
    let mut record = is_record();
    assert_eq!(is_actions(&record), vec![IsAct::Submit, IsAct::Cancel]);
    record.can_submit = false;
    record.can_cancel = false;
    record.can_approve = true;
    record.can_post = true;
    record.can_reject = true;
    assert_eq!(
        is_actions(&record),
        vec![IsAct::Approve, IsAct::Post, IsAct::Reject]
    );
    let mut view = is_view_ready();
    assert!(is_can_seed(&view));
    view.context_key = None;
    assert!(!is_can_seed(&view));
    view.context_key = Some(ps_ctx());
    view.can_prepare = false;
    assert!(!is_can_seed(&view));
    view.unavailable_reason = Some("period-required".to_owned());
    assert_eq!(
        is_notice(&view).as_deref(),
        Some("An open posting period must cover the count date.")
    );
    view.unavailable_reason = Some("prior-stock-history".to_owned());
    assert_eq!(
        is_notice(&view).as_deref(),
        Some("Existing stock cannot be initialized again.")
    );
    assert!(is_seed_key("nonce-1").contains("nonce-1"));
    assert!(is_action_key("cnt-1", IsAct::Post, 3, "nonce-1").contains("post-v3-nonce-1"));
    assert!(is_decimal_ok("12.500", 3));
    assert!(is_decimal_ok("12", 3));
    assert!(!is_decimal_ok("12.5000", 3));
    assert!(!is_decimal_ok("12.50", 1));
    assert!(!is_decimal_ok("-1", 3));
    assert!(!is_decimal_ok("", 3));
    assert!(!is_decimal_ok("1234567890123", 3));
}

#[test]
fn is_form_and_transition_input_validate() {
    let ctx = ps_ctx();
    let input = is_form_input(
        Some(&ctx),
        " wh-1 ",
        "prod-1",
        "2026-01-15",
        "Opening stock count",
        "12.500",
        "",
    )
    .expect("seed form");
    assert_eq!(input.warehouse_id, "wh-1");
    assert_eq!(input.unit_cost, None);
    let costed = is_form_input(
        Some(&ctx),
        "wh-1",
        "prod-1",
        "2026-01-15",
        "Opening stock count",
        "12.500",
        "10.00",
    )
    .expect("seed form with cost");
    assert_eq!(costed.unit_cost.as_deref(), Some("10.00"));
    assert!(is_form_input(None, "wh-1", "prod-1", "2026-01-15", "Opening stock count", "1", "").is_err());
    assert!(is_form_input(Some(&ctx), "", "prod-1", "2026-01-15", "Opening stock count", "1", "").is_err());
    assert!(is_form_input(Some(&ctx), "wh-1", "prod-1", "2026-02-30", "Opening stock count", "1", "").is_err());
    assert!(is_form_input(Some(&ctx), "wh-1", "prod-1", "2026-01-15", "open", "1", "").is_err());
    assert!(is_form_input(Some(&ctx), "wh-1", "prod-1", "2026-01-15", "Opening stock count", "1.2345", "").is_err());
    assert!(is_form_input(Some(&ctx), "wh-1", "prod-1", "2026-01-15", "Opening stock count", "1", "1.234").is_err());
    assert_eq!(
        is_selection_input("wh-1", "prod-1", "2026-01-15").expect("selection"),
        (
            "wh-1".to_owned(),
            "prod-1".to_owned(),
            "2026-01-15".to_owned()
        )
    );
    assert!(is_selection_input("wh-1", "prod-1", "15-01-2026").is_err());
    let submit = is_transition_input(IsAct::Submit, 1, "").expect("submit without reason");
    assert_eq!(submit.reason, None);
    assert!(is_transition_input(IsAct::Approve, 1, "").is_err());
    assert!(is_transition_input(IsAct::Approve, 0, "checked").is_err());
    assert!(is_transition_input(IsAct::Approve, 1, "ab").is_err());
    let approve = is_transition_input(IsAct::Approve, 2, " Checked ")
        .expect("approve with reason");
    assert_eq!(approve.reason.as_deref(), Some("Checked"));
}

#[test]
fn mock_has_no_initial_stock() {
    let mock = Mock::sample();
    let key = is_seed_key("abcdef0123456789abcdef0123456789");
    assert!(matches!(
        run(mock.initial_view(None, None, None)).expect_err("initial view"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.initial_record("cnt-1")).expect_err("initial record"),
        SalesError::Unavailable(_)
    ));
    assert!(matches!(
        run(mock.capture_initial_seed(&is_seed_in(), &key)).expect_err("seed capture"),
        SalesError::Unavailable(_)
    ));
    let input = IsTransitionIn {
        expected_version: 1,
        reason: None,
    };
    assert!(matches!(
        run(mock.transition_initial("cnt-1", IsAct::Submit, &input, &key))
            .expect_err("transition"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn rendered_initial_settings_choices_gate_seed() {
    let mut mock = Mock::sample();
    let mut choices_view = is_view_ready();
    choices_view.can_prepare = false;
    choices_view.context_key = None;
    choices_view.unavailable_reason = Some("selection-required".to_owned());
    mock.is_view = Some(choices_view);
    let text = dom_for(initial_settings_root, mock, "");
    assert!(text.contains("Main warehouse"), "settings text:\n{text}");
    assert!(text.contains("Widget"), "settings text:\n{text}");
    assert!(text.contains("Load selection"), "settings text:\n{text}");
    assert!(
        !text.contains("Capture initial count"),
        "settings text:\n{text}"
    );
    let mut mock = Mock::sample();
    mock.is_view = Some(is_view_ready());
    let text = dom_for(initial_settings_root, mock, "");
    assert!(
        text.contains("Capture initial count"),
        "settings text:\n{text}"
    );
    let mut mock = Mock::sample();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(initial_settings_root, mock, "");
    assert!(
        !text.contains("Capture initial count"),
        "settings text:\n{text}"
    );
    assert!(
        !text.contains("Main warehouse"),
        "settings text:\n{text}"
    );
}

#[test]
fn rendered_initial_record_actions_follow_flags() {
    let mut mock = Mock::sample();
    mock.is_view = Some(is_view_record());
    let text = dom_for(initial_record_root, mock, "cnt-1");
    assert!(text.contains("CNT-1"), "record text:\n{text}");
    assert!(text.contains("Submit count"), "record text:\n{text}");
    assert!(text.contains("Cancel count"), "record text:\n{text}");
    assert!(!text.contains("Approve count"), "record text:\n{text}");
    let mut record = is_record();
    record.can_submit = false;
    record.can_cancel = false;
    let mut mock = Mock::sample();
    mock.is_view = Some(IsView {
        record: Some(record),
        ..is_view_record()
    });
    let text = dom_for(initial_record_root, mock, "cnt-1");
    assert!(text.contains("CNT-1"), "record text:\n{text}");
    assert!(!text.contains("Submit count"), "record text:\n{text}");
    assert!(!text.contains("Cancel count"), "record text:\n{text}");
}

#[test]
fn http_cancel_confirmed_shape_and_receipt() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"o1","state":"cancelled","version":4,"salesId":null},"context":{}}"#,
        &order_readback("cancelled", 4),
    );
    let port = http_post(rec.clone());
    let receipt = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect("cancel confirmed");
    assert_eq!(receipt.id, "o1");
    assert_eq!(receipt.state, "cancelled");
    assert_eq!(receipt.version, 4);
    assert_eq!(receipt.sales_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert!(
        calls[1].1.ends_with("/commerce/orders/o1"),
        "cancel readback calls: {calls:?}"
    );
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/sales/orders/o1/cancel"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-cancel-confirmed-1")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert_eq!(body, "{\"expectedVersion\":3}");
}

#[test]
fn http_cancel_confirmed_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    assert_eq!(
        run(port.cancel_confirmed_order("", 1, "sales-cancel-confirmed-1"))
            .expect_err("empty id"),
        SalesError::Invalid("sales order id is required".to_owned())
    );
    assert_eq!(
        run(port.cancel_confirmed_order("a/b", 1, "sales-cancel-confirmed-1"))
            .expect_err("bad id"),
        SalesError::Invalid("invalid sales order id".to_owned())
    );
    assert_eq!(
        run(port.cancel_confirmed_order("o1", 0, "sales-cancel-confirmed-1"))
            .expect_err("zero version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.cancel_confirmed_order("o1", 9_007_199_254_740_992, "sales-cancel-confirmed-1"))
            .expect_err("oversized version"),
        SalesError::Invalid("expected version is required".to_owned())
    );
    assert_eq!(
        run(port.cancel_confirmed_order("o1", 1, "short")).expect_err("short key"),
        SalesError::Invalid("idempotency key is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cancel_confirmed_forbidden_and_unknown_lock() {
    let port = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"INDEPENDENT_CANCELLER_REQUIRED","message":"A different manager must cancel an approved document."}}"#,
    ));
    let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect_err("403");
    assert_eq!(err, SalesError::Forbidden);
    assert!(!held_retry(&err));
    assert!(error_line(&err).contains("permission"));
    let port = http_post(PostRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"The record changed. Refresh and review again."}}"#,
    ));
    let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect_err("409");
    assert!(matches!(err, SalesError::Conflict(_)));
    assert!(!held_retry(&err));
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"o9","state":"cancelled","version":4,"salesId":null},"context":{}}"#,
    ));
    let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect_err("receipt mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("cancellation receipt id mismatch".to_owned())
    );
    assert!(held_retry(&err));
    let port = http(Rec::new(200, "{}"));
    let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect_err("transport down");
    assert!(matches!(err, SalesError::Unavailable(_)));
    assert!(held_retry(&err));
}

#[test]
fn http_cancel_confirmed_receipts_fail_closed() {
    for body in [
        r#"{"data":{"id":"o1","state":"confirmed","version":4,"salesId":null},"context":{}}"#,
        r#"{"data":{"id":"o1","state":"cancelled","version":4,"salesId":"o9"},"context":{}}"#,
        r#"{"data":{"id":"o1","state":"cancelled","version":4,"salesId":null,"extra":1},"context":{}}"#,
        r#"{"data":{"id":"o1","state":"cancelled","version":4},"context":{}}"#,
    ] {
        let port = http_post(PostRec::new(200, body));
        let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
            .expect_err("malformed receipt");
        assert_eq!(
            err,
            SalesError::Unavailable("malformed cancellation receipt".to_owned())
        );
        assert!(held_retry(&err));
    }
    let port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"o1","state":"cancelled","version":5,"salesId":null},"context":{}}"#,
    ));
    let err = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect_err("version mismatch");
    assert_eq!(
        err,
        SalesError::Unavailable("cancellation receipt version mismatch".to_owned())
    );
}

#[test]
fn http_cancel_confirmed_replay_same_key_same_body() {
    let rec = PostRec::with_readback(
        r#"{"data":{"id":"o1","state":"cancelled","version":4,"salesId":null},"context":{}}"#,
        &order_readback("cancelled", 4),
    );
    let port = http_post(rec.clone());
    let first = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect("first cancel");
    let second = run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
        .expect("replay cancel");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0].0, calls[2].0);
    assert_eq!(calls[0].1, calls[2].1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), header(&calls[2].2, "idempotency-key"));
}

#[test]
fn http_cancel_confirmed_readback_failure_is_unknown_outcome() {
    let ack = r#"{"data":{"id":"o1","state":"cancelled","version":4,"salesId":null},"context":{}}"#;
    let assert_unknown = |err: SalesError| {
        assert!(
            matches!(&err, SalesError::Unavailable(message)
                if message.contains("readback outcome unknown")
                    && message.contains("same idempotency key")),
            "{err:?}"
        );
        assert!(held_retry(&err));
    };
    let rec = PostRec::new(200, ack);
    let port = http_post(rec.clone());
    assert_unknown(
        run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
            .expect_err("failed readback must fail"),
    );
    assert_eq!(
        rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
        1
    );
    for readback in [order_readback("confirmed", 4), order_readback("cancelled", 3)] {
        let rec = PostRec::with_readback(ack, &readback);
        let port = http_post(rec.clone());
        assert_unknown(
            run(port.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
                .expect_err("mismatched readback must fail"),
        );
        assert_eq!(
            rec.calls().iter().filter(|call| call.0.starts_with("POST ")).count(),
            1
        );
    }
}

#[test]
fn cx_helpers_gate_and_key() {
    let order = rich_mock().order_detail.clone().expect("order detail");
    assert!(cx_can_cancel("sales", &order));
    assert!(!cx_can_cancel("quote", &order));
    let mut draft = order.clone();
    draft.doc.state = "draft".to_owned();
    assert!(!cx_can_cancel("sales", &draft));
    let mut cancelled = order.clone();
    cancelled.doc.state = "cancelled".to_owned();
    assert!(!cx_can_cancel("sales", &cancelled));
    assert!(!next_actions("sales", "confirmed").contains(&Action::Cancel));
    assert!(next_actions("quote", "confirmed").contains(&Action::Cancel));
    let key = cx_key("o1", 3, "abcdef0123456789abcdef0123456789");
    assert!(key.starts_with("sales-cancel-o1-"), "key: {key}");
    assert!(key.contains("v3-"), "key: {key}");
    assert!(key.len() >= 8);
}

#[test]
fn mock_has_no_confirmed_cancel() {
    let mock = Mock::sample();
    assert!(matches!(
        run(mock.cancel_confirmed_order("o1", 3, "sales-cancel-confirmed-1"))
            .expect_err("cancel"),
        SalesError::Unavailable(_)
    ));
}

#[test]
fn rendered_order_record_shows_confirmed_cancel() {
    let text = dom_for(order_record_root, rich_mock(), "o1");
    assert!(text.contains("Cancel confirmed order"), "order text:\n{text}");
    assert!(text.contains("Cancel sales order"), "order text:\n{text}");
    assert!(text.contains("no fulfilments"), "order text:\n{text}");
}

#[test]
fn rendered_records_hide_confirmed_cancel() {
    let mut mock = rich_mock();
    mock.quote_detail
        .as_mut()
        .expect("quote detail")
        .doc
        .state = "confirmed".to_owned();
    let text = dom_for(quote_record_root, mock, "q1");
    assert!(!text.contains("Cancel confirmed order"), "quote text:\n{text}");
    assert!(text.contains("Cancel quotation"), "quote text:\n{text}");
    let mut mock = rich_mock();
    mock.order_detail
        .as_mut()
        .expect("order detail")
        .doc
        .state = "draft".to_owned();
    let text = dom_for(order_record_root, mock, "o1");
    assert!(!text.contains("Cancel confirmed order"), "order text:\n{text}");
}

#[test]
fn http_initial_record_rejects_foreign_record() {
    let rec = Rec::new(200, IS_RECORD_BODY);
    let port = http(rec.clone());
    assert!(run(port.initial_record("cnt-9"))
        .expect("foreign record")
        .is_none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stock-counts/initial-physical/cnt-9"
    );
    let port = http(Rec::new(200, &ps_body(IS_READY_BODY)));
    assert!(run(port.initial_record("cnt-1"))
        .expect("recordless view")
        .is_none());
}

#[test]
fn http_order_notes_id_validation_stays_local() {
    let rec = Rec::new(200, NOTES_VIEW);
    let port = http(rec.clone());
    assert_eq!(
        run(port.order_notes("")).expect_err("empty order id"),
        SalesError::Invalid("order id is required".to_owned())
    );
    for bad in ["a/b", "a b", "..", "a\\b"] {
        assert_eq!(
            run(port.order_notes(bad)).expect_err("invalid order id"),
            SalesError::Invalid("invalid order id".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
}

#[test]
fn rendered_document_notes_foreign_order_shows_no_notes() {
    let text = dom_for(notes_root, rich_mock(), "gone");
    assert!(
        text.contains("That record was not found."),
        "foreign notes text:\n{text}"
    );
    assert!(
        !text.contains("Called Northstar about delivery"),
        "foreign notes text:\n{text}"
    );
    assert!(!text.contains("Save internal note"), "foreign notes text:\n{text}");
}

#[test]
fn rendered_initial_record_foreign_id_is_not_found() {
    let mut mock = Mock::sample();
    mock.is_view = Some(is_view_record());
    let text = dom_for(initial_record_root, mock, "cnt-9");
    assert!(
        text.contains("It may belong to another workspace"),
        "foreign record text:\n{text}"
    );
    assert!(!text.contains("CNT-1"), "foreign record text:\n{text}");
    assert!(!text.contains("Submit count"), "foreign record text:\n{text}");
}

#[test]
fn same_selection_restores_only_matching_record() {
    assert!(same_selection("o1", &Some("o1".to_owned())));
    assert!(!same_selection("o1", &Some("o9".to_owned())));
    assert!(!same_selection("o1", &None));
    assert!(!same_selection("", &Some("o1".to_owned())));
}

fn warehouse_in() -> IsWarehouseIn {
    IsWarehouseIn {
        code: "WH1".to_owned(),
        name: "Main Warehouse".to_owned(),
        branch_id: "branch-1".to_owned(),
    }
}

fn product_in() -> IsProductIn {
    IsProductIn {
        sku: "AB-1".to_owned(),
        name: "Widget".to_owned(),
        unit: "each".to_owned(),
        tracking_mode: "lot".to_owned(),
        price_minor: 1250,
        tax_bps: 700,
    }
}

fn header_count(headers: &[(String, String)], name: &str) -> usize {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .count()
}

#[test]
fn http_initial_warehouse_create_scoped_post_and_receipt_identity() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":1},"context":{}}"#,
    );
    let port = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ("x-erpx-context-module".to_owned(), "stale-module".to_owned()),
            ("X-ERPX-CONTEXT-DESTINATION".to_owned(), "stale-dest".to_owned()),
            ("x-erpx-context-proof".to_owned(), "stale-proof".to_owned()),
            ("x-erpx-context-role".to_owned(), "stale-role".to_owned()),
            ("x-erpx-context-roles".to_owned(), "stale-roles".to_owned()),
            ("x-erpx-context-record".to_owned(), "stale-record".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("idempotency-key".to_owned(), "stale-key".to_owned()),
            ("content-type".to_owned(), "text/plain".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-1");
    let receipt = run(
        port.create_initial_warehouse(&warehouse_in(), "sales-initial-warehouse-nonce1"),
    )
    .expect("create warehouse");
    assert_eq!(receipt.id, "warehouses-sales-initial-warehouse-nonce1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/warehouses"
    );
    for name in [
        "x-erpx-context-module",
        "x-erpx-context-destination",
        "x-erpx-context-proof",
        "x-erpx-context-role",
        "x-erpx-context-roles",
        "x-erpx-context-record",
    ] {
        assert_eq!(header_count(&calls[0].2, name), 0, "{name}");
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-1"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-initial-warehouse-nonce1")
    );
    assert_eq!(header_count(&calls[0].2, "idempotency-key"), 1);
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header_count(&calls[0].2, "content-type"), 1);
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"code\":\"WH1\""), "{body}");
    assert!(body.contains("\"name\":\"Main Warehouse\""), "{body}");
    assert!(body.contains("\"branchId\":\"branch-1\""), "{body}");
    assert!(body.contains("\"status\":\"active\""), "{body}");
    for body in [
        r#"{"data":{"id":"warehouses-other","version":1},"context":{}}"#,
        r##"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":2},"context":{}}"##,
        r##"{"data":{"id":"warehouses-sales-initial-warehouse-nonce1","version":1,"extra":true},"context":{}}"##,
    ] {
        let rec = PostRec::new(200, body);
        let port = http_post(rec);
        assert!(matches!(
            run(port.create_initial_warehouse(
                &warehouse_in(),
                "sales-initial-warehouse-nonce1"
            )),
            Err(SalesError::Unavailable(_))
        ));
    }
}

#[test]
fn http_stale_record_never_leaks_but_return_lines_scope_is_fresh() {
    const LINES: &str = r##"{"data":[{"id":"fline-1","fulfillment_id":"ful-1","order_line_id":"oline-1","quantity_milli":2000,"value_minor":2550,"subtotal_minor":2400,"tax_minor":150,"product_id":"prod-1","item_type":"stock","description":"Widget","sku":"SKU-1","returned_milli":500}]}"##;
    const PAGE: &str =
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#;
    fn window_a(rec: Rec) -> HttpSalesPort<Rec> {
        HttpSalesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                ("authorization".to_owned(), "Bearer token-a".to_owned()),
                ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
                ("x-erpx-context-record".to_owned(), "stale-record".to_owned()),
                ("X-ERPX-CONTEXT-RECORD".to_owned(), "stale-record-2".to_owned()),
                ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ],
            rec,
        )
        .with_context(ctx())
        .with_context_user("user-a")
    }
    let rec = Rec::new(200, PAGE);
    let port = window_a(rec.clone());
    run(port.list_orders(None)).expect("ordinary page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-record"), 0);
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer token-a"));
    assert_eq!(header_count(&calls[0].2, "authorization"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-a"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
    for (_, value) in &calls[0].2 {
        assert!(!value.starts_with("stale-"), "stale value {value}");
    }
    let rec = Rec::new(200, LINES);
    let port = window_a(rec.clone());
    let lines = run(port.return_lines("order-1")).expect("return lines");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].id, "fline-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/return-lines"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-record"), Some("order-1"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-record"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer token-a"));
    assert_eq!(header_count(&calls[0].2, "authorization"), 1);
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-a"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
    for (_, value) in &calls[0].2 {
        assert!(!value.starts_with("stale-"), "stale value {value}");
        assert!(
            !["order-2", "Bearer token-b", "user-b", "co2", "asg2", "chi"]
                .contains(&value.as_str()),
            "other window value {value}"
        );
    }
    let rec_b = Rec::new(200, LINES);
    let port_b = HttpSalesPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![
            ("host".to_owned(), "northstar.jesadakorn.com".to_owned()),
            ("authorization".to_owned(), "Bearer token-b".to_owned()),
            ("x-erpx-context-company".to_owned(), "co1".to_owned()),
            ("x-erpx-context-record".to_owned(), "stale-record-b".to_owned()),
            ("x-erpx-context-user".to_owned(), "user-a".to_owned()),
        ],
        rec_b.clone(),
    )
    .with_context(
        Context::new(
            "co2",
            "asg2",
            9,
            4,
            Some("chi".to_owned()),
            Some("sales".to_owned()),
        )
        .expect("window b context"),
    )
    .with_context_user("user-b");
    let lines = run(port_b.return_lines("order-2")).expect("window b return lines");
    assert_eq!(lines.len(), 1);
    let calls = rec_b.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/commerce/return-lines"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-record"), Some("order-2"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-record"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-company"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg2"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("chi"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("user-b"));
    assert_eq!(header_count(&calls[0].2, "x-erpx-context-user"), 1);
    assert_eq!(header(&calls[0].2, "authorization"), Some("Bearer token-b"));
    assert_eq!(header_count(&calls[0].2, "authorization"), 1);
    assert_eq!(
        header(&calls[0].2, "host"),
        Some("northstar.jesadakorn.com")
    );
    for (_, value) in &calls[0].2 {
        assert!(!value.starts_with("stale-"), "stale value {value}");
        assert!(
            !["order-1", "Bearer token-a", "user-a", "co1", "asg1", "bkk"]
                .contains(&value.as_str()),
            "other window value {value}"
        );
    }
}

#[test]
fn http_initial_product_create_scoped_post_and_receipt_identity() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"products-sales-initial-product-nonce1","version":1},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let receipt = run(
        port.create_initial_product(&product_in(), "sales-initial-product-nonce1"),
    )
    .expect("create product");
    assert_eq!(receipt.id, "products-sales-initial-product-nonce1");
    assert_eq!(receipt.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/commerce/products"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("sales-initial-product-nonce1")
    );
    assert_eq!(header_count(&calls[0].2, "idempotency-key"), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body = calls[0].0.strip_prefix("POST ").expect("post body");
    assert!(body.contains("\"itemType\":\"stock\""), "{body}");
    assert!(body.contains("\"sku\":\"AB-1\""), "{body}");
    assert!(body.contains("\"trackingMode\":\"lot\""), "{body}");
    assert!(body.contains("\"price\":\"12.50\""), "{body}");
    assert!(body.contains("\"taxBps\":700"), "{body}");
    assert!(body.contains("\"status\":\"active\""), "{body}");
    let denied = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    );
    let port = http_post(denied);
    assert!(matches!(
        run(port.create_initial_product(&product_in(), "sales-initial-product-nonce1")),
        Err(SalesError::Forbidden)
    ));
}

#[test]
fn http_initial_master_validation_stays_local() {
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    let mut bad = warehouse_in();
    bad.code = "W".to_owned();
    assert!(matches!(
        run(port.create_initial_warehouse(&bad, "sales-initial-warehouse-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = warehouse_in();
    bad.branch_id = String::new();
    assert!(matches!(
        run(port.create_initial_warehouse(&bad, "sales-initial-warehouse-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = product_in();
    bad.sku = "A".to_owned();
    assert!(matches!(
        run(port.create_initial_product(&bad, "sales-initial-product-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = product_in();
    bad.unit = String::new();
    assert!(matches!(
        run(port.create_initial_product(&bad, "sales-initial-product-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = product_in();
    bad.tracking_mode = "batch".to_owned();
    assert!(matches!(
        run(port.create_initial_product(&bad, "sales-initial-product-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = product_in();
    bad.price_minor = -1;
    assert!(matches!(
        run(port.create_initial_product(&bad, "sales-initial-product-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    let mut bad = product_in();
    bad.tax_bps = 10001;
    assert!(matches!(
        run(port.create_initial_product(&bad, "sales-initial-product-nonce1")),
        Err(SalesError::Invalid(_))
    ));
    assert!(matches!(
        run(port.create_initial_product(&product_in(), "short")),
        Err(SalesError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

fn ec_listing() -> EcListing {
    EcListing {
        id: "lst-1".to_owned(),
        company_id: "co1".to_owned(),
        channel_id: "chan-1".to_owned(),
        product_id: "prod-1".to_owned(),
        title: "Tea".to_owned(),
        currency: "THB".to_owned(),
        price_minor: 2500,
        status: "published".to_owned(),
        product_name: "Green Tea".to_owned(),
        channel_name: "Web".to_owned(),
        version: 3,
    }
}

#[test]
fn rendered_ecommerce_listing_shows_scoped_record() {
    let mut mock = Mock::sample();
    mock.ec_listing = Some(ec_listing());
    let text = dom_for(ecommerce_listing_record_root, mock, "lst-1");
    assert!(text.contains("Tea"), "listing text:\n{text}");
    assert!(text.contains("published · Web"), "listing text:\n{text}");
    assert!(text.contains("25.00 THB"), "listing text:\n{text}");
    assert!(
        !text.contains("It may belong to another workspace"),
        "listing text:\n{text}"
    );
}

#[test]
fn rendered_ecommerce_listing_wrong_id_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_listing();
    stale.id = "lst-9".to_owned();
    stale.title = "Foreign tea".to_owned();
    stale.price_minor = 9900;
    mock.ec_listing = Some(stale);
    let text = dom_for(ecommerce_listing_record_root, mock, "lst-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "wrong-id listing text:\n{text}"
    );
    assert!(!text.contains("Foreign tea"), "wrong-id listing text:\n{text}");
    assert!(!text.contains("99.00 THB"), "wrong-id listing text:\n{text}");
}

#[test]
fn rendered_ecommerce_listing_unscoped_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_listing();
    stale.company_id = String::new();
    stale.title = "Foreign tea".to_owned();
    stale.price_minor = 9900;
    mock.ec_listing = Some(stale);
    let text = dom_for(ecommerce_listing_record_root, mock, "lst-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "unscoped listing text:\n{text}"
    );
    assert!(!text.contains("Foreign tea"), "unscoped listing text:\n{text}");
    assert!(!text.contains("99.00 THB"), "unscoped listing text:\n{text}");
}

#[test]
fn rendered_ecommerce_listing_forbidden_hides_record() {
    let mut mock = Mock::sample();
    mock.ec_listing = Some(ec_listing());
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(ecommerce_listing_record_root, mock, "lst-1");
    assert!(text.contains("No permission"), "forbidden listing text:\n{text}");
    assert!(!text.contains("Tea"), "forbidden listing text:\n{text}");
    assert!(!text.contains("25.00 THB"), "forbidden listing text:\n{text}");
}

fn ec_cart() -> EcCart {
    EcCart {
        id: "cart-1".to_owned(),
        company_id: "co1".to_owned(),
        branch_id: "bkk".to_owned(),
        department_id: None,
        channel_id: "chan-1".to_owned(),
        party_id: "party-1".to_owned(),
        warehouse_id: "wh-1".to_owned(),
        currency: "THB".to_owned(),
        status: "open".to_owned(),
        version: 1,
        lines: vec![EcLine {
            id: "line-1".to_owned(),
            listing_id: "lst-1".to_owned(),
            listing_version: 1,
            product_id: "prod-1".to_owned(),
            quantity_milli: 2000,
            price_minor: 2500,
            ordinal: 1,
        }],
    }
}

#[test]
fn rendered_ecommerce_cart_shows_scoped_record() {
    let mut mock = Mock::sample();
    mock.ec_cart = Some(ec_cart());
    let text = dom_for(ecommerce_cart_record_root, mock, "cart-1");
    assert!(text.contains("cart-1"), "cart text:\n{text}");
    assert!(text.contains("open · THB"), "cart text:\n{text}");
    assert!(text.contains("50.00 THB"), "cart text:\n{text}");
    assert!(
        !text.contains("It may belong to another workspace"),
        "cart text:\n{text}"
    );
}

#[test]
fn rendered_ecommerce_cart_wrong_id_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_cart();
    stale.id = "cart-9".to_owned();
    stale.status = "abandoned".to_owned();
    stale.lines[0].price_minor = 9900;
    mock.ec_cart = Some(stale);
    let text = dom_for(ecommerce_cart_record_root, mock, "cart-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "wrong-id cart text:\n{text}"
    );
    assert!(!text.contains("cart-9"), "wrong-id cart text:\n{text}");
    assert!(!text.contains("198.00 THB"), "wrong-id cart text:\n{text}");
}

#[test]
fn rendered_ecommerce_cart_unscoped_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_cart();
    stale.company_id = String::new();
    stale.lines[0].price_minor = 9900;
    mock.ec_cart = Some(stale);
    let text = dom_for(ecommerce_cart_record_root, mock, "cart-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "unscoped cart text:\n{text}"
    );
    assert!(!text.contains("cart-1"), "unscoped cart text:\n{text}");
    assert!(!text.contains("198.00 THB"), "unscoped cart text:\n{text}");
}

#[test]
fn rendered_ecommerce_cart_forbidden_hides_record() {
    let mut mock = Mock::sample();
    mock.ec_cart = Some(ec_cart());
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(ecommerce_cart_record_root, mock, "cart-1");
    assert!(text.contains("No permission"), "forbidden cart text:\n{text}");
    assert!(!text.contains("cart-1"), "forbidden cart text:\n{text}");
    assert!(!text.contains("50.00 THB"), "forbidden cart text:\n{text}");
}

fn ec_channel() -> EcChannel {
    EcChannel {
        id: "chan-1".to_owned(),
        company_id: "co1".to_owned(),
        name: "Web shop".to_owned(),
        channel_type: "web".to_owned(),
        configuration_json: "{}".to_owned(),
        status: "active".to_owned(),
        created_by: "user-1".to_owned(),
        reviewed_by: None,
        version: 2,
        created_at: 10,
        updated_at: 20,
    }
}

#[test]
fn rendered_ecommerce_channel_shows_scoped_record() {
    let mut mock = Mock::sample();
    mock.ec_channel = Some(ec_channel());
    let text = dom_for(ecommerce_channel_record_root, mock, "chan-1");
    assert!(text.contains("Web shop"), "channel text:\n{text}");
    assert!(text.contains("active · web"), "channel text:\n{text}");
    assert!(text.contains("Active"), "channel text:\n{text}");
    assert!(
        !text.contains("It may belong to another workspace"),
        "channel text:\n{text}"
    );
}

#[test]
fn rendered_ecommerce_channel_wrong_id_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_channel();
    stale.id = "chan-9".to_owned();
    stale.name = "Foreign shop".to_owned();
    mock.ec_channel = Some(stale);
    let text = dom_for(ecommerce_channel_record_root, mock, "chan-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "wrong-id channel text:\n{text}"
    );
    assert!(!text.contains("Foreign shop"), "wrong-id channel text:\n{text}");
    assert!(!text.contains("chan-9"), "wrong-id channel text:\n{text}");
}

#[test]
fn rendered_ecommerce_channel_unscoped_hides_record() {
    let mut mock = Mock::sample();
    let mut stale = ec_channel();
    stale.company_id = String::new();
    stale.name = "Foreign shop".to_owned();
    mock.ec_channel = Some(stale);
    let text = dom_for(ecommerce_channel_record_root, mock, "chan-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "unscoped channel text:\n{text}"
    );
    assert!(!text.contains("Foreign shop"), "unscoped channel text:\n{text}");
}

#[test]
fn rendered_ecommerce_channel_forbidden_hides_record() {
    let mut mock = Mock::sample();
    mock.ec_channel = Some(ec_channel());
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(ecommerce_channel_record_root, mock, "chan-1");
    assert!(text.contains("No permission"), "forbidden channel text:\n{text}");
    assert!(!text.contains("Web shop"), "forbidden channel text:\n{text}");
}

#[test]
fn rendered_ecommerce_channel_missing_invalid_failure_and_navigation_fallbacks() {
    let text = dom_for(ecommerce_channel_record_root, Mock::sample(), "chan-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "missing channel text:\n{text}"
    );
    assert!(!text.contains("Web shop"), "missing channel text:\n{text}");
    for bad_id in ["", "chan/1"] {
        let mut mock = Mock::sample();
        mock.ec_channel = Some(ec_channel());
        let text = dom_for(ecommerce_channel_record_root, mock, bad_id);
        assert!(
            text.contains("It may belong to another workspace"),
            "invalid channel {bad_id:?} text:\n{text}"
        );
        assert!(!text.contains("Web shop"), "invalid channel {bad_id:?} text:\n{text}");
    }
    let mut mock = Mock::sample();
    mock.ec_channel = Some(ec_channel());
    mock.fail = Some(SalesError::Unavailable(
        "channel source unavailable".to_owned(),
    ));
    let text = dom_for(ecommerce_channel_record_root, mock, "chan-1");
    assert!(
        text.contains("channel source unavailable"),
        "failed channel text:\n{text}"
    );
    assert!(!text.contains("Web shop"), "failed channel text:\n{text}");
    let mut mock = Mock::sample();
    mock.ec_channel = Some(ec_channel());
    let (mut dom, id_slot, _, before) =
        start_nav(channel_nav_root, Arc::new(mock), "chan-1", "");
    assert!(before.contains("Web shop"), "channel nav before text:\n{before}");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("It may belong to another workspace"),
        "channel nav after text:\n{after}"
    );
    assert!(!after.contains("Web shop"), "channel nav after text:\n{after}");
}

fn mc_view(marketing: bool) -> RepView {
    RepView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: None,
        property_id: None,
        campaign_id: Some("camp-1".to_owned()),
        owner_id: None,
        access: RepAccess {
            crm: true,
            marketing,
            hotel: false,
            sales_revenue: true,
            hotel_revenue: false,
            costs: false,
            revision: "rev-1".to_owned(),
        },
        metrics: Vec::new(),
        definitions: Vec::new(),
        transitions: Vec::new(),
        loss_reasons: Vec::new(),
        outcomes: vec![
            RepOutcome {
                lead_id: "lead-mc-1".to_owned(),
                source: "form".to_owned(),
                source_id: "cand-mc-1".to_owned(),
                state: "won".to_owned(),
                available: true,
            },
            RepOutcome {
                lead_id: "lead-mc-2".to_owned(),
                source: "ad".to_owned(),
                source_id: "cand-mc-2".to_owned(),
                state: "open".to_owned(),
                available: false,
            },
        ],
        branches: Vec::new(),
        properties: Vec::new(),
        campaigns: vec![RepOption {
            id: "camp-1".to_owned(),
            name: "Spring launch".to_owned(),
        }],
        owners: Vec::new(),
    }
}

#[derive(Clone)]
struct McRoot {
    port: Arc<dyn SalesPort>,
    slug: String,
    id: String,
    source: String,
    section: String,
}

fn mc_root(root: McRoot) -> Element {
    SalesCampaignSourcesRecord(root.port, root.slug, root.id, root.source, root.section)
}

fn dom_mc(view: RepView, fail: Option<SalesError>, id: &str) -> String {
    let mut mock = Mock::sample();
    mock.report_view = Some(view);
    mock.fail = fail;
    let root = McRoot {
        port: Arc::new(mock),
        slug: "acme".to_owned(),
        id: id.to_owned(),
        source: "form".to_owned(),
        section: "overview".to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(mc_root, root);
    rendered_text(&mut dom)
}

#[test]
fn rendered_campaign_sources_scope_change_and_failed_reload_hide_stale_record() {
    let text = dom_mc(mc_view(true), None, "camp-1");
    assert!(text.contains("Spring launch"), "campaign text:\n{text}");
    assert!(text.contains("lead-mc-1"), "campaign text:\n{text}");
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "campaign text:\n{text}"
    );
    for (label, text) in [
        ("revoked", dom_mc(mc_view(false), None, "camp-1")),
        ("foreign", dom_mc(mc_view(true), None, "camp-foreign")),
    ] {
        assert!(
            text.contains("Campaign sources unavailable"),
            "{label} campaign text:\n{text}"
        );
        assert!(
            text.contains("This record is unavailable in your current work scope."),
            "{label} campaign text:\n{text}"
        );
        assert!(!text.contains("Spring launch"), "{label} campaign text:\n{text}");
        assert!(!text.contains("lead-mc-1"), "{label} campaign text:\n{text}");
        assert!(!text.contains("lead-mc-2"), "{label} campaign text:\n{text}");
    }
    let text = dom_mc(mc_view(true), Some(SalesError::Forbidden), "camp-1");
    assert!(text.contains("No permission"), "failed reload text:\n{text}");
    assert!(!text.contains("Spring launch"), "failed reload text:\n{text}");
    assert!(!text.contains("lead-mc-1"), "failed reload text:\n{text}");
    assert!(!text.contains("lead-mc-2"), "failed reload text:\n{text}");
}

#[test]
fn rendered_campaign_sources_load_failure_hides_record() {
    let text = dom_mc(
        mc_view(true),
        Some(SalesError::Unavailable(
            "campaign source unavailable".to_owned(),
        )),
        "camp-1",
    );
    assert!(
        text.contains("campaign source unavailable"),
        "campaign failure text:\n{text}"
    );
    assert!(!text.contains("Spring launch"), "campaign failure text:\n{text}");
    assert!(!text.contains("lead-mc-1"), "campaign failure text:\n{text}");
    assert!(!text.contains("lead-mc-2"), "campaign failure text:\n{text}");
}

const EC_CHECKOUT: &str = r##"{"checkout":{"id":"checkout-1","cart_id":"cart-1","cart_version":2,"sales_order_id":"order-ecommerce-order-cart-1","sales_order_version":3,"status":"submitted","created_by":"user-1","version":1,"created_at":10,"updated_at":20,"channel_id":"chan-1","party_id":"party-1","warehouse_id":"wh-1","branch_id":"bkk","department_id":null,"number":"SO-1","order_state":"submitted"}}"##;

#[test]
fn http_ecommerce_checkout_scoped_wire_and_denials() {
    let rec = Rec::new(200, EC_CHECKOUT);
    let port = http(rec.clone());
    let got = run(port.ecommerce_checkout("checkout-1"))
        .expect("checkout")
        .expect("match");
    assert_eq!(got.id, "checkout-1");
    assert_eq!(got.cart_id, "cart-1");
    assert_eq!(got.sales_order_id, "order-ecommerce-order-cart-1");
    assert_eq!(got.branch_id, "bkk");
    assert_eq!(got.order_state, "submitted");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/ecommerce/checkouts/checkout-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    let rec = Rec::new(200, EC_CHECKOUT);
    let port = http(rec.clone());
    assert!(matches!(
        run(port.ecommerce_checkout("bad/id")),
        Err(SalesError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
    let foreign = EC_CHECKOUT.replace("\"branch_id\":\"bkk\"", "\"branch_id\":\"other\"");
    let port = http(Rec::new(200, &foreign));
    assert_eq!(
        run(port.ecommerce_checkout("checkout-1")).expect_err("foreign branch"),
        SalesError::Unavailable("malformed ecommerce checkout".to_owned())
    );
    let other = EC_CHECKOUT.replace("\"id\":\"checkout-1\"", "\"id\":\"checkout-9\"");
    let port = http(Rec::new(200, &other));
    assert_eq!(
        run(port.ecommerce_checkout("checkout-1")).expect_err("other id"),
        SalesError::Unavailable("ecommerce checkout id mismatch".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"Forbidden"}}"#,
    ));
    assert_eq!(
        run(port.ecommerce_checkout("checkout-1")).expect_err("denied"),
        SalesError::Forbidden
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"CHECKOUT_NOT_FOUND","message":"Checkout not found."}}"#,
    ));
    assert_eq!(run(port.ecommerce_checkout("checkout-9")).expect("missing"), None);
}

fn pipeline_lead_row(id: &str, company_id: &str, title: &str) -> PlRow {
    PlRow {
        id: id.to_owned(),
        company_id: company_id.to_owned(),
        branch_id: "bkk".to_owned(),
        department_id: None,
        title: title.to_owned(),
        contact_name: "Somchai".to_owned(),
        status: "open".to_owned(),
        stage: None,
        opportunity_id: None,
        expected_minor: None,
        currency: None,
        close_date: None,
        due_date: "2026-12-01".to_owned(),
        owner_id: "u1".to_owned(),
        owner_name: Some("Ada Owner".to_owned()),
        customer_id: None,
        customer_name: None,
        version: 1,
        opportunity_version: None,
        updated_at: 200,
    }
}

#[test]
fn rendered_pipeline_shows_scoped_lead_record() {
    let mut mock = Mock::sample();
    mock.pl_view = Some(PlView {
        items: vec![pipeline_lead_row("lead-1", "co1", "Office inquiry")],
        forecast: Vec::new(),
        can_create: false,
        purchase: None,
        next_cursor: None,
        has_more: false,
    });
    let text = dom_for(pipeline_root, mock, "");
    assert!(text.contains("Sales pipeline"), "pipeline text:\n{text}");
    assert!(text.contains("Office inquiry"), "pipeline text:\n{text}");
    assert!(
        text.contains("Prospect · Lead · Ada Owner · 2026-12-01"),
        "pipeline text:\n{text}"
    );
    assert!(
        !text.contains("No opportunities match"),
        "pipeline text:\n{text}"
    );
    assert!(
        !text.contains("malformed sales pipeline"),
        "pipeline text:\n{text}"
    );
}

const PIPELINE_SCOPED_PAGE: &str = r##"{"data":{"items":[{"id":"lead-1","company_id":"co1","branch_id":"bkk","department_id":null,"title":"Office inquiry","contact_name":"Somchai","status":"open","stage":null,"opportunity_id":null,"expected_minor":null,"currency":null,"close_date":null,"due_date":"2026-12-01","owner_id":"u1","owner_name":"Ada Owner","customer_id":null,"customer_name":null,"version":1,"opportunity_version":null,"updated_at":200}],"forecast":{},"canCreate":false,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"##;

#[test]
fn rendered_pipeline_http_scoped_lead_record_is_shown() {
    let port = http(Rec::new(200, PIPELINE_SCOPED_PAGE));
    let text = dom_for_port(pipeline_root, Arc::new(port), "");
    assert!(text.contains("Sales pipeline"), "pipeline text:\n{text}");
    assert!(text.contains("Office inquiry"), "pipeline text:\n{text}");
    assert!(
        text.contains("Prospect · Lead · Ada Owner · 2026-12-01"),
        "pipeline text:\n{text}"
    );
    assert!(
        !text.contains("No opportunities match"),
        "pipeline text:\n{text}"
    );
    assert!(
        !text.contains("malformed sales pipeline"),
        "pipeline text:\n{text}"
    );
}

const PIPELINE_FOREIGN_PAGE: &str = r##"{"data":{"items":[{"id":"lead-9","company_id":"co-foreign","branch_id":"bkk","department_id":null,"title":"Foreign pipeline marker","contact_name":"Foreign contact","status":"open","stage":null,"opportunity_id":null,"expected_minor":null,"currency":null,"close_date":null,"due_date":"2026-12-01","owner_id":"u9","owner_name":"Foreign owner","customer_id":null,"customer_name":null,"version":1,"opportunity_version":null,"updated_at":200}],"forecast":{},"canCreate":false,"purchase":null,"nextCursor":null,"hasMore":false},"context":{}}"##;

#[test]
fn rendered_pipeline_wrong_tenant_record_is_hidden() {
    let port = http(Rec::new(200, PIPELINE_FOREIGN_PAGE));
    let text = dom_for_port(pipeline_root, Arc::new(port), "");
    assert!(
        text.contains("malformed sales pipeline"),
        "pipeline foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign pipeline marker"),
        "pipeline foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign contact"),
        "pipeline foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign owner"),
        "pipeline foreign text:\n{text}"
    );
}

fn pipeline_mock() -> Mock {
    let mut mock = Mock::sample();
    mock.pl_view = Some(PlView {
        items: vec![pipeline_lead_row("lead-1", "co1", "Office inquiry")],
        forecast: Vec::new(),
        can_create: false,
        purchase: None,
        next_cursor: None,
        has_more: false,
    });
    mock
}

#[test]
fn rendered_pipeline_forbidden_and_load_failure_hide_records() {
    let mut mock = pipeline_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(pipeline_root, mock, "");
    assert!(text.contains("No permission"), "pipeline denied text:\n{text}");
    assert!(!text.contains("Office inquiry"), "pipeline denied text:\n{text}");
    assert!(!text.contains("Somchai"), "pipeline denied text:\n{text}");
    let mut mock = pipeline_mock();
    mock.fail = Some(SalesError::Unavailable(
        "pipeline source unavailable".to_owned(),
    ));
    let text = dom_for(pipeline_root, mock, "");
    assert!(
        text.contains("pipeline source unavailable"),
        "pipeline failure text:\n{text}"
    );
    assert!(!text.contains("Office inquiry"), "pipeline failure text:\n{text}");
    assert!(!text.contains("Somchai"), "pipeline failure text:\n{text}");
}

#[test]
fn rendered_posting_settings_wrong_tenant_is_hidden() {
    let foreign = ps_body(PS_VIEW_BODY)
        .replace("\"companyId\":\"co1\"", "\"companyId\":\"co-foreign\"")
        .replace("Main chart", "Foreign chart marker");
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_port(posting_root, Arc::new(port), "");
    assert!(
        text.contains("malformed sales posting setup"),
        "posting foreign text:\n{text}"
    );
    assert!(
        !text.contains("Foreign chart marker"),
        "posting foreign text:\n{text}"
    );
    assert!(!text.contains("Main chart"), "posting foreign text:\n{text}");
    assert!(
        !text.contains("1100 Receivables"),
        "posting foreign text:\n{text}"
    );
    assert!(!text.contains("Save chart"), "posting foreign text:\n{text}");
    assert!(
        !text.contains("Save goods posting setup"),
        "posting foreign text:\n{text}"
    );
}

const CU_DUP_BODY: &str = r##"{"data":{"row":{"id":"dup-1","company_id":"co1","left_customer_id":"party-1","right_customer_id":"party-2","left_name":"Buyer One","right_name":"Buyer Uno","left_code":"CUS-1","right_code":"","left_tax_registration":"0105556000000","right_tax_registration":null,"left_status":"active","right_status":"active","left_merged_into_id":null,"right_merged_into_id":null,"status":"pending","canonical_customer_id":null,"evidence":"Same phone and tax id","created_by":"user-1","reviewed_by":null,"version":2,"created_at":1735689600000,"updated_at":1735689700000,"actor_eligible":true,"canReview":true,"canReopen":false,"canMerge":false},"history":[{"id":"dup-event-1","version":1,"action":"request","actor_id":"user-1","reason":"Possible duplicate customers","canonical_customer_id":null,"created_at":1735689600000}]},"context":{"company":"co1"}}"##;

#[test]
fn rendered_customer_duplicate_record_http_allowed_wrong_tenant_wrong_id() {
    let rec = Rec::new(200, CU_DUP_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_duplicate(Arc::new(port), "dup-1", "overview");
    assert!(text.contains("Buyer One / Buyer Uno"), "duplicate record text:\n{text}");
    assert!(text.contains("Pending"), "duplicate record text:\n{text}");
    assert!(text.contains("CUS-1"), "duplicate record text:\n{text}");
    assert!(text.contains("Same phone and tax id"), "duplicate record text:\n{text}");
    assert!(text.contains("Possible duplicate customers"), "duplicate record text:\n{text}");
    assert!(text.contains("Compare customer records"), "duplicate record text:\n{text}");
    assert!(
        text.contains("Review actions are not available in this view yet."),
        "duplicate record text:\n{text}"
    );
    assert!(!text.contains("Duplicate review unavailable"), "duplicate record text:\n{text}");
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "duplicate record text:\n{text}"
    );
    assert!(
        rec.calls().iter().any(|(_, url, _)| {
            url.ends_with("/api/v1/holdings/acme/customer-duplicates?id=dup-1")
        }),
        "duplicate record calls: {:?}",
        rec.calls()
    );
    let foreign = CU_DUP_BODY
        .replace("\"company_id\":\"co1\"", "\"company_id\":\"co-foreign\"")
        .replace("Buyer One", "Foreign buyer marker")
        .replace("Same phone and tax id", "Foreign evidence marker");
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_customer_duplicate(Arc::new(port), "dup-1", "overview");
    assert!(
        text.contains("malformed customer duplicate review"),
        "foreign duplicate text:\n{text}"
    );
    for protected in ["Foreign buyer marker", "Buyer Uno", "Foreign evidence marker"] {
        assert!(!text.contains(protected), "foreign duplicate text:\n{text}");
    }
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_DUPLICATE_NOT_FOUND","message":"missing"}}"#,
    );
    let port = http(rec.clone());
    let text = dom_for_customer_duplicate(Arc::new(port), "dup-9", "overview");
    assert!(
        text.contains("Duplicate review unavailable"),
        "missing duplicate text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "missing duplicate text:\n{text}"
    );
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!text.contains(protected), "missing duplicate text:\n{text}");
    }
    assert!(
        rec.calls().iter().any(|(_, url, _)| {
            url.ends_with("/api/v1/holdings/acme/customer-duplicates?id=dup-9")
        }),
        "missing duplicate calls: {:?}",
        rec.calls()
    );
}

const CU_AX_BODY: &str = r##"{"data":{"binding":{"id":"ax-1","company_id":"co1","order_id":"ord-1","customer_id":"party-1","email":"buyer@example.com","expires_at":1893456000000,"status":"approved","reason":"Customer needs portal access","created_by":"user-1","approved_by":null,"reviewed_at":null,"version":3,"created_at":1735689600000,"updated_at":1735689700000,"number":"CAB-1","order_state":"fulfilled","branch_id":null,"department_id":null,"reviewers":1,"canReview":false,"canReject":false,"canRevoke":true,"canInvite":false},"events":[{"version":1,"action":"request","actor_id":"user-1","reason":"Customer needs portal access","created_at":1735689600000},{"version":2,"action":"approved","actor_id":"user-1","reason":"verified identity","created_at":1735689650000}],"reads":[{"binding_version":2,"user_id":"user-2","read_at":1735689700000,"projection_version":"p1"}]},"context":{"company":"co1"}}"##;

#[test]
fn rendered_customer_access_record_http_allowed_wrong_id_and_missing() {
    let rec = Rec::new(200, CU_AX_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_access(Arc::new(port), "ax-1", "overview");
    assert!(text.contains("CAB-1"), "access record text:\n{text}");
    assert!(
        text.contains("Approved · party-1 · buyer@example.com · version 3"),
        "access record text:\n{text}"
    );
    assert!(text.contains("Immutable decision history"), "access record text:\n{text}");
    assert!(text.contains("Version 2 · approved"), "access record text:\n{text}");
    assert!(text.contains("verified identity"), "access record text:\n{text}");
    assert!(text.contains("Customer read audit"), "access record text:\n{text}");
    assert!(text.contains("binding version 2"), "access record text:\n{text}");
    assert!(!text.contains("Customer access unavailable"), "access record text:\n{text}");
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "access record text:\n{text}"
    );
    assert!(
        rec.calls().iter().any(|(_, url, _)| {
            url.ends_with("/api/v1/holdings/acme/customer-access/ax-1/detail-history")
        }),
        "access record calls: {:?}",
        rec.calls()
    );
    let foreign = CU_AX_BODY
        .replace("\"id\":\"ax-1\"", "\"id\":\"ax-9\"")
        .replace("CAB-1", "Foreign access marker")
        .replace("buyer@example.com", "foreign@example.com")
        .replace("verified identity", "Foreign decision marker");
    let port = http(Rec::new(200, &foreign));
    let text = dom_for_customer_access(Arc::new(port), "ax-1", "overview");
    assert!(
        text.contains("malformed customer access review"),
        "foreign access text:\n{text}"
    );
    for protected in ["Foreign access marker", "foreign@example.com", "Foreign decision marker", "CAB-1"] {
        assert!(!text.contains(protected), "foreign access text:\n{text}");
    }
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"CUSTOMER_ACCESS_NOT_FOUND","message":"missing"}}"#,
    );
    let port = http(rec.clone());
    let text = dom_for_customer_access(Arc::new(port), "ax-9", "overview");
    assert!(
        text.contains("Customer access unavailable"),
        "missing access text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "missing access text:\n{text}"
    );
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!text.contains(protected), "missing access text:\n{text}");
    }
    assert!(
        rec.calls().iter().any(|(_, url, _)| {
            url.ends_with("/api/v1/holdings/acme/customer-access/ax-9/detail-history")
        }),
        "missing access calls: {:?}",
        rec.calls()
    );
}

#[test]
fn rendered_customer_record_navigation_drops_stale_context() {
    let text = dom_for_section(cu_mock(), "party-1", "overview");
    assert!(text.contains("Editing Buyer One (CUS-1)"), "nav overview text:\n{text}");
    let text = dom_for_section(cu_mock(), "party-1", "history");
    assert!(text.contains("Customer history"), "nav history text:\n{text}");
    assert!(text.contains("Order confirmed"), "nav history text:\n{text}");
    assert!(!text.contains("Editing Buyer One"), "nav history text:\n{text}");
    assert!(!text.contains("Revise customer"), "nav history text:\n{text}");
    let text = dom_for_section(cu_mock(), "party-foreign", "history");
    assert!(text.contains("Customer unavailable"), "nav foreign text:\n{text}");
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "nav foreign text:\n{text}"
    );
    assert!(!text.contains("Editing Buyer One"), "nav foreign text:\n{text}");
    assert!(!text.contains("Customer history"), "nav foreign text:\n{text}");
    assert!(!text.contains("Order confirmed"), "nav foreign text:\n{text}");
    let text = dom_for_section(cu_mock(), "party-1", "bogus");
    assert!(text.contains("Customer unavailable"), "nav bogus text:\n{text}");
    assert!(!text.contains("Editing Buyer One"), "nav bogus text:\n{text}");
    assert!(!text.contains("Customer history"), "nav bogus text:\n{text}");
}

#[test]
fn rendered_customer_duplicate_record_forbidden_and_bad_section_hide_detail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    let text = dom_for_customer_duplicate(Arc::new(port), "dup-1", "overview");
    assert!(text.contains("No permission"), "forbidden duplicate text:\n{text}");
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!text.contains(protected), "forbidden duplicate text:\n{text}");
    }
    let rec = Rec::new(200, CU_DUP_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_duplicate(Arc::new(port), "dup-1", "bogus");
    assert!(text.contains("Duplicate review unavailable"), "bogus duplicate text:\n{text}");
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "bogus duplicate text:\n{text}"
    );
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!text.contains(protected), "bogus duplicate text:\n{text}");
    }
    assert!(rec.calls().is_empty(), "bogus duplicate calls: {:?}", rec.calls());
}

#[test]
fn rendered_customer_access_record_forbidden_and_bad_section_hide_detail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#,
    ));
    let text = dom_for_customer_access(Arc::new(port), "ax-1", "overview");
    assert!(text.contains("No permission"), "forbidden access text:\n{text}");
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!text.contains(protected), "forbidden access text:\n{text}");
    }
    let rec = Rec::new(200, CU_AX_BODY);
    let port = http(rec.clone());
    let text = dom_for_customer_access(Arc::new(port), "ax-1", "bogus");
    assert!(text.contains("Customer access unavailable"), "bogus access text:\n{text}");
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "bogus access text:\n{text}"
    );
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!text.contains(protected), "bogus access text:\n{text}");
    }
    assert!(rec.calls().is_empty(), "bogus access calls: {:?}", rec.calls());
}

#[derive(Clone)]
struct NavProps {
    port: Arc<dyn SalesPort>,
    slug: String,
    id: String,
    section: String,
    id_slot: Arc<Mutex<Option<Signal<String>>>>,
    section_slot: Arc<Mutex<Option<Signal<String>>>>,
}

fn quote_nav_root(props: NavProps) -> Element {
    let first = props.id.clone();
    let live = use_signal(move || first.clone());
    *props.id_slot.lock().expect("nav slot") = Some(live);
    let id = live.read().clone();
    let key = format!("sal-quote-{id}");
    rsx! {
        div { key: "{key}",
            { QuoteRecord(props.port, props.slug, id) }
        }
    }
}

fn sales_order_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-order-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesOrderRecord(props.port, props.slug, id, section) }
        }
    }
}

fn sales_quote_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-quote-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesQuoteRecord(props.port, props.slug, id, section) }
        }
    }
}

fn customer_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-customer-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesCustomerRecord(props.port, props.slug, id, section) }
        }
    }
}

fn channel_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let id = id_live.read().clone();
    let key = format!("sal-ecommerce-channel-{id}");
    rsx! {
        div { key: "{key}",
            { EcommerceChannelRecord(props.port, props.slug, id) }
        }
    }
}

fn campaign_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-campaign-sources-{id}-form-{section}");
    rsx! {
        div { key: "{key}",
            { SalesCampaignSourcesRecord(props.port, props.slug, id, "form".to_owned(), section) }
        }
    }
}

struct NavDom {
    dom: VirtualDom,
    tree: DlTree,
}

impl NavDom {
    fn start(dom: VirtualDom) -> Self {
        let mut live = Self {
            dom,
            tree: DlTree::new(),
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

    fn text(&self) -> String {
        let texts: Vec<String> = self
            .tree
            .live()
            .into_iter()
            .map(|idx| self.tree.els[idx].text.clone())
            .filter(|text| !text.is_empty())
            .collect();
        texts.join("\n")
    }
}

fn drain_text(live: &mut NavDom) -> String {
    live.settle();
    live.text()
}

fn start_nav(
    root_fn: fn(NavProps) -> Element,
    port: Arc<dyn SalesPort>,
    id: &str,
    section: &str,
) -> (
    NavDom,
    Arc<Mutex<Option<Signal<String>>>>,
    Arc<Mutex<Option<Signal<String>>>>,
    String,
) {
    let id_slot: Arc<Mutex<Option<Signal<String>>>> = Arc::new(Mutex::new(None));
    let section_slot: Arc<Mutex<Option<Signal<String>>>> = Arc::new(Mutex::new(None));
    let live = NavDom::start(VirtualDom::new_with_props(
        root_fn,
        NavProps {
            port,
            slug: "acme".to_owned(),
            id: id.to_owned(),
            section: section.to_owned(),
            id_slot: id_slot.clone(),
            section_slot: section_slot.clone(),
        },
    ));
    let before = live.text();
    (live, id_slot, section_slot, before)
}

fn set_nav(slot: &Arc<Mutex<Option<Signal<String>>>>, value: &str) {
    let mut live = slot
        .lock()
        .expect("nav slot")
        .expect("nav signal present");
    live.set(value.to_owned());
}

#[test]
fn rendered_quote_record_navigation_drops_stale_detail() {
    let (mut dom, id_slot, _, before) =
        start_nav(quote_nav_root, Arc::new(rich_mock()), "q1", "");
    assert!(before.contains("QT-1"), "quote nav before text:\n{before}");
    assert!(before.contains("Widget"), "quote nav before text:\n{before}");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Quotation not found"),
        "quote nav after text:\n{after}"
    );
    assert!(!after.contains("QT-1"), "quote nav after text:\n{after}");
    assert!(!after.contains("Widget"), "quote nav after text:\n{after}");
    assert!(!after.contains("Submit for review"), "quote nav after text:\n{after}");
}

#[test]
fn rendered_sales_order_record_navigation_and_forbidden_fallback() {
    let (mut dom, id_slot, section_slot, before) = start_nav(
        sales_order_nav_root,
        Arc::new(rich_mock()),
        "o1",
        "overview",
    );
    assert!(before.contains("SO-1"), "order nav before text:\n{before}");
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Sales order unavailable"),
        "order nav bogus text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "order nav bogus text:\n{after}"
    );
    assert!(!after.contains("SO-1"), "order nav bogus text:\n{after}");
    assert!(!after.contains("Northstar"), "order nav bogus text:\n{after}");
    set_nav(&section_slot, "overview");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Sales order not found"),
        "order nav missing text:\n{after}"
    );
    assert!(!after.contains("SO-1"), "order nav missing text:\n{after}");
    assert!(!after.contains("Handle with care"), "order nav missing text:\n{after}");
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let text = dom_for_sales_order(Arc::new(port), "o1", "overview");
    assert!(text.contains("No permission"), "order forbidden text:\n{text}");
    for protected in ["SO-1", "Northstar", "Handle with care", "Widget", "Cancel sales order"] {
        assert!(!text.contains(protected), "order forbidden text:\n{text}");
    }
}

#[test]
fn rendered_sales_quote_record_overview_link_and_fail_closed_sections() {
    assert_eq!(QT_RECORD_SECTIONS, ["overview"]);
    assert!(qt_record_ok("q1", "overview"));
    assert!(!qt_record_ok("q1", "history"));
    assert!(!qt_record_ok("a/b", "overview"));
    let (mut dom, id_slot, section_slot, before) = start_nav(
        sales_quote_nav_root,
        Arc::new(rich_mock()),
        "q1",
        "overview",
    );
    assert!(before.contains("QT-1"), "quote nav before text:\n{before}");
    assert!(before.contains("Widget"), "quote nav before text:\n{before}");
    set_nav(&section_slot, "history");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Quotation unavailable"),
        "quote nav bogus text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "quote nav bogus text:\n{after}"
    );
    assert_quote_detail_hidden(&after);
    set_nav(&section_slot, "overview");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Quotation not found"),
        "quote nav missing text:\n{after}"
    );
    assert_quote_detail_hidden(&after);
}

#[test]
fn rendered_customer_record_in_place_navigation_drops_stale_context() {
    let (mut dom, id_slot, section_slot, before) = start_nav(
        customer_nav_root,
        Arc::new(cu_mock()),
        "party-1",
        "overview",
    );
    assert!(
        before.contains("Editing Buyer One (CUS-1)"),
        "customer nav before text:\n{before}"
    );
    set_nav(&section_slot, "history");
    let after = drain_text(&mut dom);
    assert!(after.contains("Customer history"), "customer nav history text:\n{after}");
    assert!(after.contains("Order confirmed"), "customer nav history text:\n{after}");
    assert!(!after.contains("Editing Buyer One"), "customer nav history text:\n{after}");
    assert!(!after.contains("Revise customer"), "customer nav history text:\n{after}");
    set_nav(&id_slot, "party-foreign");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Customer unavailable"),
        "customer nav foreign text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "customer nav foreign text:\n{after}"
    );
    assert!(!after.contains("Editing Buyer One"), "customer nav foreign text:\n{after}");
    assert!(!after.contains("Order confirmed"), "customer nav foreign text:\n{after}");
    assert!(!after.contains("Customer history"), "customer nav foreign text:\n{after}");
}

#[test]
fn rendered_campaign_sources_section_and_navigation_fallbacks() {
    let mut mock = Mock::sample();
    mock.report_view = Some(mc_view(true));
    let root = McRoot {
        port: Arc::new(mock),
        slug: "acme".to_owned(),
        id: "camp-1".to_owned(),
        source: "form".to_owned(),
        section: "bogus".to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(mc_root, root);
    let text = rendered_text(&mut dom);
    assert!(
        text.contains("Campaign sources unavailable"),
        "campaign bogus section text:\n{text}"
    );
    assert!(
        text.contains("This record is unavailable in your current work scope."),
        "campaign bogus section text:\n{text}"
    );
    assert!(!text.contains("Spring launch"), "campaign bogus section text:\n{text}");
    assert!(!text.contains("lead-mc-1"), "campaign bogus section text:\n{text}");
    let mut mock = Mock::sample();
    mock.report_view = Some(mc_view(true));
    let (mut dom, id_slot, section_slot, before) =
        start_nav(campaign_nav_root, Arc::new(mock), "camp-1", "overview");
    assert!(before.contains("Spring launch"), "campaign nav before text:\n{before}");
    assert!(before.contains("lead-mc-1"), "campaign nav before text:\n{before}");
    assert!(!before.contains("lead-mc-2"), "campaign nav before text:\n{before}");
    set_nav(&id_slot, "camp-foreign");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Campaign sources unavailable"),
        "campaign nav foreign text:\n{after}"
    );
    assert!(!after.contains("Spring launch"), "campaign nav foreign text:\n{after}");
    assert!(!after.contains("lead-mc-1"), "campaign nav foreign text:\n{after}");
    set_nav(&id_slot, "camp-1");
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Campaign sources unavailable"),
        "campaign nav bogus text:\n{after}"
    );
    assert!(!after.contains("Spring launch"), "campaign nav bogus text:\n{after}");
    assert!(!after.contains("lead-mc-1"), "campaign nav bogus text:\n{after}");
}

fn pipeline_record_root(root: Root) -> Element {
    SalesPipelineRecord(root.port, root.slug, root.id, root.section)
}

fn dom_for_pipeline_record(port: Arc<dyn SalesPort>, id: &str, section: &str) -> String {
    let root = Root {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = VirtualDom::new_with_props(pipeline_record_root, root);
    rendered_text(&mut dom)
}

fn pipeline_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-pipeline-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesPipelineRecord(props.port, props.slug, id, section) }
        }
    }
}

fn followup_nav_root(props: NavProps) -> Element {
    let first = props.id.clone();
    let live = use_signal(move || first.clone());
    *props.id_slot.lock().expect("nav slot") = Some(live);
    let id = live.read().clone();
    let key = format!("sal-followup-{id}");
    rsx! {
        div { key: "{key}",
            { FollowupRecord(props.port, props.slug, id) }
        }
    }
}

fn pricing_nav_root(props: NavProps) -> Element {
    let first = props.id.clone();
    let live = use_signal(move || first.clone());
    *props.id_slot.lock().expect("nav slot") = Some(live);
    let id = live.read().clone();
    let key = format!("sal-price-{id}");
    rsx! {
        div { key: "{key}",
            { PricingRecord(props.port, props.slug, id) }
        }
    }
}

fn pipeline_record_mock() -> Mock {
    let mut lead_two = pipeline_lead_row("lead-2", "co1", "Closed lead marker");
    lead_two.status = "disqualified".to_owned();
    let mut mock = Mock::sample();
    mock.pl_view = Some(PlView {
        items: vec![
            pipeline_lead_row("lead-1", "co1", "Office inquiry"),
            lead_two,
        ],
        forecast: Vec::new(),
        can_create: true,
        purchase: None,
        next_cursor: None,
        has_more: false,
    });
    mock
}

#[test]
fn rendered_pipeline_record_overview_shows_scoped_lead_actions() {
    let text = dom_for_pipeline_record(Arc::new(pipeline_record_mock()), "lead-1", "overview");
    assert!(text.contains("Office inquiry"), "pipeline record text:\n{text}");
    assert!(text.contains("Lead actions"), "pipeline record text:\n{text}");
    assert!(
        text.contains("Qualify and create opportunity"),
        "pipeline record text:\n{text}"
    );
    assert!(
        !text.contains("Reopen with reason"),
        "pipeline record text:\n{text}"
    );
    assert!(
        !text.contains("This record is unavailable in your current work scope."),
        "pipeline record text:\n{text}"
    );
    let text = dom_for_pipeline_record(Arc::new(pipeline_record_mock()), "lead-2", "overview");
    assert!(
        text.contains("Reopen with reason"),
        "pipeline record lead-2 text:\n{text}"
    );
    assert!(
        !text.contains("Qualify and create opportunity"),
        "pipeline record lead-2 text:\n{text}"
    );
}

#[test]
fn rendered_pipeline_record_bad_section_and_missing_id_fail_closed() {
    for (id, section) in [
        ("lead-1", "bogus"),
        ("lead-1", ""),
        ("lead-1", "history"),
        ("", "overview"),
        (" lead-1", "overview"),
    ] {
        let rec = Rec::new(200, PIPELINE_SCOPED_PAGE);
        let port = http(rec.clone());
        let text = dom_for_pipeline_record(Arc::new(port), id, section);
        assert!(
            text.contains("Lead unavailable"),
            "pipeline denied {id:?} {section:?} text:\n{text}"
        );
        assert!(
            text.contains("This record is unavailable in your current work scope."),
            "pipeline denied {id:?} {section:?} text:\n{text}"
        );
        assert!(
            !text.contains("Office inquiry"),
            "pipeline denied {id:?} {section:?} text:\n{text}"
        );
        assert!(
            rec.calls().is_empty(),
            "pipeline denied {id:?} {section:?} calls: {:?}",
            rec.calls()
        );
    }
    let text = dom_for_pipeline_record(Arc::new(pipeline_record_mock()), "gone", "overview");
    assert!(text.contains("Lead unavailable"), "pipeline missing text:\n{text}");
    assert!(!text.contains("Office inquiry"), "pipeline missing text:\n{text}");
    assert!(!text.contains("Lead actions"), "pipeline missing text:\n{text}");
}

#[test]
fn rendered_pipeline_record_forbidden_and_foreign_tenant_fall_back_safely() {
    let mut mock = pipeline_record_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for_pipeline_record(Arc::new(mock), "lead-1", "overview");
    assert!(text.contains("No permission"), "pipeline forbidden text:\n{text}");
    assert!(!text.contains("Office inquiry"), "pipeline forbidden text:\n{text}");
    assert!(!text.contains("Lead actions"), "pipeline forbidden text:\n{text}");
    let port = http(Rec::new(200, PIPELINE_FOREIGN_PAGE));
    let text = dom_for_pipeline_record(Arc::new(port), "lead-9", "overview");
    assert!(
        text.contains("malformed sales pipeline"),
        "pipeline foreign record text:\n{text}"
    );
    assert!(
        !text.contains("Foreign pipeline marker"),
        "pipeline foreign record text:\n{text}"
    );
}

#[test]
fn rendered_pipeline_record_in_place_navigation_drops_stale_context() {
    let (mut dom, id_slot, section_slot, before) = start_nav(
        pipeline_nav_root,
        Arc::new(pipeline_record_mock()),
        "lead-1",
        "overview",
    );
    assert!(
        before.contains("Qualify and create opportunity"),
        "pipeline nav before text:\n{before}"
    );
    assert!(
        !before.contains("Reopen with reason"),
        "pipeline nav before text:\n{before}"
    );
    set_nav(&id_slot, "lead-2");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Reopen with reason"),
        "pipeline nav lead-2 text:\n{after}"
    );
    assert!(
        !after.contains("Qualify and create opportunity"),
        "pipeline nav lead-2 text:\n{after}"
    );
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(after.contains("Lead unavailable"), "pipeline nav bogus text:\n{after}");
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "pipeline nav bogus text:\n{after}"
    );
    assert!(!after.contains("Office inquiry"), "pipeline nav bogus text:\n{after}");
    assert!(!after.contains("Reopen with reason"), "pipeline nav bogus text:\n{after}");
    set_nav(&section_slot, "overview");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(after.contains("Lead unavailable"), "pipeline nav missing text:\n{after}");
    assert!(!after.contains("Closed lead marker"), "pipeline nav missing text:\n{after}");
    assert!(!after.contains("Reopen with reason"), "pipeline nav missing text:\n{after}");
}

#[test]
fn rendered_followup_record_forbidden_hides_detail() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(followup_record_root, mock, "f1");
    assert!(text.contains("No permission"), "followup forbidden text:\n{text}");
    assert!(!text.contains("Call customer"), "followup forbidden text:\n{text}");
    assert!(!text.contains("Complete follow-up"), "followup forbidden text:\n{text}");
    assert!(!text.contains("SO-1"), "followup forbidden text:\n{text}");
}

#[test]
fn rendered_followup_record_in_place_navigation_drops_stale_detail() {
    let (mut dom, id_slot, _, before) =
        start_nav(followup_nav_root, Arc::new(rich_mock()), "f1", "");
    assert!(before.contains("Call customer"), "followup nav before text:\n{before}");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Follow-up not found"),
        "followup nav after text:\n{after}"
    );
    assert!(!after.contains("Call customer"), "followup nav after text:\n{after}");
    assert!(!after.contains("Complete follow-up"), "followup nav after text:\n{after}");
    assert!(!after.contains("SO-1"), "followup nav after text:\n{after}");
}

#[test]
fn rendered_pricing_record_forbidden_hides_detail() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(pricing_record_root, mock, "pl1");
    assert!(text.contains("No permission"), "pricing forbidden text:\n{text}");
    assert!(!text.contains("Standard THB"), "pricing forbidden text:\n{text}");
    assert!(!text.contains("Widget"), "pricing forbidden text:\n{text}");
    assert!(
        !text.contains("Edit draft price list"),
        "pricing forbidden text:\n{text}"
    );
}

#[test]
fn rendered_pricing_record_in_place_navigation_drops_stale_detail() {
    let (mut dom, id_slot, _, before) =
        start_nav(pricing_nav_root, Arc::new(rich_mock()), "pl1", "");
    assert!(before.contains("Standard THB"), "pricing nav before text:\n{before}");
    assert!(before.contains("Widget"), "pricing nav before text:\n{before}");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Price list not found"),
        "pricing nav after text:\n{after}"
    );
    assert!(!after.contains("Standard THB"), "pricing nav after text:\n{after}");
    assert!(!after.contains("Widget"), "pricing nav after text:\n{after}");
    assert!(
        !after.contains("Edit draft price list"),
        "pricing nav after text:\n{after}"
    );
}

#[test]
fn rendered_service_catalogue_forbidden_hides_products() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Forbidden);
    let text = dom_for(service_root, mock, "");
    assert!(text.contains("No permission"), "service forbidden text:\n{text}");
    assert!(!text.contains("Support"), "service forbidden text:\n{text}");
    assert!(!text.contains("SVC-1"), "service forbidden text:\n{text}");
    assert!(!text.contains("Add service item"), "service forbidden text:\n{text}");
    assert!(!text.contains("Save service item"), "service forbidden text:\n{text}");
}

#[test]
fn rendered_service_catalogue_unauthorized_hides_products() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Unauthorized);
    let text = dom_for(service_root, mock, "");
    assert!(
        text.contains("Sign-in required"),
        "service unauthorized text:\n{text}"
    );
    assert!(!text.contains("Support"), "service unauthorized text:\n{text}");
    assert!(!text.contains("SVC-1"), "service unauthorized text:\n{text}");
    assert!(
        !text.contains("Add service item"),
        "service unauthorized text:\n{text}"
    );
    assert!(
        !text.contains("Save service item"),
        "service unauthorized text:\n{text}"
    );
}

#[test]
fn rendered_service_catalogue_unavailable_view_gates_products_and_create() {
    let mut mock = rich_mock();
    mock.svc = Some(SvcView {
        company_id: "co1".to_owned(),
        available: false,
        context_key: None,
        currency: None,
        can_create: false,
        products: vec![svc_product()],
        unavailable_reason: Some("purchase-required".to_owned()),
    });
    let text = dom_for(service_root, mock, "");
    assert!(
        text.contains("Current Sales purchase history access is required."),
        "service unavailable text:\n{text}"
    );
    assert!(!text.contains("Support"), "service unavailable text:\n{text}");
    assert!(!text.contains("SVC-1"), "service unavailable text:\n{text}");
    assert!(
        !text.contains("Add service item"),
        "service unavailable text:\n{text}"
    );
    let mut mock = rich_mock();
    mock.svc = Some(SvcView {
        company_id: "co1".to_owned(),
        available: true,
        context_key: Some("ctx-1".to_owned()),
        currency: Some("THB".to_owned()),
        can_create: false,
        products: vec![svc_product()],
        unavailable_reason: Some("sales-posting-required".to_owned()),
    });
    let text = dom_for(service_root, mock, "");
    assert!(
        text.contains("Prepare and independently review Sales posting before adding services."),
        "service posting text:\n{text}"
    );
    assert!(text.contains("Support"), "service posting text:\n{text}");
    assert!(!text.contains("Add service item"), "service posting text:\n{text}");
    assert!(
        !text.contains("Save service item"),
        "service posting text:\n{text}"
    );
}

#[derive(Clone)]
struct SvcNavProps {
    port: Arc<dyn SalesPort>,
    port_slot: Arc<Mutex<Option<Signal<Arc<dyn SalesPort>>>>>,
}

fn service_nav_root(props: SvcNavProps) -> Element {
    let first = props.port.clone();
    let live = use_signal(move || first.clone());
    *props.port_slot.lock().expect("nav slot") = Some(live);
    let port = live.read().clone();
    let key = format!("sal-services-{}", Arc::as_ptr(&port) as *const () as usize);
    rsx! {
        div { key: "{key}",
            { ServiceCatalogue(port, "acme".to_owned()) }
        }
    }
}

#[test]
fn rendered_service_catalogue_context_switch_drops_stale_products() {
    let slot: Arc<Mutex<Option<Signal<Arc<dyn SalesPort>>>>> = Arc::new(Mutex::new(None));
    let mut dom = NavDom::start(VirtualDom::new_with_props(
        service_nav_root,
        SvcNavProps {
            port: Arc::new(rich_mock()),
            port_slot: slot.clone(),
        },
    ));
    let before = dom.text();
    assert!(before.contains("Support"), "service nav before text:\n{before}");
    assert!(
        before.contains("Add service item"),
        "service nav before text:\n{before}"
    );
    let mut denied = rich_mock();
    denied.fail = Some(SalesError::Forbidden);
    let mut live = slot
        .lock()
        .expect("nav slot")
        .expect("nav signal present");
    live.set(Arc::new(denied) as Arc<dyn SalesPort>);
    let after = drain_text(&mut dom);
    assert!(after.contains("No permission"), "service nav after text:\n{after}");
    assert!(!after.contains("Support"), "service nav after text:\n{after}");
    assert!(!after.contains("SVC-1"), "service nav after text:\n{after}");
    assert!(
        !after.contains("Add service item"),
        "service nav after text:\n{after}"
    );
    assert!(
        !after.contains("Save service item"),
        "service nav after text:\n{after}"
    );
}

#[test]
fn rendered_customer_record_in_place_bogus_and_empty_section_drop_stale_context() {
    let (mut dom, _, section_slot, before) = start_nav(
        customer_nav_root,
        Arc::new(cu_mock()),
        "party-1",
        "overview",
    );
    assert!(
        before.contains("Editing Buyer One (CUS-1)"),
        "customer nav before text:\n{before}"
    );
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Customer unavailable"),
        "customer nav bogus text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "customer nav bogus text:\n{after}"
    );
    assert!(!after.contains("Editing Buyer One"), "customer nav bogus text:\n{after}");
    assert!(!after.contains("Revise customer"), "customer nav bogus text:\n{after}");
    set_nav(&section_slot, "");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Customer unavailable"),
        "customer nav empty text:\n{after}"
    );
    assert!(!after.contains("Editing Buyer One"), "customer nav empty text:\n{after}");
}

fn customer_duplicate_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-customer-duplicate-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesCustomerDuplicateRecord(props.port, props.slug, id, section) }
        }
    }
}

fn customer_access_nav_root(props: NavProps) -> Element {
    let first_id = props.id.clone();
    let id_live = use_signal(move || first_id.clone());
    *props.id_slot.lock().expect("nav slot") = Some(id_live);
    let first_section = props.section.clone();
    let section_live = use_signal(move || first_section.clone());
    *props.section_slot.lock().expect("nav slot") = Some(section_live);
    let id = id_live.read().clone();
    let section = section_live.read().clone();
    let key = format!("sal-customer-access-{id}-{section}");
    rsx! {
        div { key: "{key}",
            { SalesCustomerAccessRecord(props.port, props.slug, id, section) }
        }
    }
}

#[test]
fn rendered_customer_duplicate_record_in_place_navigation_drops_stale_context() {
    let port = http(KeyedRec::new(
        200,
        CU_DUP_BODY,
        vec![
            ("customer-duplicates?id=dup-9", 200, CU_DUP_BODY),
            (
                "customer-duplicates?id=dup-8",
                404,
                r#"{"error":{"code":"CUSTOMER_DUPLICATE_NOT_FOUND","message":"missing"}}"#,
            ),
        ],
    ));
    let (mut dom, id_slot, section_slot, before) =
        start_nav(customer_duplicate_nav_root, Arc::new(port), "dup-1", "overview");
    assert!(
        before.contains("Buyer One / Buyer Uno"),
        "duplicate nav before text:\n{before}"
    );
    assert!(
        before.contains("Same phone and tax id"),
        "duplicate nav before text:\n{before}"
    );
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Duplicate review unavailable"),
        "duplicate nav bogus text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "duplicate nav bogus text:\n{after}"
    );
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!after.contains(protected), "duplicate nav bogus text:\n{after}");
    }
    set_nav(&section_slot, "overview");
    set_nav(&id_slot, "dup-9");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("malformed customer duplicate review"),
        "duplicate nav foreign text:\n{after}"
    );
    assert!(
        !after.contains("Duplicate review unavailable"),
        "duplicate nav foreign text:\n{after}"
    );
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!after.contains(protected), "duplicate nav foreign text:\n{after}");
    }
    set_nav(&id_slot, "dup-8");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Duplicate review unavailable"),
        "duplicate nav missing text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "duplicate nav missing text:\n{after}"
    );
    for protected in ["Buyer One", "Buyer Uno", "Same phone and tax id"] {
        assert!(!after.contains(protected), "duplicate nav missing text:\n{after}");
    }
}

#[test]
fn rendered_customer_access_record_in_place_navigation_drops_stale_context() {
    let port = http(KeyedRec::new(
        200,
        CU_AX_BODY,
        vec![
            ("customer-access/ax-9/detail-history", 200, CU_AX_BODY),
            (
                "customer-access/ax-8/detail-history",
                404,
                r#"{"error":{"code":"CUSTOMER_ACCESS_NOT_FOUND","message":"missing"}}"#,
            ),
        ],
    ));
    let (mut dom, id_slot, section_slot, before) =
        start_nav(customer_access_nav_root, Arc::new(port), "ax-1", "overview");
    assert!(before.contains("CAB-1"), "access nav before text:\n{before}");
    assert!(
        before.contains("buyer@example.com"),
        "access nav before text:\n{before}"
    );
    set_nav(&section_slot, "bogus");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Customer access unavailable"),
        "access nav bogus text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "access nav bogus text:\n{after}"
    );
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!after.contains(protected), "access nav bogus text:\n{after}");
    }
    set_nav(&section_slot, "overview");
    set_nav(&id_slot, "ax-9");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("malformed customer access review"),
        "access nav foreign text:\n{after}"
    );
    assert!(
        !after.contains("Customer access unavailable"),
        "access nav foreign text:\n{after}"
    );
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!after.contains(protected), "access nav foreign text:\n{after}");
    }
    set_nav(&id_slot, "ax-8");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("Customer access unavailable"),
        "access nav missing text:\n{after}"
    );
    assert!(
        after.contains("This record is unavailable in your current work scope."),
        "access nav missing text:\n{after}"
    );
    for protected in ["CAB-1", "buyer@example.com", "verified identity"] {
        assert!(!after.contains(protected), "access nav missing text:\n{after}");
    }
}

#[test]
fn t_1931439750ac_contacts_view_allow_deny_failure_hides_partial_data() {
    let view = contacts_mock().pl_view.clone().expect("contacts view");
    let contacts = cu_contact_visible_rows(Some(&view), None, "contacts", "");
    assert!(
        contacts.iter().any(|row| row.title == "Linked contact"),
        "contacts rows: {contacts:?}"
    );
    assert!(
        contacts.iter().any(|row| row.sub.contains("Buyer One")),
        "contacts rows: {contacts:?}"
    );
    let prospects = cu_contact_visible_rows(Some(&view), None, "prospects", "");
    assert!(
        prospects.iter().any(|row| row.title == "Somchai"),
        "prospect rows: {prospects:?}"
    );
    assert!(
        !prospects.iter().any(|row| row.title == "Linked contact"),
        "prospect rows: {prospects:?}"
    );
    for (fail, marker) in [
        (SalesError::Forbidden, "No permission"),
        (SalesError::Unauthorized, "Sign-in required"),
    ] {
        let mut mock = contacts_mock();
        mock.fail = Some(fail);
        let text = dom_for(contacts_root, mock, "");
        assert!(text.contains(marker), "contacts denied text:\n{text}");
        for protected in ["Somchai", "Office inquiry", "Linked contact", "Buyer One"] {
            assert!(
                !text.contains(protected),
                "contacts denied text:\n{text}"
            );
        }
    }
    let mut mock = contacts_mock();
    mock.fail = Some(SalesError::Unavailable(
        "contacts source unavailable".to_owned(),
    ));
    let text = dom_for(contacts_root, mock, "");
    assert!(
        text.contains("contacts source unavailable"),
        "contacts failure text:\n{text}"
    );
    for protected in ["Somchai", "Office inquiry", "Linked contact", "Buyer One"] {
        assert!(!text.contains(protected), "contacts failure text:\n{text}");
    }
}

fn cart_nav_root(props: NavProps) -> Element {
    let first = props.id.clone();
    let live = use_signal(move || first.clone());
    *props.id_slot.lock().expect("nav slot") = Some(live);
    let id = live.read().clone();
    let key = format!("sal-ecommerce-cart-{id}");
    rsx! {
        div { key: "{key}",
            { EcommerceCartRecord(props.port, props.slug, id) }
        }
    }
}

fn listing_nav_root(props: NavProps) -> Element {
    let first = props.id.clone();
    let live = use_signal(move || first.clone());
    *props.id_slot.lock().expect("nav slot") = Some(live);
    let id = live.read().clone();
    let key = format!("sal-ecommerce-listing-{id}");
    rsx! {
        div { key: "{key}",
            { EcommerceListingRecord(props.port, props.slug, id) }
        }
    }
}

#[test]
fn t_9f2f8b9fcee8_t_539eba3ea438_ecommerce_cart_record_pane_navigation_and_absent() {
    let mut mock = Mock::sample();
    mock.ec_cart = Some(ec_cart());
    let (mut dom, id_slot, _, before) =
        start_nav(cart_nav_root, Arc::new(mock), "cart-1", "");
    assert!(before.contains("cart-1"), "cart pane before text:\n{before}");
    assert!(before.contains("50.00 THB"), "cart pane before text:\n{before}");
    assert!(before.contains("prod-1"), "cart pane before text:\n{before}");
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("It may belong to another workspace"),
        "cart pane after text:\n{after}"
    );
    for protected in ["cart-1", "prod-1", "50.00 THB"] {
        assert!(!after.contains(protected), "cart pane after text:\n{after}");
    }
    let text = dom_for(ecommerce_cart_record_root, Mock::sample(), "cart-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "cart absent text:\n{text}"
    );
    assert!(!text.contains("50.00 THB"), "cart absent text:\n{text}");
    let mut mock = Mock::sample();
    mock.ec_cart = Some(ec_cart());
    let text = dom_for(ecommerce_cart_record_root, mock, "cart 1");
    assert!(
        text.contains("It may belong to another workspace"),
        "cart invalid id text:\n{text}"
    );
    assert!(!text.contains("50.00 THB"), "cart invalid id text:\n{text}");
}

#[test]
fn t_63785df27f44_t_dc060432e612_ecommerce_listing_record_pane_navigation_and_absent() {
    let mut mock = Mock::sample();
    mock.ec_listing = Some(ec_listing());
    let (mut dom, id_slot, _, before) =
        start_nav(listing_nav_root, Arc::new(mock), "lst-1", "");
    assert!(before.contains("Tea"), "listing pane before text:\n{before}");
    assert!(
        before.contains("25.00 THB"),
        "listing pane before text:\n{before}"
    );
    set_nav(&id_slot, "gone");
    let after = drain_text(&mut dom);
    assert!(
        after.contains("It may belong to another workspace"),
        "listing pane after text:\n{after}"
    );
    for protected in ["Tea", "Green Tea", "25.00 THB"] {
        assert!(
            !after.contains(protected),
            "listing pane after text:\n{after}"
        );
    }
    let text = dom_for(ecommerce_listing_record_root, Mock::sample(), "lst-1");
    assert!(
        text.contains("It may belong to another workspace"),
        "listing absent text:\n{text}"
    );
    assert!(!text.contains("25.00 THB"), "listing absent text:\n{text}");
}

#[test]
fn t_514e67892b9b_t_e4e8ae7149fb_pricing_record_failure_hides_detail() {
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Unavailable(
        "price-list workspace unavailable".to_owned(),
    ));
    let text = dom_for(pricing_record_root, mock, "pl1");
    assert!(
        text.contains("price-list workspace unavailable"),
        "pricing failure text:\n{text}"
    );
    for protected in ["Standard THB", "Widget", "Edit draft price list"] {
        assert!(
            !text.contains(protected),
            "pricing failure text:\n{text}"
        );
    }
    let mut mock = rich_mock();
    mock.fail = Some(SalesError::Unauthorized);
    let text = dom_for(pricing_record_root, mock, "pl1");
    assert!(
        text.contains("Sign-in required"),
        "pricing signed-out text:\n{text}"
    );
    for protected in ["Standard THB", "Widget", "Edit draft price list"] {
        assert!(
            !text.contains(protected),
            "pricing signed-out text:\n{text}"
        );
    }
}

#[derive(Clone)]
struct DlSeqRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    posts: Arc<Mutex<VecDeque<u16>>>,
    pending: Arc<Mutex<bool>>,
}

impl DlSeqRec {
    fn new(statuses: Vec<u16>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            posts: Arc::new(Mutex::new(statuses.into_iter().collect())),
            pending: Arc::new(Mutex::new(false)),
        }
    }

    fn posts(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log
            .lock()
            .expect("log lock")
            .iter()
            .filter(|call| call.0.starts_with("POST"))
            .cloned()
            .collect()
    }
}

impl Transport for DlSeqRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let pending = std::mem::take(&mut *self.pending.lock().expect("pending lock"));
        Ok(TransportResponse {
            status: 200,
            body: if pending {
                order_readback("fulfilled", 4)
            } else {
                ORDER_DETAIL.to_owned()
            },
        })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        let status = self
            .posts
            .lock()
            .expect("posts lock")
            .pop_front()
            .unwrap_or(503);
        let body = match status {
            200 => {
                *self.pending.lock().expect("pending lock") = true;
                let key = header(headers, "idempotency-key").expect("delivery key header");
                format!(
                    r#"{{"data":{{"id":"o1","fulfillmentId":"delivery-{key}","state":"fulfilled","version":4}},"context":{{}}}}"#
                )
            }
            403 => r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#.to_owned(),
            _ => {
                r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"The Commerce workspace is unavailable."}}"#
                    .to_owned()
            }
        };
        Ok(TransportResponse { status, body })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

struct DlEl {
    tag: String,
    text: String,
    attrs: HashMap<String, String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct DlTree {
    els: Vec<DlEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl DlTree {
    fn new() -> Self {
        Self {
            els: vec![DlEl {
                tag: String::new(),
                text: String::new(),
                attrs: HashMap::new(),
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
        let copy = DlEl {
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
                    self.els.push(DlEl {
                        tag,
                        text: String::new(),
                        attrs: HashMap::new(),
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    self.els.push(DlEl {
                        tag: String::new(),
                        text: value,
                        attrs: HashMap::new(),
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
                    if let AttributeValue::Text(value) = value {
                        let node = self.top();
                        self.els[node].attrs.insert(name, value);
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

    fn text_of(&self, idx: usize) -> String {
        let mut text = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            text.push_str(&self.text_of(kid));
        }
        text
    }

    fn text(&self) -> String {
        self.text_of(0)
    }

    fn live(&self) -> Vec<usize> {
        fn walk(tree: &DlTree, idx: usize, out: &mut Vec<usize>) {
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

    fn has_button(&self, label: &str) -> bool {
        self.live()
            .into_iter()
            .any(|idx| self.els[idx].tag == "button" && self.text_of(idx).trim() == label)
    }

    fn button_id(&self, label: &str) -> ElementId {
        let node = self
            .live()
            .into_iter()
            .find(|&idx| self.els[idx].tag == "button" && self.text_of(idx).trim() == label)
            .expect("button element");
        self.id_of(node)
    }

    fn input_id(&self, attr: &str, value: &str) -> ElementId {
        let underscored = attr.replace('-', "_");
        let want = value.to_owned();
        let node = self
            .live()
            .into_iter()
            .find(|&idx| {
                self.els[idx].tag == "input"
                    && (self.els[idx].attrs.get(attr) == Some(&want)
                        || self.els[idx].attrs.get(&underscored) == Some(&want))
            })
            .expect("input element");
        self.id_of(node)
    }
}

struct DlFormText {
    value: String,
}

impl dioxus::html::HasFileData for DlFormText {
    fn files(&self) -> Vec<dioxus::html::FileData> {
        Vec::new()
    }
}

impl dioxus::html::HasFormData for DlFormText {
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

struct DlClick;

impl dioxus::html::InteractionLocation for DlClick {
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

impl dioxus::html::InteractionElementOffset for DlClick {
    fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
        dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
    }
}

impl dioxus::html::ModifiersInteraction for DlClick {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::PointerInteraction for DlClick {
    fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
        None
    }

    fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
        dioxus::html::input_data::MouseButtonSet::empty()
    }
}

impl dioxus::html::HasMouseData for DlClick {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct DlConv;

impl dioxus::html::HtmlEventConverter for DlConv {
    fn convert_animation_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData { panic!("unsupported") }
    fn convert_before_input_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData { panic!("unsupported") }
    fn convert_cancel_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData { panic!("unsupported") }
    fn convert_clipboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData { panic!("unsupported") }
    fn convert_composition_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData { panic!("unsupported") }
    fn convert_drag_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::DragData { panic!("unsupported") }
    fn convert_focus_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData { panic!("unsupported") }
    fn convert_form_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
        let data = e.downcast::<DlFormText>().expect("form text events carry text");
        dioxus::html::FormData::new(DlFormText {
            value: data.value.clone(),
        })
    }
    fn convert_image_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData { panic!("unsupported") }
    fn convert_keyboard_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData { panic!("unsupported") }
    fn convert_media_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData { panic!("unsupported") }
    fn convert_mounted_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData { panic!("unsupported") }
    fn convert_mouse_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
        let _ = e.downcast::<DlClick>().expect("click events carry click data");
        dioxus::html::MouseData::new(DlClick)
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

fn dl_install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(DlConv)));
}

fn dl_pump(dom: &mut VirtualDom, tree: &mut DlTree) {
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        tree.apply(mutations);
        if done {
            break;
        }
    }
}

fn dl_press(dom: &mut VirtualDom, tree: &DlTree, label: &str) {
    let id = tree.button_id(label);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(DlClick))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn dl_fill(dom: &mut VirtualDom, tree: &mut DlTree, attr: &str, value: &str, fill_value: &str) {
    let id = tree.input_id(attr, value);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(DlFormText {
            value: fill_value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    dl_pump(dom, tree);
}

#[test]
fn t_842840a275ce_sales_order_deliver_retry_keeps_key_and_selection() {
    dl_install();
    let rec = DlSeqRec::new(vec![503, 200, 403]);
    let port = http(rec.clone());
    let root = Root {
        port: Arc::new(port),
        slug: "acme".to_owned(),
        id: "o1".to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(order_record_root, root);
    let mut tree = DlTree::new();
    tree.apply(dom.rebuild_to_vec());
    dl_pump(&mut dom, &mut tree);
    assert!(tree.text().contains("SO-1"), "record text:\n{}", tree.text());
    assert!(
        tree.has_button("Deliver goods"),
        "delivery pane missing:\n{}",
        tree.text()
    );
    dl_fill(&mut dom, &mut tree, "aria-label", "Delivery date", "2026-12-01");
    dl_fill(&mut dom, &mut tree, "id", "sal-dl-qty-l1", "1");
    dl_press(&mut dom, &mut tree, "Deliver goods");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 1, "first submit count: {posts:?}");
    let first_key = header(&posts[0].2, "idempotency-key")
        .expect("first delivery key")
        .to_owned();
    assert!(!first_key.is_empty(), "first delivery key empty");
    let nonce = first_key.rsplit('-').next().expect("delivery nonce");
    assert_eq!(first_key, dl_key("o1", 3, nonce), "minted key binding");
    assert!(
        tree.text().contains("SO-1"),
        "selection lost after 503:\n{}",
        tree.text()
    );
    assert!(
        tree.text().contains("server outcome is unknown"),
        "held text missing after 503:\n{}",
        tree.text()
    );
    assert!(
        tree.has_button("Try again"),
        "retry missing after 503:\n{}",
        tree.text()
    );
    dl_press(&mut dom, &mut tree, "Try again");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 2, "retry submit count: {posts:?}");
    assert_eq!(posts[1].1, posts[0].1, "retry target differs: {posts:?}");
    assert_eq!(posts[1].0, posts[0].0, "retry payload differs: {posts:?}");
    assert_eq!(
        header(&posts[1].2, "idempotency-key"),
        Some(first_key.as_str()),
        "retry re-minted the delivery key: {posts:?}"
    );
    assert!(
        tree.text().contains("Goods delivered — now fulfilled (version 4)."),
        "retry success missing:\n{}",
        tree.text()
    );
    assert!(
        tree.text().contains("SO-1"),
        "selection lost after retry:\n{}",
        tree.text()
    );
    dl_fill(&mut dom, &mut tree, "id", "sal-dl-qty-l1", "1");
    dl_press(&mut dom, &mut tree, "Deliver goods");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 3, "denied submit count: {posts:?}");
    let denied_key = header(&posts[2].2, "idempotency-key").expect("denied delivery key");
    assert_ne!(
        denied_key,
        first_key.as_str(),
        "cleared attempt reused the old key: {posts:?}"
    );
    assert!(
        tree.text().contains("No permission"),
        "403 leg missing:\n{}",
        tree.text()
    );
    assert!(
        tree.has_button("Try again"),
        "retry missing after 403:\n{}",
        tree.text()
    );
    dl_press(&mut dom, &mut tree, "Try again");
    dl_pump(&mut dom, &mut tree);
    assert_eq!(
        rec.posts().len(),
        3,
        "retry after 403 resent the cleared attempt: {:?}",
        rec.posts()
    );
    assert!(
        tree.text().contains("SO-1"),
        "selection lost after 403:\n{}",
        tree.text()
    );
}

const ED_BODY: &str = r#"{"data":{"companyId":"co1","currency":"THB","parties":[{"id":"cust-1","name":"Customer One","kind":"customer","status":"active","currency":"THB"}],"products":[{"id":"prod-1","sku":"SKU-1","name":"Widget","status":"active","item_type":"stock","price_minor":12000,"tax_bps":1000},{"id":"prod-2","sku":"SVC-1","name":"Install","status":"active","item_type":"service","price_minor":5000,"tax_bps":700}],"warehouses":[{"id":"wh-1","name":"Main warehouse","status":"active"}],"nodes":[],"priceLists":[{"id":"list-1","name":"Trade","customer_id":null,"valid_from":"2026-01-01","valid_until":"2026-12-31"}],"priceListItems":[{"price_list_id":"list-1","product_id":"prod-1","price_minor":9000,"tax_bps":700}]},"context":{"userId":"user-1"}}"#;

struct FakeState {
    defaults_ready: bool,
    commerce_grant: bool,
    drop_transition_once: bool,
    quote_state: String,
    quote_version: i64,
    orders_created: usize,
    transitions: HashMap<String, String>,
    docs_created: usize,
    docs: HashMap<String, String>,
    doc_kind: String,
    products: Vec<SvcProduct>,
    svc_keys: HashMap<String, String>,
    svc_statuses: Vec<u16>,
    price_name: String,
    price_version: i64,
    price_mutations: usize,
    prices: HashMap<String, String>,
}

#[derive(Clone)]
struct FakeServer {
    state: Arc<Mutex<FakeState>>,
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
}

impl FakeServer {
    fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                defaults_ready: false,
                commerce_grant: false,
                drop_transition_once: false,
                quote_state: "confirmed".to_owned(),
                quote_version: 3,
                orders_created: 0,
                transitions: HashMap::new(),
                docs_created: 0,
                docs: HashMap::new(),
                doc_kind: "sales".to_owned(),
                products: Vec::new(),
                svc_keys: HashMap::new(),
                svc_statuses: Vec::new(),
                price_name: "Standard THB".to_owned(),
                price_version: 3,
                price_mutations: 0,
                prices: HashMap::new(),
            })),
            log: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn approve_defaults(&self) {
        self.state.lock().expect("state lock").defaults_ready = true;
    }

    fn grant_commerce(&self) {
        self.state.lock().expect("state lock").commerce_grant = true;
    }

    fn drop_next_transition(&self) {
        self.state.lock().expect("state lock").drop_transition_once = true;
    }

    fn orders_created(&self) -> usize {
        self.state.lock().expect("state lock").orders_created
    }

    fn docs_created(&self) -> usize {
        self.state.lock().expect("state lock").docs_created
    }

    fn price_mutations(&self) -> usize {
        self.state.lock().expect("state lock").price_mutations
    }

    fn svc_statuses(&self) -> Vec<u16> {
        self.state.lock().expect("state lock").svc_statuses.clone()
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

type JsonValue = serde_json::Value;

fn json_text(body: &str, key: &str) -> String {
    serde_json::from_str::<JsonValue>(body)
        .ok()
        .and_then(|held| held.get(key).and_then(JsonValue::as_str).map(str::to_owned))
        .unwrap_or_default()
}

fn json_num(body: &str, key: &str) -> i64 {
    serde_json::from_str::<JsonValue>(body)
        .ok()
        .and_then(|held| held.get(key).and_then(JsonValue::as_i64))
        .unwrap_or(0)
}

fn reply(status: u16, body: String) -> Result<TransportResponse, String> {
    Ok(TransportResponse { status, body })
}

fn error_reply(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
    reply(
        status,
        serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
    )
}

impl Transport for FakeServer {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if url.ends_with("/commerce/editor-options") {
            let ready = self.state.lock().expect("state lock").defaults_ready;
            return if ready {
                reply(200, ED_BODY.to_owned())
            } else {
                error_reply(
                    409,
                    "COMMERCE_SETUP_REQUIRED",
                    "Prepare and independently approve service Sales posting defaults.",
                )
            };
        }
        if url.ends_with("/commerce/sales-service-products") {
            let st = self.state.lock().expect("state lock");
            let products: Vec<JsonValue> = st
                .products
                .iter()
                .map(|held| {
                    serde_json::json!({
                        "id": held.id, "sku": held.sku, "name": held.name,
                        "unit": held.unit, "priceMinor": held.price_minor,
                        "taxBps": held.tax_bps, "status": held.status,
                        "version": held.version,
                    })
                })
                .collect();
            let reason = if st.commerce_grant {
                JsonValue::Null
            } else {
                serde_json::json!("sales-posting-required")
            };
            let body = serde_json::json!({
                "data": {
                    "companyId": "co1", "available": true, "contextKey": "ctx-1",
                    "currency": "THB", "canCreate": st.commerce_grant,
                    "products": products, "unavailableReason": reason,
                },
                "context": {},
            })
            .to_string();
            return reply(200, body);
        }
        if url.ends_with("/sales/price-list-workspace") {
            let st = self.state.lock().expect("state lock");
            let body = serde_json::json!({
                "lists": [{
                    "id": "pl1", "company_id": "co1", "name": st.price_name,
                    "currency": "THB", "customer_id": JsonValue::Null,
                    "valid_from": "2026-01-01", "valid_until": "2026-12-31",
                    "max_auto_discount_bps": 500, "status": "draft",
                    "version": st.price_version, "created_by": "u1",
                    "approved_by": JsonValue::Null, "approval_reason": JsonValue::Null,
                    "activated_at": JsonValue::Null, "created_at": 100,
                    "updated_at": 200, "customer_name": JsonValue::Null,
                }],
                "items": [{
                    "id": "i1", "price_list_id": "pl1", "product_id": "prod1",
                    "price_minor": 19900, "tax_bps": 700, "ordinal": 1,
                    "sku": "SKU1", "product_name": "Widget",
                }],
            })
            .to_string();
            return reply(200, body);
        }
        if url.ends_with("/commerce/orders/q1") {
            let st = self.state.lock().expect("state lock");
            let body = QUOTE_DETAIL
                .replace("\"state\":\"draft\"", &format!("\"state\":\"{}\"", st.quote_state))
                .replace("\"version\":2", &format!("\"version\":{}", st.quote_version));
            return reply(200, body);
        }
        if let Some(id) = url.rsplit("/commerce/orders/").next().filter(|id| {
            !id.is_empty() && !id.contains('/') && !id.contains('?')
        }) {
            let st = self.state.lock().expect("state lock");
            let wanted = format!("\"id\":\"{id}\"");
            if st.docs.values().any(|stored| stored.contains(&wanted)) {
                let body = QUOTE_DETAIL
                    .replace("\"id\":\"q1\"", &format!("\"id\":\"{id}\""))
                    .replace("\"order_id\":\"q1\"", &format!("\"order_id\":\"{id}\""))
                    .replace("\"kind\":\"quote\"", &format!("\"kind\":\"{}\"", st.doc_kind))
                    .replace("\"version\":2", "\"version\":1");
                return reply(200, body);
            }
        }
        error_reply(404, "NOT_FOUND", "not found")
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        let key = header(headers, "idempotency-key")
            .unwrap_or_default()
            .to_owned();
        if url.ends_with("/commerce/sales-service-products") {
            let mut st = self.state.lock().expect("state lock");
            if !st.commerce_grant {
                st.svc_statuses.push(403);
                return error_reply(
                    403,
                    "SALES_SERVICE_PRODUCT_PERMISSION_REQUIRED",
                    "No access",
                );
            }
            if let Some(stored) = st.svc_keys.get(&key).cloned() {
                st.svc_statuses.push(201);
                return reply(201, stored);
            }
            let id = format!("products-{key}");
            let price = parse_price_minor(&json_text(body, "price")).unwrap_or(0);
            st.products.push(SvcProduct {
                id: id.clone(),
                sku: json_text(body, "sku"),
                name: json_text(body, "name"),
                unit: json_text(body, "unit"),
                price_minor: price,
                tax_bps: json_num(body, "taxBps"),
                status: json_text(body, "status"),
                version: 1,
            });
            let stored =
                serde_json::json!({"data": {"id": id, "version": 1}, "context": {}}).to_string();
            st.svc_keys.insert(key, stored.clone());
            st.svc_statuses.push(201);
            return reply(201, stored);
        }
        if url.ends_with("/transition") {
            let mut st = self.state.lock().expect("state lock");
            if st.drop_transition_once {
                st.drop_transition_once = false;
                return error_reply(
                    503,
                    "COMMERCE_UNAVAILABLE",
                    "The Commerce workspace is unavailable.",
                );
            }
            if let Some(stored) = st.transitions.get(&key).cloned() {
                return reply(200, stored);
            }
            let action = json_text(body, "action");
            let expected = json_num(body, "expectedVersion");
            if expected != st.quote_version
                || (action == "convert" && st.quote_state != "confirmed")
            {
                return error_reply(
                    409,
                    "SALES_ORDER_CHANGED",
                    "The sales order changed. Reload and try again.",
                );
            }
            let state_text = if action == "convert" {
                "converted"
            } else if action == "submit" {
                "submitted"
            } else if action == "approve" {
                "confirmed"
            } else if action == "return" {
                "draft"
            } else {
                "cancelled"
            };
            let version = st.quote_version + 1;
            st.quote_version = version;
            st.quote_state = state_text.to_owned();
            if action == "convert" {
                st.orders_created += 1;
            }
            let sales_id = if action == "convert" {
                serde_json::json!(format!("order-{key}"))
            } else {
                JsonValue::Null
            };
            let stored = serde_json::json!({
                "data": {
                    "id": "q1", "state": state_text, "version": version,
                    "salesId": sales_id,
                },
                "context": {},
            })
            .to_string();
            st.transitions.insert(key, stored.clone());
            return reply(200, stored);
        }
        if url.ends_with("/commerce/orders") {
            let mut st = self.state.lock().expect("state lock");
            if let Some(stored) = st.docs.get(&key).cloned() {
                return reply(200, stored);
            }
            st.docs_created += 1;
            let kind = json_text(body, "kind");
            if !kind.is_empty() {
                st.doc_kind = kind;
            }
            let stored = serde_json::json!({
                "data": {"id": format!("order-{key}"), "version": 1},
                "context": {},
            })
            .to_string();
            st.docs.insert(key, stored.clone());
            return reply(200, stored);
        }
        if url.ends_with("/edit") && url.contains("/sales/pricing/") {
            let mut st = self.state.lock().expect("state lock");
            if let Some(stored) = st.prices.get(&key).cloned() {
                return reply(200, stored);
            }
            if json_num(body, "expectedVersion") != st.price_version {
                return error_reply(
                    409,
                    "PRICE_LIST_CHANGED",
                    "The price list changed. Reload and try again.",
                );
            }
            let name = json_text(body, "name");
            if !name.is_empty() {
                st.price_name = name;
            }
            st.price_mutations += 1;
            st.price_version += 1;
            let stored = serde_json::json!({
                "data": {"id": "pl1", "status": "draft", "version": st.price_version},
                "context": {},
            })
            .to_string();
            st.prices.insert(key, stored.clone());
            return reply(200, stored);
        }
        if url.contains("/sales/pricing/") {
            let mut st = self.state.lock().expect("state lock");
            if let Some(stored) = st.prices.get(&key).cloned() {
                return reply(200, stored);
            }
            if json_num(body, "expectedVersion") != st.price_version {
                return error_reply(
                    409,
                    "PRICE_LIST_CHANGED",
                    "The price list changed. Reload and try again.",
                );
            }
            let status = if json_text(body, "action") == "cancel" {
                "cancelled"
            } else {
                "active"
            };
            st.price_mutations += 1;
            st.price_version += 1;
            let stored = serde_json::json!({
                "data": {"id": "pl1", "status": status, "version": st.price_version},
                "context": {},
            })
            .to_string();
            st.prices.insert(key, stored.clone());
            return reply(200, stored);
        }
        error_reply(404, "NOT_FOUND", "not found")
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by round trips".to_owned())
    }
}

#[test]
fn p05_sales_02_01_options_populate_and_new_order_after_defaults_approval() {
    let fake = FakeServer::new();
    let port = http(fake.clone());
    let err = run(port.editor_options()).expect_err("setup required before defaults approval");
    assert_eq!(
        err,
        SalesError::Conflict(
            "Prepare and independently approve service Sales posting defaults.".to_owned()
        )
    );
    fake.approve_defaults();
    let view = run(port.editor_options()).expect("populated after defaults approval");
    assert_eq!(view.currency, "THB");
    assert_eq!(view.parties.len(), 1);
    assert_eq!(view.parties[0].id, "cust-1");
    assert_eq!(view.products.len(), 2);
    assert_eq!(view.products[0].id, "prod-1");
    assert_eq!(view.warehouses.len(), 1);
    assert_eq!(view.warehouses[0].name, "Main warehouse");
    assert_eq!(view.price_lists.len(), 1);
    assert_eq!(view.price_lists[0].name, "Trade");
    assert_eq!(view.price_items[0].price_minor, 9_000);
    let mut input = doc_input();
    input.kind = "sales".to_owned();
    input.party_id = "cust-1".to_owned();
    let receipt = run(port.create_document(&input, "sales-order-key-1")).expect("new sales order");
    assert_eq!(receipt.id, "order-sales-order-key-1");
    assert_eq!(receipt.version, 1);
    let replay = run(port.create_document(&input, "sales-order-key-1"))
        .expect("replayed new sales order");
    assert_eq!(replay.id, receipt.id);
    assert_eq!(replay.version, receipt.version);
    assert_eq!(fake.docs_created(), 1);
    let posts: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|held| held.1.ends_with("/commerce/orders"))
        .collect();
    assert_eq!(posts.len(), 2);
    assert_eq!(
        header(&posts[0].2, "idempotency-key"),
        Some("sales-order-key-1")
    );
    assert_eq!(
        header(&posts[1].2, "idempotency-key"),
        Some("sales-order-key-1")
    );
}

#[test]
fn p05_sales_02_02_convert_replay_creates_one_order() {
    let nonce = "abcdef0123456789abcdef0123456789";
    let key = transition_key("q1", Action::Convert, 3, nonce);
    let fake = FakeServer::new();
    let port = http(fake.clone());
    let first = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &key,
    ))
    .expect("convert quote");
    assert_eq!(first.state, "converted");
    assert_eq!(first.version, 4);
    assert_eq!(
        first.sales_id.as_deref(),
        Some(format!("order-{key}").as_str())
    );
    assert_eq!(fake.orders_created(), 1);
    assert!(!next_actions("quote", &first.state).contains(&Action::Convert));
    let second = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &key,
    ))
    .expect("replay convert with same key");
    assert_eq!(first, second);
    assert_eq!(fake.orders_created(), 1);
    let fresh_key = transition_key(
        "q1",
        Action::Convert,
        3,
        "0123456789abcdef0123456789abcdef",
    );
    let stale = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &fresh_key,
    ))
    .expect_err("stale fresh-key convert");
    assert!(matches!(stale, SalesError::Conflict(_)), "{stale:?}");
    assert_eq!(fake.orders_created(), 1);
    let stale_outcome: Result<(), SalesError> = Err(stale);
    assert!(!outcome_keeps_attempt(&stale_outcome));
    let posts: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|held| held.0.starts_with("POST ") && held.1.ends_with("/transition"))
        .collect();
    assert_eq!(posts.len(), 3);
    assert_eq!(header(&posts[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&posts[1].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&posts[2].2, "idempotency-key"),
        Some(fresh_key.as_str())
    );
    assert_eq!(posts[0].0, posts[1].0);
    let flaky = FakeServer::new();
    flaky.drop_next_transition();
    let port = http(flaky.clone());
    let down = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &key,
    ))
    .expect_err("first attempt unavailable");
    let down_outcome: Result<(), SalesError> = Err(down);
    assert!(outcome_keeps_attempt(&down_outcome));
    assert_eq!(flaky.orders_created(), 0);
    let retried = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &key,
    ))
    .expect("held retry with same key");
    assert_eq!(retried, first);
    assert_eq!(flaky.orders_created(), 1);
    let replayed = run(port.transition(
        "q1",
        Action::Convert,
        3,
        Some("Customer accepted"),
        &key,
    ))
    .expect("replay after retry");
    assert_eq!(replayed, first);
    assert_eq!(flaky.orders_created(), 1);
}

#[test]
fn p05_sales_02_03_service_product_round_trip_after_grant() {
    let fake = FakeServer::new();
    let port = http(fake.clone());
    let denied_view = run(port.service_view()).expect("view before grant");
    assert!(!svc_can_create(&denied_view));
    let denied = run(port.create_service_product(&svc_input(), "test-key-1"))
        .expect_err("create before commerce grant");
    assert_eq!(denied, SalesError::Forbidden);
    assert_eq!(fake.svc_statuses(), vec![403]);
    fake.grant_commerce();
    let view = run(port.service_view()).expect("view after grant");
    assert!(svc_can_create(&view));
    assert!(view.products.is_empty());
    let receipt = run(port.create_service_product(&svc_input(), "test-key-1"))
        .expect("create service product");
    assert_eq!(receipt.id, "products-test-key-1");
    assert_eq!(receipt.version, 1);
    assert_eq!(fake.svc_statuses(), vec![403, 201]);
    let after = run(port.service_view()).expect("re-read after create");
    assert_eq!(after.products.len(), 1);
    assert_eq!(after.products[0].id, "products-test-key-1");
    assert_eq!(after.products[0].sku, "SVC-9");
    assert_eq!(after.products[0].name, "New service");
    assert_eq!(after.products[0].price_minor, 1250);
    assert_eq!(after.products[0].tax_bps, 700);
    let rows = svc_rows(&after);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].amount, "12.50 THB");
    let replay = run(port.create_service_product(&svc_input(), "test-key-1"))
        .expect("replay create");
    assert_eq!(receipt, replay);
    assert_eq!(fake.svc_statuses(), vec![403, 201, 201]);
    let reread = run(port.service_view()).expect("re-read after replay");
    assert_eq!(reread.products.len(), 1);
    assert_eq!(
        reread
            .products
            .iter()
            .filter(|held| held.id == "products-test-key-1")
            .count(),
        1
    );
}

#[test]
fn p05_sales_02_04_stale_price_list_save_denied_reload_unchanged() {
    let fake = FakeServer::new();
    let port = http(fake.clone());
    let before = run(port.pricing_workspace()).expect("workspace before stale save");
    assert_eq!(before.lists.len(), 1);
    assert_eq!(before.lists[0].id, "pl1");
    assert_eq!(before.lists[0].version, 3);
    assert_eq!(before.lists[0].name, "Standard THB");
    assert_eq!(before.lists[0].status, "draft");
    let mut stale_input = price_input();
    stale_input.name = "Renamed THB".to_owned();
    let err = run(port.update_price_list("pl1", &stale_input, 2, "test-key-2"))
        .expect_err("stale save must be denied");
    assert_eq!(
        err,
        SalesError::Conflict("The price list changed. Reload and try again.".to_owned())
    );
    assert!(retryable(&err));
    let err_outcome: Result<(), SalesError> = Err(err);
    assert!(!outcome_keeps_attempt(&err_outcome));
    assert_eq!(fake.price_mutations(), 0);
    let edits: Vec<_> = fake
        .calls()
        .into_iter()
        .filter(|held| held.1.ends_with("/sales/pricing/pl1/edit"))
        .collect();
    assert_eq!(edits.len(), 1);
    assert!(edits[0].0.contains("\"expectedVersion\":2"), "{}", edits[0].0);
    assert!(edits[0].0.contains("\"name\":\"Renamed THB\""), "{}", edits[0].0);
    let after = run(port.pricing_workspace()).expect("reload after denied save");
    assert_eq!(after.lists[0].version, 3);
    assert_eq!(after.lists[0].name, "Standard THB");
    assert_eq!(after.lists[0].status, "draft");
    let items = price_items_of(&after, "pl1");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].price_minor, 19_900);
    assert_eq!(items[0].tax_bps, 700);
    assert_eq!(fake.price_mutations(), 0);
    let receipt = run(port.update_price_list("pl1", &stale_input, 3, "test-key-4"))
        .expect("save at current version");
    assert_eq!(receipt.version, 4);
    assert_eq!(fake.price_mutations(), 1);
    let saved = run(port.pricing_workspace()).expect("reload after save");
    assert_eq!(saved.lists[0].version, 4);
    assert_eq!(saved.lists[0].name, "Renamed THB");
}

#[derive(Clone)]
struct PlStaleRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    gets: Arc<Mutex<usize>>,
    edited: Arc<Mutex<bool>>,
    posts: Arc<Mutex<VecDeque<(u16, String)>>>,
    first: String,
    later: String,
}

impl PlStaleRec {
    fn new() -> Self {
        let later = WS_BODY
            .replace(
                "\"name\":\"Standard THB\"",
                "\"name\":\"Server THB\"",
            )
            .replace(
                "\"status\":\"draft\",\"version\":2",
                "\"status\":\"draft\",\"version\":3",
            )
            .replace(
                "\"max_auto_discount_bps\":500",
                "\"max_auto_discount_bps\":900",
            )
            .replace("\"price_minor\":19900", "\"price_minor\":21000");
        let posts: VecDeque<(u16, String)> = vec![
            (
                409,
                r#"{"error":{"code":"PRICE_LIST_CHANGED","message":"The price list changed. Reload and try again."}}"#
                    .to_owned(),
            ),
            (
                200,
                r#"{"data":{"id":"pl1","status":"draft","version":4},"context":{}}"#
                    .to_owned(),
            ),
        ]
        .into_iter()
        .collect();
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            gets: Arc::new(Mutex::new(0)),
            edited: Arc::new(Mutex::new(false)),
            posts: Arc::new(Mutex::new(posts)),
            first: WS_BODY.to_owned(),
            later,
        }
    }

    fn posts(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log
            .lock()
            .expect("log lock")
            .iter()
            .filter(|call| call.0.starts_with("POST"))
            .cloned()
            .collect()
    }

    fn gets(&self) -> usize {
        *self.gets.lock().expect("gets lock")
    }
}

impl Transport for PlStaleRec {
    fn get(
        &self,
        url: &str,
        headers: &[(String, String)],
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        let mut gets = self.gets.lock().expect("gets lock");
        *gets += 1;
        let body = if *self.edited.lock().expect("edited lock") {
            self.later.clone()
        } else {
            self.first.clone()
        };
        Ok(TransportResponse { status: 200, body })
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        *self.edited.lock().expect("edited lock") = true;
        let (status, body) = self
            .posts
            .lock()
            .expect("posts lock")
            .pop_front()
            .unwrap_or(
                (
                    503,
                    r#"{"error":{"code":"COMMERCE_UNAVAILABLE","message":"down"}}"#
                        .to_owned(),
                ),
            );
        Ok(TransportResponse { status, body })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

fn stale_price_list_scenario(root_fn: fn(Root) -> Element, pick_row: bool) {
    dl_install();
    let rec = PlStaleRec::new();
    let port = http(rec.clone());
    let root = Root {
        port: Arc::new(port),
        slug: "acme".to_owned(),
        id: "pl1".to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(root_fn, root);
    let mut tree = DlTree::new();
    tree.apply(dom.rebuild_to_vec());
    dl_pump(&mut dom, &mut tree);
    if pick_row {
        let label = tree
            .live()
            .into_iter()
            .find(|idx| {
                tree.els[*idx].tag == "button"
                    && tree.text_of(*idx).contains("Standard THB")
            })
            .map(|idx| tree.text_of(idx))
            .expect("price list row button");
        dl_press(&mut dom, &mut tree, label.trim());
        dl_pump(&mut dom, &mut tree);
    }
    assert!(
        tree.text().contains("Edit draft price list"),
        "draft editor missing:\n{}",
        tree.text()
    );
    dl_fill(
        &mut dom,
        &mut tree,
        "aria-label",
        "Price-list name",
        "My unsaved name",
    );
    dl_fill(
        &mut dom,
        &mut tree,
        "aria-label",
        "Price-list discount limit in basis points",
        "750",
    );
    dl_press(&mut dom, &mut tree, "Save draft");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 1, "stale save count: {posts:?}");
    assert!(
        posts[0].1.ends_with("/sales/pricing/pl1/edit"),
        "{}",
        posts[0].1
    );
    assert!(
        posts[0].0.contains("\"expectedVersion\":2"),
        "{}",
        posts[0].0
    );
    assert!(
        posts[0].0.contains("\"name\":\"My unsaved name\""),
        "{}",
        posts[0].0
    );
    assert!(
        posts[0].0.contains("\"maxAutoDiscountBps\":750"),
        "{}",
        posts[0].0
    );
    assert!(
        header(&posts[0].2, "idempotency-key").is_some_and(|key| !key.is_empty()),
        "missing edit key"
    );
    assert!(
        rec.gets() >= 2,
        "conflict did not reload workspace: {}",
        rec.gets()
    );
    assert!(
        tree.text().contains("Server THB"),
        "reloaded server name missing:\n{}",
        tree.text()
    );
    assert!(
        tree.text().contains("The price list changed. Reload and try again."),
        "conflict text missing:\n{}",
        tree.text()
    );
    assert!(
        tree.text().contains("Edit draft price list"),
        "draft editor lost after conflict:\n{}",
        tree.text()
    );
    dl_press(&mut dom, &mut tree, "Save draft");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 2, "save after reload count: {posts:?}");
    assert!(
        posts[1].0.contains("\"expectedVersion\":3"),
        "{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("\"name\":\"My unsaved name\""),
        "draft name lost:\n{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("\"maxAutoDiscountBps\":750"),
        "draft bps lost:\n{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("\"price\":\"199.00\""),
        "draft item price lost:\n{}",
        posts[1].0
    );
    assert!(
        !posts[1].0.contains("\"price\":\"210.00\""),
        "reload overwrote draft items:\n{}",
        posts[1].0
    );
    assert!(
        !posts[1].0.contains("Server THB"),
        "reload overwrote draft name:\n{}",
        posts[1].0
    );
    assert!(
        tree.text().contains("Done — now draft (version 4)."),
        "save at current version missing:\n{}",
        tree.text()
    );
}

#[test]
fn rendered_pricing_record_stale_save_reloads_preserving_draft() {
    stale_price_list_scenario(pricing_record_root, false);
}

#[test]
fn rendered_pricing_list_stale_save_reloads_preserving_draft() {
    stale_price_list_scenario(pricing_list_root, true);
}

fn dl_fill_price_reason(dom: &mut VirtualDom, tree: &mut DlTree, value: &str) {
    let node = tree
        .live()
        .into_iter()
        .find(|&idx| {
            tree.els[idx].tag == "textarea"
                && (tree.els[idx].attrs.get("aria-label")
                    == Some(&"Price-list decision reason".to_owned())
                    || tree.els[idx].attrs.get("aria_label")
                        == Some(&"Price-list decision reason".to_owned()))
        })
        .expect("price-list decision reason");
    let id = tree.id_of(node);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(DlFormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
    dl_pump(dom, tree);
}

#[test]
fn rendered_pricing_record_stale_decide_reloads_preserving_reason() {
    dl_install();
    let rec = PlStaleRec::new();
    {
        let mut queue = rec.posts.lock().expect("posts lock");
        queue.clear();
        queue.push_back((
            409,
            r#"{"error":{"code":"PRICE_LIST_CHANGED","message":"The price list changed. Reload and try again."}}"#
                .to_owned(),
        ));
        queue.push_back((
            200,
            r#"{"data":{"id":"pl1","status":"active","version":4},"context":{}}"#.to_owned(),
        ));
    }
    let port = http(rec.clone());
    let root = Root {
        port: Arc::new(port),
        slug: "acme".to_owned(),
        id: "pl1".to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(pricing_record_root, root);
    let mut tree = DlTree::new();
    tree.apply(dom.rebuild_to_vec());
    dl_pump(&mut dom, &mut tree);
    dl_fill_price_reason(&mut dom, &mut tree, "Ready to activate now");
    dl_press(&mut dom, &mut tree, "Activate price list");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 1, "stale decide count: {posts:?}");
    assert!(posts[0].1.ends_with("/sales/pricing/pl1"), "{}", posts[0].1);
    assert!(
        posts[0].0.contains("\"expectedVersion\":2"),
        "{}",
        posts[0].0
    );
    assert!(posts[0].0.contains("\"action\":\"activate\""), "{}", posts[0].0);
    assert!(posts[0].0.contains("Ready to activate now"), "{}", posts[0].0);
    assert!(
        rec.gets() >= 2,
        "conflict did not reload workspace: {}",
        rec.gets()
    );
    assert!(
        tree.text().contains("Server THB"),
        "reloaded server name missing:\n{}",
        tree.text()
    );
    assert!(
        tree
            .text()
            .contains("The price list changed. Reload and try again."),
        "conflict text missing:\n{}",
        tree.text()
    );
    dl_press(&mut dom, &mut tree, "Activate price list");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 2, "decide after reload count: {posts:?}");
    assert!(
        posts[1].0.contains("\"expectedVersion\":3"),
        "{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("Ready to activate now"),
        "decision reason lost:\n{}",
        posts[1].0
    );
    assert!(
        tree.text().contains("Done — now active (version 4)."),
        "decide at current version missing:\n{}",
        tree.text()
    );
}

#[test]
fn rendered_pricing_record_stale_decide_reloads_preserving_draft() {
    dl_install();
    let rec = PlStaleRec::new();
    let port = http(rec.clone());
    let root = Root {
        port: Arc::new(port),
        slug: "acme".to_owned(),
        id: "pl1".to_owned(),
        section: String::new(),
    };
    let mut dom = VirtualDom::new_with_props(pricing_record_root, root);
    let mut tree = DlTree::new();
    tree.apply(dom.rebuild_to_vec());
    dl_pump(&mut dom, &mut tree);
    assert!(
        tree.text().contains("Edit draft price list"),
        "draft editor missing:\n{}",
        tree.text()
    );
    dl_fill(
        &mut dom,
        &mut tree,
        "aria-label",
        "Price-list name",
        "My unsaved name",
    );
    dl_fill(
        &mut dom,
        &mut tree,
        "aria-label",
        "Price-list discount limit in basis points",
        "750",
    );
    dl_fill_price_reason(&mut dom, &mut tree, "Ready to activate now");
    dl_press(&mut dom, &mut tree, "Activate price list");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 1, "stale decide count: {posts:?}");
    assert!(posts[0].1.ends_with("/sales/pricing/pl1"), "{}", posts[0].1);
    assert!(
        posts[0].0.contains("\"expectedVersion\":2"),
        "{}",
        posts[0].0
    );
    assert!(
        rec.gets() >= 2,
        "conflict did not reload workspace: {}",
        rec.gets()
    );
    assert!(
        tree.text().contains("Server THB"),
        "reloaded server name missing:\n{}",
        tree.text()
    );
    assert!(
        tree
            .text()
            .contains("The price list changed. Reload and try again."),
        "conflict text missing:\n{}",
        tree.text()
    );
    dl_press(&mut dom, &mut tree, "Save draft");
    dl_pump(&mut dom, &mut tree);
    let posts = rec.posts();
    assert_eq!(posts.len(), 2, "save after decide conflict count: {posts:?}");
    assert!(posts[1].1.ends_with("/sales/pricing/pl1/edit"), "{}", posts[1].1);
    assert!(
        posts[1].0.contains("\"expectedVersion\":3"),
        "{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("\"name\":\"My unsaved name\""),
        "draft name lost:\n{}",
        posts[1].0
    );
    assert!(
        posts[1].0.contains("\"maxAutoDiscountBps\":750"),
        "draft bps lost:\n{}",
        posts[1].0
    );
    assert!(posts[1].0.contains("\"price\":\"199.00\""), "draft item price lost:\n{}", posts[1].0);
    assert!(
        !posts[1].0.contains("\"price\":\"210.00\""),
        "reload overwrote draft items:\n{}",
        posts[1].0
    );
    assert!(
        !posts[1].0.contains("Server THB"),
        "reload overwrote draft name:\n{}",
        posts[1].0
    );
    assert!(
        tree.text().contains("Done — now draft (version 4)."),
        "save at current version missing:\n{}",
        tree.text()
    );
}
