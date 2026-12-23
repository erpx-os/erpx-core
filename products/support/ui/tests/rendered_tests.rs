use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::{Element, ReadableExt, Signal, VirtualDom, WritableExt, use_signal};
use erpx_support_product_ui::port::{
    BindEvidence, ContactNote, EvidenceItem, EvidenceWorkspace, FieldSupportRead, Fut, Incident,
    IncidentCandidate,
    IncidentDetail, IncidentEvent, IncidentLink, IncidentPage, IncidentTicketSource,
    IncidentWorkspace, PortalBinding, PortalRespond, PortalTicket, PortalWorkspace, Recipient,
    ServiceTeam, ServiceTeamCategoryChoice, ServiceTeamMemberChoice, ServiceTeamNodeChoice,
    ServiceTeamOptions, SessionCapability, SessionChangeInput, SessionDetail,
    SessionHistoryEvent,
    SessionTicketSource, SessionWorkspace, SlaAlert, SlaCalendar, SlaClockItem,
    SlaPolicyChoice, SlaPolicyDetail, SlaPolicyRecord, SlaPolicySpec, SlaResult, SlaWorkspace,
    SupportError,
    SupportPort, SupportSession, TeamHandler, Ticket, TicketChangeInput, TicketDetail,
    TicketEvent, TicketPage, TicketResult, TicketWorkspace,
};
use erpx_support_product_ui::screens::{
    CaseRecordSection, ServiceTeamRecordSection, SessionRecordSection, SlaRecordSection,
    TicketRecordSection,
};
use erpx_support_product_ui::{
    CaseList, CaseRecord, DeskList, DeskRecord, DeskRecordSection, IncidentList, IncidentRecord,
    FieldSupportRecord, IncidentRecordSection, PortalList, PortalRecord, ServiceTeamList, SessionList, SessionRecord,
    SlaList, SupportHome, TicketList, TicketRecord,
};

#[derive(Clone)]
struct P {
    port: Arc<dyn SupportPort>,
    slug: String,
}

#[derive(Clone)]
struct R {
    port: Arc<dyn SupportPort>,
    slug: String,
    id: String,
}

fn lp(port: Arc<dyn SupportPort>) -> P {
    P {
        port,
        slug: "acme".to_owned(),
    }
}

fn rp(port: Arc<dyn SupportPort>, id: &str) -> R {
    R {
        port,
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn home(p: P) -> Element {
    SupportHome(p.port, p.slug)
}

fn tickets(p: P) -> Element {
    TicketList(p.port, p.slug)
}

fn ticket(p: R) -> Element {
    TicketRecord(p.port, p.slug, p.id)
}

fn field_record(p: R) -> Element {
    FieldSupportRecord(p.port, p.slug, p.id)
}

fn desk(p: P) -> Element {
    DeskList(p.port, p.slug)
}

fn cases(p: P) -> Element {
    CaseList(p.port, p.slug)
}

fn desk_record(p: R) -> Element {
    DeskRecord(p.port, p.slug, p.id)
}

fn case_record(p: R) -> Element {
    CaseRecord(p.port, p.slug, p.id)
}

fn incidents(p: P) -> Element {
    IncidentList(p.port, p.slug)
}

fn incident(p: R) -> Element {
    IncidentRecord(p.port, p.slug, p.id)
}

fn sessions(p: P) -> Element {
    SessionList(p.port, p.slug)
}

fn session(p: R) -> Element {
    SessionRecord(p.port, p.slug, p.id)
}

fn sla(p: P) -> Element {
    SlaList(p.port, p.slug)
}

fn portals(p: P) -> Element {
    PortalList(p.port, p.slug)
}

fn portal(p: R) -> Element {
    PortalRecord(p.port, p.slug, p.id)
}

fn teams(p: P) -> Element {
    ServiceTeamList(p.port, p.slug)
}

fn text(m: &Mutations) -> String {
    let mut s = String::new();
    for e in &m.edits {
        match e {
            Mutation::CreateText { value } | Mutation::SetText { value }
                if value.len() <= 512 =>
            {
                s.push_str(value);
                s.push('\n');
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } if value.len() <= 512 => {
                s.push_str(value);
                s.push('\n');
            }
            _ => {}
        }
    }
    s
}

fn settle(dom: &mut VirtualDom) -> String {
    let mut s = text(&dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        s.push_str(&text(&mutations));
        if done {
            break;
        }
    }
    s
}

fn tk(id: &str, title: &str, status: &str, owner_name: &str) -> Ticket {
    Ticket {
        id: id.to_owned(),
        title: title.to_owned(),
        issue: "Printer down on floor 3".to_owned(),
        status: status.to_owned(),
        due_date: "2026-12-20".to_owned(),
        owner_id: "u1".to_owned(),
        owner_name: owner_name.to_owned(),
        customer_name: "Acme Co".to_owned(),
        order_number: "SO-9".to_owned(),
        resolution: String::new(),
        source_kind: "general".to_owned(),
        version: 2,
        managed: false,
    }
}

fn tk_kind(id: &str, title: &str, status: &str, owner_name: &str, source_kind: &str) -> Ticket {
    let mut found = tk(id, title, status, owner_name);
    found.source_kind = source_kind.to_owned();
    found
}

fn inc(id: &str, title: &str) -> Incident {
    Incident {
        id: id.to_owned(),
        title: title.to_owned(),
        impact: "Branch offline".to_owned(),
        severity: "high".to_owned(),
        status: "investigating".to_owned(),
        owner_id: "u2".to_owned(),
        due_date: "2026-12-21".to_owned(),
        version: 3,
    }
}

fn sess() -> SupportSession {
    SupportSession {
        id: "s1".to_owned(),
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        title: "Printer help".to_owned(),
        order_number: "SO-9".to_owned(),
        customer_name: "Acme Co".to_owned(),
        requested_for: "u5".to_owned(),
        requested_for_name: "Fern".to_owned(),
        reason: "Needs remote help".to_owned(),
        status: "requested".to_owned(),
        effective_status: "requested".to_owned(),
        created_by: "u1".to_owned(),
        reviewed_by: String::new(),
        expires_at: 1_767_225_600_000,
        version: 1,
        can_review: false,
        can_manage: false,
        can_approve: false,
        can_issue_capability: false,
    }
}

fn binding() -> PortalBinding {
    PortalBinding {
        id: "pb1".to_owned(),
        ticket_id: "t1".to_owned(),
        ticket_version: 2,
        customer_name: "Acme Co".to_owned(),
        email: "ops@acme.example".to_owned(),
        subject: "Cannot print updates".to_owned(),
        summary: "Printer is down on floor 3".to_owned(),
        expires_at: 1_767_225_600_000,
        status: "pending_review".to_owned(),
        version: 1,
        can_approve: false,
        can_reject: false,
        can_revoke: false,
        can_respond: false,
        response: None,
        acknowledged_at: None,
    }
}

fn binding_authorized() -> PortalBinding {
    let mut found = binding();
    found.can_approve = true;
    found.can_respond = true;
    found
}

fn binding_approved() -> PortalBinding {
    let mut found = binding_authorized();
    found.status = "approved".to_owned();
    found
}

#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    waker: Mutex<Option<Waker>>,
}

impl Gate {
    fn open(&self) {
        *self.open.lock().expect("gate lock") = true;
        if let Some(wake) = self.waker.lock().expect("gate lock").take() {
            wake.wake();
        }
    }
}

struct GateWait {
    gate: Arc<Gate>,
}

impl Future for GateWait {
    type Output = ();

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        *self.gate.waker.lock().expect("gate lock") = Some(cx.waker().clone());
        if *self.gate.open.lock().expect("gate lock") {
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

struct Fake {
    tickets: Vec<Ticket>,
    incidents: Vec<Incident>,
    fail: Option<SupportError>,
    hold: Option<String>,
    hold_ws: Option<Arc<Gate>>,
    hold_incident: Option<Arc<Gate>>,
    ws_calls: Arc<AtomicUsize>,
    mismatch: bool,
    authorized: bool,
    approved: bool,
    download: bool,
    deny_detail: bool,
    field_read: Option<FieldSupportRead>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            tickets: vec![
                tk("t1", "Cannot print", "in_progress", ""),
                tk("t2", "VPN slow", "open", "Nok"),
            ],
            incidents: vec![inc("i1", "Branch outage")],
            fail: None,
            hold: None,
            hold_ws: None,
            hold_incident: None,
            ws_calls: Arc::new(AtomicUsize::new(0)),
            mismatch: false,
            authorized: false,
            approved: false,
            download: false,
            deny_detail: false,
            field_read: None,
        }
    }

    fn empty() -> Self {
        Self {
            tickets: Vec::new(),
            incidents: Vec::new(),
            fail: None,
            hold: None,
            hold_ws: None,
            hold_incident: None,
            ws_calls: Arc::new(AtomicUsize::new(0)),
            mismatch: false,
            authorized: false,
            approved: false,
            download: false,
            deny_detail: false,
            field_read: None,
        }
    }

    fn mixed() -> Self {
        Self {
            tickets: vec![
                tk_kind("t1", "Cannot print", "in_progress", "", "general"),
                tk_kind("t2", "Order printer broken", "open", "Nok", "sales_order"),
            ],
            incidents: vec![inc("i1", "Branch outage")],
            fail: None,
            hold: None,
            hold_ws: None,
            hold_incident: None,
            ws_calls: Arc::new(AtomicUsize::new(0)),
            mismatch: false,
            authorized: false,
            approved: false,
            download: false,
            deny_detail: false,
            field_read: None,
        }
    }

    fn authorized() -> Self {
        Self {
            authorized: true,
            ..Self::sample()
        }
    }

    fn approved() -> Self {
        Self {
            approved: true,
            authorized: true,
            ..Self::sample()
        }
    }

    fn holding() -> Self {
        Self {
            hold: Some("t2".to_owned()),
            mismatch: false,
            ..Self::sample()
        }
    }

    fn lying() -> Self {
        Self {
            hold: None,
            mismatch: true,
            ..Self::sample()
        }
    }

    fn denied() -> Self {
        Self {
            fail: Some(SupportError::Denied("No access".to_owned())),
            ..Self::sample()
        }
    }

    fn denied_detail() -> Self {
        Self {
            deny_detail: true,
            ..Self::mixed()
        }
    }

    fn down() -> Self {
        Self {
            fail: Some(SupportError::Unavailable(
                "support store is down".to_owned(),
            )),
            ..Self::sample()
        }
    }

    fn arc(self) -> Arc<dyn SupportPort> {
        Arc::new(self)
    }

    fn ready<'a, T: Send + 'a>(&'a self, value: T) -> Fut<'a, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(e) => Err(e),
                None => Ok(value),
            }
        })
    }
}

