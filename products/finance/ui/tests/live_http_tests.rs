use std::future::Future;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::Duration;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    AccrualScheduleDetailOutcome, FinanceError, FinancePort, HttpFinancePort, JournalDraftInput,
    JournalLineDraft, SalesListFilters, StarterCreateInput, book_record_section, minor_text,
    parse_minor, starter_create_key,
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
    sales_body: Option<String>,
    role_reply: Option<(u16, String)>,
    role_calls: Vec<(String, String, Vec<(String, String)>)>,
    tax_package_body: Option<String>,
    tax_correction_body: Option<String>,
    sales_queries: Vec<String>,
    tax_hits: Vec<String>,
    bank_body: Option<String>,
    bank_hits: Vec<String>,
    accrual_body: Option<String>,
    accrual_hits: Vec<String>,
    book_body: Option<String>,
    book_hits: Vec<String>,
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
        target: &str,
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
        if path == "/api/v1/holdings/acme/assignments/active" && method == "POST" {
            self.role_calls
                .push((method.to_owned(), body.to_owned(), headers.to_vec()));
            return self.role_reply.clone().unwrap_or_else(|| {
                (
                    200,
                    r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co1"}}"#
                        .to_owned(),
                )
            });
        }
        let base = "/api/v1/holdings/acme/finance";
        if path == format!("{base}/journals") && method == "POST" {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            if let Some((_, id)) = self.by_key.iter().find(|(seen, _)| *seen == key) {
                let row = self
                    .journals
                    .iter()
                    .find(|row| &row.id == id)
                    .expect("stored");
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
                            debit_minor: line["debit"].as_str().and_then(parse_minor).unwrap_or(0),
                            credit_minor: line["credit"]
                                .as_str()
                                .and_then(parse_minor)
                                .unwrap_or(0),
                        })
                        .collect()
                })
                .unwrap_or_default();
            let row = JRow {
                id: format!("journal-{key}"),
                number: format!("J-{key}"),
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
        if path == format!("{base}/sales/invoices") && method == "GET" {
            self.sales_queries.push(target.to_owned());
            let body = self.sales_body.clone().unwrap_or_else(|| {
                sales_list_body(
                    serde_json::json!(107000),
                    serde_json::json!(107000),
                    serde_json::json!(50000),
                )
            });
            return (200, body);
        }
        if path == format!("{base}/bank") && method == "GET" {
            self.bank_hits.push(target.to_owned());
            if let Some(body) = &self.bank_body {
                return (200, body.clone());
            }
            let id = target
                .split("match=")
                .nth(1)
                .map(|rest| rest.split('&').next().unwrap_or_default());
            if id == Some("bt-live-1") {
                return (200, bank_match_body_with("bt-live-1"));
            }
            return (
                404,
                r#"{"error":{"code":"BANK_TRANSACTION_NOT_FOUND","message":"Bank movement not found in this Company."}}"#
                    .to_owned(),
            );
        }
        if path == format!("{base}/accrual-schedules") && method == "GET" {
            self.accrual_hits.push(target.to_owned());
            if let Some(body) = &self.accrual_body {
                return (200, body.clone());
            }
            return (200, accrual_workspace_body());
        }
        if path == format!("{base}/book-mappings") && method == "GET" {
            self.book_hits.push(target.to_owned());
            if let Some(body) = &self.book_body {
                return (200, body.clone());
            }
            return (200, book_workspace_body());
        }
        if method == "GET" {
            if let Some(id) = path.strip_prefix(&format!("{base}/vat-packages/")) {
                self.tax_hits.push(path.to_owned());
                if let Some(body) = &self.tax_package_body {
                    return (200, body.clone());
                }
                if id == "pkg-live-1" {
                    return (200, tax_package_body_with("pkg-live-1"));
                }
                return (
                    404,
                    r#"{"error":{"code":"VAT_PACKAGE_NOT_FOUND","message":"VAT package not found in this company."}}"#
                        .to_owned(),
                );
            }
            if let Some(id) = path.strip_prefix(&format!("{base}/vat-corrections/")) {
                self.tax_hits.push(path.to_owned());
                if let Some(body) = &self.tax_correction_body {
                    return (200, body.clone());
                }
                if id == "cor-live-1" {
                    return (200, tax_correction_body_with("cor-live-1"));
                }
                return (
                    404,
                    r#"{"error":{"code":"VAT_CORRECTION_NOT_FOUND","message":"VAT correction not found in this company."}}"#
                        .to_owned(),
                );
            }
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
            if let Some(id) = path.strip_prefix(&format!("{base}/invoices/")) {
                if !id.is_empty() && !id.contains('/') {
                    if let Some(row) = self.invoices.iter().find(|row| row.id == id) {
                        return (
                            200,
                            format!(r#"{{"data":{}}}"#, Self::inv_json(row)),
                        );
                    }
                    return (
                        404,
                        r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this scope."}}"#
                            .to_owned(),
                    );
                }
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
                            if let Some(pos) =
                                raw.windows(4).position(|window| window == b"\r\n\r\n")
                            {
                                head_end = Some(pos + 4);
                                let head = String::from_utf8_lossy(&raw[..pos]).into_owned();
                                want = head
                                    .lines()
                                    .find_map(|line| {
                                        let (name, value) = line.split_once(':')?;
                                        if name.trim().eq_ignore_ascii_case("content-length") {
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
            let target = parts.next().unwrap_or_default().to_owned();
            let path = target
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
                guard.handle(&method, &path, &target, &headers, &body)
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
        sales_body: None,
        role_reply: None,
        role_calls: Vec::new(),
        tax_package_body: None,
        tax_correction_body: None,
        sales_queries: Vec::new(),
        tax_hits: Vec::new(),
        bank_body: None,
        bank_hits: Vec::new(),
        accrual_body: None,
        accrual_hits: Vec::new(),
        book_body: None,
        book_hits: Vec::new(),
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
    assert_eq!(receipt.id, format!("journal-{key}"));
    assert_eq!(receipt.number, format!("J-{key}"));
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
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let err = run(denied.create_journal(
        &input(),
        "THB",
        "finance-live-journal-000000000000000000000003",
    ))
    .expect_err("denied create must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.list_journals(None)).expect_err("denied list must fail");
    assert_eq!(err, forbidden);
    let err = run(denied.get_journal_detail(&receipt.id)).expect_err("denied get must fail");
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
    assert_eq!(
        run(allowed.get_journal("jrn-gone")).expect("missing journal"),
        None
    );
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
    let err = run(anon.create_journal(
        &input(),
        "THB",
        "finance-live-journal-000000000000000000000004",
    ))
    .expect_err("anon create must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let err = run(anon.list_invoices(None)).expect_err("anon invoices must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let page = run(allowed.list_journals(None)).expect("journal list stays empty");
    assert!(page.items.is_empty());
    let invoices = run(allowed.list_invoices(None)).expect("invoice seed stays");
    assert_eq!(invoices.items.len(), 1);
}

fn sales_list_body(
    awaiting: serde_json::Value,
    overdue: serde_json::Value,
    received: serde_json::Value,
) -> String {
    serde_json::json!({
        "data": {
            "query": {"tab": "invoices"},
            "summary": [
                {"currency": "THB", "awaiting_minor": awaiting, "overdue_minor": overdue}
            ],
            "received": [
                {"currency": "THB", "received_minor": received}
            ],
            "page": {
                "items": [{
                    "id": "inv-live-sales-1",
                    "party_id": "party-live-1",
                    "party_name": "Live Customer Co",
                    "invoice_number": "INV-LIVE-1",
                    "invoice_date": "2027-02-01",
                    "due_date": "2027-02-15",
                    "currency": "THB",
                    "subtotal_minor": 22430,
                    "tax_minor": 1570,
                    "total_minor": 24000,
                    "outstanding_minor": 24000,
                    "status": "posted",
                    "version": 2
                }],
                "nextCursor": null,
                "previousCursor": null,
                "hasMore": false
            },
            "permissionRequired": null
        }
    })
    .to_string()
}

#[test]
fn live_sales_invoice_list_money_rows_require_non_negative_integers() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let malformed = FinanceError::Unavailable("malformed sales invoice list".to_owned());
    let check = |body: String| {
        db.lock().expect("db lock").sales_body = Some(body);
        run(allowed.get_sales_invoice_list(&SalesListFilters::default()))
    };
    let list = check(sales_list_body(
        serde_json::json!(107000),
        serde_json::json!(107000),
        serde_json::json!(50000),
    ))
    .expect("valid integers");
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].number, "INV-LIVE-1");
    assert_eq!(list.items[0].total_minor, 24000);
    assert_eq!(list.summary[0].awaiting_minor, Some(107000));
    assert_eq!(list.summary[0].overdue_minor, Some(107000));
    assert_eq!(list.summary[0].received_minor, None);
    assert_eq!(list.received[0].received_minor, Some(50000));
    assert_eq!(list.received[0].awaiting_minor, None);
    assert!(!list.access.read);
    assert!(!list.access.write);
    assert_eq!(list.access.role, None);
    let zero = check(sales_list_body(
        serde_json::json!(0),
        serde_json::json!(0),
        serde_json::json!(0),
    ))
    .expect("zero integers");
    assert_eq!(zero.summary[0].awaiting_minor, Some(0));
    assert_eq!(zero.summary[0].overdue_minor, Some(0));
    assert_eq!(zero.received[0].received_minor, Some(0));
    for body in [
        sales_list_body(
            serde_json::json!(107000.5),
            serde_json::json!(107000),
            serde_json::json!(50000),
        ),
        sales_list_body(
            serde_json::json!(107000),
            serde_json::json!(-1),
            serde_json::json!(50000),
        ),
        sales_list_body(
            serde_json::json!(107000),
            serde_json::json!(107000),
            serde_json::json!(50000.25),
        ),
        sales_list_body(
            serde_json::json!(107000),
            serde_json::json!(107000),
            serde_json::json!(-50000),
        ),
    ] {
        assert_eq!(check(body).expect_err("invalid money row"), malformed);
    }
}

fn role_header(headers: &[(String, String)], name: &str) -> Vec<String> {
    headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.clone())
        .collect()
}

#[test]
fn live_select_work_role_exact_and_fail_closed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let ok_body = r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co1"}}"#;
    let set_reply = |reply: (u16, String)| {
        db.lock().expect("db lock").role_reply = Some(reply);
    };
    let call_count = |db: &Arc<Mutex<Db>>| db.lock().expect("db lock").role_calls.len();
    set_reply((200, ok_body.to_owned()));
    let selected = run(allowed.select_work_role("co1", "a1", 2, 7)).expect("selected");
    assert_eq!(selected.assignment_id, "a1");
    assert_eq!(selected.revision, 8);
    assert_eq!(selected.href, "/holdings/acme/home");
    assert_eq!(selected.company_id, "co1");
    assert_eq!(call_count(&db), 1);
    let call = db.lock().expect("db lock").role_calls[0].clone();
    assert_eq!(call.0, "POST");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&call.1).expect("body"),
        serde_json::json!({"assignmentId": "a1", "assignmentVersion": 2, "revision": 7})
    );
    assert_eq!(role_header(&call.2, "content-type"), vec!["application/json"]);
    assert_eq!(role_header(&call.2, "origin"), vec![format!("http://{addr}")]);
    assert_eq!(role_header(&call.2, "x-erpx-context-company"), vec!["co1"]);
    assert_eq!(role_header(&call.2, "x-erpx-requested-company"), vec!["co1"]);
    assert!(role_header(&call.2, "x-erpx-context-assignment").is_empty());
    assert!(role_header(&call.2, "idempotency-key").is_empty());
    set_reply((
        200,
        r#"{"data":{"assignmentId":"a1","revision":8,"href":"/holdings/acme/home","companyId":"co2"}}"#
            .to_owned(),
    ));
    assert_eq!(
        run(allowed.select_work_role("co1", "a1", 2, 7)).expect_err("wrong company"),
        FinanceError::Unavailable("malformed work role selection".to_owned())
    );
    set_reply((200, "{}".to_owned()));
    assert!(matches!(
        run(allowed.select_work_role("co1", "a1", 2, 7)).expect_err("unknown outcome"),
        FinanceError::Unavailable(_)
    ));
    set_reply((
        409,
        r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"changed"}}"#.to_owned(),
    ));
    assert_eq!(
        run(allowed.select_work_role("co1", "a1", 2, 7)).expect_err("stale pick"),
        FinanceError::Conflict("changed".to_owned())
    );
    assert_eq!(call_count(&db), 4);
    let invalid = FinanceError::Invalid("invalid work role selection".to_owned());
    let long_company = "c".repeat(129);
    for (company, version, revision) in [
        ("co1", 9_007_199_254_740_992, 7),
        ("co1", 2, 9_007_199_254_740_991),
        (long_company.as_str(), 2, 7),
    ] {
        assert_eq!(
            run(allowed.select_work_role(company, "a1", version, revision))
                .expect_err("out of bounds pick"),
            invalid
        );
        assert_eq!(call_count(&db), 4);
    }
    set_reply((200, ok_body.to_owned()));
    let boundary = run(allowed.select_work_role(
        "co1",
        "a1",
        9_007_199_254_740_991,
        9_007_199_254_740_990,
    ))
    .expect("boundary pick");
    assert_eq!(boundary, selected);
    assert_eq!(call_count(&db), 5);
    let call = db.lock().expect("db lock").role_calls[4].clone();
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&call.1).expect("body"),
        serde_json::json!({
            "assignmentId": "a1",
            "assignmentVersion": 9_007_199_254_740_991i64,
            "revision": 9_007_199_254_740_990i64
        })
    );
}

