use std::sync::Arc;

use dioxus::prelude::*;

use super::client_config::{default_base, live_config, setting};
use super::company_selector::{context_live, stored_company_selector};
use super::{
    Row, blocked_transport, client_transport, held_context, pct_decode, record_id_ok,
    with_selector_header,
};

#[derive(Clone)]
pub(super) struct CrmPort(pub(super) Arc<dyn erpx_crm_product_ui::CrmPort>);

impl PartialEq for CrmPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub(super) struct EngagementPort(
    pub(super) Arc<dyn erpx_marketing_product_ui::MarketingEngagementPort>,
    pub(super) Arc<dyn erpx_marketing_product_ui::MarketingLeadCandidatePort>,
    pub(super) Arc<dyn erpx_marketing_product_ui::MarketingCampaignCostPort>,
    pub(super) Arc<dyn erpx_marketing_product_ui::MarketingCandidateHandoffPort>,
);

impl PartialEq for EngagementPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
            && Arc::ptr_eq(&self.1, &other.1)
            && Arc::ptr_eq(&self.2, &other.2)
            && Arc::ptr_eq(&self.3, &other.3)
    }
}

pub(super) fn live_engagement_port(held: Option<erpx_client::Context>) -> EngagementPort {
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
    let http = erpx_marketing_product_ui::HttpMarketingEngagementPort::new(base, slug, headers, transport);
    let http = match &context {
        Some(held) => http.with_context(held.clone()),
        None => http,
    };
    let http = Arc::new(http);
    EngagementPort(http.clone(), http.clone(), http.clone(), http)
}

pub(super) fn live_marketing_asset_port(
    held: Option<erpx_client::Context>,
    actor: Option<String>,
) -> erpx_marketing_product_ui::AssetPort {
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
    let mut http = erpx_marketing_product_ui::HttpMarketingAssetPort::new(base, slug, headers, transport);
    if let Some(held) = context {
        http = http.with_context(held);
    }
    if let Some(actor) = actor {
        http = http.with_actor(actor);
    }
    erpx_marketing_product_ui::AssetPort(Arc::new(http))
}

pub(super) fn live_crm_port(held: Option<erpx_client::Context>) -> CrmPort {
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
    let mut http = erpx_crm_product_ui::HttpCrmPort::new(base, slug, headers, transport);
    if let Some(context) = context {
        http = http.with_context(context);
    }
    CrmPort(Arc::new(http))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CrmScreen {
    Home,
    Leads,
    Capture,
    Lead,
    Opportunity,
    Activities,
    Activity,
    ActivityChange,
    Identities,
    Reports,
    Work,
    Calendar,
    CaseHistory,
}

pub(super) fn crm_id(text: &str) -> Option<String> {
    let id = text.trim();
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
#[test]
fn crm_id_trims_and_rejects_empty() {
    assert_eq!(crm_id("  lead-1  "), Some("lead-1".to_owned()));
    assert_eq!(crm_id(""), None);
    assert_eq!(crm_id("   "), None);
}

#[cfg(test)]
#[test]
fn crm_extended_screens_are_distinct() {
    let screens = [
        CrmScreen::Home,
        CrmScreen::Leads,
        CrmScreen::Capture,
        CrmScreen::Lead,
        CrmScreen::Opportunity,
        CrmScreen::Activities,
        CrmScreen::Activity,
        CrmScreen::ActivityChange,
        CrmScreen::Identities,
        CrmScreen::Reports,
        CrmScreen::Work,
        CrmScreen::Calendar,
        CrmScreen::CaseHistory,
    ];
    for (index, screen) in screens.iter().enumerate() {
        assert!(!screens[..index].contains(screen));
    }
}

#[component]
pub(super) fn CrmHomeView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::CrmHome(port.0, slug)
}

#[component]
pub(super) fn LeadListView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::LeadList(port.0, slug)
}

#[component]
pub(super) fn LeadCaptureView(port: CrmPort, slug: String, on_created: Callback<String>) -> Element {
    erpx_crm_product_ui::LeadCapture(port.0, slug, on_created)
}

#[component]
pub(super) fn LeadRecordView(port: CrmPort, slug: String, id: String) -> Element {
    erpx_crm_product_ui::LeadRecord(port.0, slug, id)
}

