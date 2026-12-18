use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_manufacturing_product_ui::port::{
    Access, Fut, ManufacturingError, ManufacturingPort, OrderEvent, OrderEventPage,
    Recommendation, RecommendationPage, Scenario, ScenarioPage, Spec, SpecPage,
};
use erpx_manufacturing_product_ui::screens::{
    ManufacturingHome, OrderPanel, OrderRecord, ScenarioList, ScenarioRecord, SpecList, SpecRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn ManufacturingPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    slug: String,
    id: String,
}

fn home(props: RootProps) -> Element {
    ManufacturingHome(props.port.0, props.slug)
}

fn specs(props: RootProps) -> Element {
    SpecList(props.port.0, props.slug)
}

fn spec(props: RootProps) -> Element {
    SpecRecord(props.port.0, props.slug, props.id)
}

fn scenarios(props: RootProps) -> Element {
    ScenarioList(props.port.0, props.slug)
}

fn scenario(props: RootProps) -> Element {
    ScenarioRecord(props.port.0, props.slug, props.id)
}

fn order(props: RootProps) -> Element {
    OrderRecord(props.port.0, props.slug, props.id)
}

fn panel(props: RootProps) -> Element {
    OrderPanel(props.port.0, None, None, true, Access::none())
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
        port: Port(fake.arc()),
        slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

struct Fake {
    specs: Vec<Spec>,
    scenarios: Vec<Scenario>,
    recommendations: Vec<Recommendation>,
    order_events: Vec<OrderEvent>,
    access: Access,
    fail: Option<ManufacturingError>,
}

impl Fake {
    fn sample() -> Self {
        Self {
            specs: vec![
                Spec {
                    id: "spec1".to_owned(),
                    name: "Widget A".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod1".to_owned(),
                    batch_quantity_milli: 10_000,
                    expected_yield_bps: 9_500,
                    state: "approved".to_owned(),
                    version: 3,
                    line_count: 2,
                    operation_count: 1,
                },
                Spec {
                    id: "spec2".to_owned(),
                    name: "Widget B".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod2".to_owned(),
                    batch_quantity_milli: 2_500,
                    expected_yield_bps: 9_000,
                    state: "draft".to_owned(),
                    version: 1,
                    line_count: 1,
                    operation_count: 0,
                },
            ],
            scenarios: vec![Scenario {
                id: "scn1".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 3,
                demand_quantity_milli: 25_000,
                due_date: "2026-09-01".to_owned(),
                capacity_minutes: 480,
                state: "calculated".to_owned(),
                version: 2,
                shortage_count: 1,
            }],
            recommendations: vec![
                Recommendation {
                    id: "rec1".to_owned(),
                    scenario_id: "scn1".to_owned(),
                    scenario_version: 2,
                    recommended_quantity_milli: 25_000,
                    required_minutes: 300,
                    feasible_date: "2026-08-20".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
                Recommendation {
                    id: "rec2".to_owned(),
                    scenario_id: "scn-other".to_owned(),
                    scenario_version: 1,
                    recommended_quantity_milli: 5_000,
                    required_minutes: 60,
                    feasible_date: "2026-08-21".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
            ],
            order_events: vec![OrderEvent {
                id: "e1".to_owned(),
                order_id: "ord1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                actor_id: "planner1".to_owned(),
                reason: "approved recommendation".to_owned(),
                status: "planned".to_owned(),
                created_at: 100,
            }],
            access: Access {
                read: true,
                write: true,
                review: true,
                role: Some("planner".to_owned()),
            },
            fail: None,
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.specs.clear();
        fake.scenarios.clear();
        fake.recommendations.clear();
        fake.order_events.clear();
        fake
    }

    fn readonly() -> Self {
        let mut fake = Self::sample();
        fake.access = Access {
            read: true,
            write: false,
            review: false,
            role: Some("viewer".to_owned()),
        };
        fake
    }

    fn failing(error: ManufacturingError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }

    fn arc(self) -> Arc<dyn ManufacturingPort> {
        Arc::new(self)
    }

    fn ready<T>(&self, value: T) -> Fut<'_, T> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(value),
            }
        })
    }
}