fn tax_context_json() -> serde_json::Value {
    serde_json::json!({
        "companyId": "co1",
        "userId": "user-live-1",
        "role": "finance_maker",
        "permissions": ["finance.read", "finance.write", "finance.approve", "finance.pay"]
    })
}

fn tax_entry_json(
    id: &str,
    reference: &str,
    claim_month: &str,
    tax_minor: i64,
    status: &str,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "chart_id": "chart-1",
        "source_type": "invoice",
        "source_id": "inv-live-1",
        "source_version": 2,
        "direction": "output",
        "document_date": "2027-02-01",
        "accounting_date": "2027-02-01",
        "tax_point_date": "2027-02-01",
        "claim_month": claim_month,
        "document_reference": reference,
        "treatment": "standard",
        "deductible_bps": 10000,
        "taxable_minor": 100000,
        "tax_minor": tax_minor,
        "deductible_minor": 0,
        "status": status,
        "version": 1,
        "prepared_by": "user-live-1",
        "reviewed_by": null,
        "review_reason": null,
        "correction_id": null,
        "replaces_entry_id": null,
        "original_entry_id": null,
        "evidence_json": "{\"facts\":{\"legalBasis\":\"Revenue Code section 82\",\"taxPointEvidence\":\"Delivered in February\",\"documentEvidence\":\"Original tax invoice held\"}}"
    })
}

