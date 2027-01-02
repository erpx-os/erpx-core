use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, origin_of, setting};
use super::company_selector::stored_company_selector;
use super::{
    CandidateView, CrmPort, EngagementPort, LeadRecordView, SalesRecord, blocked_transport,
    client_transport, customer_strip_base, held_context, live_at, with_selector_header,
};

#[cfg(not(target_arch = "wasm32"))]
use super::require_safe_url;

#[cfg(target_arch = "wasm32")]
use super::role_choice::role_next;

#[derive(Clone)]
pub(super) struct SalesPort(pub(super) Arc<dyn erpx_sales_product_ui::SalesPort>);

impl PartialEq for SalesPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn sales_context_user(
    held: Option<&erpx_client::Context>,
    work: Option<&erpx_client::WorkContext>,
    blocked: bool,
    now: i64,
) -> Option<String> {
    let context = held?;
    let work = work?;
    if blocked || !live_at(work, now)
        || work.company_id() != Some(context.company())
        || work.branch_slug() != context.branch()
        || work.department_slug() != context.department()
    {
        return None;
    }
    work.user_id().map(str::to_owned)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn sales_native_origin(base: &str, anchor: &str) -> Option<String> {
    let origin = origin_of(base)?;
    if origin != anchor || require_safe_url(base).is_err() {
        return None;
    }
    Some(origin)
}

pub(super) fn live_sales_port(held: Option<erpx_client::Context>, user_id: Option<String>) -> SalesPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let (headers, transport) = {
        let mut headers = headers;
        match sales_native_origin(&base, &anchor) {
            Some(origin) => {
                if let Some((_, authority)) = origin.split_once("://") {
                    headers.push(("host".to_owned(), authority.to_owned()));
                }
                headers.push(("origin".to_owned(), origin));
                (headers, transport)
            }
            None => (headers, blocked_transport("invalid sales origin".to_owned())),
        }
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let mut http = erpx_sales_product_ui::HttpSalesPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
        if let Some(user_id) = user_id {
            http = http.with_context_user(user_id);
        }
    }
    SalesPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SalesScreen {
    Home,
    Quotes,
    Quote,
    Orders,
    Order,
    Pricing,
    Price,
    Services,
    Followups,
    Followup,
    Today,
    Pipeline,
    Reports,
    Notes,
    Posting,
    Notifications,
    Notification,
    InitialStock,
    InitialStockRecord,
    Customers,
    Returns,
    Settlement,
    CustomerIdentityReviews,
    CustomerDuplicateReviews,
}

pub(super) fn sales_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn sales_id_trims_and_rejects_empty() {
    assert_eq!(sales_id("  QT-1  "), Some("QT-1".to_owned()));
    assert_eq!(sales_id(""), None);
    assert_eq!(sales_id("   "), None);
}

#[cfg(test)]
#[test]
fn sales_order_target_keeps_actual_order_on_exact_host_contract() {
    for (raw, expected) in [
        (
            "/holdings/acme/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/customers-sales/sales/documents/sales/o1",
        ),
        (
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
        ),
        (
            "/holdings/acme/@record/customers-sales/sales/documents/sales/o1/overview?recordSection=overview",
            "/holdings/acme/@record/customers-sales/sales/documents/sales/o1/overview?recordSection=overview",
        ),
        (
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/documents/sales/o1",
        ),
        (
            "/holdings/acme/departments/ops/@record/customers-sales/sales/documents/sales/o%2D1",
            "/holdings/acme/departments/ops/@record/customers-sales/sales/documents/sales/o%2D1",
        ),
        (
            "/dom/holdings/acme/customers-sales/sales/documents/sales/o1",
            "/holdings/acme/customers-sales/sales/documents/sales/o1",
        ),
        (
            "/blitz/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview",
        ),
    ] {
        assert_eq!(sales_order_target("acme", raw), Some(expected.to_owned()), "{raw}");
    }
    assert_eq!(
        sales_order_target(
            "acme",
            "  /holdings/acme/customers-sales/sales/documents/sales/o1  "
        ),
        Some("/holdings/acme/customers-sales/sales/documents/sales/o1".to_owned())
    );
}

#[cfg(test)]
#[test]
fn sales_order_target_fails_closed_off_exact_host_contract() {
    for (slug, raw) in [
        ("acme", "/holdings/northstar/customers-sales/sales/documents/sales/o1"),
        ("acme", "/customers-sales/sales/documents/sales/o1"),
        ("acme", "/holdings/acme/customers-sales/sales/documents/quote/q1"),
        ("acme", "/holdings/acme/customers-sales/sales/documents/sales/o1/history"),
        (
            "acme",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview/extra",
        ),
        (
            "acme",
            "/holdings/acme/customers-sales/sales/documents/sales/o1?recordSection=history",
        ),
        ("acme", "/holdings/acme/customers-sales/sales/documents/sales/"),
        ("acme", "/holdings/acme/customers-sales/sales/documents/sales/%2e%2e"),
        ("acme", "/holdings/acme/services/assets/register/a1"),
        ("acme", "/customer-portal/acme?order=binding-1"),
        (
            "acme",
            "/holdings/acme/departments/ops/branches/main/customers-sales/sales/documents/sales/o1",
        ),
        ("acme", "/"),
        ("acme", ""),
    ] {
        assert_eq!(sales_order_target(slug, raw), None, "{raw}");
    }
}

#[cfg(test)]
#[test]
fn sales_order_deep_link_view_routes_validated_location_into_product() {
    let source = include_str!("sales.rs");
    assert!(source.contains("fn sales_order_target(slug: &str, raw: &str) -> Option<String>"));
    assert!(source.contains("erpx_sales_product_ui::sales_order_deep_link(Some(stripped), slug)"));
    assert!(source.contains("setting(\"ERPX_SALES_ROUTE\")"));
    assert!(source.contains("sales_raw_route().and_then(|raw| sales_order_target(&slug, &raw))"));
    assert!(source.contains("erpx_sales_product_ui::SalesOrderDeepLink(port.0, slug, target)"));
    assert!(source.contains(
        "SalesOrderDeepLinkView { port: port.clone(), slug: slug.clone(), target: target.clone() }"
    ));
    assert!(source.contains("erpx_portal_product_ui::PortalHomeDeepLink(port.0, slug, target)"));
}

pub(super) fn sales_order_target(slug: &str, raw: &str) -> Option<String> {
    let stripped = customer_strip_base(raw.trim());
    match erpx_sales_product_ui::sales_order_deep_link(Some(stripped), slug) {
        Some(_) => Some(stripped.to_owned()),
        None => None,
    }
}

pub(super) fn sales_raw_route() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        Some(role_next())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        setting("ERPX_SALES_ROUTE")
    }
}

