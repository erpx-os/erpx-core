use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_crm_product_ui::port::{
    Activity, ActivityChangeContext, ActivityContext, ActivityPage, ActivityRecipient,
    CaptureBranch, CaptureCampaign, CaptureContext, CrmError, CrmPort, Fut, Identities,
    IdentityAccount, IdentityContact, IdentityGuestLink, Lead, LeadPage, MarketingReportView,
    MarketingTouch, Opportunity, QualifyCustomer, ReportAccess, ReportBreak, ReportDefinition,
    ReportFilters, ReportMetric, ReportOption, ReportOutcome, ReportValue, ReportView, WorkEntry,
};
use erpx_crm_product_ui::screens::{
    ActivityChangePanel, ActivityList, ActivityRecord, CrmHome, IdentitiesPanel, LeadCapture,
    LeadList, LeadRecord, MarketingReportsPanel, OpportunityPanel, ReportsPanel, WorkPanel,
};

#[derive(Clone)]
struct Port(Arc<dyn CrmPort>);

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
    CrmHome(props.port.0, props.holding_slug)
}

fn lead_list_root(props: RootProps) -> Element {
    LeadList(props.port.0, props.holding_slug)
}

fn lead_record_root(props: RootProps) -> Element {
    LeadRecord(props.port.0, props.holding_slug, props.id)
}

fn activity_list_root(props: RootProps) -> Element {
    ActivityList(props.port.0, props.holding_slug, props.id)
}

fn activity_record_root(props: RootProps) -> Element {
    ActivityRecord(props.port.0, props.holding_slug, props.id)
}

fn opportunity_root(props: RootProps) -> Element {
    OpportunityPanel(props.port.0, props.holding_slug, props.id)
}

fn activity_change_root(props: RootProps) -> Element {
    ActivityChangePanel(props.port.0, props.holding_slug, props.id)
}

fn capture_root(props: RootProps) -> Element {
    LeadCapture(props.port.0, props.holding_slug, Callback::new(|_| {}))
}

fn reports_root(props: RootProps) -> Element {
    ReportsPanel(props.port.0, props.holding_slug)
}

fn identities_root(props: RootProps) -> Element {
    IdentitiesPanel(props.port.0, props.holding_slug)
}

fn work_root(props: RootProps) -> Element {
    WorkPanel(props.port.0, props.holding_slug)
}