fn tax_package_body_with(id: &str) -> String {
    serde_json::json!({
        "data": {
            "package": {
                "id": id,
                "filing_kind": "original",
                "filing_month": "2027-02",
                "chart_id": "chart-1",
                "status": "prepared",
                "version": 1,
                "prepared_by": "user-live-1",
                "reviewed_by": null,
                "approved_by": null,
                "review_reason": null,
                "filing_reference": null,
                "export_hash": null,
                "original_package_id": null,
                "evidence_json": "{\"reason\":\"Monthly PP30 preparation\"}"
            },
            "snapshot": {
                "result": {
                    "outputVatMinor": 7000,
                    "inputVatMinor": 3500,
                    "deductibleInputMinor": 3500,
                    "disallowedInputMinor": 0,
                    "netMinor": 3500,
                    "payableMinor": 3500,
                    "creditMinor": 0
                },
                "register": [tax_entry_json("entry-live-1", "INV-LIVE-1", "2027-02", 7000, "prepared")]
            },
            "events": [{"id": "evt-live-1", "version": 1, "action": "prepared", "actor_id": "user-live-1"}],
            "currentRegisterMatches": true,
            "pendingCorrections": 0
        },
        "context": tax_context_json()
    })
    .to_string()
}

fn tax_correction_body_with(id: &str) -> String {
    let mut replacement = tax_entry_json("entry-repl-live", "TAX-LIVE-902", "2027-02", 7500, "prepared");
    replacement["correction_id"] = serde_json::json!(id);
    replacement["replaces_entry_id"] = serde_json::json!("entry-prev-live");
    replacement["original_entry_id"] = serde_json::json!("entry-prev-live");
    serde_json::json!({
        "data": {
            "correction": {
                "id": id,
                "root_entry_id": "entry-prev-live",
                "family_source_id": "inv-live-1",
                "reason": "Correct the claim month",
                "status": "approved",
                "version": 2,
                "prepared_by": "user-live-1",
                "reviewed_by": "user-live-2",
                "review_reason": null
            },
            "entries": [{
                "previous": tax_entry_json("entry-prev-live", "TAX-LIVE-901", "2027-01", 7000, "approved"),
                "replacement": replacement
            }]
        },
        "context": tax_context_json()
    })
    .to_string()
}

#[test]
fn live_tax_package_detail_allow_deny_missing_and_malformed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-live"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let stale = FinanceError::Unavailable(
        "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
            .to_owned(),
    );
    let malformed = FinanceError::Unavailable("malformed tax package detail".to_owned());
    let detail = run(allowed.get_tax_package_detail("pkg-live-1"))
        .expect("allow")
        .expect("some package");
    assert_eq!(detail.package.id, "pkg-live-1");
    assert_eq!(detail.package.filing_kind, "original");
    assert_eq!(detail.package.filing_month.as_deref(), Some("2027-02"));
    assert_eq!(detail.package.chart_id.as_deref(), Some("chart-1"));
    assert_eq!(detail.package.status, "prepared");
    assert_eq!(detail.package.version, 1);
    assert_eq!(detail.package.prepared_by, "user-live-1");
    assert_eq!(
        detail.package.reason.as_deref(),
        Some("Monthly PP30 preparation")
    );
    assert_eq!(detail.result.output_vat_minor, 7000);
    assert_eq!(detail.result.input_vat_minor, 3500);
    assert_eq!(detail.result.deductible_input_minor, 3500);
    assert_eq!(detail.result.disallowed_input_minor, 0);
    assert_eq!(detail.result.net_minor, 3500);
    assert_eq!(detail.result.payable_minor, 3500);
    assert_eq!(detail.result.credit_minor, 0);
    assert_eq!(detail.register.len(), 1);
    assert_eq!(detail.register[0].id, "entry-live-1");
    assert_eq!(detail.register[0].tax_minor, 7000);
    assert_eq!(detail.register[0].claim_month, "2027-02");
    assert_eq!(
        detail.register[0].evidence.legal_basis,
        "Revenue Code section 82"
    );
    assert_eq!(detail.events.len(), 1);
    assert_eq!(detail.events[0].action, "prepared");
    assert_eq!(detail.events[0].actor_id, "user-live-1");
    assert!(detail.current_register_matches);
    assert_eq!(detail.pending_corrections, 0);
    assert!(detail.access.read);
    assert!(detail.access.write);
    assert!(detail.access.approve);
    assert!(detail.access.pay);
    assert_eq!(detail.access.role.as_deref(), Some("finance_maker"));
    assert_eq!(detail.viewer_id.as_deref(), Some("user-live-1"));
    assert_eq!(
        db.lock().expect("db lock").tax_hits.clone(),
        vec!["/api/v1/holdings/acme/finance/vat-packages/pkg-live-1".to_owned()]
    );
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(seen.iter().all(|company| company == "co1"));
    assert_eq!(
        run(allowed.get_tax_package_detail("pkg-gone")).expect("missing"),
        None
    );
    assert_eq!(
        run(denied.get_tax_package_detail("pkg-live-1")).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_tax_package_detail("pkg-live-1")).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let hits = db.lock().expect("db lock").tax_hits.len();
    assert_eq!(
        run(allowed.get_tax_package_detail("  ")).expect_err("empty id"),
        FinanceError::Invalid("tax package id is required".to_owned())
    );
    assert_eq!(db.lock().expect("db lock").tax_hits.len(), hits);
    db.lock().expect("db lock").tax_package_body =
        Some(tax_package_body_with("pkg-other"));
    assert_eq!(
        run(allowed.get_tax_package_detail("pkg-live-1")).expect_err("wrong id"),
        malformed
    );
    let mut wrong_company: serde_json::Value =
        serde_json::from_str(&tax_package_body_with("pkg-live-1")).expect("fixture");
    wrong_company["context"]["companyId"] = serde_json::json!("co2");
    db.lock().expect("db lock").tax_package_body = Some(wrong_company.to_string());
    assert_eq!(
        run(allowed.get_tax_package_detail("pkg-live-1")).expect_err("wrong company"),
        stale
    );
    let mut absent_context: serde_json::Value =
        serde_json::from_str(&tax_package_body_with("pkg-live-1")).expect("fixture");
    absent_context
        .as_object_mut()
        .expect("fixture object")
        .remove("context");
    db.lock().expect("db lock").tax_package_body = Some(absent_context.to_string());
    assert_eq!(
        run(allowed.get_tax_package_detail("pkg-live-1")).expect_err("absent context"),
        FinanceError::Unavailable("malformed tax register".to_owned())
    );
    let mut negative: serde_json::Value =
        serde_json::from_str(&tax_package_body_with("pkg-live-1")).expect("fixture");
    negative["data"]["pendingCorrections"] = serde_json::json!(-1);
    db.lock().expect("db lock").tax_package_body = Some(negative.to_string());
    assert_eq!(
        run(allowed.get_tax_package_detail("pkg-live-1")).expect_err("negative pending"),
        malformed
    );
    db.lock().expect("db lock").tax_package_body = None;
    assert!(run(allowed.get_tax_package_detail("pkg-live-1"))
        .expect("allow again")
        .is_some());
}