#[component]
pub(super) fn SalesHomeView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesHome(port.0, slug)
}

#[component]
pub(super) fn QuoteListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::QuoteList(port.0, slug)
}

#[component]
pub(super) fn QuoteRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::QuoteRecord(port.0, slug, id)
}

#[component]
pub(super) fn SalesQuoteRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::screens::SalesQuoteRecord(port.0, slug, id, "overview".to_owned())
}

#[component]
pub(super) fn EcommerceListingRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::EcommerceListingRecord(port.0, slug, id)
}

#[component]
pub(super) fn EcommerceCartRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::screens::EcommerceCartRecord(port.0, slug, id)
}

#[component]
pub(super) fn EcommerceChannelRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::screens::EcommerceChannelRecord(port.0, slug, id)
}

#[component]
pub(super) fn CampaignSourcesRecordView(port: SalesPort, slug: String, id: String, source: String) -> Element {
    erpx_sales_product_ui::screens::SalesCampaignSourcesRecord(
        port.0,
        slug,
        id,
        source,
        "overview".to_owned(),
    )
}

#[component]
pub(super) fn OrderListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::OrderList(port.0, slug)
}

#[component]
pub(super) fn OrderRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::OrderRecord(port.0, slug, id)
}

#[component]
pub(super) fn SalesOrderRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::screens::SalesOrderRecord(port.0, slug, id, "overview".to_owned())
}

#[component]
pub(super) fn SalesOrderDeepLinkView(port: SalesPort, slug: String, target: String) -> Element {
    erpx_sales_product_ui::SalesOrderDeepLink(port.0, slug, target)
}

#[component]
pub(super) fn PricingListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::PricingList(port.0, slug)
}

#[component]
pub(super) fn PricingRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::PricingRecord(port.0, slug, id)
}

#[component]
pub(super) fn ServiceCatalogueView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::ServiceCatalogue(port.0, slug)
}

