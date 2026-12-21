use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId};
use dioxus::prelude::{Element, VirtualDom};
use erpx_support_product_ui::port::{
    ContactNote, EvidenceItem, EvidenceWorkspace, Fut, Incident, IncidentCandidate, IncidentDetail,
    IncidentEvent, IncidentLink, IncidentPage, IncidentTicketSource, IncidentWorkspace,
    PortalBinding, PortalTicket, PortalWorkspace, Recipient, ServiceTeam, ServiceTeamCategoryChoice,
    ServiceTeamMemberChoice, ServiceTeamNodeChoice, ServiceTeamOptions,
    SessionCapability, SessionDetail, SessionHistoryEvent, SessionTicketSource, SessionWorkspace,
    SlaAlert, SlaCalendar, SlaClockItem, SlaPolicyChoice, SlaPolicyRecord, SlaPolicySpec,
    SlaWorkspace, SupportError, SupportPort, SupportSession, TeamHandler, Ticket,
    TicketDetail, TicketEvent, TicketPage, TicketWorkspace,
};
use erpx_support_product_ui::{
    CaseList, CaseRecord, DeskList, DeskRecord, IncidentList, IncidentRecord, PortalList,
    PortalRecord, ServiceTeamList, SessionList, SessionRecord, SlaList, SupportHome, TicketList,
    TicketRecord,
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

struct Fake {
    tickets: Vec<Ticket>,
    incidents: Vec<Incident>,
    fail: Option<SupportError>,
    hold: Option<String>,
    mismatch: bool,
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
            mismatch: false,
        }
    }

    fn empty() -> Self {
        Self {
            tickets: Vec::new(),
            incidents: Vec::new(),
            fail: None,
            hold: None,
            mismatch: false,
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
            mismatch: false,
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
        self.ready(TicketWorkspace {
            can_create: false,
            can_create_order: false,
            own_reports_only: false,
            sources: Vec::new(),
            items: self.tickets.clone(),
        })
    }

    fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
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
        self.ready(portal_ws())
    }

    fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
        let found = (id == "pb1").then(portal_ws);
        self.ready(found)
    }

    fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
        self.ready(team_opts())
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
    fn convert_form_data(&self, _e: &dioxus::html::PlatformEventData) -> dioxus::html::FormData { panic!("unsupported") }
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
    has(&text, "No access");
    assert!(!text.contains("Cannot print"), "{text}");
    assert!(!text.contains("Try again"), "{text}");
}

#[test]
fn case_list_renders_denied_state() {
    let mut dom = VirtualDom::new_with_props(cases, lp(Fake::denied().arc()));
    let text = settle(&mut dom);
    has(&text, "Service cases");
    has(&text, "No access");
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
    let text = settle(&mut dom);
    has(&text, "Service cases");
    has(&text, "Order printer broken");
}

#[test]
fn case_record_rejects_general_ticket() {
    let mut dom = VirtualDom::new_with_props(case_record, rp(Fake::mixed().arc(), "t1"));
    let text = settle(&mut dom);
    has(&text, "Case not found");
    assert!(!text.contains("Cannot print"), "{text}");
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
        "Cannot print",
        "Incident history",
        "Failover started",
    ] {
        has(&text, needle);
    }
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