#[test]
fn live_tax_correction_detail_allow_deny_missing_and_malformed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-live"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let stale = FinanceError::Unavailable(
        "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
            .to_owned(),
    );
    let malformed = FinanceError::Unavailable("malformed tax correction detail".to_owned());
    let detail = run(allowed.get_tax_correction_detail("cor-live-1"))
        .expect("allow")
        .expect("some correction");
    assert_eq!(detail.correction.id, "cor-live-1");
    assert_eq!(detail.correction.root_entry_id, "entry-prev-live");
    assert_eq!(detail.correction.family_source_id, "inv-live-1");
    assert_eq!(detail.correction.reason, "Correct the claim month");
    assert_eq!(detail.correction.status, "approved");
    assert_eq!(detail.correction.version, 2);
    assert_eq!(detail.correction.prepared_by, "user-live-1");
    assert_eq!(detail.correction.reviewed_by.as_deref(), Some("user-live-2"));
    assert_eq!(detail.entries.len(), 1);
    assert_eq!(detail.entries[0].previous.id, "entry-prev-live");
    assert_eq!(detail.entries[0].previous.tax_minor, 7000);
    assert_eq!(detail.entries[0].previous.claim_month, "2027-01");
    assert_eq!(detail.entries[0].previous.status, "approved");
    assert_eq!(detail.entries[0].replacement.id, "entry-repl-live");
    assert_eq!(detail.entries[0].replacement.tax_minor, 7500);
    assert_eq!(detail.entries[0].replacement.claim_month, "2027-02");
    assert_eq!(
        detail.entries[0].replacement.correction_id.as_deref(),
        Some("cor-live-1")
    );
    assert_eq!(
        detail.entries[0].replacement.replaces_entry_id.as_deref(),
        Some("entry-prev-live")
    );
    assert!(detail.access.read);
    assert!(detail.access.write);
    assert!(detail.access.approve);
    assert!(detail.access.pay);
    assert_eq!(detail.access.role.as_deref(), Some("finance_maker"));
    assert_eq!(detail.viewer_id.as_deref(), Some("user-live-1"));
    assert_eq!(
        db.lock().expect("db lock").tax_hits.clone(),
        vec!["/api/v1/holdings/acme/finance/vat-corrections/cor-live-1".to_owned()]
    );
    assert_eq!(
        run(allowed.get_tax_correction_detail("cor-gone")).expect("missing"),
        None
    );
    assert_eq!(
        run(denied.get_tax_correction_detail("cor-live-1")).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_tax_correction_detail("cor-live-1")).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let hits = db.lock().expect("db lock").tax_hits.len();
    assert_eq!(
        run(allowed.get_tax_correction_detail("  ")).expect_err("empty id"),
        FinanceError::Invalid("tax correction id is required".to_owned())
    );
    assert_eq!(db.lock().expect("db lock").tax_hits.len(), hits);
    db.lock().expect("db lock").tax_correction_body =
        Some(tax_correction_body_with("cor-other"));
    assert_eq!(
        run(allowed.get_tax_correction_detail("cor-live-1")).expect_err("wrong id"),
        malformed
    );
    let mut wrong_company: serde_json::Value =
        serde_json::from_str(&tax_correction_body_with("cor-live-1")).expect("fixture");
    wrong_company["context"]["companyId"] = serde_json::json!("co2");
    db.lock().expect("db lock").tax_correction_body = Some(wrong_company.to_string());
    assert_eq!(
        run(allowed.get_tax_correction_detail("cor-live-1")).expect_err("wrong company"),
        stale
    );
    let mut absent_context: serde_json::Value =
        serde_json::from_str(&tax_correction_body_with("cor-live-1")).expect("fixture");
    absent_context
        .as_object_mut()
        .expect("fixture object")
        .remove("context");
    db.lock().expect("db lock").tax_correction_body = Some(absent_context.to_string());
    assert_eq!(
        run(allowed.get_tax_correction_detail("cor-live-1")).expect_err("absent context"),
        FinanceError::Unavailable("malformed tax register".to_owned())
    );
    db.lock().expect("db lock").tax_correction_body = None;
    assert!(run(allowed.get_tax_correction_detail("cor-live-1"))
        .expect("allow again")
        .is_some());
}

fn sales_list_full_body() -> String {
    serde_json::json!({
        "data": {
            "query": {"tab": "invoices"},
            "summary": [
                {"currency": "THB", "awaiting_minor": 107000, "overdue_minor": 107000}
            ],
            "received": [
                {"currency": "THB", "received_minor": 50000}
            ],
            "page": {
                "items": [{
                    "id": "inv-live-sales-1",
                    "party_id": "party-live-1",
                    "party_name": "Live Customer Co",
                    "invoice_number": "INV-LIVE-1",
                    "invoice_date": "2027-02-01",
                    "due_date": "2027-02-15",
                    "currency": "THB",
                    "subtotal_minor": 22430,
                    "tax_minor": 1570,
                    "total_minor": 24000,
                    "outstanding_minor": 24000,
                    "status": "posted",
                    "version": 2
                }],
                "nextCursor": "cur-2",
                "previousCursor": "cur-0",
                "hasMore": true
            },
            "permissionRequired": null
        }
    })
    .to_string()
}