impl ManufacturingPort for Fake {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        self.ready(SpecPage {
            items: self.specs.clone(),
            access: self.access.clone(),
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        let found = self.specs.iter().find(|spec| spec.id == id).cloned();
        self.ready(found)
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        self.ready(ScenarioPage {
            items: self.scenarios.clone(),
            access: self.access.clone(),
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        let found = self
            .scenarios
            .iter()
            .find(|scenario| scenario.id == id)
            .cloned();
        self.ready(found)
    }

    fn list_recommendations<'a>(&'a self) -> Fut<'a, RecommendationPage> {
        self.ready(RecommendationPage {
            items: self.recommendations.clone(),
            access: self.access.clone(),
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        let items: Vec<Recommendation> = self
            .recommendations
            .iter()
            .filter(|rec| rec.scenario_id == scenario_id)
            .cloned()
            .collect();
        self.ready(RecommendationPage {
            items,
            access: self.access.clone(),
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        let found = self
            .recommendations
            .iter()
            .find(|rec| rec.id == id)
            .cloned();
        self.ready(found)
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        let items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == order_id)
            .cloned()
            .collect();
        self.ready(OrderEventPage {
            items,
            access: self.access.clone(),
        })
    }
}

#[test]
fn home_renders_tiles() {
    let out = render(home, props(Fake::sample(), ""));
    for needle in [
        "Manufacturing home",
        "Manufacturing · acme",
        "Specifications",
        "Planning scenarios",
        "Planned demand",
        "25.000",
        "Scenario shortages",
        "Proposed recommendations",
        "Loaded",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn home_renders_empty_tiles() {
    let out = render(home, props(Fake::empty(), ""));
    for needle in [
        "Manufacturing home",
        "Specifications",
        "Planning scenarios",
        "Planned demand",
        "Proposed recommendations",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Widget A");
    assert_lacks(&out, "25.000");
}

#[test]
fn home_renders_error_caption() {
    let out = render(
        home,
        props(
            Fake::failing(ManufacturingError::Unavailable(
                "manufacturing store is down".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&out, "Manufacturing home");
    assert_has(&out, "manufacturing store is down");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_list_renders_rows_and_create() {
    let out = render(specs, props(Fake::sample(), ""));
    for needle in [
        "Specifications",
        "New specification",
        "Widget A",
        "make · approved",
        "10.000",
        "Widget B",
        "make · draft",
        "2.500",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn spec_list_renders_empty_state() {
    let out = render(specs, props(Fake::empty(), ""));
    assert_has(&out, "No specifications yet");
    assert_has(&out, "New specifications will appear here as soon as they arrive.");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_list_renders_unauthorized_sign_in() {
    let out = render(
        specs,
        props(Fake::failing(ManufacturingError::Unauthorized), ""),
    );
    assert_has(&out, "Sign-in required");
    assert_has(&out, "your session has expired");
    assert_has(&out, "Try again");
    assert_lacks(&out, "Widget A");
    assert_lacks(&out, "New specification");
}

#[test]
fn spec_record_renders_approved_detail_and_retire() {
    let out = render(spec, props(Fake::sample(), "spec1"));
    for needle in [
        "Specification",
        "Widget A",
        "Output product",
        "prod1",
        "Batch quantity",
        "10.000",
        "Expected yield",
        "9500 bps",
        "approved",
        "Review reason",
        "Retire specification",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Approve specification");
}

#[test]
fn spec_record_renders_draft_review_actions() {
    let out = render(spec, props(Fake::sample(), "spec2"));
    for needle in [
        "Widget B",
        "9000 bps",
        "draft",
        "Review reason",
        "Approve specification",
        "Reject specification",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "Retire specification");
}

#[test]
fn spec_record_renders_not_found() {
    let out = render(spec, props(Fake::sample(), "gone"));
    assert_has(&out, "Specification not found");
    assert_has(&out, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&out, "Widget A");
}

#[test]
fn spec_record_readonly_hides_review() {
    let out = render(spec, props(Fake::readonly(), "spec2"));
    assert_has(&out, "Widget B");
    assert_has(&out, "cannot review it");
    assert_lacks(&out, "Approve specification");
    assert_lacks(&out, "Reject specification");
}

#[test]
fn spec_record_renders_forbidden() {
    let out = render(
        spec,
        props(Fake::failing(ManufacturingError::Forbidden), "spec1"),
    );
    assert_has(&out, "No permission");
    assert_has(&out, "You don't have permission");
    assert_has(&out, "Try again");
    assert_lacks(&out, "Widget A");
}

#[test]
fn scenario_list_renders_rows_and_create() {
    let out = render(scenarios, props(Fake::sample(), ""));
    for needle in [
        "Planning scenarios",
        "New planning scenario",
        "scn1",
        "calculated · 2026-09-01",
        "25.000",
        "Production progress",
        "Work order id",
        "View production progress",
        "Enter a work order id to see its production progress.",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn scenario_list_renders_empty_state() {
    let out = render(scenarios, props(Fake::empty(), ""));
    assert_has(&out, "No planning scenarios yet");
    assert_has(&out, "New planning scenarios will appear here as soon as they arrive.");
    assert_lacks(&out, "scn1");
}

#[test]
fn scenario_record_renders_detail_recommendation_and_cancel() {
    let out = render(scenario, props(Fake::sample(), "scn1"));
    for needle in [
        "Planning scenario",
        "Specification",
        "spec1 · v3",
        "Demand quantity",
        "25.000",
        "Due date",
        "2026-09-01",
        "Capacity minutes",
        "480",
        "Shortages",
        "rec1",
        "scn1 · v2",
        "Recommended quantity",
        "Required minutes",
        "300",
        "Feasible date",
        "2026-08-20",
        "proposed",
        "Review reason",
        "Approve recommendation",
        "Reject recommendation",
        "Cancellation reason",
        "Cancel scenario",
        "Production progress",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "rec2");
    assert_lacks(&out, "No recommendation for this scenario yet.");
}

#[test]
fn scenario_record_renders_not_found() {
    let out = render(scenario, props(Fake::sample(), "gone"));
    assert_has(&out, "Planning scenario not found");
    assert_has(&out, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&out, "scn1");
}

#[test]
fn scenario_record_readonly_hides_review_and_cancel() {
    let out = render(scenario, props(Fake::readonly(), "scn1"));
    assert_has(&out, "rec1");
    assert_has(&out, "cannot review it");
    assert_has(&out, "cannot cancel it");
    assert_lacks(&out, "Approve recommendation");
    assert_lacks(&out, "Reject recommendation");
    assert_lacks(&out, "Cancel scenario");
}

#[test]
fn order_record_renders_planned_progress_and_reserve() {
    let out = render(order, props(Fake::sample(), "ord1"));
    for needle in [
        "Work order",
        "Production progress",
        "ord1",
        "planned",
        "create",
        "v1 · create",
        "planned · approved recommendation",
        "planner1",
        "Reservation hold (minutes)",
        "Reservation reason",
        "Reserve materials",
        "Cancel work order",
    ] {
        assert_has(&out, needle);
    }
}

#[test]
fn order_record_renders_empty_for_unknown_order() {
    let out = render(order, props(Fake::sample(), "gone"));
    assert_has(&out, "Production progress");
    assert_has(&out, "No production events were returned");
    assert_lacks(&out, "Reserve materials");
    assert_lacks(&out, "planner1");
}

#[test]
fn order_record_readonly_shows_reserve_permission_note() {
    let out = render(order, props(Fake::readonly(), "ord1"));
    assert_has(&out, "ord1");
    assert_has(&out, "cannot reserve materials here");
    assert_has(&out, "records.write permission");
    assert_lacks(&out, "Reserve materials");
}

#[test]
fn order_panel_renders_lookup_prompt() {
    let out = render(panel, props(Fake::sample(), ""));
    for needle in [
        "Production progress",
        "Work order id",
        "View production progress",
        "Enter a work order id to see its production progress.",
    ] {
        assert_has(&out, needle);
    }
    assert_lacks(&out, "planner1");
}
