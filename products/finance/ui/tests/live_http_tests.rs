use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::Duration;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    FinanceError, FinancePort, HttpFinancePort, JournalDraftInput, JournalLineDraft, minor_text,
    parse_minor,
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
        let mut stream = TcpStream::connect(authority).map_err(|error| error.to_string())?;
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

struct JLine {
    account_id: String,
    description: String,
    debit_minor: i64,
    credit_minor: i64,
}

struct JRow {
    id: String,
    number: String,
    memo: String,
    currency: String,
    status: String,
    chart_id: String,
    period_id: String,
    entry_date: String,
    lines: Vec<JLine>,
}

struct InvRow {
    id: String,
    number: String,
    party: String,
    total_minor: i64,
    currency: String,
    status: String,
    kind: String,
    source_type: String,
    version: i64,
}

struct Db {
    journals: Vec<JRow>,
    invoices: Vec<InvRow>,
    by_key: Vec<(String, String)>,
    seen_company: Vec<String>,
}

const CTX_JSON: &str =
    r#""context":{"role":"finance_maker","permissions":["finance.read","finance.write"]}"#;

impl Db {
    fn jrow_json(row: &JRow) -> String {
        let debit: i64 = row.lines.iter().map(|line| line.debit_minor).sum();
        serde_json::json!({
            "id": row.id,
            "journal_number": row.number,
            "memo": row.memo,
            "debit": debit,
            "currency": row.currency,
            "status": row.status,
        })
        .to_string()
    }

    fn jcreated_json(row: &JRow) -> String {
        let debit: i64 = row.lines.iter().map(|line| line.debit_minor).sum();
        let credit: i64 = row.lines.iter().map(|line| line.credit_minor).sum();
        serde_json::json!({
            "data": {
                "id": row.id,
                "number": row.number,
                "status": row.status,
                "version": 1,
                "debit": minor_text(debit),
                "credit": minor_text(credit),
                "baseCurrency": "THB",
            }
        })
        .to_string()
    }

    fn inv_json(row: &InvRow) -> String {
        serde_json::json!({
            "id": row.id,
            "invoice_number": row.number,
            "party_name": row.party,
            "total_minor": row.total_minor,
            "currency": row.currency,
            "status": row.status,
            "kind": row.kind,
            "source_type": row.source_type,
            "version": row.version,
        })
        .to_string()
    }