fn portal_ws() -> PortalWorkspace {
    PortalWorkspace {
        schema_available: true,
        available: true,
        can_prepare: false,
        ticket: Some(PortalTicket {
            id: "t1".to_owned(),
            version: 2,
            title: "Cannot print".to_owned(),
            status: "in_progress".to_owned(),
            source_kind: "general".to_owned(),
        }),
        bindings: vec![binding()],
    }
}

fn portal_ws_authorized() -> PortalWorkspace {
    let mut found = portal_ws();
    found.bindings = vec![binding_authorized()];
    found
}

fn portal_ws_approved() -> PortalWorkspace {
    let mut found = portal_ws();
    found.bindings = vec![binding_approved()];
    found
}

fn sla_ws() -> SlaWorkspace {
    SlaWorkspace {
        can_manage: false,
        can_create: false,
        now: 1_767_225_600_000,
        policies: vec![SlaPolicyRecord {
            id: "p1".to_owned(),
            name: "Standard response".to_owned(),
            version: 1,
            status: "approved".to_owned(),
            created_by: "u1".to_owned(),
            can_approve: false,
            spec: SlaPolicySpec {
                target_minutes: 480,
                pause_while_waiting: true,
                calendar: SlaCalendar {
                    timezone: "Asia/Bangkok".to_owned(),
                    weekdays: vec![1, 2, 3, 4, 5],
                    opens_at_minute: 540,
                    closes_at_minute: 1020,
                    holidays: Vec::new(),
                },
            },
        }],
        alerts: vec![SlaAlert {
            id: "a1".to_owned(),
            ticket_id: "t1".to_owned(),
            title: "Cannot print breached".to_owned(),
            breached_at: 1_767_225_600_000,
            version: 1,
            acknowledged_by: String::new(),
            reason: String::new(),
            recipients: 0,
            can_ack: false,
        }],
        items: vec![SlaClockItem {
            id: "t1".to_owned(),
            title: "Cannot print".to_owned(),
            status: "in_progress".to_owned(),
            owner_id: "u1".to_owned(),
            policy_id: "p1".to_owned(),
            policy_version: 1,
            clock_state: "running".to_owned(),
            due_at: Some(1_767_229_200_000),
            breached_at: None,
        }],
    }
}

fn team_opts() -> ServiceTeamOptions {
    ServiceTeamOptions {
        owner: true,
        categories: vec![ServiceTeamCategoryChoice {
            id: "general".to_owned(),
            label: "General".to_owned(),
        }],
        nodes: vec![ServiceTeamNodeChoice {
            id: "all".to_owned(),
            kind: "company".to_owned(),
            display_name: "All locations".to_owned(),
            branch_id: String::new(),
        }],
        members: vec![ServiceTeamMemberChoice {
            id: "u1".to_owned(),
            name: "Nok".to_owned(),
        }],
        teams: vec![ServiceTeam {
            id: "team1".to_owned(),
            name: "Field crew".to_owned(),
            active: true,
            version: 1,
            members: vec![TeamHandler {
                user_id: "u1".to_owned(),
                responsibility: "member".to_owned(),
            }],
            coverage: Vec::new(),
        }],
    }
}

impl SupportPort for Fake {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        self.ready(TicketPage {
            items: self.tickets.clone(),
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        let found = self.tickets.iter().find(|t| t.id == id).cloned();
        self.ready(found)
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        self.ready(IncidentPage {
            items: self.incidents.clone(),
        })
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        let found = self.incidents.iter().find(|i| i.id == id).cloned();
        self.ready(found)
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        self.ws_calls.fetch_add(1, Ordering::SeqCst);
        if let Some(gate) = &self.hold_ws {
            let gate = Arc::clone(gate);
            let fail = self.fail.clone();
            let items = self.tickets.clone();
            return Box::pin(async move {
                GateWait { gate }.await;
                match fail {
                    Some(error) => Err(error),
                    None => Ok(TicketWorkspace {
                        can_create: false,
                        can_create_order: false,
                        own_reports_only: false,
                        sources: Vec::new(),
                        items,
                    }),
                }
            });
        }
        self.ready(TicketWorkspace {
            can_create: false,
            can_create_order: false,
            own_reports_only: false,
            sources: Vec::new(),
            items: self.tickets.clone(),
        })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        if self.deny_detail {
            return Box::pin(async {
                Err::<Option<TicketDetail>, SupportError>(SupportError::Denied(
                    "No access".to_owned(),
                ))
            });
        }
        if self.hold.as_deref() == Some(id) {
            return Box::pin(std::future::pending::<
                Result<Option<TicketDetail>, SupportError>,
            >());
        }
        let wanted = if self.mismatch {
            self.tickets.first()
        } else {
            self.tickets.iter().find(|t| t.id == id)
        };
        let found = wanted.map(|t| TicketDetail {
            can_work: true,
            can_manage: false,
            can_report: false,
            can_confirm: false,
            can_reopen: false,
            has_sla_clock: false,
            sla_policies: vec![SlaPolicyChoice {
                id: "p1".to_owned(),
                name: "Standard response".to_owned(),
                version: 1,
            }],
            recipients: vec![Recipient {
                id: "u3".to_owned(),
                name: "Mali".to_owned(),
            }],
            notes: vec![ContactNote {
                id: "n1".to_owned(),
                version: 1,
                channel: "phone".to_owned(),
                occurred_at: 1_767_225_600_000,
                body: "Customer called about printer".to_owned(),
            }],
            ticket: t.clone(),
        });
        self.ready(found)
    }

    fn get_field_support<'a>(&'a self, id: &'a str) -> Fut<'a, Option<FieldSupportRead>> {
        let found = self.field_read.clone().filter(|read| read.id == id);
        self.ready(found)
    }

    fn ticket_history<'a>(&'a self, _id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        self.ready(vec![TicketEvent {
            id: "e1".to_owned(),
            ticket_id: "t1".to_owned(),
            version: 1,
            action: "start".to_owned(),
            actor_id: "u1".to_owned(),
            reason: "Started remote diagnosis".to_owned(),
            owner_id: Some("u1".to_owned()),
            due_date: None,
            status: "in_progress".to_owned(),
            created_at: 1_767_225_600_000,
            has_evidence: false,
        }])
    }