#[component]
pub(super) fn OpportunityView(port: CrmPort, slug: String, lead_id: String) -> Element {
    erpx_crm_product_ui::OpportunityPanel(port.0, slug, lead_id)
}

#[component]
pub(super) fn ActivityListView(port: CrmPort, slug: String, lead_id: String) -> Element {
    erpx_crm_product_ui::ActivityList(port.0, slug, lead_id)
}

#[component]
pub(super) fn ActivityRecordView(port: CrmPort, slug: String, id: String) -> Element {
    erpx_crm_product_ui::ActivityRecord(port.0, slug, id)
}

#[component]
pub(super) fn ActivityChangeView(port: CrmPort, slug: String, activity_id: String) -> Element {
    erpx_crm_product_ui::ActivityChangePanel(port.0, slug, activity_id)
}

#[component]
pub(super) fn IdentitiesView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::IdentitiesPanel(port.0, slug)
}

#[component]
pub(super) fn ReportsView(port: CrmPort, slug: String, filters: erpx_crm_product_ui::port::ReportFilters) -> Element {
    erpx_crm_product_ui::screens::ReportsPanelWithFilters(port.0, slug, filters)
}

#[component]
pub(super) fn MarketingReportsView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::screens::MarketingReportsPanel(port.0, slug)
}

pub(super) fn candidate_campaign(rows: &[erpx_marketing_product_ui::CandidateRow], id: &str) -> Option<String> {
    rows.iter()
        .find(|row| row.id == id)
        .and_then(|row| row.attribution.get("campaignId"))
        .filter(|held| {
            !held.trim().is_empty()
                && held.trim() == held.as_str()
                && held.chars().count() <= 200
                && !held.chars().any(char::is_control)
        })
        .cloned()
}

#[cfg(test)]
#[test]
fn candidate_campaign_reads_only_the_persisted_campaign() {
    let row = |id: &str, campaign: Option<&str>| erpx_marketing_product_ui::CandidateRow {
        id: id.to_owned(),
        status: "pending".to_owned(),
        version: 1,
        form_id: "form-1".to_owned(),
        form_version: 1,
        form_name: "Form".to_owned(),
        branch_id: "branch-1".to_owned(),
        department_id: None,
        contact_name: "Ada".to_owned(),
        contact_detail: "ada@example.com".to_owned(),
        consent_evidence: "consented".to_owned(),
        attribution: campaign
            .map(|value| {
                std::collections::BTreeMap::from([("campaignId".to_owned(), value.to_owned())])
            })
            .unwrap_or_default(),
        brief: "brief".to_owned(),
        created_by: "creator-1".to_owned(),
        created_at: 0,
        updated_at: 0,
        crm_lead_id: None,
    };
    let rows = vec![row("cand-1", Some("camp-1"))];
    assert_eq!(candidate_campaign(&rows, "cand-1").as_deref(), Some("camp-1"));
    assert_eq!(candidate_campaign(&rows, "cand-2"), None);
    assert_eq!(candidate_campaign(&[row("cand-1", None)], "cand-1"), None);
    assert_eq!(candidate_campaign(&[row("cand-1", Some(" camp-1"))], "cand-1"), None);
    assert_eq!(candidate_campaign(&[row("cand-1", Some("camp\n1"))], "cand-1"), None);
    let long = "c".repeat(201);
    assert_eq!(candidate_campaign(&[row("cand-1", Some(&long))], "cand-1"), None);
}

pub(super) fn candidate_cost_allowed(
    write: bool,
    company: Option<&str>,
    work: Option<&erpx_client::WorkContext>,
) -> bool {
    write
        && company.is_some_and(|company| !company.is_empty())
        && work
            .filter(|work| context_live(work))
            .is_some_and(|work| {
                work.company_id() == company
                    && work.modules().iter().any(|module| module.as_str() == "marketing")
                    && work
                        .permissions()
                        .iter()
                        .any(|permission| permission.as_str() == "finance.read")
            })
}