#[component]
pub(super) fn FollowupListView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::FollowupList(port.0, slug)
}

#[component]
pub(super) fn FollowupRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::FollowupRecord(port.0, slug, id)
}

#[component]
pub(super) fn SalesTodayView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesToday(port.0, slug)
}

#[component]
pub(super) fn SalesPipelineView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesPipeline(port.0, slug)
}

#[component]
pub(super) fn SalesReportsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesReports(port.0, slug)
}

#[component]
pub(super) fn DocumentNotesView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::DocumentNotes(port.0, slug, id)
}

#[component]
pub(super) fn PostingSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::PostingSettings(port.0, slug)
}

#[component]
pub(super) fn NotificationSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::NotificationSettings(port.0, slug)
}

#[component]
pub(super) fn NotificationRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::NotificationRecord(port.0, slug, id)
}

#[component]
pub(super) fn InitialStockSettingsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::InitialStockSettings(port.0, slug)
}

#[component]
pub(super) fn InitialStockRecordView(port: SalesPort, slug: String, id: String) -> Element {
    erpx_sales_product_ui::InitialStockRecord(port.0, slug, id)
}

#[component]
pub(super) fn SalesCustomersView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesCustomers(port.0, slug)
}

#[component]
pub(super) fn SalesCustomerRecordView(port: SalesPort, slug: String, id: String, section: String) -> Element {
    erpx_sales_product_ui::SalesCustomerRecord(port.0, slug, id, section)
}

#[component]
pub(super) fn SalesCustomerIdentityReviewsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::screens::SalesCustomerIdentityReviews(port.0, slug)
}

#[component]
pub(super) fn SalesCustomerDuplicateReviewsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::screens::SalesCustomerDuplicateReviews(port.0, slug)
}

#[component]
pub(super) fn SalesReturnsView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::SalesReturns(port.0, slug)
}

#[component]
pub(super) fn InvoiceSettlementView(port: SalesPort, slug: String) -> Element {
    erpx_sales_product_ui::InvoiceSettlement(port.0, slug)
}