    fn evidence_workspace<'a>(&'a self, _ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        self.ready(EvidenceWorkspace {
            items: vec![EvidenceItem {
                id: "ev1".to_owned(),
                original_name: "photo.png".to_owned(),
                media_type: "image/png".to_owned(),
                bytes: 1200,
                checksum_sha256: "abc123".to_owned(),
                created_at: 1_767_225_600_000,
                created_by: "u1".to_owned(),
                revoked_at: None,
                legal_hold: false,
            }],
            can_change: false,
            can_share: false,
        })
    }

    fn evidence_download_url(&self, item: &EvidenceItem) -> Option<String> {
        if self.download {
            Some(format!(
                "/holdings/acme/support/evidence/{}/content",
                item.id
            ))
        } else {
            None
        }
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        self.ready(IncidentWorkspace {
            items: self.incidents.clone(),
            tickets: self
                .tickets
                .iter()
                .map(|t| IncidentTicketSource {
                    id: t.id.clone(),
                    title: t.title.clone(),
                    version: t.version,
                    status: t.status.clone(),
                })
                .collect(),
            can_manage: false,
        })
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        let found = self.incidents.iter().find(|i| i.id == id).map(|i| IncidentDetail {
            root_cause: "Router failed".to_owned(),
            mitigation: "Failover link up".to_owned(),
            mitigated_by: "u2".to_owned(),
            links: vec![IncidentLink {
                id: "t1".to_owned(),
                title: "Cannot print".to_owned(),
                status: "in_progress".to_owned(),
                version: 2,
            }],
            recipients: vec![Recipient {
                id: "u3".to_owned(),
                name: "Mali".to_owned(),
            }],
            candidates: Vec::<IncidentCandidate>::new(),
            can_manage: false,
            can_work: true,
            can_review: false,
            can_reopen: false,
            incident: i.clone(),
        });
        if let Some(gate) = &self.hold_incident {
            let gate = Arc::clone(gate);
            let fail = self.fail.clone();
            return Box::pin(async move {
                GateWait { gate }.await;
                match fail {
                    Some(error) => Err(error),
                    None => Ok(found),
                }
            });
        }
        self.ready(found)
    }

    fn incident_history<'a>(&'a self, _id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        self.ready(vec![IncidentEvent {
            id: "ie1".to_owned(),
            incident_id: "i1".to_owned(),
            version: 1,
            action: "start".to_owned(),
            actor_id: "u2".to_owned(),
            reason: "Failover started".to_owned(),
            created_at: 1_767_225_600_000,
            has_evidence: false,
        }])
    }

    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        self.ready(SessionWorkspace {
            actor_id: "u1".to_owned(),
            items: vec![sess()],
            tickets: vec![SessionTicketSource {
                id: "t1".to_owned(),
                title: "Cannot print".to_owned(),
                version: 2,
            }],
        })
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        let found = (id == "s1").then(|| SessionDetail {
            capabilities: vec![SessionCapability {
                id: "c1".to_owned(),
                code: "CAP-1".to_owned(),
                status: "issued".to_owned(),
                reason: "Approved access".to_owned(),
                issued_by: "u2".to_owned(),
                version: 1,
            }],
            history: vec![SessionHistoryEvent {
                id: "h1".to_owned(),
                version: 1,
                action: "requested".to_owned(),
                reason: "Needs remote help".to_owned(),
                status: "requested".to_owned(),
            }],
            session: sess(),
        });
        self.ready(found)
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        self.ready(sla_ws())
    }

    fn portal_workspace<'a>(&'a self, _ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        self.ready(if self.approved {
            portal_ws_approved()
        } else if self.authorized {
            portal_ws_authorized()
        } else {
            portal_ws()
        })
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        let found = (id == "pb1").then(|| {
            if self.approved {
                portal_ws_approved()
            } else if self.authorized {
                portal_ws_authorized()
            } else {
                portal_ws()
            }
        });
        self.ready(found)
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.ready(team_opts())
    }
}

struct EvidenceFake {
    inner: Fake,
    pending: bool,
    calls: Arc<AtomicUsize>,
    keys: Arc<Mutex<Vec<String>>>,
    fail_ticket: Option<String>,
}

impl SupportPort for EvidenceFake {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        self.inner.list_tickets()
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        self.inner.get_ticket(id)
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        self.inner.list_incidents()
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        self.inner.get_incident(id)
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        self.inner.ticket_workspace()
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        self.inner.get_ticket_detail(id)
    }

    fn ticket_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        self.inner.ticket_history(id)
    }

    fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        let fail = self.fail_ticket.as_deref() == Some(ticket_id);
        let ticket = ticket_id.to_owned();
        let name = format!("{ticket_id}-photo.png");
        Box::pin(async move {
            if fail {
                return Err(SupportError::Unavailable(format!(
                    "evidence unavailable for {ticket}"
                )));
            }
            Ok(EvidenceWorkspace {
                items: vec![EvidenceItem {
                    id: "ev1".to_owned(),
                    original_name: name,
                    media_type: "image/png".to_owned(),
                    bytes: 1200,
                    checksum_sha256: "abc123".to_owned(),
                    created_at: 1_767_225_600_000,
                    created_by: "u1".to_owned(),
                    revoked_at: None,
                    legal_hold: false,
                }],
                can_change: true,
                can_share: true,
            })
        })
    }

    fn bind_evidence_with_key<'a>(
        &'a self,
        _ticket_id: &'a str,
        _input: &'a BindEvidence,
        key: &'a str,
    ) -> Fut<'a, SlaResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.keys
            .lock()
            .expect("bind keys")
            .push(key.to_owned());
        if self.pending {
            Box::pin(std::future::pending::<Result<SlaResult, SupportError>>())
        } else {
            Box::pin(async move {
                Err(SupportError::Unavailable(
                    "evidence store unreachable".to_owned(),
                ))
            })
        }
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        self.inner.incident_workspace()
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        self.inner.get_incident_detail(id)
    }

    fn incident_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        self.inner.incident_history(id)
    }

    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        self.inner.session_workspace()
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        self.inner.get_session_detail(id)
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        self.inner.sla_workspace()
    }

    fn portal_workspace<'a>(&'a self, ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        self.inner.portal_workspace(ticket_id)
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        self.inner.get_portal_binding(id)
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.inner.service_team_options()
    }
}

struct PendingFake {
    inner: Fake,
    changes: Arc<AtomicUsize>,
    replies: Arc<AtomicUsize>,
    keys: Arc<Mutex<Vec<String>>>,
}

impl SupportPort for PendingFake {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        self.inner.list_tickets()
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        self.inner.get_ticket(id)
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        self.inner.list_incidents()
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        self.inner.get_incident(id)
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        self.inner.ticket_workspace()
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        self.inner.get_ticket_detail(id)
    }

    fn change_ticket<'a>(
        &'a self,
        _id: &'a str,
        _change: &'a TicketChangeInput,
    ) -> Fut<'a, TicketResult> {
        self.changes.fetch_add(1, Ordering::SeqCst);
        Box::pin(std::future::pending::<Result<TicketResult, SupportError>>())
    }

    fn ticket_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        self.inner.ticket_history(id)
    }

    fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        self.inner.evidence_workspace(ticket_id)
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        self.inner.incident_workspace()
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        self.inner.get_incident_detail(id)
    }

    fn incident_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        self.inner.incident_history(id)
    }

    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        self.inner.session_workspace()
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        self.inner.get_session_detail(id)
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        self.inner.sla_workspace()
    }

    fn portal_workspace<'a>(&'a self, ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        self.inner.portal_workspace(ticket_id)
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        self.inner.get_portal_binding(id)
    }

    fn respond_portal_with_key<'a>(
        &'a self,
        _id: &'a str,
        _input: &'a PortalRespond,
        key: &'a str,
    ) -> Fut<'a, TicketResult> {
        self.replies.fetch_add(1, Ordering::SeqCst);
        self.keys
            .lock()
            .expect("reply keys")
            .push(key.to_owned());
        Box::pin(std::future::pending::<Result<TicketResult, SupportError>>())
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.inner.service_team_options()
    }
}

fn has(text: &str, needle: &str) {
    assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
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

    fn text_of(&self, idx: usize) -> String {
        let mut s = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            s.push_str(&self.text_of(kid));
        }
        s
    }

    fn button_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
            .expect("button");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("button id")
    }

    fn field_id(&self, needle: &str) -> ElementId {
        fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
            out.push(idx);
            for kid in tree.els[idx].kids.clone() {
                walk(tree, kid, out);
            }
        }
        let mut live = Vec::new();
        walk(self, 0, &mut live);
        let node = live
            .into_iter()
            .find(|idx| {
                self.els[*idx]
                    .attrs
                    .iter()
                    .any(|(key, value)| key == "id" && value == needle)
            })
            .expect("field");
        self.by_id
            .iter()
            .find(|(_, found)| **found == node)
            .map(|(raw, _)| ElementId::from_raw(*raw))
            .expect("field id")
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

