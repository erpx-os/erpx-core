use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::Duration;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_supply_product_ui::port::{
    HttpSupplyPort, RfqCreateInput, RfqCreateLine, StockCountPageQuery, SupplyError, SupplyPort,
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

struct Sock;

impl Sock {
    fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&str>,
    ) -> Result<TransportResponse, String> {
        let rest = url
            .strip_prefix("http://")
            .ok_or_else(|| format!("unsupported url {url}"))?;
        let (authority, path) = match rest.find('/') {
            Some(index) => (&rest[..index], &rest[index..]),
            None => (rest, "/"),
        };
        let mut stream = TcpStream::connect(authority)
            .map_err(|error| error.to_string())?;
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .map_err(|error| error.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(10)))
            .map_err(|error| error.to_string())?;
        let mut req = format!("{method} {path} HTTP/1.1\r\nhost: {authority}\r\n");
        for (name, value) in headers {
            if !name.eq_ignore_ascii_case("host") {
                req.push_str(&format!("{name}: {value}\r\n"));
            }
        }
        if let Some(body) = body {
            req.push_str(&format!("content-length: {}\r\n", body.len()));
        }
        req.push_str("connection: close\r\n\r\n");
        if let Some(body) = body {
            req.push_str(body);
        }
        stream
            .write_all(req.as_bytes())
            .map_err(|error| error.to_string())?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|error| error.to_string())?;
        let text = String::from_utf8(raw).map_err(|error| error.to_string())?;
        let (head, reply_body) = text
            .split_once("\r\n\r\n")
            .ok_or_else(|| "malformed http reply".to_owned())?;
        let status: u16 = head
            .split_whitespace()
            .nth(1)
            .and_then(|token| token.parse().ok())
            .ok_or_else(|| "malformed http status".to_owned())?;
        Ok(TransportResponse {
            status,
            body: reply_body.to_owned(),
        })
    }
}

impl Transport for Sock {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.send("GET", url, headers, None)
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("POST", url, headers, Some(body))
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.send("PATCH", url, headers, Some(body))
    }
}

struct Row {
    id: String,
    title: String,
    needed_date: String,
}

struct Db {
    rows: Vec<Row>,
    by_key: Vec<(String, String)>,
    seen_company: Vec<String>,
    landed_lot_receipt: Option<serde_json::Value>,
    landed_id_tamper: bool,
    transit_tamper: Option<&'static str>,
    seen_paths: Vec<String>,
    register_tamper: Option<&'static str>,
    counts_tamper: Option<&'static str>,
    warehouses_tamper: Option<&'static str>,
}

impl Db {
    fn row_json(row: &Row) -> String {
        serde_json::json!({
            "id": row.id,
            "title": row.title,
            "status": "collecting",
            "currency": "THB",
            "needed_date": row.needed_date,
            "version": 1,
        })
        .to_string()
    }

    fn landed_detail_json(receipt: &Option<serde_json::Value>, id_tamper: bool) -> String {
        let mut body = serde_json::json!({
            "data": {
                "cost": {
                    "id": "landed-1", "number": "LC-1", "status": "submitted",
                    "version": 1, "fulfillment_id": "fulfillment-1",
                    "fulfillment_number": "FR-1", "order_id": "order-1",
                    "order_number": "PO-1", "cost_date": "2026-12-01",
                    "description": "Freight charges", "allocation_method": "quantity",
                    "amount_minor": 5000, "currency": "THB",
                    "credit_account_id": "account-1", "warehouse_name": "Main warehouse"
                },
                "lines": [{
                    "id": "lline-1", "landed_cost_id": "landed-1",
                    "product_id": "product-1", "sku": "SKU-1", "name": "Widget",
                    "unit": "pcs", "tracking_mode": "none",
                    "quantity_milli": 1000, "receipt_value_minor": 4000,
                    "allocated_minor": 500
                }],
                "lots": [{
                    "id": "llot-1", "landed_cost_line_id": "lline-1",
                    "lot_id": "lot-1", "lot_code": "LOT-1", "serial_number": null,
                    "quantity_milli": 1000, "receipt_value_minor": 4000,
                    "allocated_minor": 500
                }],
                "events": [{
                    "id": "levent-1", "landed_cost_id": "landed-1",
                    "action": "created", "actor_id": "user-1",
                    "reason": "Created", "created_at": 1700000000000_i64
                }]
            }
        });
        if id_tamper {
            body["data"]["cost"]["id"] = serde_json::json!("landed-9");
        }
        let lot = body["data"]["lots"][0].as_object_mut().expect("lot object");
        match receipt {
            Some(value) => {
                lot.insert("receipt_value_minor".to_owned(), value.clone());
            }
            None => {
                lot.remove("receipt_value_minor");
            }
        }
        body.to_string()
    }