#[component]
pub(super) fn SalesPanel(port: SalesPort, crm: CrmPort, engagement: EngagementPort, candidate_read: bool, candidate_cost: bool, slug: String, record: Option<SalesRecord>) -> Element {
    let mut screen = use_signal(|| SalesScreen::Home);
    let mut quote_text = use_signal(String::new);
    let mut quote_id = use_signal(|| None::<String>);
    let mut order_text = use_signal(String::new);
    let mut order_id = use_signal(|| None::<String>);
    let mut price_text = use_signal(String::new);
    let mut price_id = use_signal(|| None::<String>);
    let mut followup_text = use_signal(String::new);
    let mut followup_id = use_signal(|| None::<String>);
    let mut notes_text = use_signal(String::new);
    let mut notes_id = use_signal(|| None::<String>);
    let mut notification_text = use_signal(String::new);
    let mut notification_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(String::new);
    let mut stock_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let quote_value = quote_text.read().clone();
    let order_value = order_text.read().clone();
    let price_value = price_text.read().clone();
    let followup_value = followup_text.read().clone();
    let notes_value = notes_text.read().clone();
    let notification_value = notification_text.read().clone();
    let stock_value = stock_text.read().clone();
    let quote = quote_id.read().clone();
    let order = order_id.read().clone();
    let price = price_id.read().clone();
    let followup = followup_id.read().clone();
    let notes = notes_id.read().clone();
    let notification = notification_id.read().clone();
    let stock = stock_id.read().clone();
    let sales_target = sales_raw_route().and_then(|raw| sales_order_target(&slug, &raw));
    let sales_deep_id = sales_target
        .as_deref()
        .and_then(|target| erpx_sales_product_ui::sales_order_deep_link(Some(target), &slug));
    let sales_deep_link =
        sales_target.filter(|_| !(now == SalesScreen::Order && order == sales_deep_id));
    rsx! {
        section { class: "fx-card", aria_label: "Sales",
            nav { class: "fx-tiles", aria_label: "Sales screens",
                button {
                    class: if now == SalesScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Home { "true" } else { "false" },
                    aria_label: "Open sales home",
                    onclick: move |_| screen.set(SalesScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Quotes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Quotes { "true" } else { "false" },
                    aria_label: "Open quotations",
                    onclick: move |_| screen.set(SalesScreen::Quotes),
                    span { class: "fx-tile-label", "Quotations" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Quote { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Quote { "true" } else { "false" },
                    aria_label: "Open quotation",
                    onclick: move |_| screen.set(SalesScreen::Quote),
                    span { class: "fx-tile-label", "Quotation" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Orders { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Orders { "true" } else { "false" },
                    aria_label: "Open sales orders",
                    onclick: move |_| screen.set(SalesScreen::Orders),
                    span { class: "fx-tile-label", "Sales orders" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Order { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Order { "true" } else { "false" },
                    aria_label: "Open sales order",
                    onclick: move |_| screen.set(SalesScreen::Order),
                    span { class: "fx-tile-label", "Sales order" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Pricing { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Pricing { "true" } else { "false" },
                    aria_label: "Open pricing",
                    onclick: move |_| screen.set(SalesScreen::Pricing),
                    span { class: "fx-tile-label", "Pricing" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Price { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Price { "true" } else { "false" },
                    aria_label: "Open price list",
                    onclick: move |_| screen.set(SalesScreen::Price),
                    span { class: "fx-tile-label", "Price list" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Services { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Services { "true" } else { "false" },
                    aria_label: "Open services",
                    onclick: move |_| screen.set(SalesScreen::Services),
                    span { class: "fx-tile-label", "Services" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Followups { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Followups { "true" } else { "false" },
                    aria_label: "Open follow-ups",
                    onclick: move |_| screen.set(SalesScreen::Followups),
                    span { class: "fx-tile-label", "Follow-ups" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Followup { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Followup { "true" } else { "false" },
                    aria_label: "Open follow-up",
                    onclick: move |_| screen.set(SalesScreen::Followup),
                    span { class: "fx-tile-label", "Follow-up" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Today { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Today { "true" } else { "false" },
                    aria_label: "Open sales today",
                    onclick: move |_| screen.set(SalesScreen::Today),
                    span { class: "fx-tile-label", "Today" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Pipeline { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Pipeline { "true" } else { "false" },
                    aria_label: "Open sales pipeline",
                    onclick: move |_| screen.set(SalesScreen::Pipeline),
                    span { class: "fx-tile-label", "Pipeline" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Reports { "true" } else { "false" },
                    aria_label: "Open sales reports",
                    onclick: move |_| screen.set(SalesScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Notes { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notes { "true" } else { "false" },
                    aria_label: "Open document notes",
                    onclick: move |_| screen.set(SalesScreen::Notes),
                    span { class: "fx-tile-label", "Document notes" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Posting { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Posting { "true" } else { "false" },
                    aria_label: "Open posting settings",
                    onclick: move |_| screen.set(SalesScreen::Posting),
                    span { class: "fx-tile-label", "Posting settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Notifications { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notifications { "true" } else { "false" },
                    aria_label: "Open customer delivery notifications",
                    onclick: move |_| screen.set(SalesScreen::Notifications),
                    span { class: "fx-tile-label", "Notifications" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Notification { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Notification { "true" } else { "false" },
                    aria_label: "Open customer notification",
                    onclick: move |_| screen.set(SalesScreen::Notification),
                    span { class: "fx-tile-label", "Notification" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::InitialStock { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::InitialStock { "true" } else { "false" },
                    aria_label: "Open initial stock settings",
                    onclick: move |_| screen.set(SalesScreen::InitialStock),
                    span { class: "fx-tile-label", "Initial stock settings" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::InitialStockRecord { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::InitialStockRecord { "true" } else { "false" },
                    aria_label: "Open initial stock count",
                    onclick: move |_| screen.set(SalesScreen::InitialStockRecord),
                    span { class: "fx-tile-label", "Initial stock count" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Customers { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Customers { "true" } else { "false" },
                    aria_label: "Open customers",
                    onclick: move |_| screen.set(SalesScreen::Customers),
                    span { class: "fx-tile-label", "Customers" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Returns { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Returns { "true" } else { "false" },
                    aria_label: "Open returns",
                    onclick: move |_| screen.set(SalesScreen::Returns),
                    span { class: "fx-tile-label", "Returns" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::Settlement { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::Settlement { "true" } else { "false" },
                    aria_label: "Open invoice settlement",
                    onclick: move |_| screen.set(SalesScreen::Settlement),
                    span { class: "fx-tile-label", "Invoice settlement" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::CustomerIdentityReviews { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::CustomerIdentityReviews { "true" } else { "false" },
                    aria_label: "Open customer identity reviews",
                    onclick: move |_| screen.set(SalesScreen::CustomerIdentityReviews),
                    span { class: "fx-tile-label", "Customer identity reviews" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == SalesScreen::CustomerDuplicateReviews { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == SalesScreen::CustomerDuplicateReviews { "true" } else { "false" },
                    aria_label: "Open customer duplicate reviews",
                    onclick: move |_| screen.set(SalesScreen::CustomerDuplicateReviews),
                    span { class: "fx-tile-label", "Customer duplicate reviews" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                SalesScreen::Home => rsx! {
                    SalesHomeView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Quotes => rsx! {
                    QuoteListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Quote => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{quote_value}",
                            placeholder: "Quotation number or ID",
                            aria_label: "Quotation number or ID",
                            oninput: move |evt| quote_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&quote_value).is_none(),
                            onclick: move |_| quote_id.set(sales_id(&quote_text.read())),
                            "Open quotation"
                        }
                    }
                    if let Some(id) = &quote {
                        div { key: "{id}",
                            QuoteRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a quotation number or ID to open the quotation." }
                    }
                },
                SalesScreen::Orders => rsx! {
                    OrderListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Order => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{order_value}",
                            placeholder: "Sales order number or ID",
                            aria_label: "Sales order number or ID",
                            oninput: move |evt| order_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&order_value).is_none(),
                            onclick: move |_| order_id.set(sales_id(&order_text.read())),
                            "Open sales order"
                        }
                    }
                    if let Some(id) = &order {
                        div { key: "{id}",
                            OrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sales order number or ID to open the sales order." }
                    }
                },
                SalesScreen::Pricing => rsx! {
                    PricingListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Price => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{price_value}",
                            placeholder: "Price list number or ID",
                            aria_label: "Price list number or ID",
                            oninput: move |evt| price_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&price_value).is_none(),
                            onclick: move |_| price_id.set(sales_id(&price_text.read())),
                            "Open price list"
                        }
                    }
                    if let Some(id) = &price {
                        div { key: "{id}",
                            PricingRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a price list number or ID to open the price list." }
                    }
                },
                SalesScreen::Services => rsx! {
                    ServiceCatalogueView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Followups => rsx! {
                    FollowupListView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Followup => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{followup_value}",
                            placeholder: "Follow-up number or ID",
                            aria_label: "Follow-up number or ID",
                            oninput: move |evt| followup_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&followup_value).is_none(),
                            onclick: move |_| followup_id.set(sales_id(&followup_text.read())),
                            "Open follow-up"
                        }
                    }
                    if let Some(id) = &followup {
                        div { key: "{id}",
                            FollowupRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a follow-up number or ID to open the follow-up." }
                    }
                },
                SalesScreen::Today => rsx! {
                    SalesTodayView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Pipeline => rsx! {
                    SalesPipelineView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Reports => rsx! {
                    SalesReportsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notes => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notes_value}",
                            placeholder: "Sales order number or ID",
                            aria_label: "Sales order number or ID",
                            oninput: move |evt| notes_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&notes_value).is_none(),
                            onclick: move |_| notes_id.set(sales_id(&notes_text.read())),
                            "Open document notes"
                        }
                    }
                    if let Some(id) = &notes {
                        div { key: "{id}",
                            DocumentNotesView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a sales order number or ID to open the document notes." }
                    }
                },
                SalesScreen::Posting => rsx! {
                    PostingSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notifications => rsx! {
                    NotificationSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Notification => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{notification_value}",
                            placeholder: "Notification number or ID",
                            aria_label: "Notification number or ID",
                            oninput: move |evt| notification_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&notification_value).is_none(),
                            onclick: move |_| notification_id.set(sales_id(&notification_text.read())),
                            "Open notification"
                        }
                    }
                    if let Some(id) = &notification {
                        div { key: "{id}",
                            NotificationRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a notification number or ID to open the notification." }
                    }
                },
                SalesScreen::InitialStock => rsx! {
                    InitialStockSettingsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::InitialStockRecord => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{stock_value}",
                            placeholder: "Initial stock number or ID",
                            aria_label: "Initial stock number or ID",
                            oninput: move |evt| stock_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: sales_id(&stock_value).is_none(),
                            onclick: move |_| stock_id.set(sales_id(&stock_text.read())),
                            "Open initial stock count"
                        }
                    }
                    if let Some(id) = &stock {
                        div { key: "{id}",
                            InitialStockRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an initial stock number or ID to open the initial stock count." }
                    }
                },
                SalesScreen::Customers => rsx! {
                    SalesCustomersView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Returns => rsx! {
                    SalesReturnsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::Settlement => rsx! {
                    InvoiceSettlementView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::CustomerIdentityReviews => rsx! {
                    SalesCustomerIdentityReviewsView { port: port.clone(), slug: slug.clone() }
                },
                SalesScreen::CustomerDuplicateReviews => rsx! {
                    SalesCustomerDuplicateReviewsView { port: port.clone(), slug: slug.clone() }
                },
            }
            match &record {
                Some(SalesRecord::Quote(id)) if !(now == SalesScreen::Quote && quote.as_ref() == Some(id)) => rsx! {
                    div { key: "sales-record-quote-{slug}-{id}",
                        SalesQuoteRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Order(id)) if sales_deep_id.is_none() && !(now == SalesScreen::Order && order.as_ref() == Some(id)) => rsx! {
                    div { key: "sales-record-order-{slug}-{id}",
                        SalesOrderRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Price(id)) if !(now == SalesScreen::Price && price.as_ref() == Some(id)) => rsx! {
                    div { key: "sales-record-price-{slug}-{id}",
                        PricingRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Followup(id)) if !(now == SalesScreen::Followup && followup.as_ref() == Some(id)) => rsx! {
                    div { key: "sales-record-followup-{slug}-{id}",
                        FollowupRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Notes(id)) if !(now == SalesScreen::Notes && notes.as_ref() == Some(id)) => rsx! {
                    div { key: "sales-record-notes-{slug}-{id}",
                        DocumentNotesView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Listing(id)) => rsx! {
                    div { key: "sales-record-listing-{slug}-{id}",
                        EcommerceListingRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Cart(id)) => rsx! {
                    div { key: "sales-record-cart-{slug}-{id}",
                        EcommerceCartRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Channel(id)) => rsx! {
                    div { key: "sales-record-channel-{slug}-{id}",
                        EcommerceChannelRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                    }
                },
                Some(SalesRecord::Campaign(id, source)) => rsx! {
                    div { key: "sales-record-campaign-{slug}-{id}-{source}",
                        CampaignSourcesRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), source: source.clone() }
                    }
                },
                Some(SalesRecord::Lead(id)) => rsx! {
                    div { key: "sales-record-lead-{slug}-{id}",
                        LeadRecordView { port: crm.clone(), slug: slug.clone(), id: id.clone() }
                    }
                    if candidate_read {
                        div { key: "sales-record-candidate-{slug}-{id}",
                            CandidateView { port: crm.clone(), engagement: engagement.clone(), slug: slug.clone(), id: id.clone(), candidate_cost }
                        }
                    }
                },
                Some(SalesRecord::Party(id, section)) => rsx! {
                    div { key: "sales-record-party-{slug}-{id}-{section}",
                        SalesCustomerRecordView { port: port.clone(), slug: slug.clone(), id: id.clone(), section: section.clone() }
                    }
                },
                Some(SalesRecord::CustomerIdentityReviews) if now != SalesScreen::CustomerIdentityReviews => rsx! {
                    div { key: "sales-record-customer-identity-reviews-{slug}",
                        SalesCustomerIdentityReviewsView { port: port.clone(), slug: slug.clone() }
                    }
                },
                Some(SalesRecord::CustomerDuplicateReviews) if now != SalesScreen::CustomerDuplicateReviews => rsx! {
                    div { key: "sales-record-customer-duplicate-reviews-{slug}",
                        SalesCustomerDuplicateReviewsView { port: port.clone(), slug: slug.clone() }
                    }
                },
                Some(SalesRecord::Services) if now != SalesScreen::Services => rsx! {
                    div { key: "sales-record-services-{slug}",
                        ServiceCatalogueView { port: port.clone(), slug: slug.clone() }
                    }
                },
                _ => rsx! {},
            }
            if let Some(target) = &sales_deep_link {
                div { key: "sales-deep-link-order-{slug}-{target}",
                    SalesOrderDeepLinkView { port: port.clone(), slug: slug.clone(), target: target.clone() }
                }
            }
        }
    }
}
