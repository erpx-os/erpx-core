use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dioxus::prelude::*;
use erpx_sales_product_ui::port::{IsMasterReceipt, IsProductIn, IsWarehouseIn};
use erpx_sales_product_ui::{
    ChooseWorkRole, Doc, DocPage, DocumentNotes, FollowupRecord, FuCreate,
    FuReceipt, FuView, Fut, HttpSalesPort, InitialStockRecord, InitialStockSettings,
    InvoiceSettlement, IsSeedIn, IsSeedReceipt, IsView, NotificationRecord,
    NotificationSettings, OrderList, OrderRecord, PostingSettings, PricingList, PricingRecord,
    QuoteList, RepFilters, RepView, SalesCustomerRecord, SalesCustomers, SalesError, SalesHome,
    SalesPipeline, SalesPort, SalesQuoteRecord, SalesReports, SalesReturns, SalesToday,
    ServiceCatalogue,
    TdFilters, TdView, WorkRoleChoices, WorkRoleOption,
};

use erpx_sales_product_ui::screens::{
    EcommerceCartRecord, EcommerceChannelRecord, EcommerceList, EcommerceListingRecord,
    SalesCampaignSourcesRecord, SalesCustomerAccessRecord, SalesCustomerContacts,
    SalesCustomerDuplicateRecord, SalesCustomerDuplicateReviews, SalesCustomerIdentityReviews, SalesMarketing,
    SalesMarketingCandidateRecord, SalesPipelineRecord,
};

use erpx_crm_product_ui::{CrmPort, HttpCrmPort, MarketingReportsPanel};

use crate::role_choice::{
    HttpRolePort, RoleEntry, RoleError, RoleList, RolePort, RoleWrap, role_query, roles_revoked,
    visible_options,
};
use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn SalesPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct EngagementWrap {
    engagement: Arc<dyn erpx_marketing_product_ui::MarketingEngagementPort>,
    campaign: Arc<dyn erpx_marketing_product_ui::MarketingCampaignCreatePort>,
    cost: Arc<dyn erpx_marketing_product_ui::MarketingCampaignCostPort>,
    candidates: Arc<dyn erpx_marketing_product_ui::MarketingLeadCandidatePort>,
    handoff: Arc<dyn erpx_marketing_product_ui::MarketingCandidateHandoffPort>,
    assets: Option<Arc<dyn erpx_marketing_product_ui::MarketingAssetPort>>,
    reports: Option<Arc<dyn CrmPort>>,
}

impl EngagementWrap {
    fn from_http<T: erpx_client::Transport + Send + Sync + 'static>(
        http: Arc<erpx_marketing_product_ui::HttpMarketingEngagementPort<T>>,
    ) -> Self {
        Self {
            engagement: http.clone(),
            campaign: http.clone(),
            cost: http.clone(),
            handoff: http.clone(),
            candidates: http,
            assets: None,
            reports: None,
        }
    }
}

impl PartialEq for EngagementWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.engagement, &other.engagement)
            && match (&self.reports, &other.reports) {
                (None, None) => true,
                (Some(left), Some(right)) => Arc::ptr_eq(left, right),
                _ => false,
            }
    }
}

fn marketing_engagement_live(
    company_id: &str,
    work: &erpx_client::WorkContext,
) -> bool {
    matches!(erpx_client::now_ms(), Some(now) if now > 0 && work.valid() && matches!(work.expires_at(), Some(expires) if expires > now))
        && work.company_id() == Some(company_id)
        && work.modules().iter().any(|module| module == "marketing")
}

fn marketing_engagement_revoked(
    company_id: &str,
    work: Option<&erpx_client::WorkContext>,
) -> bool {
    work.is_some_and(|work| !marketing_engagement_live(company_id, work))
}

fn marketing_engagement_access(
    company_id: String,
    work: Option<&erpx_client::WorkContext>,
) -> erpx_marketing_product_ui::EngagementAccess {
    let revoked = marketing_engagement_revoked(&company_id, work);
    let live = work.filter(|work| marketing_engagement_live(&company_id, work));
    erpx_marketing_product_ui::EngagementAccess {
        company_id,
        can_read: revoked
            || live.is_some_and(|work| {
                work.permissions()
                    .iter()
                    .any(|permission| permission == "records.read")
            }),
        can_write: !revoked
            && live.is_some_and(|work| {
                work.permissions()
                    .iter()
                    .any(|permission| permission == "records.write")
            }),
    }
}

fn campaign_cost_allowed(
    company_id: &str,
    work: Option<&erpx_client::WorkContext>,
) -> bool {
    work.is_some_and(|work| {
        marketing_engagement_live(company_id, work)
            && work
                .permissions()
                .iter()
                .any(|permission| permission == "finance.read")
    })
}

fn candidate_handoff_allowed(
    company_id: &str,
    work: Option<&erpx_client::WorkContext>,
    actor_id: Option<&str>,
    can_write: bool,
) -> bool {
    can_write
        && actor_id.is_some_and(|actor| !actor.trim().is_empty())
        && work.is_some_and(|work| {
            marketing_engagement_live(company_id, work)
                && work
                    .permissions()
                    .iter()
                    .any(|permission| permission == "commerce.read")
                && work
                    .permissions()
                    .iter()
                    .any(|permission| permission == "commerce.sales")
        })
}

fn valid_campaign_id(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn candidate_campaign(
    rows: &[erpx_marketing_product_ui::CandidateRow],
    candidate_id: &str,
) -> Option<String> {
    let mut found: Option<String> = None;
    let mut seen = false;
    for row in rows {
        if row.id == candidate_id {
            if seen {
                return None;
            }
            seen = true;
            found = row.attribution.get("campaignId").cloned();
        }
    }
    found.filter(|campaign_id| valid_campaign_id(campaign_id))
}

fn marketing_asset_from_route(slug: &str, raw: &str) -> Option<Option<String>> {
    let bare = raw.split('#').next().unwrap_or_default();
    let path = bare.split('?').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query).unwrap_or_default();
    let mut found: Option<&str> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let Some(key) = pct_decode(raw_key, false) else {
            continue;
        };
        if key != b"assetId" {
            continue;
        }
        if found.is_some() {
            return Some(None);
        }
        found = Some(raw_value);
    }
    let raw_value = found?;
    let parts: Vec<&str> = renderer_stripped_path(path).split('/').collect();
    let rest = &bare[path.len()..];
    let scoped = if parts.as_slice() == ["", "marketing"] {
        slug.is_empty() || slug_ok(slug)
    } else if parts.len() >= 4
        && parts[0].is_empty()
        && parts[1] == "holdings"
        && parts[2] == slug
        && slug_ok(slug)
    {
        match customers_sales_at(&parts) {
            Some(root) => {
                let scope = &parts[3..root];
                let branch = (scope.first() == Some(&"branches"))
                    .then(|| scope.get(1).copied())
                    .flatten();
                parts.len() == root + 2
                    && parts[root + 1] == "marketing"
                    && scope.last() != Some(&"@record")
                    && !branch_id_disagrees(branch, rest)
            }
            None => {
                let at = parts.len() - 1;
                let scope = &parts[3..at];
                let branch = (scope.first() == Some(&"branches"))
                    .then(|| scope.get(1).copied())
                    .flatten();
                parts[at] == "marketing"
                    && !parts.contains(&"customers-sales")
                    && scope_ok(scope)
                    && scope.last() != Some(&"@record")
                    && !branch_id_disagrees(branch, rest)
            }
        }
    } else {
        false
    };
    if !scoped {
        return Some(None);
    }
    let spaced = raw_value.replace('+', " ");
    let Some(decoded) = pct_decode(&spaced, false)
        .and_then(|bytes| String::from_utf8(bytes).ok())
    else {
        return Some(None);
    };
    let id = decoded.trim();
    if id.is_empty() || id.chars().count() > 200 || id.chars().any(char::is_control) {
        return Some(None);
    }
    Some(Some(id.to_owned()))
}