#[cfg(test)]
#[test]
fn candidate_cost_needs_live_marketing_finance_read_write_and_same_company() {
    fn work(
        valid: bool,
        permissions: &[&str],
        modules: &[&str],
        company: Option<&str>,
    ) -> erpx_client::WorkContext {
        erpx_client::WorkContext::new(
            valid,
            permissions.iter().map(|p| p.to_string()).collect(),
            modules.iter().map(|m| m.to_string()).collect(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            Some("payroll".to_owned()),
            Some(1893456000000),
        )
        .with_company(company.map(str::to_owned), None, None)
    }
    let live = work(true, &["finance.read"], &["marketing"], Some("co-acme"));
    assert!(candidate_cost_allowed(true, Some("co-acme"), Some(&live)));
    assert!(!candidate_cost_allowed(false, Some("co-acme"), Some(&live)));
    assert!(!candidate_cost_allowed(true, None, Some(&live)));
    assert!(!candidate_cost_allowed(true, Some(""), Some(&live)));
    assert!(!candidate_cost_allowed(true, Some("co-south"), Some(&live)));
    assert!(!candidate_cost_allowed(
        true,
        Some("co-acme"),
        Some(&work(true, &["finance.read"], &[], Some("co-acme")))
    ));
    assert!(!candidate_cost_allowed(
        true,
        Some("co-acme"),
        Some(&work(
            true,
            &["finance.read"],
            &["marketing"],
            Some("co-south")
        ))
    ));
    assert!(!candidate_cost_allowed(
        true,
        Some("co-acme"),
        Some(&work(true, &["records.read"], &["marketing"], Some("co-acme")))
    ));
    assert!(!candidate_cost_allowed(
        true,
        Some("co-acme"),
        Some(&work(
            false,
            &["finance.read"],
            &["marketing"],
            Some("co-acme")
        ))
    ));
    assert!(!candidate_cost_allowed(true, Some("co-acme"), None));
}

#[component]
pub(super) fn CandidateView(port: CrmPort, engagement: EngagementPort, slug: String, id: String, candidate_cost: bool) -> Element {
    let first = engagement.1.clone();
    let want = id.clone();
    let campaign = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            match p.list_candidates().await {
                Ok(rows) => candidate_campaign(&rows, &want),
                Err(_) => None,
            }
        }
    });
    let campaign_id = (*campaign.read()).clone().flatten();
    let (campaign_cost_port, campaign_id) = match campaign_id {
        Some(campaign) if candidate_cost => (
            Some(erpx_marketing_product_ui::CostPort(engagement.2.clone())),
            Some(campaign),
        ),
        _ => (None, None),
    };
    let engagement_port = engagement.0.clone();
    let render_engagement = Callback::new(move |slot: erpx_crm_product_ui::screens::CandidateEngagementSlot| {
        let campaign_cost_port = campaign_cost_port.clone();
        let campaign_id = campaign_id.clone();
        rsx! {
            erpx_marketing_product_ui::EngagementReportEntry {
                port: erpx_marketing_product_ui::feature_engagement::EngagementPort(engagement_port.clone()),
                access: erpx_marketing_product_ui::EngagementAccess {
                    company_id: slot.access.company_id,
                    can_read: slot.access.can_read,
                    can_write: slot.access.can_write,
                },
                journey: erpx_marketing_product_ui::EngagementJourney::MarketingPanel,
                holding_slug: slot.holding_slug,
                candidate_id: slot.candidate_id,
                candidate_version: slot.candidate_version,
                candidate_status: slot.candidate_status,
                revoked: slot.revoked,
                on_recorded_version: Some(slot.on_recorded_version),
                campaign_cost_port,
                campaign_id,
            }
        }
    });
    erpx_crm_product_ui::screens::MarketingCandidatePanel(port.0, slug, id, Some(render_engagement))
}

#[component]
pub(super) fn WorkView(port: CrmPort, slug: String) -> Element {
    erpx_crm_product_ui::WorkPanel(port.0, slug)
}

#[component]
pub(super) fn CalendarView(port: CrmPort, slug: String) -> Element {
    let company = port.0.company_id().unwrap_or_default();
    let user = port.0.user_id().unwrap_or_default();
    let scopes = port.0.scope_ids();
    match erpx_crm_product_ui::calendar_home_block(&company, &user, &scopes) {
        None => erpx_crm_product_ui::CalendarPanel(port.0, slug, company, user, scopes),
        Some(blocked) => rsx! {
            section { class: "fx-card", aria_label: "CRM calendar",
                p { class: "fx-muted", "{blocked}" }
            }
        },
    }
}