struct KeyData {
    key: dioxus::html::Key,
    code: dioxus::html::Code,
}

impl dioxus::html::ModifiersInteraction for KeyData {
    fn modifiers(&self) -> dioxus::html::Modifiers {
        dioxus::html::Modifiers::empty()
    }
}

impl dioxus::html::HasKeyboardData for KeyData {
    fn key(&self) -> dioxus::html::Key {
        self.key.clone()
    }

    fn code(&self) -> dioxus::html::Code {
        self.code
    }

    fn location(&self) -> dioxus::html::Location {
        dioxus::html::Location::Standard
    }

    fn is_auto_repeating(&self) -> bool {
        false
    }

    fn is_composing(&self) -> bool {
        false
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
    fn convert_keyboard_data(&self, e: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
        let data = e.downcast::<KeyData>().expect("key events carry key data");
        dioxus::html::KeyboardData::new(KeyData {
            key: data.key.clone(),
            code: data.code,
        })
    }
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

fn install() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(Conv)));
}

fn pump(dom: &mut VirtualDom, tree: &mut Tree) {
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

fn shown(tree: &Tree) -> String {
    tree.text_of(0)
}

fn click(dom: &mut VirtualDom, tree: &Tree, needle: &str) {
    install();
    let id = tree.button_id(needle);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(Click))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
}