#[test]
fn live_sales_invoice_list_allow_deny_failure_and_filters() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-live"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let malformed = FinanceError::Unavailable("malformed sales invoice list".to_owned());
    db.lock().expect("db lock").sales_body = Some(sales_list_full_body());
    let filters = SalesListFilters {
        q: Some("  INV-LIVE  ".to_owned()),
        status: Some("posted".to_owned()),
        start_date: Some("2027-02-01".to_owned()),
        end_date: Some("2027-02-28".to_owned()),
        currency: Some("THB".to_owned()),
        queue: Some("overdue".to_owned()),
        cursor: Some("cur-1".to_owned()),
    };
    let list = run(allowed.get_sales_invoice_list(&filters)).expect("allow");
    assert_eq!(list.items.len(), 1);
    assert_eq!(list.items[0].id, "inv-live-sales-1");
    assert_eq!(list.items[0].number, "INV-LIVE-1");
    assert_eq!(list.items[0].party_id, "party-live-1");
    assert_eq!(list.items[0].party_name, "Live Customer Co");
    assert_eq!(list.items[0].invoice_date, "2027-02-01");
    assert_eq!(list.items[0].due_date, "2027-02-15");
    assert_eq!(list.items[0].currency, "THB");
    assert_eq!(list.items[0].subtotal_minor, 22430);
    assert_eq!(list.items[0].tax_minor, 1570);
    assert_eq!(list.items[0].total_minor, 24000);
    assert_eq!(list.items[0].outstanding_minor, 24000);
    assert_eq!(list.items[0].status, "posted");
    assert_eq!(list.items[0].version, 2);
    assert_eq!(list.summary[0].awaiting_minor, Some(107000));
    assert_eq!(list.received[0].received_minor, Some(50000));
    assert_eq!(list.next_cursor.as_deref(), Some("cur-2"));
    assert_eq!(list.previous_cursor.as_deref(), Some("cur-0"));
    assert!(list.has_more);
    assert_eq!(list.permission_required, None);
    assert!(!list.access.read);
    assert!(!list.access.write);
    assert_eq!(list.access.role, None);
    let queries = db.lock().expect("db lock").sales_queries.clone();
    let last = queries.last().expect("query recorded");
    for needle in [
        "tab=invoices",
        "q=INV-LIVE",
        "status=posted",
        "startDate=2027-02-01",
        "endDate=2027-02-28",
        "currency=THB",
        "queue=overdue",
        "cursor=cur-1",
    ] {
        assert!(last.contains(needle), "{needle} in {last}");
    }
    assert!(!last.contains("%20"));
    let plain = run(allowed.get_sales_invoice_list(&SalesListFilters::default())).expect("plain");
    assert_eq!(plain.items.len(), 1);
    let queries = db.lock().expect("db lock").sales_queries.clone();
    let last = queries.last().expect("query recorded");
    assert!(last.contains("tab=invoices"), "{last}");
    assert!(!last.contains("q="), "{last}");
    assert!(!last.contains("cursor="), "{last}");
    assert_eq!(
        run(denied.get_sales_invoice_list(&SalesListFilters::default())).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_sales_invoice_list(&SalesListFilters::default())).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let mut wrong_tab: serde_json::Value =
        serde_json::from_str(&sales_list_full_body()).expect("fixture");
    wrong_tab["data"]["query"]["tab"] = serde_json::json!("receipts");
    db.lock().expect("db lock").sales_body = Some(wrong_tab.to_string());
    assert_eq!(
        run(allowed.get_sales_invoice_list(&SalesListFilters::default())).expect_err("wrong tab"),
        malformed
    );
    let mut wrong_status: serde_json::Value =
        serde_json::from_str(&sales_list_full_body()).expect("fixture");
    wrong_status["data"]["page"]["items"][0]["status"] = serde_json::json!("unknown");
    db.lock().expect("db lock").sales_body = Some(wrong_status.to_string());
    assert_eq!(
        run(allowed.get_sales_invoice_list(&SalesListFilters::default()))
            .expect_err("wrong status"),
        malformed
    );
}

fn bank_match_body_with(id: &str) -> String {
    serde_json::json!({
        "data": {
            "selectedTransaction": {
                "id": id,
                "company_id": "co1",
                "external_id": "EXT-LIVE-9",
                "description": "Customer receipt",
                "transaction_date": "2027-02-01",
                "amount_minor": -25000,
                "currency": "THB",
                "match_status": "unmatched",
                "matched_type": null,
                "matched_id": null,
                "version": 2,
                "bank_account": "bank-live-1",
                "statement_number": "ST-LIVE-1"
            },
            "payments": [{
                "id": "pay-live-1",
                "payment_number": "PAY-LIVE-1",
                "kind": "receipt",
                "status": "released",
                "payment_date": "2027-02-01",
                "amount_minor": 25000,
                "withheld_minor": 0,
                "currency": "THB",
                "bank_account": "bank-live-1"
            }]
        },
        "context": {"role": "finance_maker", "permissions": ["finance.read", "finance.write"]}
    })
    .to_string()
}