fn marketing_root(props: RootProps) -> Element {
    MarketingReportsPanel(props.port.0, props.holding_slug)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    visible: Vec<String>,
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

    fn has_visible(&self, needle: &str) -> bool {
        self.visible.iter().any(|text| text.contains(needle))
    }

    fn short_visible(&self) -> Vec<&str> {
        self.visible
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
                out.visible.push(value.clone());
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

fn assert_lacks_visible(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has_visible(needle),
        "unexpected visible {needle:?} in visible {:?} tags {:?}",
        rendered.short_visible(),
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

#[derive(Clone)]
struct Fake {
    leads: Vec<Lead>,
    activities: Vec<Activity>,
    fail: Option<CrmError>,
    opp: Option<Opportunity>,
    capture: Option<CaptureContext>,
    act_context: Option<ActivityContext>,
    act_change: Option<ActivityChangeContext>,
    report: Option<ReportView>,
    identities: Option<Identities>,
    work: Vec<WorkEntry>,
    marketing: Option<MarketingReportView>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            leads: vec![
                Lead {
                    id: "lead1".to_owned(),
                    title: "Acme expansion".to_owned(),
                    contact_name: "Niran".to_owned(),
                    state: "discovery".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: "Acme Co".to_owned(),
                    expected_minor: Some(250_000),
                    currency: "THB".to_owned(),
                    due_date: "2026-12-18".to_owned(),
                    close_date: "2027-01-15".to_owned(),
                },
                Lead {
                    id: "lead2".to_owned(),
                    title: "Northstar booth".to_owned(),
                    contact_name: "Mali".to_owned(),
                    state: "open".to_owned(),
                    owner_name: "Somsri".to_owned(),
                    customer_name: String::new(),
                    expected_minor: None,
                    currency: String::new(),
                    due_date: "2026-12-22".to_owned(),
                    close_date: String::new(),
                },
            ],
            activities: vec![Activity {
                id: "act1".to_owned(),
                lead_title: "Acme expansion".to_owned(),
                subject: "Call Niran".to_owned(),
                kind: "call".to_owned(),
                owner_name: "Somsri".to_owned(),
                due_date: "2026-12-20".to_owned(),
                state: "open".to_owned(),
                outcome: String::new(),
            }],
            fail: None,
            opp: Some(sample_opp()),
            capture: Some(CaptureContext {
                can_create: Some(true),
                branches: vec![CaptureBranch {
                    id: "bkk".to_owned(),
                    name: "Bangkok".to_owned(),
                }],
                campaigns: vec![CaptureCampaign {
                    id: "camp1".to_owned(),
                    code: "EAST-EXPO".to_owned(),
                    name: "Spring expo".to_owned(),
                }],
            }),
            act_context: Some(ActivityContext {
                lead_id: "lead1".to_owned(),
                lead_version: Some(3),
                status: "qualified".to_owned(),
                stage: "discovery".to_owned(),
                can_create: true,
                recipients: vec![ActivityRecipient {
                    id: "u1".to_owned(),
                    name: "Somsri".to_owned(),
                }],
            }),
            act_change: Some(ActivityChangeContext {
                activity_id: "act1".to_owned(),
                version: Some(2),
                status: "open".to_owned(),
                can_complete: Some(true),
                can_change: Some(true),
                can_manage: Some(false),
            }),
            report: Some(sample_report()),
            identities: Some(sample_identities()),
            work: vec![WorkEntry {
                id: "lead1".to_owned(),
                kind: "lead".to_owned(),
                title: "Acme expansion".to_owned(),
                detail: "Discovery".to_owned(),
                href: "/crm/lead1".to_owned(),
                status: "open".to_owned(),
                updated_at: 100,
                queue: "todo".to_owned(),
                can_act: Some(true),
                action_kind: Some("review".to_owned()),
                responsible_queue: "sales".to_owned(),
                next_action: "Review lead".to_owned(),
                due_at: 200,
                blocker: None,
                relationships: Vec::new(),
            }],
            marketing: Some(sample_marketing()),
        }
    }

    fn failing(error: CrmError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

fn sample_identities() -> Identities {
    Identities {
        accounts: vec![IdentityAccount {
            id: "account-1".to_owned(),
            kind: "business".to_owned(),
            name: "Acme Pty Ltd".to_owned(),
            finance_party_id: None,
            review_evidence: None,
            version: Some(2),
            finance_customer_name: None,
        }],
        contacts: vec![IdentityContact {
            id: "contact-1".to_owned(),
            account_id: "account-1".to_owned(),
            name: "Ada Lovelace".to_owned(),
            detail: Some("ada@example.com".to_owned()),
            version: Some(1),
        }],
        customers: vec![QualifyCustomer {
            id: "customer-1".to_owned(),
            name: "Acme Customer".to_owned(),
        }],
        guest_links: vec![IdentityGuestLink {
            id: "guest-link-1".to_owned(),
            contact_id: "contact-1".to_owned(),
            guest_id: "guest-1".to_owned(),
            property_id: "property-1".to_owned(),
            sharing_state: "granted".to_owned(),
            sharing_evidence: Some("Guest consented".to_owned()),
            version: Some(3),
            property_name: Some("Hotel One".to_owned()),
        }],
        can_review: Some(true),
        can_create: Some(true),
        can_guest_review: Some(true),
    }
}

fn sample_marketing() -> MarketingReportView {
    MarketingReportView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: None,
        property_id: None,
        campaign_id: None,
        owner_id: None,
        metrics: Vec::new(),
        definitions: Vec::new(),
        first_touch: vec![MarketingTouch {
            campaign_id: Some("camp1".to_owned()),
            source: "expo".to_owned(),
            leads: 4,
            wins: 1,
            cost_minor: None,
            recognized_minor: 50_000,
            roi: None,
            roi_reason: None,
            candidate_ids: Vec::new(),
            lead_ids: vec!["lead1".to_owned()],
        }],
        last_touch: Vec::new(),
        unattributed: Some(2),
        unattributed_candidate_ids: Vec::new(),
    }
}

fn sample_report() -> ReportView {
    ReportView {
        from: "2026-01-01".to_owned(),
        to: "2026-01-31".to_owned(),
        branch_id: Some("br1".to_owned()),
        property_id: None,
        campaign_id: None,
        owner_id: Some("u1".to_owned()),
        access: ReportAccess {
            crm: true,
            marketing: false,
            hotel: false,
            sales_revenue: true,
            hotel_revenue: false,
            costs: false,
            revision: "rev-1".to_owned(),
        },
        metrics: vec![
            ReportMetric {
                id: "received".to_owned(),
                label: "Leads received".to_owned(),
                value: ReportValue::Int(3),
                unit: "count".to_owned(),
                formula: "Distinct leads created in the selected dates".to_owned(),
                source: "crm_leads".to_owned(),
                drilldown: vec!["l1".to_owned(), "l2".to_owned(), "l3".to_owned()],
            },
            ReportMetric {
                id: "booked".to_owned(),
                label: "Confirmed booked value".to_owned(),
                value: ReportValue::Int(125000),
                unit: "minor THB".to_owned(),
                formula: "Sum confirmed THB values".to_owned(),
                source: "commerce_orders".to_owned(),
                drilldown: vec!["l1".to_owned()],
            },
        ],
        definitions: vec![ReportDefinition {
            id: "transitions".to_owned(),
            unit: "count".to_owned(),
            formula: "One opportunity event per stage change".to_owned(),
            source: "crm_case_events".to_owned(),
        }],
        transitions: vec![ReportBreak {
            name: "qualify".to_owned(),
            count: 2,
            lead_ids: vec!["l1".to_owned(), "l2".to_owned()],
        }],
        loss_reasons: vec![ReportBreak {
            name: "price".to_owned(),
            count: 1,
            lead_ids: vec!["l3".to_owned()],
        }],
        outcomes: vec![ReportOutcome {
            lead_id: "l1".to_owned(),
            source: "sales".to_owned(),
            source_id: "o1".to_owned(),
            state: "confirmed".to_owned(),
            available: true,
        }],
        branches: vec![ReportOption {
            id: "br1".to_owned(),
            name: "Bangkok".to_owned(),
        }],
        properties: Vec::new(),
        campaigns: Vec::new(),
        owners: vec![ReportOption {
            id: "u1".to_owned(),
            name: "Ada".to_owned(),
        }],
    }
}

fn sample_opp() -> Opportunity {
    Opportunity {
        lead_id: "lead1".to_owned(),
        opportunity_id: Some("opp1".to_owned()),
        status: "qualified".to_owned(),
        stage: "discovery".to_owned(),
        lead_version: Some(3),
        opportunity_version: Some(2),
        quote_id: Some("quote1".to_owned()),
        quote_version: Some(1),
        sales_id: None,
        sales_version: None,
        reservation_id: None,
        property_id: None,
        expected_minor: Some(250_000),
        currency: "THB".to_owned(),
        close_date: "2027-01-15".to_owned(),
        linked_sales: Vec::new(),
        can_act: Some(true),
        can_manage: Some(false),
        account_customer_id: Some("c1".to_owned()),
        customers: vec![QualifyCustomer {
            id: "c1".to_owned(),
            name: "Acme Co".to_owned(),
        }],
        company_currency: "THB".to_owned(),
        owner_id: Some("u1".to_owned()),
        recipients: vec![
            ActivityRecipient {
                id: "u1".to_owned(),
                name: "Somsri".to_owned(),
            },
            ActivityRecipient {
                id: "u2".to_owned(),
                name: "Niran".to_owned(),
            },
        ],
    }
}

impl CrmPort for Fake {
    fn list_leads<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, LeadPage> {
        let page = LeadPage {
            items: self.leads.clone(),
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

    fn get_lead<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Lead>> {
        let found = self.leads.iter().find(|lead| lead.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_activities<'a>(&'a self, _lead_id: &'a str) -> Fut<'a, ActivityPage> {
        let page = ActivityPage {
            items: self.activities.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_activity<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Activity>> {
        let found = self
            .activities
            .iter()
            .find(|activity| activity.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_opportunity<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Opportunity>> {
        let found = self.opp.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_report<'a>(&'a self, _filters: &'a ReportFilters) -> Fut<'a, ReportView> {
        let found = self.report.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(CrmError::Unavailable(
                    "CRM reports are unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn get_capture_context<'a>(&'a self) -> Fut<'a, CaptureContext> {
        let found = self.capture.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(context) => Ok(context),
                None => Err(CrmError::Unavailable(
                    "Lead capture is unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn get_activity_context<'a>(&'a self, _lead_id: &'a str) -> Fut<'a, Option<ActivityContext>> {
        let found = self.act_context.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_activity_change_context<'a>(
        &'a self,
        _id: &'a str,
    ) -> Fut<'a, Option<ActivityChangeContext>> {
        let found = self.act_change.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_identities<'a>(&'a self) -> Fut<'a, Identities> {
        let found = self.identities.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(found) => Ok(found),
                None => Err(CrmError::Unavailable(
                    "CRM identities are unavailable in this port".to_owned(),
                )),
            }
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, Vec<WorkEntry>> {
        let found = self.work.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_marketing_report<'a>(
        &'a self,
        _filters: &'a ReportFilters,
    ) -> Fut<'a, MarketingReportView> {
        let found = self.marketing.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match found {
                Some(view) => Ok(view),
                None => Err(CrmError::Unavailable(
                    "CRM marketing reports are unavailable in this port".to_owned(),
                )),
            }
        })
    }
}

#[test]
fn lead_list_renders_rows() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "Northstar booth");
    assert_has(&rendered, "Niran · discovery");
    assert_has(&rendered, "2,500.00 THB");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn lead_list_renders_search_and_stage_filter() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Search leads");
    assert_has(&rendered, "All stages");
    assert_has(&rendered, "Discovery");
    assert_has(&rendered, "Qualified");
    assert_lacks(&rendered, "Load more leads");
}

#[test]
fn lead_record_renders_detail() {
    let rendered = render(lead_record_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "Niran");
    assert_has(&rendered, "Somsri");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "2,500.00 THB");
    assert_has(&rendered, "2027-01-15");
}

#[test]
fn activity_list_renders_rows() {
    let rendered = render(activity_list_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Call Niran");
    assert_has(&rendered, "call · open");
    assert_has(&rendered, "2026-12-20");
    assert_has(&rendered, "Somsri");
}

#[test]
fn activity_record_renders_detail() {
    let rendered = render(activity_record_root, props(Fake::sample(), "act1"));
    assert_has(&rendered, "Call Niran");
    assert_has(&rendered, "call");
    assert_has(&rendered, "Acme expansion");
    assert_has(&rendered, "2026-12-20");
}

#[test]
fn crm_home_renders_lead_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM · acme");
    assert_has(&rendered, "2");
    assert_has(&rendered, "First page");
}

#[test]
fn opportunity_panel_renders_stage_and_actions() {
    let rendered = render(opportunity_root, props(Fake::sample(), "lead1"));
    assert_has(&rendered, "Discovery");
    assert_has(&rendered, "qualified");
    assert_has(&rendered, "2,500.00 THB");
    assert_has(&rendered, "Ready — Opportunity exists");
    assert_has(&rendered, "Link quote — move to proposal");
}

#[test]
fn opportunity_panel_reassign_is_manager_gated() {
    let blocked = render(opportunity_root, props(Fake::sample(), "lead1"));
    assert_has(&blocked, "Only a sales manager can change ownership");
    assert_lacks(&blocked, "Record reassignment");

    let mut manager = Fake::sample();
    if let Some(opp) = manager.opp.as_mut() {
        opp.can_manage = Some(true);
    }
    let allowed = render(opportunity_root, props(manager, "lead1"));
    assert_has(&allowed, "Change responsibility");
    assert_has(&allowed, "Eligible salesperson");
    assert_has(&allowed, "Record reassignment");
    assert_lacks(&allowed, "Only a sales manager can change ownership");
}

#[test]
fn activity_change_panel_renders_actions() {
    let rendered = render(activity_change_root, props(Fake::sample(), "act1"));
    assert_has(&rendered, "Complete activity");
    assert_has(&rendered, "Cancel activity");
}

#[test]
fn lead_list_capture_is_behind_drawer_trigger_until_opened() {
    let rendered = render(lead_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Capture lead");
    assert_lacks(&rendered, "Bangkok");
}

#[test]
fn lead_capture_renders_branch_and_campaign_options() {
    let rendered = render(capture_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Bangkok");
    assert_has(&rendered, "EAST-EXPO · Spring expo");
}

#[test]
fn lead_list_denied_shows_denied_message() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(lead_list_root, props(fake, ""));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn lead_record_denied_shows_denied_message() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(lead_record_root, props(fake, "lead1"));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme Co");
}

#[test]
fn lead_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        lead_list_root,
        props(Fake::failing(CrmError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn reports_panel_renders_metrics_transitions_and_outcomes() {
    let rendered = render(reports_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM reports");
    assert_has(&rendered, "Leads received");
    assert_has(&rendered, "3 records");
    assert_has(&rendered, "Confirmed booked value");
    assert_has(&rendered, "1,250.00 THB");
    assert_has(&rendered, "Transitions");
    assert_has(&rendered, "qualify");
    assert_has(&rendered, "Loss reasons");
    assert_has(&rendered, "price");
    assert_has(&rendered, "Outcomes");
    assert_has(&rendered, "Available");
    assert_has(&rendered, "Available sources: CRM · Sales revenue");
}

#[test]
fn reports_panel_denied_access_is_blocked_without_metrics() {
    let mut fake = Fake::sample();
    if let Some(view) = fake.report.as_mut() {
        view.access.crm = false;
    }
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "Report unavailable");
    assert_has(
        &rendered,
        "The original current report authority and purchased history are required.",
    );
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn reports_panel_forbidden_shows_error_without_metrics() {
    let fake = Fake::failing(CrmError::Denied(
        "CRM access is denied for your role".to_owned(),
    ));
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn reports_panel_empty_metrics_shows_empty_state() {
    let mut fake = Fake::sample();
    if let Some(view) = fake.report.as_mut() {
        view.metrics.clear();
    }
    let rendered = render(reports_root, props(fake, ""));
    assert_has(&rendered, "No report metrics for these filters.");
    assert_lacks(&rendered, "Leads received");
}

#[test]
fn lead_record_missing_shows_not_found() {
    let rendered = render(lead_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Lead not found");
    assert_lacks(&rendered, "Acme Co");
}

#[test]
fn identities_panel_renders_prospects_and_contacts() {
    let rendered = render(identities_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Prospects and identities");
    assert_has(&rendered, "Acme Pty Ltd");
    assert_has(&rendered, "Ada Lovelace");
    assert_lacks_visible(&rendered, "account-1");
    assert_lacks_visible(&rendered, "contact-1");
}

#[test]
fn identities_panel_denied_shows_denied_without_records() {
    let rendered = render(
        identities_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme Pty Ltd");
}

#[test]
fn identities_panel_unauthorized_shows_sign_in_message() {
    let rendered = render(
        identities_root,
        props(Fake::failing(CrmError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Acme Pty Ltd");
}

#[test]
fn work_panel_renders_queue_row() {
    let rendered = render(work_root, props(Fake::sample(), ""));
    assert_has(&rendered, "CRM work");
    assert_has(&rendered, "Acme expansion");
}

#[test]
fn work_panel_denied_shows_denied_without_rows() {
    let rendered = render(
        work_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "Acme expansion");
}

#[test]
fn marketing_panel_renders_attribution() {
    let rendered = render(marketing_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Marketing attribution report");
    assert_has(&rendered, "expo");
}

#[test]
fn marketing_panel_denied_shows_denied_without_touch() {
    let rendered = render(
        marketing_root,
        props(
            Fake::failing(CrmError::Denied(
                "CRM access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "CRM access is denied for your role");
    assert_lacks(&rendered, "expo");
}
