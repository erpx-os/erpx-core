use std::sync::Arc;

use dioxus::prelude::*;
use erpx_sales_product_ui::{
    DocumentNotes, FollowupList, FollowupRecord, HttpSalesPort, InitialStockRecord,
    InitialStockSettings, InvoiceSettlement, NotificationRecord, NotificationSettings, OrderList,
    OrderRecord, PostingSettings, PricingList, PricingRecord, QuoteList, QuoteRecord,
    SalesCustomerRecord, SalesCustomers, SalesHome, SalesPipeline, SalesPort, SalesReports,
    SalesReturns, SalesToday, ServiceCatalogue,
};

use erpx_sales_product_ui::screens::{
    EcommerceCartRecord, EcommerceList, EcommerceListingRecord, SalesCampaignSourcesRecord,
    SalesCustomerIdentityReviews, SalesMarketing,
};

use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn SalesPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn stamp(key: &mut String, value: &str) {
    key.push_str(&value.len().to_string());
    key.push(':');
    key.push_str(value);
    key.push('|');
}

fn tenant_key(context: &erpx_client::Context) -> String {
    let mut key = String::new();
    stamp(&mut key, context.company());
    stamp(&mut key, context.assignment());
    stamp(&mut key, &context.revision().to_string());
    stamp(&mut key, &context.assignment_version().to_string());
    stamp(&mut key, context.branch().unwrap_or_default());
    stamp(&mut key, context.department().unwrap_or_default());
    key
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> Scope {
    Scope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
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
    Customers,
    CustomerIdentityReviews,
    Customer,
    Returns,
    Settlement,
    PostingSettings,
    SalesToday,
    DocumentNotes,
    InitialStockRecord,
    InitialStockSettings,
    NotificationRecord,
    NotificationSettings,
    SalesPipeline,
    SalesReports,
    CampaignSources,
    Marketing,
    EcommerceListing,
    EcommerceCart,
    EcommerceList,
}

impl Screen {
    fn all() -> [Screen; 29] {
        [
            Screen::Home,
            Screen::Quotes,
            Screen::Quote,
            Screen::Orders,
            Screen::Order,
            Screen::Pricing,
            Screen::Price,
            Screen::Services,
            Screen::Followups,
            Screen::Followup,
            Screen::Customers,
            Screen::CustomerIdentityReviews,
            Screen::Customer,
            Screen::Returns,
            Screen::Settlement,
            Screen::PostingSettings,
            Screen::SalesToday,
            Screen::DocumentNotes,
            Screen::InitialStockRecord,
            Screen::InitialStockSettings,
            Screen::NotificationRecord,
            Screen::NotificationSettings,
            Screen::SalesPipeline,
            Screen::SalesReports,
            Screen::CampaignSources,
            Screen::Marketing,
            Screen::EcommerceListing,
            Screen::EcommerceCart,
            Screen::EcommerceList,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "sal-home",
            Screen::Quotes => "sal-quotes",
            Screen::Quote => "sal-quote",
            Screen::Orders => "sal-orders",
            Screen::Order => "sal-order",
            Screen::Pricing => "sal-pricing",
            Screen::Price => "sal-price",
            Screen::Services => "sal-services",
            Screen::Followups => "sal-followups",
            Screen::Followup => "sal-followup",
            Screen::Customers => "sal-customers",
            Screen::CustomerIdentityReviews => "sal-customer-identity-reviews",
            Screen::Customer => "sal-customer",
            Screen::Returns => "sal-returns",
            Screen::Settlement => "sal-settlement",
            Screen::PostingSettings => "sal-posting",
            Screen::SalesToday => "sal-today",
            Screen::DocumentNotes => "sal-notes",
            Screen::InitialStockRecord => "sal-initial-stock-count",
            Screen::InitialStockSettings => "sal-initial-stock",
            Screen::NotificationRecord => "sal-notification",
            Screen::NotificationSettings => "sal-notifications",
            Screen::SalesPipeline => "sal-pipeline",
            Screen::SalesReports => "sal-reports",
            Screen::CampaignSources => "sal-campaign-sources",
            Screen::Marketing => "sal-marketing",
            Screen::EcommerceListing => "sal-ecommerce-listing",
            Screen::EcommerceCart => "sal-ecommerce-cart",
            Screen::EcommerceList => "sal-ecommerce-list",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Quotes => "Quotations",
            Screen::Quote => "Quotation",
            Screen::Orders => "Sales orders",
            Screen::Order => "Sales order",
            Screen::Pricing => "Pricing",
            Screen::Price => "Price list",
            Screen::Services => "Services",
            Screen::Followups => "Follow-ups",
            Screen::Followup => "Follow-up",
            Screen::Customers => "Customers",
            Screen::CustomerIdentityReviews => "Customer identity reviews",
            Screen::Customer => "Customer",
            Screen::Returns => "Returns",
            Screen::Settlement => "Invoice settlement",
            Screen::PostingSettings => "Posting settings",
            Screen::SalesToday => "Today",
            Screen::DocumentNotes => "Document notes",
            Screen::InitialStockRecord => "Initial stock count",
            Screen::InitialStockSettings => "Initial stock settings",
            Screen::NotificationRecord => "Notification",
            Screen::NotificationSettings => "Notifications",
            Screen::SalesPipeline => "Pipeline",
            Screen::SalesReports => "Reports",
            Screen::CampaignSources => "Campaign sources",
            Screen::Marketing => "Marketing",
            Screen::EcommerceListing => "Ecommerce listing",
            Screen::EcommerceCart => "Ecommerce cart",
            Screen::EcommerceList => "Ecommerce carts",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 200
        && !text.contains('/')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn scope_ok(scope: &[&str]) -> bool {
    let core = match scope.last() {
        Some(&"@record") => &scope[..scope.len() - 1],
        _ => scope,
    };
    match core {
        [] => true,
        ["branches", branch] => slug_ok(branch),
        ["departments", department] => slug_ok(department),
        ["branches", branch, "departments", department] => {
            slug_ok(branch) && slug_ok(department)
        }
        _ => false,
    }
}

fn customers_sales_at(parts: &[&str]) -> Option<usize> {
    if parts.len() < 4 || parts[1] != "holdings" {
        return None;
    }
    let at = (3..parts.len()).find(|&index| parts[index] == "customers-sales")?;
    scope_ok(&parts[3..at]).then_some(at)
}

fn path_slug(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "customers-sales"
        && (parts.len() == 4 || parts[4] == "sales")
        && (parts.len() <= 5 || parts[5] == "documents")
        && (parts.len() <= 6 || parts[6] == "quote")
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 5 && parts[0].is_empty() && parts[1] == "holdings" {
        if let Some(root) = customers_sales_at(&parts) {
            if parts[root..] == ["customers-sales", "sales", "pipeline"] {
                return slug_ok(parts[2]).then(|| parts[2].to_owned());
            }
            if parts.get(root + 1) == Some(&"ecommerce")
                && (parts.len() <= root + 2 || parts[root + 2] == "records")
            {
                return slug_ok(parts[2]).then(|| parts[2].to_owned());
            }
        }
    }
    if parts.len() >= 6
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "customers-sales"
        && parts[4] == "customers"
        && parts[5] == "directory"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 7
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[3] == "@record"
        && parts[4] == "customers-sales"
        && parts[5] == "customers"
        && parts[6] == "directory"
    {
        return slug_ok(parts[2]).then(|| parts[2].to_owned());
    }
    if parts.len() >= 5 && parts[0].is_empty() && parts[1] == "holdings" {
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"customers")
                && parts.get(root + 2) == Some(&"reviews")
                && (parts.get(root + 3) == Some(&"duplicates")
                || parts.get(root + 3) == Some(&"identity"))
            {
                return slug_ok(parts[2]).then(|| parts[2].to_owned());
            }
        }
    }
    if parts.len() >= 5 && parts[0].is_empty() && parts[1] == "holdings" {
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"marketing") {
                return slug_ok(parts[2]).then(|| parts[2].to_owned());
            }
        }
    }
    if parts.len() < 3 || !parts[0].is_empty() || parts[1] != "sales" {
        return None;
    }
    slug_ok(parts[2]).then(|| parts[2].to_owned())
}