#[test]
fn live_bank_transaction_detail_allow_deny_missing_and_malformed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-token"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let malformed = FinanceError::Unavailable("malformed bank match".to_owned());
    let found = run(allowed.get_bank_match("  bt-live-1  ")).expect("allow");
    assert_eq!(found.selected.id, "bt-live-1");
    assert_eq!(found.selected.external_id, "EXT-LIVE-9");
    assert_eq!(found.selected.description, "Customer receipt");
    assert_eq!(found.selected.transaction_date, "2027-02-01");
    assert_eq!(found.selected.amount_minor, -25000);
    assert_eq!(found.selected.currency, "THB");
    assert_eq!(found.selected.match_status, "unmatched");
    assert_eq!(found.selected.matched_type, None);
    assert_eq!(found.selected.matched_id, None);
    assert_eq!(found.selected.version, 2);
    assert_eq!(found.selected.bank_account, "bank-live-1");
    assert_eq!(found.selected.statement_number, "ST-LIVE-1");
    assert_eq!(found.payments.len(), 1);
    assert_eq!(found.payments[0].id, "pay-live-1");
    assert_eq!(found.payments[0].number, "PAY-LIVE-1");
    assert_eq!(found.payments[0].kind, "receipt");
    assert_eq!(found.payments[0].status, "released");
    assert_eq!(found.payments[0].amount_minor, 25000);
    assert_eq!(found.payments[0].withheld_minor, 0);
    assert!(found.access.read);
    assert!(found.access.write);
    assert_eq!(found.access.role.as_deref(), Some("finance_maker"));
    assert_eq!(
        db.lock().expect("db lock").bank_hits.clone(),
        vec!["/api/v1/holdings/acme/finance/bank?match=bt-live-1".to_owned()]
    );
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|company| company == "co1"));
    assert_eq!(
        run(allowed.get_bank_match("bt-gone")).expect_err("missing"),
        FinanceError::NotFound
    );
    assert_eq!(
        run(denied.get_bank_match("bt-live-1")).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_bank_match("bt-live-1")).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let hits = db.lock().expect("db lock").bank_hits.len();
    assert_eq!(
        run(allowed.get_bank_match("  ")).expect_err("empty id"),
        FinanceError::Invalid("bank transaction id is required".to_owned())
    );
    assert_eq!(db.lock().expect("db lock").bank_hits.len(), hits);
    db.lock().expect("db lock").bank_body = Some(bank_match_body_with("bt-other"));
    assert_eq!(
        run(allowed.get_bank_match("bt-live-1")).expect_err("wrong id"),
        malformed
    );
    let mut foreign: serde_json::Value =
        serde_json::from_str(&bank_match_body_with("bt-live-1")).expect("fixture");
    foreign["data"]["selectedTransaction"]["company_id"] = serde_json::json!("co2");
    db.lock().expect("db lock").bank_body = Some(foreign.to_string());
    assert_eq!(
        run(allowed.get_bank_match("bt-live-1")).expect_err("foreign company"),
        malformed
    );
    let mut bad_payment: serde_json::Value =
        serde_json::from_str(&bank_match_body_with("bt-live-1")).expect("fixture");
    bad_payment["data"]["payments"][0]["amount_minor"] = serde_json::json!(0);
    db.lock().expect("db lock").bank_body = Some(bad_payment.to_string());
    assert_eq!(
        run(allowed.get_bank_match("bt-live-1")).expect_err("bad payment"),
        FinanceError::Unavailable("malformed payment candidate".to_owned())
    );
    db.lock().expect("db lock").bank_body = None;
    assert!(run(allowed.get_bank_match("bt-live-1")).is_ok());
}

fn accrual_schedule_json(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "description": "Live rent accrual",
        "debit_account_id": "acct-debit",
        "credit_account_id": "acct-credit",
        "debit_code": "6100",
        "debit_name": "Rent expense",
        "credit_code": "2100",
        "credit_name": "Accrued liabilities",
        "currency": "THB",
        "total_minor": 120000,
        "start_date": "2027-01-01",
        "end_date": "2027-12-01",
        "next_run_date": "2027-02-01",
        "frequency": "monthly",
        "status": "active",
        "version": 3,
        "created_by": "user-live-1"
    })
}

fn accrual_run_json(id: &str, schedule_id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "schedule_id": schedule_id,
        "description": "Live rent accrual run",
        "period_start": "2027-02-01",
        "period_end": "2027-02-28",
        "amount_minor": 10000,
        "currency": "THB",
        "journal_id": "journal-live-1",
        "schedule_version": 3,
        "status": "prepared",
        "version": 1,
        "prepared_by": "user-live-2"
    })
}

fn accrual_workspace_body() -> String {
    serde_json::json!({
        "data": {
            "schedules": [
                accrual_schedule_json("sched-live-1"),
                accrual_schedule_json("sched-live-2")
            ],
            "runs": [
                accrual_run_json("run-live-1", "sched-live-1"),
                accrual_run_json("run-live-2", "sched-live-2")
            ],
            "accounts": [
                {"id": "acct-debit", "code": "6100", "name": "Rent expense", "currency": "THB"},
                {"id": "acct-credit", "code": "2100", "name": "Accrued liabilities", "currency": "THB"}
            ]
        }
    })
    .to_string()
}

#[test]
fn live_accrual_schedule_detail_allow_deny_missing_and_malformed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-token"));
    let anon = port(addr, None);
    let workspace = run(allowed.get_accrual_workspace()).expect("workspace");
    assert_eq!(workspace.schedules.len(), 2);
    assert_eq!(workspace.runs.len(), 2);
    assert_eq!(workspace.accounts.len(), 2);
    assert!(!workspace.access.read);
    assert!(!workspace.access.write);
    assert_eq!(workspace.current_user_id, None);
    let outcome = run(allowed.get_accrual_schedule_detail("  sched-live-1  ")).expect("allow");
    let AccrualScheduleDetailOutcome::Found(detail) = outcome else {
        panic!("expected found accrual schedule detail");
    };
    assert_eq!(detail.schedule.id, "sched-live-1");
    assert_eq!(detail.schedule.description, "Live rent accrual");
    assert_eq!(detail.schedule.debit_account_id, "acct-debit");
    assert_eq!(detail.schedule.credit_account_id, "acct-credit");
    assert_eq!(detail.schedule.currency, "THB");
    assert_eq!(detail.schedule.total_minor, 120000);
    assert_eq!(detail.schedule.frequency, "monthly");
    assert_eq!(detail.schedule.status, "active");
    assert_eq!(detail.schedule.version, 3);
    assert_eq!(detail.schedule.created_by, "user-live-1");
    assert_eq!(detail.runs.len(), 1);
    assert_eq!(detail.runs[0].id, "run-live-1");
    assert_eq!(detail.runs[0].schedule_id, "sched-live-1");
    assert_eq!(detail.runs[0].amount_minor, 10000);
    assert_eq!(detail.runs[0].status, "prepared");
    assert!(!detail.access.read);
    assert!(!detail.access.write);
    assert_eq!(detail.access.role, None);
    assert_eq!(detail.current_user_id, None);
    assert_eq!(
        db.lock().expect("db lock").accrual_hits.clone(),
        vec![
            "/api/v1/holdings/acme/finance/accrual-schedules".to_owned(),
            "/api/v1/holdings/acme/finance/accrual-schedules".to_owned()
        ]
    );
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|company| company == "co1"));
    assert_eq!(
        run(allowed.get_accrual_schedule_detail("sched-gone")).expect("missing"),
        AccrualScheduleDetailOutcome::Missing
    );
    assert_eq!(
        run(denied.get_accrual_schedule_detail("sched-live-1")).expect("deny"),
        AccrualScheduleDetailOutcome::Denied
    );
    assert_eq!(
        run(anon.get_accrual_schedule_detail("sched-live-1")).expect("anon"),
        AccrualScheduleDetailOutcome::Denied
    );
    let hits = db.lock().expect("db lock").accrual_hits.len();
    assert_eq!(
        run(allowed.get_accrual_schedule_detail("  ")).expect_err("empty id"),
        FinanceError::Invalid("accrual schedule id is required".to_owned())
    );
    assert_eq!(db.lock().expect("db lock").accrual_hits.len(), hits);
    let mut duplicate: serde_json::Value =
        serde_json::from_str(&accrual_workspace_body()).expect("fixture");
    let row = duplicate["data"]["schedules"][0].clone();
    duplicate["data"]["schedules"]
        .as_array_mut()
        .expect("schedules")
        .push(row);
    db.lock().expect("db lock").accrual_body = Some(duplicate.to_string());
    assert_eq!(
        run(allowed.get_accrual_schedule_detail("sched-live-1"))
            .expect("duplicate"),
        AccrualScheduleDetailOutcome::Duplicate
    );
    let mut bad: serde_json::Value =
        serde_json::from_str(&accrual_workspace_body()).expect("fixture");
    bad["data"]["schedules"][0]["status"] = serde_json::json!("bogus");
    db.lock().expect("db lock").accrual_body = Some(bad.to_string());
    assert_eq!(
        run(allowed.get_accrual_schedule_detail("sched-live-1")).expect_err("bad status"),
        FinanceError::Unavailable("malformed accrual workspace".to_owned())
    );
    let mut foreign: serde_json::Value =
        serde_json::from_str(&accrual_workspace_body()).expect("fixture");
    foreign["data"]["schedules"][0]["company_id"] = serde_json::json!("co2");
    db.lock().expect("db lock").accrual_body = Some(foreign.to_string());
    assert_eq!(
        run(allowed.get_accrual_schedule_detail("sched-live-1"))
            .expect_err("foreign company"),
        FinanceError::Unavailable(
            "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                .to_owned()
        )
    );
    db.lock().expect("db lock").accrual_body = None;
    assert!(matches!(
        run(allowed.get_accrual_schedule_detail("sched-live-1")).expect("allow again"),
        AccrualScheduleDetailOutcome::Found(_)
    ));
}