    fn transit_detail_json(tamper: Option<&str>) -> String {
        let mut body = serde_json::json!({
            "data": {
                "transit": {
                    "id": "transit-1", "number": "TR-1", "status": "in_transit",
                    "version": 2, "transfer_id": "transfer-1",
                    "source_name": "Main warehouse", "target_name": "Spare warehouse",
                    "due_date": "2026-12-20", "currency": "THB",
                    "dispatch_date": "2026-12-18", "tracking_reference": "TRK-1",
                    "pending_losses": 0, "receivable_count": 0
                },
                "lines": [{
                    "id": "line-1", "transit_id": "transit-1",
                    "product_id": "product-1", "sku": "SKU-1",
                    "name": "Widget", "tracking_mode": "none",
                    "quantity_milli": 1000, "received_milli": 0, "lost_milli": 0,
                    "pending_loss_milli": 0, "value_minor": 100, "settled_value_minor": 0
                }],
                "lots": [{
                    "id": "lot-1", "transit_line_id": "line-1",
                    "lot_code": null, "serial_number": null, "expiry_date": null,
                    "quantity_milli": 1000, "received_milli": 0, "lost_milli": 0,
                    "pending_loss_milli": 0
                }],
                "events": [{
                    "id": "event-1", "transit_id": "transit-1", "kind": "dispatch", "line_id": null,
                    "quantity_milli": 0, "movement_date": "2026-12-18",
                    "evidence": "Dispatched from Main warehouse",
                    "actor_id": "user-1", "proposal_id": null, "resolution": null
                }]
            }
        });
        match tamper {
            Some("foreign_line") => {
                body["data"]["lines"][0]["transit_id"] = serde_json::json!("transit-9");
            }
            Some("orphan_lot") => {
                body["data"]["lots"][0]["transit_line_id"] = serde_json::json!("line-9");
            }
            Some("foreign_event") => {
                body["data"]["events"][0]["transit_id"] = serde_json::json!("transit-9");
            }
            Some("orphan_event") => {
                body["data"]["events"][0]["line_id"] = serde_json::json!("line-9");
            }
            _ => {}
        }
        body.to_string()
    }

    fn register_json(tamper: Option<&str>) -> String {
        let mut body = serde_json::json!({
            "data": {
                "stock": [{
                    "warehouseId": "warehouse-1", "productId": "product-1",
                    "sku": "AB-1", "name": "Widget", "unit": "pcs",
                    "trackingMode": "lot", "warehouseName": "Main",
                    "quantityMilli": 12000, "reservedMilli": 2000,
                    "quarantinedMilli": 0, "inTransitMilli": 3000,
                    "valueMinor": 9900, "version": 4, "availableMilli": 10000
                }],
                "lots": [{
                    "id": "lot-1", "warehouseId": "warehouse-1",
                    "productId": "product-1", "sku": "AB-1",
                    "trackingMode": "lot", "warehouseName": "Main",
                    "lotCode": "L1", "serialNumber": null,
                    "manufacturedDate": "2026-01-01", "expiryDate": "2027-01-01",
                    "status": "active", "quantityMilli": 12000,
                    "valueMinor": 9900, "version": 2,
                    "qualityHoldMilli": 1000, "qualityStatus": null
                }],
                "counts": [{
                    "id": "count-1", "number": "CNT-1", "status": "posted",
                    "version": 3, "countDate": "2026-12-01",
                    "reason": "Physical count", "warehouseId": "warehouse-1",
                    "warehouseName": "Main", "netValueMinor": -500,
                    "postedAt": 1734300000, "journalId": "journal-1",
                    "initialPhysicalSource": false,
                    "createdAt": 1734200000, "updatedAt": 1734300000
                }],
                "totals": {
                    "trackedQuantityMilli": 12000, "trackedValueMinor": 9900,
                    "lotQuantityMilli": 12000, "lotValueMinor": 9900,
                    "consistent": true
                },
                "currency": "THB"
            }
        });
        match tamper {
            Some("available") => {
                body["data"]["stock"][0]["availableMilli"] = serde_json::json!(9000);
            }
            Some("totals") => {
                body["data"]["totals"]["lotQuantityMilli"] = serde_json::json!(11000);
            }
            _ => {}
        }
        body.to_string()
    }