fn marketing_selected_asset(slug: &str, raw: Option<&str>, can_read: bool) -> Option<String> {
    if !can_read {
        return None;
    }
    match raw.map(|raw| marketing_asset_from_route(slug, raw)) {
        Some(Some(Some(id))) => Some(id),
        Some(Some(None)) => Some(String::new()),
        _ => None,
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
    CustomerContacts,
    Customer,
    CustomerDuplicate,
    CustomerAccess,
    CustomerIdentityReviews,
    CustomerDuplicateReviews,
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
    MarketingCandidate,
    EcommerceListing,
    EcommerceCart,
    EcommerceChannel,
    EcommerceList,
    RoleChoice,
}

impl Screen {
    fn all() -> [Screen; 31] {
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
            Screen::CustomerDuplicateReviews,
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
            Screen::EcommerceListing,
            Screen::EcommerceCart,
            Screen::EcommerceChannel,
            Screen::EcommerceList,
            Screen::CampaignSources,
            Screen::Marketing,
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
            Screen::CustomerContacts => "sal-customer-contacts",
            Screen::Customer => "sal-customer",
            Screen::CustomerDuplicate => "sal-customer-duplicate",
            Screen::CustomerAccess => "sal-customer-access",
            Screen::CustomerIdentityReviews => "sal-customer-identity-reviews",
            Screen::CustomerDuplicateReviews => "sal-customer-duplicate-reviews",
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
            Screen::MarketingCandidate => "sal-marketing-candidate",
            Screen::EcommerceListing => "sal-ecommerce-listing",
            Screen::EcommerceCart => "sal-ecommerce-cart",
            Screen::EcommerceChannel => "sal-ecommerce-channel",
            Screen::EcommerceList => "sal-ecommerce-list",
            Screen::RoleChoice => "sal-role-choice",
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
            Screen::CustomerContacts => "Contacts",
            Screen::Customer => "Customer",
            Screen::CustomerDuplicate => "Duplicate customer review",
            Screen::CustomerAccess => "Customer access review",
            Screen::CustomerIdentityReviews => "Customer identity reviews",
            Screen::CustomerDuplicateReviews => "Customer duplicate reviews",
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
            Screen::MarketingCandidate => "Marketing candidate",
            Screen::EcommerceListing => "Ecommerce listing",
            Screen::EcommerceCart => "Ecommerce cart",
            Screen::EcommerceChannel => "Ecommerce channel",
            Screen::EcommerceList => "Ecommerce carts",
            Screen::RoleChoice => "Work role",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text != "."
        && text != ".."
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
    (3..parts.len()).find(|&index| {
        parts[index] == "customers-sales" && scope_ok(&parts[3..index])
    })
}

fn renderer_stripped_path(path: &str) -> &str {
    match path
        .strip_prefix("/dom")
        .or_else(|| path.strip_prefix("/blitz"))
    {
        Some(rest) if rest.starts_with('/') => rest,
        _ => path,
    }
}

fn marketing_candidate_record_path(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let Some(root) = customers_sales_at(&parts) else {
        return false;
    };
    parts.get(root + 1) == Some(&"marketing")
        && parts
            .get(root + 2)
            .is_some_and(|id| !id.is_empty())
}

fn marketing_candidate_record_shape(path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    parts.get(1) == Some(&"holdings")
        && parts.windows(3).any(|window| {
            window[0] == "customers-sales" && window[1] == "marketing" && !window[2].is_empty()
        })
}

fn path_slug(raw: &str) -> Option<String> {
    let raw_path = raw.split(['?', '#']).next().unwrap_or_default();
    let stripped = renderer_stripped_path(raw_path);
    let path = if marketing_candidate_record_path(stripped) {
        stripped
    } else {
        raw_path
    };
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() >= 4 && parts[0].is_empty() && parts[1] == "holdings" && slug_ok(parts[2]) {
        if let Some(root) = customers_sales_at(&parts) {
            let tail = &parts[root + 1..];
            if tail.is_empty()
                || (tail[0] == "sales"
                    && (tail.len() == 1 || tail[1] == "documents")
                    && (tail.len() <= 2 || tail[2] == "quote" || tail[2] == "sales"))
                || (tail[0] == "sales" && tail.len() == 2 && tail[1] == "today")
                || (tail[0] == "sales" && tail.len() == 2 && tail[1] == "reports")
                || (tail[0] == "sales"
                    && tail.len() >= 2
                    && tail[1] == "pipeline"
                    && (tail.len() == 2
                        || (tail.len() >= 3
                            && !tail[2].is_empty()
                            && !tail[2].contains('%')
                            && tail[2].trim() == tail[2]
                            && id_ok(tail[2])
                            && (tail.len() == 3 || (tail.len() == 4 && tail[3] == "overview")))))
                || (tail[0] == "sales" && tail.len() > 1 && tail[1] == "followups")
                || (tail[0] == "sales" && tail.len() == 2 && tail[1] == "settings")
                || (tail[0] == "sales"
                    && tail.len() == 3
                    && tail[1] == "settings"
                    && tail[2] == "initial-stock")
                || (tail[0] == "sales"
                    && tail.len() == 3
                    && tail[1] == "settings"
                    && tail[2] == "posting")
                || (tail[0] == "sales"
                    && tail.len() == 3
                    && tail[1] == "settings"
                    && tail[2] == "services")
                || (tail[0] == "sales"
                    && tail.len() == 4
                    && tail[1] == "settings"
                    && tail[2] == "initial-stock"
                    && !tail[3].contains('%')
                    && tail[3].trim() == tail[3]
                    && id_ok(tail[3]))
                || (tail[0] == "sales" && tail.len() > 1 && tail[1] == "pricing")
                || (tail[0] == "ecommerce" && (tail.len() == 1 || tail[1] == "records"))
                || (tail[0] == "ecommerce"
                    && tail.len() == 3
                    && !tail[1].is_empty()
                    && tail[2] == "overview")
                || (tail[0] == "customers"
                    && (tail.len() == 1
                        || (tail.len() > 1
                            && (tail[1] == "directory"
                                || tail[1] == "contacts"
                                || tail[1] == "prospects"))))
                || (tail[0] == "customers"
                    && tail.len() >= 4
                    && tail[1] == "records"
                    && tail[2] == "party"
                    && !tail[3].contains('%')
                    && tail[3].trim() == tail[3]
                    && id_ok(tail[3])
                    && (tail.len() == 4 || (tail.len() == 5 && tail[4] == "overview")))
                || (tail.len() >= 2
                    && tail[0] == "customers"
                    && tail[1] == "reviews"
                    && (tail.len() == 2
                        || tail[2] == "duplicates"
                        || tail[2] == "identity"
                        || tail[2] == "access"))
                || tail[0] == "marketing"
            {
                return Some(parts[2].to_owned());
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
    EcommerceChannel(String),
    Customer(String, String),
    CustomerDuplicate(String, String),
    CustomerAccess(String, String),
    Pipeline(String, String),
    CampaignSources(String, String),
    MarketingCandidate(String, String),
    RoleChoice(RoleEntry),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct StockSel {
    wh: Option<String>,
    prod: Option<String>,
    date: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct FuPreset {
    order: Option<String>,
    owner: Option<String>,
    status: Option<String>,
    q: Option<String>,
    fresh: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    List(Screen),
    StockSettings(StockSel),
    Reports(RepFilters),
    Followups(FuPreset),
    Link(Link),
    Unavailable,
}

fn role_entry(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    if role.next.split('/').nth(2) != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn role_choices(list: &RoleList, company: &str, next: &str) -> WorkRoleChoices {
    let options = visible_options(list, company);
    let live = !roles_revoked(list, company)
        && list.selected.is_some()
        && options.iter().any(|option| {
            Some(option.id.as_str()) == list.selected.as_deref()
                && option.version == list.selected_version
        });
    WorkRoleChoices {
        company_id: list.company.clone(),
        company_name: list.company.clone(),
        revision: list.revision,
        selected_id: live.then(|| list.selected.clone()).flatten(),
        target: live.then(|| next.to_owned()),
        options: options
            .into_iter()
            .map(|option| WorkRoleOption {
                assignment_id: option.id,
                assignment_version: option.version,
                label: option.label,
                purchase_purpose: String::new(),
                source_record: false,
            })
            .collect(),
    }
}

fn role_error(error: &RoleError) -> SalesError {
    match error {
        RoleError::Unauthenticated(_) => SalesError::Unauthorized,
        RoleError::Http { status: 403, .. } => SalesError::Forbidden,
        RoleError::Http { status: 404, .. } => SalesError::NotFound,
        RoleError::Http { status: 401, .. } => SalesError::Unauthorized,
        RoleError::Http { message, .. } => SalesError::Unavailable(message.clone()),
        RoleError::Conflict(message) => SalesError::Conflict(message.clone()),
        RoleError::Transport(message) | RoleError::Malformed(message) => {
            SalesError::Unavailable(message.clone())
        }
    }
}

fn apps_href(slug: &str) -> String {
    if slug.is_empty() {
        String::new()
    } else {
        format!("/apps/{slug}")
    }
}

fn role_retry(error: &RoleError) -> bool {
    !matches!(
        role_error(error),
        SalesError::Forbidden | SalesError::NotFound
    )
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

fn launch_path_ok(path: &str) -> bool {
    matches!(path, "/launch" | "/dom/launch" | "/blitz/launch")
}

fn launch_params(query: Option<&str>) -> Option<(String, String)> {
    let query = query?;
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = launch_pct(key).unwrap_or_default();
        match key.as_str() {
            "companyId" => {
                if company.is_some() {
                    return None;
                }
                company = Some(launch_pct(value)?);
            }
            "next" => {
                if next.is_some() {
                    return None;
                }
                next = Some(launch_pct(value)?);
            }
            _ => {}
        }
    }
    match (company, next) {
        (Some(company), Some(next)) => Some((company, next)),
        _ => None,
    }
}

fn launch_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn launch_company(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if !launch_path_ok(path) {
        return None;
    }
    let (company, _) = launch_params(query)?;
    launch_company_ok(&company).then_some(company)
}

fn launch_entry(slug: &str, query: Option<&str>) -> Entry {
    let Some((company, next)) = launch_params(query) else {
        return Entry::Unavailable;
    };
    if !launch_company_ok(&company)
        || next.chars().count() > 2000
        || !erpx_ui::valid_return_path(&next)
    {
        return Entry::Unavailable;
    }
    let head = next.split('#').next().unwrap_or_default();
    let npath = head.split('?').next().unwrap_or_default();
    let suffix = &head[npath.len()..];
    let parts: Vec<&str> = npath.split('/').collect();
    if parts.len() < 4 || parts[0] != "" || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts[3..]
        .iter()
        .any(|segment| matches!(*segment, "launch" | "." | ".."))
    {
        return Entry::Unavailable;
    }
    let launch_branch = (parts.get(3) == Some(&"branches"))
        .then(|| parts.get(4).copied())
        .flatten();
    let mut rest = &parts[3..];
    if rest.first() == Some(&"branches") {
        if rest.len() < 2 || !slug_ok(rest[1]) {
            return Entry::Unavailable;
        }
        rest = &rest[2..];
        if rest.first() == Some(&"departments") {
            if rest.len() < 2 || !slug_ok(rest[1]) {
                return Entry::Unavailable;
            }
            rest = &rest[2..];
        }
    } else if rest.first() == Some(&"departments") {
        if rest.len() < 2 || !slug_ok(rest[1]) {
            return Entry::Unavailable;
        }
        rest = &rest[2..];
    }
    if rest.is_empty() {
        return Entry::Unavailable;
    }
    let at = usize::from(rest.first() == Some(&"@record"));
    let dest = &rest[at..];
    let sales_dest = dest.len() >= 2
        && dest[0] == "customers-sales"
        && matches!(dest[1], "sales" | "ecommerce" | "customers" | "marketing");
    let marketing_dest = dest.first() == Some(&"marketing")
        && !dest.iter().any(|segment| segment.contains('%'));
    let product_entry = dest.len() == 1 && dest[0] == "product-entry";
    let root_dest = dest.len() == 1 && dest[0] == "customers-sales";
    let role_dest = dest.len() == 1 && dest[0] == "choose-work-role";
    if !sales_dest && !marketing_dest && !product_entry && !role_dest && !root_dest {
        return Entry::Unavailable;
    }
    if (marketing_dest || (sales_dest && matches!(dest[1], "marketing" | "sales")))
        && branch_id_disagrees(launch_branch, suffix)
    {
        return Entry::Unavailable;
    }
    let normalized = format!("/holdings/{slug}/{}{suffix}", rest.join("/"));
    match entry_for(slug, Some(normalized)) {
        Entry::Nav if sales_dest || marketing_dest || product_entry || root_dest => Entry::Nav,
        Entry::Nav => Entry::Unavailable,
        other => other,
    }
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query);
    if launch_path_ok(path) {
        return launch_entry(slug, query);
    }
    if path.starts_with("/launch/")
        || path.starts_with("/dom/launch/")
        || path.starts_with("/blitz/launch/")
    {
        return Entry::Unavailable;
    }
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry(slug, query);
    }
    let stripped = renderer_stripped_path(path);
    if stripped != path && marketing_candidate_record_path(stripped) {
        return entry_for_holding_marketing(stripped, slug, &raw[path.len()..]);
    }
    if stripped != path && marketing_candidate_record_shape(stripped) {
        return Entry::Unavailable;
    }
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.get(3) == Some(&"choose-work-role") {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry(slug, query);
        }
        let ecommerce_root = customers_sales_at(&parts).or_else(|| {
            parts
                .iter()
                .position(|segment| *segment == "customers-sales")
        });
        if let Some(root) = ecommerce_root {
            if parts.get(root + 1) == Some(&"ecommerce") {
                return entry_for_holding_ecommerce(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"customers")
                && (parts.get(root + 2) == Some(&"directory")
                    || parts.get(root + 2) == Some(&"records")
                    || parts.get(root + 2) == Some(&"contacts")
                    || parts.get(root + 2) == Some(&"prospects")
                    || parts.len() == root + 2)
            {
                return entry_for_holding_customer(path, slug, &raw[path.len()..]);
            }
        }
        let review_root = customers_sales_at(&parts).or_else(|| {
            parts
                .iter()
                .position(|segment| *segment == "customers-sales")
        });
        if let Some(root) = review_root {
            if parts.get(root + 1) == Some(&"customers")
                && parts.get(root + 2) == Some(&"reviews")
                && parts.get(root + 3) == Some(&"duplicates")
            {
                return entry_for_holding_duplicate_review(path, slug, &raw[path.len()..]);
            }
            if parts.get(root + 1) == Some(&"customers")
                && parts.get(root + 2) == Some(&"reviews")
                && parts.get(root + 3) == Some(&"identity")
            {
                return entry_for_holding_identity_review(path, slug, &raw[path.len()..]);
            }
            if parts.get(root + 1) == Some(&"customers")
                && parts.get(root + 2) == Some(&"reviews")
                && parts.get(root + 3) == Some(&"access")
            {
                return entry_for_holding_access_review(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"marketing") {
                return entry_for_holding_marketing(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(entry) = bare_marketing_entry(path, slug, &raw[path.len()..]) {
            return entry;
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"today")
            {
                return entry_for_holding_today(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"reports")
            {
                return entry_for_holding_reports(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"pipeline")
            {
                return entry_for_holding_pipeline(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"settings")
                && parts.get(root + 3) == Some(&"initial-stock")
            {
                return entry_for_holding_initial_stock(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"settings")
                && (parts.get(root + 3) == Some(&"posting") || parts.len() == root + 3)
            {
                return entry_for_holding_posting(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"settings")
                && parts.get(root + 3) == Some(&"services")
            {
                return entry_for_holding_services(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"pricing")
            {
                return entry_for_holding_price_list(path, slug, &raw[path.len()..]);
            }
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.get(root + 1) == Some(&"sales")
                && parts.get(root + 2) == Some(&"followups")
            {
                return entry_for_holding_followup(path, slug, &raw[path.len()..]);
            }
        }
        if parts
            .windows(3)
            .any(|window| matches!(window, ["customers", "reviews", "duplicates"]))
        {
            return entry_for_holding_duplicate_review(path, slug, &raw[path.len()..]);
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
            return entry_for_holding_access_review(path, slug, &raw[path.len()..]);
        }
        if let Some(root) = customers_sales_at(&parts) {
            if parts.len() == root + 1 {
                if parts[2] != slug || section_key_ambiguous(&raw[path.len()..]) {
                    return Entry::Unavailable;
                }
                return if root > 3 && parts[root - 1] == "@record" {
                    Entry::Nav
                } else {
                    Entry::List(Screen::Home)
                };
            }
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
    if parts.len() != 5 && parts.len() != 6 || parts[0] != "" || parts[1] != "sales" || parts[2] != slug {
        return Entry::Unavailable;
    }
    if parts.len() == 6
        && (parts[5] != "overview"
            || !matches!(parts[3], "quote" | "order" | "price" | "followup")
            || section_key_ambiguous(&raw[path.len()..]))
    {
        return Entry::Unavailable;
    }
    if parts[3] == "notes"
        && (section_key_ambiguous(&raw[path.len()..])
            || notes_key_ambiguous(&raw[path.len()..]))
    {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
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

fn pct_decode(text: &str, plus: bool) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = hex_val(*bytes.get(index + 1)?)?;
            let low = hex_val(*bytes.get(index + 2)?)?;
            out.push(high * 16 + low);
            index += 3;
        } else if plus && bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    Some(out)
}

fn section_key_ambiguous(rest: &str) -> bool {
    rest.split(['?', '#', '&', ';'])
        .filter_map(|pair| pair.split('=').next())
        .any(|key| match pct_decode(key, false) {
            Some(decoded) => {
                let start = decoded
                    .iter()
                    .position(|byte| *byte > b' ')
                    .unwrap_or(decoded.len());
                let end = decoded
                    .iter()
                    .rposition(|byte| *byte > b' ')
                    .map(|index| index + 1)
                    .unwrap_or(0);
                decoded
                    .get(start..end)
                    .is_some_and(|trimmed| trimmed.eq_ignore_ascii_case(b"recordsection"))
            }
            None => true,
        })
}

fn notes_key_ambiguous(rest: &str) -> bool {
    rest.split(['?', '#', '&', ';'])
        .filter_map(|pair| pair.split('=').next())
        .any(|key| match pct_decode(key, false) {
            Some(decoded) => {
                let start = decoded
                    .iter()
                    .position(|byte| *byte > b' ')
                    .unwrap_or(decoded.len());
                let end = decoded
                    .iter()
                    .rposition(|byte| *byte > b' ')
                    .map(|index| index + 1)
                    .unwrap_or(0);
                decoded
                    .get(start..end)
                    .is_some_and(|trimmed| trimmed.eq_ignore_ascii_case(b"section"))
            }
            None => true,
        })
}

fn date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<i32>().ok();
    let month = value[5..7].parse::<u32>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    day <= days
}

fn stock_sel(rest: &str) -> Option<StockSel> {
    let query = rest.split('#').next().unwrap_or_default();
    let query = query.strip_prefix('?').unwrap_or(query);
    let names = ["warehouseId", "productId", "countDate"];
    let mut sel = StockSel::default();
    if query.is_empty() {
        return Some(sel);
    }
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = match pair.split_once('=') {
            Some((key, value)) => (key, value),
            None => (pair, ""),
        };
        let Some(key_bytes) = pct_decode(raw_key, false) else {
            return None;
        };
        let Some(target) = names
            .iter()
            .position(|name| key_bytes.eq_ignore_ascii_case(name.as_bytes()))
        else {
            continue;
        };
        if String::from_utf8(key_bytes).ok().as_deref() != Some(names[target]) {
            return None;
        }
        let value = String::from_utf8(pct_decode(raw_value, true)?).ok()?;
        let slot = match target {
            0 => &mut sel.wh,
            1 => &mut sel.prod,
            _ => &mut sel.date,
        };
        if slot.is_some() {
            return None;
        }
        let held = if target == 2 {
            let trimmed = value.trim();
            date_ok(trimmed).then(|| trimmed.to_owned())?
        } else {
            clean_id(&value)?
        };
        *slot = Some(held);
    }
    Some(sel)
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
        let Some(key_bytes) = pct_decode(raw_key, false) else {
            return None;
        };
        let Some(target) = names
            .iter()
            .position(|name| key_bytes.eq_ignore_ascii_case(name.as_bytes()))
        else {
            continue;
        };
        if String::from_utf8(key_bytes).ok().as_deref() != Some(names[target]) {
            return None;
        }
        if seen[target] {
            return None;
        }
        seen[target] = true;
        slots[target] = Some(String::from_utf8(pct_decode(raw_value, true)?).ok()?);
    }
    Some(slots)
}

fn rep_preset(rest: &str) -> Option<RepFilters> {
    let names = ["from", "to", "branchId", "propertyId", "campaignId", "ownerId"];
    let slots = preset_pairs(rest, &names)?;
    let date = |value: &Option<String>| -> Option<Option<String>> {
        match value {
            None => Some(None),
            Some(text) => {
                let held = text.trim();
                if held.is_empty() {
                    Some(None)
                } else if date_ok(held) {
                    Some(Some(held.to_owned()))
                } else {
                    None
                }
            }
        }
    };
    let id = |value: &Option<String>| -> Option<Option<String>> {
        match value {
            None => Some(None),
            Some(text) if text.trim().is_empty() => Some(None),
            Some(text) => clean_id(text).map(Some),
        }
    };
    Some(RepFilters {
        from: date(&slots[0])?,
        to: date(&slots[1])?,
        branch_id: id(&slots[2])?,
        property_id: id(&slots[3])?,
        campaign_id: id(&slots[4])?,
        owner_id: id(&slots[5])?,
    })
}

fn fu_preset(rest: &str) -> Option<FuPreset> {
    let names = ["new", "orderId", "owner", "status", "q"];
    let slots = preset_pairs(rest, &names)?;
    let fresh = match &slots[0] {
        None => false,
        Some(text) if text == "1" => true,
        Some(_) => return None,
    };
    let order = match &slots[1] {
        None => None,
        Some(text) => Some(clean_id(text)?),
    };
    let owner = match &slots[2] {
        None => None,
        Some(text) if matches!(text.trim(), "mine" | "team") => {
            Some(text.trim().to_owned())
        }
        Some(_) => return None,
    };
    let status = match &slots[3] {
        None => None,
        Some(text) if matches!(text.trim(), "open" | "all") => {
            Some(text.trim().to_owned())
        }
        Some(text) if text.trim().is_empty() => None,
        Some(_) => return None,
    };
    let q = match &slots[4] {
        None => None,
        Some(text) => {
            let held = text.trim();
            if held.is_empty() {
                None
            } else if held.chars().count() > 200 || held.chars().any(char::is_control) {
                return None;
            } else {
                Some(held.to_owned())
            }
        }
    };
    Some(FuPreset {
        order,
        owner,
        status,
        q,
        fresh,
    })
}

fn fu_today(preset: &FuPreset) -> TdFilters {
    let linked = preset.fresh && preset.order.is_some();
    TdFilters {
        kind: if linked { "all" } else { "followups" }.to_owned(),
        owner: preset
            .owner
            .clone()
            .unwrap_or_else(|| "mine".to_owned()),
        status: preset
            .status
            .clone()
            .unwrap_or_else(|| "open".to_owned()),
        search: preset.q.clone().unwrap_or_default(),
        order_id: preset.order.clone(),
    }
}

fn entry_for_holding_quote(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return if parts[3..].contains(&"customers-sales") {
            Entry::Unavailable
        } else {
            Entry::Nav
        };
    };
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    let sales_at = root + 1;
    if parts.len() == sales_at {
        return Entry::Nav;
    }
    if parts[sales_at] != "sales" {
        return Entry::Nav;
    }
    let documents_at = sales_at + 1;
    if parts.len() == documents_at {
        return Entry::Nav;
    }
    if parts[documents_at] != "documents" {
        return Entry::Unavailable;
    }
    let kind_at = documents_at + 1;
    if parts.len() == kind_at {
        return Entry::Nav;
    }
    let (list, link): (Screen, fn(String) -> Link) = match parts[kind_at] {
        "quote" => (Screen::Quotes, Link::Quote),
        "sales" => (Screen::Orders, Link::Order),
        _ => return Entry::Nav,
    };
    let scope = &parts[3..root];
    let branch = (scope.first() == Some(&"branches"))
        .then(|| scope.get(1).copied())
        .flatten();
    if branch_id_disagrees(branch, rest) {
        return Entry::Unavailable;
    }
    if parts.len() == kind_at + 1 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        return Entry::List(list);
    }
    let id_at = kind_at + 1;
    let section_at = id_at + 1;
    if parts.len() > section_at + 1 || section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == section_at + 1 && parts[section_at] == "notes" {
        return if parts[kind_at] == "sales" && !notes_key_ambiguous(rest) {
            Entry::Link(Link::Notes(id.to_owned()))
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == section_at + 1 && parts[section_at] != "overview" {
        return Entry::Unavailable;
    }
    Entry::Link(link(id.to_owned()))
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
        let id = parts[records_at];
        if parts.len() != records_at + 2
            || parts[records_at + 1] != "overview"
            || id.contains('%')
            || id.trim() != id
            || !id_ok(id)
            || section_key_ambiguous(rest)
        {
            return Entry::Unavailable;
        }
        return Entry::Nav;
    }
    let kind_at = records_at + 1;
    let id_at = kind_at + 1;
    let section_at = id_at + 1;
    if parts.len() < id_at + 1 {
        return Entry::Unavailable;
    }
    let listing = match parts[kind_at] {
        "ecommerce_listing" => Some(true),
        "ecommerce_cart" => Some(false),
        "ecommerce_channel" => None,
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
    match listing {
        Some(true) => Entry::Link(Link::EcommerceListing(id.to_owned())),
        Some(false) => Entry::Link(Link::EcommerceCart(id.to_owned())),
        None => Entry::Link(Link::EcommerceChannel(id.to_owned())),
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

fn branch_id_disagrees(branch: Option<&str>, rest: &str) -> bool {
    let Some(branch) = branch else {
        return false;
    };
    let Some(slots) = preset_pairs(rest, &["branchId"]) else {
        return true;
    };
    match &slots[0] {
        None => false,
        Some(value) if value.trim().is_empty() => false,
        Some(value) => clean_id(value).is_none_or(|id| id != branch),
    }
}

fn bare_marketing_entry(path: &str, slug: &str, rest: &str) -> Option<Entry> {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4
        || parts[0] != ""
        || parts[1] != "holdings"
        || parts.contains(&"customers-sales")
    {
        return None;
    }
    let Some(at) = (3..parts.len())
        .find(|&index| parts[index] == "marketing" && scope_ok(&parts[3..index]))
    else {
        return (3..parts.len())
            .any(|index| parts[index] == "marketing")
            .then_some(Entry::Unavailable);
    };
    if parts[2] != slug || !slug_ok(slug) {
        return Some(Entry::Unavailable);
    }
    let scope = &parts[3..at];
    let branch = (scope.first() == Some(&"branches"))
        .then(|| scope.get(1).copied())
        .flatten();
    if branch_id_disagrees(branch, rest) {
        return Some(Entry::Unavailable);
    }
    let mut owned: Vec<&str> = parts.clone();
    owned.insert(at, "customers-sales");
    Some(entry_for_holding_marketing(&owned.join("/"), slug, rest))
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
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    if parts.get(root + 1) != Some(&"customers")
        || (parts.get(root + 2) != Some(&"directory")
            && parts.get(root + 2) != Some(&"records")
            && parts.get(root + 2) != Some(&"contacts")
            && parts.get(root + 2) != Some(&"prospects")
            && parts.len() != root + 2)
    {
        return Entry::Unavailable;
    }
    if parts.get(root + 2) == Some(&"records") {
        if section_key_ambiguous(rest)
            || parts.get(root + 3) != Some(&"party")
            || parts.len() < root + 5
            || parts.len() > root + 6
            || (parts.len() == root + 6 && parts[root + 5] != "overview")
        {
            return Entry::Unavailable;
        }
        let id = parts[root + 4];
        if id.contains('%') || id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Customer(id.to_owned(), "overview".to_owned()));
    }
    let at_record = root > 3 && parts[root - 1] == "@record";
    if parts.get(root + 2) == Some(&"contacts") || parts.get(root + 2) == Some(&"prospects") {
        if section_key_ambiguous(rest) || parts.len() != root + 3 {
            return Entry::Unavailable;
        }
        return if at_record {
            Entry::Nav
        } else {
            Entry::List(Screen::CustomerContacts)
        };
    }
    let directory_at = root + 2;
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    if parts.len() == directory_at {
        return if at_record {
            Entry::Nav
        } else {
            Entry::List(Screen::Customers)
        };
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
            Entry::List(Screen::CustomerDuplicateReviews)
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
    Entry::Link(Link::CustomerDuplicate(id.to_owned(), "overview".to_owned()))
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

fn entry_for_holding_access_review(path: &str, slug: &str, rest: &str) -> Entry {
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
        || parts.get(root_at + 2) != Some(&"access")
    {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    let id_at = root_at + 3;
    if parts.len() == id_at {
        return Entry::Unavailable;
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
    Entry::Link(Link::CustomerAccess(id.to_owned(), "overview".to_owned()))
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
    let scope = &parts[3..root];
    let branch = (scope.first() == Some(&"branches"))
        .then(|| scope.get(1).copied())
        .flatten();
    if branch_id_disagrees(branch, rest) {
        return Entry::Unavailable;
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
        if id.contains('%') || id.trim() != id || !id_ok(id) {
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
    if parts[id_at] == "records" {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts.len() == section_at + 1 {
        match parts[section_at] {
            section @ "overview" => section,
            _ => return Entry::Unavailable,
        }
    } else {
        "overview"
    };
    Entry::Link(Link::MarketingCandidate(id.to_owned(), section.to_owned()))
}

fn entry_for_holding_today(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let today_at = root + 2;
    if parts.get(root + 1) != Some(&"sales") || parts.get(today_at) != Some(&"today") {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) || parts.len() != today_at + 1 {
        return Entry::Unavailable;
    }
    Entry::List(Screen::SalesToday)
}

fn entry_for_holding_reports(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let reports_at = root + 2;
    if parts.get(root + 1) != Some(&"sales") || parts.get(reports_at) != Some(&"reports") {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) || parts.len() != reports_at + 1 {
        return Entry::Unavailable;
    }
    match rep_preset(rest) {
        Some(filters) => Entry::Reports(filters),
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_pipeline(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let pipeline_at = root + 2;
    if parts.get(root + 1) != Some(&"sales") || parts.get(pipeline_at) != Some(&"pipeline") {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) {
        return Entry::Unavailable;
    }
    if parts.len() == pipeline_at + 1 {
        return if root > 3 && parts[root - 1] == "@record" {
            Entry::Nav
        } else {
            Entry::List(Screen::SalesPipeline)
        };
    }
    if parts.len() > pipeline_at + 3 {
        return Entry::Unavailable;
    }
    let id = parts[pipeline_at + 1];
    if id.contains('%') || id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = if parts.len() == pipeline_at + 3 {
        match parts[pipeline_at + 2] {
            section @ "overview" => section,
            _ => return Entry::Unavailable,
        }
    } else {
        "overview"
    };
    Entry::Link(Link::Pipeline(id.to_owned(), section.to_owned()))
}

fn entry_for_holding_posting(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let posting_at = root + 3;
    if parts.get(root + 1) != Some(&"sales") || parts.get(root + 2) != Some(&"settings") {
        return Entry::Unavailable;
    }
    let bare_settings = parts.len() == posting_at;
    if !bare_settings && parts.get(posting_at) != Some(&"posting") {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) || parts.len() > posting_at + 1 {
        return Entry::Unavailable;
    }
    Entry::List(Screen::PostingSettings)
}

fn entry_for_holding_services(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let services_at = root + 3;
    if parts.get(root + 1) != Some(&"sales") || parts.get(root + 2) != Some(&"settings") {
        return Entry::Unavailable;
    }
    if parts.get(services_at) != Some(&"services") {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) || parts.len() != services_at + 1 {
        return Entry::Unavailable;
    }
    if root > 3 && parts[root - 1] == "@record" {
        return Entry::Nav;
    }
    Entry::List(Screen::Services)
}

fn entry_for_holding_followup(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" {
        return Entry::Nav;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return if parts[3..].contains(&"customers-sales") {
            Entry::Unavailable
        } else {
            Entry::Nav
        };
    };
    if parts[2] != slug {
        return Entry::Unavailable;
    }
    let sales_at = root + 1;
    if parts.len() == sales_at {
        return Entry::Nav;
    }
    if parts[sales_at] != "sales" {
        return Entry::Nav;
    }
    let followups_at = sales_at + 1;
    if parts.len() == followups_at {
        return Entry::Nav;
    }
    if parts[followups_at] != "followups" {
        return Entry::Nav;
    }
    if parts.len() == followups_at + 1 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        if root > 3 && parts[root - 1] == "@record" {
            return Entry::Nav;
        }
        return match fu_preset(rest) {
            Some(preset) => Entry::Followups(preset),
            None => Entry::Unavailable,
        };
    }
    let id_at = followups_at + 1;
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
    Entry::Link(Link::Followup(id.to_owned()))
}

fn entry_for_holding_initial_stock(path: &str, slug: &str, rest: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() < 4 || parts[1] != "holdings" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let Some(root) = customers_sales_at(&parts) else {
        return Entry::Unavailable;
    };
    let initial_at = root + 3;
    if parts.get(root + 1) != Some(&"sales")
        || parts.get(root + 2) != Some(&"settings")
        || parts.get(initial_at) != Some(&"initial-stock")
    {
        return Entry::Unavailable;
    }
    if section_key_ambiguous(rest) || parts.len() > initial_at + 2 {
        return Entry::Unavailable;
    }
    if parts.len() == initial_at + 2 {
        let id = parts[initial_at + 1];
        if id.contains('%') || id.trim() != id || !id_ok(id) {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::InitialStock(id.to_owned()));
    }
    match stock_sel(rest) {
        Some(sel) => Entry::StockSettings(sel),
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_price_list(path: &str, slug: &str, rest: &str) -> Entry {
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
    let sales_at = root + 1;
    if parts.len() == sales_at {
        return Entry::Nav;
    }
    if parts[sales_at] != "sales" {
        return Entry::Nav;
    }
    let pricing_at = sales_at + 1;
    if parts.len() == pricing_at {
        return Entry::Nav;
    }
    if parts[pricing_at] != "pricing" {
        return Entry::Nav;
    }
    if parts.len() == pricing_at + 1 {
        if section_key_ambiguous(rest) {
            return Entry::Unavailable;
        }
        return Entry::List(Screen::Pricing);
    }
    let records_at = pricing_at + 1;
    if parts[records_at] != "records" {
        return Entry::Unavailable;
    }
    let kind_at = records_at + 1;
    let id_at = kind_at + 1;
    let section_at = id_at + 1;
    if parts.len() < id_at + 1 {
        return Entry::Unavailable;
    }
    if parts[kind_at] != "price_list" {
        return Entry::Unavailable;
    }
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
    Entry::Link(Link::Price(id.to_owned()))
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::List(list) => Some((*list, None)),
        Entry::StockSettings(_) => Some((Screen::InitialStockSettings, None)),
        Entry::Reports(_) => Some((Screen::SalesReports, None)),
        Entry::Followups(_) => Some((Screen::Followups, None)),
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
                Link::EcommerceChannel(_) => Screen::EcommerceChannel,
                Link::Customer(..) => Screen::Customer,
                Link::CustomerDuplicate(..) => Screen::CustomerDuplicate,
                Link::CustomerAccess(..) => Screen::CustomerAccess,
                Link::Pipeline(..) => Screen::SalesPipeline,
                Link::CampaignSources(..) => Screen::CampaignSources,
                Link::MarketingCandidate(..) => Screen::MarketingCandidate,
                Link::RoleChoice(_) => Screen::RoleChoice,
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
    if let Some(id) =
        crate::select::setting("ERPX_SALES_CUSTOMER_IDENTITY_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/customers/reviews/identity/{id}"
        ));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_CUSTOMER_ACCESS_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/customers/reviews/access/{id}"
        ));
    }
    if let Some(id) = crate::select::setting("ERPX_SALES_MARKETING_CANDIDATE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/customers-sales/marketing/{id}/overview"
        ));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_CAMPAIGN_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!(
            "/holdings/{slug}/@record/customers-sales/marketing/records/marketing_campaign_sources/{id}/overview"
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

struct SeedPort {
    inner: Arc<dyn SalesPort>,
    rep: Option<RepFilters>,
    fu_order: Option<String>,
    today: Option<TdFilters>,
    stock: Option<StockSel>,
    rep_taken: AtomicBool,
    fu_taken: AtomicBool,
    today_taken: AtomicBool,
}

impl SalesPort for SeedPort {
    fn list_quotes<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move { self.inner.list_quotes(cursor).await })
    }

    fn get_quote<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.inner.get_quote(id).await })
    }

    fn list_orders<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, DocPage> {
        Box::pin(async move { self.inner.list_orders(cursor).await })
    }

    fn get_order<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Doc>> {
        Box::pin(async move { self.inner.get_order(id).await })
    }

    fn followup_workspace<'a>(&'a self, order_id: Option<&'a str>) -> Fut<'a, FuView> {
        Box::pin(async move {
            let seed = match (&self.fu_order, order_id) {
                (Some(order), None) if !self.fu_taken.swap(true, Ordering::SeqCst) => {
                    Some(order.clone())
                }
                _ => None,
            };
            match seed {
                Some(order) => self.inner.followup_workspace(Some(order.as_str())).await,
                None => self.inner.followup_workspace(order_id).await,
            }
        })
    }

    fn create_followup<'a>(&'a self, input: &'a FuCreate, key: &'a str) -> Fut<'a, FuReceipt> {
        Box::pin(async move { self.inner.create_followup(input, key).await })
    }

    fn sales_report<'a>(&'a self, filters: &'a RepFilters) -> Fut<'a, RepView> {
        Box::pin(async move {
            let merged = match &self.rep {
                Some(preset) if !self.rep_taken.swap(true, Ordering::SeqCst) => RepFilters {
                    from: preset.from.clone().or_else(|| filters.from.clone()),
                    to: preset.to.clone().or_else(|| filters.to.clone()),
                    branch_id: preset
                        .branch_id
                        .clone()
                        .or_else(|| filters.branch_id.clone()),
                    property_id: preset
                        .property_id
                        .clone()
                        .or_else(|| filters.property_id.clone()),
                    campaign_id: preset
                        .campaign_id
                        .clone()
                        .or_else(|| filters.campaign_id.clone()),
                    owner_id: preset
                        .owner_id
                        .clone()
                        .or_else(|| filters.owner_id.clone()),
                },
                _ => filters.clone(),
            };
            self.inner.sales_report(&merged).await
        })
    }

    fn sales_today<'a>(&'a self, filters: &'a TdFilters) -> Fut<'a, TdView> {
        Box::pin(async move {
            let merged = match &self.today {
                Some(preset) if !self.today_taken.swap(true, Ordering::SeqCst) => TdFilters {
                    kind: preset.kind.clone(),
                    owner: preset.owner.clone(),
                    status: preset.status.clone(),
                    search: if preset.search.is_empty() {
                        filters.search.clone()
                    } else {
                        preset.search.clone()
                    },
                    order_id: preset
                        .order_id
                        .clone()
                        .or_else(|| filters.order_id.clone()),
                },
                _ => filters.clone(),
            };
            self.inner.sales_today(&merged).await
        })
    }

    fn initial_view<'a>(
        &'a self,
        warehouse_id: Option<&'a str>,
        product_id: Option<&'a str>,
        count_date: Option<&'a str>,
    ) -> Fut<'a, IsView> {
        Box::pin(async move {
            let seed = match (&self.stock, warehouse_id, product_id, count_date) {
                (Some(sel), None, None, None) => {
                    Some((sel.wh.clone(), sel.prod.clone(), sel.date.clone()))
                }
                _ => None,
            };
            match seed {
                Some((wh, prod, date)) => {
                    self.inner
                        .initial_view(wh.as_deref(), prod.as_deref(), date.as_deref())
                        .await
                }
                None => {
                    self.inner
                        .initial_view(warehouse_id, product_id, count_date)
                        .await
                }
            }
        })
    }

    fn capture_initial_seed<'a>(
        &'a self,
        input: &'a IsSeedIn,
        key: &'a str,
    ) -> Fut<'a, IsSeedReceipt> {
        Box::pin(async move { self.inner.capture_initial_seed(input, key).await })
    }

    fn create_initial_warehouse<'a>(
        &'a self,
        input: &'a IsWarehouseIn,
        key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move { self.inner.create_initial_warehouse(input, key).await })
    }

    fn create_initial_product<'a>(
        &'a self,
        input: &'a IsProductIn,
        key: &'a str,
    ) -> Fut<'a, IsMasterReceipt> {
        Box::pin(async move { self.inner.create_initial_product(input, key).await })
    }
}

fn seeded(
    inner: Arc<dyn SalesPort>,
    rep: Option<RepFilters>,
    fu_order: Option<String>,
    today: Option<TdFilters>,
    stock: Option<StockSel>,
    memo: &mut Signal<
        Option<(
            usize,
            Option<RepFilters>,
            Option<String>,
            Option<TdFilters>,
            Option<StockSel>,
            Arc<dyn SalesPort>,
        )>,
    >,
) -> Arc<dyn SalesPort> {
    let ptr = Arc::as_ptr(&inner) as *const () as usize;
    let current = memo.read().clone();
    match current {
        Some((held_ptr, held_rep, held_order, held_today, held_stock, built))
            if held_ptr == ptr
                && held_rep == rep
                && held_order == fu_order
                && held_today == today
                && held_stock == stock =>
        {
            built
        }
        _ => {
            let built: Arc<dyn SalesPort> = Arc::new(SeedPort {
                inner,
                rep: rep.clone(),
                fu_order: fu_order.clone(),
                today: today.clone(),
                stock: stock.clone(),
                rep_taken: AtomicBool::new(false),
                fu_taken: AtomicBool::new(false),
                today_taken: AtomicBool::new(false),
            });
            memo.set(Some((ptr, rep, fu_order, today, stock, built.clone())));
            built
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
    SalesQuoteRecord(port.0, slug, id, "overview".to_owned())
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
fn FollowupsView(port: Port, slug: String, preset: FuPreset) -> Element {
    let mut memo = use_signal(|| {
        None::<(
            usize,
            Option<RepFilters>,
            Option<String>,
            Option<TdFilters>,
            Option<StockSel>,
            Arc<dyn SalesPort>,
        )>
    });
    let built = seeded(
        port.0.clone(),
        None,
        None,
        Some(fu_today(&preset)),
        None,
        &mut memo,
    );
    SalesToday(built, slug)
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
fn CustomerContactsView(port: Port, slug: String) -> Element {
    SalesCustomerContacts(port.0, slug)
}

#[component]
fn CustomerRecordView(port: Port, slug: String, id: String, record_section: String) -> Element {
    SalesCustomerRecord(port.0, slug, id, record_section)
}

#[component]
fn CustomerDuplicateRecordView(
    port: Port,
    slug: String,
    id: String,
    record_section: String,
) -> Element {
    SalesCustomerDuplicateRecord(port.0, slug, id, record_section)
}

#[component]
fn CustomerAccessRecordView(
    port: Port,
    slug: String,
    id: String,
    record_section: String,
) -> Element {
    SalesCustomerAccessRecord(port.0, slug, id, record_section)
}

#[component]
fn CampaignSourcesRecordView(port: Port, slug: String, id: String, source: String) -> Element {
    SalesCampaignSourcesRecord(port.0, slug, id, source, "overview".to_owned())
}

#[component]
fn MarketingView(
    port: Port,
    engagement: EngagementWrap,
    engagement_access: erpx_marketing_product_ui::EngagementAccess,
    engagement_revoked: bool,
    slug: String,
    selected_asset: Option<String>,
    on_open_campaign: Option<Callback<String>>,
    actor_id: Option<String>,
    can_handoff: bool,
) -> Element {
    let assets = engagement.assets.clone();
    let reports = engagement.reports.clone();
    let allowed = !engagement_revoked && engagement_access.can_read && assets.is_some();
    let reports_allowed = !engagement_revoked && engagement_access.can_read;
    let can_write = !engagement_revoked && engagement_access.can_write;
    let create_allowed = reports_allowed && can_write;
    let reports_view = match reports {
        Some(held) if reports_allowed => rsx! {
            { MarketingReportsPanel(held, slug.clone()) }
        },
        _ => rsx! {
            section { class: "sal-card", aria_label: "Marketing reports",
                h2 { class: "sal-h2", "Marketing reports" }
                p { class: "sal-muted", role: "alert", "Marketing reports are unavailable in this workspace." }
            }
        },
    };
    let mut marketing_revision = use_signal(|| 0u64);
    let marketing_list_revision = *marketing_revision.read();
    let on_created = EventHandler::new(move |_: ()| {
        let mut held = marketing_revision;
        let next = held.read().wrapping_add(1);
        held.set(next);
    });
    let campaign_slug = slug.clone();
    let candidate_slug = slug.clone();
    let campaign = SalesMarketing(port.0, slug, on_open_campaign);
    let campaign_create_view = if create_allowed {
        rsx! {
            { erpx_marketing_product_ui::MarketingCampaignCreatePanel(engagement.campaign.clone(), campaign_slug, Some(on_created)) }
        }
    } else {
        rsx! {
            section { class: "sal-card", aria_label: "Create marketing campaign",
                h2 { class: "sal-h2", "Create marketing campaign" }
                p { class: "sal-muted", role: "alert", "Marketing campaign creation is unavailable in this workspace." }
            }
        }
    };
    let assets_view = match assets {
        Some(held) if allowed => rsx! {
            erpx_marketing_product_ui::MarketingAssetsPanel {
                port: erpx_marketing_product_ui::AssetPort(held),
                can_write: can_write,
                selected_asset: selected_asset,
            }
        },
        _ => rsx! {
            section { class: "sal-card", aria_label: "Marketing assets",
                h2 { class: "sal-h2", "Marketing assets" }
                p { class: "sal-muted", role: "alert", "Marketing assets are unavailable in this workspace." }
            }
        },
    };
    let candidates_view = if reports_allowed {
        rsx! {
            erpx_marketing_product_ui::LeadCandidatesPanel {
                port: erpx_marketing_product_ui::feature_lead_candidates::LeadCandidatePort(
                    engagement.candidates.clone(),
                ),
                handoff_port: erpx_marketing_product_ui::feature_lead_candidates::LeadCandidateHandoffPort(
                    engagement.handoff.clone(),
                ),
                access: erpx_marketing_product_ui::CandidateAccess {
                    company_id: engagement_access.company_id.clone(),
                    can_read: engagement_access.can_read,
                    can_write: can_write,
                },
                can_handoff: can_handoff,
                actor_id: actor_id,
                holding_slug: candidate_slug,
            }
        }
    } else {
        rsx! {
            section { class: "sal-card", aria_label: "Marketing lead candidates",
                h2 { class: "sal-h2", "Marketing lead candidates" }
                p { class: "sal-muted", role: "alert", "Marketing lead candidates are unavailable in this workspace." }
            }
        }
    };
    rsx! {
        div { key: "marketing-list-{marketing_list_revision}",
            {campaign}
        }
        {campaign_create_view}
        {candidates_view}
        {reports_view}
        {assets_view}
    }
}

#[component]
fn MarketingCandidateRecordView(
    port: Port,
    engagement: EngagementWrap,
    engagement_access: erpx_marketing_product_ui::EngagementAccess,
    engagement_revoked: bool,
    campaign_cost_allowed: bool,
    slug: String,
    id: String,
    record_section: String,
) -> Element {
    let candidates = engagement.candidates.clone();
    let rows = use_resource(move || {
        let held = candidates.clone();
        async move {
            erpx_marketing_product_ui::MarketingLeadCandidatePort::list_candidates(&*held)
                .await
        }
    });
    let campaign_id = match &*rows.read() {
        Some(Ok(held)) => candidate_campaign(held, &id),
        _ => None,
    };
    let cost_allowed = campaign_cost_allowed && !engagement_revoked && engagement_access.can_write;
    let (campaign_cost_port, campaign_id) = match (campaign_id, cost_allowed) {
        (Some(campaign_id), true) => (
            Some(erpx_marketing_product_ui::CostPort(engagement.cost.clone())),
            Some(campaign_id),
        ),
        _ => (None, None),
    };
    let record = SalesMarketingCandidateRecord(port.0, slug.clone(), id.clone(), record_section);
    rsx! {
        {record}
        erpx_marketing_product_ui::EngagementReportEntry {
            port: erpx_marketing_product_ui::feature_engagement::EngagementPort(
                engagement.engagement.clone(),
            ),
            access: engagement_access,
            journey: erpx_marketing_product_ui::EngagementJourney::MarketingPanel,
            holding_slug: slug,
            candidate_id: id,
            candidate_version: 0,
            candidate_status: String::new(),
            revoked: engagement_revoked,
            on_recorded_version: None,
            campaign_cost_port: campaign_cost_port,
            campaign_id: campaign_id,
        }
    }
}

#[component]
fn CustomerIdentityReviewsView(port: Port, slug: String) -> Element {
    SalesCustomerIdentityReviews(port.0, slug)
}

#[component]
fn CustomerDuplicateReviewsView(port: Port, slug: String) -> Element {
    SalesCustomerDuplicateReviews(port.0, slug)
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
fn InitialStockSettingsView(port: Port, slug: String, sel: StockSel) -> Element {
    let mut memo = use_signal(|| {
        None::<(
            usize,
            Option<RepFilters>,
            Option<String>,
            Option<TdFilters>,
            Option<StockSel>,
            Arc<dyn SalesPort>,
        )>
    });
    let built = seeded(port.0.clone(), None, None, None, Some(sel), &mut memo);
    InitialStockSettings(built, slug)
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
fn SalesPipelineRecordView(port: Port, slug: String, id: String, record_section: String) -> Element {
    SalesPipelineRecord(port.0, slug, id, record_section)
}

#[component]
fn SalesReportsView(port: Port, slug: String, preset: RepFilters) -> Element {
    let mut memo = use_signal(|| {
        None::<(
            usize,
            Option<RepFilters>,
            Option<String>,
            Option<TdFilters>,
            Option<StockSel>,
            Arc<dyn SalesPort>,
        )>
    });
    let built = seeded(
        port.0.clone(),
        Some(preset),
        None,
        None,
        None,
        &mut memo,
    );
    SalesReports(built, slug)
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
fn EcommerceChannelView(port: Port, slug: String, id: String) -> Element {
    EcommerceChannelRecord(port.0, slug, id)
}

#[component]
fn EcommerceListView(port: Port, slug: String) -> Element {
    EcommerceList(port.0, slug)
}

#[component]
fn RoleChoiceView(port: RoleWrap, slug: String, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let retry = matches!(&got, Some(Err(error)) if role_retry(error));
    let choices = match &got {
        None => None,
        Some(Ok(list)) => Some(Ok(role_choices(list, &company, &next))),
        Some(Err(error)) => Some(Err(role_error(error))),
    };
    let href = apps_href(&slug);
    rsx! {
        { ChooseWorkRole(
            !company.trim().is_empty(),
            changed,
            true,
            "sales".to_owned(),
            company,
            next,
            href,
            "Sales".to_owned(),
            false,
            choices,
        ) }
        if retry {
            button {
                class: "sal-btn sal-btn-ghost",
                type: "button",
                onclick: move |_| {
                    let current = *epoch.read();
                    epoch.set(current.wrapping_add(1));
                },
                "Check again"
            }
        }
    }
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
    rsx! {
        SalesStandaloneMounted { slug: slug, base: stand.base, headers: stand.headers, fallback: fallback, raw: raw }
    }
}

#[component]
fn SalesStandaloneMounted(
    slug: String,
    base: String,
    headers: Vec<(String, String)>,
    fallback: Option<erpx_client::Context>,
    raw: Option<String>,
) -> Element {
    let stand = crate::select::Stand {
        slug: slug.clone(),
        base: base,
        headers: headers,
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
    let mut role_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn RolePort>>)
    });
    let mut engagement_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<EngagementWrap>)
    });
    let mut work_memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Option<erpx_client::WorkContext>>)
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
    let role_current = role_memo.read().clone();
    if role_current.0.as_ref() != Some(&scope) || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            scope.context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        role_memo.set((Some(scope.clone()), Some(built)));
    }
    let role_port: Arc<dyn RolePort> = role_memo.read().clone().1.expect("memoized role port");
    let engagement_current = engagement_memo.read().clone();
    if engagement_current.0.as_ref() != Some(&scope) || engagement_current.1.is_none() {
        let mut built = EngagementWrap::from_http(Arc::new(
            erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                scope.base.clone(),
                scope.slug.clone(),
                scope.headers.clone(),
                erpx_ui::live_transport(),
            )
            .with_context(scope.context.clone()),
        ));
        let mut asset_port = erpx_marketing_product_ui::HttpMarketingAssetPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            asset_port = asset_port.with_actor(user_id.clone());
        }
        built.assets = Some(Arc::new(asset_port));
        let mut crm_port = HttpCrmPort::new(
            scope.base.clone(),
            scope.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        )
        .with_context(scope.context.clone());
        if let Some(user_id) = &scope.user {
            crm_port = crm_port.with_context_user(user_id.clone());
            crm_port = crm_port.with_user_scope(user_id, &[scope.context.company().to_owned()]);
        }
        built.reports = Some(Arc::new(crm_port));
        engagement_memo.set((Some(scope.clone()), Some(built)));
    }
    let engagement_port = engagement_memo
        .read()
        .clone()
        .1
        .expect("memoized marketing engagement port");
    let work_current = work_memo.read().clone();
    if work_current.0.as_ref() != Some(&scope) || work_current.1.is_none() {
        let (_, work, _) =
            crate::select::live_window_context(&scope.base, &scope.slug, &scope.headers);
        work_memo.set((Some(scope.clone()), Some(work)));
    }
    let held_work = work_memo
        .read()
        .clone()
        .1
        .expect("memoized work context");
    let engagement_access =
        marketing_engagement_access(context.company().to_owned(), held_work.as_ref());
    let engagement_revoked =
        marketing_engagement_revoked(context.company(), held_work.as_ref());
    let cost_allowed = campaign_cost_allowed(context.company(), held_work.as_ref());
    let actor_id = scope
        .user
        .clone()
        .filter(|actor| !actor.trim().is_empty());
    let can_handoff = candidate_handoff_allowed(
        context.company(),
        held_work.as_ref(),
        actor_id.as_deref(),
        engagement_access.can_write,
    );
    let marketing_selected = marketing_selected_asset(
        &slug,
        raw.as_deref(),
        !engagement_revoked && engagement_access.can_read,
    );
    let mut tenant = tenant_key(&context);
    stamp(&mut tenant, scope.user.as_deref().unwrap_or_default());
    stamp(&mut tenant, &slug);
    let launch_company = launch_company(raw.as_deref());
    let routed = customer_authority_product_route(&slug, raw.as_deref())
        .or_else(|| marketing_product_route(&slug, raw.as_deref()))
        .or_else(|| ecommerce_product_route(&slug, raw.as_deref()));
    let entry = entry_for(&slug, routed.or(raw));
    let entry = match &launch_company {
        Some(company) if company.as_str() != context.company() => Entry::Unavailable,
        _ => entry,
    };
    rsx! {
        SalesBody { key: "{tenant}", port: Port(port), slug: slug, entry: entry, role: RoleWrap(role_port), company: context.company().to_owned(), engagement: engagement_port, engagement_access: engagement_access, engagement_revoked: engagement_revoked, campaign_cost_allowed: cost_allowed, selected_asset: marketing_selected, actor_id: actor_id, can_handoff: can_handoff }
    }
}

#[component]
fn SalesBody(
    port: Port,
    slug: String,
    entry: Entry,
    role: RoleWrap,
    company: String,
    engagement: EngagementWrap,
    engagement_access: erpx_marketing_product_ui::EngagementAccess,
    engagement_revoked: bool,
    campaign_cost_allowed: bool,
    selected_asset: Option<String>,
    actor_id: Option<String>,
    can_handoff: bool,
) -> Element {
    let linked_screen = match &entry {
        Entry::Link(Link::Quote(_)) => Screen::Quote,
        Entry::Link(Link::Order(_)) => Screen::Order,
        Entry::Link(Link::Price(_)) => Screen::Price,
        Entry::Link(Link::Followup(_)) => Screen::Followup,
        Entry::Link(Link::Notes(_)) => Screen::DocumentNotes,
        Entry::Link(Link::InitialStock(_)) => Screen::InitialStockRecord,
        Entry::Link(Link::EcommerceListing(_)) => Screen::EcommerceListing,
        Entry::Link(Link::EcommerceCart(_)) => Screen::EcommerceCart,
        Entry::Link(Link::EcommerceChannel(_)) => Screen::EcommerceChannel,
        Entry::Link(Link::Customer(..)) => Screen::Customer,
        Entry::Link(Link::CustomerDuplicate(..)) => Screen::CustomerDuplicate,
        Entry::Link(Link::CustomerAccess(..)) => Screen::CustomerAccess,
        Entry::Link(Link::Pipeline(..)) => Screen::SalesPipeline,
        Entry::Link(Link::CampaignSources(..)) => Screen::CampaignSources,
        Entry::Link(Link::MarketingCandidate(..)) => Screen::MarketingCandidate,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::StockSettings(_) => Screen::InitialStockSettings,
        Entry::Reports(_) => Screen::SalesReports,
        Entry::Followups(_) => Screen::Followups,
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
    let linked_stock_sel = match &entry {
        Entry::StockSettings(sel) => sel.clone(),
        _ => StockSel::default(),
    };
    let linked_listing = match &entry {
        Entry::Link(Link::EcommerceListing(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_cart = match &entry {
        Entry::Link(Link::EcommerceCart(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_channel = match &entry {
        Entry::Link(Link::EcommerceChannel(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_customer = match &entry {
        Entry::Link(Link::Customer(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_dup = match &entry {
        Entry::Link(Link::CustomerDuplicate(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_access = match &entry {
        Entry::Link(Link::CustomerAccess(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_pipeline = match &entry {
        Entry::Link(Link::Pipeline(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_campaigns = match &entry {
        Entry::Link(Link::CampaignSources(id, source)) => Some((id.clone(), source.clone())),
        _ => None,
    };
    let linked_candidate = match &entry {
        Entry::Link(Link::MarketingCandidate(id, section)) => Some((id.clone(), section.clone())),
        _ => None,
    };
    let linked_role = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let role_key = match &linked_role {
        Some(role) => {
            let mut key = String::new();
            stamp(&mut key, &role.company);
            stamp(&mut key, &role.next);
            stamp(&mut key, if role.changed { "1" } else { "0" });
            key
        }
        None => String::new(),
    };
    let stock_key = match &entry {
        Entry::StockSettings(sel) => {
            let mut key = String::new();
            stamp(&mut key, sel.wh.as_deref().unwrap_or_default());
            stamp(&mut key, sel.prod.as_deref().unwrap_or_default());
            stamp(&mut key, sel.date.as_deref().unwrap_or_default());
            key
        }
        _ => String::new(),
    };
    let linked_rep = match &entry {
        Entry::Reports(filters) => Some(filters.clone()),
        _ => None,
    };
    let rep_key = match &linked_rep {
        Some(filters) => {
            let mut key = String::new();
            stamp(&mut key, filters.from.as_deref().unwrap_or_default());
            stamp(&mut key, filters.to.as_deref().unwrap_or_default());
            stamp(&mut key, filters.branch_id.as_deref().unwrap_or_default());
            stamp(&mut key, filters.property_id.as_deref().unwrap_or_default());
            stamp(&mut key, filters.campaign_id.as_deref().unwrap_or_default());
            stamp(&mut key, filters.owner_id.as_deref().unwrap_or_default());
            key
        }
        None => String::new(),
    };
    let linked_fu = match &entry {
        Entry::Followups(preset) => Some(preset.clone()),
        _ => None,
    };
    let fu_key = match &linked_fu {
        Some(preset) => {
            let mut key = String::new();
            stamp(&mut key, preset.order.as_deref().unwrap_or_default());
            stamp(&mut key, preset.owner.as_deref().unwrap_or_default());
            stamp(&mut key, preset.status.as_deref().unwrap_or_default());
            stamp(&mut key, preset.q.as_deref().unwrap_or_default());
            stamp(&mut key, if preset.fresh { "1" } else { "0" });
            key
        }
        None => String::new(),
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
    let mut channel_text = use_signal(|| linked_channel.clone().unwrap_or_default());
    let mut channel_id = use_signal(|| linked_channel.clone());
    let mut customer_text = use_signal(|| linked_customer.clone().map_or_else(String::new, |(id, _)| id));
    let mut customer_id = use_signal(|| linked_customer.clone().map(|(id, _)| id));
    let mut customer_section = use_signal(|| {
        linked_customer
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut dup_text = use_signal(|| linked_dup.clone().map_or_else(String::new, |(id, _)| id));
    let mut dup_id = use_signal(|| linked_dup.clone().map(|(id, _)| id));
    let mut dup_section = use_signal(|| {
        linked_dup
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut access_text =
        use_signal(|| linked_access.clone().map_or_else(String::new, |(id, _)| id));
    let mut access_id = use_signal(|| linked_access.clone().map(|(id, _)| id));
    let mut access_section = use_signal(|| {
        linked_access
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut pipeline_id = use_signal(|| linked_pipeline.clone().map(|(id, _)| id));
    let mut pipeline_section = use_signal(|| {
        linked_pipeline
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut campaigns_text = use_signal(|| {
        linked_campaigns
            .clone()
            .map_or_else(String::new, |(id, _)| id)
    });
    let mut campaigns_pick = use_signal(|| None::<String>);
    let mut campaigns_id = use_signal(|| linked_campaigns.clone().map(|(id, _)| id));
    let mut campaigns_source = use_signal(|| {
        linked_campaigns
            .clone()
            .map_or_else(String::new, |(_, source)| source)
    });
    let mut candidate_id = use_signal(|| linked_candidate.clone().map(|(id, _)| id));
    let mut candidate_section = use_signal(|| {
        linked_candidate
            .clone()
            .map_or_else(|| "overview".to_owned(), |(_, section)| section)
    });
    let mut seen_entry = use_signal(|| entry.clone());
    let prev_entry = seen_entry.read().clone();
    if prev_entry != entry {
        seen_entry.set(entry.clone());
        if let Some((target, link)) = follow(&prev_entry, &entry) {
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
                Some(Link::EcommerceChannel(id)) => {
                    channel_text.set(id.clone());
                    channel_id.set(Some(id));
                }
                Some(Link::Customer(id, section)) => {
                    customer_text.set(id.clone());
                    customer_id.set(Some(id));
                    customer_section.set(section);
                }
                Some(Link::CustomerDuplicate(id, section)) => {
                    dup_text.set(id.clone());
                    dup_id.set(Some(id));
                    dup_section.set(section);
                }
                Some(Link::CustomerAccess(id, section)) => {
                    access_text.set(id.clone());
                    access_id.set(Some(id));
                    access_section.set(section);
                }
                Some(Link::Pipeline(id, section)) => {
                    pipeline_id.set(Some(id));
                    pipeline_section.set(section);
                }
                Some(Link::CampaignSources(id, source)) => {
                    campaigns_text.set(id.clone());
                    campaigns_id.set(Some(id));
                    campaigns_source.set(source);
                }
                Some(Link::MarketingCandidate(id, section)) => {
                    candidate_id.set(Some(id));
                    candidate_section.set(section);
                }
                Some(Link::RoleChoice(_)) => {}
                None => {}
            }
        }
    }
    let picked_campaign = campaigns_pick.read().clone();
    if let Some(picked) = picked_campaign {
        if campaigns_id.peek().as_deref() != Some(picked.as_str()) {
            campaigns_source.set(String::new());
        }
        campaigns_id.set(Some(picked));
        campaigns_pick.set(None);
    }
    let on_open_campaign = Callback::new(move |campaign_id: String| {
        if valid_campaign_id(&campaign_id) {
            let mut text = campaigns_text;
            text.set(campaign_id.clone());
            let mut source = campaigns_source;
            source.set(String::new());
            let mut picked = campaigns_pick;
            picked.set(Some(campaign_id));
            let mut current_screen = screen;
            current_screen.set(Screen::CampaignSources);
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
    let open_channel = channel_id.read().clone();
    let open_customer = customer_id.read().clone();
    let open_section = customer_section.read().clone();
    let open_dup = dup_id.read().clone();
    let open_dup_section = dup_section.read().clone();
    let open_access = access_id.read().clone();
    let open_access_section = access_section.read().clone();
    let open_pipeline = pipeline_id.read().clone();
    let open_pipeline_section = pipeline_section.read().clone();
    let open_campaigns = campaigns_id.read().clone();
    let open_campaigns_source = campaigns_source.read().clone();
    let open_candidate = candidate_id.read().clone();
    let open_candidate_section = candidate_section.read().clone();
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
            div { key: "sal-followups-{fu_key}",
                FollowupsView { port: view.clone(), slug: slug.clone(), preset: linked_fu.clone().unwrap_or_default() }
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
        Screen::CustomerContacts => rsx! {
            div { key: "{active.key()}",
                CustomerContactsView { port: view.clone(), slug: slug.clone() }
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
        Screen::CustomerDuplicate => rsx! {
            { lookup("Duplicate customer review", "Open duplicate review", dup_text, dup_id) }
            if let Some(id) = &open_dup {
                div { key: "sal-customer-duplicate-{id}-{open_dup_section}",
                    CustomerDuplicateRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_dup_section.clone() }
                }
            }
        },
        Screen::CustomerAccess => rsx! {
            { lookup("Customer access review", "Open customer access review", access_text, access_id) }
            if let Some(id) = &open_access {
                div { key: "sal-customer-access-{id}-{open_access_section}",
                    CustomerAccessRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_access_section.clone() }
                }
            }
        },
        Screen::CustomerIdentityReviews => rsx! {
            div { key: "{active.key()}",
                CustomerIdentityReviewsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CustomerDuplicateReviews => rsx! {
            div { key: "{active.key()}",
                CustomerDuplicateReviewsView { port: view.clone(), slug: slug.clone() }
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
            div { key: "sal-initial-stock-{stock_key}",
                InitialStockSettingsView { port: view.clone(), slug: slug.clone(), sel: linked_stock_sel.clone() }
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
            if let Some(id) = &open_pipeline {
                div { key: "sal-pipeline-{id}-{open_pipeline_section}",
                    SalesPipelineRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_pipeline_section.clone() }
                }
            } else {
                div { key: "{active.key()}",
                    SalesPipelineView { port: view.clone(), slug: slug.clone() }
                }
            }
        },
        Screen::SalesReports => rsx! {
            div { key: "sal-reports-{rep_key}",
                SalesReportsView { port: view.clone(), slug: slug.clone(), preset: linked_rep.clone().unwrap_or_else(|| RepFilters { from: None, to: None, branch_id: None, property_id: None, campaign_id: None, owner_id: None }) }
            }
        },
        Screen::CampaignSources => rsx! {
            { lookup("Campaign sources", "Open campaign sources", campaigns_text, campaigns_pick) }
            if let Some(id) = &open_campaigns {
                div { key: "sal-campaign-sources-{id}-{open_campaigns_source}",
                    CampaignSourcesRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), source: open_campaigns_source.clone() }
                }
            } else {
                section { class: "sal-card", aria_label: "Campaign sources record unavailable",
                    h2 { class: "sal-h2", "Campaign sources unavailable" }
                    p { class: "sal-muted", "Choose a campaign in Marketing to open its sources record, or enter a campaign id here." }
                }
            }
        },
        Screen::MarketingCandidate => rsx! {
            if let Some(id) = &open_candidate {
                div { key: "sal-marketing-candidate-{id}-{open_candidate_section}",
                    MarketingCandidateRecordView { port: view.clone(), engagement: engagement.clone(), engagement_access: engagement_access.clone(), engagement_revoked: engagement_revoked, campaign_cost_allowed: campaign_cost_allowed, slug: slug.clone(), id: id.clone(), record_section: open_candidate_section.clone() }
                }
            } else {
                section { class: "sal-card", aria_label: "Marketing candidate record unavailable",
                    h2 { class: "sal-h2", "Marketing candidate unavailable" }
                    p { class: "sal-muted", "Open a marketing candidate record from a marketing link." }
                }
            }
        },
        Screen::Marketing => rsx! {
            div { key: "{active.key()}",
                MarketingView { port: view.clone(), engagement: engagement.clone(), engagement_access: engagement_access.clone(), engagement_revoked: engagement_revoked, slug: slug.clone(), selected_asset: selected_asset, on_open_campaign: Some(on_open_campaign), actor_id: actor_id, can_handoff: can_handoff }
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
        Screen::EcommerceChannel => rsx! {
            { lookup("Ecommerce channel", "Open ecommerce channel", channel_text, channel_id) }
            if let Some(id) = &open_channel {
                div { key: "sal-ecommerce-channel-{id}",
                    EcommerceChannelView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::EcommerceList => rsx! {
            div { key: "{active.key()}",
                EcommerceListView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::RoleChoice => rsx! {
            match &linked_role {
                Some(role_entry) if role_entry.company == company => rsx! {
                    div { key: "{active.key()}-{role_key}",
                        RoleChoiceView { port: role.clone(), slug: slug.clone(), company: role_entry.company.clone(), next: role_entry.next.clone(), changed: role_entry.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{active.key()}",
                        section { class: "sal-card", aria_label: "Sales work role link unavailable",
                            h2 { class: "sal-h2", "Work role link unavailable" }
                            p { class: "sal-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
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
        Entry, EngagementWrap, FuPreset, Gate, HttpSalesPort, Link, Port, RepFilters, RoleError,
        RoleList,
        RolePort, RoleWrap, SalesBody, Screen, StockSel, TdFilters, clean_id, entry_for, follow,
        fu_today,
        gate, holding_slug, id_ok, launch_company, launch_params, path_slug, port_scope,
        apps_href, customer_authority_product_route, ecommerce_product_route,
        marketing_product_route, role_choices, role_error, role_retry, slug_ok,
        tenant_key,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 31);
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
        assert!(!id_ok("."));
        assert!(!id_ok(".."));
        assert_eq!(clean_id(".."), None);
        assert!(!id_ok(&"x".repeat(201)));
        assert_eq!(clean_id("  QT-1  ").as_deref(), Some("QT-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("QT 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn shell_launch_opens_the_typed_sales_destination_in_scope() {
        let quote =
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1";
        assert_eq!(
            entry_for("acme", Some(quote.to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1".to_owned())),
            Entry::Link(Link::Order("o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/blitz/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq2".to_owned())),
            Entry::Link(Link::Quote("q2".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote".to_owned())),
            Entry::List(Screen::Quotes)
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fmarketing".to_owned())),
            Entry::List(Screen::Marketing)
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fdepartments%2Fops%2F%40record%2Fmarketing%2Fcand-1%2Foverview".to_owned())),
            Entry::Link(Link::MarketingCandidate("cand-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fmarketing".to_owned())),
            Entry::Nav
        );
        for raw in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fmarketing",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fmarketing%2Fcand%252D1%2Foverview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Unavailable, "{raw}");
        }
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fproduct-entry".to_owned())),
            Entry::Nav
        );
        let role_launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fcustomers-sales%252Fsales";
        match entry_for("acme", Some(role_launch.to_owned())) {
            Entry::Link(Link::RoleChoice(_)) => {}
            other => panic!("launch role recovery must open role choice, got {other:?}"),
        }
        assert_eq!(
            launch_params(Some(
                "companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales"
            )),
            Some((
                "co-acme".to_owned(),
                "/holdings/acme/customers-sales/sales".to_owned()
            ))
        );
        assert_eq!(
            launch_company(Some(
                "/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales"
            )),
            Some("co-acme".to_owned())
        );
        assert_eq!(
            launch_company(Some(
                "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales"
            )),
            Some("co-other".to_owned())
        );
    }

    #[test]
    fn shell_launch_fails_closed_on_unsafe_or_unscoped_redirection() {
        for raw in [
            "/launch",
            "/launch?companyId=co-acme",
            "/launch?next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co+acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%2F",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%252Fholdings%252Facme%252Fcustomers-sales%252Fsales",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%5Csales",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Flaunch",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches",
            "/launch?companyId=co-acme&next=%2Fholdings%2Fac2fe%2Fcustomers-sales%2Fsales",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2F%2e%2e",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2F%2e",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2F%2e%2e%2Fdocuments%2Fquote%2Fq1",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fnowhere",
            "/launch/",
            "/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/dom/launch/extra?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
            "/blitz/launch/?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let long_company = "c".repeat(129);
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId={long_company}&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales"
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            launch_params(Some(
                "companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales&next=%2Fholdings%2Facme%2Fhome"
            )),
            None
        );
        assert_eq!(
            launch_company(Some(
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales&next=%2Fholdings%2Facme%2Fhome"
            )),
            None
        );
        assert_eq!(launch_company(Some("/sales/acme/quote/q1")), None);
    }

    #[test]
    fn deep_linked_record_opens_only_for_selected_holding_and_permitted_company() {
        let quote =
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1";
        assert_eq!(
            entry_for("acme", Some(quote.to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(launch_company(Some(quote)), Some("co-acme".to_owned()));
        let foreign_company =
            "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1";
        assert_eq!(
            launch_company(Some(foreign_company)),
            Some("co-other".to_owned())
        );
        for raw in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2F",
            "/launch?next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1",
            "/sales/other/quote/q1",
            "/sales/acme/quote/",
            "/holdings/other/customers-sales/sales/documents/quote/q1",
            "/holdings/acme/customers-sales/sales/documents/quote/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let company_at = mount
            .find("let launch_company = launch_company(raw.as_deref());")
            .expect("launch company");
        let guard_at = mount
            .find("Some(company) if company.as_str() != context.company() => Entry::Unavailable")
            .expect("company guard");
        let render_at = mount.find("SalesBody { key:").expect("body render");
        assert!(company_at < guard_at && guard_at < render_at);
        let unavailable_at = mount
            .find("if entry == Entry::Unavailable {")
            .expect("unavailable guard");
        let record_at = mount.find("QuoteView { port: view.clone()").expect("record view");
        assert!(unavailable_at < record_at);
        assert!(mount.contains("Record link unavailable"));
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
    fn entry_short_record_overview_aliases_open_typed_records() {
        for (raw, want) in [
            (
                "/sales/acme/quote/q1/overview",
                Entry::Link(Link::Quote("q1".to_owned())),
            ),
            (
                "/sales/acme/order/o1/overview",
                Entry::Link(Link::Order("o1".to_owned())),
            ),
            (
                "/sales/acme/price/p1/overview",
                Entry::Link(Link::Price("p1".to_owned())),
            ),
            (
                "/sales/acme/followup/f1/overview",
                Entry::Link(Link::Followup("f1".to_owned())),
            ),
            (
                "/sales/acme/quote/q1/overview?tab=lines",
                Entry::Link(Link::Quote("q1".to_owned())),
            ),
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
        }
        for raw in [
            "/sales/acme/quote/q1/history",
            "/sales/acme/quote/q1/overview/extra",
            "/sales/acme/quote/q1/overview?recordSection=history",
            "/sales/acme/price/p1/overview?%72ecordSection=history",
            "/sales/acme/notes/o1/overview",
            "/sales/acme/initial-stock/c1/overview",
            "/sales/other/quote/q1/overview",
            "/sales/acme/quote//overview",
            "/sales/acme/quote/has space/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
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
            entry_for("acme", Some("/sales/acme/quote/.".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/..".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/documents/quote/..".to_owned())
            ),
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
                Some("/sales/acme/quote/q1%2Foverview".to_owned())
            ),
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
    fn canonical_holding_quote_record_wires_sales_quote_record_overview_only() {
        let base = "/holdings/acme/customers-sales/sales/documents/quote/q1";
        let quote = Entry::Link(Link::Quote("q1".to_owned()));
        assert_eq!(
            entry_for("acme", Some(format!("{base}/lines"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/notes"))),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/sales/documents/quote/q1/overview"
                        .to_owned()
                )
            ),
            quote
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/overview"
                        .to_owned()
                )
            ),
            quote
        );
        let source = include_str!("sales.rs");
        let view_at = source.find("fn QuoteView(").expect("quote view");
        let view = &source[view_at..view_at + 220];
        assert!(view.contains("SalesQuoteRecord(port.0, slug, id, \"overview\".to_owned())"));
    }

    #[test]
    fn canonical_holding_sales_links_open_the_scoped_order_record() {
        let base = "/holdings/acme/customers-sales/sales/documents/sales/o1";
        let order = Entry::Link(Link::Order("o1".to_owned()));
        assert_eq!(entry_for("acme", Some(base.to_owned())), order);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview"))),
            order
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}/overview?tab=lines"))),
            order
        );
        let notes = Entry::Link(Link::Notes("o1".to_owned()));
        assert_eq!(entry_for("acme", Some(format!("{base}/notes"))), notes);
        assert_eq!(
            entry_for("acme", Some(format!("{base}/notes?tab=lines"))),
            notes
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes"
                        .to_owned()
                )
            ),
            notes
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/sales/documents/sales/o1/notes"
                        .to_owned()
                )
            ),
            notes
        );
        assert_eq!(
            follow(&Entry::Nav, &notes),
            Some((Screen::DocumentNotes, Some(Link::Notes("o1".to_owned()))))
        );
        assert_eq!(path_slug(&format!("{base}/notes")).as_deref(), Some("acme"));
        assert_eq!(
            holding_slug("acme", Some(&format!("{base}/notes"))),
            Some("acme".to_owned())
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/departments/ops/customers-sales/sales/documents/sales/o1/overview"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/departments/ops/customers-sales/sales/documents/sales/o1/overview"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/sales/documents/sales/o1/overview"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/@record/customers-sales/sales/documents/sales/o1/overview"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            holding_slug("acme", Some(&format!("{base}/overview"))),
            Some("acme".to_owned())
        );
        assert_eq!(
            follow(&Entry::Nav, &order),
            Some((Screen::Order, Some(Link::Order("o1".to_owned()))))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/documents/sales".to_owned())
            ),
            Entry::List(Screen::Orders)
        );
        assert_eq!(
            path_slug(&format!("{base}/overview")).as_deref(),
            Some("acme")
        );
        assert_eq!(
            holding_slug("", Some(&format!("{base}/overview"))),
            Some("acme".to_owned())
        );
        for raw in [
            "/holdings/acme/customers-sales/sales/documents/sales/o1/history",
            "/holdings/acme/customers-sales/sales/documents/quote/q1/notes",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes/extra",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/Notes",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes ",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes/",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/%6Eotes",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/not%65s",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes%00",
            "/holdings/acme/customers-sales/sales/documents/sales/o%2D1/notes",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes?recordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/notes?%72ecordSection=history",
            "/holdings/other/customers-sales/sales/documents/sales/o1/notes",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview/extra",
            "/holdings/other/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales//overview",
            "/holdings/acme/customers-sales/sales/documents/sales/has space/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?recordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/lines",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/Overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview ",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview/",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?record%53ection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?RECORDSECTION=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?tab=lines;recordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview?recordSection",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview#recordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1?recordSection=history",
            "/holdings/acme/customers-sales/sales/documents/sales/o1%2Foverview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1%2fhistory/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1%5Coverview/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1%3Foverview/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/over%76iew",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/%6Fverview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1/overview%00",
            "/holdings/acme/customers-sales/sales/documents/sales/o%2D1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o\\1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/ o1/overview",
            "/holdings/acme/customers-sales/sales/documents/sales/o1 /overview",
            "/holdings/ACME/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/bogus/customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/branches//customers-sales/sales/documents/sales/o1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/sales/documents/sales/o1/overview",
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
                    "/holdings/acme/customers-sales/sales/documents/sales/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/sales/documents/sales/o1/overview")
            ),
            None
        );
    }

    #[test]
    fn holding_quote_and_order_fail_closed_on_branch_id_disagreement() {
        let order = Entry::Link(Link::Order("o1".to_owned()));
        for raw in [
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=main",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=",
            "/holdings/acme/customers-sales/sales/documents/quote/q1?branchId=east",
            "/holdings/acme/departments/ops/customers-sales/sales/documents/sales/o1/overview?branchId=east",
        ] {
            let expected = if raw.contains("/quote/") {
                Entry::Link(Link::Quote("q1".to_owned()))
            } else {
                order.clone()
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), expected, "{raw}");
        }
        for raw in [
            "/holdings/acme/branches/main/customers-sales/sales/documents/quote?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/overview?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?branchId=east",
            "/holdings/acme/branches/main/@record/customers-sales/sales/documents/sales/o1/overview?branchId=east",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/documents/sales/o1/overview?branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=main&branchId=east",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=%zz",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?section=history",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?section=overview&section=history",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?%73ection=history",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?SECTION=history",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes?tab=lines&section=history",
            "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/notes#section=history",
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
                Some(
                    "/holdings/acme/branches/main/customers-sales/sales/documents/sales/o1/overview?branchId=main&section=history"
                        .to_owned()
                )
            ),
            order
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Foverview%3FbranchId%3Dmain"
                        .to_owned()
                )
            ),
            order
        );
        for raw in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%3FbranchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fquote%2Fq1%3FbranchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Foverview%3FbranchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Fnotes%3FbranchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Foverview%3FbranchId%3Dmain%26branchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Foverview%3FbranchId%3D%25zz",
            "/blitz/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Fops%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Foverview%3FbranchId%3Deast",
            "/dom/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2F%40record%2Fcustomers-sales%2Fsales%2Fdocuments%2Fsales%2Fo1%2Fnotes%3Fsection%3Dhistory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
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
    fn standalone_notes_fails_closed_on_ambiguous_section_keys() {
        let base = "/sales/acme/notes/o1";
        let notes = Entry::Link(Link::Notes("o1".to_owned()));
        assert_eq!(entry_for("acme", Some(base.to_owned())), notes);
        assert_eq!(
            entry_for("acme", Some(format!("{base}?tab=lines"))),
            notes
        );
        assert_eq!(
            entry_for("acme", Some(format!("{base}?tab=lines&x=1"))),
            notes
        );
        for raw in [
            format!("{base}?recordSection=history"),
            format!("{base}?recordSection=overview&recordSection=history"),
            format!("{base}?%72ecordSection=history"),
            format!("{base}?record%53ection=history"),
            format!("{base}?RECORDSECTION=history"),
            format!("{base}?tab=lines&recordSection=history"),
            format!("{base}?tab=lines;recordSection=history"),
            format!("{base}?recordSection"),
            format!("{base}#recordSection=history"),
            format!("{base}?recordSection%zz=history"),
            format!("{base}?section=history"),
            format!("{base}?section=overview&section=history"),
            format!("{base}?%73ection=history"),
            format!("{base}?SECTION=history"),
            format!("{base}?section"),
            format!("{base}?tab=lines&section=history"),
            format!("{base}?tab=lines;section=history"),
            format!("{base}#section=history"),
            format!("{base}?section%zz=history"),
            format!("{base}?%zz=history"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/sales/acme/quote/q1?recordSection=history".to_owned())
            ),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
    }

    #[test]
    fn destination_index_and_authorized_list_links_launch_scoped_screens() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales".to_owned())
            ),
            Entry::List(Screen::Home)
        );
        for raw in [
            "/holdings/acme/customers-sales",
            "/holdings/acme/customers-sales/sales",
            "/holdings/acme/customers-sales/sales/documents",
        ] {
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
            "/holdings/acme/customers-sales/sales",
            "/holdings/acme/customers-sales/sales/documents",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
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
    fn canonical_holding_today_opens_the_scoped_today_list() {
        for raw in [
            "/holdings/acme/customers-sales/sales/today",
            "/holdings/acme/customers-sales/sales/today?view=today",
            "/holdings/acme/branches/main/customers-sales/sales/today",
            "/holdings/acme/departments/ops/customers-sales/sales/today",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/today",
            "/holdings/acme/@record/customers-sales/sales/today",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::SalesToday),
                "{raw}"
            );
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
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::SalesToday)),
            Some((Screen::SalesToday, None))
        );
        assert_eq!(
            follow(&Entry::List(Screen::SalesToday), &Entry::List(Screen::SalesToday)),
            None
        );
    }

    #[test]
    fn canonical_holding_today_fails_closed_on_bad_slug_or_scope() {
        for raw in [
            "/holdings/other/customers-sales/sales/today",
            "/holdings/ACME/customers-sales/sales/today",
            "/holdings/acme/bogus/customers-sales/sales/today",
            "/holdings/acme/branches/Main/customers-sales/sales/today",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/today",
            "/holdings/acme/customers-sales/sales/today/extra",
            "/holdings/acme/customers-sales/sales/today/",
            "/holdings/acme/customers-sales/sales/todayx",
            "/holdings/acme/customers-sales/sales/today?recordSection=overview",
            "/holdings/acme/customers-sales/sales/today?%72ecordSection=overview",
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
                Some("/holdings/other/customers-sales/sales/today")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/today",
            "/holdings/acme/bogus/customers-sales/sales/today",
            "/holdings/acme/branches/Main/customers-sales/sales/today",
            "/holdings/acme/customers-sales/sales/today/extra",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
    }

    #[test]
    fn canonical_holding_reports_opens_the_scoped_reports_list() {
        let empty = Entry::Reports(RepFilters {
            from: None,
            to: None,
            branch_id: None,
            property_id: None,
            campaign_id: None,
            owner_id: None,
        });
        for raw in [
            "/holdings/acme/customers-sales/sales/reports",
            "/holdings/acme/customers-sales/sales/reports?view=reports",
            "/holdings/acme/branches/main/customers-sales/sales/reports",
            "/holdings/acme/departments/ops/customers-sales/sales/reports",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/reports",
            "/holdings/acme/@record/customers-sales/sales/reports",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), empty, "{raw}");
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
        assert_eq!(
            follow(&Entry::Nav, &empty),
            Some((Screen::SalesReports, None))
        );
        assert_eq!(follow(&empty, &empty.clone()), None);
    }

    #[test]
    fn canonical_holding_reports_fails_closed_on_bad_slug_or_scope() {
        for raw in [
            "/holdings/other/customers-sales/sales/reports",
            "/holdings/ACME/customers-sales/sales/reports",
            "/holdings/acme/bogus/customers-sales/sales/reports",
            "/holdings/acme/branches/Main/customers-sales/sales/reports",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/reports",
            "/holdings/acme/customers-sales/sales/reports/extra",
            "/holdings/acme/customers-sales/sales/reports/",
            "/holdings/acme/customers-sales/sales/reportsx",
            "/holdings/acme/customers-sales/sales/%72eports",
            "/holdings/acme/customers-sales/sales/reports?recordSection=overview",
            "/holdings/acme/customers-sales/sales/reports?%72ecordSection=overview",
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
                Some("/holdings/other/customers-sales/sales/reports")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/reports",
            "/holdings/acme/bogus/customers-sales/sales/reports",
            "/holdings/acme/branches/Main/customers-sales/sales/reports",
            "/holdings/acme/customers-sales/sales/reports/extra",
            "/holdings/acme/customers-sales/sales/%72eports",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/reports".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    #[test]
    fn holding_reports_url_filters_seed_the_report_preset() {
        let seeded = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/sales/reports?from=2026-01-01&to=2026-01-31&branchId=main&propertyId=prop-1&campaignId=camp-1&ownerId=user-1"
                    .to_owned(),
            ),
        );
        assert_eq!(
            seeded,
            Entry::Reports(RepFilters {
                from: Some("2026-01-01".to_owned()),
                to: Some("2026-01-31".to_owned()),
                branch_id: Some("main".to_owned()),
                property_id: Some("prop-1".to_owned()),
                campaign_id: Some("camp-1".to_owned()),
                owner_id: Some("user-1".to_owned()),
            })
        );
        let other = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/sales/reports?from=2026-01-01&to=2026-01-31"
                    .to_owned(),
            ),
        );
        assert_eq!(
            follow(&seeded, &other),
            Some((Screen::SalesReports, None))
        );
        assert_eq!(follow(&seeded, &seeded.clone()), None);
        for raw in [
            "/holdings/acme/customers-sales/sales/reports?from=2026-02-30",
            "/holdings/acme/customers-sales/sales/reports?from=20260101",
            "/holdings/acme/customers-sales/sales/reports?branchId=main&branchId=ops",
            "/holdings/acme/customers-sales/sales/reports?BranchId=main",
            "/holdings/acme/customers-sales/sales/reports?ownerId=has%20space",
            "/holdings/acme/customers-sales/sales/reports?to=%C3%28",
            "/holdings/acme/customers-sales/sales/reports?branchId=%zz",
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
                Some("/holdings/acme/customers-sales/sales/reports?branchId=&ownerId=user-1".to_owned())
            ),
            Entry::Reports(RepFilters {
                from: None,
                to: None,
                branch_id: None,
                property_id: None,
                campaign_id: None,
                owner_id: Some("user-1".to_owned()),
            })
        );
    }

    #[test]
    fn canonical_holding_pipeline_opens_the_scoped_lead_record() {
        let lead = Entry::Link(Link::Pipeline(
            "lead-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview?tab=lines",
            "/holdings/acme/branches/main/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/departments/ops/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/@record/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/sales/pipeline/lead-1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), lead, "{raw}");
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
            "/holdings/acme/customers-sales/sales/pipeline",
            "/holdings/acme/customers-sales/sales/pipeline?view=pipeline",
            "/holdings/acme/branches/main/customers-sales/sales/pipeline",
            "/holdings/acme/@record/customers-sales/sales/pipeline",
        ] {
            let want = if raw.contains("@record") {
                Entry::Nav
            } else {
                Entry::List(Screen::SalesPipeline)
            };
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &lead),
            Some((
                Screen::SalesPipeline,
                Some(Link::Pipeline("lead-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::List(Screen::SalesPipeline), &lead),
            Some((
                Screen::SalesPipeline,
                Some(Link::Pipeline("lead-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&lead, &lead), None);
        let other = Entry::Link(Link::Pipeline(
            "lead-2".to_owned(),
            "overview".to_owned(),
        ));
        assert_eq!(
            follow(&lead, &other),
            Some((
                Screen::SalesPipeline,
                Some(Link::Pipeline("lead-2".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_holding_pipeline_fails_closed_on_bad_section_slug_scope_or_id() {
        for raw in [
            "/holdings/other/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/ACME/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/bogus/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/branches/Main/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/pipeline/lead-1",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/Overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview ",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview/",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview/extra",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/",
            "/holdings/acme/customers-sales/sales/pipeline//overview",
            "/holdings/acme/customers-sales/sales/pipeline/has space/overview",
            "/holdings/acme/customers-sales/sales/pipeline/ lead-1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1 /overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead\\1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead%2D1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/over%76iew",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/%6Fverview",
            "/holdings/acme/customers-sales/sales/%70ipeline/lead-1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview?RECORDSECTION=history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview#recordSection=history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1?recordSection=history",
            "/holdings/acme/customers-sales/sales/pipeline?recordSection=overview",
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
                    "/holdings/acme/customers-sales/sales/pipeline/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/sales/pipeline/lead-1/overview")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/bogus/customers-sales/sales/pipeline/lead-1/overview",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/history",
            "/holdings/acme/customers-sales/sales/pipeline/lead-1/overview/extra",
            "/holdings/acme/customers-sales/sales/pipeline//overview",
            "/holdings/acme/customers-sales/sales/%70ipeline/lead-1/overview",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/pipeline/lead-1/overview".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    #[test]
    fn canonical_holding_posting_settings_opens_the_scoped_settings_screen() {
        for raw in [
            "/holdings/acme/customers-sales/sales/settings/posting",
            "/holdings/acme/customers-sales/sales/settings/posting?view=posting",
            "/holdings/acme/branches/main/customers-sales/sales/settings/posting",
            "/holdings/acme/departments/ops/customers-sales/sales/settings/posting",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/settings/posting",
            "/holdings/acme/@record/customers-sales/sales/settings/posting",
            "/holdings/acme/customers-sales/sales/settings",
            "/holdings/acme/customers-sales/sales/settings?view=posting",
            "/holdings/acme/branches/main/customers-sales/sales/settings",
            "/holdings/acme/departments/ops/customers-sales/sales/settings",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/settings",
            "/holdings/acme/@record/customers-sales/sales/settings",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::PostingSettings),
                "{raw}"
            );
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
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::PostingSettings)),
            Some((Screen::PostingSettings, None))
        );
        assert_eq!(
            follow(
                &Entry::List(Screen::PostingSettings),
                &Entry::List(Screen::PostingSettings)
            ),
            None
        );
    }

    #[test]
    fn canonical_holding_posting_settings_fails_closed_on_bad_slug_or_scope() {
        for raw in [
            "/holdings/other/customers-sales/sales/settings/posting",
            "/holdings/ACME/customers-sales/sales/settings/posting",
            "/holdings/acme/bogus/customers-sales/sales/settings/posting",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/posting",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/settings/posting",
            "/holdings/acme/customers-sales/sales/settings/posting/extra",
            "/holdings/acme/customers-sales/sales/settings/posting/overview",
            "/holdings/acme/customers-sales/sales/settings/posting/",
            "/holdings/acme/customers-sales/sales/settings/postingx",
            "/holdings/acme/customers-sales/sales/settingsx/posting",
            "/holdings/acme/customers-sales/sales/settings/%70osting",
            "/holdings/acme/customers-sales/sales/settings/posting?recordSection=overview",
            "/holdings/acme/customers-sales/sales/settings/posting?%72ecordSection=overview",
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
                Some("/holdings/other/customers-sales/sales/settings/posting")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/settings/posting",
            "/holdings/acme/bogus/customers-sales/sales/settings/posting",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/posting",
            "/holdings/acme/customers-sales/sales/settings/posting/extra",
            "/holdings/acme/customers-sales/sales/settings/%70osting",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/settings/posting".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    #[test]
    fn canonical_holding_followup_opens_the_scoped_followup_record() {
        let followup = Entry::Link(Link::Followup("f1".to_owned()));
        for raw in [
            "/holdings/acme/customers-sales/sales/followups/f1",
            "/holdings/acme/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?tab=activity",
            "/holdings/acme/branches/main/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/departments/ops/customers-sales/sales/followups/f1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/@record/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?tab=activity&x=1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                followup,
                "{raw}"
            );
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
        let legacy = entry_for("acme", Some("/sales/acme/followup/f1".to_owned()));
        let canonical = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/sales/followups/f1/overview".to_owned()),
        );
        assert_eq!(legacy, canonical);
        assert_eq!(follow(&legacy, &canonical), None);
        assert_eq!(
            follow(&Entry::Nav, &canonical),
            Some((Screen::Followup, Some(Link::Followup("f1".to_owned()))))
        );
        for raw in [
            "/holdings/acme/customers-sales/sales/followups",
            "/holdings/acme/branches/main/customers-sales/sales/followups",
            "/holdings/acme/departments/ops/customers-sales/sales/followups",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/followups",
        ] {
            let list = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(list, Entry::Followups(FuPreset::default()), "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                follow(&canonical, &list),
                Some((Screen::Followups, None)),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/sales/followups".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/@record/customers-sales/sales/followups"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::Followups)),
            Some((Screen::Followups, None))
        );
        assert_eq!(
            follow(
                &Entry::List(Screen::Followups),
                &Entry::List(Screen::Followups)
            ),
            None
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/sales/followups?recordSection=overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn holding_followups_url_preset_seeds_linked_order_and_filters() {
        let linked = entry_for(
            "acme",
            Some(
                "/holdings/acme/customers-sales/sales/followups?view=today&kind=followups&owner=team&status=all&new=1&orderId=o1"
                    .to_owned(),
            ),
        );
        assert_eq!(
            linked,
            Entry::Followups(FuPreset {
                order: Some("o1".to_owned()),
                owner: Some("team".to_owned()),
                status: Some("all".to_owned()),
                q: None,
                fresh: true,
            })
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/followups?owner=mine&q=acme".to_owned())
            ),
            Entry::Followups(FuPreset {
                order: None,
                owner: Some("mine".to_owned()),
                status: None,
                q: Some("acme".to_owned()),
                fresh: false,
            })
        );
        let plain = Entry::Followups(FuPreset::default());
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((Screen::Followups, None))
        );
        assert_eq!(follow(&linked, &plain), Some((Screen::Followups, None)));
        assert_eq!(follow(&linked, &linked.clone()), None);
        assert_eq!(
            fu_today(&FuPreset {
                order: Some("o1".to_owned()),
                owner: Some("team".to_owned()),
                status: Some("all".to_owned()),
                q: None,
                fresh: true,
            }),
            TdFilters {
                kind: "all".to_owned(),
                owner: "team".to_owned(),
                status: "all".to_owned(),
                search: String::new(),
                order_id: Some("o1".to_owned()),
            }
        );
        assert_eq!(
            fu_today(&FuPreset {
                order: None,
                owner: Some("mine".to_owned()),
                status: None,
                q: Some("acme".to_owned()),
                fresh: false,
            }),
            TdFilters {
                kind: "followups".to_owned(),
                owner: "mine".to_owned(),
                status: "open".to_owned(),
                search: "acme".to_owned(),
                order_id: None,
            }
        );
        assert_eq!(
            fu_today(&FuPreset::default()),
            TdFilters {
                kind: "followups".to_owned(),
                owner: "mine".to_owned(),
                status: "open".to_owned(),
                search: String::new(),
                order_id: None,
            }
        );
        for raw in [
            "/holdings/acme/customers-sales/sales/followups?owner=other",
            "/holdings/acme/customers-sales/sales/followups?status=closed",
            "/holdings/acme/customers-sales/sales/followups?new=2&orderId=o1",
            "/holdings/acme/customers-sales/sales/followups?new=1&orderId=has%20space",
            "/holdings/acme/customers-sales/sales/followups?orderId=o1&orderId=o2",
            "/holdings/acme/customers-sales/sales/followups?OrderId=o1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
    }

    #[test]
    fn canonical_holding_followup_fails_closed_on_bad_slug_scope_section_or_id() {
        for raw in [
            "/holdings/other/customers-sales/sales/followups/f1/overview",
            "/holdings/ACME/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/bogus/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/branches/Main/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1/history",
            "/holdings/acme/customers-sales/sales/followups/f1/Overview",
            "/holdings/acme/customers-sales/sales/followups/f1/overview ",
            "/holdings/acme/customers-sales/sales/followups/f1/overview/extra",
            "/holdings/acme/customers-sales/sales/followups/f1/overview/",
            "/holdings/acme/customers-sales/sales/followups/",
            "/holdings/acme/customers-sales/sales/followups/has space/overview",
            "/holdings/acme/customers-sales/sales/followups/ f1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1 /overview",
            "/holdings/acme/customers-sales/sales/followups/f\\1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1%2Foverview",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?recordSection=history",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/sales/followups/f1?recordSection=overview",
            "/holdings/acme/customers-sales/sales/followups/f1/over%76iew",
            "/holdings/acme/customers-sales/sales/followups/f1/%6Fverview",
            "/holdings/acme/customers-sales/sales/followups/f1/overview%00",
            "/holdings/acme/customers-sales/sales/followups/f%2D1/overview",
            "/holdings/acme/customers-sales/sales/followups/f1%5Coverview",
            "/holdings/acme/customers-sales/sales/followups/f1%3Foverview",
            "/holdings/acme/customers-sales/sales/followups//overview",
            "/holdings/acme/branches//customers-sales/sales/followups/f1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/branches/m%61in/customers-sales/sales/followups/f1/overview",
            "/holdings/other/customers-sales/sales/followups",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?record%53ection=history",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?RECORDSECTION=history",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?tab=activity;recordSection=history",
            "/holdings/acme/customers-sales/sales/followups/f1/overview?recordSection",
            "/holdings/acme/customers-sales/sales/followups/f1/overview#recordSection=history",
            "/holdings/acme/customers-sales/sales/followups?%72ecordSection=overview",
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
                    "/holdings/acme/customers-sales/sales/followups/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/sales/followups/f1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/sales/followups")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/bogus/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/branches/Main/customers-sales/sales/followups/f1/overview",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/followups/f1/overview",
            "/holdings/ACME/customers-sales/sales/followups",
            "/holdings/acme/bogus/customers-sales/sales/followups",
            "/holdings/acme/branches/Main/customers-sales/sales/followups",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/followups",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
    }

    #[test]
    fn canonical_holding_initial_stock_settings_opens_the_scoped_settings_screen() {
        for raw in [
            "/holdings/acme/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/branches/main/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/departments/ops/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/@record/customers-sales/sales/settings/initial-stock",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::StockSettings(StockSel::default()),
                "{raw}"
            );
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
        let picked = Entry::StockSettings(StockSel {
            wh: Some("w1".to_owned()),
            prod: Some("p1".to_owned()),
            date: Some("2026-01-01".to_owned()),
        });
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId=w1&productId=p1&countDate=2026-01-01".to_owned())
            ),
            picked
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/sales/settings/initial-stock?countDate=2026-02-28".to_owned())
            ),
            Entry::StockSettings(StockSel {
                wh: None,
                prod: None,
                date: Some("2026-02-28".to_owned()),
            })
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::StockSettings(StockSel::default())
            ),
            Some((Screen::InitialStockSettings, None))
        );
        assert_eq!(
            follow(
                &Entry::StockSettings(StockSel::default()),
                &Entry::StockSettings(StockSel::default())
            ),
            None
        );
        assert_eq!(
            follow(&Entry::StockSettings(StockSel::default()), &picked),
            Some((Screen::InitialStockSettings, None))
        );
    }

    #[test]
    fn initial_stock_settings_deep_link_reaches_the_initial_view_request() {
        for (raw, want_entry, suffix) in [
            (
                "/holdings/northstar/customers-sales/sales/settings/initial-stock?warehouseId=w1&productId=p1&countDate=2026-01-01",
                Entry::StockSettings(StockSel {
                    wh: Some("w1".to_owned()),
                    prod: Some("p1".to_owned()),
                    date: Some("2026-01-01".to_owned()),
                }),
                "/northstar/stock-counts/initial-physical?warehouseId=w1&productId=p1&countDate=2026-01-01",
            ),
            (
                "/holdings/northstar/customers-sales/sales/settings/initial-stock?countDate=2026-02-28",
                Entry::StockSettings(StockSel {
                    wh: None,
                    prod: None,
                    date: Some("2026-02-28".to_owned()),
                }),
                "/northstar/stock-counts/initial-physical?countDate=2026-02-28",
            ),
        ] {
            let slug = holding_slug("", Some(raw)).expect("derived slug");
            assert_eq!(slug, "northstar");
            let entry = entry_for(&slug, Some(raw.to_owned()));
            assert_eq!(entry, want_entry, "{raw}");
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
                    engagement: EngagementWrap::from_http(Arc::new(
                        erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                            "https://api.example.test",
                            "northstar",
                            Vec::new(),
                            stub.clone(),
                        ),
                    )),
                    engagement_access: erpx_marketing_product_ui::EngagementAccess {
                        company_id: "co-northstar".to_owned(),
                        can_read: false,
                        can_write: false,
                    },
                    engagement_revoked: false,
                    port: Port(Arc::new(http)),
                    slug,
                    entry,
                    role: RoleWrap(Arc::new(UnusedRolePort)),
                    company: "co-northstar".to_owned(),
                },
            );
            let _ = dom.rebuild_to_vec();
            for _ in 0..48 {
                dom.process_events();
                let mutations = dom.render_immediate_to_vec();
                if mutations.edits.is_empty() {
                    break;
                }
            }
            let urls = stub.0.lock().unwrap();
            assert!(
                urls.iter().any(|url| url.contains(suffix)),
                "{raw} {urls:?}"
            );
        }
    }

    #[test]
    fn canonical_holding_initial_stock_record_opens_the_record() {
        for raw in [
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/branches/main/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/departments/ops/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/@record/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/branches/main/@record/customers-sales/sales/settings/initial-stock/c1",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/sales/settings/initial-stock/c1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::InitialStock("c1".to_owned())),
                "{raw}"
            );
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &Entry::Link(Link::InitialStock("c1".to_owned()))
            ),
            Some((
                Screen::InitialStockRecord,
                Some(Link::InitialStock("c1".to_owned()))
            ))
        );
    }

    #[test]
    fn canonical_holding_initial_stock_settings_fails_closed_on_bad_slug_or_scope() {
        for raw in [
            "/holdings/other/customers-sales/sales/settings/initial-stock",
            "/holdings/ACME/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/bogus/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1/extra",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1/overview",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1/history",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/has space",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c\\1",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/%63%31",
            "/holdings/acme/customers-sales/sales/settings/initial-stockx",
            "/holdings/acme/customers-sales/sales/settingsx/initial-stock",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?recordSection=overview",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?%72ecordSection=overview",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1?recordSection=overview",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId=w1&warehouseId=w2",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId=w1&%77arehouseId=w2",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?WarehouseId=w1",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId=",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?productId=p%201",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?warehouseId=%zz",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?countDate=2026-02-30",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?countDate=2026-13-01",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?countDate=2026-1-01",
            "/holdings/acme/customers-sales/sales/settings/initial-stock?countDate=",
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
                Some("/holdings/other/customers-sales/sales/settings/initial-stock")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/bogus/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/initial-stock",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1/extra",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c1/overview",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/%63%31",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/has space",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/c\\1",
            "/holdings/acme/customers-sales/sales/settings/initial-stock/",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/settings/initial-stock".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    #[test]
    fn ecommerce_record_links_open_typed_records_in_the_matching_workspace() {
        let listing =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview";
        let cart = "/holdings/acme/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview";
        let channel =
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview";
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
            entry_for("acme", Some(channel.to_owned())),
            Entry::Link(Link::EcommerceChannel("ch-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1".to_owned())
            ),
            Entry::Link(Link::EcommerceChannel("ch-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some(format!("{channel}?tab=lines&x=1"))),
            Entry::Link(Link::EcommerceChannel("ch-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/customers-sales/ecommerce".to_owned())),
            Entry::List(Screen::EcommerceList)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/ecommerce".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/ecommerce?recordSection=overview".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/holdings/acme/customers-sales/ecommerce".to_owned()))
            ),
            Some((Screen::EcommerceList, None))
        );
        assert_eq!(path_slug(listing).as_deref(), Some("acme"));
        assert_eq!(path_slug(cart).as_deref(), Some("acme"));
        assert_eq!(path_slug(channel).as_deref(), Some("acme"));
        assert_eq!(holding_slug("", Some(listing)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(cart)), Some("acme".to_owned()));
        assert_eq!(holding_slug("", Some(channel)), Some("acme".to_owned()));
        assert_eq!(holding_slug("acme", Some(channel)), Some("acme".to_owned()));
        let listing_entry = entry_for("acme", Some(listing.to_owned()));
        let cart_entry = entry_for("acme", Some(cart.to_owned()));
        let channel_entry = entry_for("acme", Some(channel.to_owned()));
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
        assert_eq!(
            follow(&cart_entry, &channel_entry),
            Some((
                Screen::EcommerceChannel,
                Some(Link::EcommerceChannel("ch-1".to_owned()))
            ))
        );
        assert_eq!(follow(&channel_entry, &channel_entry), None);
        let nav = entry_for("acme", Some("/holdings/acme/customers-sales/ecommerce".to_owned()));
        assert_eq!(
            follow(&cart_entry, &nav),
            Some((Screen::EcommerceList, None))
        );
        assert_eq!(
            follow(&channel_entry, &nav),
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
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/lines",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/Overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview/extra",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview/",
            "/holdings/other/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/has space/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch%2D1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch%2F1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/over%76iew",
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
    fn ecommerce_channel_links_open_across_scopes_and_fail_closed() {
        let want = Entry::Link(Link::EcommerceChannel("ch-1".to_owned()));
        for raw in [
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/records/ecommerce_channel/ch-1",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview?tab=lines&x=1",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
            assert_eq!(
                follow(&Entry::Nav, &want),
                Some((
                    Screen::EcommerceChannel,
                    Some(Link::EcommerceChannel("ch-1".to_owned()))
                )),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/bogus/main/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/history",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch%2D1/overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview#recordSection=history",
            "/sales/acme/ecommerce-channel/ch-1",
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
                    "/holdings/acme/customers-sales/ecommerce/records/ecommerce_channel/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn ecommerce_record_links_open_when_a_scope_segment_is_customers_sales() {
        let listing = Entry::Link(Link::EcommerceListing("lst-1".to_owned()));
        let cart = Entry::Link(Link::EcommerceCart("cart-1".to_owned()));
        for (slug, raw, want) in [
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
                listing.clone(),
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                cart.clone(),
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1",
                listing.clone(),
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/@record/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
                listing.clone(),
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                cart.clone(),
            ),
            (
                "acme",
                "/holdings/acme/branches/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
                listing.clone(),
            ),
            (
                "acme",
                "/holdings/acme/branches/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                cart.clone(),
            ),
            (
                "acme",
                "/holdings/acme/branches/customers-sales/@record/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                cart.clone(),
            ),
            (
                "acme",
                "/holdings/acme/departments/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
                listing.clone(),
            ),
            (
                "acme",
                "/holdings/acme/branches/main/departments/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
                cart.clone(),
            ),
        ] {
            assert_eq!(entry_for(slug, Some(raw.to_owned())), want, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some(slug), "{raw}");
            assert_eq!(
                holding_slug(slug, Some(raw)),
                Some(slug.to_owned()),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "customers-sales",
                Some("/holdings/customers-sales/customers-sales/ecommerce".to_owned())
            ),
            Entry::List(Screen::EcommerceList)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/customers-sales/customers-sales/ecommerce".to_owned())
            ),
            Entry::List(Screen::EcommerceList)
        );
        let valid = entry_for(
            "customers-sales",
            Some("/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview".to_owned()),
        );
        for (slug, raw) in [
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/history",
            ),
            (
                "acme",
                "/holdings/acme/branches/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/history",
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview?recordSection=history",
            ),
            (
                "acme",
                "/holdings/acme/branches/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview?recordSection=overview",
            ),
            (
                "customers-sales",
                "/holdings/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            ),
            (
                "acme",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview",
            ),
            (
                "acme",
                "/holdings/other/branches/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            ),
            (
                "other",
                "/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_cart/cart-1/overview",
            ),
        ] {
            let bad = entry_for(slug, Some(raw.to_owned()));
            assert_eq!(bad, Entry::Unavailable, "{raw}");
            assert_eq!(follow(&valid, &bad), None, "{raw}");
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/customers-sales/customers-sales/ecommerce/records/ecommerce_listing/lst-1/overview")
            ),
            None
        );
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
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview/extra",
            "/holdings/other/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch%2D1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview?recordSection=history",
            "/holdings/acme/@record/customers-sales/ecommerce/records/ecommerce_channel/ch-1/overview?%72ecordSection=history",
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
    fn ecommerce_checkout_section_link_opens_workspace_and_fails_closed_on_invalid_scope() {
        for raw in [
            "/holdings/acme/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview?tab=lines&x=1",
            "/holdings/acme/branches/main/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/departments/ops/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main/departments/ops/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/@record/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/ecommerce/co-1/overview",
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
            assert_eq!(
                follow(&Entry::Link(Link::EcommerceCart("cart-1".to_owned())), &Entry::Nav),
                Some((Screen::Home, None)),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/customers-sales/ecommerce/co-1/history",
            "/holdings/acme/customers-sales/ecommerce/co-1/workflow",
            "/holdings/acme/customers-sales/ecommerce/co-1/Overview",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview/extra",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview/",
            "/holdings/acme/customers-sales/ecommerce/co-1",
            "/holdings/acme/customers-sales/ecommerce/co-1/",
            "/holdings/acme/customers-sales/ecommerce//overview",
            "/holdings/acme/customers-sales/ecommerce/has space/overview",
            "/holdings/acme/customers-sales/ecommerce/ co-1/overview",
            "/holdings/acme/customers-sales/ecommerce/co\\1/overview",
            "/holdings/acme/customers-sales/ecommerce/co%2D1/overview",
            "/holdings/acme/customers-sales/ecommerce/co-1/over%76iew",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview?recordSection=history",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview?%72ecordSection=overview",
            "/holdings/acme/customers-sales/ecommerce/co-1/overview#recordSection=history",
            "/holdings/acme/customers-sales/ecommerce/records/overview",
            "/holdings/other/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches//customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/../customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/departments/ops/branches/main/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main/branches/east/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/bogus/main/customers-sales/ecommerce/co-1/overview",
            "/holdings/acme/branches/main/customers-sales/ecommerce/co-1/history",
            "/sales/acme/ecommerce/co-1/overview",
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
                    "/holdings/acme/customers-sales/ecommerce/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/ecommerce/co-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/ecommerce/co-1/overview")
            ),
            None
        );
        assert_eq!(
            path_slug("/holdings/acme/customers-sales/ecommerce/co-1/history"),
            None
        );
    }

    #[test]
    fn scoped_price_list_links_open_the_pricing_record_and_fail_closed() {
        let want = Entry::Link(Link::Price("pl-1".to_owned()));
        for raw in [
            "/holdings/acme/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/customers-sales/sales/pricing/records/price_list/pl-1",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1",
            "/holdings/acme/departments/ops/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/departments/ops/customers-sales/sales/pricing/records/price_list/pl-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main/@record/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/sales/pricing/records/price_list/pl-1",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/sales/pricing/records/price_list/pl-1/overview?tab=lines&x=1",
            "/holdings/acme/@record/customers-sales/sales/pricing/records/price_list/pl-1/overview",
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
                Some((Screen::Price, Some(Link::Price("pl-1".to_owned())))),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/customers-sales/sales/pricing",
            "/holdings/acme/branches/main/customers-sales/sales/pricing",
            "/holdings/acme/departments/ops/@record/customers-sales/sales/pricing",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/pricing?view=pricing",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Pricing),
                "{raw}"
            );
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &Entry::List(Screen::Pricing)),
                Some((Screen::Pricing, None)),
                "{raw}"
            );
        }
        assert_eq!(
            follow(&want, &Entry::List(Screen::Pricing)),
            Some((Screen::Pricing, None))
        );
        for raw in [
            "/holdings/other/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/other/departments/ops/@record/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/other/customers-sales/sales/pricing",
            "/holdings/acme/branches//customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main%2Fevil/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/../customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/departments/ops/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main/branches/east/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/bogus/main/customers-sales/sales/pricing/records/price_list/pl-1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/history",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/workflow",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/Overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview/extra",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview/",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/has space/overview",
            "/holdings/acme/departments/ops/customers-sales/sales/pricing/records/price_list/pl\\1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl%2D1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/over%76iew",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview?recordSection=history",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview?recordSection=overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview?%72ecordSection=history",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview#recordSection=history",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price-list/pl-1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/price_list/pl-1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/pricing/",
            "/holdings/acme/customers-sales/sales/pricing?recordSection=overview",
            "/sales/acme/price-list/pl-1",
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
                    "/holdings/acme/branches/main/customers-sales/sales/pricing/records/price_list/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/branches/main/customers-sales/sales/pricing/records/price_list/pl-1/overview")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/departments/ops/customers-sales/sales/pricing/records/price_list/pl-1/overview")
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
    fn party_record_links_open_the_customer_record() {
        let plain = "/holdings/acme/customers-sales/customers/records/party/party-1";
        let record = "/holdings/acme/@record/customers-sales/customers/records/party/party-1";
        let overview = Entry::Link(Link::Customer("party-1".to_owned(), "overview".to_owned()));
        for raw in [
            plain.to_owned(),
            format!("{plain}/overview"),
            format!("{plain}/overview?tab=activity&x=1"),
            record.to_owned(),
            format!("{record}/overview"),
            "/holdings/acme/branches/main/customers-sales/customers/records/party/party-1/overview"
                .to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/records/party/party-1"
                .to_owned(),
            "/holdings/acme/branches/main/departments/sales/@record/customers-sales/customers/records/party/party-1/overview?tab=lines&x=1"
                .to_owned(),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), overview, "{raw}");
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
            entry_for("acme", Some(format!("{plain}/overview"))),
            entry_for("acme", Some(format!("{record}/overview")))
        );
        assert_eq!(
            entry_for("acme", Some(plain.to_owned())),
            entry_for("acme", Some(record.to_owned()))
        );
        assert_eq!(
            follow(&Entry::Nav, &overview),
            Some((
                Screen::Customer,
                Some(Link::Customer("party-1".to_owned(), "overview".to_owned()))
            ))
        );
        for raw in [
            "/holdings/other/customers-sales/customers/records/party/party-1/overview",
            "/holdings/other/@record/customers-sales/customers/records/party/party-1/overview",
            "/holdings/ACME/customers-sales/customers/records/party/party-1/overview",
            "/holdings/acme/customers-sales/customers/records/party/party-1/history",
            "/holdings/acme/@record/customers-sales/customers/records/party/party-1/history",
            "/holdings/acme/customers-sales/customers/records/party/party-1/bogus",
            "/holdings/acme/customers-sales/customers/records/party/party-1/Overview",
            "/holdings/acme/customers-sales/customers/records/party/party-1/overview ",
            "/holdings/acme/customers-sales/customers/records/party/party-1/overview/extra",
            "/holdings/acme/customers-sales/customers/records/party/party-1/overview/",
            "/holdings/acme/customers-sales/customers/records/party/party-1/",
            "/holdings/acme/customers-sales/customers/records/party/",
            "/holdings/acme/customers-sales/customers/records/party",
            "/holdings/acme/customers-sales/customers/records",
            "/holdings/acme/customers-sales/customers/records/customer/party-1/overview",
            "/holdings/acme/customers-sales/customers/records/party//overview",
            "/holdings/acme/customers-sales/customers/records/party/has space/overview",
            "/holdings/acme/customers-sales/customers/records/party/ party-1/overview",
            "/holdings/acme/customers-sales/customers/records/party/party-1 /overview",
            "/holdings/acme/customers-sales/customers/records/party/party\\1/overview",
            "/holdings/acme/customers-sales/customers/records/party/party%2D1/overview",
            "/holdings/acme/customers-sales/customers/records/party/party-1/over%76iew",
            "/holdings/acme/customers-sales/customers/records/party/party-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/records/party/party-1?recordSection=overview",
            "/holdings/acme/@record/customers-sales/customers/records/party/party-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/customers/records/party/party-1/overview#recordSection=history",
            "/holdings/acme/bogus/main/customers-sales/customers/records/party/party-1/overview",
            "/holdings/acme/branches//customers-sales/customers/records/party/party-1/overview",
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
                    "/holdings/acme/customers-sales/customers/records/party/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/acme/customers-sales/customers/records/party/party-1/history")
            ),
            None
        );
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/ACME/customers-sales/customers/records/party/party-1/overview")
            ),
            None
        );
    }

    #[test]
    fn customer_duplicate_review_links_open_duplicate_record_in_matching_workspace() {
        let want = Entry::Link(Link::CustomerDuplicate(
            "dup-1".to_owned(),
            "overview".to_owned(),
        ));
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/reviews/duplicates".to_owned())
            ),
            Entry::List(Screen::CustomerDuplicateReviews)
        );
        assert_eq!(plain, record);
        assert_eq!(follow(&plain, &record), None);
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some((
                Screen::CustomerDuplicate,
                Some(Link::CustomerDuplicate("dup-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Quotes), &plain),
            Some((
                Screen::CustomerDuplicate,
                Some(Link::CustomerDuplicate("dup-1".to_owned(), "overview".to_owned()))
            ))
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
            "/holdings/acme/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/customers-sales/@record/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/customers-sales/bogus/customers/reviews/duplicates/dup-1/overview",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/duplicates/dup-1/overview",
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
            Some((
                Screen::CustomerDuplicate,
                Some(Link::CustomerDuplicate("dup-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn customer_identity_review_links_open_identity_reviews_in_matching_workspace() {
        let want = Entry::List(Screen::CustomerIdentityReviews);
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/identity".to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/identity".to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/identity".to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/identity"
                .to_owned(),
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
        for raw in [
            "/holdings/acme/@record/customers-sales/customers/reviews/identity".to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/identity"
                .to_owned(),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview?tab=activity&x=1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/identity/id-1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/identity/id-1/overview".to_owned(),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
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
            Some("/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview".to_owned()),
        );
        let record = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/customers/reviews/identity/id-1/overview".to_owned()),
        );
        assert_eq!(plain, Entry::Unavailable);
        assert_eq!(plain, record);
        assert_eq!(follow(&plain, &record), None);
        assert_eq!(follow(&Entry::Nav, &plain), None);
        assert_eq!(follow(&Entry::List(Screen::Quotes), &plain), None);
        assert_eq!(follow(&plain, &plain), None);
        let list = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/reviews/identity".to_owned()),
        );
        assert_eq!(list, want);
        assert_eq!(
            follow(&Entry::Nav, &list),
            Some((Screen::CustomerIdentityReviews, None))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Quotes), &list),
            Some((Screen::CustomerIdentityReviews, None))
        );
        assert_eq!(follow(&list, &list), None);
        let record_list = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/customers/reviews/identity".to_owned()),
        );
        assert_eq!(record_list, Entry::Nav);
        assert_eq!(
            follow(&list, &record_list),
            Some((Screen::Home, None))
        );
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&plain, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn customer_identity_review_links_fail_closed_on_bad_scope_section_or_id() {
        for raw in [
            "/holdings/other/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/other/@record/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/acme/bogus/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/acme/branches//customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/history",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/Overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview ",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview/extra",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview/",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/",
            "/holdings/acme/customers-sales/customers/reviews/identity/",
            "/holdings/acme/customers-sales/customers/reviews/identity//overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/has space/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/ id-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id\\1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id%2D1/overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/over%76iew",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview#recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?recordSection%20=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?%20recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/identity?recordSection%zz=history",
            "/holdings/acme/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers/reviews/identity",
            "/holdings/acme/customers-sales/@record/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers-sales/bogus/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers-sales/bogus/customers/reviews/identity",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/identity",
            "/sales/acme/customer-identity/id-1",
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
                    "/holdings/acme/customers-sales/customers/reviews/identity/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/identity/id-1/overview")
            ),
            None
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview".to_owned()),
        );
        assert_eq!(valid, Entry::Unavailable);
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Customers),
            Entry::List(Screen::Quotes),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/identity/id-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
            assert_eq!(follow(&prev, &valid), None);
        }
        assert_eq!(follow(&Entry::Unavailable, &valid), None);
    }

    #[test]
    fn customer_access_review_links_open_access_record_in_matching_workspace() {
        let want = Entry::Link(Link::CustomerAccess(
            "acc-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview?tab=activity&x=1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/access/acc-1".to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/access/acc-1/overview".to_owned(),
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
            Some("/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview".to_owned()),
        );
        let record = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/customers/reviews/access/acc-1/overview".to_owned()),
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/customers/reviews/access".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(plain, record);
        assert_eq!(follow(&plain, &record), None);
        assert_eq!(
            follow(&Entry::Nav, &plain),
            Some((
                Screen::CustomerAccess,
                Some(Link::CustomerAccess("acc-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Quotes), &plain),
            Some((
                Screen::CustomerAccess,
                Some(Link::CustomerAccess("acc-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(follow(&plain, &plain), None);
        let nav = entry_for("acme", Some("/sales/acme".to_owned()));
        assert_eq!(follow(&plain, &nav), Some((Screen::Home, None)));
    }

    #[test]
    fn customer_access_review_links_fail_closed_on_bad_scope_section_or_id() {
        for raw in [
            "/holdings/other/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/other/@record/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/bogus/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/branches//customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/history",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/Overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview ",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview/extra",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview/",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/",
            "/holdings/acme/customers-sales/customers/reviews/access/",
            "/holdings/acme/customers-sales/customers/reviews/access//overview",
            "/holdings/acme/customers-sales/customers/reviews/access/has space/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/ acc-1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc\\1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc%2D1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc%2F1/overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/over%76iew",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview?recordSection=overview",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview?%72ecordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview#recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/access?recordSection=history",
            "/holdings/acme/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/@record/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/bogus/customers/reviews/access/acc-1/overview",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/access/acc-1/overview",
            "/sales/acme/customer-access/acc-1",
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
                    "/holdings/acme/customers-sales/customers/reviews/access/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/access/acc-1/overview")
            ),
            None
        );
        let valid = entry_for(
            "acme",
            Some("/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview".to_owned()),
        );
        for prev in [
            Entry::Nav,
            Entry::List(Screen::Customers),
            Entry::List(Screen::Quotes),
        ] {
            let bad = entry_for(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/access/acc-1/overview".to_owned()),
            );
            assert_eq!(bad, Entry::Unavailable);
            assert_eq!(follow(&prev, &bad), None);
        }
        assert_eq!(
            follow(&Entry::Unavailable, &valid),
            Some((
                Screen::CustomerAccess,
                Some(Link::CustomerAccess("acc-1".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn customer_review_index_is_boundary_validated_nav() {
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews",
            "/holdings/acme/customers-sales/customers/reviews?tab=activity&x=1",
            "/holdings/acme/@record/customers-sales/customers/reviews",
            "/holdings/acme/branches/main/customers-sales/customers/reviews",
            "/holdings/acme/departments/sales/customers-sales/customers/reviews",
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/customers-sales/customers/reviews".to_owned())
                )
            ),
            None
        );
        assert_eq!(
            follow(&Entry::Nav, &Entry::Nav),
            None
        );
    }

    #[test]
    fn customer_contacts_links_open_contacts_in_matching_workspace() {
        let want = Entry::List(Screen::CustomerContacts);
        for raw in [
            "/holdings/acme/customers-sales/customers/contacts",
            "/holdings/acme/customers-sales/customers/prospects",
            "/holdings/acme/customers-sales/customers/contacts?tab=activity&x=1",
            "/holdings/acme/branches/main/customers-sales/customers/contacts",
            "/holdings/acme/departments/sales/customers-sales/customers/prospects",
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/contacts",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), want, "{raw}");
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
        for raw in [
            "/holdings/acme/@record/customers-sales/customers/contacts",
            "/holdings/acme/@record/customers-sales/customers/prospects",
            "/holdings/acme/branches/main/@record/customers-sales/customers/contacts",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &want),
            Some((Screen::CustomerContacts, None))
        );
        assert_eq!(follow(&want, &want), None);
    }

    #[test]
    fn customer_contacts_links_fail_closed_on_bad_scope_or_section() {
        for raw in [
            "/holdings/other/customers-sales/customers/contacts",
            "/holdings/other/@record/customers-sales/customers/prospects",
            "/holdings/acme/bogus/customers-sales/customers/contacts",
            "/holdings/acme/customers-sales/customers/contacts/extra",
            "/holdings/acme/customers-sales/customers/contacts/",
            "/holdings/acme/customers-sales/customers/prospects/id-1",
            "/holdings/acme/customers-sales/customers/prospects/id-1/overview",
            "/holdings/acme/customers-sales/customers/contacts/overview",
            "/holdings/acme/customers-sales/customers/contacts?recordSection=history",
            "/holdings/acme/customers-sales/customers/prospects?%72ecordSection=overview",
            "/holdings/acme/customers-sales/customers/contacts#recordSection=history",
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
                Some("/holdings/other/customers-sales/customers/contacts")
            ),
            None
        );
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/customers/contacts".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
        assert_eq!(
            follow(
                &Entry::List(Screen::Customers),
                &Entry::List(Screen::CustomerContacts)
            ),
            Some((Screen::CustomerContacts, None))
        );
    }

    #[test]
    fn customer_duplicate_review_list_opens_reviews_in_matching_workspace() {
        let want = Entry::List(Screen::CustomerDuplicateReviews);
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/duplicates".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/duplicates?tab=activity&x=1"
                .to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/duplicates"
                .to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/duplicates"
                .to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/duplicates"
                .to_owned(),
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
        for raw in [
            "/holdings/acme/@record/customers-sales/customers/reviews/duplicates".to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/duplicates"
                .to_owned(),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
            assert_eq!(
                holding_slug("acme", Some(&raw)),
                Some("acme".to_owned()),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/other/customers-sales/customers/reviews/duplicates",
            "/holdings/other/@record/customers-sales/customers/reviews/duplicates",
            "/holdings/acme/bogus/customers-sales/customers/reviews/duplicates",
            "/holdings/acme/branches//customers-sales/customers/reviews/duplicates",
            "/holdings/acme/customers-sales/customers/reviews/duplicates/",
            "/holdings/acme/customers-sales/customers/reviews/duplicates?recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/duplicates?%72ecordSection=history",
            "/holdings/acme/customers/reviews/duplicates",
            "/holdings/acme/customers-sales/bogus/customers/reviews/duplicates",
            "/holdings/acme/customers-sales/@record/customers/reviews/duplicates",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/duplicates",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(follow(&want, &Entry::Unavailable), None, "{raw}");
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/duplicates")
            ),
            None
        );
        assert_ne!(want, Entry::List(Screen::Customers));
        assert_eq!(
            follow(&Entry::Nav, &want),
            Some((Screen::CustomerDuplicateReviews, None))
        );
        assert_eq!(
            follow(&Entry::List(Screen::Quotes), &want),
            Some((Screen::CustomerDuplicateReviews, None))
        );
        assert_eq!(follow(&want, &want), None);
        let record_list = entry_for(
            "acme",
            Some("/holdings/acme/@record/customers-sales/customers/reviews/duplicates".to_owned()),
        );
        assert_eq!(record_list, Entry::Nav);
        assert_eq!(follow(&want, &record_list), Some((Screen::Home, None)));
    }

    #[test]
    fn customer_access_review_list_is_unavailable_not_customers() {
        let want = Entry::Unavailable;
        for raw in [
            "/holdings/acme/customers-sales/customers/reviews/access".to_owned(),
            "/holdings/acme/customers-sales/customers/reviews/access?tab=activity&x=1"
                .to_owned(),
            "/holdings/acme/@record/customers-sales/customers/reviews/access".to_owned(),
            "/holdings/acme/branches/main/customers-sales/customers/reviews/access"
                .to_owned(),
            "/holdings/acme/departments/sales/customers-sales/customers/reviews/access"
                .to_owned(),
            "/holdings/acme/branches/main/departments/sales/customers-sales/customers/reviews/access"
                .to_owned(),
            "/holdings/acme/branches/main/@record/customers-sales/customers/reviews/access"
                .to_owned(),
            "/holdings/acme/branches/main/departments/sales/@record/customers-sales/customers/reviews/access"
                .to_owned(),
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
        assert_eq!(follow(&Entry::Nav, &want), None);
        assert_eq!(follow(&want, &want), None);
        assert_ne!(want, Entry::List(Screen::Customers));
        for raw in [
            "/holdings/other/customers-sales/customers/reviews/access",
            "/holdings/other/@record/customers-sales/customers/reviews/access",
            "/holdings/acme/bogus/customers-sales/customers/reviews/access",
            "/holdings/acme/branches//customers-sales/customers/reviews/access",
            "/holdings/acme/customers-sales/customers/reviews/access/",
            "/holdings/acme/customers-sales/customers/reviews/access?recordSection=history",
            "/holdings/acme/customers-sales/customers/reviews/access?%72ecordSection=history",
            "/holdings/acme/customers/reviews/access",
            "/holdings/acme/customers-sales/bogus/customers/reviews/access",
            "/holdings/acme/customers-sales/@record/customers/reviews/access",
            "/holdings/acme/customers-sales/customers-sales/customers/reviews/access",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(follow(&want, &Entry::Unavailable), None, "{raw}");
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/customers-sales/customers/reviews/access")
            ),
            None
        );
    }

    #[test]
    fn customer_review_routes_with_customers_sales_slug_do_not_fall_back() {
        for raw in [
            "/holdings/customers-sales/customers-sales/customers/reviews/identity/id-1/overview",
            "/holdings/customers-sales/branches/main/customers-sales/customers/reviews/identity/id-1/overview",
        ] {
            assert_eq!(
                entry_for("customers-sales", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
            assert_eq!(path_slug(raw).as_deref(), Some("customers-sales"), "{raw}");
        }
        for raw in [
            "/holdings/customers-sales/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/customers-sales/@record/customers-sales/customers/reviews/duplicates/dup-1/overview",
        ] {
            assert_eq!(
                entry_for("customers-sales", Some(raw.to_owned())),
                Entry::Link(Link::CustomerDuplicate(
                    "dup-1".to_owned(),
                    "overview".to_owned()
                )),
                "{raw}"
            );
            assert_eq!(path_slug(raw).as_deref(), Some("customers-sales"), "{raw}");
        }
        for raw in [
            "/holdings/customers-sales/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/customers-sales/@record/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/customers-sales/branches/main/customers-sales/customers/reviews/access/acc-1/overview",
        ] {
            assert_eq!(
                entry_for("customers-sales", Some(raw.to_owned())),
                Entry::Link(Link::CustomerAccess(
                    "acc-1".to_owned(),
                    "overview".to_owned()
                )),
                "{raw}"
            );
            assert_eq!(path_slug(raw).as_deref(), Some("customers-sales"), "{raw}");
        }
        for raw in [
            "/holdings/customers-sales/customers-sales/customers/reviews/duplicates/dup-1/history",
            "/holdings/customers-sales/customers/reviews/duplicates/dup-1/overview",
            "/holdings/customers-sales/@record/customers/reviews/duplicates/dup-1/overview",
            "/holdings/customers-sales/branches/main/customers/reviews/duplicates/dup-1/overview",
            "/holdings/customers-sales/customers-sales/customers/reviews/identity/id-1/overview?recordSection=history",
            "/holdings/customers-sales/customers-sales/customers/reviews/access/acc-1/history",
            "/holdings/customers-sales/customers/reviews/access/acc-1/overview",
            "/holdings/customers-sales/@record/customers/reviews/access/acc-1/overview",
            "/holdings/customers-sales/branches/main/customers/reviews/access/acc-1/overview",
            "/holdings/customers-sales/customers-sales/customers/reviews/access/acc-1/overview?recordSection=history",
        ] {
            assert_eq!(
                entry_for("customers-sales", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "other",
                Some(
                    "/holdings/customers-sales/customers-sales/customers/reviews/duplicates/dup-1/overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "customers-sales",
                    Some(
                        "/holdings/customers-sales/customers-sales/customers/reviews/duplicates/dup-1/overview"
                            .to_owned()
                    )
                )
            ),
            Some((
                Screen::CustomerDuplicate,
                Some(Link::CustomerDuplicate("dup-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "customers-sales",
                    Some(
                        "/holdings/customers-sales/customers-sales/customers/reviews/access/acc-1/overview"
                            .to_owned()
                    )
                )
            ),
            Some((
                Screen::CustomerAccess,
                Some(Link::CustomerAccess("acc-1".to_owned(), "overview".to_owned()))
            ))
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
    fn marketing_links_are_boundary_validated_and_open_only_the_candidate_record() {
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
        let linked = Entry::Link(Link::MarketingCandidate(
            "cand-1".to_owned(),
            "overview".to_owned(),
        ));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/customers-sales/marketing".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/acme/customers-sales/marketing/cand-1",
            "/holdings/acme/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?tab=lines&x=1",
            "/holdings/acme/@record/customers-sales/marketing/cand-1",
            "/holdings/acme/@record/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/branches/main/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/departments/ops/@record/customers-sales/marketing/cand-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/marketing/cand-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &linked),
                Some((
                    Screen::MarketingCandidate,
                    Some(Link::MarketingCandidate(
                        "cand-1".to_owned(),
                        "overview".to_owned(),
                    )),
                )),
                "{raw}"
            );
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
            Entry::Link(Link::MarketingCandidate(id, "overview".to_owned()))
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/marketing/records".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(Screen::MarketingCandidate.key(), "sal-marketing-candidate");
        assert_eq!(Screen::MarketingCandidate.label(), "Marketing candidate");
        assert!(!Screen::all().contains(&Screen::MarketingCandidate));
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
        let access =
            "/holdings/acme/customers-sales/customers/reviews/access/acc-1/overview?product=customer_authority";
        assert_eq!(customer_authority_product_route("acme", Some(access)), None);
        assert_eq!(
            entry_for("acme", Some(access.to_owned())),
            Entry::Link(Link::CustomerAccess(
                "acc-1".to_owned(),
                "overview".to_owned()
            ))
        );
        let detail =
            "/holdings/acme/customers-sales/customers/reviews/identity/id-1/overview?product=customer_authority";
        assert_eq!(customer_authority_product_route("acme", Some(detail)), None);
        assert_eq!(entry_for("acme", Some(detail.to_owned())), Entry::Unavailable);
        assert_eq!(
            customer_authority_product_route(
                "acme",
                Some(
                    "/holdings/acme/customers-sales/customers/reviews/ident%69ty?product=customer_authority"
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
            "/holdings/acme/branches/main/customers-sales/marketing",
            "/holdings/acme/departments/ops/customers-sales/marketing",
            "/holdings/acme/branches/main/departments/ops/customers-sales/marketing",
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
            "/holdings/acme/branches/main/@record/customers-sales/marketing",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/customers-sales/marketing/cand-1/overview".to_owned())
            ),
            Entry::Link(Link::MarketingCandidate(
                "cand-1".to_owned(),
                "overview".to_owned()
            ))
        );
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
        assert_eq!(
            entry_for("acme", Some(record.to_owned())),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), String::new()))
        );
    }

    #[test]
    fn bare_scope_marketing_alias_opens_landing_and_candidate_and_fails_closed() {
        for raw in [
            "/holdings/acme/marketing",
            "/holdings/acme/branches/main/marketing",
            "/holdings/acme/departments/ops/marketing",
            "/holdings/acme/branches/main/departments/ops/marketing",
            "/holdings/acme/marketing?product=marketing",
            "/holdings/acme/branches/main/marketing?from=2026-01-01&to=2026-01-31",
            "/holdings/acme/branches/main/marketing?branchId=main",
            "/holdings/acme/branches/main/departments/ops/marketing?branchId=main",
            "/holdings/acme/departments/ops/marketing?branchId=west",
            "/holdings/acme/marketing?branchId=west",
            "/holdings/acme/branches/main/customers-sales/marketing?branchId=main",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Marketing),
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/marketing/departments/marketing/marketing".to_owned())
            ),
            Entry::List(Screen::Marketing)
        );
        for raw in [
            "/holdings/acme/@record/marketing",
            "/holdings/acme/branches/main/@record/marketing",
            "/holdings/acme/departments/ops/@record/marketing",
            "/holdings/acme/branches/main/departments/ops/@record/marketing",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let link = Entry::Link(Link::MarketingCandidate(
            "cand-1".to_owned(),
            "overview".to_owned(),
        ));
        for raw in [
            "/holdings/acme/marketing/cand-1",
            "/holdings/acme/marketing/cand-1/overview",
            "/holdings/acme/branches/main/marketing/cand-1/overview?product=sales",
            "/holdings/acme/departments/ops/@record/marketing/cand-1?from=2026-01-01",
            "/holdings/acme/branches/main/departments/ops/marketing/cand-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), link, "{raw}");
        }
        for raw in [
            "/holdings/other/marketing",
            "/holdings/other/branches/main/marketing/cand-1/overview",
            "/holdings/acme/bogus/marketing",
            "/holdings/acme/bogus/marketing/cand-1/overview",
            "/holdings/acme/branches//marketing",
            "/holdings/acme/marketing/cand%2D1/overview",
            "/holdings/acme/marketing/has space/overview",
            "/holdings/acme/marketing/cand-1/history",
            "/holdings/acme/marketing/cand-1/overview/extra",
            "/holdings/acme/marketing/cand-1/overview?recordSection=overview",
            "/holdings/acme/marketing/records",
            "/holdings/acme/marketing/",
            "/holdings/acme/branches/main/marketing?branchId=east",
            "/holdings/acme/branches/main/marketing?branchId=main&branchId=east",
            "/holdings/acme/branches/main/marketing?branchId=%zz",
            "/holdings/acme/branches/main/marketing/cand-1/overview?branchId=east",
            "/holdings/acme/branches/main/@record/marketing?branchId=east",
            "/holdings/acme/branches/main/customers-sales/marketing?branchId=east",
            "/holdings/acme/branches/main/customers-sales/marketing/cand-1/overview?branchId=east",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fmarketing%3FbranchId%3Deast",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fcustomers-sales%2Fmarketing%3FbranchId%3Deast",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("ACME", Some("/holdings/ACME/marketing".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fmarketing%3FbranchId%3Dmain".to_owned())),
            Entry::List(Screen::Marketing)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/marketing/records/marketing_campaign_sources/camp-1/overview?source=web".to_owned())
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), "web".to_owned()))
        );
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
        assert!(source.contains("SalesMarketing(port.0, slug, on_open_campaign)"));
    }

    #[test]
    fn marketing_engagement_access_requires_live_records_permissions() {
        let work = |valid: bool,
                      permissions: Vec<String>,
                      modules: Vec<String>,
                      expires: Option<i64>| {
            erpx_client::WorkContext::new(valid, permissions, modules, None, None, None, expires)
                .with_company(Some("co-acme".to_owned()), None, None)
        };
        let held = work(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            Some(i64::MAX / 2),
        );
        let both = super::marketing_engagement_access("co-acme".to_owned(), Some(&held));
        assert!(both.visible());
        assert!(both.can_read && both.can_write);
        assert_eq!(both.company_id, "co-acme");
        let read_only = work(
            true,
            vec!["records.read".to_owned()],
            vec!["marketing".to_owned()],
            Some(i64::MAX / 2),
        );
        let read_only = super::marketing_engagement_access("co-acme".to_owned(), Some(&read_only));
        assert!(read_only.can_read && !read_only.can_write);
        let write_only = work(
            true,
            vec!["records.write".to_owned()],
            vec!["marketing".to_owned()],
            Some(i64::MAX / 2),
        );
        let write_only =
            super::marketing_engagement_access("co-acme".to_owned(), Some(&write_only));
        assert!(!write_only.can_read && write_only.can_write);
        assert!(!write_only.visible());
        let expired = work(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            Some(1),
        );
        assert!(super::marketing_engagement_revoked("co-acme", Some(&expired)));
        let expired = super::marketing_engagement_access("co-acme".to_owned(), Some(&expired));
        assert!(expired.can_read && !expired.can_write && expired.visible());
        assert_eq!(
            erpx_marketing_product_ui::engagement_entry_state(&expired, true),
            erpx_marketing_product_ui::EngagementEntryState::Cleared
        );
        let invalid = work(
            false,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            Some(i64::MAX / 2),
        );
        assert!(super::marketing_engagement_revoked("co-acme", Some(&invalid)));
        let invalid = super::marketing_engagement_access("co-acme".to_owned(), Some(&invalid));
        assert!(invalid.can_read && !invalid.can_write && invalid.visible());
        let unleased = work(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            None,
        );
        assert!(super::marketing_engagement_revoked("co-acme", Some(&unleased)));
        let unleased = super::marketing_engagement_access("co-acme".to_owned(), Some(&unleased));
        assert!(unleased.can_read && !unleased.can_write && unleased.visible());
        let module_absent = work(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            Vec::new(),
            Some(i64::MAX / 2),
        );
        assert!(super::marketing_engagement_revoked("co-acme", Some(&module_absent)));
        let module_absent =
            super::marketing_engagement_access("co-acme".to_owned(), Some(&module_absent));
        assert!(module_absent.can_read && !module_absent.can_write && module_absent.visible());
        let stale_company = erpx_client::WorkContext::new(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            None,
            None,
            None,
            Some(i64::MAX / 2),
        )
        .with_company(Some("co-south".to_owned()), None, None);
        assert!(super::marketing_engagement_revoked("co-acme", Some(&stale_company)));
        let stale_company =
            super::marketing_engagement_access("co-acme".to_owned(), Some(&stale_company));
        assert!(stale_company.can_read && !stale_company.can_write && stale_company.visible());
        assert!(!super::marketing_engagement_revoked("co-acme", Some(&held)));
        let missing_company = erpx_client::WorkContext::new(
            true,
            vec!["records.read".to_owned(), "records.write".to_owned()],
            vec!["marketing".to_owned()],
            None,
            None,
            None,
            Some(i64::MAX / 2),
        );
        assert!(super::marketing_engagement_revoked("co-acme", Some(&missing_company)));
        let missing_company =
            super::marketing_engagement_access("co-acme".to_owned(), Some(&missing_company));
        assert!(missing_company.can_read && !missing_company.can_write);
        let absent = super::marketing_engagement_access("co-acme".to_owned(), None);
        assert!(!absent.can_read && !absent.can_write && !absent.visible());
        assert!(!super::marketing_engagement_revoked("co-acme", None));
    }

    #[test]
    fn campaign_cost_allowed_requires_live_marketing_finance_read() {
        let work = |valid: bool,
                      permissions: Vec<String>,
                      modules: Vec<String>,
                      expires: Option<i64>,
                      company: Option<&str>| {
            erpx_client::WorkContext::new(valid, permissions, modules, None, None, None, expires)
                .with_company(company.map(str::to_owned), None, None)
        };
        let held = work(true, vec!["records.write".to_owned(), "finance.read".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-acme"));
        assert!(super::campaign_cost_allowed("co-acme", Some(&held)));
        let no_finance = work(true, vec!["records.write".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-acme"));
        assert!(!super::campaign_cost_allowed("co-acme", Some(&no_finance)));
        let expired = work(true, vec!["finance.read".to_owned()], vec!["marketing".to_owned()], Some(1), Some("co-acme"));
        assert!(!super::campaign_cost_allowed("co-acme", Some(&expired)));
        let no_module = work(true, vec!["finance.read".to_owned()], Vec::new(), Some(i64::MAX / 2), Some("co-acme"));
        assert!(!super::campaign_cost_allowed("co-acme", Some(&no_module)));
        let stale_company = work(true, vec!["finance.read".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-south"));
        assert!(!super::campaign_cost_allowed("co-acme", Some(&stale_company)));
        assert!(!super::campaign_cost_allowed("co-acme", None));
    }

    #[test]
    fn candidate_handoff_allowed_requires_live_actor_write_and_commerce_permissions() {
        let work = |valid: bool,
                      permissions: Vec<String>,
                      modules: Vec<String>,
                      expires: Option<i64>,
                      company: Option<&str>| {
            erpx_client::WorkContext::new(valid, permissions, modules, None, None, None, expires)
                .with_company(company.map(str::to_owned), None, None)
        };
        let held = work(true, vec!["records.write".to_owned(), "commerce.read".to_owned(), "commerce.sales".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-acme"));
        assert!(super::candidate_handoff_allowed("co-acme", Some(&held), Some("u-1"), true));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&held), Some("u-1"), false));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&held), None, true));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&held), Some("  "), true));
        let no_commerce = work(true, vec!["records.write".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-acme"));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&no_commerce), Some("u-1"), true));
        let no_sales = work(true, vec!["records.write".to_owned(), "commerce.read".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-acme"));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&no_sales), Some("u-1"), true));
        let expired = work(true, vec!["records.write".to_owned(), "commerce.read".to_owned(), "commerce.sales".to_owned()], vec!["marketing".to_owned()], Some(1), Some("co-acme"));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&expired), Some("u-1"), true));
        let no_module = work(true, vec!["records.write".to_owned(), "commerce.read".to_owned(), "commerce.sales".to_owned()], Vec::new(), Some(i64::MAX / 2), Some("co-acme"));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&no_module), Some("u-1"), true));
        let stale_company = work(true, vec!["records.write".to_owned(), "commerce.read".to_owned(), "commerce.sales".to_owned()], vec!["marketing".to_owned()], Some(i64::MAX / 2), Some("co-south"));
        assert!(!super::candidate_handoff_allowed("co-acme", Some(&stale_company), Some("u-1"), true));
        assert!(!super::candidate_handoff_allowed("co-acme", None, Some("u-1"), true));
        let source = include_str!("sales.rs");
        let view_start = source.find("fn MarketingView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("erpx_marketing_product_ui::LeadCandidatesPanel"));
        assert!(view.contains("feature_lead_candidates::LeadCandidatePort("));
        assert!(view.contains("engagement.candidates.clone()"));
        assert!(view.contains("feature_lead_candidates::LeadCandidateHandoffPort("));
        assert!(view.contains("engagement.handoff.clone()"));
        assert!(view.contains("erpx_marketing_product_ui::CandidateAccess {"));
        assert!(view.contains("company_id: engagement_access.company_id.clone()"));
        assert!(view.contains("can_handoff: can_handoff"));
        assert!(view.contains("actor_id: actor_id"));
        assert!(view.contains("holding_slug: candidate_slug"));
        assert!(view.contains("let candidates_view = if reports_allowed {"));
        assert!(source.contains("handoff: http.clone(),"));
        assert!(source.contains("fn candidate_handoff_allowed("));
    }

    #[test]
    fn standalone_mounts_marketing_engagement_behind_the_gate_on_the_candidate_record() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount
            .find("HttpMarketingEngagementPort::new")
            .expect("engagement port");
        assert!(gate_at < port_at, "engagement port must build behind the gate");
        assert!(mount.contains("live_window_context(&scope.base, &scope.slug, &scope.headers)"));
        assert!(mount.contains("EngagementWrap::from_http(Arc::new("));
        assert!(mount.contains("erpx_ui::live_transport()"));
        let view_start = source.find("fn MarketingCandidateRecordView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("SalesMarketingCandidateRecord(port.0, slug.clone(), id.clone(), record_section)"));
        assert!(view.contains("erpx_marketing_product_ui::EngagementReportEntry"));
        assert!(view.contains("EngagementJourney::MarketingPanel"));
        assert!(source.contains("fn marketing_engagement_access("));
        assert!(source.contains("\"records.read\""));
        assert!(source.contains("\"records.write\""));
        assert!(source.contains("work.modules()"));
        assert!(source.contains("module == \"marketing\""));
        assert!(source.contains("work.company_id() == Some(company_id)"));
        assert!(source.contains("fn marketing_engagement_revoked("));
        assert!(view.contains("revoked: engagement_revoked"));
        assert!(view.contains("campaign_cost_port: campaign_cost_port"));
        assert!(view.contains("campaign_id: campaign_id"));
        assert!(view.contains("candidate_campaign(held, &id)"));
        assert!(view.contains("CostPort(engagement.cost.clone())"));
        assert!(view.contains("campaign_cost_allowed: bool"));
        assert!(view.contains("let cost_allowed = campaign_cost_allowed && !engagement_revoked && engagement_access.can_write;"));
        assert!(view.contains("match (campaign_id, cost_allowed)"));
        assert!(view.contains("(Some(campaign_id), true)"));
        assert!(source.contains("\"finance.read\""));
        assert!(source.contains("marketing_engagement_live(company_id, work)"));
    }

    #[test]
    fn standalone_mounts_marketing_assets_behind_the_gate_on_the_marketing_screen() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let asset_at = mount
            .find("HttpMarketingAssetPort::new")
            .expect("asset port");
        assert!(gate_at < asset_at, "asset port must build behind the gate");
        assert!(mount.contains("built.assets = Some(Arc::new("));
        assert!(mount.contains(".with_context(scope.context.clone())"));
        assert!(mount.contains("if let Some(user_id) = &scope.user"));
        assert!(mount.contains("asset_port = asset_port.with_actor(user_id.clone())"));
        assert!(source.contains("assets: None"));
        let view_start = source.find("fn MarketingView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("SalesMarketing(port.0, slug, on_open_campaign)"));
        assert!(view.contains("on_open_campaign: Option<Callback<String>>"));
        assert!(view.contains("engagement.assets.clone()"));
        assert!(view.contains("erpx_marketing_product_ui::MarketingAssetsPanel"));
        assert!(view.contains("erpx_marketing_product_ui::AssetPort(held)"));
        assert!(!view.contains("MarketingAssetPort::list_assets(&*held)"));
        assert!(view.contains("!engagement_revoked && engagement_access.can_read"));
        assert!(view.contains("let can_write = !engagement_revoked && engagement_access.can_write;"));
        assert!(view.contains("let create_allowed = reports_allowed && can_write;"));
        assert!(view.contains("let campaign_create_view = if create_allowed {"));
        assert!(!view.contains("if allowed && can_write"));
        assert!(view.contains("can_write: can_write"));
        assert!(view.contains("selected_asset: selected_asset"));
        assert!(mount.contains("MarketingView { port: view.clone(), engagement: engagement.clone(), engagement_access: engagement_access.clone(), engagement_revoked: engagement_revoked, slug: slug.clone(), selected_asset: selected_asset, on_open_campaign: Some(on_open_campaign), actor_id: actor_id, can_handoff: can_handoff }"));
    }

    #[test]
    fn marketing_asset_from_route_binds_only_the_scoped_marketing_list_route() {
        for raw in [
            "/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/branches/main/customers-sales/marketing?branchId=main&assetId=asset-1",
            "/holdings/acme/departments/ops/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/branches/main/departments/ops/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/marketing?assetId=asset-1",
            "/holdings/acme/branches/main/marketing?assetId=asset-1",
            "/dom/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/blitz/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/dom/holdings/acme/branches/main/customers-sales/marketing?branchId=main&assetId=asset-1",
            "/blitz/holdings/acme/departments/ops/marketing?assetId=asset-1",
            "/marketing?assetId=asset-1",
            "/dom/marketing?assetId=asset-1",
            "/blitz/marketing?assetId=asset-1",
        ] {
            assert_eq!(
                super::marketing_asset_from_route("acme", raw),
                Some(Some("asset-1".to_owned())),
                "{raw}"
            );
        }
        assert_eq!(
            super::marketing_asset_from_route("", "/marketing?assetId=asset-1"),
            Some(Some("asset-1".to_owned()))
        );
        assert_eq!(
            super::marketing_asset_from_route("", "/dom/marketing?assetId=asset-1"),
            Some(Some("asset-1".to_owned()))
        );
        assert_eq!(
            super::marketing_asset_from_route("", "/blitz/marketing?assetId=asset-1"),
            Some(Some("asset-1".to_owned()))
        );
        assert_eq!(
            super::marketing_asset_from_route(
                "acme",
                "/holdings/acme/customers-sales/marketing?assetId=a%201",
            ),
            Some(Some("a 1".to_owned()))
        );
        assert_eq!(
            super::marketing_asset_from_route(
                "acme",
                "/holdings/acme/customers-sales/marketing?assetId=a+b",
            ),
            Some(Some("a b".to_owned()))
        );
        for raw in [
            "/holdings/other/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/customers-sales/other?assetId=asset-1",
            "/holdings/acme/customers-sales/marketing/cand-1/overview?assetId=asset-1",
            "/holdings/acme/@record/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/branches/main/customers-sales/marketing?branchId=other&assetId=asset-1",
            "/holdings/acme/customers-sales/marketing?assetId=",
            "/holdings/acme/customers-sales/marketing?assetId=a%01b",
            "/holdings/acme/customers-sales/marketing?assetId=a1&assetId=a2",
            "/holdings/acme/customers-sales/marketing?assetId=a1&%61ssetId=a2",
            "/holdings/acme/customers-sales/marketing?assetId=%zz",
        ] {
            assert_eq!(
                super::marketing_asset_from_route("acme", raw),
                Some(None),
                "{raw}"
            );
        }
        for raw in [
            "/dom/dom/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/blitz/blitz/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/dom/blitz/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/blitz/dom/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/dom/dom/marketing?assetId=asset-1",
            "/dom/blitz/marketing?assetId=asset-1",
            "/domx/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/blitzx/holdings/acme/customers-sales/marketing?assetId=asset-1",
            "/dom/holdings/other/customers-sales/marketing?assetId=asset-1",
            "/blitz/holdings/ACME/customers-sales/marketing?assetId=asset-1",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?assetId=asset-1",
        ] {
            assert_eq!(
                super::marketing_asset_from_route("acme", raw),
                Some(None),
                "{raw}"
            );
        }
        for slug in ["ACME", "ac.me", "ac me", "ac/me"] {
            assert_eq!(
                super::marketing_asset_from_route(slug, "/marketing?assetId=asset-1"),
                Some(None),
                "{slug}"
            );
            assert_eq!(
                super::marketing_asset_from_route(slug, "/dom/marketing?assetId=asset-1"),
                Some(None),
                "{slug}"
            );
        }
        let oversized = format!(
            "/holdings/acme/customers-sales/marketing?assetId={}",
            "x".repeat(201)
        );
        assert_eq!(
            super::marketing_asset_from_route("acme", &oversized),
            Some(None)
        );
        assert_eq!(
            super::marketing_asset_from_route(
                "acme",
                "/holdings/acme/customers-sales/marketing"
            ),
            None
        );
        assert_eq!(
            super::marketing_asset_from_route(
                "acme",
                "/holdings/acme/customers-sales/marketing?kind=marketing"
            ),
            None
        );
    }

    #[test]
    fn marketing_selected_asset_defaults_to_no_selection_on_invalid_or_without_read() {
        let valid = "/holdings/acme/customers-sales/marketing?assetId=asset-1";
        assert_eq!(
            super::marketing_selected_asset("acme", Some(valid), true).as_deref(),
            Some("asset-1")
        );
        assert_eq!(
            super::marketing_selected_asset(
                "acme",
                Some("/dom/holdings/acme/customers-sales/marketing?assetId=asset-1"),
                true,
            )
            .as_deref(),
            Some("asset-1")
        );
        assert_eq!(
            super::marketing_selected_asset(
                "acme",
                Some("/blitz/holdings/acme/customers-sales/marketing?assetId=asset-1"),
                false,
            ),
            None
        );
        for raw in [
            "/holdings/other/customers-sales/marketing?assetId=asset-1",
            "/holdings/acme/customers-sales/marketing?assetId=a1&assetId=a2",
            "/holdings/acme/customers-sales/marketing?assetId=%zz",
            "/holdings/acme/customers-sales/marketing?assetId=",
        ] {
            assert_eq!(
                super::marketing_selected_asset("acme", Some(raw), true).as_deref(),
                Some(""),
                "{raw}"
            );
        }
        assert_eq!(
            super::marketing_selected_asset(
                "acme",
                Some("/holdings/acme/customers-sales/marketing"),
                true,
            ),
            None
        );
        assert_eq!(super::marketing_selected_asset("acme", None, true), None);
        assert_eq!(
            super::marketing_selected_asset("acme", Some(valid), false),
            None
        );
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("marketing_selected_asset(\n        &slug,"));
        assert!(mount.contains("selected_asset: marketing_selected"));
        let view_start = source.find("fn MarketingView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("selected_asset: selected_asset"));
        assert!(!view.contains("selected_asset: None"));
    }

    #[test]
    fn standalone_mounts_crm_marketing_reports_behind_the_gate_on_the_marketing_screen() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port_at = mount.find("HttpCrmPort::new").expect("crm port");
        assert!(gate_at < port_at, "crm port must build behind the gate");
        assert!(mount.contains("built.reports = Some(Arc::new(crm_port));"));
        assert!(mount.contains("crm_port = crm_port.with_context_user(user_id.clone())"));
        assert!(mount.contains("crm_port = crm_port.with_user_scope(user_id, &[scope.context.company().to_owned()]);"));
        assert!(source.contains("reports: None"));
        let view_start = source.find("fn MarketingView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("SalesMarketing(port.0, slug, on_open_campaign)"));
        assert!(view.contains("on_open_campaign: Option<Callback<String>>"));
        assert!(view.contains("engagement.reports.clone()"));
        assert!(view.contains("let reports_allowed = !engagement_revoked && engagement_access.can_read;"));
        assert!(view.contains("Some(held) if reports_allowed"));
        assert!(view.contains("MarketingReportsPanel(held, slug.clone())"));
        assert!(view.contains("erpx_marketing_product_ui::MarketingAssetsPanel"));
        assert!(mount.contains("MarketingView { port: view.clone(), engagement: engagement.clone(), engagement_access: engagement_access.clone(), engagement_revoked: engagement_revoked, slug: slug.clone(), selected_asset: selected_asset, on_open_campaign: Some(on_open_campaign), actor_id: actor_id, can_handoff: can_handoff }"));
    }

    #[test]
    fn candidate_campaign_uses_only_the_unique_candidate_attribution() {
        fn row(id: &str, campaign: Option<&str>) -> erpx_marketing_product_ui::CandidateRow {
            let mut attribution = std::collections::BTreeMap::new();
            if let Some(campaign) = campaign {
                attribution.insert("campaignId".to_owned(), campaign.to_owned());
            }
            erpx_marketing_product_ui::CandidateRow {
                id: id.to_owned(),
                status: "pending".to_owned(),
                version: 1,
                form_id: "form-1".to_owned(),
                form_version: 1,
                form_name: "Quote form".to_owned(),
                branch_id: "main".to_owned(),
                department_id: None,
                contact_name: "Som Chai".to_owned(),
                contact_detail: "som@test.example".to_owned(),
                consent_evidence: "consented".to_owned(),
                attribution,
                brief: "wants a quote".to_owned(),
                created_by: "creator-1".to_owned(),
                created_at: 1,
                updated_at: 1,
                crm_lead_id: None,
            }
        }
        let rows = vec![
            row("cand-1", Some("camp-1")),
            row("cand-2", Some("camp-2")),
        ];
        assert_eq!(
            super::candidate_campaign(&rows, "cand-1").as_deref(),
            Some("camp-1")
        );
        assert_eq!(super::candidate_campaign(&rows, "cand-9"), None);
        let attributed = vec![row("cand-1", None), row("cand-2", Some("camp-2"))];
        assert_eq!(super::candidate_campaign(&attributed, "cand-1"), None);
        let duplicated = vec![
            row("cand-1", Some("camp-1")),
            row("cand-1", Some("camp-1")),
        ];
        assert_eq!(super::candidate_campaign(&duplicated, "cand-1"), None);
        let duplicated_bare = vec![row("cand-1", None), row("cand-1", Some("camp-1"))];
        assert_eq!(super::candidate_campaign(&duplicated_bare, "cand-1"), None);
        for campaign in [" camp-1", "camp-1 ", "camp\n1", ""] {
            let held = vec![row("cand-1", Some(campaign))];
            assert_eq!(super::candidate_campaign(&held, "cand-1"), None, "{campaign:?}");
        }
        let long = vec![row("cand-1", Some(&"c".repeat(201)))];
        assert_eq!(super::candidate_campaign(&long, "cand-1"), None);
    }

    #[test]
    fn canonical_holding_service_catalogue_opens_the_scoped_screen_and_record_slot_is_empty() {
        for raw in [
            "/holdings/acme/customers-sales/sales/settings/services",
            "/holdings/acme/customers-sales/sales/settings/services?view=services",
            "/holdings/acme/branches/main/customers-sales/sales/settings/services",
            "/holdings/acme/departments/ops/customers-sales/sales/settings/services",
            "/holdings/acme/branches/main/departments/ops/customers-sales/sales/settings/services",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::List(Screen::Services),
                "{raw}"
            );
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
            "/holdings/acme/@record/customers-sales/sales/settings/services",
            "/holdings/acme/branches/main/@record/customers-sales/sales/settings/services",
            "/holdings/acme/departments/ops/@record/customers-sales/sales/settings/services",
            "/holdings/acme/branches/main/departments/ops/@record/customers-sales/sales/settings/services",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
            assert_eq!(path_slug(raw).as_deref(), Some("acme"), "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &Entry::List(Screen::Services)),
            Some((Screen::Services, None))
        );
        assert_eq!(
            follow(
                &Entry::List(Screen::Services),
                &Entry::List(Screen::Services)
            ),
            None
        );
    }

    #[test]
    fn canonical_holding_service_catalogue_fails_closed_on_bad_slug_or_scope() {
        for raw in [
            "/holdings/other/customers-sales/sales/settings/services",
            "/holdings/ACME/customers-sales/sales/settings/services",
            "/holdings/acme/bogus/customers-sales/sales/settings/services",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/services",
            "/holdings/acme/departments/ops/extra/customers-sales/sales/settings/services",
            "/holdings/acme/customers-sales/sales/settings/services/extra",
            "/holdings/acme/customers-sales/sales/settings/services/overview",
            "/holdings/acme/customers-sales/sales/settings/services/",
            "/holdings/acme/customers-sales/sales/settings/servicesx",
            "/holdings/acme/customers-sales/sales/settingsx/services",
            "/holdings/acme/customers-sales/sales/settings/%73ervices",
            "/holdings/acme/customers-sales/sales/settings/services?recordSection=overview",
            "/holdings/acme/customers-sales/sales/settings/services?%72ecordSection=overview",
            "/holdings/other/@record/customers-sales/sales/settings/services",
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
                Some("/holdings/other/customers-sales/sales/settings/services")
            ),
            None
        );
        for raw in [
            "/holdings/ACME/customers-sales/sales/settings/services",
            "/holdings/acme/bogus/customers-sales/sales/settings/services",
            "/holdings/acme/branches/Main/customers-sales/sales/settings/services",
            "/holdings/acme/customers-sales/sales/settings/services/extra",
            "/holdings/acme/customers-sales/sales/settings/%73ervices",
        ] {
            assert_eq!(holding_slug("", Some(raw)), None, "{raw}");
            assert_eq!(path_slug(raw), None, "{raw}");
        }
        let bad = entry_for(
            "acme",
            Some("/holdings/other/customers-sales/sales/settings/services".to_owned()),
        );
        assert_eq!(follow(&Entry::Nav, &bad), None);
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
    fn campaign_sources_reopen_on_native_uses_rust_state_not_a_browser_link() {
        assert!(Screen::all().contains(&Screen::CampaignSources));
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/camp-1/overview"
                        .to_owned()
                )
            ),
            Entry::Link(Link::CampaignSources("camp-1".to_owned(), String::new()))
        );
        let source = include_str!("sales.rs");
        let synth_start = source.find("fn synthesized_route").expect("synth route");
        let synth_rest = &source[synth_start..];
        let synth_end = synth_rest.find("fn lookup(").expect("lookup");
        let synth = &synth_rest[..synth_end];
        assert!(synth.contains("ERPX_SALES_CAMPAIGN_ID"));
        assert!(synth.contains(
            "/holdings/{slug}/@record/customers-sales/marketing/records/marketing_campaign_sources/{id}/overview"
        ));
        let body_start = source.find("fn SalesBody(").expect("body");
        let body_rest = &source[body_start..];
        let body_end = body_rest.find("#[cfg(test)]").expect("tests");
        let body = &body_rest[..body_end];
        assert!(body.contains("let mut campaigns_text = use_signal"));
        assert!(body.contains("let mut campaigns_pick = use_signal"));
        assert!(body.contains("campaigns_text.set(id.clone());"));
        assert!(body.contains("campaigns_source.set(String::new());"));
        assert!(body.contains("campaigns_pick.set(None);"));
        assert!(body.contains(
            "lookup(\"Campaign sources\", \"Open campaign sources\", campaigns_text, campaigns_pick)"
        ));
        assert!(body.contains("CampaignSourcesRecordView { port: view.clone(), slug: slug.clone(), id: id.clone(), source: open_campaigns_source.clone() }"));
        assert!(!body.contains("Open a campaign sources record from a marketing link."));
        assert!(body.contains("let on_open_campaign = Callback::new(move |campaign_id: String|"));
        assert!(body.contains("if valid_campaign_id(&campaign_id)"));
        assert!(body.contains("text.set(campaign_id.clone());"));
        assert!(body.contains("source.set(String::new());"));
        assert!(body.contains("picked.set(Some(campaign_id));"));
        assert!(body.contains("current_screen.set(Screen::CampaignSources);"));
        assert!(body.contains("on_open_campaign: Some(on_open_campaign)"));
        assert!(body.contains("Choose a campaign in Marketing to open its sources record, or enter a campaign id here."));
        let view_start = source.find("fn MarketingView").expect("view");
        let view_rest = &source[view_start..];
        let view_end = view_rest.find("#[component]").expect("next view");
        let view = &view_rest[..view_end];
        assert!(view.contains("let mut marketing_revision = use_signal"));
        assert!(view.contains("key: \"marketing-list-{marketing_list_revision}\""));
        assert!(view.contains("MarketingCampaignCreatePanel(engagement.campaign.clone(), campaign_slug, Some(on_created))"));
        assert!(view.contains("let create_allowed = reports_allowed && can_write;"));
        assert!(view.contains("on_open_campaign: Option<Callback<String>>"));
        assert!(view.contains("SalesMarketing(port.0, slug, on_open_campaign)"));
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
    fn scoped_holding_quote_customer_and_marketing_links_open_matching_records() {
        let quote = Entry::Link(Link::Quote("q1".to_owned()));
        let customer =
            Entry::Link(Link::Customer("party-1".to_owned(), "history".to_owned()));
        for scope in [
            "",
            "/branches/main",
            "/departments/sales",
            "/branches/main/departments/sales",
            "/@record",
            "/branches/main/@record",
            "/departments/sales/@record",
            "/branches/main/departments/sales/@record",
        ] {
            let base = format!("/holdings/acme{scope}/customers-sales/sales/documents/quote/q1");
            assert_eq!(entry_for("acme", Some(base.clone())), quote, "{base}");
            assert_eq!(
                entry_for("acme", Some(format!("{base}/overview"))),
                quote,
                "{base}"
            );
            assert_eq!(path_slug(&base).as_deref(), Some("acme"), "{base}");
            assert_eq!(
                holding_slug("", Some(&base)),
                Some("acme".to_owned()),
                "{base}"
            );
            let list = format!("/holdings/acme{scope}/customers-sales/sales/documents/quote");
            assert_eq!(
                entry_for("acme", Some(list.clone())),
                Entry::List(Screen::Quotes),
                "{list}"
            );
            let directory =
                format!("/holdings/acme{scope}/customers-sales/customers/directory/party-1/history");
            assert_eq!(
                entry_for("acme", Some(directory.clone())),
                customer,
                "{directory}"
            );
            assert_eq!(path_slug(&directory).as_deref(), Some("acme"), "{directory}");
            assert_eq!(
                holding_slug("", Some(&directory)),
                Some("acme".to_owned()),
                "{directory}"
            );
            let marketing =
                format!("/holdings/acme{scope}/customers-sales/marketing/cand-1/overview");
            assert_eq!(
                entry_for("acme", Some(marketing.clone())),
                Entry::Link(Link::MarketingCandidate(
                    "cand-1".to_owned(),
                    "overview".to_owned()
                )),
                "{marketing}"
            );
            assert_eq!(path_slug(&marketing).as_deref(), Some("acme"), "{marketing}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/customers-sales/customers/directory".to_owned())
            ),
            Entry::List(Screen::Customers)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/branches/main/@record/customers-sales/customers/directory"
                        .to_owned()
                )
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/departments/sales/customers-sales/customers/directory".to_owned())
            ),
            Entry::List(Screen::Customers)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/customers-sales".to_owned())
            ),
            Entry::List(Screen::Home)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/branches/main/customers-sales/sales/documents".to_owned())
            ),
            Entry::Nav
        );
    }

    #[test]
    fn scoped_holding_quote_customer_and_marketing_links_fail_closed() {
        for raw in [
            "/holdings/other/branches/main/customers-sales/sales/documents/quote/q1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/history",
            "/holdings/acme/branches//customers-sales/sales/documents/quote/q1/overview",
            "/holdings/acme/bogus/customers-sales/sales/documents/quote/q1/overview",
            "/holdings/acme/departments/sales/branches/main/customers-sales/sales/documents/quote/q1/overview",
            "/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/overview?recordSection=history",
            "/holdings/other/branches/main/customers-sales/customers/directory/party-1/overview",
            "/holdings/acme/branches/main/customers-sales/customers/directory/party-1/bogus",
            "/holdings/acme/branches//customers-sales/customers/directory/party-1/overview",
            "/holdings/other/departments/sales/customers-sales/marketing/cand-1/overview",
            "/holdings/acme/branches/main/customers-sales/marketing/cand-1/history",
            "/holdings/acme/branches/main/customers-sales/marketing/cand-1/overview?recordSection=overview",
            "/holdings/acme/bogus/customers-sales/marketing/cand-1/overview",
            "/holdings/other/branches/main/customers-sales",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            holding_slug(
                "",
                Some("/holdings/other/branches/main/customers-sales/sales/documents/quote/q1/overview")
            ),
            Some("other".to_owned())
        );
        assert_eq!(
            holding_slug(
                "acme",
                Some("/holdings/other/branches/main/customers-sales/customers/directory/party-1/overview")
            ),
            None
        );
        assert_eq!(
            path_slug("/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/overview")
                .as_deref(),
            Some("acme")
        );
        let scoped = entry_for(
            "acme",
            Some("/holdings/acme/branches/main/customers-sales/sales/documents/quote/q1/overview".to_owned()),
        );
        let bad = entry_for(
            "acme",
            Some("/holdings/other/branches/main/customers-sales/sales/documents/quote/q1/overview".to_owned()),
        );
        assert_eq!(follow(&scoped, &bad), None);
        assert_eq!(follow(&Entry::Nav, &bad), None);
    }

    #[test]
    fn renderer_prefixed_marketing_candidate_record_opens_and_fails_closed() {
        let link = Entry::Link(Link::MarketingCandidate(
            "cand-1".to_owned(),
            "overview".to_owned(),
        ));
        for prefix in ["/dom", "/blitz"] {
            for scope in [
                "",
                "/branches/main",
                "/departments/sales",
                "/branches/main/departments/sales",
                "/@record",
                "/branches/main/@record",
            ] {
                let raw = format!(
                    "{prefix}/holdings/acme{scope}/customers-sales/marketing/cand-1/overview?product=sales"
                );
                assert_eq!(entry_for("acme", Some(raw.clone())), link, "{raw}");
                assert_eq!(path_slug(&raw).as_deref(), Some("acme"), "{raw}");
                assert_eq!(
                    holding_slug("acme", Some(&raw)),
                    Some("acme".to_owned()),
                    "{raw}"
                );
                let bare = format!(
                    "{prefix}/holdings/acme{scope}/customers-sales/marketing/cand-1?product=sales"
                );
                assert_eq!(entry_for("acme", Some(bare.clone())), link, "{bare}");
            }
        }
        for raw in [
            "/dom/holdings/other/customers-sales/marketing/cand-1/overview?product=sales",
            "/blitz/holdings/other/branches/main/customers-sales/marketing/cand-1/overview",
            "/dom/holdings/acme/customers-sales/marketing/cand%2D1/overview?product=sales",
            "/dom/holdings/acme/customers-sales/marketing/has space/overview",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/history?product=sales",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/Overview",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview/extra",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview?recordSection=overview",
            "/blitz/holdings/acme/customers-sales/marketing/cand-1/overview?%72ecordSection=overview",
            "/dom/holdings/acme/customers-sales/marketing/cand-1/overview#recordSection=overview",
            "/dom/holdings/acme/bogus/customers-sales/marketing/cand-1/overview",
            "/blitz/holdings/acme/bogus/customers-sales/marketing/cand-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        for prefix in ["/dom", "/blitz"] {
            let raw = format!(
                "{prefix}/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/src-1/overview?source=web"
            );
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Link(Link::CampaignSources(
                    "src-1".to_owned(),
                    "web".to_owned()
                )),
                "{raw}"
            );
            let denied = format!(
                "{prefix}/holdings/acme/@record/customers-sales/marketing/records/marketing_campaign_sources/src-1/overview?source=web&recordSection=overview"
            );
            assert_eq!(
                entry_for("acme", Some(denied.clone())),
                Entry::Unavailable,
                "{denied}"
            );
        }
        assert_eq!(
            holding_slug(
                "acme",
                Some("/dom/holdings/other/customers-sales/marketing/cand-1/overview")
            ),
            None
        );
        for raw in [
            "/dom/dom/holdings/acme/customers-sales/marketing/cand-1/overview?product=sales",
            "/blitz/dom/holdings/acme/customers-sales/marketing/cand-1/overview",
            "/dombook/holdings/acme/customers-sales/marketing/cand-1/overview",
            "/dom/holdings/acme/customers-sales/marketing",
            "/dom/holdings/acme/customers-sales/sales/documents/quote/q1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            path_slug("/dom/holdings/acme/customers-sales/marketing"),
            None
        );
    }

    #[test]
    fn bare_customers_sales_roots_open_home_and_customers_list() {
        for scope in [
            "",
            "/branches/main",
            "/departments/sales",
            "/branches/main/departments/sales",
        ] {
            let root = format!("/holdings/acme{scope}/customers-sales");
            assert_eq!(
                entry_for("acme", Some(root.clone())),
                Entry::List(Screen::Home),
                "{root}"
            );
            assert_eq!(path_slug(&root).as_deref(), Some("acme"), "{root}");
            assert_eq!(
                holding_slug("", Some(&root)),
                Some("acme".to_owned()),
                "{root}"
            );
            let customers = format!("{root}/customers");
            assert_eq!(
                entry_for("acme", Some(customers.clone())),
                Entry::List(Screen::Customers),
                "{customers}"
            );
            assert_eq!(
                path_slug(&customers).as_deref(),
                Some("acme"),
                "{customers}"
            );
            assert_eq!(
                holding_slug("", Some(&customers)),
                Some("acme".to_owned()),
                "{customers}"
            );
            assert_eq!(
                entry_for(
                    "acme",
                    Some(format!("{customers}?tab=activity&x=1"))
                ),
                Entry::List(Screen::Customers),
                "{customers}"
            );
        }
        for raw in [
            "/holdings/acme/@record/customers-sales",
            "/holdings/acme/branches/main/@record/customers-sales",
            "/holdings/acme/@record/customers-sales/customers",
            "/holdings/acme/branches/main/@record/customers-sales/customers",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/holdings/other/customers-sales",
            "/holdings/other/customers-sales/customers",
            "/holdings/acme/customers-sales?recordSection=overview",
            "/holdings/acme/customers-sales/customers?recordSection=history",
            "/holdings/acme/bogus/customers-sales",
            "/holdings/acme/bogus/customers-sales/customers",
            "/holdings/acme/branches//customers-sales/customers",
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
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales".to_owned())
            ),
            Entry::List(Screen::Home)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fcustomers".to_owned())
            ),
            Entry::List(Screen::Customers)
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2F%40record%2Fcustomers-sales".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/holdings/acme/customers-sales".to_owned()))
            ),
            Some((Screen::Home, None))
        );
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for(
                    "acme",
                    Some("/holdings/acme/customers-sales/customers".to_owned())
                )
            ),
            Some((Screen::Customers, None))
        );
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
    fn standalone_mounts_customer_duplicate_record_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerDuplicateRecordView {").expect("mounted view");
        assert!(gate_at < at, "CustomerDuplicateRecordView must mount behind the gate");
        assert_eq!(Screen::CustomerDuplicate.key(), "sal-customer-duplicate");
        assert_eq!(Screen::CustomerDuplicate.label(), "Duplicate customer review");
        assert!(!Screen::all().contains(&Screen::CustomerDuplicate));
        assert!(source.contains("SalesCustomerDuplicateRecord(port.0, slug, id, record_section)"));
    }

    #[test]
    fn standalone_mounts_customer_access_record_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerAccessRecordView {").expect("mounted view");
        assert!(gate_at < at, "CustomerAccessRecordView must mount behind the gate");
        assert_eq!(Screen::CustomerAccess.key(), "sal-customer-access");
        assert_eq!(Screen::CustomerAccess.label(), "Customer access review");
        assert!(!Screen::all().contains(&Screen::CustomerAccess));
        assert!(source.contains("SalesCustomerAccessRecord(port.0, slug, id, record_section)"));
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
    fn standalone_mounts_customer_duplicate_reviews_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerDuplicateReviewsView {").expect("mounted view");
        assert!(gate_at < at, "CustomerDuplicateReviewsView must mount behind the gate");
        assert_eq!(Screen::CustomerDuplicateReviews.key(), "sal-customer-duplicate-reviews");
        assert_eq!(Screen::CustomerDuplicateReviews.label(), "Customer duplicate reviews");
        assert!(Screen::all().contains(&Screen::CustomerDuplicateReviews));
        assert!(source.contains("SalesCustomerDuplicateReviews(port.0, slug)"));
    }

    #[test]
    fn standalone_mounts_customer_contacts_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("CustomerContactsView {").expect("mounted view");
        assert!(gate_at < at, "CustomerContactsView must mount behind the gate");
        assert_eq!(Screen::CustomerContacts.key(), "sal-customer-contacts");
        assert_eq!(Screen::CustomerContacts.label(), "Contacts");
        assert!(!Screen::all().contains(&Screen::CustomerContacts));
        assert!(source.contains("SalesCustomerContacts(port.0, slug)"));
    }

    #[test]
    fn standalone_mounts_ecommerce_records_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in ["EcommerceListingView", "EcommerceCartView", "EcommerceChannelView"] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::EcommerceListing.key(), "sal-ecommerce-listing");
        assert_eq!(Screen::EcommerceListing.label(), "Ecommerce listing");
        assert_eq!(Screen::EcommerceCart.key(), "sal-ecommerce-cart");
        assert_eq!(Screen::EcommerceCart.label(), "Ecommerce cart");
        assert_eq!(Screen::EcommerceChannel.key(), "sal-ecommerce-channel");
        assert_eq!(Screen::EcommerceChannel.label(), "Ecommerce channel");
        assert!(mount.contains("erpx_sales_product_ui::screens::EcommerceListingRecord") || source.contains("EcommerceListingRecord(port.0, slug, id)"));
        assert!(source.contains("EcommerceCartRecord(port.0, slug, id)"));
        assert!(source.contains("EcommerceChannelRecord(port.0, slug, id)"));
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
        assert!(mount.contains("SalesBody { key: \"{tenant}\", port: Port(port), slug: slug, entry: entry, role: RoleWrap(role_port), company: context.company().to_owned(), engagement: engagement_port, engagement_access: engagement_access, engagement_revoked: engagement_revoked, campaign_cost_allowed: cost_allowed, selected_asset: marketing_selected, actor_id: actor_id, can_handoff: can_handoff }"));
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

    struct UnusedRolePort;

    impl RolePort for UnusedRolePort {
        fn list(&self) -> Result<RoleList, RoleError> {
            Err(RoleError::Malformed("unused in test".to_owned()))
        }

        fn select(
            &self,
            _id: &str,
            _version: i64,
            _revision: i64,
        ) -> Result<crate::role_choice::Selected, RoleError> {
            Err(RoleError::Malformed("unused in test".to_owned()))
        }
    }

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
            } else if url.ends_with("/commerce/orders/o1") {
                Ok(erpx_client::TransportResponse {
                    status: 200,
                    body: r#"{"data":{"order":{"kind":"sales","id":"o1","number":"SO-ONE","company_id":"co-northstar","branch_id":"main","department_id":"ops","party_id":"party-1","party_name":"Party One","currency":"THB","state":"converted","version":1,"subtotal_minor":100,"tax_minor":0,"order_date":"2026-01-01","due_date":"2026-01-02","note":"","discount_approval_required":0},"lines":[{"id":"line-1","product_id":"prod-1","tax_bps":0,"sku":"SKU-1","description":"Widget","quantity_milli":1000,"fulfilled_milli":0,"price_minor":100,"subtotal_minor":100,"tax_minor":0,"ordinal":1,"item_type":"stock","unit":"pcs"}]}}"#.to_owned(),
                })
            } else if url.ends_with("/commerce/orders/o2") {
                Ok(erpx_client::TransportResponse {
                    status: 200,
                    body: r#"{"data":{"order":{"kind":"sales","id":"o2","number":"SO-TWO","company_id":"co-northstar","branch_id":"main","department_id":"ops","party_id":"party-1","party_name":"Party One","currency":"THB","state":"converted","version":1,"subtotal_minor":100,"tax_minor":0,"order_date":"2026-01-01","due_date":"2026-01-02","note":"","discount_approval_required":0},"lines":[{"id":"line-1","product_id":"prod-1","tax_bps":0,"sku":"SKU-1","description":"Widget","quantity_milli":1000,"fulfilled_milli":0,"price_minor":100,"subtotal_minor":100,"tax_minor":0,"ordinal":1,"item_type":"stock","unit":"pcs"}]}}"#.to_owned(),
                })
            } else if url.ends_with("/ecommerce/carts/cart-1") {
                Ok(erpx_client::TransportResponse {
                    status: 200,
                    body: r#"{"context":{"userId":"user-1","companyId":"co-northstar","assignmentId":"as-7","revision":4,"assignmentVersion":2,"branchSlug":"main","branchId":"branch-main","departmentSlug":"ops","departmentId":"dept-ops"},"data":{"id":"cart-1","companyId":"co-northstar","branchId":"branch-main","departmentId":"dept-ops","channelId":"chan-1","partyId":"party-1","warehouseId":"wh-1","currency":"THB","status":"open","version":2,"lines":[{"id":"line-1","listingId":"lst-1","listingVersion":3,"productId":"prod-cart-1","quantityMilli":1500,"priceMinor":2500,"ordinal":0}]}}"#.to_owned(),
                })
            } else if url.ends_with("/ecommerce/carts/cart-2") {
                Ok(erpx_client::TransportResponse {
                    status: 200,
                    body: r#"{"context":{"userId":"user-1","companyId":"co-northstar","assignmentId":"as-7","revision":4,"assignmentVersion":2,"branchSlug":"main","branchId":"branch-main","departmentSlug":"ops","departmentId":"dept-ops"},"data":{"id":"cart-2","companyId":"co-northstar","branchId":"branch-main","departmentId":"dept-ops","channelId":"chan-1","partyId":"party-1","warehouseId":"wh-1","currency":"THB","status":"open","version":2,"lines":[{"id":"line-1","listingId":"lst-2","listingVersion":3,"productId":"prod-cart-2","quantityMilli":1500,"priceMinor":2500,"ordinal":0}]}}"#.to_owned(),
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
        role: RoleWrap,
        company: String,
        engagement: EngagementWrap,
        engagement_access: erpx_marketing_product_ui::EngagementAccess,
        engagement_revoked: bool,
    }

    fn second_window_root(props: SecondWindowProps) -> Element {
        rsx! {
            SalesBody { port: props.port, slug: props.slug, entry: props.entry, role: props.role, company: props.company, engagement: props.engagement, engagement_access: props.engagement_access, engagement_revoked: props.engagement_revoked, campaign_cost_allowed: false, selected_asset: None, actor_id: None, can_handoff: false }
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
                engagement: EngagementWrap::from_http(Arc::new(
                    erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                        "https://api.example.test",
                        "northstar",
                        Vec::new(),
                        stub.clone(),
                    ),
                )),
                engagement_access: erpx_marketing_product_ui::EngagementAccess {
                    company_id: "co-northstar".to_owned(),
                    can_read: false,
                    can_write: false,
                },
                engagement_revoked: false,
                port: Port(Arc::new(http)),
                slug,
                entry,
                role: RoleWrap(Arc::new(UnusedRolePort)),
                company: "co-northstar".to_owned(),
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
                engagement: EngagementWrap::from_http(Arc::new(
                    erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                        "https://api.example.test",
                        "acme",
                        Vec::new(),
                        stub.clone(),
                    ),
                )),
                engagement_access: erpx_marketing_product_ui::EngagementAccess {
                    company_id: "co-acme".to_owned(),
                    can_read: false,
                    can_write: false,
                },
                engagement_revoked: false,
                port: Port(Arc::new(http)),
                slug: "acme".to_owned(),
                entry,
                role: RoleWrap(Arc::new(UnusedRolePort)),
                company: "co-acme".to_owned(),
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
                    engagement: EngagementWrap::from_http(Arc::new(
                        erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                            "https://api.example.test",
                            "northstar",
                            Vec::new(),
                            stub.clone(),
                        ),
                    )),
                    engagement_access: erpx_marketing_product_ui::EngagementAccess {
                        company_id: "co-northstar".to_owned(),
                        can_read: false,
                        can_write: false,
                    },
                    engagement_revoked: false,
                    port: Port(Arc::new(http)),
                    slug,
                    entry,
                    role: RoleWrap(Arc::new(UnusedRolePort)),
                    company: "co-northstar".to_owned(),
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
                engagement: EngagementWrap::from_http(Arc::new(
                    erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                        "https://api.example.test",
                        "northstar",
                        Vec::new(),
                        stub.clone(),
                    ),
                )),
                engagement_access: erpx_marketing_product_ui::EngagementAccess {
                    company_id: "co-northstar".to_owned(),
                    can_read: false,
                    can_write: false,
                },
                engagement_revoked: false,
                port: Port(Arc::new(http)),
                slug,
                entry,
                role: RoleWrap(Arc::new(UnusedRolePort)),
                company: "co-northstar".to_owned(),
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

    #[derive(Clone, Props)]
    struct LiveEntryProps {
        port: Port,
        slug: String,
        initial: Entry,
        role: RoleWrap,
        company: String,
        engagement: EngagementWrap,
        engagement_access: erpx_marketing_product_ui::EngagementAccess,
        engagement_revoked: bool,
        live: Arc<Mutex<Option<Signal<Entry>>>>,
    }

    impl PartialEq for LiveEntryProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port
                && self.slug == other.slug
                && self.initial == other.initial
                && self.role == other.role
                && self.company == other.company
                && self.engagement == other.engagement
                && self.engagement_access == other.engagement_access
                && self.engagement_revoked == other.engagement_revoked
        }
    }

    fn live_entry_root(props: LiveEntryProps) -> Element {
        let entry = use_signal(|| props.initial.clone());
        {
            let mut held = props.live.lock().unwrap();
            if held.is_none() {
                *held = Some(entry);
            }
        }
        let current = entry.read().clone();
        rsx! {
            SalesBody { port: props.port.clone(), slug: props.slug.clone(), entry: current, role: props.role.clone(), company: props.company.clone(), engagement: props.engagement.clone(), engagement_access: props.engagement_access.clone(), engagement_revoked: props.engagement_revoked, campaign_cost_allowed: false, selected_asset: None, actor_id: None, can_handoff: false }
        }
    }

    fn pump_texts(dom: &mut VirtualDom) -> Vec<String> {
        let mut texts = Vec::new();
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn order_and_cart_id_change_on_mounted_route_refetches_new_record() {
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
            "northstar".to_owned(),
            Vec::new(),
            stub.clone(),
        )
        .with_context(context)
        .with_context_user("user-1");
        let live: Arc<Mutex<Option<Signal<Entry>>>> = Arc::new(Mutex::new(None));
        let mut dom = VirtualDom::new_with_props(
            live_entry_root,
            LiveEntryProps {
                port: Port(Arc::new(http)),
                slug: "northstar".to_owned(),
                initial: Entry::Link(Link::Order("o1".to_owned())),
                role: RoleWrap(Arc::new(UnusedRolePort)),
                company: "co-northstar".to_owned(),
                engagement: EngagementWrap::from_http(Arc::new(
                    erpx_marketing_product_ui::HttpMarketingEngagementPort::new(
                        "https://api.example.test",
                        "northstar",
                        Vec::new(),
                        stub.clone(),
                    ),
                )),
                engagement_access: erpx_marketing_product_ui::EngagementAccess {
                    company_id: "co-northstar".to_owned(),
                    can_read: false,
                    can_write: false,
                },
                engagement_revoked: false,
                live: live.clone(),
            },
        );
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        texts.extend(pump_texts(&mut dom));
        assert!(
            texts.iter().any(|text| text.contains("SO-ONE")),
            "{texts:?}"
        );
        let mut held = live
            .lock()
            .unwrap()
            .clone()
            .expect("live entry signal");
        held.set(Entry::Link(Link::Order("o2".to_owned())));
        let texts = pump_texts(&mut dom);
        assert!(
            texts.iter().any(|text| text.contains("SO-TWO")),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("SO-ONE")),
            "{texts:?}"
        );
        held.set(Entry::Link(Link::EcommerceCart("cart-1".to_owned())));
        let _ = pump_texts(&mut dom);
        held.set(Entry::Link(Link::EcommerceCart("cart-2".to_owned())));
        let texts = pump_texts(&mut dom);
        assert!(
            texts.iter().any(|text| text.contains("Ecommerce cart")),
            "{texts:?}"
        );
        assert!(
            texts.iter().any(|text| text.contains("prod-cart-2")),
            "{texts:?}"
        );
        assert!(
            !texts.iter().any(|text| text.contains("prod-cart-1")),
            "{texts:?}"
        );
        let urls = stub.0.lock().unwrap();
        assert!(
            urls.iter().any(|url| url.ends_with("/commerce/orders/o2")),
            "{urls:?}"
        );
        let cart1 = urls
            .iter()
            .position(|url| url.ends_with("/ecommerce/carts/cart-1"));
        let cart2 = urls
            .iter()
            .position(|url| url.ends_with("/ecommerce/carts/cart-2"));
        assert!(cart1.is_some(), "{urls:?}");
        assert!(cart2.is_some(), "{urls:?}");
        assert!(cart1 < cart2, "{urls:?}");
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Fsales";
        let role = Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/sales".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/sales".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(crate::role_choice::RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/holdings/%61cme/choose-work-role?companyId=co-acme&next={next}"),
            format!("/sales/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"
                ))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(crate::role_choice::RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/sales".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/choose-work-role?companyId=co-acme".to_owned()),
        );
        assert_eq!(follow(&role, &foreign), None);
        assert_eq!(
            follow(&role, &entry_for("acme", Some("/sales/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "sal-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
    }

    #[test]
    fn choose_work_role_choices_bind_trusted_company_revision_and_errors() {
        let option = |id: &str, version: i64, label: &str| crate::role_choice::RoleOption {
            id: id.to_owned(),
            version,
            label: label.to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        let list = RoleList {
            options: vec![
                option("as-1", 2, "Owner"),
                option("as-2", 0, "Stale"),
                option("as-3", 1, " "),
            ],
            revision: 7,
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            valid: true,
            company: "co-acme".to_owned(),
        };
        let choices = role_choices(&list, "co-acme", "/holdings/acme/sales");
        assert_eq!(choices.company_id, "co-acme");
        assert_eq!(choices.revision, 7);
        assert_eq!(choices.selected_id.as_deref(), Some("as-1"));
        assert_eq!(choices.target.as_deref(), Some("/holdings/acme/sales"));
        assert_eq!(choices.options.len(), 1);
        assert_eq!(choices.options[0].assignment_id, "as-1");
        assert_eq!(choices.options[0].assignment_version, 2);
        let foreign = role_choices(&list, "co-other", "/holdings/acme/sales");
        assert!(foreign.options.is_empty());
        assert_eq!(foreign.target, None);
        let revoked = RoleList {
            valid: false,
            ..list.clone()
        };
        let choices = role_choices(&revoked, "co-acme", "/holdings/acme/sales");
        assert_eq!(choices.options.len(), 1);
        assert_eq!(choices.selected_id, None);
        assert_eq!(choices.target, None);
        let unsaved_revoked = RoleList {
            valid: false,
            selected: None,
            selected_version: 0,
            ..list.clone()
        };
        let choices = role_choices(&unsaved_revoked, "co-acme", "/holdings/acme/sales");
        assert_eq!(choices.options.len(), 1);
        assert_eq!(choices.selected_id, None);
        assert_eq!(choices.target, None);
        let unchosen = RoleList {
            selected: None,
            selected_version: 0,
            ..list
        };
        let choices = role_choices(&unchosen, "co-acme", "/holdings/acme/sales");
        assert_eq!(choices.options.len(), 1);
        assert_eq!(choices.target, None);
        assert_eq!(
            role_error(&RoleError::Unauthenticated("x".into())),
            super::SalesError::Unauthorized
        );
        assert_eq!(
            role_error(&RoleError::Http {
                status: 401,
                code: String::new(),
                message: "x".into(),
            }),
            super::SalesError::Unauthorized
        );
        assert_eq!(
            role_error(&RoleError::Http {
                status: 403,
                code: String::new(),
                message: "x".into(),
            }),
            super::SalesError::Forbidden
        );
        assert_eq!(
            role_error(&RoleError::Http {
                status: 404,
                code: String::new(),
                message: "x".into(),
            }),
            super::SalesError::NotFound
        );
        assert_eq!(
            role_error(&RoleError::Conflict("stale".into())),
            super::SalesError::Conflict("stale".to_owned())
        );
        assert_eq!(
            role_error(&RoleError::Transport("down".into())),
            super::SalesError::Unavailable("down".to_owned())
        );
        assert_eq!(
            role_error(&RoleError::Malformed("bad".into())),
            super::SalesError::Unavailable("bad".to_owned())
        );
        assert_eq!(apps_href("acme"), "/apps/acme");
        assert_eq!(apps_href(""), "");
        assert!(!role_retry(&RoleError::Http {
            status: 403,
            code: String::new(),
            message: "x".into(),
        }));
        assert!(!role_retry(&RoleError::Http {
            status: 404,
            code: String::new(),
            message: "x".into(),
        }));
        assert!(role_retry(&RoleError::Http {
            status: 500,
            code: String::new(),
            message: "x".into(),
        }));
        assert!(role_retry(&RoleError::Transport("down".into())));
        assert!(role_retry(&RoleError::Unauthenticated("x".into())));
        let source = include_str!("sales.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("role.next.split('/').nth(2) != Some(slug)"));
        assert!(production.contains("ChooseWorkRole("));
        assert!(production.contains("apps_href(&slug)"));
        assert!(production.contains("slug: slug.clone()"));
        assert!(production.contains("\"Check again\""));
        assert!(production.contains("epoch.set(current.wrapping_add(1))"));
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("HttpRolePort::new"));
        assert!(mount.contains("scope.context.company().to_owned()"));
        assert!(mount.contains("RoleWrap(role_port)"));
        assert!(mount.contains("role_entry.company == company"));
        assert!(mount.contains("RoleChoiceView"));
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