    fn handle(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> (u16, String) {
        if let Some((_, value)) = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        {
            self.seen_company.push(value.clone());
        }
        let auth = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("authorization"))
            .map(|(_, value)| value.as_str());
        match auth {
            None => {
                return (
                    401,
                    r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#.to_owned(),
                )
            }
            Some("Bearer [REDACTED]") => {}
            Some(_) => {
                return (
                    403,
                    r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant Finance access."}}"#
                        .to_owned(),
                )
            }
        }
        let base = "/api/v1/holdings/acme/finance";
        if path == format!("{base}/journals") && method == "POST" {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            if let Some((_, id)) = self.by_key.iter().find(|(seen, _)| *seen == key) {
                let row = self.journals.iter().find(|row| &row.id == id).expect("stored");
                return (201, Self::jcreated_json(row));
            }
            let parsed: serde_json::Value =
                serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
            let lines: Vec<JLine> = parsed["lines"]
                .as_array()
                .map(|rows| {
                    rows.iter()
                        .map(|line| JLine {
                            account_id: line["accountId"].as_str().unwrap_or_default().to_owned(),
                            description: line["description"]
                                .as_str()
                                .unwrap_or_default()
                                .to_owned(),
                            debit_minor: line["debit"]
                                .as_str()
                                .and_then(parse_minor)
                                .unwrap_or(0),
                            credit_minor: line["credit"]
                                .as_str()
                                .and_then(parse_minor)
                                .unwrap_or(0),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let next = self.journals.len() + 1;
            let row = JRow {
                id: format!("jrn-live-{next}"),
                number: format!("JV-LIVE-{next:04}"),
                memo: parsed["memo"].as_str().unwrap_or_default().to_owned(),
                currency: parsed["currency"].as_str().unwrap_or("THB").to_owned(),
                status: "draft".to_owned(),
                chart_id: parsed["chartId"].as_str().unwrap_or_default().to_owned(),
                period_id: parsed["periodId"].as_str().unwrap_or_default().to_owned(),
                entry_date: parsed["entryDate"].as_str().unwrap_or_default().to_owned(),
                lines,
            };
            self.by_key.push((key, row.id.clone()));
            let reply = Self::jcreated_json(&row);
            self.journals.push(row);
            return (201, reply);
        }
        if path == format!("{base}/journals") && method == "GET" {
            let rows: Vec<String> = self.journals.iter().map(Self::jrow_json).collect();
            return (
                200,
                format!(
                    r#"{{"data":{{"journals":[{}],"nextCursor":null}},{CTX_JSON}}}"#,
                    rows.join(",")
                ),
            );
        }
        if path == format!("{base}/invoices") && method == "GET" {
            let rows: Vec<String> = self.invoices.iter().map(Self::inv_json).collect();
            return (
                200,
                format!(
                    r#"{{"data":{{"items":[{}],"nextCursor":null}},{CTX_JSON}}}"#,
                    rows.join(",")
                ),
            );
        }
        if method == "GET" {
            if let Some(id) = path
                .strip_prefix(&format!("{base}/invoices/"))
                .and_then(|rest| rest.strip_suffix("/workspace"))
            {
                if let Some(row) = self.invoices.iter().find(|row| row.id == id) {
                    return (
                        200,
                        format!(r#"{{"data":{{"invoice":{}}}}}"#, Self::inv_json(row)),
                    );
                }
                return (
                    404,
                    r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this scope."}}"#
                        .to_owned(),
                );
            }
            if let Some(id) = path.strip_prefix(&format!("{base}/journals/")) {
                if let Some(row) = self.journals.iter().find(|row| row.id == id) {
                    let lines: Vec<String> = row
                        .lines
                        .iter()
                        .map(|line| {
                            serde_json::json!({
                                "account_id": line.account_id,
                                "code": "",
                                "name": "",
                                "description": line.description,
                                "debit_minor": line.debit_minor,
                                "credit_minor": line.credit_minor,
                            })
                            .to_string()
                        })
                        .collect();
                    let debit: i64 = row.lines.iter().map(|line| line.debit_minor).sum();
                    let journal = serde_json::json!({
                        "id": row.id,
                        "journal_number": row.number,
                        "memo": row.memo,
                        "debit": debit,
                        "currency": row.currency,
                        "status": row.status,
                        "version": 1,
                        "chart_id": row.chart_id,
                        "period_id": row.period_id,
                        "entry_date": row.entry_date,
                    })
                    .to_string();
                    return (
                        200,
                        format!(
                            r#"{{"data":{{"journal":{journal},"lines":[{}]}}}}"#,
                            lines.join(",")
                        ),
                    );
                }
                return (
                    404,
                    r#"{"error":{"code":"JOURNAL_NOT_FOUND","message":"Journal not found in this scope."}}"#
                        .to_owned(),
                );
            }
        }
        (
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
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
                                        let (name, value) = line.split_once(':')?;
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
            let path = parts
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default()
                .to_owned();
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

fn port(addr: std::net::SocketAddr, auth: Option<&str>) -> HttpFinancePort<Sock> {
    let mut headers = vec![("host".to_owned(), "127.0.0.1".to_owned())];
    if let Some(auth) = auth {
        headers.push(("authorization".to_owned(), auth.to_owned()));
    }
    HttpFinancePort::new(format!("http://{addr}"), "acme", headers, Sock).with_context(ctx())
}

fn input() -> JournalDraftInput {
    JournalDraftInput {
        chart_id: "chart-1".to_owned(),
        period_id: "period-2027-02".to_owned(),
        entry_date: "2027-02-01".to_owned(),
        currency: "THB".to_owned(),
        fx_rate: None,
        memo: "Live pilot journal".to_owned(),
        lines: vec![
            JournalLineDraft {
                account_id: "acct-cash".to_owned(),
                description: "Cash received".to_owned(),
                debit_minor: 10000,
                credit_minor: 0,
            },
            JournalLineDraft {
                account_id: "acct-revenue".to_owned(),
                description: "Revenue earned".to_owned(),
                debit_minor: 0,
                credit_minor: 10000,
            },
        ],
    }
}

fn start() -> (std::net::SocketAddr, Arc<Mutex<Db>>) {
    let db = Arc::new(Mutex::new(Db {
        journals: Vec::new(),
        invoices: vec![InvRow {
            id: "inv-live-1".to_owned(),
            number: "INV-LIVE-1".to_owned(),
            party: "Live Customer Co".to_owned(),
            total_minor: 25000,
            currency: "THB".to_owned(),
            status: "posted".to_owned(),
            kind: "receivable".to_owned(),
            source_type: "sales_invoice".to_owned(),
            version: 2,
        }],
        by_key: Vec::new(),
        seen_company: Vec::new(),
    }));
    let addr = serve(db.clone());
    (addr, db)
}

#[test]
fn live_create_replay_list_get_round_trip() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let key = "finance-live-journal-000000000000000000000001";
    let receipt = run(allowed.create_journal(&input(), "THB", key)).expect("create");
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.status, "draft");
    assert_eq!(receipt.debit_minor, 10000);
    assert_eq!(receipt.credit_minor, 10000);
    assert_eq!(receipt.base_currency, "THB");
    assert_eq!(receipt.id, "jrn-live-1");
    assert_eq!(receipt.number, "JV-LIVE-0001");
    let replay = run(allowed.create_journal(&input(), "THB", key)).expect("replay");
    assert_eq!(replay, receipt);
    let page = run(allowed.list_journals(None)).expect("list");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, receipt.id);
    assert_eq!(page.items[0].number, receipt.number);
    assert_eq!(page.items[0].memo, "Live pilot journal");
    assert_eq!(page.items[0].total_minor, 10000);
    assert_eq!(page.items[0].currency, "THB");
    assert_eq!(page.items[0].state, "draft");
    assert_eq!(page.next_cursor, None);
    assert!(page.access.read);
    assert!(page.access.write);
    let detail = run(allowed.get_journal_detail(&receipt.id))
        .expect("detail")
        .expect("some journal");
    assert_eq!(detail.journal.id, receipt.id);
    assert_eq!(detail.journal.number, receipt.number);
    assert_eq!(detail.debit_total, 10000);
    assert_eq!(detail.credit_total, 10000);
    assert!(detail.balanced());
    assert_eq!(detail.version, Some(1));
    assert_eq!(detail.chart_id.as_deref(), Some("chart-1"));
    assert_eq!(detail.period_id.as_deref(), Some("period-2027-02"));
    assert_eq!(detail.entry_date.as_deref(), Some("2027-02-01"));
    assert_eq!(detail.lines.len(), 2);
    assert_eq!(detail.lines[0].account_id, "acct-cash");
    assert_eq!(detail.lines[0].debit_minor, 10000);
    assert_eq!(detail.lines[0].credit_minor, 0);
    assert_eq!(detail.lines[1].account_id, "acct-revenue");
    assert_eq!(detail.lines[1].debit_minor, 0);
    assert_eq!(detail.lines[1].credit_minor, 10000);
    let got = run(allowed.get_journal(&receipt.id))
        .expect("get")
        .expect("some journal");
    assert_eq!(got, detail.journal);
    let invoices = run(allowed.list_invoices(None)).expect("invoices");
    assert_eq!(invoices.items.len(), 1);
    assert_eq!(invoices.items[0].id, "inv-live-1");
    assert_eq!(invoices.items[0].number, "INV-LIVE-1");
    assert_eq!(invoices.items[0].counterparty, "Live Customer Co");
    assert_eq!(invoices.items[0].total_minor, 25000);
    assert_eq!(invoices.items[0].currency, "THB");
    assert_eq!(invoices.items[0].state, "posted");
    assert!(invoices.access.read);
    assert!(invoices.access.write);
    let inv = run(allowed.get_invoice_detail("inv-live-1"))
        .expect("invoice detail")
        .expect("some invoice");
    assert_eq!(inv.invoice, invoices.items[0]);
    assert_eq!(inv.version, 2);
    assert_eq!(inv.kind, "receivable");
    assert_eq!(inv.source_type, "sales_invoice");
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|company| company == "co1"));
}

#[test]
fn live_denied_rejected_and_nothing_persisted() {
    let (addr, _db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-token"));
    let key = "finance-live-journal-000000000000000000000002";
    let receipt = run(allowed.create_journal(&input(), "THB", key)).expect("create");
    let forbidden = FinanceError::Forbidden(
        "Your selected role does not grant Finance access.".to_owned(),
    );
    let err = run(
        denied.create_journal(
            &input(),
            "THB",
            "finance-live-journal-000000000000000000000003",
        ),
    )
    .expect_err("denied create must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.list_journals(None)).expect_err("denied list must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.get_journal_detail(&receipt.id))
        .expect_err("denied get must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.list_invoices(None)).expect_err("denied invoices must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.get_invoice("inv-live-1")).expect_err("denied invoice must fail");
    assert_eq!(err, forbidden);
    let page = run(allowed.list_journals(None)).expect("list after denied");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, receipt.id);
    let invoices = run(allowed.list_invoices(None)).expect("invoices after denied");
    assert_eq!(invoices.items.len(), 1);
    assert_eq!(invoices.items[0].id, "inv-live-1");
}

#[test]
fn live_missing_is_none_and_unauthenticated_is_distinct() {
    let (addr, _db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let anon = port(addr, None);
    assert_eq!(run(allowed.get_journal("jrn-gone")).expect("missing journal"), None);
    assert_eq!(
        run(allowed.get_journal_detail("jrn-gone")).expect("missing detail"),
        None
    );
    assert_eq!(
        run(allowed.get_invoice("inv-gone")).expect("missing invoice"),
        None
    );
    assert_eq!(
        run(allowed.get_invoice_detail("inv-gone")).expect("missing invoice detail"),
        None
    );
    let err = run(anon.list_journals(None)).expect_err("anon list must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let err = run(
        anon.create_journal(
            &input(),
            "THB",
            "finance-live-journal-000000000000000000000004",
        ),
    )
    .expect_err("anon create must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let err = run(anon.list_invoices(None)).expect_err("anon invoices must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let page = run(allowed.list_journals(None)).expect("journal list stays empty");
    assert!(page.items.is_empty());
    let invoices = run(allowed.list_invoices(None)).expect("invoice seed stays");
    assert_eq!(invoices.items.len(), 1);
}