fn book_rule_json(id: &str, company_id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "company_id": company_id,
        "primary_chart_id": "chart-1",
        "secondary_chart_id": "chart-2",
        "primary_name": "Main",
        "secondary_name": "Second",
        "effective_date": "2026-01-01",
        "status": "approved",
        "version": 2,
        "prepared_by": "user-live-1",
        "reviewed_by": "user-live-2",
        "reason": "Statutory ledger",
        "opening_hash": "hash-live-1"
    })
}

fn book_workspace_body() -> String {
    serde_json::json!({
        "data": {
            "definitions": [{
                "id": "dim-live-1",
                "company_id": "co1",
                "code": "region",
                "name": "Region",
                "required": 1,
                "status": "active",
                "version": 1
            }],
            "values": [{
                "id": "val-live-1",
                "dimension_id": "dim-live-1",
                "company_id": "co1",
                "code": "north",
                "name": "North",
                "status": "active",
                "version": 1
            }],
            "rules": [book_rule_json("rule-live-1", "co1")],
            "mappings": [{
                "rule_id": "rule-live-1",
                "primary_account_id": "acct-1",
                "secondary_account_id": "acct-2"
            }],
            "charts": [
                {"id": "chart-1", "name": "Main", "base_currency": "THB"},
                {"id": "chart-2", "name": "Second", "base_currency": "THB"}
            ],
            "accounts": [
                {"id": "acct-1", "chart_id": "chart-1", "code": "1000", "name": "Cash"},
                {"id": "acct-2", "chart_id": "chart-2", "code": "1000", "name": "Cash"}
            ],
            "periods": [{
                "id": "per-live-1",
                "name": "2026-01",
                "start_date": "2026-01-01",
                "end_date": "2026-01-31"
            }]
        },
        "context": {"role": "finance_maker", "permissions": ["finance.read", "finance.write"]}
    })
    .to_string()
}

#[test]
fn live_book_workspace_allow_deny_and_malformed() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-token"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let malformed = FinanceError::Unavailable("malformed book workspace".to_owned());
    let workspace = run(allowed.get_book_workspace()).expect("workspace");
    assert_eq!(workspace.rules.len(), 1);
    assert_eq!(workspace.rules[0].id, "rule-live-1");
    assert_eq!(workspace.rules[0].company_id, "co1");
    assert_eq!(workspace.rules[0].primary_chart_id, "chart-1");
    assert_eq!(workspace.rules[0].secondary_chart_id, "chart-2");
    assert_eq!(workspace.rules[0].primary_name, "Main");
    assert_eq!(workspace.rules[0].secondary_name, "Second");
    assert_eq!(workspace.rules[0].effective_date, "2026-01-01");
    assert_eq!(workspace.rules[0].status, "approved");
    assert_eq!(workspace.rules[0].version, 2);
    assert_eq!(workspace.rules[0].prepared_by, "user-live-1");
    assert_eq!(workspace.mappings.len(), 1);
    assert_eq!(workspace.mappings[0].rule_id, "rule-live-1");
    assert_eq!(workspace.mappings[0].primary_account_id, "acct-1");
    assert_eq!(workspace.mappings[0].secondary_account_id, "acct-2");
    assert_eq!(workspace.definitions.len(), 1);
    assert_eq!(workspace.definitions[0].code, "region");
    assert!(workspace.definitions[0].required);
    assert_eq!(workspace.values.len(), 1);
    assert_eq!(workspace.values[0].dimension_id, "dim-live-1");
    assert_eq!(workspace.charts.len(), 2);
    assert_eq!(workspace.accounts.len(), 2);
    assert_eq!(workspace.periods.len(), 1);
    assert_eq!(workspace.periods[0].start_date, "2026-01-01");
    assert!(workspace.access.read);
    assert!(workspace.access.write);
    assert_eq!(workspace.access.role.as_deref(), Some("finance_maker"));
    assert_eq!(
        db.lock().expect("db lock").book_hits.clone(),
        vec!["/api/v1/holdings/acme/finance/book-mappings".to_owned()]
    );
    let seen = db.lock().expect("db lock").seen_company.clone();
    assert!(seen.iter().all(|company| company == "co1"));
    assert_eq!(
        run(denied.get_book_workspace()).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_book_workspace()).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let mut orphan: serde_json::Value =
        serde_json::from_str(&book_workspace_body()).expect("fixture");
    orphan["data"]["mappings"][0]["rule_id"] = serde_json::json!("rule-gone");
    db.lock().expect("db lock").book_body = Some(orphan.to_string());
    assert_eq!(
        run(allowed.get_book_workspace()).expect_err("orphan mapping"),
        malformed
    );
    let mut bad_status: serde_json::Value =
        serde_json::from_str(&book_workspace_body()).expect("fixture");
    bad_status["data"]["rules"][0]["status"] = serde_json::json!("posted");
    db.lock().expect("db lock").book_body = Some(bad_status.to_string());
    assert_eq!(
        run(allowed.get_book_workspace()).expect_err("bad status"),
        malformed
    );
    db.lock().expect("db lock").book_body = None;
    assert_eq!(run(allowed.get_book_workspace()).expect("allow again").rules.len(), 1);
}