    fn counts_page_json(tamper: Option<&str>) -> String {
        let mut body = serde_json::json!({
            "data": {
                "items": [
                    {
                        "id": "count-1", "number": "CNT-1", "status": "draft",
                        "version": 2, "count_date": "2026-12-01",
                        "reason": "Cycle count", "warehouse_name": "Main",
                        "net_value_minor": -500, "currency": "THB",
                        "page_key": "2026-12-02 03:04:05+00"
                    },
                    {
                        "id": "count-2", "number": "CNT-2", "status": "posted",
                        "version": 4, "count_date": "2026-12-03",
                        "reason": "Recount", "warehouse_name": "Main",
                        "net_value_minor": 750, "currency": "THB",
                        "page_key": "2026-12-04 03:04:05+00"
                    }
                ],
                "nextCursor": "cursor-1",
                "previousCursor": "cursor-0",
                "hasMore": true
            }
        });
        match tamper {
            Some("duplicate") => {
                let first = body["data"]["items"][0].clone();
                body["data"]["items"][1] = first;
            }
            Some("has_more") => {
                body["data"]["hasMore"] = serde_json::json!(false);
            }
            _ => {}
        }
        body.to_string()
    }

    fn commerce_json(tamper: Option<&str>) -> String {
        let mut body = serde_json::json!({
            "data": {
                "orders": [], "parties": [], "products": [],
                "warehouses": [
                    {
                        "id": "warehouse-1", "company_id": "co1",
                        "branch_id": "branch-1", "code": "WH1",
                        "name": "Main warehouse", "status": "active",
                        "version": 2
                    },
                    {
                        "id": "warehouse-2", "company_id": "co1",
                        "branch_id": "branch-1", "code": "WH2",
                        "name": "Spare warehouse", "status": "archived",
                        "version": 1
                    }
                ],
                "currency": "THB"
            }
        });
        match tamper {
            Some("duplicate") => {
                body["data"]["warehouses"][1]["id"] =
                    serde_json::json!("warehouse-1");
            }
            Some("missing") => {
                body["data"]
                    .as_object_mut()
                    .expect("data object")
                    .remove("warehouses");
            }
            _ => {}
        }
        body.to_string()
    }

