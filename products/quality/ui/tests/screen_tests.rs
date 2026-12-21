use std::sync::{Arc, Mutex};

use dioxus::prelude::{Element, VirtualDom};
use erpx_client::{Context, Transport, TransportResponse};
use erpx_quality_product_ui::QualityRoute;

type Calls = Vec<(String, String, Vec<(String, String)>)>;

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Calls>>,
    body: String,
}

impl Rec {
    fn new(body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            body: body.to_owned(),
        }
    }

    fn calls(&self) -> Calls {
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
        Ok(TransportResponse {
            status: 200,
            body: self.body.clone(),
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

struct Cell {
    rec: Rec,
    company: &'static str,
    user: &'static str,
}

#[derive(Clone)]
struct SwitchProps {
    current: Arc<Mutex<Cell>>,
}

fn switch_root(props: SwitchProps) -> Element {
    let (rec, company, user) = {
        let cell = props.current.lock().expect("switch props");
        (cell.rec.clone(), cell.company, cell.user)
    };
    let context = Context::new(company, "asg-1", 7, 3, Some("bkk".to_owned()), None)
        .expect("context");
    QualityRoute(
        rec,
        "https://acme.example.test".to_owned(),
        "acme".to_owned(),
        None,
        Vec::new(),
        Some(context),
        Some(user.to_owned()),
    )
}

fn settle(dom: &mut VirtualDom) {
    for _ in 0..48 {
        dom.process_events();
        if dom.render_immediate_to_vec().edits.is_empty() {
            break;
        }
    }
}

fn header<'a>(call: &'a (String, String, Vec<(String, String)>), name: &str) -> Option<&'a str> {
    call.2
        .iter()
        .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn workspace_body() -> &'static str {
    r#"{"data":{"holds":[],"stock":[],"lots":[],"products":[],"specifications":[],"specMetrics":[],"canHold":false,"canManageSpecs":false}}"#
}

#[test]
fn quality_route_context_switch_rebuilds_port() {
    let rec = Rec::new(workspace_body());
    let cell = Arc::new(Mutex::new(Cell {
        rec: rec.clone(),
        company: "co-1",
        user: "u-1",
    }));
    let mut dom = VirtualDom::new_with_props(
        switch_root,
        SwitchProps {
            current: cell.clone(),
        },
    );
    let _ = dom.rebuild_to_vec();
    settle(&mut dom);
    let before = rec.calls();
    assert!(!before.is_empty(), "initial workspace fetch missing");
    for call in &before {
        assert_eq!(call.0, "GET");
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-1"));
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-1"));
    }
    let switched_at = before.len();
    {
        let mut switched = cell.lock().expect("switch props");
        switched.company = "co-2";
        switched.user = "u-2";
    }
    dom.mark_all_dirty();
    settle(&mut dom);
    let after = rec.calls();
    let fresh = &after[switched_at..];
    assert!(!fresh.is_empty(), "context switch did not refetch");
    for call in fresh {
        assert_eq!(call.0, "GET");
        assert_eq!(header(call, "x-erpx-context-company"), Some("co-2"));
        assert_eq!(header(call, "x-erpx-context-user"), Some("u-2"));
    }
}