#[test]
fn live_book_record_selection_foreign_denial_and_section() {
    let (addr, db) = start();
    let allowed = port(addr, Some("Bearer [REDACTED]"));
    let denied = port(addr, Some("Bearer denied-token"));
    let anon = port(addr, None);
    let forbidden =
        FinanceError::Forbidden("Your selected role does not grant Finance access.".to_owned());
    let record = run(allowed.get_book_record("  rule-live-1  ")).expect("record");
    assert_eq!(record.rule.id, "rule-live-1");
    assert_eq!(record.rule.company_id, "co1");
    assert_eq!(record.rule.status, "approved");
    assert_eq!(record.rule.version, 2);
    assert_eq!(record.mappings.len(), 1);
    assert_eq!(record.mappings[0].primary_account_id, "acct-1");
    assert_eq!(record.mappings[0].secondary_account_id, "acct-2");
    assert_eq!(record.accounts.len(), 2);
    assert!(record.access.read);
    assert!(record.can_write());
    assert!(!record.can_approve(Some("user-live-2")));
    assert_eq!(
        db.lock().expect("db lock").book_hits.clone(),
        vec!["/api/v1/holdings/acme/finance/book-mappings".to_owned()]
    );
    assert_eq!(
        run(allowed.get_book_record("rule-gone")).expect_err("missing"),
        FinanceError::NotFound
    );
    let mut foreign: serde_json::Value =
        serde_json::from_str(&book_workspace_body()).expect("fixture");
    foreign["data"]["rules"] = serde_json::json!([book_rule_json("rule-live-1", "co2")]);
    db.lock().expect("db lock").book_body = Some(foreign.to_string());
    assert_eq!(
        run(allowed.get_book_record("rule-live-1")).expect_err("foreign company"),
        FinanceError::NotFound
    );
    db.lock().expect("db lock").book_body = None;
    assert_eq!(
        run(denied.get_book_record("rule-live-1")).expect_err("deny"),
        forbidden
    );
    assert_eq!(
        run(anon.get_book_record("rule-live-1")).expect_err("anon"),
        FinanceError::Unauthorized
    );
    let hits = db.lock().expect("db lock").book_hits.len();
    assert_eq!(
        run(allowed.get_book_record("  ")).expect_err("empty id"),
        FinanceError::Invalid("book rule id is required".to_owned())
    );
    assert_eq!(db.lock().expect("db lock").book_hits.len(), hits);
    let mut duplicate: serde_json::Value =
        serde_json::from_str(&book_workspace_body()).expect("fixture");
    let row = duplicate["data"]["rules"][0].clone();
    duplicate["data"]["rules"]
        .as_array_mut()
        .expect("rules")
        .push(row);
    db.lock().expect("db lock").book_body = Some(duplicate.to_string());
    assert_eq!(
        run(allowed.get_book_record("rule-live-1")).expect_err("duplicate"),
        FinanceError::Unavailable("malformed book record".to_owned())
    );
    db.lock().expect("db lock").book_body = None;
    assert_eq!(
        run(allowed.get_book_record("rule-live-1")).expect("allow again").rule.id,
        "rule-live-1"
    );
    assert_eq!(book_record_section(None).expect("default"), "overview");
    assert_eq!(
        book_record_section(Some("overview")).expect("overview"),
        "overview"
    );
    assert_eq!(
        book_record_section(Some("history")).expect_err("unknown section"),
        FinanceError::NotFound
    );
}

fn serve_starter(
    status: u16,
    body: &str,
    count: usize,
) -> (std::net::SocketAddr, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind starter");
    let addr = listener.local_addr().expect("starter addr");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_thread = seen.clone();
    let reply = body.to_owned();
    std::thread::spawn(move || {
        for _ in 0..count {
            let Ok((mut stream, _)) = listener.accept() else {
                return;
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .expect("starter timeout");
            let mut raw = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        raw.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&raw);
                        let Some((head, _)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let want = head
                            .lines()
                            .find_map(|line| {
                                let (name, value) = line.split_once(':')?;
                                name.eq_ignore_ascii_case("content-length")
                                    .then(|| value.trim().parse::<usize>().ok())
                                    .flatten()
                            })
                            .unwrap_or(0);
                        if raw.len() >= text.find("\r\n\r\n").expect("head end") + 4 + want {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            seen_thread
                .lock()
                .expect("seen lock")
                .push(String::from_utf8_lossy(&raw).into_owned());
            let response = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{reply}",
                reply.len()
            );
            let _ = stream.write_all(response.as_bytes());
        }
    });
    (addr, seen)
}

fn starter_live_input() -> StarterCreateInput {
    StarterCreateInput {
        name: "Company THB ledger".to_owned(),
        first_month: "2026-01".to_owned(),
        organization_dimensions: true,
        reason: "Opening the Company books".to_owned(),
    }
}

#[test]
fn live_starter_create_replay_same_key_same_body() {
    let (addr, seen) = serve_starter(
        201,
        r#"{"data":{"id":"starter-chart-1","periodId":"starter-period-1","currency":"THB","preset":"thai_services_v1","version":1,"accountCount":23,"policyReviewRequired":true}}"#,
        2,
    );
    let port = HttpFinancePort::new(
        format!("http://{addr}"),
        "acme",
        Vec::new(),
        Sock,
    );
    let key = starter_create_key("0123456789abcdef0123456789abcdef").expect("key");
    let first = run(port.create_starter(&starter_live_input(), &key)).expect("create");
    let replay = run(port.create_starter(&starter_live_input(), &key)).expect("replay");
    assert_eq!(first, replay);
    assert_eq!(first.id, "starter-chart-1");
    assert_eq!(first.account_count, 23);
    let requests = seen.lock().expect("seen lock");
    assert_eq!(requests.len(), 2);
    let expected_body = r#"{"expectedVersion":0,"firstMonth":"2026-01","name":"Company THB ledger","organizationDimensions":true,"preset":"thai_services_v1","reason":"Opening the Company books"}"#;
    for request in requests.iter() {
        assert!(
            request.contains("POST /api/v1/holdings/acme/finance/setup/starter "),
            "{request}"
        );
        assert!(
            request
                .to_lowercase()
                .contains(&format!("idempotency-key: {key}").to_lowercase()),
            "{request}"
        );
        assert!(request.to_lowercase().contains("content-type: application/json"), "{request}");
        assert!(request.contains(expected_body), "{request}");
    }
}

#[test]
fn live_starter_create_forbidden_maps_to_forbidden() {
    let (addr, seen) = serve_starter(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"Finance write is required."}}"#,
        1,
    );
    let port = HttpFinancePort::new(
        format!("http://{addr}"),
        "acme",
        Vec::new(),
        Sock,
    );
    let key = starter_create_key("0123456789abcdef0123456789abcdef").expect("key");
    let err = run(port.create_starter(&starter_live_input(), &key)).expect_err("forbidden");
    assert_eq!(
        err,
        FinanceError::Forbidden("Finance write is required.".to_owned())
    );
    assert_eq!(seen.lock().expect("seen lock").len(), 1);
}