    fn handle(&mut self, method: &str, path: &str, headers: &[(String, String)], body: &str) -> (u16, String) {
        if let Some((_, value)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        {
            self.seen_company.push(value.clone());
        }
        self.seen_paths.push(path.to_owned());
        let path = path.split('?').next().unwrap_or_default();
        let auth = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str());
        match auth {
            Some("Bearer transit-ok") => {}
            None => {
                return (
                    401,
                    r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#.to_owned(),
                )
            }
            Some("Bearer pilot-allowed") => {}
            Some("Bearer landed-live-token") => {}
            Some(_) => {
                return (
                    403,
                    r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant Procurement access."}}"#
                        .to_owned(),
                )
            }
        }
        let base = "/api/v1/holdings/acme/procurement-rfqs";
        if path == base && method == "GET" {
            let rows: Vec<String> = self.rows.iter().map(Self::row_json).collect();
            return (
                200,
                format!(r#"{{"data":{{"rfqs":[{}],"currency":"THB"}}}}"#, rows.join(",")),
            );
        }
        if path == base && method == "POST" {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            if let Some((_, id)) = self.by_key.iter().find(|(seen, _)| *seen == key) {
                return (
                    201,
                    serde_json::json!({"data": {"id": id, "version": 1}}).to_string(),
                );
            }
            let parsed: serde_json::Value = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
            let title = parsed["title"].as_str().unwrap_or_default().to_owned();
            let needed = parsed["neededDate"].as_str().unwrap_or_default().to_owned();
            let id = format!("rfq-{key}");
            self.by_key.push((key, id.clone()));
            self.rows.push(Row {
                id: id.clone(),
                title,
                needed_date: needed,
            });
            return (
                201,
                serde_json::json!({"data": {"id": id, "version": 1}}).to_string(),
            );
        }
        if path == "/api/v1/holdings/acme/landed-costs/landed-1" && method == "GET" {
            return (
                200,
                Self::landed_detail_json(&self.landed_lot_receipt, self.landed_id_tamper),
            );
        }
        if method == "GET" {
            if path == "/api/v1/holdings/acme/inventory/stock-register" {
                return (200, Self::register_json(self.register_tamper));
            }
            if path == "/api/v1/holdings/acme/stock-counts/page" {
                return (200, Self::counts_page_json(self.counts_tamper));
            }
            if path == "/api/v1/holdings/acme/commerce" {
                return (200, Self::commerce_json(self.warehouses_tamper));
            }
            if let Some(rest) = path.strip_prefix("/api/v1/holdings/acme/landed-costs/")
            {
                if !rest.is_empty() && !rest.contains('/') {
                    return (
                        404,
                        r#"{"error":{"code":"LANDED_COST_NOT_FOUND","message":"Landed cost not found in this scope."}}"#
                            .to_owned(),
                    );
                }
            }
        }
        if method == "GET" {
            if path == "/api/v1/holdings/acme/stock-transit/transit-1" {
                return (200, Self::transit_detail_json(self.transit_tamper));
            }
            if path.starts_with("/api/v1/holdings/acme/stock-transit/") {
                return (
                    404,
                    r#"{"error":{"code":"TRANSIT_NOT_FOUND","message":"Stock in transit not found in this scope."}}"#
                        .to_owned(),
                );
            }
        }
        if method == "GET" {
            if let Some(id) = path.strip_prefix(base).and_then(|rest| rest.strip_prefix('/')) {
                if let Some(row) = self.rows.iter().find(|row| row.id == id) {
                    return (
                        200,
                        format!(
                            r#"{{"data":{{"rfq":{},"lines":[],"offers":[],"offerLines":[],"events":[],"current":[],"sourceBlocked":false,"canPrepare":true,"canApprove":false,"canCancel":true}}}}"#,
                            Self::row_json(row)
                        ),
                    );
                }
            }
        }
        (
            404,
            r#"{"error":{"code":"RFQ_NOT_FOUND","message":"Quotation request not found in this scope."}}"#
                .to_owned(),
        )
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        401 => "Unauthorized",
        403 => "Forbidden",
        _ => "Not Found",
    }
}

fn serve(db: Arc<Mutex<Db>>) -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let addr = listener.local_addr().expect("addr");
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else {
                continue;
            };
            let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut head_end = None;
            let mut want = 0usize;
            loop {
                match stream.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        raw.extend_from_slice(&buf[..count]);
                        if head_end.is_none() {
                            if let Some(pos) = raw
                                .windows(4)
                                .position(|window| window == b"\r\n\r\n")
                            {
                                head_end = Some(pos + 4);
                                let head = String::from_utf8_lossy(&raw[..pos]).into_owned();
                                want = head
                                    .lines()
                                    .find_map(|line| {
                                        let (name, value) =
                                            line.split_once(':')?;
                                        if name
                                            .trim()
                                            .eq_ignore_ascii_case("content-length")
                                        {
                                            value.trim().parse::<usize>().ok()
                                        } else {
                                            None
                                        }
                                    })
                                    .unwrap_or(0);
                            }
                        }
                        if let Some(end) = head_end {
                            if raw.len() >= end + want {
                                break;
                            }
                        }
                    }
                }
            }
            let Some(end) = head_end else {
                continue;
            };
            let head = String::from_utf8_lossy(&raw[..end]).into_owned();
            let mut lines = head.lines();
            let request_line = lines.next().unwrap_or_default().to_owned();
            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            let headers: Vec<(String, String)> = lines
                .filter_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    Some((name.trim().to_owned(), value.trim().to_owned()))
                })
                .collect();
            let body = String::from_utf8_lossy(&raw[end..]).into_owned();
            let (status, reply) = {
                let mut guard = db.lock().expect("db lock");
                guard.handle(&method, &path, &headers, &body)
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                status,
                reason(status),
                reply.len(),
                reply
            );
        }
    });
    addr
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn port(addr: std::net::SocketAddr, auth: Option<&str>) -> HttpSupplyPort<Sock> {
    let mut headers = vec![("host".to_owned(), "127.0.0.1".to_owned())];
    if let Some(auth) = auth {
        headers.push(("authorization".to_owned(), auth.to_owned()));
    }
    HttpSupplyPort::new(format!("http://{addr}"), "acme", headers, Sock).with_context(ctx())
}