#[component]
pub(super) fn CaseHistoryView(port: CrmPort, slug: String, lead_id: String) -> Element {
    erpx_crm_product_ui::CaseHistoryPanel(port.0, slug, lead_id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CrmDestination {
    Pipeline,
    Page(String),
    Drawer(String),
    Activities(String),
    Reports(erpx_crm_product_ui::port::ReportFilters),
}

pub(super) fn crm_destination(row: &Row, slug: &str) -> Option<CrmDestination> {
    let raw = row.href.as_deref()?;
    let activities = raw
        .split_once('#')
        .is_some_and(|(_, fragment)| fragment == "crm-activities");
    let href = raw.split('#').next()?;
    let (path, query) = href.split_once('?').unwrap_or((href, ""));
    let segments: Vec<_> = path.strip_prefix('/')?.split('/').collect();
    let scoped = match segments.as_slice() {
        ["holdings", owner, rest @ ..] if !slug.is_empty() && *owner == slug => rest,
        ["holdings", ..] => return None,
        rest => rest,
    };
    let (drawer, route) = match scoped {
        ["@record", rest @ ..] => (true, rest),
        route => (false, route),
    };
    let mut from = None;
    let mut to = None;
    let mut section = None;
    let mut view = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match pct_decode(name)?.as_str() {
            "from" => &mut from,
            "to" => &mut to,
            "recordSection" => &mut section,
            "view" => &mut view,
            _ => continue,
        };
        if slot.replace(pct_decode(value)?).is_some() {
            return None;
        }
    }
    match route {
        ["crm"] | ["sales"] | ["customers-sales", "sales", "pipeline"] | ["customers-sales", "sales"]
            if !drawer && section.is_none() =>
        {
            if !matches!(view.as_deref(), None | Some("pipeline" | "reports")) {
                return None;
            }
            let filters = erpx_crm_product_ui::screens::build_report_filters(
                from.as_deref().unwrap_or_default(), to.as_deref().unwrap_or_default(), "", "", "", "",
            ).ok()?;
            if filters.from.is_some() || filters.to.is_some() || view.as_deref() == Some("reports") {
                Some(CrmDestination::Reports(filters))
            } else {
                Some(CrmDestination::Pipeline)
            }
        }
        ["crm", id, tail @ ..] | ["customers-sales", "sales", "pipeline", id, tail @ ..]
            if record_id_ok(id) && !id.contains('%')
                && (activities || row.source_id.as_deref().is_none_or(|source| source == *id))
                && matches!((tail, section.as_deref()), ([], None | Some("overview")) | (["overview"], None)) =>
        {
            Some(if activities {
                CrmDestination::Activities((*id).to_owned())
            } else if drawer {
                CrmDestination::Drawer((*id).to_owned())
            } else {
                CrmDestination::Page((*id).to_owned())
            })
        }
        _ => None,
    }
}

#[component]
pub(super) fn CrmWindow(port: CrmPort, engagement: EngagementPort, slug: String, destination: Option<CrmDestination>, candidate_read: bool, candidate_write: bool, candidate_cost: bool, can_handoff: bool, actor_id: Option<String>) -> Element {
    let scope = erpx_crm_product_ui::screens::lead_scope_key(&port.0, &slug);
    let key = format!("{scope}:{destination:?}");
    rsx! {
        for identity in [key] {
            CrmPanel { key: "{identity}", port: port.clone(), engagement: engagement.clone(), slug: slug.clone(), destination: destination.clone(), candidate_read, candidate_write, candidate_cost, can_handoff, actor_id: actor_id.clone() }
        }
    }
}

#[component]
pub(super) fn CrmPanel(port: CrmPort, engagement: EngagementPort, slug: String, destination: Option<CrmDestination>, candidate_read: bool, candidate_write: bool, candidate_cost: bool, can_handoff: bool, actor_id: Option<String>) -> Element {
    let mut screen = use_signal(|| match &destination {
        Some(CrmDestination::Page(_)) => CrmScreen::Lead,
        Some(CrmDestination::Activities(_)) => CrmScreen::Activities,
        Some(CrmDestination::Pipeline | CrmDestination::Drawer(_)) => CrmScreen::Leads,
        Some(CrmDestination::Reports(_)) => CrmScreen::Reports,
        None => CrmScreen::Home,
    });
    let page = match &destination {
        Some(CrmDestination::Page(id)) => Some(id.clone()),
        Some(CrmDestination::Activities(id)) => Some(id.clone()),
        _ => None,
    };
    let filters = match &destination {
        Some(CrmDestination::Reports(filters)) => filters.clone(),
        _ => Default::default(),
    };
    let mut drawer = use_signal(|| match &destination {
        Some(CrmDestination::Drawer(id)) => Some(id.clone()),
        _ => None,
    });
    let mut lead_text = use_signal(|| page.clone().unwrap_or_default());
    let mut lead_id = use_signal(|| page);
    let mut activity_text = use_signal(String::new);
    let mut activity_id = use_signal(|| None::<String>);
    let now = *screen.read();
    let lead_value = lead_text.read().clone();
    let activity_value = activity_text.read().clone();
    let lead = lead_id.read().clone();
    let activity = activity_id.read().clone();
    let candidate_company = port.0.company_id().unwrap_or_default();
    let created = Callback::new(move |id: String| {
        lead_text.set(id.clone());
        lead_id.set(crm_id(&id));
        screen.set(CrmScreen::Lead);
    });
    rsx! {
        section { class: "fx-card", aria_label: "CRM",
            nav { class: "fx-tiles", aria_label: "CRM screens",
                button {
                    class: if now == CrmScreen::Home { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Home { "true" } else { "false" },
                    aria_label: "Open CRM home",
                    onclick: move |_| screen.set(CrmScreen::Home),
                    span { class: "fx-tile-label", "Home" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Leads { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Leads { "true" } else { "false" },
                    aria_label: "Open leads",
                    onclick: move |_| screen.set(CrmScreen::Leads),
                    span { class: "fx-tile-label", "Leads" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Capture { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Capture { "true" } else { "false" },
                    aria_label: "Open lead capture",
                    onclick: move |_| screen.set(CrmScreen::Capture),
                    span { class: "fx-tile-label", "Capture lead" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Lead { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Lead { "true" } else { "false" },
                    aria_label: "Open lead record",
                    onclick: move |_| screen.set(CrmScreen::Lead),
                    span { class: "fx-tile-label", "Lead record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Opportunity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Opportunity { "true" } else { "false" },
                    aria_label: "Open opportunity",
                    onclick: move |_| screen.set(CrmScreen::Opportunity),
                    span { class: "fx-tile-label", "Opportunity" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Activities { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Activities { "true" } else { "false" },
                    aria_label: "Open activities",
                    onclick: move |_| screen.set(CrmScreen::Activities),
                    span { class: "fx-tile-label", "Activities" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Activity { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Activity { "true" } else { "false" },
                    aria_label: "Open activity record",
                    onclick: move |_| screen.set(CrmScreen::Activity),
                    span { class: "fx-tile-label", "Activity record" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::ActivityChange { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::ActivityChange { "true" } else { "false" },
                    aria_label: "Open activity change",
                    onclick: move |_| screen.set(CrmScreen::ActivityChange),
                    span { class: "fx-tile-label", "Activity change" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Identities { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Identities { "true" } else { "false" },
                    aria_label: "Open identities",
                    onclick: move |_| screen.set(CrmScreen::Identities),
                    span { class: "fx-tile-label", "Identities" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Reports { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Reports { "true" } else { "false" },
                    aria_label: "Open reports",
                    onclick: move |_| screen.set(CrmScreen::Reports),
                    span { class: "fx-tile-label", "Reports" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Work { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Work { "true" } else { "false" },
                    aria_label: "Open work queue",
                    onclick: move |_| screen.set(CrmScreen::Work),
                    span { class: "fx-tile-label", "Work queue" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::Calendar { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::Calendar { "true" } else { "false" },
                    aria_label: "Open calendar",
                    onclick: move |_| screen.set(CrmScreen::Calendar),
                    span { class: "fx-tile-label", "Calendar" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
                button {
                    class: if now == CrmScreen::CaseHistory { "fx-tile fx-tile-active" } else { "fx-tile" },
                    aria_pressed: if now == CrmScreen::CaseHistory { "true" } else { "false" },
                    aria_label: "Open case history",
                    onclick: move |_| screen.set(CrmScreen::CaseHistory),
                    span { class: "fx-tile-label", "Case history" }
                    span { class: "fx-tile-arrow", aria_hidden: "true", "›" }
                }
            }
            match now {
                CrmScreen::Home => rsx! {
                    CrmHomeView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Leads => rsx! {
                    LeadListView { port: port.clone(), slug: slug.clone() }
                    if let Some(id) = drawer.read().clone() {
                        aside {
                            class: "fx-drawer",
                            role: "dialog",
                            aria_label: "Lead details",
                            onkeydown: move |event| if event.key() == Key::Named(NamedKey::Escape) { drawer.set(None) },
                            div { class: "fx-drawer-head",
                                button { aria_label: "Close lead drawer", onclick: move |_| drawer.set(None), "Close" }
                            }
                            div { class: "fx-drawer-body",
                                LeadRecordView { port: port.clone(), slug: slug.clone(), id }
                            }
                        }
                    }
                },
                CrmScreen::Capture => rsx! {
                    LeadCaptureView { port: port.clone(), slug: slug.clone(), on_created: created }
                    erpx_marketing_product_ui::LeadCandidatesPanel {
                        key: "marketing-lead-candidates",
                        port: erpx_marketing_product_ui::feature_lead_candidates::LeadCandidatePort(
                            engagement.1.clone(),
                        ),
                        handoff_port: erpx_marketing_product_ui::feature_lead_candidates::LeadCandidateHandoffPort(
                            engagement.3.clone(),
                        ),
                        access: erpx_marketing_product_ui::CandidateAccess {
                            company_id: candidate_company.clone(),
                            can_read: candidate_read,
                            can_write: candidate_write,
                        },
                        holding_slug: slug.clone(),
                        can_handoff,
                        actor_id: actor_id.clone(),
                    }
                },
                CrmScreen::Lead => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-lead-{id}",
                            LeadRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                        div { key: "crm-candidate-{id}",
                            CandidateView { port: port.clone(), engagement: engagement.clone(), slug: slug.clone(), id: id.clone(), candidate_cost }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the lead record." }
                    }
                },
                CrmScreen::Opportunity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-opportunity-{id}",
                            OpportunityView { port: port.clone(), slug: slug.clone(), lead_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the opportunity." }
                    }
                },
                CrmScreen::Activities => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-activities-{id}",
                            ActivityListView { port: port.clone(), slug: slug.clone(), lead_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the activities." }
                    }
                },
                CrmScreen::Activity => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&activity_value).is_none(),
                            onclick: move |_| activity_id.set(crm_id(&activity_text.read())),
                            "Open activity"
                        }
                    }
                    if let Some(id) = &activity {
                        div { key: "crm-activity-{id}",
                            ActivityRecordView { port: port.clone(), slug: slug.clone(), id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an activity ID to open the activity record." }
                    }
                },
                CrmScreen::ActivityChange => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{activity_value}",
                            placeholder: "Activity ID",
                            aria_label: "Activity ID",
                            oninput: move |evt| activity_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&activity_value).is_none(),
                            onclick: move |_| activity_id.set(crm_id(&activity_text.read())),
                            "Open activity"
                        }
                    }
                    if let Some(id) = &activity {
                        div { key: "crm-activity-change-{id}",
                            ActivityChangeView { port: port.clone(), slug: slug.clone(), activity_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter an activity ID to open the activity change." }
                    }
                },
                CrmScreen::Identities => rsx! {
                    IdentitiesView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Reports => rsx! {
                    ReportsView { port: port.clone(), slug: slug.clone(), filters }
                    MarketingReportsView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Work => rsx! {
                    WorkView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::Calendar => rsx! {
                    CalendarView { port: port.clone(), slug: slug.clone() }
                },
                CrmScreen::CaseHistory => rsx! {
                    div {
                        input {
                            class: "fx-input",
                            r#type: "text",
                            value: "{lead_value}",
                            placeholder: "Lead ID",
                            aria_label: "Lead ID",
                            oninput: move |evt| lead_text.set(evt.value()),
                        }
                        button {
                            class: "fx-btn",
                            r#type: "button",
                            disabled: crm_id(&lead_value).is_none(),
                            onclick: move |_| lead_id.set(crm_id(&lead_text.read())),
                            "Open lead"
                        }
                    }
                    if let Some(id) = &lead {
                        div { key: "crm-case-history-{id}",
                            CaseHistoryView { port: port.clone(), slug: slug.clone(), lead_id: id.clone() }
                        }
                    } else {
                        p { class: "fx-muted", "Enter a lead ID to open the case history." }
                    }
                },
            }
        }
    }
}