fn fill(dom: &mut VirtualDom, tree: &Tree, html_id: &str, value: &str) {
    install();
    let id = tree.field_id(html_id);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(FormText {
            value: value.to_owned(),
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
}

fn press_enter(dom: &mut VirtualDom, tree: &Tree, html_id: &str) {
    install();
    let id = tree.field_id(html_id);
    let event = Event::new(
        Rc::new(dioxus::html::PlatformEventData::new(Box::new(KeyData {
            key: dioxus::html::Key::Named(dioxus::html::NamedKey::Enter),
            code: dioxus::html::Code::Enter,
        }))) as Rc<dyn Any>,
        true,
    );
    dom.runtime()
        .handle_event_for_target(RenderTargetId::ROOT, "keydown", event, id);
}

#[test]
fn home_renders_workspace_tiles() {
    let mut dom = VirtualDom::new_with_props(home, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Support · acme",
        "Support home",
        "Tickets",
        "Incidents",
        "Sessions",
        "SLA policies",
        "In this workspace",
    ] {
        has(&text, needle);
    }
}

#[test]
fn home_renders_support_destinations() {
    let mut dom = VirtualDom::new_with_props(home, lp(Fake::mixed().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Support destinations",
        "Service desk",
        "Service cases",
        "Incidents",
        "Sessions",
        "SLA policies",
    ] {
        has(&text, needle);
    }
}

#[test]
fn desk_list_renders_only_general_tickets() {
    let mut dom = VirtualDom::new_with_props(desk, lp(Fake::mixed().arc()));
    let text = settle(&mut dom);
    has(&text, "Service desk");
    has(&text, "Desk tickets returned: 1");
    has(&text, "Cannot print");
    assert!(!text.contains("Order printer broken"), "{text}");
}

#[test]
fn case_list_renders_only_customer_cases() {
    let mut dom = VirtualDom::new_with_props(cases, lp(Fake::mixed().arc()));
    let text = settle(&mut dom);
    has(&text, "Service cases");
    has(&text, "Cases returned: 1");
    has(&text, "Order printer broken");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn desk_list_renders_empty_state() {
    let mut dom = VirtualDom::new_with_props(desk, lp(Fake::empty().arc()));
    let text = settle(&mut dom);
    has(&text, "No desk tickets yet");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn case_list_renders_empty_state() {
    let mut dom = VirtualDom::new_with_props(cases, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    has(&text, "No cases yet");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("VPN slow"), "{text}");
}

#[test]
fn desk_list_renders_denied_state() {
    let mut dom = VirtualDom::new_with_props(desk, lp(Fake::denied().arc()));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn case_list_renders_denied_state() {
    let mut dom = VirtualDom::new_with_props(cases, lp(Fake::denied().arc()));
    let text = settle(&mut dom);
    has(&text, "Service cases");
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn desk_record_renders_general_detail() {
    let mut dom = VirtualDom::new_with_props(desk_record, rp(Fake::mixed().arc(), "t1"));
    let text = settle(&mut dom);
    has(&text, "Service desk");
    has(&text, "Cannot print");
}

#[test]
fn desk_record_rejects_customer_case() {
    let mut dom = VirtualDom::new_with_props(desk_record, rp(Fake::mixed().arc(), "t2"));
    let text = settle(&mut dom);
    has(&text, "Desk ticket not found");
    assert!(!text.contains("Order printer broken"), "{text}");
}

#[test]
fn case_record_renders_customer_case() {
    let mut dom = VirtualDom::new_with_props(case_record, rp(Fake::mixed().arc(), "t2"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "Order printer broken");
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn case_record_rejects_general_ticket() {
    let mut dom = VirtualDom::new_with_props(case_record, rp(Fake::mixed().arc(), "t1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Case not found");
    assert!(!now.contains("Cannot print"), "{now}");
    assert!(!now.contains("This record is unavailable in your current work scope."), "{now}");
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn case_record_renders_scoped_denied_when_denied() {
    let mut dom = VirtualDom::new_with_props(case_record, rp(Fake::denied().arc(), "t2"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "This record is unavailable in your current work scope.");
    assert!(!now.contains("No access"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Case not found"), "{now}");
    assert!(!now.contains("Order printer broken"), "{now}");
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn case_record_renders_scoped_denied_for_missing_record() {
    let mut dom = VirtualDom::new_with_props(case_record, rp(Fake::mixed().arc(), "gone"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "This record is unavailable in your current work scope.");
    assert!(!now.contains("No access"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Case not found"), "{now}");
    assert!(!now.contains("Order printer broken"), "{now}");
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn ticket_list_renders_rows_and_count() {
    let mut dom = VirtualDom::new_with_props(tickets, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Tickets",
        "Cannot print",
        "VPN slow",
        "in_progress · u1",
        "open · Nok",
        "general",
        "Tickets returned: 2",
        "page 1 of 1",
    ] {
        has(&text, needle);
    }
}

#[test]
fn ticket_list_renders_empty_state() {
    let mut dom = VirtualDom::new_with_props(tickets, lp(Fake::empty().arc()));
    let text = settle(&mut dom);
    has(&text, "No tickets yet");
    assert!(!text.contains("Cannot print"), "{text}");
}

#[test]
fn ticket_list_renders_error_with_retry() {
    let mut dom = VirtualDom::new_with_props(tickets, lp(Fake::down().arc()));
    let text = settle(&mut dom);
    has(&text, "support store is down");
    has(&text, "Try again");
}

#[test]
fn ticket_record_renders_detail_and_history() {
    let mut dom = VirtualDom::new_with_props(ticket, rp(Fake::sample().arc(), "t1"));
    let text = settle(&mut dom);
    for needle in [
        "Cannot print",
        "Printer down on floor 3",
        "in_progress",
        "2026-12-20",
        "Acme Co",
        "SO-9",
        "Ticket history",
        "Started remote diagnosis",
    ] {
        has(&text, needle);
    }
}

#[test]
fn ticket_record_renders_not_found() {
    let mut dom = VirtualDom::new_with_props(ticket, rp(Fake::sample().arc(), "gone"));
    let text = settle(&mut dom);
    has(&text, "Ticket not found");
}

#[test]
fn ticket_record_managed_field_ticket_renders_readonly_history() {
    let mut fake = Fake::sample();
    fake.tickets[0].managed = true;
    fake.tickets[0].source_kind = "field_service".to_owned();
    let mut dom = VirtualDom::new_with_props(ticket, rp(fake.arc(), "t1"));
    let text = settle(&mut dom);
    for needle in [
        "Managed in Field Service",
        "Ticket history",
        "Started remote diagnosis",
        "No further actions are available for this ticket.",
    ] {
        has(&text, needle);
    }
    for needle in [
        "Moves to",
        "Attach an approved resolution-time target",
        "Prepare evidence files",
        "Customer-facing subject",
    ] {
        assert!(!text.contains(needle), "{text}");
    }
}

#[test]
fn field_support_record_renders_history_without_write_controls() {
    let mut fake = Fake::sample();
    fake.field_read = Some(FieldSupportRead {
        id: "t1".to_owned(),
        title: "Pump down".to_owned(),
        issue: "Pump stopped".to_owned(),
        status: "in_progress".to_owned(),
        source_kind: "field_service".to_owned(),
        version: 3,
        managed: true,
        history: vec![TicketEvent {
            id: "e1".to_owned(),
            ticket_id: "t1".to_owned(),
            version: 1,
            action: "create".to_owned(),
            actor_id: "u1".to_owned(),
            reason: "Reported".to_owned(),
            owner_id: None,
            due_date: None,
            status: "triage".to_owned(),
            created_at: 1_767_225_600_000,
            has_evidence: false,
        }],
    });
    let mut dom = VirtualDom::new_with_props(field_record, rp(fake.arc(), "t1"));
    let text = settle(&mut dom);
    for needle in [
        "Pump down",
        "This case is managed in Field Service. Continue its service order to change its state.",
        "History",
        "create",
    ] {
        has(&text, needle);
    }
    assert!(!text.contains("Moves to"), "{text}");
    assert!(!text.contains("No further actions"), "{text}");
}

#[test]
fn incident_list_renders_rows() {
    let mut dom = VirtualDom::new_with_props(incidents, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in ["Incidents", "Branch outage", "high · investigating", "2026-12-21"] {
        has(&text, needle);
    }
}

#[test]
fn incident_record_renders_detail_and_links() {
    let mut dom = VirtualDom::new_with_props(incident, rp(Fake::sample().arc(), "i1"));
    let text = settle(&mut dom);
    for needle in [
        "Branch outage",
        "Branch offline",
        "investigating",
        "Router failed",
        "Failover link up",
        "Linked customer cases",
        "Confirming this incident does not close these cases or stop their clocks.",
        "Cannot print",
        "Incident history",
        "Failover started",
    ] {
        has(&text, needle);
    }
}

#[test]
fn incident_record_renders_scoped_denied_when_denied() {
    let mut dom = VirtualDom::new_with_props(incident, rp(Fake::denied().arc(), "i1"));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("No access"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
    assert!(!text.contains("Incident not found"), "{text}");
    assert!(!text.contains("Branch outage"), "{text}");
    assert!(!text.contains("Router failed"), "{text}");
}

#[test]
fn incident_record_renders_scoped_denied_for_missing_record() {
    let mut dom = VirtualDom::new_with_props(incident, rp(Fake::sample().arc(), "gone"));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("Incident not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
    assert!(!text.contains("Branch outage"), "{text}");
    assert!(!text.contains("Router failed"), "{text}");
}

#[test]
fn incident_record_shows_loading_until_detail_resolves() {
    let gate = Arc::new(Gate::default());
    let mut fake = Fake::sample();
    fake.hold_incident = Some(Arc::clone(&gate));
    let mut dom = VirtualDom::new_with_props(incident, rp(fake.arc(), "i1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let loading = shown(&tree);
    has(&loading, "Loading…");
    assert!(!loading.contains("Branch outage"), "{loading}");
    assert!(!loading.contains("This record is unavailable"), "{loading}");
    gate.open();
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Branch outage");
    has(&now, "Router failed");
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn session_list_renders_rows() {
    let mut dom = VirtualDom::new_with_props(sessions, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in ["Support sessions", "Printer help", "requested · Fern", "SO-9"] {
        has(&text, needle);
    }
}

#[test]
fn session_record_renders_detail_and_capability() {
    let mut dom = VirtualDom::new_with_props(session, rp(Fake::sample().arc(), "s1"));
    let text = settle(&mut dom);
    for needle in [
        "Printer help",
        "Needs remote help",
        "Fern",
        "Capabilities",
        "CAP-1",
        "Session history",
    ] {
        has(&text, needle);
    }
}

#[test]
fn session_record_renders_scoped_denied_for_missing_record() {
    let mut dom = VirtualDom::new_with_props(session, rp(Fake::sample().arc(), "gone"));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("Support session not found"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
    assert!(!text.contains("Printer help"), "{text}");
    assert!(!text.contains("Needs remote help"), "{text}");
    assert!(!text.contains("CAP-1"), "{text}");
    assert!(!text.contains("Session history"), "{text}");
}

#[test]
fn sla_list_renders_policies_alerts_and_cases() {
    let mut dom = VirtualDom::new_with_props(sla, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Resolution-time watch",
        "Target escalations",
        "Cannot print breached",
        "Resolution-time policies",
        "Standard response",
        "Cases with a target",
        "Cannot print",
    ] {
        has(&text, needle);
    }
}

#[test]
fn portal_list_renders_binding_row() {
    let mut dom = VirtualDom::new_with_props(portals, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in [
        "Customer ticket access",
        "Cannot print updates",
        "pending_review · Acme Co",
        "ops@acme.example",
    ] {
        has(&text, needle);
    }
}

#[test]
fn portal_record_renders_binding() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::sample().arc(), "pb1"));
    let text = settle(&mut dom);
    for needle in ["Cannot print updates", "Printer is down on floor 3", "Acme Co"] {
        has(&text, needle);
    }
}

#[test]
fn service_team_list_renders_team_and_editor() {
    let mut dom = VirtualDom::new_with_props(teams, lp(Fake::sample().arc()));
    let text = settle(&mut dom);
    for needle in ["Service teams", "Field crew", "active", "New service team"] {
        has(&text, needle);
    }
}

#[test]
fn ticket_list_hides_previous_detail_while_next_ticket_loads() {
    let mut dom = VirtualDom::new_with_props(tickets, lp(Fake::holding().arc()));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Cannot print");
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Customer called about printer");
    click(&mut dom, &tree, "VPN slow");
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Ticket t2");
    assert!(!now.contains("Customer called about printer"), "{now}");
}

#[test]
fn ticket_record_rejects_detail_for_another_ticket() {
    let mut dom = VirtualDom::new_with_props(ticket, rp(Fake::lying().arc(), "t2"));
    let text = settle(&mut dom);
    has(&text, "Ticket not found");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Customer called about printer"), "{text}");
}

#[test]
fn portal_record_hides_decision_and_response_from_denied_role() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::sample().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "No customer access decision is available for your role.");
    has(&text, "A different authorized colleague must publish the response.");
    for needle in [
        "Approve customer access",
        "Reject customer access",
        "Revoke customer access",
        "Record customer access decision",
        "Publish customer response",
        "Customer-facing response",
    ] {
        assert!(!text.contains(needle), "{text}");
    }
}

#[test]
fn portal_record_hides_binding_when_scope_denied() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::denied().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    for needle in [
        "ops@acme.example",
        "Cannot print updates",
        "Printer is down on floor 3",
        "Record customer access decision",
        "Publish customer response",
        "Try again",
    ] {
        assert!(!text.contains(needle), "{text}");
    }
}

#[test]
fn portal_record_shows_decision_and_response_when_authorized() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::authorized().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "Approve customer access");
    has(&text, "Record customer access decision");
    has(&text, "Publish customer response");
    for needle in [
        "Revoke customer access",
        "No customer access decision is available for your role.",
        "A different authorized colleague must publish the response.",
    ] {
        assert!(!text.contains(needle), "{text}");
    }
}

#[test]
fn portal_record_shows_customer_portal_link_when_approved() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::approved().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "Cannot print updates");
    has(&text, "Customer Portal link · recipient sign-in required");
    has(&text, "/customer-portal/acme/tickets#support-ticket-pb1");
}

#[test]
fn portal_record_suppresses_customer_portal_link_before_approval_and_when_denied() {
    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::sample().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "Cannot print updates");
    assert!(!text.contains("Customer Portal link"), "{text}");
    assert!(!text.contains("/customer-portal/acme/tickets"), "{text}");

    let mut dom = VirtualDom::new_with_props(portal, rp(Fake::denied().arc(), "pb1"));
    let text = settle(&mut dom);
    has(&text, "This record is unavailable in your current work scope.");
    assert!(!text.contains("Customer Portal link"), "{text}");
    assert!(!text.contains("/customer-portal/acme/tickets"), "{text}");
    assert!(!text.contains("Cannot print updates"), "{text}");
}

#[test]
fn ticket_record_bind_evidence_pending_submit_ignores_repeat_and_keyboard() {
    let calls = Arc::new(AtomicUsize::new(0));
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(EvidenceFake {
        inner: Fake::sample(),
        pending: true,
        calls: Arc::clone(&calls),
        keys: Arc::clone(&keys),
        fail_ticket: None,
    });
    let mut dom = VirtualDom::new_with_props(ticket, rp(port, "t1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Bind reviewed file set");
    fill(&mut dom, &tree, "sup-evidence-set", "set-9");
    pump(&mut dom, &mut tree);
    fill(&mut dom, &tree, "sup-evidence-bind-reason", "Reviewed printer photo");
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Bind reviewed file set");
    pump(&mut dom, &mut tree);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    click(&mut dom, &tree, "Bind reviewed file set");
    pump(&mut dom, &mut tree);
    press_enter(&mut dom, &tree, "sup-evidence-bind-reason");
    pump(&mut dom, &mut tree);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(keys.lock().expect("bind keys").len(), 1);
    let now = shown(&tree);
    has(&now, "Bind reviewed file set");
    assert!(!now.contains("Evidence bound"), "{now}");
}

#[test]
fn ticket_record_bind_evidence_unknown_outcome_reuses_key_and_blocks_edit() {
    let calls = Arc::new(AtomicUsize::new(0));
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(EvidenceFake {
        inner: Fake::sample(),
        pending: false,
        calls: Arc::clone(&calls),
        keys: Arc::clone(&keys),
        fail_ticket: None,
    });
    let mut dom = VirtualDom::new_with_props(ticket, rp(port, "t1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Bind reviewed file set");
    fill(&mut dom, &tree, "sup-evidence-set", "set-9");
    pump(&mut dom, &mut tree);
    fill(&mut dom, &tree, "sup-evidence-bind-reason", "Reviewed printer photo");
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Bind reviewed file set");
    pump(&mut dom, &mut tree);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let now = shown(&tree);
    has(&now, "Outcome unknown");
    has(&now, "evidence store unreachable");
    click(&mut dom, &tree, "Bind reviewed file set");
    pump(&mut dom, &mut tree);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    {
        let held = keys.lock().expect("bind keys");
        assert_eq!(held.len(), 2);
        assert!(!held[0].is_empty());
        assert_eq!(held[0], held[1]);
    }
    fill(&mut dom, &tree, "sup-evidence-bind-reason", "Changed reason text");
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Bind reviewed file set");
    pump(&mut dom, &mut tree);
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    has(&shown(&tree), "The previous attempt may have reached the server.");
}

#[test]
fn ticket_record_resolve_pending_submit_ignores_repeat() {
    let changes = Arc::new(AtomicUsize::new(0));
    let port: Arc<dyn SupportPort> = Arc::new(PendingFake {
        inner: Fake::sample(),
        changes: Arc::clone(&changes),
        replies: Arc::new(AtomicUsize::new(0)),
        keys: Arc::new(Mutex::new(Vec::new())),
    });
    let mut dom = VirtualDom::new_with_props(ticket, rp(port, "t1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Record proposed resolution");
    click(&mut dom, &tree, "Record proposed resolution");
    pump(&mut dom, &mut tree);
    fill(&mut dom, &tree, "sup-act-reason", "Printer replaced and verified");
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Record change");
    pump(&mut dom, &mut tree);
    assert_eq!(changes.load(Ordering::SeqCst), 1);
    click(&mut dom, &tree, "Record change");
    pump(&mut dom, &mut tree);
    assert_eq!(changes.load(Ordering::SeqCst), 1);
    let now = shown(&tree);
    has(&now, "Record change");
    assert!(!now.contains("Change recorded"), "{now}");
}

#[test]
fn portal_record_reply_pending_submit_ignores_repeat() {
    let replies = Arc::new(AtomicUsize::new(0));
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(PendingFake {
        inner: Fake::authorized(),
        changes: Arc::new(AtomicUsize::new(0)),
        replies: Arc::clone(&replies),
        keys: Arc::clone(&keys),
    });
    let mut dom = VirtualDom::new_with_props(portal, rp(port, "pb1"));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Publish customer response");
    fill(&mut dom, &tree, "sup-portal-response-pb1", "The printer is repaired.");
    pump(&mut dom, &mut tree);
    fill(
        &mut dom,
        &tree,
        "sup-portal-response-reason-pb1",
        "Verified with the customer on site",
    );
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Publish customer response");
    pump(&mut dom, &mut tree);
    assert_eq!(replies.load(Ordering::SeqCst), 1);
    click(&mut dom, &tree, "Publish customer response");
    pump(&mut dom, &mut tree);
    assert_eq!(replies.load(Ordering::SeqCst), 1);
    let held = keys.lock().expect("reply keys");
    assert_eq!(held.len(), 1);
    assert!(!held[0].is_empty());
    drop(held);
    let now = shown(&tree);
    has(&now, "Publish customer response");
    assert!(!now.contains("Customer response published"), "{now}");
}

#[derive(Clone)]
struct EvidenceSwitchP {
    port: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<String>>>>,
}

fn switch_evidence(p: EvidenceSwitchP) -> Element {
    let current = use_signal(|| "t1".to_owned());
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(current);
        }
    }
    TicketRecord(p.port.clone(), "acme".to_owned(), current.read().clone())
}

#[test]
fn ticket_record_switch_to_evidence_error_drops_prior_ticket_evidence() {
    let calls = Arc::new(AtomicUsize::new(0));
    let keys = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(EvidenceFake {
        inner: Fake::sample(),
        pending: false,
        calls: Arc::clone(&calls),
        keys: Arc::clone(&keys),
        fail_ticket: Some("t2".to_owned()),
    });
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_evidence,
        EvidenceSwitchP {
            port,
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Cannot print");
    has(&before, "t1-photo.png");
    has(&before, "Bind reviewed file set");
    dom.in_runtime(|| {
        let mut current = held
            .lock()
            .expect("gate lock")
            .expect("evidence switch signal");
        current.set("t2".to_owned());
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "VPN slow");
    has(&now, "evidence unavailable for t2");
    assert!(!now.contains("t1-photo.png"), "{now}");
    assert!(!now.contains("Bind reviewed file set"), "{now}");
}

#[derive(Clone)]
struct SwitchP {
    first: Arc<dyn SupportPort>,
    second: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_tickets(p: SwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let port = if *on.read() { p.second.clone() } else { p.first.clone() };
    TicketList(port, "acme".to_owned())
}

#[test]
fn ticket_list_port_switch_drops_stale_in_flight_workspace() {
    let gate = Arc::new(Gate::default());
    let mut old = Fake::sample();
    old.tickets = vec![tk("t0", "Stale session ticket", "open", "")];
    old.hold_ws = Some(Arc::clone(&gate));
    let calls = Arc::clone(&old.ws_calls);
    let mut new = Fake::empty();
    new.tickets = vec![tk("t9", "New session ticket", "open", "Nok")];
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_tickets,
        SwitchP {
            first: old.arc(),
            second: new.arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    assert!(
        calls.load(Ordering::SeqCst) >= 1,
        "first workspace load must be in flight before the switch"
    );
    let before = shown(&tree);
    has(&before, "Loading…");
    assert!(!before.contains("Stale session ticket"), "{before}");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    gate.open();
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "New session ticket");
    has(&now, "Tickets returned: 1");
    assert!(!now.contains("Stale session ticket"), "{now}");
    assert!(!now.contains("support store is down"), "{now}");
    click(&mut dom, &tree, "New session ticket");
    pump(&mut dom, &mut tree);
    let detail = shown(&tree);
    has(&detail, "Ticket t9");
    has(&detail, "Customer called about printer");
    assert!(!detail.contains("Stale session ticket"), "{detail}");
}

fn live_hrefs(tree: &Tree) -> Vec<String> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<String>) {
        for (key, value) in &tree.els[idx].attrs {
            if key == "href" {
                out.push(value.clone());
            }
        }
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

#[derive(Clone)]
struct CaseSwitchP {
    first: Arc<dyn SupportPort>,
    second: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_case(p: CaseSwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    if *on.read() {
        CaseRecord(p.second.clone(), "acme".to_owned(), "t3".to_owned())
    } else {
        CaseRecord(p.first.clone(), "acme".to_owned(), "t2".to_owned())
    }
}

#[test]
fn case_record_switch_to_denied_drops_stale_contact_and_attachment() {
    let mut first = Fake::mixed();
    first.download = true;
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_case,
        CaseSwitchP {
            first: first.arc(),
            second: Fake::denied().arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Service cases");
    has(&before, "Order printer broken");
    has(&before, "Customer contact");
    has(&before, "Customer called about printer");
    has(&before, "photo.png");
    has(&before, "Download file");
    has(&before, "SO-9");
    has(&before, "Started remote diagnosis");
    let before_links = live_hrefs(&tree);
    assert!(
        before_links.iter().any(|href| href.contains("/ev1/content")),
        "{before_links:?}"
    );
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "This record is unavailable in your current work scope.");
    assert!(!now.contains("No access"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Order printer broken"), "{now}");
    assert!(!now.contains("Customer contact"), "{now}");
    assert!(!now.contains("Customer called about printer"), "{now}");
    assert!(!now.contains("photo.png"), "{now}");
    assert!(!now.contains("Download file"), "{now}");
    assert!(!now.contains("SO-9"), "{now}");
    assert!(!now.contains("Started remote diagnosis"), "{now}");
    let now_links = live_hrefs(&tree);
    assert!(
        !now_links.iter().any(|href| href.contains("ev1")),
        "{now_links:?}"
    );
}

#[test]
fn case_record_failure_recovers_when_authorized_port_arrives() {
    let mut second = Fake::mixed();
    second.tickets = vec![tk_kind(
        "t3",
        "Replacement printer broken",
        "open",
        "Nok",
        "sales_order",
    )];
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_case,
        CaseSwitchP {
            first: Fake::down().arc(),
            second: second.arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Service cases");
    has(&before, "support store is down");
    has(&before, "Try again");
    assert!(
        !before.contains("This record is unavailable in your current work scope."),
        "{before}"
    );
    assert!(!before.contains("Replacement printer broken"), "{before}");
    assert!(!before.contains("Loading…"), "{before}");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "Replacement printer broken");
    has(&now, "Customer called about printer");
    assert!(!now.contains("support store is down"), "{now}");
    assert!(
        !now.contains("This record is unavailable in your current work scope."),
        "{now}"
    );
    assert!(!now.contains("Loading…"), "{now}");
}

#[test]
fn ticket_list_denied_selection_shows_error_without_retry_or_detail() {
    let mut dom = VirtualDom::new_with_props(tickets, lp(Fake::denied_detail().arc()));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Tickets returned: 2");
    click(&mut dom, &tree, "Cannot print");
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Tickets returned: 2");
    has(&now, "Order printer broken");
    has(&now, "Ticket t1");
    has(&now, "No access");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Customer called about printer"), "{now}");
    assert!(!now.contains("Printer down on floor 3"), "{now}");
}

#[test]
fn case_list_denied_selection_clears_detail_and_keeps_rows() {
    let mut dom = VirtualDom::new_with_props(cases, lp(Fake::denied_detail().arc()));
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    has(&shown(&tree), "Cases returned: 1");
    click(&mut dom, &tree, "Order printer broken");
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service cases");
    has(&now, "Cases returned: 1");
    has(&now, "Order printer broken");
    assert!(!now.contains("Ticket t2"), "{now}");
    assert!(!now.contains("Customer called about printer"), "{now}");
    assert!(!now.contains("Printer down on floor 3"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
}

#[derive(Clone)]
struct IncidentSwitchP {
    first: Arc<dyn SupportPort>,
    second: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_incident(p: IncidentSwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let port = if *on.read() { p.second.clone() } else { p.first.clone() };
    IncidentRecord(port, "acme".to_owned(), "i1".to_owned())
}

#[test]
fn incident_record_switch_to_denied_drops_stale_detail() {
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_incident,
        IncidentSwitchP {
            first: Fake::sample().arc(),
            second: Fake::denied().arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Branch outage");
    has(&before, "Router failed");
    has(&before, "Cannot print");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "This record is unavailable in your current work scope.");
    assert!(!now.contains("Branch outage"), "{now}");
    assert!(!now.contains("Router failed"), "{now}");
    assert!(!now.contains("Cannot print"), "{now}");
    assert!(!now.contains("No access"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Incident not found"), "{now}");
}

#[derive(Clone)]
struct DeskSectionSwitchP {
    port: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_desk_section(p: DeskSectionSwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let section = if *on.read() { "history" } else { "overview" };
    DeskRecordSection(
        p.port.clone(),
        "acme".to_owned(),
        "t1".to_owned(),
        section.to_owned(),
    )
}

#[test]
fn desk_record_section_switch_to_denied_drops_active_detail() {
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_desk_section,
        DeskSectionSwitchP {
            port: Fake::mixed().arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Service desk");
    has(&before, "Cannot print");
    has(&before, "Printer down on floor 3");
    has(&before, "Customer called about printer");
    has(&before, "Started remote diagnosis");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Service desk");
    has(&now, "Desk ticket not found");
    assert!(!now.contains("Cannot print"), "{now}");
    assert!(!now.contains("Printer down on floor 3"), "{now}");
    assert!(!now.contains("Customer called about printer"), "{now}");
    assert!(!now.contains("Started remote diagnosis"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Loading…"), "{now}");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(false);
    });
    pump(&mut dom, &mut tree);
    let back = shown(&tree);
    has(&back, "Cannot print");
    has(&back, "Customer called about printer");
    assert!(!back.contains("Desk ticket not found"), "{back}");
    assert!(!back.contains("Loading…"), "{back}");
}

#[derive(Clone)]
struct IncidentSectionSwitchP {
    port: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_incident_section(p: IncidentSectionSwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let section = if *on.read() { "history" } else { "overview" };
    IncidentRecordSection(
        p.port.clone(),
        "acme".to_owned(),
        "i1".to_owned(),
        section.to_owned(),
    )
}

#[test]
fn incident_record_section_switch_to_denied_drops_active_detail() {
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_incident_section,
        IncidentSectionSwitchP {
            port: Fake::sample().arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Branch outage");
    has(&before, "Router failed");
    has(&before, "Cannot print");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "Incident not found");
    assert!(!now.contains("Branch outage"), "{now}");
    assert!(!now.contains("Router failed"), "{now}");
    assert!(!now.contains("Cannot print"), "{now}");
    assert!(!now.contains("Try again"), "{now}");
    assert!(!now.contains("Loading…"), "{now}");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(false);
    });
    pump(&mut dom, &mut tree);
    let back = shown(&tree);
    has(&back, "Branch outage");
    has(&back, "Router failed");
    assert!(!back.contains("Incident not found"), "{back}");
    assert!(!back.contains("Loading…"), "{back}");
}

struct SessionSpy {
    inner: Fake,
    changed: Arc<Mutex<Vec<String>>>,
}

impl SupportPort for SessionSpy {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        self.inner.list_tickets()
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        self.inner.get_ticket(id)
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        self.inner.list_incidents()
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        self.inner.get_incident(id)
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        self.inner.ticket_workspace()
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        self.inner.get_ticket_detail(id)
    }

    fn ticket_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        self.inner.ticket_history(id)
    }

    fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        self.inner.evidence_workspace(ticket_id)
    }

    fn evidence_download_url(&self, item: &EvidenceItem) -> Option<String> {
        self.inner.evidence_download_url(item)
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        self.inner.incident_workspace()
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        self.inner.get_incident_detail(id)
    }

    fn incident_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        self.inner.incident_history(id)
    }

    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        self.inner.session_workspace()
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        let mut session = sess();
        session.status = "pending".to_owned();
        session.effective_status = "pending".to_owned();
        session.can_approve = true;
        let found = (id == "s1").then(|| SessionDetail {
            capabilities: vec![SessionCapability {
                id: "c1".to_owned(),
                code: "CAP-1".to_owned(),
                status: "issued".to_owned(),
                reason: "Approved access".to_owned(),
                issued_by: "u2".to_owned(),
                version: 1,
            }],
            history: vec![SessionHistoryEvent {
                id: "h1".to_owned(),
                version: 1,
                action: "requested".to_owned(),
                reason: "Needs remote help".to_owned(),
                status: "requested".to_owned(),
            }],
            session,
        });
        Box::pin(async move { Ok(found) })
    }

    fn change_session_with_key<'a>(
        &'a self,
        id: &'a str,
        _change: &'a SessionChangeInput,
        _key: &'a str,
    ) -> Fut<'a, TicketResult> {
        self.changed
            .lock()
            .expect("changed lock")
            .push(id.to_owned());
        Box::pin(async move {
            Ok(TicketResult {
                id: "s1".to_owned(),
                status: "approved".to_owned(),
                version: 2,
            })
        })
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        self.inner.sla_workspace()
    }

    fn portal_workspace<'a>(&'a self, ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        self.inner.portal_workspace(ticket_id)
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        self.inner.get_portal_binding(id)
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.inner.service_team_options()
    }
}

#[derive(Clone)]
struct SessionSwitchP {
    first: Arc<dyn SupportPort>,
    second: Arc<dyn SupportPort>,
    gate: Arc<Mutex<Option<Signal<bool>>>>,
}

fn switch_session(p: SessionSwitchP) -> Element {
    let on = use_signal(|| false);
    {
        let mut gate = p.gate.lock().expect("gate lock");
        if gate.is_none() {
            *gate = Some(on);
        }
    }
    let port = if *on.read() {
        p.second.clone()
    } else {
        p.first.clone()
    };
    SessionRecord(port, "acme".to_owned(), "s1".to_owned())
}

#[test]
fn session_record_switch_to_denied_drops_detail_and_actions_then_recovers() {
    let changed = Arc::new(Mutex::new(Vec::new()));
    let first: Arc<dyn SupportPort> = Arc::new(SessionSpy {
        inner: Fake::sample(),
        changed: Arc::clone(&changed),
    });
    let held = Arc::new(Mutex::new(None));
    let mut dom = VirtualDom::new_with_props(
        switch_session,
        SessionSwitchP {
            first,
            second: Fake::denied().arc(),
            gate: Arc::clone(&held),
        },
    );
    let mut tree = Tree::new();
    tree.apply(dom.rebuild_to_vec());
    pump(&mut dom, &mut tree);
    let before = shown(&tree);
    has(&before, "Printer help");
    has(&before, "CAP-1");
    has(&before, "Session history");
    has(&before, "Approve temporary session");
    click(&mut dom, &tree, "Approve temporary session");
    pump(&mut dom, &mut tree);
    fill(&mut dom, &tree, "sup-session-reason", "Verified on site");
    pump(&mut dom, &mut tree);
    assert!(changed.lock().expect("changed lock").is_empty());
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(true);
    });
    pump(&mut dom, &mut tree);
    let now = shown(&tree);
    has(&now, "This record is unavailable in your current work scope.");
    for needle in [
        "Printer help",
        "Needs remote help",
        "CAP-1",
        "Session history",
        "Session actions",
        "Approve temporary session",
        "Record change",
        "Evidence and reason",
        "No access",
        "Try again",
        "Loading…",
    ] {
        assert!(!now.contains(needle), "{now}");
    }
    assert!(changed.lock().expect("changed lock").is_empty(), "{now}");
    dom.in_runtime(|| {
        let mut on = held.lock().expect("gate lock").expect("switch signal");
        on.set(false);
    });
    pump(&mut dom, &mut tree);
    let back = shown(&tree);
    has(&back, "Printer help");
    has(&back, "Approve temporary session");
    assert!(
        !back.contains("This record is unavailable in your current work scope."),
        "{back}"
    );
    assert!(!back.contains("Loading…"), "{back}");
    click(&mut dom, &tree, "Approve temporary session");
    pump(&mut dom, &mut tree);
    fill(&mut dom, &tree, "sup-session-reason", "Verified on site");
    pump(&mut dom, &mut tree);
    click(&mut dom, &tree, "Record change");
    pump(&mut dom, &mut tree);
    let done = shown(&tree);
    has(&done, "Change recorded");
    has(&done, "New status: approved (session version 2).");
    assert_eq!(
        *changed.lock().expect("changed lock"),
        vec!["s1".to_owned()]
    );
}

struct SectionSpy {
    inner: Fake,
    reads: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<String>>>,
}

impl SectionSpy {
    fn hit(&self, id: &str) {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().expect("seen lock").push(id.to_owned());
    }
}

impl SupportPort for SectionSpy {
    fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
        self.inner.list_tickets()
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        self.inner.get_ticket(id)
    }

    fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
        self.inner.list_incidents()
    }

    fn get_incident<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Incident>> {
        self.inner.get_incident(id)
    }

    fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
        self.inner.ticket_workspace()
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
        self.hit(id);
        self.inner.get_ticket_detail(id)
    }

    fn ticket_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<TicketEvent>> {
        self.inner.ticket_history(id)
    }

    fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
        self.inner.evidence_workspace(ticket_id)
    }

    fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
        self.inner.incident_workspace()
    }

    fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
        self.hit(id);
        self.inner.get_incident_detail(id)
    }

    fn incident_history<'a>(&'a self, id: &'a str) -> Fut<'a, Vec<IncidentEvent>> {
        self.inner.incident_history(id)
    }

    fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
        self.inner.session_workspace()
    }

    fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
        self.hit(id);
        self.inner.get_session_detail(id)
    }

    fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
        self.hit("sla");
        self.inner.sla_workspace()
    }

    fn get_sla_policy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SlaPolicyDetail>> {
        self.hit(id);
        let want = id.to_owned();
        Box::pin(async move {
            Ok((want == "p1").then(|| SlaPolicyDetail {
                id: "p1".to_owned(),
                name: "Standard response".to_owned(),
                status: "approved".to_owned(),
                version: 1,
                created_by: "u1".to_owned(),
                approved_by: String::new(),
                approved_at: None,
                created_at: 1_767_225_600_000,
                updated_at: 1_767_225_600_000,
                spec: SlaPolicySpec {
                    target_minutes: 480,
                    pause_while_waiting: true,
                    calendar: SlaCalendar {
                        timezone: "Asia/Bangkok".to_owned(),
                        weekdays: vec![1, 2, 3, 4, 5],
                        opens_at_minute: 540,
                        closes_at_minute: 1020,
                        holidays: Vec::new(),
                    },
                },
            }))
        })
    }

    fn portal_workspace<'a>(&'a self, ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
        self.inner.portal_workspace(ticket_id)
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        self.inner.get_portal_binding(id)
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.hit("team");
        self.inner.service_team_options()
    }
}

#[derive(Clone)]
struct SectionP {
    port: Arc<dyn SupportPort>,
    id: String,
    section: String,
}

fn ticket_section(p: SectionP) -> Element {
    TicketRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn desk_section(p: SectionP) -> Element {
    DeskRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn case_section(p: SectionP) -> Element {
    CaseRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn incident_section(p: SectionP) -> Element {
    IncidentRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn session_section(p: SectionP) -> Element {
    SessionRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn sla_section(p: SectionP) -> Element {
    SlaRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn team_section(p: SectionP) -> Element {
    ServiceTeamRecordSection(p.port, "acme".to_owned(), p.id, p.section)
}

fn section_spy(inner: Fake) -> (Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>, Arc<dyn SupportPort>) {
    let reads = Arc::new(AtomicUsize::new(0));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let port: Arc<dyn SupportPort> = Arc::new(SectionSpy {
        inner,
        reads: Arc::clone(&reads),
        seen: Arc::clone(&seen),
    });
    (reads, seen, port)
}

fn render_section(
    root: fn(SectionP) -> Element,
    port: Arc<dyn SupportPort>,
    id: &str,
    section: &str,
) -> String {
    let mut dom = VirtualDom::new_with_props(
        root,
        SectionP {
            port,
            id: id.to_owned(),
            section: section.to_owned(),
        },
    );
    settle(&mut dom)
}

#[test]
fn bad_record_section_is_not_found_before_owner_reads() {
    let cases: [(fn(SectionP) -> Element, &str, &str, &str, &[&str]); 7] = [
        (
            ticket_section,
            "t1",
            "missing-ticket",
            "Ticket not found",
            &["Cannot print", "Customer called about printer"],
        ),
        (
            desk_section,
            "t1",
            "missing-ticket",
            "Desk ticket not found",
            &["Cannot print", "Customer called about printer"],
        ),
        (
            case_section,
            "t2",
            "missing-ticket",
            "Case not found",
            &["Order printer broken"],
        ),
        (
            incident_section,
            "i1",
            "missing-incident",
            "Incident not found",
            &["Branch outage", "Router failed"],
        ),
        (
            session_section,
            "s1",
            "missing-session",
            "Support session not found",
            &["Printer help", "CAP-1"],
        ),
        (
            sla_section,
            "p1",
            "missing-policy",
            "Policy not found",
            &["Standard response"],
        ),
        (
            team_section,
            "team1",
            "missing-team",
            "Service team not found",
            &["Field crew"],
        ),
    ];
    for (root, valid, wrong, miss, forbidden) in cases {
        for id in [valid, wrong] {
            let (reads, _seen, port) = section_spy(Fake::mixed());
            let text = render_section(root, port, id, "history");
            has(&text, miss);
            assert_eq!(reads.load(Ordering::SeqCst), 0, "{text}");
            assert!(!text.contains("Loading…"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
            for needle in forbidden {
                assert!(!text.contains(needle), "{text}");
            }
        }
        let (reads, seen, port) = section_spy(Fake::mixed());
        let text = render_section(root, port, valid, "overview");
        assert!(
            reads.load(Ordering::SeqCst) >= 1,
            "overview must read owner detail: {text}"
        );
        assert!(!text.contains(miss), "{text}");
        let held = seen.lock().expect("seen lock");
        assert!(
            held.iter().any(|id| id == valid) || valid == "team1",
            "overview must request {valid}: {held:?}"
        );
    }
}

#[test]
fn bad_record_section_wrong_id_never_falls_back_to_unrelated_detail() {
    for root in [ticket_section, desk_section] {
        let (reads, _seen, port) = section_spy(Fake::lying());
        let text = render_section(root, port, "missing-ticket", "history");
        has(&text, "not found");
        assert_eq!(reads.load(Ordering::SeqCst), 0, "{text}");
        assert!(!text.contains("Cannot print"), "{text}");
        assert!(!text.contains("Customer called about printer"), "{text}");
        assert!(!text.contains("Loading…"), "{text}");
    }
}