fn input(title: &str) -> RfqCreateInput {
    RfqCreateInput {
        title: title.to_owned(),
        warehouse_id: "wh1".to_owned(),
        needed_date: "2027-02-01".to_owned(),
        demand_evidence: "Demand from facilities team".to_owned(),
        lines: vec![RfqCreateLine {
            product_id: "prod1".to_owned(),
            quantity: "12.5".to_owned(),
        }],
    }
}

fn start() -> (std::net::SocketAddr, Arc<Mutex<Db>>) {
    let db = Arc::new(Mutex::new(Db {
        rows: Vec::new(),
        by_key: Vec::new(),
        seen_company: Vec::new(),
        landed_lot_receipt: Some(serde_json::json!(4000)),
        landed_id_tamper: false,
        transit_tamper: None,
        seen_paths: Vec::new(),
        register_tamper: None,
        counts_tamper: None,
        warehouses_tamper: None,
    }));
    let addr = serve(db.clone());
    (addr, db)
}

#[test]
fn live_create_replay_list_get_round_trip() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let key = "supply-live-rfq-000000000000000000000001";
    let receipt = run(allowed.create_rfq(&input("New chairs quote"), key)).expect("create");
    assert_eq!(receipt.version, 1);
    assert!(!receipt.id.is_empty());
    let replay = run(allowed.create_rfq(&input("New chairs quote"), key)).expect("replay");
    assert_eq!(replay, receipt);
    let page = run(allowed.list_rfqs()).expect("list");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, receipt.id);
    assert_eq!(page.items[0].title, "New chairs quote");
    assert_eq!(page.items[0].needed_date, "2027-02-01");
    assert_eq!(page.items[0].status, "collecting");
    assert_eq!(page.items[0].currency, "THB");
    let got = run(allowed.get_rfq(&receipt.id))
        .expect("get")
        .expect("some rfq");
    assert_eq!(got, page.items[0]);
    let again = run(allowed.get_rfq(&receipt.id))
        .expect("get again")
        .expect("some rfq");
    assert_eq!(again, got);
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|company| company == "co1"));
}