fn holding_slug(mounted: &str, raw: Option<&str>) -> Option<String> {
    let from_path = raw.and_then(path_slug);
    if slug_ok(mounted) {
        return (from_path.is_none() || from_path.as_deref() == Some(mounted))
            .then(|| mounted.to_owned());
    }
    from_path
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Quote(String),
    Order(String),
    Price(String),
    Followup(String),
    Notes(String),
    InitialStock(String),
    EcommerceListing(String),
    EcommerceCart(String),
    Customer(String, String),
    CampaignSources(String, String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if let Some(root) = customers_sales_at(&parts) {
            if parts[root..] == ["customers-sales", "sales", "pipeline"] {
                if !slug_ok(slug) || parts[2] != slug || section_key_ambiguous(&raw[path.len()..]) {
                    return Entry::Unavailable;
                }
                return if parts[root - 1] == "@record" {
                    Entry::Nav
                } else {
                    Entry::List(Screen::SalesPipeline)
                };
            }
        }
        if parts
            .iter()
            .position(|segment| *segment == "customers-sales")
            .and_then(|root| parts.get(root + 1))
            .is_some_and(|segment| *segment == "ecommerce")
        {
            return entry_for_holding_ecommerce(path, slug, &raw[path.len()..]);
        }
        if parts.len() > 5
            && parts[3] == "customers-sales"
            && parts[4] == "customers"
            && parts[5] == "directory"
        {
            return entry_for_holding_customer(path, slug, &raw[path.len()..]);
        }
        if parts.len() > 6
            && parts[3] == "@record"
            && parts[4] == "customers-sales"
            && parts[5] == "customers"
            && parts[6] == "directory"
        {
            return entry_for_holding_customer(path, slug, &raw[path.len()..]);
        }
        if parts
            .iter()
            .position(|segment| *segment == "customers-sales")
            .and_then(|root| parts.get(root + 1))
            .is_some_and(|segment| *segment == "customers")
            && parts
                .iter()
                .position(|segment| *segment == "customers-sales")
                .and_then(|root| parts.get(root + 2))
                .is_some_and(|segment| *segment == "reviews")
            && parts
                .iter()
                .position(|segment| *segment == "customers-sales")
                .and_then(|root| parts.get(root + 3))
                .is_some_and(|segment| *segment == "duplicates")
        {
            return entry_for_holding_duplicate_review(path, slug, &raw[path.len()..]);
        }
        if parts
            .iter()
            .position(|segment| *segment == "customers-sales")
            .and_then(|root| parts.get(root + 1))
            .is_some_and(|segment| *segment == "customers")
            && parts
                .iter()
                .position(|segment| *segment == "customers-sales")
                .and_then(|root| parts.get(root + 2))
                .is_some_and(|segment| *segment == "reviews")
            && parts
                .iter()
                .position(|segment| *segment == "customers-sales")
                .and_then(|root| parts.get(root + 3))
                .is_some_and(|segment| *segment == "identity")
        {
            return entry_for_holding_identity_review(path, slug, &raw[path.len()..]);
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"marketing") {
                return entry_for_holding_marketing(path, slug, &raw[path.len()..]);
            }
        }
        if parts
            .windows(3)
            .any(|window| matches!(window, ["customers", "reviews", "identity"]))
        {
            return entry_for_holding_identity_review(path, slug, &raw[path.len()..]);
        }
        if parts
            .windows(3)
            .any(|window| matches!(window, ["customers", "reviews", "access"]))
        {
            return Entry::Unavailable;
        }
        return entry_for_holding_quote(path, slug, &raw[path.len()..]);
    }
    if !path.starts_with("/sales/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "sales" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() == 4 && parts[0] == "" && parts[1] == "sales" && parts[2] == slug {
        return match parts[3] {
            "quote" => Entry::List(Screen::Quotes),
            "order" => Entry::List(Screen::Orders),
            "price" => Entry::List(Screen::Pricing),
            "followup" => Entry::List(Screen::Followups),
            _ => Entry::Unavailable,
        };
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "sales" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "quote" => Entry::Link(Link::Quote(id.to_owned())),
        "order" => Entry::Link(Link::Order(id.to_owned())),
        "price" => Entry::Link(Link::Price(id.to_owned())),
        "followup" => Entry::Link(Link::Followup(id.to_owned())),
        "notes" => Entry::Link(Link::Notes(id.to_owned())),
        "initial-stock" => Entry::Link(Link::InitialStock(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn hex_val(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn launch_pct(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_val(*bytes.get(index + 1)?)?;
            let low = hex_val(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn pct_decode(key: &str) -> Vec<u8> {
    let bytes = key.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (
                hex_val(bytes[index + 1]),
                hex_val(bytes[index + 2]),
            ) {
                out.push(high * 16 + low);
                index += 3;
            } else {
                out.push(bytes[index]);
                index += 1;
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    while matches!(out.last(), Some(byte) if *byte <= b' ') {
        out.pop();
    }
    out
}

fn section_key_ambiguous(rest: &str) -> bool {
    rest.split(['?', '#', '&', ';'])
        .filter_map(|pair| pair.split('=').next())
        .any(|key| {
            let bytes = key.as_bytes();
            let malformed = bytes.iter().enumerate().any(|(index, byte)| {
                if *byte != b'%' {
                    return false;
                }
                match (bytes.get(index + 1), bytes.get(index + 2)) {
                    (Some(high), Some(low)) => {
                        hex_val(*high).is_none() || hex_val(*low).is_none()
                    }
                    _ => true,
                }
            });
            let decoded = pct_decode(key);
            let start = decoded
                .iter()
                .position(|byte| *byte > b' ')
                .unwrap_or(decoded.len());
            malformed || decoded[start..].eq_ignore_ascii_case(b"recordsection")
        })
}

fn entry_for_holding_quote(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[3] != "customers-sales" {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == 4 {
        return Entry::Nav;
    }
    if parts[4] != "sales" {
        return Entry::Nav;
    }
    if parts.len() == 5 {
        return Entry::Nav;
    }
    if parts[5] != "documents" {
        return Entry::Unavailable;
    }
    if parts.len() == 6 {
        return Entry::Nav;
    }
    if parts[6] != "quote" {
        return Entry::Nav;
    }
    if parts.len() == 7 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        return Entry::List(Screen::Quotes);
    }
    if parts.len() > 9 || section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id = parts[7];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == 9 && parts[8] != "overview" {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Quote(id.to_owned()))
}

fn entry_for_holding_ecommerce(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let root_at = root + 1;
    if parts.len() == root_at {
        return Entry::Nav;
    }
    if parts[root_at] != "ecommerce" {
        return Entry::Nav;
    }
    if parts.len() == root_at + 1 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        return if root > 3 && parts[root - 1] == "@record" {
            Entry::Nav
        } else {
            Entry::List(Screen::EcommerceList)
        };
    }
    let records_at = root_at + 1;
    if parts[records_at] != "records" {
        return Entry::Unavailable;
    }
    let kind_at = records_at + 1;
    let id_at = kind_at + 1;
    let section_at = id_at + 1;
    if parts.len() < id_at + 1 {
        return Entry::Unavailable;
    }
    let listing = match parts[kind_at] {
        "ecommerce_listing" => true,
        "ecommerce_cart" => false,
        _ => return Entry::Unavailable,
    };
    if parts.len() > section_at + 1 || section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == section_at + 1 && parts[section_at] != "overview" {
        return Entry::Unavailable;
    }
    if listing {
        Entry::Link(Link::EcommerceListing(id.to_owned()))
    } else {
        Entry::Link(Link::EcommerceCart(id.to_owned()))
    }
}

fn sales_section_value(raw: &str) -> Option<String> {
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query)?;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if launch_pct(key).as_deref() == Some("product") {
            if found.is_some() {
                return None;
            }
            found = Some(launch_pct(value)?);
        }
    }
    found
}

fn ecommerce_product_route(slug: &str, raw: Option<&str>) -> Option<String> {
    if !slug_ok(slug) {
        return None;
    }
    let raw = raw?;
    if sales_section_value(raw).as_deref() != Some("ecommerce") {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty() || path == "/" || entry_for(slug, Some(raw.to_owned())) == Entry::Nav {
        return Some(format!("/holdings/{slug}/customers-sales/ecommerce"));
    }
    None
}

fn marketing_product_route(slug: &str, raw: Option<&str>) -> Option<String> {
    if !slug_ok(slug) {
        return None;
    }
    let raw = raw?;
    if sales_section_value(raw).as_deref() != Some("marketing") {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path.is_empty() || path == "/" || entry_for(slug, Some(raw.to_owned())) == Entry::Nav {
        return Some(format!("/holdings/{slug}/customers-sales/marketing"));
    }
    None
}

fn customer_authority_product_route(slug: &str, raw: Option<&str>) -> Option<String> {
    if !slug_ok(slug) {
        return None;
    }
    let raw = raw?;
    if sales_section_value(raw).as_deref() != Some("customer_authority") {
        return None;
    }
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if path
        .split('/')
        .any(|segment| segment == "reviews" || segment.contains('%'))
    {
        return None;
    }
    if path.is_empty() || path == "/" || entry_for(slug, Some(raw.to_owned())) == Entry::Nav {
        return Some(format!(
            "/holdings/{slug}/customers-sales/customers/reviews/identity"
        ));
    }
    None
}

fn entry_for_holding_customer(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at_record = parts.len() > 3 && parts[3] == "@record";
    let directory_at = if at_record { 6 } else { 5 };
    if parts.len() <= directory_at || parts[2] != slug {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    if parts.len() == directory_at + 1 {
        return if at_record {
            Entry::Nav
        } else {
            Entry::List(Screen::Customers)
        };
    }
    if parts.len() > directory_at + 3 {
        return Entry::Unavailable;
    }
    let id = parts[directory_at + 1];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts.len() == directory_at + 3 {
        match parts[directory_at + 2] {
            section @ ("overview" | "history") => section,
            _ => return Entry::Unavailable,
        }
    } else {
        "overview"
    };
    Entry::Link(Link::Customer(id.to_owned(), section.to_owned()))
}

fn entry_for_holding_duplicate_review(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let root_at = root + 1;
    if parts.get(root_at) != Some(&"customers")
        || parts.get(root_at + 1) != Some(&"reviews")
        || parts.get(root_at + 2) != Some(&"duplicates")
    {
        return Entry::Nav;
    }
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id_at = root_at + 3;
    if parts.len() == id_at {
        return Entry::List(Screen::Customers);
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && parts[id_at + 1] != "overview" {
        return Entry::Unavailable;
    }
    Entry::List(Screen::Customers)
}

fn entry_for_holding_identity_review(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let root_at = root + 1;
    if parts.get(root_at) != Some(&"customers")
        || parts.get(root_at + 1) != Some(&"reviews")
        || parts.get(root_at + 2) != Some(&"identity")
    {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id_at = root_at + 3;
    if parts.len() == id_at {
        return if root > 3 && parts[root - 1] == "@record" {
            Entry::Nav
        } else {
            Entry::List(Screen::CustomerIdentityReviews)
        };
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && parts[id_at + 1] != "overview" {
        return Entry::Unavailable;
    }
    Entry::Unavailable
}

fn preset_pairs(rest: &str, names: &[&str]) -> Option<Vec<Option<String>>> {
    let query = rest.split('#').next().unwrap_or_default();
    let query = query.strip_prefix('?').unwrap_or(query);
    let mut slots: Vec<Option<String>> = vec![None; names.len()];
    let mut seen: Vec<bool> = vec![false; names.len()];
    if query.is_empty() {
        return Some(slots);
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let key = launch_pct(raw_key)?;
        let Some(target) = names.iter().position(|name| key.eq_ignore_ascii_case(name)) else {
            continue;
        };
        if key != names[target] || seen[target] {
            return None;
        }
        seen[target] = true;
        slots[target] = Some(launch_pct(raw_value)?);
    }
    Some(slots)
}

fn entry_for_holding_marketing(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Nav;
    };
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    let root_at = root + 1;
    if parts.len() == root_at {
        return Entry::Nav;
    }
    if parts[root_at] != "marketing" {
        return Entry::Nav;
    }
    if parts.len() == root_at + 1 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        return if root > 3 && parts[root - 1] == "@record" {
            Entry::Nav
        } else {
            Entry::List(Screen::Marketing)
        };
    }
    let id_at = root_at + 1;
    if parts[id_at] == "records" && parts.get(id_at + 1) == Some(&"marketing_campaign_sources") {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        let mc_id_at = id_at + 2;
        if parts.len() < mc_id_at + 1 || parts.len() > mc_id_at + 2 {
            return Entry::Unavailable;
        }
        let id = parts[mc_id_at];
        if id.contains('%') || matches!(id, "." | "..") || id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        if parts.len() == mc_id_at + 2 && parts[mc_id_at + 1] != "overview" {
            return Entry::Unavailable;
        }
        if root > 3 && parts[root - 1] == "@record" {
            let source = match preset_pairs(rest, &["source"]) {
                Some(slots) => slots[0].clone().unwrap_or_default(),
                None => return Entry::Unavailable,
            };
            if source.chars().count() > 180 || source.chars().any(char::is_control) {
                return Entry::Unavailable;
            }
            return Entry::Link(Link::CampaignSources(id.to_owned(), source));
        }
        return Entry::Nav;
    }
    let section_at = id_at + 1;
    if parts.len() > section_at + 1 || section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == section_at + 1 && parts[section_at] != "overview" {
        return Entry::Unavailable;
    }
    Entry::Nav
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::List(list) => Some((*list, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Quote(_) => Screen::Quote,
                Link::Order(_) => Screen::Order,
                Link::Price(_) => Screen::Price,
                Link::Followup(_) => Screen::Followup,
                Link::Notes(_) => Screen::DocumentNotes,
                Link::InitialStock(_) => Screen::InitialStockRecord,
                Link::EcommerceListing(_) => Screen::EcommerceListing,
                Link::EcommerceCart(_) => Screen::EcommerceCart,
                Link::Customer(..) => Screen::Customer,
                Link::CampaignSources(..) => Screen::CampaignSources,
            },
            Some(link.clone()),
        )),
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_SALES_ROUTE") {
            return Some(route);
        }
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::Sales)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_QUOTE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/quote/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_ORDER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/order/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_PRICE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/price/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_FOLLOWUP_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/followup/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_NOTES_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/notes/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_INITIAL_STOCK_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/initial-stock/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_ECOMMERCE_LISTING_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/ecommerce/records/ecommerce_listing/{id}/overview"
        ));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_CUSTOMER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/customers/directory/{id}/overview"
        ));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_CUSTOMER_DUPLICATE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/customers/reviews/duplicates/{id}"
        ));
    }
    crate::select::setting("ERPX_SALES_ECOMMERCE_CART_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| {
            format!(
                "/holdings/{slug}/customers-sales/ecommerce/records/ecommerce_cart/{id}/overview"
            )
        })
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "sal-root",
            section { class: "sal-card", aria_label: "{title}",
                h2 { class: "sal-h2", "{title}" }
                input {
                    class: "sal-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "sal-btn sal-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value),
                    onclick: move |_| {
                        if let Some(query) = clean_id(&text.read()) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    SalesHome(port.0, slug)
}

#[component]
fn QuotesView(port: Port, slug: String) -> Element {
    QuoteList(port.0, slug)
}

#[component]
fn QuoteView(port: Port, slug: String, id: String) -> Element {
    QuoteRecord(port.0, slug, id)
}

#[component]
fn OrdersView(port: Port, slug: String) -> Element {
    OrderList(port.0, slug)
}

#[component]
fn OrderView(port: Port, slug: String, id: String) -> Element {
    OrderRecord(port.0, slug, id)
}

#[component]
fn PricingView(port: Port, slug: String) -> Element {
    PricingList(port.0, slug)
}

#[component]
fn PriceView(port: Port, slug: String, id: String) -> Element {
    PricingRecord(port.0, slug, id)
}

#[component]
fn ServicesView(port: Port, slug: String) -> Element {
    ServiceCatalogue(port.0, slug)
}

#[component]
fn FollowupsView(port: Port, slug: String) -> Element {
    FollowupList(port.0, slug)
}

#[component]
fn FollowupView(port: Port, slug: String, id: String) -> Element {
    FollowupRecord(port.0, slug, id)
}

#[component]
fn SalesCustomersView(port: Port, slug: String) -> Element {
    SalesCustomers(port.0, slug)
}

#[component]
fn CustomerRecordView(port: Port, slug: String, id: String, record_section: String) -> Element {
    SalesCustomerRecord(port.0, slug, id, record_section)
}

#[component]
fn SalesReturnsView(port: Port, slug: String) -> Element {
    SalesReturns(port.0, slug)
}

#[component]
fn InvoiceSettlementView(port: Port, slug: String) -> Element {
    InvoiceSettlement(port.0, slug)
}

#[component]
fn PostingSettingsView(port: Port, slug: String) -> Element {
    PostingSettings(port.0, slug)
}

#[component]
fn SalesTodayView(port: Port, slug: String) -> Element {
    SalesToday(port.0, slug)
}

#[component]
fn DocumentNotesView(port: Port, slug: String, id: String) -> Element {
    DocumentNotes(port.0, slug, id)
}

#[component]
fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element {
    InitialStockRecord(port.0, slug, id)
}

#[component]
fn InitialStockSettingsView(port: Port, slug: String) -> Element {
    InitialStockSettings(port.0, slug)
}

#[component]
fn NotificationRecordView(port: Port, slug: String, id: String) -> Element {
    NotificationRecord(port.0, slug, id)
}

#[component]
fn NotificationSettingsView(port: Port, slug: String) -> Element {
    NotificationSettings(port.0, slug)
}

#[component]
fn SalesPipelineView(port: Port, slug: String) -> Element {
    SalesPipeline(port.0, slug)
}

#[component]
fn SalesReportsView(port: Port, slug: String) -> Element {
    SalesReports(port.0, slug)
}

#[component]
fn EcommerceListingView(port: Port, slug: String, id: String) -> Element {
    EcommerceListingRecord(port.0, slug, id)
}

#[component]
fn EcommerceCartView(port: Port, slug: String, id: String) -> Element {
    EcommerceCartRecord(port.0, slug, id)
}

#[component]
fn EcommerceListView(port: Port, slug: String) -> Element {
    EcommerceList(port.0, slug)
}

#[component]
fn CampaignSourcesRecordView(port: Port, slug: String, id: String, source: String) -> Element {
    SalesCampaignSourcesRecord(port.0, slug, id, source, "overview".to_owned())
}

#[component]
fn MarketingView(port: Port, slug: String) -> Element {
    SalesMarketing(port.0, slug)
}

#[component]
fn CustomerIdentityReviewsView(port: Port, slug: String) -> Element {
    SalesCustomerIdentityReviews(port.0, slug)
}

#[component]
pub fn SalesStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("SALES");
    let fallback = match crate::select::context_checked("SALES") {
        Ok(context) => context,
        Err(problem) => {
            let problem = problem.to_string();
            return rsx! {
                div { class: "sal-root",
                    section { class: "sal-card", aria_label: "Sales configuration unavailable",
                        h2 { class: "sal-h2", "Configuration unavailable" }
                        p { class: "sal-muted", "Sales configuration is incomplete or invalid ({problem}). Fix the configuration and reopen Sales." }
                    }
                }
            };
        }
    };
    let raw = raw_route(&stand.slug);
    let Some(slug) = holding_slug(&stand.slug, raw.as_deref()) else {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales workspace unavailable",
                    h2 { class: "sal-h2", "Workspace unavailable" }
                    p { class: "sal-muted", "No holding workspace could be identified for Sales. Open Sales from a holding workspace link and sign in there." }
                }
            }
        };
    };
    let stand = crate::select::Stand {
        slug: slug.clone(),
        base: stand.base,
        headers: stand.headers,
    };
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let resolved = crate::select::resolve_context(held_context, fallback, denied);
    let opened = match &resolved {
        Ok(context) => gate(context.clone()),
        Err(()) => Gate::SignInRequired,
    };
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &slug,
            &stand.headers,
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn SalesPort>>)
    });
    match resolved {
        Ok(_) => {}
        Err(()) => {
            return rsx! {
                div { class: "sal-root",
                    section { class: "sal-card", aria_label: "Sales sign in required",
                        h2 { class: "sal-h2", "Sign in required" }
                        p { class: "sal-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Sales." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales sign in required",
                    h2 { class: "sal-h2", "Sign in required" }
                    p { class: "sal-muted", "Sign in and choose a company workspace to open Sales." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut http = HttpSalesPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            http = http.with_context_user(user_id.clone());
        }
        let built: Arc<dyn SalesPort> = Arc::new(http);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized sales port");
    let mut tenant = tenant_key(&context);
    stamp(&mut tenant, scope.user.as_deref().unwrap_or_default());
    stamp(&mut tenant, &slug);
    let routed = customer_authority_product_route(&slug, raw.as_deref())
        .or_else(|| marketing_product_route(&slug, raw.as_deref()))
        .or_else(|| ecommerce_product_route(&slug, raw.as_deref()));
    let entry = entry_for(&slug, routed.or(raw));
    rsx! {
        SalesBody { key: "{tenant}", port: Port(port), slug: slug, entry: entry }
    }
}

#[component]
fn SalesBody(port: Port, slug: String, entry: Entry) -> Element {
    let linked_screen = match &entry {
        Entry::Link(Link::Quote(_)) => Screen::Quote,
        Entry::Link(Link::Order(_)) => Screen::Order,
        Entry::Link(Link::Price(_)) => Screen::Price,
        Entry::Link(Link::Followup(_)) => Screen::Followup,
        Entry::Link(Link::Notes(_)) => Screen::DocumentNotes,
        Entry::Link(Link::InitialStock(_)) => Screen::InitialStockRecord,
        Entry::Link(Link::EcommerceListing(_)) => Screen::EcommerceListing,
        Entry::Link(Link::EcommerceCart(_)) => Screen::EcommerceCart,
        Entry::Link(Link::Customer(..)) => Screen::Customer,
        Entry::Link(Link::CampaignSources(..)) => Screen::CampaignSources,
        Entry::List(list) => *list,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_quote = match &entry {
        Entry::Link(Link::Quote(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_order = match &entry {
        Entry::Link(Link::Order(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_price = match &entry {
        Entry::Link(Link::Price(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_followup = match &entry {
        Entry::Link(Link::Followup(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_notes = match &entry {
        Entry::Link(Link::Notes(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_stock = match &entry {
        Entry::Link(Link::InitialStock(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_listing = match &entry {
        Entry::Link(Link::EcommerceListing(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_cart = match &entry {
        Entry::Link(Link::EcommerceCart(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_customer = match &entry {
        Entry::Link(Link::Customer(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_campaigns = match &entry {
        Entry::Link(Link::CampaignSources(id, source)) => Some((id.clone(), source.clone())),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut quote_text = use_signal(|| linked_quote.clone().unwrap_or_default());
    let mut quote_id = use_signal(|| linked_quote.clone());
    let mut order_text = use_signal(|| linked_order.clone().unwrap_or_default());
    let mut order_id = use_signal(|| linked_order.clone());
    let mut price_text = use_signal(|| linked_price.clone().unwrap_or_default());
    let mut price_id = use_signal(|| linked_price.clone());
    let mut followup_text = use_signal(|| linked_followup.clone().unwrap_or_default());
    let mut followup_id = use_signal(|| linked_followup.clone());
    let mut notes_text = use_signal(|| linked_notes.clone().unwrap_or_default());
    let mut notes_id = use_signal(|| linked_notes.clone());
    let notification_text = use_signal(String::new);
    let notification_id = use_signal(|| None::<String>);
    let mut stock_text = use_signal(|| linked_stock.clone().unwrap_or_default());
    let mut stock_id = use_signal(|| linked_stock.clone());
    let mut listing_text = use_signal(|| linked_listing.clone().unwrap_or_default());
    let mut listing_id = use_signal(|| linked_listing.clone());
    let mut cart_text = use_signal(|| linked_cart.clone().unwrap_or_default());
    let mut cart_id = use_signal(|| linked_cart.clone());
    let mut customer_text = use_signal(|| linked_customer.clone().map_or_else(String::new, |(id, _)| id));
    let mut customer_id = use_signal(|| linked_customer.clone().map(|(id, _)| id));
    let mut customer_section = use_signal(|| {
        linked_customer
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut campaigns_id = use_signal(|| linked_campaigns.clone().map(|(id, _)| id));
    let mut campaigns_source = use_signal(|| {
        linked_campaigns
            .clone()
            .map_or_else(String::new, |(_, source)| source)
    });
    let mut seen_entry = use_signal(|| entry.clone());
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Quote(id)) => {
                        quote_text.set(id.clone());
                        quote_id.set(Some(id));
                    }
                    Some(Link::Order(id)) => {
                        order_text.set(id.clone());
                        order_id.set(Some(id));
                    }
                    Some(Link::Price(id)) => {
                        price_text.set(id.clone());
                        price_id.set(Some(id));
                    }
                    Some(Link::Followup(id)) => {
                        followup_text.set(id.clone());
                        followup_id.set(Some(id));
                    }
                    Some(Link::Notes(id)) => {
                        notes_text.set(id.clone());
                        notes_id.set(Some(id));
                    }
                    Some(Link::InitialStock(id)) => {
                        stock_text.set(id.clone());
                        stock_id.set(Some(id));
                    }
                    Some(Link::EcommerceListing(id)) => {
                        listing_text.set(id.clone());
                        listing_id.set(Some(id));
                    }
                    Some(Link::EcommerceCart(id)) => {
                        cart_text.set(id.clone());
                        cart_id.set(Some(id));
                    }
                    Some(Link::Customer(id, section)) => {
                        customer_text.set(id.clone());
                        customer_id.set(Some(id));
                        customer_section.set(section);
                    }
                    Some(Link::CampaignSources(id, source)) => {
                        campaigns_id.set(Some(id));
                        campaigns_source.set(source);
                    }
                    None => {}
                }
            }
        }
    });
    let active = *screen.read();
    let open_quote = quote_id.read().clone();
    let open_order = order_id.read().clone();
    let open_price = price_id.read().clone();
    let open_followup = followup_id.read().clone();
    let open_notes = notes_id.read().clone();
    let open_notification = notification_id.read().clone();
    let open_stock = stock_id.read().clone();
    let open_listing = listing_id.read().clone();
    let open_cart = cart_id.read().clone();
    let open_customer = customer_id.read().clone();
    let open_section = customer_section.read().clone();
    let open_campaigns = campaigns_id.read().clone();
    let open_campaigns_source = campaigns_source.read().clone();
    let view = port.clone();
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales record link unavailable",
                    h2 { class: "sal-h2", "Record link unavailable" }
                    p { class: "sal-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Quotes => rsx! {
            div { key: "{active.key()}",
                QuotesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Quote => rsx! {
            { lookup("Quotation", "Open quotation", quote_text, quote_id) }
            if let Some(id) = &open_quote {
                div { key: "sal-quote-{id}",
                    QuoteView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Orders => rsx! {
            div { key: "{active.key()}",
                OrdersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Order => rsx! {
            { lookup("Sales order", "Open sales order", order_text, order_id) }
            if let Some(id) = &open_order {
                div { key: "sal-order-{id}",
                    OrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Pricing => rsx! {
            div { key: "{active.key()}",
                PricingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Price => rsx! {
            { lookup("Price list", "Open price list", price_text, price_id) }
            if let Some(id) = &open_price {
                div { key: "sal-price-{id}",
                    PriceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Services => rsx! {
            div { key: "{active.key()}",
                ServicesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Followups => rsx! {
            div { key: "{active.key()}",
                FollowupsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Followup => rsx! {
            { lookup("Follow-up", "Open follow-up", followup_text, followup_id) }
            if let Some(id) = &open_followup {
                div { key: "sal-followup-{id}",
                    FollowupView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Customers => rsx! {
            div { key: "{active.key()}",
                SalesCustomersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Customer => rsx! {
            { lookup("Customer", "Open customer", customer_text, customer_id) }
            if let Some(id) = &open_customer {
                div { key: "sal-customer-{id}-{open_section}",
                    CustomerRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_section.clone() }
                }
            }
        },
        Screen::Returns => rsx! {
            div { key: "{active.key()}",
                SalesReturnsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settlement => rsx! {
            div { key: "{active.key()}",
                InvoiceSettlementView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingSettings => rsx! {
            div { key: "{active.key()}",
                PostingSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesToday => rsx! {
            div { key: "{active.key()}",
                SalesTodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DocumentNotes => rsx! {
            { lookup("Document notes", "Open document notes", notes_text, notes_id) }
            if let Some(id) = &open_notes {
                div { key: "sal-notes-{id}",
                    DocumentNotesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InitialStockRecord => rsx! {
            { lookup("Initial stock count", "Open initial stock count", stock_text, stock_id) }
            if let Some(id) = &open_stock {
                div { key: "sal-initial-stock-count-{id}",
                    InitialStockRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InitialStockSettings => rsx! {
            div { key: "{active.key()}",
                InitialStockSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NotificationRecord => rsx! {
            { lookup("Notification", "Open notification", notification_text, notification_id) }
            if let Some(id) = &open_notification {
                div { key: "sal-notification-{id}",
                    NotificationRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::NotificationSettings => rsx! {
            div { key: "{active.key()}",
                NotificationSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesPipeline => rsx! {
            div { key: "{active.key()}",
                SalesPipelineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesReports => rsx! {
            div { key: "{active.key()}",
                SalesReportsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CampaignSources => rsx! {
            if let Some(id) = &open_campaigns {
                div { key: "sal-campaign-sources-{id}-{open_campaigns_source}",
                    CampaignSourcesRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), source: open_campaigns_source.clone() }
                }
            } else {
                section { class: "sal-card", aria_label: "Campaign sources record unavailable",
                    h2 { class: "sal-h2", "Campaign sources unavailable" }
                    p { class: "sal-muted", "Open a campaign sources record from a marketing link." }
                }
            }
        },
        Screen::Marketing => rsx! {
            div { key: "{active.key()}",
                MarketingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CustomerIdentityReviews => rsx! {
            div { key: "{active.key()}",
                CustomerIdentityReviewsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::EcommerceListing => rsx! {
            { lookup("Ecommerce listing", "Open ecommerce listing", listing_text, listing_id) }
            if let Some(id) = &open_listing {
                div { key: "sal-ecommerce-listing-{id}",
                    EcommerceListingView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::EcommerceCart => rsx! {
            { lookup("Ecommerce cart", "Open ecommerce cart", cart_text, cart_id) }
            if let Some(id) = &open_cart {
                div { key: "sal-ecommerce-cart-{id}",
                    EcommerceCartView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::EcommerceList => rsx! {
            div { key: "{active.key()}",
                EcommerceListView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { aria_label: "Sales screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "sal-btn" } else { "sal-btn sal-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Entry, Gate, HttpSalesPort, Link, Port, SalesBody, Screen, clean_id,
        ecommerce_product_route, entry_for, follow, gate, holding_slug, id_ok,
        customer_authority_product_route, marketing_product_route, path_slug, port_scope,
        slug_ok, tenant_key,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 29);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("QT-1"));
        assert!(id_ok("  QT-1  "));
        assert!(id_ok(&"x".repeat(200)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("QT\n1"));
        assert!(!id_ok("QT 1"));
        assert!(!id_ok("QT/1"));
        assert!(!id_ok("QT\\1"));
        assert!(!id_ok(&"x".repeat(201)));
        assert_eq!(clean_id("  QT-1  ").as_deref(), Some("QT-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("QT 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/q1".to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/order/o1".to_owned())),
            Entry::Link(Link::Order("o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/price/p1".to_owned())),
            Entry::Link(Link::Price("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/followup/f1".to_owned())),
            Entry::Link(Link::Followup("f1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/notes/o1".to_owned())),
            Entry::Link(Link::Notes("o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/initial-stock/c1".to_owned())),
            Entry::Link(Link::InitialStock("c1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/q1?tab=lines".to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/sales/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/sales/other/quote/q1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales//acme/quote/q1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/sales/acme/order/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn sales_pipeline_launcher_resolves_scoped_crm_list() {
        for href in [
            "/holdings/acme/customers-sales/sales/pipeline",
            "/holdings/acme/branches/main/customers-sales/sales/pipeline?view=pipeline",
        ] {
            assert_eq!(holding_slug("", Some(href)).as_deref(), Some("acme"));
            assert_eq!(entry_for("acme", Some(href.into())), Entry::List(Screen::SalesPipeline));
            assert_eq!(entry_for("other", Some(href.into())), Entry::Unavailable);
            assert_eq!(entry_for("acme", Some(format!("{href}?recordSection=history"))), Entry::Unavailable);
        }
    }

    #[test]
    fn canonical_holding_quote_links_open_the_scoped_quote_record() {
        let base = "/holdings/acme/customers-sales/sales/documents/quote/q1";
        let quote = Entry::Link(Link::Quote("q1".to_owned()));
        assert_eq!(entry_for("acme", Some(base.to_owned())), quote);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            quote
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=lines"))),
            quote
        );
        assert_eq!(
            path_slug(&format!("{base}/overview")).as_deref(),
            Some("acme")
        );
        assert_eq!(
            holding_slug("", Some(&format!("{base}/overview"))),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some(&format!("{base}/overview"))),
            Some("acme".to_owned())
        );
        let legacy = entry_for("acme", Some("/sales/acme/quote/q1".to_owned()));
        let canonical = entry_for("acme", Some(format!("{base}/overview")));
        assert_eq!(legacy, canonical);
        assert_eq!(follow(&legacy, &canonical), None);
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((Screen::Quote, Some(Link::Quote("q1".to_owned()))))
        );
    }

    #[test]
    fn canonical_holding_quote_fails_closed_on_bad_section_slug_or_id() {
        for raw in [
            "/holdings/acme/customers-sales/sales/documents/quote/q1/history",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/lines",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/Overview",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/overview ",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/overview/extra",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/overview/",
            "/holdings/other/customers-sales/sales/documents/quote/q1/overview",
            "/holdings/acme/customers-sales/sales/documents/quote//overview",
            "/holdings/acme/customers-sales/sales/documents/quote/",
            "/holdings/acme/customers-sales/sales/documents/quote/has space/overview",
            "/holdings/acme/customers-sales/sales/documents/quote/ q1/overview",
            "/holdings/acme/customers-sales/sales/documents/quote/q1 /overview",
            "/holdings/acme/customers-sales/sales/documents/quote/q\\1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/sales/documents/quote/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/sales/documents/quote/q1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/sales/documents/quote/q1/overview")
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/documents/quote".to_owned())
            ),
            Entry::List(Screen::Quotes)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/sales/documents/order/q1/overview"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/other/sales/documents/quote/q1/overview".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn canonical_holding_quote_fails_closed_on_ambiguous_record_section_key() {
        let base = "/holdings/acme/customers-sales/sales/documents/quote/q1";
        for raw in [
            format!("{base}/overview?recordSection=history"),
            format!("{base}/overview?recordSection=overview&recordSection=history"),
            format!("{base}/overview?%72ecordSection=history"),
            format!("{base}/overview?record%53ection=history"),
            format!("{base}/overview?RECORDSECTION=history"),
            format!("{base}/overview?tab=lines&recordSection=history"),
            format!("{base}/overview?tab=lines;recordSection=history"),
            format!("{base}/overview?recordSection"),
            format!("{base}/overview#recordSection=history"),
            format!("{base}?recordSection=history"),
            "/holdings/acme/customers-sales/sales/documents/quote/q1%2Foverview".to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1%2fhistory/overview"
                .to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1%5Coverview/overview"
                .to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1%3Foverview/overview"
                .to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1/over%76iew".to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1/%6Fverview".to_owned(),
            "/holdings/acme/customers-sales/sales/documents/quote/q1/overview%00".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=lines&x=1"))),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
    }

    #[test]
    fn destination_index_and_authorized_list_links_launch_scoped_screens() {
        for raw in [
            "/holdings/acme/customers-sales",
            "/holdings/acme/customers-sales/sales",
            "/holdings/acme/customers-sales/sales/documents",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/customers-sales",
            "/holdings/other/customers-sales/sales",
            "/holdings/other/customers-sales/sales/documents",
            "/holdings/other/customers-sales/sales/documents/quote",
            "/sales/other/quote",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/sales/documents")
            ),
            None
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote".to_owned())),
            Entry::List(Screen::Quotes)
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/order".to_owned())),
            Entry::List(Screen::Orders)
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/price".to_owned())),
            Entry::List(Screen::Pricing)
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/followup".to_owned())),
            Entry::List(Screen::Followups)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/documents/quote".to_owned())
            ),
            Entry::List(Screen::Quotes)
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::Quotes)),
            Some((Screen::Quotes, None))
        );
        assert_eq!(follow(&Entry::List(Screen::Quotes), &Entry::List(Screen::Quotes)), None);
        assert_eq!(
            follow(
                &Entry::Link(Link::Quote("q1".to_owned())),
                &Entry::List(Screen::Quotes)
            ),
            Some((Screen::Quotes, None))
        );
        assert_eq!(
            follow(
                &Entry::List(Screen::Quotes),
                &Entry::Link(Link::Quote("q1".to_owned()))
            ),
            Some((Screen::Quote, Some(Link::Quote("q1".to_owned()))))
        );
    }

    #[test]
    fn ecommerce_record_links_open_typed_records_in_the_matching_workspace() {
        let listing =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview";
        let cart = "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview";
        assert_eq!(
            entry_for("acme", Some(listing.to_owned())),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1".to_owned())
            ),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{listing}?tab=lines&x=1"))),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(cart.to_owned())),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1".to_owned())
            ),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/customers-sales/ecommerce".to_owned())),
            Entry::List(Screen::EcommerceList)
        );
        assert_eq!(path_slug(listing).as_deref(), Some("acme"));
        assert_eq!(path_slug(cart).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(listing)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(cart)), Some("acme".to_owned()));
        let listing_entry = entry_for("acme", Some(listing.to_owned()));
        let cart_entry = entry_for("acme", Some(cart.to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &listing_entry),
            Some((
                Screen::EcommerceListing,
                Some(Link::EcommerceListing("lst-1".to_owned()))
            ))
        );
        assert_eq!(
            follow(&listing_entry, &cart_entry),
            Some((
                Screen::EcommerceCart,
                Some(Link::EcommerceCart("cart-1".to_owned()))
            ))
        );
        assert_eq!(follow(&listing_entry, &listing_entry), None);
        let nav = entry_for("acme", Some("/holdings/acme/customers-sales/ecommerce".to_owned()));
        assert_eq!(
            follow(&cart_entry, &nav),
            Some((Screen::EcommerceList, None))
        );
    }

    #[test]
    fn ecommerce_section_opens_ecommerce_list_and_denies_foreign_or_unknown() {
        let route = ecommerce_product_route("acme", Some("/?product=ecommerce"));
        assert_eq!(
            route.as_deref(),
            Some("/holdings/acme/customers-sales/ecommerce")
        );
        assert_eq!(
            ecommerce_product_route("acme", Some("/?product=%65commerce")).as_deref(),
            route.as_deref()
        );
        let entry = entry_for("acme", route.clone());
        assert_eq!(entry, Entry::List(Screen::EcommerceList));
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::EcommerceList, None))
        );
        assert_eq!(ecommerce_product_route("acme", Some("/?product=sales")), None);
        assert_eq!(
            entry_for("acme", Some("/?product=sales".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/?product=Ecommerce",
            "/?product=ecommerces",
            "/?product=ecommerce&product=ecommerce",
            "/?product",
            "/?product=",
            "/?product=bogus",
            "/?company=evil&role=admin",
        ] {
            assert_eq!(ecommerce_product_route("acme", Some(raw)), None, "{raw:?}");
        }
        assert_eq!(ecommerce_product_route("", Some("/?product=ecommerce")), None);
        assert_eq!(
            ecommerce_product_route("ACME", Some("/?product=ecommerce")),
            None
        );
        assert_eq!(entry_for("other", route.clone()), Entry::Unavailable);
        let foreign = "/holdings/other/customers-sales/ecommerce?product=ecommerce";
        assert_eq!(ecommerce_product_route("acme", Some(foreign)), None);
        assert_eq!(
            entry_for("acme", Some(foreign.to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            ecommerce_product_route(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce?product=ecommerce")
            ),
            None
        );
        let listing =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?product=ecommerce";
        assert_eq!(ecommerce_product_route("acme", Some(listing)), None);
        assert_eq!(
            entry_for("acme", Some(listing.to_owned())),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
    }

    #[test]
    fn ecommerce_record_links_fail_closed_on_wrong_section_kind_or_slug() {
        for raw in [
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/lines",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/Overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview ",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/extra",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/workflow",
            "/holdings/other/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/other/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing//overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart",
            "/holdings/acme/customers-sales/ecommerce/records",
            "/holdings/acme/customers-sales/ecommerce/record/ecommerce_listing/lst-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/has space/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/ lst-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart\\1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst%2D1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/over%76iew",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview#recordSection=history",
            "/sales/acme/ecommerce-listing/lst-1",
            "/sales/acme/ecommerce-cart/cart-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview")
            ),
            None
        );
        for prev in [
            Entry::Nav,
            Entry::Link(Link::EcommerceListing("lst-1".to_owned())),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned())),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
    }

    #[test]
    fn plain_ecommerce_listing_record_section_link_is_scoped_and_stale_safe() {
        let base = "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1";
        let want = Entry::Link(Link::EcommerceListing("lst-1".to_owned()));
        assert_eq!(entry_for("acme", Some(format!("{base}/overview"))), want);
        assert_eq!(
            follow(&Entry::Nav, &want),
            Some((
                Screen::EcommerceListing,
                Some(Link::EcommerceListing("lst-1".to_owned()))
            ))
        );
        for raw in [
            format!("{base}/history"),
            format!("{base}/overview?recordSection=overview"),
            format!("{base}/overview?recordSection=history"),
            format!("{base}/%6Fverview"),
            format!("{base}/overview/extra"),
            "/holdings/other/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview"
                .to_owned(),
        ] {
            let bad = entry_for("acme", Some(raw.clone()));
            assert_eq!(bad, Entry::Unavailable, "{raw}");
            assert_eq!(follow(&want, &bad), None, "{raw}");
            assert_eq!(
                follow(&bad, &want),
                Some((
                    Screen::EcommerceListing,
                    Some(Link::EcommerceListing("lst-1".to_owned()))
                )),
                "{raw}"
            );
        }
        let id = "x".repeat(200);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/{id}/overview"
                ))
            ),
            Entry::Link(Link::EcommerceListing(id))
        );
    }

    #[test]
    fn at_record_ecommerce_section_segments_reach_the_scoped_record() {
        let plain_listing =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview";
        let record_listing =
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview";
        let plain_cart =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview";
        let record_cart =
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview";
        for (plain, record, want) in [
            (
                plain_listing.to_owned(),
                record_listing.to_owned(),
                Entry::Link(Link::EcommerceListing("lst-1".to_owned())),
            ),
            (
                "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1"
                    .to_owned(),
                "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1"
                    .to_owned(),
                Entry::Link(Link::EcommerceListing("lst-1".to_owned())),
            ),
            (
                plain_cart.to_owned(),
                record_cart.to_owned(),
                Entry::Link(Link::EcommerceCart("cart-1".to_owned())),
            ),
            (
                "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1"
                    .to_owned(),
                "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1"
                    .to_owned(),
                Entry::Link(Link::EcommerceCart("cart-1".to_owned())),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(record.clone())), want, "{record}");
            assert_eq!(
                entry_for("acme", Some(plain.clone())),
                entry_for("acme", Some(record.clone())),
                "{record} must match {plain}"
            );
            assert_eq!(path_slug(&record).as_deref(), Some("acme"), "{record}");
            assert_eq!(
                holding_slug("", Some(&record)),
                Some("acme".to_owned()),
                "{record}"
            );
            assert_eq!(
                holding_slug("acme", Some(&record)),
                Some("acme".to_owned()),
                "{record}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("{record_listing}?tab=lines&x=1"))),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/ecommerce".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            path_slug("/holdings/acme/@record/customers-sales/ecommerce").as_deref(),
            Some("acme")
        );
        let listing_entry = entry_for("acme", Some(record_listing.to_owned()));
        let cart_entry = entry_for("acme", Some(record_cart.to_owned()));
        let plain_listing_entry = entry_for("acme", Some(plain_listing.to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &listing_entry),
            Some((
                Screen::EcommerceListing,
                Some(Link::EcommerceListing("lst-1".to_owned()))
            ))
        );
        assert_eq!(
            follow(&listing_entry, &cart_entry),
            Some((
                Screen::EcommerceCart,
                Some(Link::EcommerceCart("cart-1".to_owned()))
            ))
        );
        assert_eq!(follow(&plain_listing_entry, &listing_entry), None);
        assert_eq!(follow(&listing_entry, &listing_entry), None);
        let nav = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/ecommerce".to_owned()),
        );
        assert_eq!(follow(&cart_entry, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn at_record_ecommerce_links_fail_closed_on_wrong_section_kind_or_slug() {
        for raw in [
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/lines",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/Overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview ",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/extra",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/workflow",
            "/holdings/other/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/other/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing//overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart",
            "/holdings/acme/@record/customers-sales/ecommerce/records",
            "/holdings/acme/@record/customers-sales/ecommerce/record/ecommerce_listing/lst-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/has space/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/ lst-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart\\1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst%2D1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/over%76iew",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?%72ecordSection=history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview#recordSection=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_cart/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview")
            ),
            None
        );
        for prev in [
            Entry::Nav,
            Entry::Link(Link::EcommerceListing("lst-1".to_owned())),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned())),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
    }

    #[test]
    fn scoped_ecommerce_cart_links_open_across_branch_and_department_scopes() {
        let want = Entry::Link(Link::EcommerceCart("cart-1".to_owned()));
        for raw in [
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/departments/ops/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview?tab=lines&x=1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                follow(&Entry::Nav, &want),
                Some((
                    Screen::EcommerceCart,
                    Some(Link::EcommerceCart("cart-1".to_owned()))
                )),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
        let scoped_nav = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/customers-sales/ecommerce".to_owned()),
        );
        assert_eq!(scoped_nav, Entry::List(Screen::EcommerceList));
        assert_eq!(
            follow(&want, &scoped_nav),
            Some((Screen::EcommerceList, None))
        );
        for raw in [
            "/holdings/other/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/other/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches//customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/../customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/departments/ops/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/branches/east/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/bogus/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/history",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/workflow",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview/extra",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview/",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/has space/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart\\1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart%2D1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/over%76iew",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview?recordSection=history",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview?recordSection=overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart",
            "/sales/acme/ecommerce-cart/cart-1",
        ] {
            let bad = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(bad, Entry::Unavailable, "{raw}");
            assert_eq!(follow(&Entry::Nav, &bad), None, "{raw}");
            assert_eq!(follow(&want, &bad), None, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_cart/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/branches/main/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview")
            ),
            None
        );
    }

    #[test]
    fn scoped_ecommerce_listing_links_open_across_all_scopes_and_fail_closed() {
        let want = Entry::Link(Link::EcommerceListing("lst-1".to_owned()));
        for raw in [
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?tab=lines&x=1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                follow(&Entry::Nav, &want),
                Some((
                    Screen::EcommerceListing,
                    Some(Link::EcommerceListing("lst-1".to_owned()))
                )),
                "{raw}"
            );
        }
        let scoped_nav = entry_for(
            "acme",
            Some("/holdings/acme/departments/ops/customers-sales/ecommerce".to_owned()),
        );
        assert_eq!(scoped_nav, Entry::List(Screen::EcommerceList));
        assert_eq!(
            follow(&want, &scoped_nav),
            Some((Screen::EcommerceList, None))
        );
        for raw in [
            "/holdings/other/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/other/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches//customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/../customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/departments/ops/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main/branches/east/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/bogus/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            "/holdings/acme/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/lines",
            "/holdings/acme/branches/main/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst-1/Overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/extra",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview/",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/has space/overview",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst\\1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst%2D1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/over%76iew",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=history",
            "/holdings/acme/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?%72ecordSection=history",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview#recordSection=history",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/",
            "/sales/acme/ecommerce-listing/lst-1",
        ] {
            let bad = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(bad, Entry::Unavailable, "{raw}");
            assert_eq!(follow(&Entry::Nav, &bad), None, "{raw}");
            assert_eq!(follow(&want, &bad), None, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_listing/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/branches/main/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/departments/ops/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview")
            ),
            None
        );
    }

    #[test]
    fn scoped_customer_directory_links_open_the_customer_record() {
        let plain =
            "/holdings/acme/customers-sales/customers/directory/party-1";
        let record =
            "/holdings/acme/@record/customers-sales/customers/directory/party-1";
        let overview = Entry::Link(Link::Customer("party-1".to_owned(), "overview".to_owned()));
        let history = Entry::Link(Link::Customer("party-1".to_owned(), "history".to_owned()));
        for raw in [
            plain.to_owned(),
            format!("{plain}/overview"),
            format!("{plain}/overview?tab=activity&x=1"),
            record.to_owned(),
            format!("{record}/overview"),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), overview, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        for raw in [format!("{plain}/history"), format!("{record}/history")] {
            assert_eq!(entry_for("acme", Some(raw.clone())), history, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("{plain}/overview"))),
            entry_for("acme", Some(format!("{record}/overview")))
        );
        assert_eq!(
            follow(&Entry::Nav, &overview),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&overview, &history),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "history".to_owned()))
            ))
        );
        assert_eq!(follow(&overview, &overview), None);
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&history, &nav), Some((Screen::Home, None)));
        let directory = "/holdings/acme/customers-sales/customers/directory";
        assert_eq!(
            entry_for("acme", Some(directory.to_owned())),
            Entry::List(Screen::Customers)
        );
        assert_eq!(path_slug(directory).as_deref(), Some("acme"));
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::Customers)),
            Some((Screen::Customers, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/customers/directory".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/service/cases/case-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/directoryXYZ/party-1/overview".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview".to_owned())
            ),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview".to_owned())
            ),
            Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
        );
    }

    #[test]
    fn scoped_customer_directory_links_fail_closed() {
        for raw in [
            "/holdings/other/customers-sales/customers/directory/party-1/overview",
            "/holdings/other/@record/customers-sales/customers/directory/party-1/overview",
            "/holdings/other/customers-sales/customers/directory",
            "/holdings/acme/customers-sales/customers/directory/party-1/bogus",
            "/holdings/acme/customers-sales/customers/directory/party-1/Overview",
            "/holdings/acme/customers-sales/customers/directory/party-1/overview ",
            "/holdings/acme/customers-sales/customers/directory/party-1/overview/extra",
            "/holdings/acme/customers-sales/customers/directory/party-1/overview/",
            "/holdings/acme/customers-sales/customers/directory/party-1/",
            "/holdings/acme/customers-sales/customers/directory/",
            "/holdings/acme/@record/customers-sales/customers/directory/",
            "/holdings/acme/customers-sales/customers/directory//overview",
            "/holdings/acme/customers-sales/customers/directory/has space/overview",
            "/holdings/acme/customers-sales/customers/directory/ party-1/overview",
            "/holdings/acme/customers-sales/customers/directory/party-1 /overview",
            "/holdings/acme/customers-sales/customers/directory/party\\1/overview",
            "/holdings/acme/customers-sales/customers/directory/party%2D1/overview",
            "/holdings/acme/customers-sales/customers/directory/party-1/over%76iew",
            "/holdings/acme/customers-sales/customers/directory/party-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/customers/directory/party-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/directory?recordSection=history",
            "/holdings/acme/@record/customers-sales/customers/directory?recordSection=overview",
            "/holdings/acme/customers-sales/customers/directory/party-1?recordSection=overview",
            "/holdings/acme/@record/customers-sales/customers/directory/party-1/overview?%72ecordSection=overview",
            "/holdings/acme/@record/customers-sales/customers/directory/party-1/history#recordSection=history",
            "/sales/acme/customer/party-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/customers/directory/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/customers-sales/customers/directory/party-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/customers/directory/party-1/overview")
            ),
            None
        );
        let linked = Entry::Link(Link::Customer("party-1".to_owned(), "overview".to_owned()));
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Customers),
            linked.clone(),
            Entry::Link(Link::EcommerceCart("cart-1".to_owned())),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/customers-sales/customers/directory/party-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
    }

    #[test]
    fn customer_duplicate_review_links_open_customers_in_matching_workspace() {
        let want = Entry::List(Screen::Customers);
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview?tab=activity&x=1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/duplicates/dup-1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/duplicates".to_owned(),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), want, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        let plain = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned()),
        );
        let record = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned()),
        );
        assert_eq!(plain, record);
        assert_eq!(follow(&plain, &record), None);
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some((Screen::Customers, None))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Quotes), &plain),
            Some((Screen::Customers, None))
        );
        assert_eq!(follow(&plain, &plain), None);
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&plain, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn customer_duplicate_review_links_fail_closed_on_bad_scope_section_or_id() {
        for raw in [
            "/holdings/other/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/other/@record/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/bogus/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/branches//customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/history",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/Overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview ",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview/extra",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview/",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/",
            "/holdings/acme/customers-sales/customers/reviews/duplicates//overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/has space/overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/ dup-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup\\1/overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup%2D1/overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/over%76iew",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview#recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/duplicates?recordSection=history",
            "/sales/acme/customer-duplicate/dup-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/customers/reviews/duplicates/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/duplicates/dup-1/overview")
            ),
            None
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned()),
        );
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Customers),
            Entry::List(Screen::Quotes),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/duplicates/dup-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((Screen::Customers, None))
        );
    }

    #[test]
    fn customer_history_deep_links_preserve_id_and_section_without_query_injection() {
        let plain = "/holdings/acme/customers-sales/customers/directory/party-1/history";
        let record =
            "/holdings/acme/@record/customers-sales/customers/directory/party-1/history";
        let history = Entry::Link(Link::Customer("party-1".to_owned(), "history".to_owned()));
        let overview = Entry::Link(Link::Customer("party-1".to_owned(), "overview".to_owned()));
        for raw in [
            plain.to_owned(),
            format!("{plain}?page=2"),
            format!("{plain}?tab=activity&page=2&x=1"),
            format!("{plain}#top"),
            record.to_owned(),
            format!("{record}?page=3&tab=activity"),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), history, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some(format!("{plain}?page=2"))),
            entry_for("acme", Some(format!("{record}?page=2")))
        );
        assert_eq!(
            follow(&Entry::Nav, &history),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "history".to_owned()))
            ))
        );
        assert_eq!(
            follow(&overview, &history),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "history".to_owned()))
            ))
        );
        assert_eq!(
            follow(&history, &overview),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&history, &history), None);
        for raw in [
            format!("{plain}?recordSection=overview"),
            format!("{plain}?recordSection=history"),
            format!("{plain}?recordSection=history&recordSection=history"),
            format!("{plain}?%72ecordSection=history"),
            format!("{plain}?record%53ection=history"),
            format!("{plain}?RECORDSECTION=history"),
            format!("{plain}?tab=activity&recordSection=overview"),
            format!("{plain}?tab=activity;recordSection=overview"),
            format!("{plain}?recordSection"),
            format!("{plain}#recordSection=overview"),
            format!("{plain}?page=2#RECORDSECTION=history"),
            format!("{record}?recordSection=overview"),
            format!("{record}?%72ecordSection=history"),
            "/holdings/other/customers-sales/customers/directory/party-1/history".to_owned(),
            "/holdings/other/@record/customers-sales/customers/directory/party-1/history"
                .to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party%2F1/history".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party%5C1/history".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party%3F1/history".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/hist%6Fry".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/History".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/history ".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/history/extra".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/history/".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1/history%00".to_owned(),
            "/holdings/acme/customers-sales/customers/directory/party-1?recordSection=history"
                .to_owned(),
            "/holdings/acme/@record/customers-sales/customers/directory/party-1?recordSection=history".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Customers),
            overview.clone(),
            history.clone(),
        ] {
            let bad = entry_for(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/customers/directory/party-1/history?recordSection=overview"
                        .to_owned(),
                ),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
    }

    #[test]
    fn marketing_links_are_boundary_validated_and_never_open_a_sales_record() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/marketing".to_owned())
            ),
            Entry::List(Screen::Marketing)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/marketing?recordSection=overview".to_owned())
            ),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/customers-sales/marketing/cand-1",
            "/holdings/acme/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?tab=lines&x=1",
            "/holdings/acme/@record/customers-sales/marketing",
            "/holdings/acme/@record/customers-sales/marketing/cand-1",
            "/holdings/acme/@record/customers-sales/marketing/cand-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/marketing/cand-1".to_owned())
            ),
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/marketing/cand-1/overview".to_owned())
            )
        );
        for raw in [
            "/holdings/other/customers-sales/marketing/cand-1/overview",
            "/holdings/other/@record/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/customers-sales/marketing/cand-1/history",
            "/holdings/acme/customers-sales/marketing/cand-1/bogus",
            "/holdings/acme/customers-sales/marketing/cand-1/Overview",
            "/holdings/acme/customers-sales/marketing/cand-1/overview ",
            "/holdings/acme/customers-sales/marketing/cand-1/overview/extra",
            "/holdings/acme/customers-sales/marketing/cand-1/overview/",
            "/holdings/acme/customers-sales/marketing//overview",
            "/holdings/acme/customers-sales/marketing/",
            "/holdings/acme/customers-sales/marketing/has space/overview",
            "/holdings/acme/customers-sales/marketing/ cand-1/overview",
            "/holdings/acme/customers-sales/marketing/cand\\1/overview",
            "/holdings/acme/customers-sales/marketing/cand%2D1/overview",
            "/holdings/acme/customers-sales/marketing/cand-1/over%76iew",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/marketing/cand-1/overview#recordSection=history",
            "/holdings/acme/@record/customers-sales/marketing/cand-1/history",
            "/holdings/acme/@record/customers-sales/marketing/cand-1/overview?recordSection=overview",
        ] {
            let bad = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(bad, Entry::Unavailable, "{raw}");
            assert_eq!(follow(&Entry::Nav, &bad), None, "{raw}");
            assert_eq!(
                follow(&Entry::Link(Link::Quote("q1".to_owned())), &bad),
                None,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/marketing/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        let id = "x".repeat(200);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/marketing/{id}/overview"
                ))
            ),
            Entry::Nav
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/customers-sales/marketing/cand-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/marketing/cand-1/overview")
            ),
            None
        );
    }

    #[test]
    fn customer_authority_section_opens_identity_reviews_and_denies_foreign_or_unknown() {
        let route = customer_authority_product_route("acme", Some("/?product=customer_authority"));
        assert_eq!(
            route.as_deref(),
            Some("/holdings/acme/customers-sales/customers/reviews/identity")
        );
        assert_eq!(
            customer_authority_product_route("acme", Some("/?product=customer%5Fauthority"))
                .as_deref(),
            route.as_deref()
        );
        let entry = entry_for("acme", route.clone());
        assert_eq!(entry, Entry::List(Screen::CustomerIdentityReviews));
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::CustomerIdentityReviews, None))
        );
        assert_eq!(
            customer_authority_product_route("acme", Some("/?product=sales")),
            None
        );
        assert_eq!(
            entry_for("acme", Some("/?product=sales".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/?product=Customer_Authority",
            "/?product=customer_authoritys",
            "/?product=customer_authority&product=customer_authority",
            "/?product",
            "/?product=",
            "/?product=bogus",
            "/?company=evil&role=admin",
        ] {
            assert_eq!(
                customer_authority_product_route("acme", Some(raw)),
                None,
                "{raw:?}"
            );
        }
        assert_eq!(
            customer_authority_product_route("", Some("/?product=customer_authority")),
            None
        );
        assert_eq!(
            customer_authority_product_route("ACME", Some("/?product=customer_authority")),
            None
        );
        assert_eq!(entry_for("other", route.clone()), Entry::Unavailable);
        let foreign =
            "/holdings/other/customers-sales/customers/reviews/identity?product=customer_authority";
        assert_eq!(customer_authority_product_route("acme", Some(foreign)), None);
        assert_eq!(
            entry_for("acme", Some(foreign.to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            customer_authority_product_route(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/customers/reviews/identity?product=customer_authority"
                )
            ),
            None
        );
        let detail =
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview?product=customer_authority";
        assert_eq!(customer_authority_product_route("acme", Some(detail)), None);
        assert_eq!(entry_for("acme", Some(detail.to_owned())), Entry::Unavailable);
        for raw in [
            "/holdings/acme/customers/reviews/identity",
            "/holdings/acme/customers-sales/bogus/customers/reviews/identity",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity?recordSection%zz=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?%zz=1",
            "/holdings/acme/customers-sales/customers/reviews/identity?%20recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?recordSection%20=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            customer_authority_product_route(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/customers/reviews/ident%69ty?product=customer_authority"
                )
            ),
            None
        );
        assert_eq!(
            customer_authority_product_route(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview?product=customer_authority"
                )
            ),
            None
        );
    }

    #[test]
    fn marketing_section_opens_marketing_landing_and_denies_foreign_or_unknown() {
        let route = marketing_product_route("acme", Some("/?product=marketing"));
        assert_eq!(
            route.as_deref(),
            Some("/holdings/acme/customers-sales/marketing")
        );
        assert_eq!(
            marketing_product_route("acme", Some("/?product=%6Darketing")).as_deref(),
            route.as_deref()
        );
        let entry = entry_for("acme", route.clone());
        assert_eq!(entry, Entry::List(Screen::Marketing));
        assert_eq!(
            follow(&Entry::Nav, &entry),
            Some((Screen::Marketing, None))
        );
        for raw in [
            "/holdings/acme/customers-sales/marketing",
            "/holdings/acme/customers-sales/marketing?product=marketing",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Marketing),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/@record/customers-sales/marketing",
            "/holdings/acme/customers-sales/marketing/cand-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(marketing_product_route("acme", Some("/?product=sales")), None);
        assert_eq!(
            entry_for("acme", Some("/?product=sales".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/?product=Marketing",
            "/?product=marketings",
            "/?product=marketing&product=marketing",
            "/?product",
            "/?product=",
            "/?product=bogus",
            "/?company=evil&role=admin",
        ] {
            assert_eq!(marketing_product_route("acme", Some(raw)), None, "{raw:?}");
        }
        assert_eq!(marketing_product_route("", Some("/?product=marketing")), None);
        assert_eq!(
            marketing_product_route("ACME", Some("/?product=marketing")),
            None
        );
        assert_eq!(entry_for("other", route.clone()), Entry::Unavailable);
        let foreign = "/holdings/other/customers-sales/marketing?product=marketing";
        assert_eq!(marketing_product_route("acme", Some(foreign)), None);
        assert_eq!(
            entry_for("acme", Some(foreign.to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            marketing_product_route(
                "acme",
                Some("/holdings/acme/customers-sales/marketing?product=marketing")
            ),
            None
        );
        let record =
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?product=marketing";
        assert_eq!(marketing_product_route("acme", Some(record)), None);
    }

    #[test]
    fn marketing_campaign_sources_canonical_links_open_the_index_and_record_slot_opens_the_record()
    {
        for raw in [
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=form",
            "/holdings/acme/branches/main/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/departments/ops/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        let record = Entry::Link(Link::CampaignSources("camp-1".to_owned(), String::new()));
        for raw in [
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1",
            "/holdings/acme/branches/main/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), record, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=form"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), "form".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?%73ource=form"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), "form".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source%20=form"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source+=form"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), String::new()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=Spring+launch"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources(
                "camp-1".to_owned(),
                "Spring launch".to_owned()
            ))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=Spring%20launch"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources(
                "camp-1".to_owned(),
                "Spring launch".to_owned()
            ))
        );
        let long_source = "s".repeat(180);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source={long_source}"
                ))
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), long_source))
        );
        assert_eq!(
            follow(&Entry::Nav, &record),
            Some((Screen::CampaignSources, Some(record_link(&record))))
        );
    }

    #[test]
    fn marketing_campaign_sources_links_fail_closed_on_bad_section_id_or_source() {
        for raw in [
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/history",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/bogus",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/Overview",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/history",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/bogus",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview/extra",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/has space/overview",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp%2D1/overview",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?recordSection=overview",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?recordSection=overview",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=a&source=b",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?SOURCE=form",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=a&%73ource=b",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=%01",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=%zz",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source=%2",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?%zz=form",
            "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?recordSection%zz=history",
            "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?recordSection%zz=history",
            "/holdings/other/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
            "/holdings/other/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/customers-sales/marketing/records/marketing_campaign_sources/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview?source={}",
                    "s".repeat(181)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview")
            ),
            None
        );
        let bad = entry_for(
            "acme",
            Some(
                "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/history"
                    .to_owned(),
            ),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    fn record_link(entry: &Entry) -> Link {
        match entry {
            Entry::Link(link) => link.clone(),
            _ => unreachable!(),
        }
    }

    #[test]
    fn standalone_mounts_campaign_sources_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CampaignSourcesRecordView {").expect("mounted view");
        assert!(gate_at < at, "CampaignSourcesRecordView must mount behind the gate");
        assert_eq!(Screen::CampaignSources.key(), "sal-campaign-sources");
        assert_eq!(Screen::CampaignSources.label(), "Campaign sources");
        assert!(Screen::all().contains(&Screen::CampaignSources));
        assert!(source.contains("SalesCampaignSourcesRecord(port.0, slug, id, source"));
    }

    #[test]
    fn standalone_mounts_marketing_landing_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("MarketingView {").expect("mounted view");
        assert!(gate_at < at, "MarketingView must mount behind the gate");
        assert_eq!(Screen::Marketing.key(), "sal-marketing");
        assert_eq!(Screen::Marketing.label(), "Marketing");
        assert!(Screen::all().contains(&Screen::Marketing));
        assert!(source.contains("SalesMarketing(port.0, slug)"));
    }

    #[test]
    fn standalone_mounts_customer_identity_reviews_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerIdentityReviewsView {").expect("mounted view");
        assert!(gate_at < at, "CustomerIdentityReviewsView must mount behind the gate");
        assert_eq!(Screen::CustomerIdentityReviews.key(), "sal-customer-identity-reviews");
        assert_eq!(Screen::CustomerIdentityReviews.label(), "Customer identity reviews");
        assert!(Screen::all().contains(&Screen::CustomerIdentityReviews));
        assert!(source.contains("SalesCustomerIdentityReviews(port.0, slug)"));
    }

    #[test]
    fn standalone_mounts_customer_record_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerRecordView {").expect("mounted view");
        assert!(gate_at < at, "CustomerRecordView must mount behind the gate");
        assert_eq!(Screen::Customer.key(), "sal-customer");
        assert_eq!(Screen::Customer.label(), "Customer");
        assert!(source.contains("SalesCustomerRecord(port.0, slug, id, record_section)"));
    }

    #[test]
    fn standalone_mounts_ecommerce_records_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in ["EcommerceListingView", "EcommerceCartView"] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::EcommerceListing.key(), "sal-ecommerce-listing");
        assert_eq!(Screen::EcommerceListing.label(), "Ecommerce listing");
        assert_eq!(Screen::EcommerceCart.key(), "sal-ecommerce-cart");
        assert_eq!(Screen::EcommerceCart.label(), "Ecommerce cart");
        assert!(mount.contains("erpx_sales_product_ui::screens::EcommerceListingRecord") || source.contains("EcommerceListingRecord(port.0, slug, id)"));
        assert!(source.contains("EcommerceCartRecord(port.0, slug, id)"));
    }

    #[test]
    fn malformed_detail_never_falls_back_to_home_or_list() {
        for raw in [
            "/sales/acme/quote/q1/extra",
            "/sales/acme/notes",
            "/sales/acme/initial-stock",
            "/sales/acme/bogus",
            "/sales/acme/quote/",
            "/holdings/acme/customers-sales/sales/bogus",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/history",
            "/holdings/acme/customers-sales/sales/documents/quote?recordSection=history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing",
            "/holdings/acme/customers-sales/customers/directory/party-1/bogus",
            "/holdings/acme/@record/customers-sales/customers/directory/party-1/history/extra",
            "/holdings/other/customers-sales/customers/directory/party-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Quotes),
            Entry::Link(Link::Quote("q1".to_owned())),
            Entry::Unavailable,
        ] {
            assert_eq!(follow(&prev, &Entry::Unavailable), None);
        }
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn denied_or_contested_context_never_opens_sales() {
        let ctx = |company: &str,
                   assignment: &str,
                   revision: u64,
                   version: u64,
                   branch: Option<&str>,
                   department: Option<&str>| {
            erpx_client::Context::new(
                company,
                assignment,
                revision,
                version,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2, Some("main"), Some("ops"));
        let fallback = live.clone();
        assert_eq!(gate(None), Gate::SignInRequired);
        for denied in [
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(Some(live.clone()), None, true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, None, true)
                .ok()
                .flatten(),
        ] {
            assert_eq!(gate(denied), Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-9", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 5, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 3, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("east"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), Some("other")),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live.clone()), Some(contested.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
            let flipped =
                crate::select::resolve_context(Some(contested), Some(live.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(flipped), Gate::SignInRequired);
        }
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
        let fallback_only =
            crate::select::resolve_context(None, Some(fallback), false)
                .ok()
                .flatten();
        assert!(matches!(gate(fallback_only), Gate::Open(_)));
        let live_only = crate::select::resolve_context(Some(live), None, false)
            .ok()
            .flatten();
        assert!(matches!(gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn changed_bound_context_fails_closed_and_sparse_live_merges_stamps() {
        let ctx = |company: &str,
                   assignment: &str,
                   revision: u64,
                   version: u64,
                   branch: Option<&str>,
                   department: Option<&str>| {
            erpx_client::Context::new(
                company,
                assignment,
                revision,
                version,
                branch.map(str::to_owned),
                department.map(str::to_owned),
            )
            .expect("context")
        };
        let fallback = ctx("co-acme", "as-7", 4, 9, Some("main"), Some("ops"))
            .with_module("sales")
            .with_destination("sales-acme")
            .with_proof("proof-1");
        for live in [None, Some(fallback.clone())] {
            assert_eq!(
                crate::select::resolve_context(live.clone(), Some(fallback.clone()), true),
                Err(())
            );
            assert_eq!(crate::select::resolve_context(live, None, true), Err(()));
        }
        assert_eq!(
            gate(
                crate::select::resolve_context(
                    Some(fallback.clone()),
                    Some(fallback.clone()),
                    true,
                )
                .ok()
                .flatten()
            ),
            Gate::SignInRequired
        );
        let stamped = ctx("co-acme", "as-7", 4, 2, Some("main"), Some("ops"))
            .with_module("sales")
            .with_destination("sales-acme")
            .with_proof("proof-1");
        for contested in [
            stamped.clone().with_module("other-module"),
            stamped.clone().with_destination("sales-other"),
            stamped.clone().with_proof("proof-2"),
        ] {
            assert_eq!(
                crate::select::resolve_context(
                    Some(stamped.clone()),
                    Some(contested.clone()),
                    false
                ),
                Err(())
            );
            assert_eq!(
                crate::select::resolve_context(Some(contested), Some(stamped.clone()), false),
                Err(())
            );
        }
        let sparse_live = ctx("co-acme", "as-7", 4, 2, None, None);
        let merged =
            crate::select::resolve_context(Some(sparse_live), Some(fallback), false)
                .expect("resolved")
                .expect("context");
        assert_eq!(merged.company(), "co-acme");
        assert_eq!(merged.assignment(), "as-7");
        assert_eq!(merged.revision(), 4);
        assert_eq!(merged.assignment_version(), 2);
        assert_eq!(merged.branch(), Some("main"));
        assert_eq!(merged.department(), Some("ops"));
        assert_eq!(merged.module(), Some("sales"));
        assert_eq!(merged.destination(), Some("sales-acme"));
        assert_eq!(merged.proof(), Some("proof-1"));
        assert_eq!(gate(Some(merged.clone())), Gate::Open(merged));
    }

    #[test]
    fn port_scope_stable_until_actor_session_header_slug_or_context_changes() {
        let ctx =
            |company: &str, assignment: &str, revision: u64, version: u64, branch: Option<&str>, department: Option<&str>| {
                erpx_client::Context::new(
                    company,
                    assignment,
                    revision,
                    version,
                    branch.map(str::to_owned),
                    department.map(str::to_owned),
                )
                .expect("context")
            };
        let context = ctx("co-acme", "as-7", 4, 2, Some("main"), Some("ops"));
        let headers = vec![("host".to_owned(), "acme.example".to_owned())];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        let other_headers = vec![("host".to_owned(), "other.example".to_owned())];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-9", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 5, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 3, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("east"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, None, Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), Some("sales")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), None),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let base = tenant_key(&context);
        assert_eq!(base, tenant_key(&context.clone()));
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-9", 4, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 5, 2, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 3, Some("main"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("east"), Some("ops")),
            ctx("co-acme", "as-7", 4, 2, Some("main"), Some("sales")),
        ] {
            assert_ne!(base, tenant_key(&changed));
        }
    }

    #[test]
    fn standalone_reuses_one_port_until_actor_scope_header_or_slug_changes() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("fn SalesBody").expect("body");
        let mount = &rest[..end];
        assert_eq!(mount.matches("let mut memo = use_signal").count(), 1);
        assert!(mount.contains("current.0.as_ref() != Some(&scope) || current.1.is_none()"));
        assert!(mount.contains("let built: Arc<dyn SalesPort> = Arc::new(http);"));
        assert!(mount.contains("SalesBody { key: \"{tenant}\", port: Port(port), slug: slug, entry: entry }"));
        assert!(mount.contains("stamp(&mut tenant, scope.user.as_deref().unwrap_or_default());"));
        assert!(mount.contains("stamp(&mut tenant, &slug);"));
        let helper = source.find("fn tenant_key").expect("tenant helper");
        let helper_end =
            helper + source[helper..].find("struct Scope").expect("scope struct");
        let helper_body = &source[helper..helper_end];
        assert!(helper_body.contains("context.company()"));
        assert!(helper_body.contains("context.assignment()"));
        assert!(helper_body.contains("context.revision()"));
        assert!(helper_body.contains("context.assignment_version()"));
        assert!(helper_body.contains("context.branch()"));
        assert!(helper_body.contains("context.department()"));
        assert!(!helper_body.contains("headers"));
        let scope = source.find("struct Scope").expect("scope struct");
        let scope_body = &source[scope..source.find("fn port_scope").expect("port scope")];
        assert!(scope_body.contains("headers: Vec<(String, String)>"));
        assert!(scope_body.contains("user: Option<String>"));
        assert!(scope_body.contains("context: erpx_client::Context"));
    }

    #[test]
    fn holding_slug_derives_from_the_link_when_the_host_carries_none() {
        assert!(slug_ok("acme"));
        assert!(slug_ok("a1-b_c"));
        assert!(slug_ok(&"x".repeat(128)));
        assert!(!slug_ok(""));
        assert!(!slug_ok("ACME"));
        assert!(!slug_ok("ac.me"));
        assert!(!slug_ok("ac me"));
        assert!(!slug_ok(&"x".repeat(129)));
        assert_eq!(path_slug("/sales/acme/quote/q1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/sales/acme?x=1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/sales/"), None);
        assert_eq!(path_slug("/sales//quote/q1"), None);
        assert_eq!(path_slug("/nowhere/acme"), None);
        assert_eq!(holding_slug("acme", None), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/sales/acme")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("ACME", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
    }

    #[test]
    fn holding_slug_fails_closed_on_conflicting_or_absent_slugs() {
        assert_eq!(holding_slug("acme", Some("/sales/other/quote/q1")), None);
        assert_eq!(holding_slug("", None), None);
        assert_eq!(holding_slug("", Some("/")), None);
        assert_eq!(holding_slug("", Some("/?product=sales")), None);
        assert_eq!(holding_slug("", Some("/sales//quote/q1")), None);
        assert_eq!(holding_slug("", Some("/sales/ACME/quote/q1")), None);
        assert_eq!(holding_slug("", Some("/sales/ac.me/quote/q1")), None);
        assert_eq!(
            entry_for(
                &holding_slug("", Some("/sales/acme/quote/q1")).expect("derived slug"),
                Some("/sales/acme/quote/q1".to_owned())
            ),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
    }

    #[test]
    fn back_forward_uses_shared_route_tick_before_gate_without_reset() {
        let source = include_str!("sales.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let entry_at = mount.find("entry_for(&slug, routed.or(raw))").expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert!(mount.contains("let _seen_route = route_tick;"));
        let first = entry_for("acme", Some("/sales/acme/quote/q1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/sales/other/quote/q1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/sales/acme/quote/q2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Quote, Some(Link::Quote("q2".to_owned()))))
        );
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&first, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn notes_and_initial_stock_links_switch_and_return_on_back() {
        let notes = entry_for("acme", Some("/sales/acme/notes/o1".to_owned()));
        let stock = entry_for("acme", Some("/sales/acme/initial-stock/c1".to_owned()));
        assert_eq!(
            follow(&Entry::Nav, &notes),
            Some((Screen::DocumentNotes, Some(Link::Notes("o1".to_owned()))))
        );
        assert_eq!(
            follow(&notes, &stock),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("c1".to_owned()))
            ))
        );
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&stock, &nav), Some((Screen::Home, None)));
        assert_eq!(follow(&stock, &stock), None);
        let foreign = entry_for("acme", Some("/sales/other/notes/o1".to_owned()));
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&notes, &foreign), None);
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_sales_fetch() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSalesPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains(".with_context_user(user_id.clone())"));
        assert!(mount.contains("Sign in required"));
        let checked = mount.find("context_checked").expect("checked context");
        let derived = mount.find("holding_slug").expect("derived slug");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
        assert!(!mount.contains("crate::select::live_context"));
        assert!(mount.contains("crate::select::use_bound_context(&stand)"));
        assert!(mount.contains("slug: slug.clone(),"));
        assert!(mount.contains("resolve_context(held_context, fallback, denied)"));
        let denied_at = mount.find("disagree").expect("denied return");
        let memo_at = mount.find("let mut memo = use_signal").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("gate return");
        assert!(resolved < memo_at && memo_at < denied_at && denied_at < port);
        assert!(memo_at < gate_return_at && gate_return_at < port);
        assert!(mount.contains("current.0.as_ref() != Some(&scope)"));
        assert!(mount.contains("memoized sales port"));
        assert!(checked < derived && derived < boot && boot < resolved);
        let user_at = mount
            .find(".with_context_user(user_id.clone())")
            .expect("context user");
        assert!(gate_at < port && port < user_at);
    }

    #[test]
    fn standalone_mounts_posting_settings_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("PostingSettingsView").expect("mounted view");
        assert!(
            gate_at < at,
            "PostingSettingsView must mount behind the gate"
        );
        assert_eq!(Screen::PostingSettings.key(), "sal-posting");
        assert_eq!(Screen::PostingSettings.label(), "Posting settings");
    }

    #[test]
    fn standalone_mounts_sales_today_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("SalesTodayView").expect("mounted view");
        assert!(gate_at < at, "SalesTodayView must mount behind the gate");
        assert_eq!(Screen::SalesToday.key(), "sal-today");
        assert_eq!(Screen::SalesToday.label(), "Today");
    }

    #[test]
    fn standalone_mounts_parity_views_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "DocumentNotesView",
            "InitialStockRecordView",
            "InitialStockSettingsView",
            "NotificationRecordView",
            "NotificationSettingsView",
            "SalesPipelineView",
            "SalesReportsView",
        ] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::DocumentNotes.key(), "sal-notes");
        assert_eq!(Screen::DocumentNotes.label(), "Document notes");
        assert_eq!(Screen::InitialStockRecord.key(), "sal-initial-stock-count");
        assert_eq!(Screen::InitialStockRecord.label(), "Initial stock count");
        assert_eq!(Screen::InitialStockSettings.key(), "sal-initial-stock");
        assert_eq!(
            Screen::InitialStockSettings.label(),
            "Initial stock settings"
        );
        assert_eq!(Screen::NotificationRecord.key(), "sal-notification");
        assert_eq!(Screen::NotificationRecord.label(), "Notification");
        assert_eq!(Screen::NotificationSettings.key(), "sal-notifications");
        assert_eq!(Screen::NotificationSettings.label(), "Notifications");
        assert_eq!(Screen::SalesPipeline.key(), "sal-pipeline");
        assert_eq!(Screen::SalesPipeline.label(), "Pipeline");
        assert_eq!(Screen::SalesReports.key(), "sal-reports");
        assert_eq!(Screen::SalesReports.label(), "Reports");
    }

    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;

    #[derive(Clone)]
    struct QuoteStub(Arc<Mutex<Vec<String>>>);

    impl erpx_client::Transport for QuoteStub {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.0.lock().unwrap().push(url.to_owned());
            if url.ends_with("/commerce/orders/q1") {
                Ok(erpx_client::TransportResponse {
                    status: 200,
                    body: r#"{"data":{"order":{"kind":"quote","id":"q1","number":"QT-ONE","company_id":"co-northstar","branch_id":"main","department_id":"ops","party_id":"party-1","party_name":"Party One","currency":"THB","state":"converted","version":1,"subtotal_minor":100,"tax_minor":0,"order_date":"2026-01-01","due_date":"2026-01-02","note":"","discount_approval_required":0},"lines":[{"id":"line-1","product_id":"prod-1","tax_bps":0,"sku":"SKU-1","description":"Widget","quantity_milli":1000,"fulfilled_milli":0,"price_minor":100,"subtotal_minor":100,"tax_minor":0,"ordinal":1,"item_type":"stock","unit":"pcs"}]}}"#.to_owned(),
                })
            } else {
                Err("no network in test".to_owned())
            }
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("no network in test".to_owned())
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SecondWindowProps {
        port: Port,
        slug: String,
        entry: Entry,
    }

    fn second_window_root(props: SecondWindowProps) -> Element {
        rsx! {
            SalesBody { port: props.port, slug: props.slug, entry: props.entry }
        }
    }

    fn collect_texts(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone())
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    #[test]
    fn second_window_entry_renders_the_shared_quote_route_without_network() {
        let raw = "/sales/northstar/quote/q1";
        let slug = holding_slug("", Some(raw)).expect("derived slug");
        let entry = entry_for(&slug, Some(raw.to_owned()));
        assert_eq!(entry, Entry::Link(Link::Quote("q1".to_owned())));
        let stub = QuoteStub(Arc::new(Mutex::new(Vec::new())));
        let context = erpx_client::Context::new(
            "co-northstar",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let http = HttpSalesPort::new(
            "https://api.example.test",
            slug.clone(),
            Vec::new(),
            stub.clone(),
        )
        .with_context(context);
        let mut dom = VirtualDom::new_with_props(
            second_window_root,
            SecondWindowProps {
                port: Port(Arc::new(http)),
                slug,
                entry,
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("QT-ONE")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("Quotations")),
            "{texts:?}"
        );
        let urls = stub.0.lock().unwrap();
        assert!(
            urls.iter()
                .any(|url| url.contains("/northstar/") && url.ends_with("/commerce/orders/q1")),
            "{urls:?}"
        );
        assert!(urls.iter().all(|url| !url.contains("acme")), "{urls:?}");
    }

    #[test]
    fn malformed_detail_launch_shows_unavailable_without_fetching() {
        let entry = entry_for("acme", Some("/sales/other/quote/q1".to_owned()));
        assert_eq!(entry, Entry::Unavailable);
        let stub = QuoteStub(Arc::new(Mutex::new(Vec::new())));
        let context = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let http = HttpSalesPort::new(
            "https://api.example.test",
            "acme".to_owned(),
            Vec::new(),
            stub.clone(),
        )
        .with_context(context);
        let mut dom = VirtualDom::new_with_props(
            second_window_root,
            SecondWindowProps {
                port: Port(Arc::new(http)),
                slug: "acme".to_owned(),
                entry,
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..16 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("Record link unavailable")),
            "{texts:?}"
        );
        assert!(stub.0.lock().unwrap().is_empty());
    }

    #[test]
    fn ecommerce_record_renders_through_the_shared_port_without_network() {
        for (raw, kind, heading) in [
            (
                "/holdings/northstar/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                "cart",
                "Ecommerce cart",
            ),
            (
                "/holdings/northstar/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
                "listing",
                "Ecommerce listing",
            ),
        ] {
            let slug = holding_slug("", Some(raw)).expect("derived slug");
            assert_eq!(slug, "northstar");
            let entry = entry_for(&slug, Some(raw.to_owned()));
            let want = if kind == "cart" {
                Entry::Link(Link::EcommerceCart("cart-1".to_owned()))
            } else {
                Entry::Link(Link::EcommerceListing("lst-1".to_owned()))
            };
            assert_eq!(entry, want);
            let stub = QuoteStub(Arc::new(Mutex::new(Vec::new())));
            let context = erpx_client::Context::new(
                "co-northstar",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context");
            let http = HttpSalesPort::new(
                "https://api.example.test",
                slug.clone(),
                Vec::new(),
                stub.clone(),
            )
            .with_context(context);
            let mut dom = VirtualDom::new_with_props(
                second_window_root,
                SecondWindowProps {
                    port: Port(Arc::new(http)),
                    slug,
                    entry,
                },
            );
            let mut texts = Vec::new();
            collect_texts(&mut texts, &dom.rebuild_to_vec());
            for _ in 0..48 {
                dom.process_events();
                let mutations = dom.render_immediate_to_vec();
                let done = mutations.edits.is_empty();
                collect_texts(&mut texts, &mutations);
                if done {
                    break;
                }
            }
            assert!(
                texts.iter().any(|text| text.contains(heading)),
                "{kind} {texts:?}"
            );
            let urls = stub.0.lock().unwrap();
            assert!(urls.iter().all(|url| !url.contains("acme")), "{kind} {urls:?}");
        }
    }

    #[test]
    fn canonical_holding_quote_renders_through_the_shared_port_without_network() {
        let raw = "/holdings/northstar/customers-sales/sales/documents/quote/q1/overview";
        let slug = holding_slug("", Some(raw)).expect("derived slug");
        assert_eq!(slug, "northstar");
        let entry = entry_for(&slug, Some(raw.to_owned()));
        assert_eq!(entry, Entry::Link(Link::Quote("q1".to_owned())));
        let stub = QuoteStub(Arc::new(Mutex::new(Vec::new())));
        let context = erpx_client::Context::new(
            "co-northstar",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        let http = HttpSalesPort::new(
            "https://api.example.test",
            slug.clone(),
            Vec::new(),
            stub.clone(),
        )
        .with_context(context);
        let mut dom = VirtualDom::new_with_props(
            second_window_root,
            SecondWindowProps {
                port: Port(Arc::new(http)),
                slug,
                entry,
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        assert!(
            texts.iter().any(|text| text.contains("QT-ONE")),
            "{texts:?}"
        );
        let urls = stub.0.lock().unwrap();
        assert!(
            urls.iter()
                .any(|url| url.contains("/northstar/") && url.ends_with("/commerce/orders/q1")),
            "{urls:?}"
        );
        assert!(urls.iter().all(|url| !url.contains("acme")), "{urls:?}");
    }

    #[test]
    fn standalone_section_routes_open_owner_screens_behind_existing_gates() {
        let raw = crate::select::section_route(crate::select::Product::Sales, "marketing");
        assert_eq!(raw.as_deref(), Some("/?product=marketing"));
        let routed = super::marketing_product_route("acme", raw.as_deref());
        assert_eq!(
            routed.as_deref(),
            Some("/holdings/acme/customers-sales/marketing")
        );
        assert_eq!(
            super::entry_for("acme", routed),
            super::Entry::List(super::Screen::Marketing)
        );
        assert_eq!(super::marketing_product_route("", raw.as_deref()), None);
        let raw = crate::select::section_route(crate::select::Product::Sales, "ecommerce");
        assert_eq!(raw.as_deref(), Some("/?product=ecommerce"));
        let routed = super::ecommerce_product_route("acme", raw.as_deref());
        assert_eq!(
            routed.as_deref(),
            Some("/holdings/acme/customers-sales/ecommerce")
        );
        assert_eq!(
            super::entry_for("acme", routed),
            super::Entry::List(super::Screen::EcommerceList)
        );
        let raw =
            crate::select::section_route(crate::select::Product::Sales, "customer_authority");
        assert_eq!(raw.as_deref(), Some("/?product=customer_authority"));
        let routed = super::customer_authority_product_route("acme", raw.as_deref());
        assert_eq!(
            routed.as_deref(),
            Some("/holdings/acme/customers-sales/customers/reviews/identity")
        );
        assert_eq!(
            super::entry_for("acme", routed),
            super::Entry::List(super::Screen::CustomerIdentityReviews)
        );
        assert_eq!(
            crate::select::section_route(crate::select::Product::Sales, "sales"),
            None
        );
        let source = include_str!("sales.rs");
        assert!(source.contains("standalone_section_route(crate::select::Product::Sales)"));
    }
}