#[test]
fn live_denied_rejected_and_nothing_persisted() {
    let (addr, _db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let denied = port(addr, Some("Bearer pilot-denied"));
    let key = "supply-live-rfq-000000000000000000000002";
    let receipt = run(allowed.create_rfq(&input("New chairs quote"), key)).expect("create");
    let err = run(
        denied.create_rfq(
            &input("Sneaky laptops quote"),
            "supply-live-rfq-000000000000000000000003",
        ),
    )
    .expect_err("denied create must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let err = run(denied.list_rfqs()).expect_err("denied list must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let err = run(denied.get_rfq(&receipt.id)).expect_err("denied get must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let page = run(allowed.list_rfqs()).expect("list after denied");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].title, "New chairs quote");
}

#[test]
fn live_missing_is_none_and_unauthenticated_is_distinct() {
    let (addr, _db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let anon = port(addr, None);
    assert_eq!(run(allowed.get_rfq("rfq-gone")).expect("missing read"), None);
    let err = run(anon.list_rfqs()).expect_err("anon list must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    let err = run(
        anon.create_rfq(
            &input("New chairs quote"),
            "supply-live-rfq-000000000000000000000004",
        ),
    )
    .expect_err("anon create must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    let page = run(allowed.list_rfqs()).expect("list stays empty");
    assert!(page.items.is_empty());
}

#[test]
fn live_landed_lot_receipt_value_decodes_and_malformed_is_denied() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer landed-live-token"));
    let denied = port(addr, Some("Bearer denied-token"));
    let detail = run(allowed.get_landed_cost_detail("landed-1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lines[0].receipt_value_minor, 4000);
    assert_eq!(detail.lots[0].receipt_value_minor, 4000);
    let err = run(denied.get_landed_cost_detail("landed-1")).expect_err("denied detail must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let cases: [Option<serde_json::Value>; 4] = [
        None,
        Some(serde_json::json!("4000")),
        Some(serde_json::json!(4000.5)),
        Some(serde_json::json!(-1)),
    ];
    for receipt in cases {
        db.lock().expect("db lock").landed_lot_receipt = receipt;
        assert!(matches!(
            run(allowed.get_landed_cost_detail("landed-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }
    db.lock().expect("db lock").landed_lot_receipt = Some(serde_json::json!(4000));
    let detail = run(allowed.get_landed_cost_detail("landed-1"))
        .expect("detail again")
        .expect("some detail");
    assert_eq!(detail.lots[0].receipt_value_minor, 4000);
}

#[test]
fn live_transit_detail_children_stay_scoped_and_missing_is_none() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer transit-ok"));
    let denied = port(addr, Some("Bearer transit-denied"));
    let detail = run(allowed.get_transit_detail("transit-1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.transit.id, "transit-1");
    assert_eq!(detail.transit.number, "TR-1");
    assert_eq!(detail.transit.status, "in_transit");
    assert_eq!(detail.transit.version, 2);
    assert_eq!(detail.transit.transfer_id, "transfer-1");
    assert_eq!(detail.transit.currency, "THB");
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].id, "line-1");
    assert_eq!(detail.lines[0].product_id, "product-1");
    assert_eq!(detail.lines[0].quantity_milli, 1000);
    assert_eq!(detail.lines[0].value_minor, 100);
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lots[0].id, "lot-1");
    assert_eq!(detail.lots[0].transit_line_id, detail.lines[0].id);
    assert_eq!(detail.lots[0].quantity_milli, 1000);
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].id, "event-1");
    assert_eq!(detail.events[0].kind, "dispatch");
    assert_eq!(detail.events[0].line_id, None);
    assert_eq!(detail.events[0].movement_date, "2026-12-18");
    let err = run(denied.get_transit_detail("transit-1")).expect_err("denied detail must fail");
    assert_eq!(err, SupplyError::Forbidden);
    assert_eq!(
        run(allowed.get_transit_detail("transit-9")).expect("missing read"),
        None
    );
    let tampers: [Option<&str>; 4] = [
        Some("foreign_line"),
        Some("orphan_lot"),
        Some("foreign_event"),
        Some("orphan_event"),
    ];
    for tamper in tampers {
        db.lock().expect("db lock").transit_tamper = tamper;
        assert!(matches!(
            run(allowed.get_transit_detail("transit-1")),
            Err(SupplyError::Unavailable(_))
        ));
    }
    db.lock().expect("db lock").transit_tamper = None;
    let detail = run(allowed.get_transit_detail("transit-1"))
        .expect("detail again")
        .expect("some detail");
    assert_eq!(detail.lots[0].transit_line_id, detail.lines[0].id);
    assert_eq!(detail.events[0].kind, "dispatch");
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|company| company == "co1"));
}

#[test]
fn live_stock_register_round_trip_and_fail_closed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let denied = port(addr, Some("Bearer pilot-denied"));
    let anon = port(addr, None);
    let register = run(allowed.list_stock_register()).expect("register");
    assert_eq!(register.currency, "THB");
    assert_eq!(register.stock.len(), 1);
    assert_eq!(register.stock[0].warehouse_id, "warehouse-1");
    assert_eq!(register.stock[0].product_id, "product-1");
    assert_eq!(register.stock[0].sku, "AB-1");
    assert_eq!(register.stock[0].available_milli, 10000);
    assert_eq!(register.lots.len(), 1);
    assert_eq!(register.lots[0].id, "lot-1");
    assert_eq!(register.lots[0].warehouse_id, "warehouse-1");
    assert_eq!(register.lots[0].lot_code.as_deref(), Some("L1"));
    assert_eq!(register.lots[0].quality_hold_milli, 1000);
    assert_eq!(register.counts.len(), 1);
    assert_eq!(register.counts[0].id, "count-1");
    assert_eq!(register.counts[0].number, "CNT-1");
    assert_eq!(register.counts[0].status, "posted");
    assert_eq!(register.counts[0].net_value_minor, -500);
    assert_eq!(register.counts[0].posted_at, Some(1734300000));
    assert!(register.totals.consistent);
    assert_eq!(register.totals.tracked_quantity_milli, 12000);
    assert_eq!(register.totals.lot_value_minor, 9900);
    let err = run(denied.list_stock_register()).expect_err("denied register must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let err = run(anon.list_stock_register()).expect_err("anon register must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    for tamper in [Some("available"), Some("totals")] {
        db.lock().expect("db lock").register_tamper = tamper;
        assert!(matches!(
            run(allowed.list_stock_register()),
            Err(SupplyError::Unavailable(_))
        ));
    }
    db.lock().expect("db lock").register_tamper = None;
    let register = run(allowed.list_stock_register()).expect("register again");
    assert_eq!(register.lots[0].id, "lot-1");
    let guard = db.lock().expect("db lock");
    assert!(guard
        .seen_paths
        .iter()
        .any(|path| path == "/api/v1/holdings/acme/inventory/stock-register"));
    assert!(!guard.seen_company.is_empty());
    assert!(guard.seen_company.iter().all(|company| company == "co1"));
}

#[test]
fn live_stock_counts_page_query_and_fail_closed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let denied = port(addr, Some("Bearer pilot-denied"));
    let anon = port(addr, None);
    let page = run(allowed.list_stock_counts(&StockCountPageQuery::default()))
        .expect("count page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "count-1");
    assert_eq!(page.items[0].number, "CNT-1");
    assert_eq!(page.items[0].status, "draft");
    assert_eq!(page.items[0].version, 2);
    assert_eq!(page.items[0].warehouse_name, "Main");
    assert_eq!(page.items[0].net_value_minor, -500);
    assert_eq!(page.items[1].id, "count-2");
    assert_eq!(page.items[1].status, "posted");
    assert_eq!(page.next_cursor.as_deref(), Some("cursor-1"));
    assert_eq!(page.previous_cursor.as_deref(), Some("cursor-0"));
    assert!(page.has_more);
    let asked = StockCountPageQuery {
        q: "Main".to_owned(),
        status: "draft".to_owned(),
        cursor: Some("cursor-1".to_owned()),
    };
    let page = run(allowed.list_stock_counts(&asked)).expect("count page query");
    assert_eq!(page.items.len(), 2);
    let empty_cursor = StockCountPageQuery {
        cursor: Some(String::new()),
        ..StockCountPageQuery::default()
    };
    assert!(matches!(
        run(allowed.list_stock_counts(&empty_cursor)),
        Err(SupplyError::Invalid(_))
    ));
    let query = StockCountPageQuery::default();
    let err = run(denied.list_stock_counts(&query)).expect_err("denied counts must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let err = run(anon.list_stock_counts(&query)).expect_err("anon counts must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    for tamper in [Some("duplicate"), Some("has_more")] {
        db.lock().expect("db lock").counts_tamper = tamper;
        assert!(matches!(
            run(allowed.list_stock_counts(&query)),
            Err(SupplyError::Unavailable(_))
        ));
    }
    db.lock().expect("db lock").counts_tamper = None;
    let page = run(allowed.list_stock_counts(&query)).expect("count page again");
    assert_eq!(page.items[0].id, "count-1");
    let guard = db.lock().expect("db lock");
    assert!(guard.seen_paths.iter().any(|path| path
        == "/api/v1/holdings/acme/stock-counts/page?q=Main&status=draft&cursor=cursor-1"));
    assert!(guard
        .seen_paths
        .iter()
        .any(|path| path == "/api/v1/holdings/acme/stock-counts/page"));
}

#[test]
fn live_warehouse_record_lookup_by_id_and_fail_closed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let denied = port(addr, Some("Bearer pilot-denied"));
    let anon = port(addr, None);
    let page = run(allowed.list_warehouses()).expect("warehouses");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "warehouse-1");
    assert_eq!(page.items[0].branch_id, "branch-1");
    assert_eq!(page.items[0].code, "WH1");
    assert_eq!(page.items[0].name, "Main warehouse");
    assert_eq!(page.items[0].status, "active");
    assert_eq!(page.items[0].version, 2);
    assert_eq!(page.items[1].id, "warehouse-2");
    assert_eq!(page.items[1].status, "archived");
    let found = page.items.iter().find(|item| item.id == "warehouse-1").expect("record");
    assert_eq!(found.code, "WH1");
    assert!(page.items.iter().all(|item| item.id != "warehouse-9"));
    let err = run(denied.list_warehouses()).expect_err("denied warehouses must fail");
    assert_eq!(err, SupplyError::Forbidden);
    let err = run(anon.list_warehouses()).expect_err("anon warehouses must fail");
    assert_eq!(err, SupplyError::Unauthorized);
    for tamper in [Some("duplicate"), Some("missing")] {
        db.lock().expect("db lock").warehouses_tamper = tamper;
        assert!(matches!(
            run(allowed.list_warehouses()),
            Err(SupplyError::Unavailable(_))
        ));
    }
    db.lock().expect("db lock").warehouses_tamper = None;
    let page = run(allowed.list_warehouses()).expect("warehouses again");
    assert!(page.items.iter().any(|item| item.id == "warehouse-1"));
    let guard = db.lock().expect("db lock");
    assert!(guard
        .seen_paths
        .iter()
        .any(|path| path == "/api/v1/holdings/acme/commerce"));
    assert!(!guard.seen_company.is_empty());
    assert!(guard.seen_company.iter().all(|company| company == "co1"));
}

#[test]
fn live_landed_missing_is_none_and_record_identity_holds() {
    let (addr, _db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let anon = port(addr, None);
    let detail = run(allowed.get_landed_cost_detail("landed-1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.cost.id, "landed-1");
    assert_eq!(detail.cost.number, "LC-1");
    assert_eq!(detail.cost.status, "submitted");
    assert_eq!(detail.cost.fulfillment_id, "fulfillment-1");
    assert_eq!(detail.cost.fulfillment_number, "FR-1");
    assert_eq!(detail.cost.order_id, "order-1");
    assert_eq!(detail.cost.order_number, "PO-1");
    assert_eq!(detail.cost.amount_minor, 5000);
    assert_eq!(detail.cost.currency, "THB");
    assert_eq!(detail.lines.len(), 1);
    assert_eq!(detail.lines[0].id, "lline-1");
    assert_eq!(detail.lines[0].product_id, "product-1");
    assert_eq!(detail.lots.len(), 1);
    assert_eq!(detail.lots[0].id, "llot-1");
    assert_eq!(detail.lots[0].lot_id, "lot-1");
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].id, "levent-1");
    assert_eq!(detail.events[0].action, "created");
    assert_eq!(detail.events[0].actor_id, "user-1");
    assert_eq!(
        run(allowed.get_landed_cost_detail("landed-9")).expect("missing read"),
        None
    );
    let err = run(anon.get_landed_cost_detail("landed-1")).expect_err("anon detail must fail");
    assert_eq!(err, SupplyError::Unauthorized);
}

#[test]
fn live_landed_mismatched_id_reply_refused_after_scope_switch() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer pilot-allowed"));
    let detail = run(allowed.get_landed_cost_detail("landed-1"))
        .expect("detail")
        .expect("some detail");
    assert_eq!(detail.cost.id, "landed-1");
    let switched_ctx =
        Context::new("co2", "asg2", 8, 3, Some("bkk".to_owned()), None).expect("switched context");
    let switched = port(addr, Some("Bearer pilot-allowed")).with_context(switched_ctx);
    db.lock().expect("db lock").landed_id_tamper = true;
    let err = run(switched.get_landed_cost_detail("landed-1"))
        .expect_err("mismatched landed cost reply must not be displayed");
    assert_eq!(
        err,
        SupplyError::Unavailable("landed cost id mismatch".to_owned())
    );
    db.lock().expect("db lock").landed_id_tamper = false;
    let detail = run(switched.get_landed_cost_detail("landed-1"))
        .expect("detail after switch")
        .expect("some detail");
    assert_eq!(detail.cost.id, "landed-1");
    assert_eq!(detail.cost.number, "LC-1");
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(seen.iter().any(|company| company == "co2"));
}
