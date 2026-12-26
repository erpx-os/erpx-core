use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_legal_portal_product_ui::port::{
    BillingInput, BillingRow, CommandAck, CommandSource, CommentRow, DocSummary, EnrollInput,
    EnvelopeRow, Fut, HttpLegalPortalPort, LegalPortalError, LegalPortalPort, PendingAction,
    PendingKind, PortalCommandInput, PortalPreference, PortalPurchase, PreferenceInput, Share,
    ShareDetail, Snapshot, UploadFile, UploadTransport, sha256_hex, upload_request_fingerprint,
    valid_uuid,
};
use erpx_legal_portal_product_ui::screens::{
    EntryView, billing_ready, can_bill, can_decline, can_recover, can_sign, can_submit, can_view,
    central_enroll_href, continue_ready, detail_matches, enroll_ready, enroll_token_from_hash,
    entry_text, entry_view, error_line, expiry_text, home_href, launch_target, pin_id,
    pinned_first, quick_items, retryable, share_rows, toggle_pin,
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

fn sample_share(id: &str) -> Share {
    Share {
        id: id.to_owned(),
        document_id: format!("doc-{id}"),
        expires_at: 1_800_000_000_000,
        user_id: None,
        name: "NDA draft".to_owned(),
        version: 2,
        checksum: "sum1".to_owned(),
    }
}

fn sample_detail(id: &str, kind: &str) -> ShareDetail {
    ShareDetail {
        share_id: id.to_owned(),
        kind: kind.to_owned(),
        doc: DocSummary {
            name: "NDA draft".to_owned(),
            body: "Body text".to_owned(),
            version: 2,
            checksum: "sum1".to_owned(),
        },
        comments: vec![CommentRow {
            body: "Please review".to_owned(),
            created_at: 1_700_000_000_000,
        }],
        envelopes: vec![EnvelopeRow {
            id: "e1".to_owned(),
            state: "sent".to_owned(),
            consent: "I agree".to_owned(),
            signer_state: "pending".to_owned(),
            expires_at: 1_800_000_000_000,
        }],
        billing: if kind == "counsel" {
            vec![BillingRow {
                id: "b1".to_owned(),
                title: "Review".to_owned(),
                state: "draft".to_owned(),
                minutes: "30".to_owned(),
                amount: "500".to_owned(),
            }]
        } else {
            Vec::new()
        },
        signing_enabled: false,
        purchase: None,
    }
}

struct Mock {
    shares: Vec<Share>,
    details: Vec<ShareDetail>,
    fail: Option<LegalPortalError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            shares: vec![sample_share("s1"), sample_share("s2")],
            details: vec![
                sample_detail("s1", "counsel"),
                sample_detail("s2", "request"),
            ],
            fail: None,
        }
    }
}

impl LegalPortalPort for Mock {
    fn list_shares<'a>(&'a self) -> Fut<'a, Vec<Share>> {
        let shares = self.shares.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(shares),
            }
        })
    }

    fn get_share<'a>(&'a self, share_id: &'a str) -> Fut<'a, Option<ShareDetail>> {
        let found = self
            .details
            .iter()
            .find(|detail| detail.share_id == share_id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn snapshot<'a>(&'a self, share_id: Option<&'a str>) -> Fut<'a, Snapshot> {
        let snap = Snapshot {
            shares: self.shares.clone(),
            detail: share_id.and_then(|id| {
                self.details
                    .iter()
                    .find(|detail| detail.share_id == id)
                    .cloned()
            }),
            preferences: PortalPreference {
                pinned_ids: None,
                version: 1,
            },
            command_scope: "a".repeat(64),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(snap),
            }
        })
    }

    fn preferences<'a>(&'a self) -> Fut<'a, PortalPreference> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PortalPreference {
                    pinned_ids: Some(vec!["share:s1".to_owned()]),
                    version: 3,
                }),
            }
        })
    }

    fn save_preferences<'a>(
        &'a self,
        input: &'a PreferenceInput,
    ) -> Fut<'a, PortalPreference> {
        let fail = self.fail.clone();
        let input = input.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PortalPreference {
                    pinned_ids: input.pinned_ids.clone(),
                    version: input.expected_version + 1,
                }),
            }
        })
    }

    fn enroll<'a>(&'a self, _input: &'a EnrollInput) -> Fut<'a, ()> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }

    fn continue_target<'a>(&'a self, share_id: &'a str) -> Fut<'a, String> {
        let fail = self.fail.clone();
        let share_id = share_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(format!("/legal-portal/acme?share={share_id}")),
            }
        })
    }

    fn pending(&self, _scope: &str) -> Option<PendingAction> {
        None
    }

    fn command<'a>(
        &'a self,
        _source: &'a CommandSource,
        _scope: &'a str,
        _input: &'a PortalCommandInput,
    ) -> Fut<'a, CommandAck> {
        Box::pin(async {
            Err(LegalPortalError::Invalid(
                "Use the original shared-document action.".into(),
            ))
        })
    }

    fn upload<'a>(
        &'a self,
        _source: &'a CommandSource,
        _scope: &'a str,
        _file: &'a UploadFile,
    ) -> Fut<'a, CommandAck> {
        Box::pin(async {
            Err(LegalPortalError::Invalid(
                "Select a PDF or DOCX between 1 byte and 10 MB.".into(),
            ))
        })
    }

    fn recover<'a>(
        &'a self,
        _scope: &'a str,
        _file: Option<&'a UploadFile>,
    ) -> Fut<'a, Option<CommandAck>> {
        Box::pin(async { Ok(None) })
    }

    fn download_url(&self, share_id: &str) -> Result<String, LegalPortalError> {
        Ok(format!("/legal-portal/acme/{share_id}/download"))
    }
}

#[test]
fn mock_list_then_by_id_detail_for_each_kind() {
    let mock = Mock::sample();
    let shares = run(mock.list_shares()).expect("share list");
    let rows = share_rows(&shares);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "NDA draft");
    assert_eq!(rows[0].sub, "v2");
    let counsel = run(mock.get_share("s1")).expect("counsel read");
    assert_eq!(
        counsel.as_ref().map(|detail| detail.kind.as_str()),
        Some("counsel")
    );
    assert_eq!(counsel.as_ref().map(|detail| detail.billing.len()), Some(1));
    assert!(
        counsel
            .as_ref()
            .is_some_and(|detail| detail_matches(detail, "s1"))
    );
    assert!(
        !counsel
            .as_ref()
            .is_some_and(|detail| detail_matches(detail, "s2"))
    );
    let request = run(mock.get_share("s2")).expect("request read");
    assert_eq!(
        request.as_ref().map(|detail| detail.kind.as_str()),
        Some("request")
    );
    assert_eq!(run(mock.get_share("gone")).expect("missing read"), None);
    let items = quick_items("acme", &shares);
    assert_eq!(items[0].id, "share:s1");
    assert_eq!(items[0].href, "/legal-portal/acme?share=s1");
    assert_eq!(items[0].description, "Version 2");
}

#[test]
fn mock_snapshot_without_selection_has_no_detail() {
    let mock = Mock::sample();
    let snap = run(mock.snapshot(None)).expect("snapshot");
    assert_eq!(snap.shares.len(), 2);
    assert_eq!(snap.detail, None);
    let picked = run(mock.snapshot(Some("s1"))).expect("picked snapshot");
    assert_eq!(
        picked
            .detail
            .as_ref()
            .map(|detail| detail.share_id.as_str()),
        Some("s1")
    );
}

#[test]
fn mock_errors_keep_distinct_screen_lines() {
    assert_eq!(
        error_line(&LegalPortalError::NotFound),
        "That shared document was not found."
    );
    assert_eq!(
        error_line(&LegalPortalError::Forbidden("No access.".to_owned())),
        "No access."
    );
    assert!(retryable(&LegalPortalError::Unavailable("down".to_owned())));
    assert!(retryable(&LegalPortalError::Unauthorized));
    assert!(!retryable(&LegalPortalError::Forbidden(
        "No access.".to_owned()
    )));
    assert!(!retryable(&LegalPortalError::NotFound));
    let mock = Mock {
        shares: Vec::new(),
        details: Vec::new(),
        fail: Some(LegalPortalError::Forbidden("No access.".to_owned())),
    };
    assert_eq!(
        run(mock.get_share("s1")),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
}

#[test]
fn expiry_text_formats_utc_dates() {
    assert_eq!(expiry_text(0), "1970-01-01");
    assert_eq!(expiry_text(1_700_000_000_000), "2023-11-14");
    assert_eq!(expiry_text(1_800_000_000_000), "2027-01-15");
    assert_eq!(expiry_text(951_782_400_000), "2000-02-29");
    assert_eq!(expiry_text(-1), "unknown");
}

#[test]
fn pinned_first_orders_rail_and_keeps_the_rest() {
    let shares = vec![sample_share("s1"), sample_share("s2"), sample_share("s3")];
    let none = PortalPreference {
        pinned_ids: None,
        version: 1,
    };
    let plain: Vec<String> = pinned_first(&shares, &none)
        .iter()
        .map(|share| share.id.clone())
        .collect();
    assert_eq!(plain, vec!["s1", "s2", "s3"]);
    let pinned = PortalPreference {
        pinned_ids: Some(vec![
            "share:s3".to_owned(),
            "share:gone".to_owned(),
            "share:s1".to_owned(),
        ]),
        version: 2,
    };
    let ordered: Vec<String> = pinned_first(&shares, &pinned)
        .iter()
        .map(|share| share.id.clone())
        .collect();
    assert_eq!(ordered, vec!["s3", "s1", "s2"]);
    let items = quick_items("acme", &pinned_first(&shares, &pinned));
    assert_eq!(items[0].id, "share:s3");
    assert_eq!(items[0].href, "/legal-portal/acme?share=s3");
}

#[derive(Clone)]
struct Map {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    by: Arc<HashMap<String, (u16, String)>>,
    down: Arc<Option<String>>,
    posts: Arc<Mutex<Vec<(String, Vec<(String, String)>, Vec<u8>)>>>,
    post_by: Arc<HashMap<String, (u16, String)>>,
    fail_first_post: Arc<Mutex<bool>>,
    upload_mode: Arc<Mutex<u8>>,
    scripted: Arc<Mutex<Vec<(u16, String)>>>,
}

impl Map {
    fn blank() -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(HashMap::new()),
            down: Arc::new(None),
            posts: Arc::new(Mutex::new(Vec::new())),
            post_by: Arc::new(HashMap::new()),
            fail_first_post: Arc::new(Mutex::new(false)),
            upload_mode: Arc::new(Mutex::new(0)),
            scripted: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn new(pairs: &[(&str, u16, &str)]) -> Self {
        let mut map = Self::blank();
        map.by = Arc::new(
            pairs
                .iter()
                .map(|(url, status, body)| ((*url).to_owned(), (*status, (*body).to_owned())))
                .collect(),
        );
        map
    }

    fn posting(pairs: &[(&str, u16, &str)], fail_first: bool) -> Self {
        let mut map = Self::blank();
        map.post_by = Arc::new(
            pairs
                .iter()
                .map(|(url, status, body)| ((*url).to_owned(), (*status, (*body).to_owned())))
                .collect(),
        );
        *map.fail_first_post.lock().expect("post flag lock") = fail_first;
        map
    }

    fn scripted(replies: &[(u16, &str)], fail_first: bool) -> Self {
        let mut map = Self::blank();
        map.scripted = Arc::new(Mutex::new(
            replies
                .iter()
                .map(|(status, body)| (*status, (*body).to_owned()))
                .collect(),
        ));
        *map.fail_first_post.lock().expect("post flag lock") = fail_first;
        map
    }

    fn failing(message: &str) -> Self {
        let mut map = Self::blank();
        map.down = Arc::new(Some(message.to_owned()));
        map
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn urls(&self) -> Vec<String> {
        self.calls().into_iter().map(|(_, url, _)| url).collect()
    }

    fn post_calls(&self) -> Vec<(String, Vec<(String, String)>, Vec<u8>)> {
        self.posts.lock().expect("posts lock").clone()
    }

    fn reply_for_post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        self.posts
            .lock()
            .expect("posts lock")
            .push((url.to_owned(), headers.to_vec(), body.to_vec()));
        if let Some(message) = self.down.as_ref() {
            return Err(message.clone());
        }
        {
            let mut flag = self.fail_first_post.lock().expect("post flag lock");
            if *flag {
                *flag = false;
                return Err("connection refused".to_owned());
            }
        }
        {
            let mut queue = self.scripted.lock().expect("scripted lock");
            if !queue.is_empty() {
                let (status, reply_body) = queue.remove(0);
                return Ok(TransportResponse { status, body: reply_body });
            }
        }
        if let Some((status, reply_body)) = self.post_by.get(url) {
            return Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            });
        }
        if url.ends_with("/upload") {
            let header = |name: &str| {
                headers
                    .iter()
                    .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default()
            };
            let key = header("idempotency-key");
            let mode = *self.upload_mode.lock().expect("upload mode lock");
            let reply_body = match mode {
                1 | 2 => {
                    let share = url
                        .rsplit('/')
                        .nth(1)
                        .unwrap_or_default()
                        .to_owned();
                    let fingerprint = if mode == 1 {
                        upload_request_fingerprint(
                            &share,
                            &header("x-file-name"),
                            &header("content-type"),
                            body.len(),
                            &sha256_hex(body),
                        )
                    } else {
                        "0".repeat(64)
                    };
                    format!(
                        r#"{{"data":{{"uploadOutcome":{{"id":"{key}","outcome":"not-applied","requestFingerprint":"{fingerprint}"}}}}}}"#
                    )
                }
                _ => format!(r#"{{"data":{{"id":"{key}"}}}}"#),
            };
            return Ok(TransportResponse {
                status: 200,
                body: reply_body,
            });
        }
        Ok(TransportResponse {
            status: 404,
            body: r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
        })
    }
}

impl Transport for Map {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        if let Some(message) = self.down.as_ref() {
            return Err(message.clone());
        }
        match self.by.get(url) {
            Some((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            None => Ok(TransportResponse {
                status: 404,
                body: r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
            }),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.reply_for_post(url, headers, body.as_bytes())
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.reply_for_post(url, headers, body.as_bytes())
    }
}

impl UploadTransport for Map {
    fn post_bytes(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Result<TransportResponse, String> {
        self.reply_for_post(url, headers, body)
    }
}

fn ctx() -> Context {
    Context::new(
        "company-1",
        "assign-1",
        7,
        3,
        Some("main".to_owned()),
        Some("legal".to_owned()),
    )
    .expect("test context")
}

fn http_map(map: Map) -> HttpLegalPortalPort<Map> {
    HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        map,
    )
    .with_context(ctx())
}

const BASE: &str = "http://127.0.0.1:4100/api/legal-portal/acme";
const SHARE_ROW: &str = r#"{"id":"s1","document_id":"d1","expires_at":1800000000000,"user_id":null,"name":"NDA draft","version":2,"checksum":"sum1"}"#;
const DOC_ROW: &str = r#"{"id":"d1","name":"NDA draft","body":"Body text","version":2,"checksum":"sum1","media_type":"application/pdf"}"#;
const DETAIL_T: &str = r#"{"data":{"shareId":"%id%","kind":"%kind%","doc":%doc%,"comments":[{"body":"Please review","created_at":1700000000000,"created_by":"u9"}],"envelopes":[{"id":"e1","state":"sent","consent":"I agree","expires_at":1800000000000,"signer_state":"pending","viewed_at":null}],"billing":%billing%}}"#;

fn detail_body(id: &str, kind: &str) -> String {
    let billing = if kind == "counsel" {
        r#"[{"id":"b1","title":"Review","state":"draft","data":{"minutes":"30","amount":"500","secret":"x"},"version":1}]"#
    } else {
        "[]"
    };
    DETAIL_T
        .replace("%id%", id)
        .replace("%kind%", kind)
        .replace("%doc%", DOC_ROW)
        .replace("%billing%", billing)
}

fn list_body() -> String {
    format!(r#"{{"data":[{SHARE_ROW}]}}"#)
}

#[test]
fn http_list_hits_only_the_list_route() {
    let url = BASE.to_owned();
    let map = Map::new(&[(&url, 200, &list_body())]);
    let port = http_map(map.clone());
    let shares = run(port.list_shares()).expect("share list");
    assert_eq!(shares.len(), 1);
    assert_eq!(shares[0].id, "s1");
    assert_eq!(shares[0].name, "NDA draft");
    assert_eq!(shares[0].user_id, None);
    assert_eq!(map.urls(), vec![BASE.to_owned()]);
    let headers = &map.calls()[0].2;
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "x-erpx-context-company" && value == "company-1")
    );
    assert!(
        headers
            .iter()
            .any(|(name, value)| name == "host" && value == "acme.jesadakorn.com")
    );
}

#[test]
fn http_context_user_stamp_reaches_list_get_and_save_post_once() {
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
    ];
    let user_values = |headers: &[(String, String)]| -> Vec<String> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.clone())
            .collect()
    };
    let list_url = BASE.to_owned();
    let list_body_text = list_body();
    let list_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let list_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        list_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(list_port.list_shares()).expect("share list");
    let get_headers = &list_map.calls()[0].2;
    assert_eq!(user_values(get_headers), vec!["u-1".to_owned()]);
    assert_eq!(
        header_value(get_headers, "x-erpx-context-company"),
        Some("company-1")
    );

    let save_url = format!("{BASE}/quick-access");
    let save_map = Map::posting(
        &[(
            &save_url,
            200,
            r#"{"data":{"pinnedIds":["share:s2"],"version":5}}"#,
        )],
        false,
    );
    let save_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        save_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(save_port.save_preferences(&pin_input(Some(vec!["share:s2".to_owned()]), 4)))
        .expect("save preferences");
    let post_headers = &save_map.post_calls()[0].1;
    assert_eq!(user_values(post_headers), vec!["u-1".to_owned()]);
    assert_eq!(
        header_value(post_headers, "x-erpx-context-company"),
        Some("company-1")
    );

    let empty_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let empty_port =
        HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", stale, empty_map.clone())
            .with_context(ctx())
            .with_context_user("");
    run(empty_port.list_shares()).expect("share list");
    let empty_headers = &empty_map.calls()[0].2;
    assert!(user_values(empty_headers).is_empty());
}

#[test]
fn http_mixed_case_stale_context_user_is_dropped_without_valid_replacement() {
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("X-Erpx-Context-User".to_owned(), "stale-user".to_owned()),
    ];
    let user_values = |headers: &[(String, String)]| -> Vec<String> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.clone())
            .collect()
    };
    let list_url = BASE.to_owned();
    let list_body_text = list_body();

    let missing_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let missing_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        missing_map.clone(),
    )
    .with_context(ctx());
    run(missing_port.list_shares()).expect("share list");
    assert!(user_values(&missing_map.calls()[0].2).is_empty());

    let empty_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let empty_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        empty_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(empty_port.list_shares()).expect("share list");
    assert!(user_values(&empty_map.calls()[0].2).is_empty());

    let malformed_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let malformed_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        malformed_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("bad\nuser");
    run(malformed_port.list_shares()).expect("share list");
    assert!(user_values(&malformed_map.calls()[0].2).is_empty());

    let save_url = format!("{BASE}/quick-access");
    let save_map = Map::posting(
        &[(
            &save_url,
            200,
            r#"{"data":{"pinnedIds":["share:s2"],"version":5}}"#,
        )],
        false,
    );
    let save_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale.clone(),
        save_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("bad\nuser");
    run(save_port.save_preferences(&pin_input(Some(vec!["share:s2".to_owned()]), 4)))
        .expect("save preferences");
    assert!(user_values(&save_map.post_calls()[0].1).is_empty());

    let valid_map = Map::new(&[(&list_url, 200, &list_body_text)]);
    let valid_port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        stale,
        valid_map.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(valid_port.list_shares()).expect("share list");
    assert_eq!(
        user_values(&valid_map.calls()[0].2),
        vec!["u-1".to_owned()]
    );
}

#[test]
fn http_sequential_user_switch_clears_prior_actor() {
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
    ];
    let user_values = |headers: &[(String, String)]| -> Vec<String> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.clone())
            .collect()
    };
    let list_url = BASE.to_owned();
    let list_text = list_body();
    let map = Map::new(&[(&list_url, 200, &list_text)]);
    let actor_a =
        HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", stale, map.clone())
            .with_context(ctx())
            .with_context_user("u-a");
    run(actor_a.list_shares()).expect("actor a list");
    let actor_b = actor_a.with_context_user("bad\nuser");
    run(actor_b.list_shares()).expect("actor b list");
    let actor_c = actor_b.with_context_user("u-c");
    run(actor_c.list_shares()).expect("actor c list");
    let calls = map.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|(_, url, _)| url == &list_url));
    assert_eq!(user_values(&calls[0].2), vec!["u-a".to_owned()]);
    assert!(user_values(&calls[1].2).is_empty());
    assert_eq!(
        header_value(&calls[1].2, "x-erpx-context-company"),
        Some("company-1")
    );
    assert_eq!(user_values(&calls[2].2), vec!["u-c".to_owned()]);
    assert!(map.post_calls().is_empty());
}

#[test]
fn http_window_switch_rebinds_company_branch_department_and_invalid_sends_nothing() {
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        (
            "x-erpx-context-company".to_owned(),
            "stale-company".to_owned(),
        ),
        (
            "x-erpx-context-assignment".to_owned(),
            "stale-assignment".to_owned(),
        ),
        (
            "x-erpx-workspace-branch".to_owned(),
            "stale-branch".to_owned(),
        ),
        (
            "x-erpx-workspace-department".to_owned(),
            "stale-department".to_owned(),
        ),
        ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
    ];
    let stamped = |headers: &[(String, String)], name: &str| -> Vec<String> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    };
    let north_base = "http://127.0.0.1:4100/api/legal-portal/northstar";
    let north_list = north_base.to_owned();
    let north_detail = format!("{north_base}/s1");
    let list_text = list_body();
    let map = Map::new(&[
        (BASE, 200, list_text.as_str()),
        (north_list.as_str(), 200, list_text.as_str()),
        (
            north_detail.as_str(),
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
        ),
    ]);
    let win_a =
        HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", stale.clone(), map.clone())
            .with_context(
                Context::new(
                    "company-1",
                    "assign-1",
                    7,
                    3,
                    Some("main".to_owned()),
                    Some("legal".to_owned()),
                )
                .expect("window a context"),
            )
            .with_context_user("u-a");
    let win_b = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        stale.clone(),
        map.clone(),
    )
    .with_context(
        Context::new(
            "company-2",
            "assign-2",
            8,
            4,
            None,
            Some("counsel".to_owned()),
        )
        .expect("window b context"),
    )
    .with_context_user("u-b");
    let invalid = HttpLegalPortalPort::new("http://127.0.0.1:4100", "", stale, map.clone())
        .with_context(ctx());
    assert_eq!(run(win_a.list_shares()).expect("window a list").len(), 1);
    assert_eq!(run(win_b.list_shares()).expect("window b list").len(), 1);
    assert_eq!(
        run(win_b.get_share("s1")),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
    assert!(matches!(
        run(invalid.list_shares()),
        Err(LegalPortalError::Invalid(_))
    ));
    let calls = map.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].1, BASE);
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-company"),
        vec!["company-1".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-assignment"),
        vec!["assign-1".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-revision"),
        vec!["7".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-assignment-version"),
        vec!["3".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-workspace-branch"),
        vec!["main".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-workspace-department"),
        vec!["legal".to_owned()]
    );
    assert_eq!(
        stamped(&calls[0].2, "x-erpx-context-user"),
        vec!["u-a".to_owned()]
    );
    assert_eq!(calls[1].1, north_list);
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-context-company"),
        vec!["company-2".to_owned()]
    );
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-context-assignment"),
        vec!["assign-2".to_owned()]
    );
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-context-revision"),
        vec!["8".to_owned()]
    );
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-context-assignment-version"),
        vec!["4".to_owned()]
    );
    assert!(stamped(&calls[1].2, "x-erpx-workspace-branch").is_empty());
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-workspace-department"),
        vec!["counsel".to_owned()]
    );
    assert_eq!(
        stamped(&calls[1].2, "x-erpx-context-user"),
        vec!["u-b".to_owned()]
    );
    assert_eq!(calls[2].1, north_detail);
    assert_eq!(
        stamped(&calls[2].2, "x-erpx-context-company"),
        vec!["company-2".to_owned()]
    );
    assert_eq!(
        stamped(&calls[2].2, "x-erpx-workspace-department"),
        vec!["counsel".to_owned()]
    );
    assert_eq!(
        stamped(&calls[2].2, "x-erpx-context-user"),
        vec!["u-b".to_owned()]
    );
    assert!(map.post_calls().is_empty());
}

#[test]
fn http_detail_uses_by_id_route_and_never_the_list() {
    let url = format!("{BASE}/s1");
    let body = detail_body("s1", "counsel");
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    let found = run(port.get_share("s1")).expect("detail read");
    let detail = found.expect("present detail");
    assert_eq!(detail.kind, "counsel");
    assert_eq!(detail.doc.name, "NDA draft");
    assert_eq!(detail.doc.body, "Body text");
    assert_eq!(detail.comments.len(), 1);
    assert_eq!(detail.comments[0].body, "Please review");
    assert_eq!(detail.envelopes.len(), 1);
    assert_eq!(detail.envelopes[0].signer_state, "pending");
    assert_eq!(detail.billing.len(), 1);
    assert_eq!(detail.billing[0].minutes, "30");
    assert_eq!(detail.billing[0].amount, "500");
    assert!(!detail.signing_enabled);
    assert_eq!(detail.purchase, None);
    assert_eq!(map.urls(), vec![url]);
}

#[test]
fn http_detail_for_non_counsel_has_no_billing() {
    let url = format!("{BASE}/s9");
    let body = detail_body("s9", "request");
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    let detail = run(port.get_share("s9"))
        .expect("detail read")
        .expect("present");
    assert_eq!(detail.kind, "request");
    assert!(detail.billing.is_empty());
    assert_eq!(map.urls(), vec![url]);
}

#[test]
fn http_detail_escapes_share_id_in_path() {
    let url = format!("{BASE}/a%20b%2Bc");
    let body = detail_body("a b+c", "matter");
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    let detail = run(port.get_share("a b+c"))
        .expect("detail read")
        .expect("present");
    assert_eq!(detail.share_id, "a b+c");
    assert_eq!(map.urls(), vec![url]);
}

#[test]
fn http_detail_not_found_codes_return_none() {
    for code in ["LEGAL_SHARE_UNAVAILABLE", "NOT_FOUND"] {
        let url = format!("{BASE}/gone");
        let body = format!(
            r#"{{"error":{{"code":"{code}","message":"This share expired or is unavailable."}}}}"#
        );
        let map = Map::new(&[(&url, 404, &body)]);
        let port = http_map(map.clone());
        assert_eq!(run(port.get_share("gone")), Ok(None), "{code}");
        assert_eq!(map.urls(), vec![url]);
    }
    let url = format!("{BASE}/gone");
    let map = Map::new(&[(
        &url,
        404,
        r#"{"error":{"code":"ROUTE_MISSING","message":"No route."}}"#,
    )]);
    let port = http_map(map);
    assert_eq!(run(port.get_share("gone")), Err(LegalPortalError::NotFound));
}

#[test]
fn http_detail_denied_conflict_and_transport_stay_errors() {
    let url = format!("{BASE}/s1");
    let denied = Map::new(&[(
        &url,
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    )]);
    assert_eq!(
        run(http_map(denied).get_share("s1")),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
    let unauthenticated = Map::new(&[(
        &url,
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
    )]);
    assert_eq!(
        run(http_map(unauthenticated).get_share("s1")),
        Err(LegalPortalError::Unauthorized)
    );
    let frozen = Map::new(&[(
        &url,
        409,
        r#"{"error":{"code":"LEGAL_RETENTION_FROZEN","message":"Document retention is in progress."}}"#,
    )]);
    assert_eq!(
        run(http_map(frozen).get_share("s1")),
        Err(LegalPortalError::Conflict(
            "Document retention is in progress.".to_owned()
        ))
    );
    let down = Map::failing("connection refused");
    assert_eq!(
        run(http_map(down.clone()).get_share("s1")),
        Err(LegalPortalError::Unavailable(
            "connection refused".to_owned()
        ))
    );
    assert_eq!(down.urls(), vec![url]);
}

#[test]
fn http_detail_rejects_mismatched_and_malformed_replies() {
    let url = format!("{BASE}/s1");
    let other = detail_body("s2", "request");
    let map = Map::new(&[(&url, 200, &other)]);
    assert_eq!(
        run(http_map(map).get_share("s1")),
        Err(LegalPortalError::Unavailable(
            "share id mismatch in Legal portal response".to_owned()
        ))
    );
    let no_doc = detail_body("s1", "request").replace(DOC_ROW, "null");
    let map = Map::new(&[(&url, 200, &no_doc)]);
    assert_eq!(
        run(http_map(map).get_share("s1")),
        Err(LegalPortalError::Unavailable(
            "shared document unavailable in Legal portal response".to_owned()
        ))
    );
    let signing = detail_body("s1", "request").replace(
        r#""shareId":"s1""#,
        r#""shareId":"s1","signingEnabled":true"#,
    );
    let map = Map::new(&[(&url, 200, &signing)]);
    let enabled = run(http_map(map).get_share("s1")).expect("signing detail");
    assert!(
        enabled
            .as_ref()
            .is_some_and(|detail| detail.signing_enabled)
    );
    let bad_signing = detail_body("s1", "request").replace(
        r#""shareId":"s1""#,
        r#""shareId":"s1","signingEnabled":"yes""#,
    );
    let map = Map::new(&[(&url, 200, &bad_signing)]);
    assert!(matches!(
        run(http_map(map).get_share("s1")),
        Err(LegalPortalError::Unavailable(_))
    ));
    let extra = detail_body("s1", "request")
        .replace(r#""shareId":"s1""#, r#""shareId":"s1","internal":"x""#);
    let map = Map::new(&[(&url, 200, &extra)]);
    assert!(matches!(
        run(http_map(map).get_share("s1")),
        Err(LegalPortalError::Unavailable(_))
    ));
}

#[test]
fn http_invalid_ids_and_slugs_never_reach_transport() {
    let map = Map::new(&[]);
    let port = http_map(map.clone());
    for id in [
        "",
        "a/b",
        "quick-access",
        "presentation-snapshot",
        "continue",
    ] {
        assert_eq!(
            run(port.get_share(id)),
            Err(LegalPortalError::Invalid(if id.is_empty() {
                "record id is required".to_owned()
            } else {
                "choose a current Legal portal share".to_owned()
            })),
            "{id:?}"
        );
    }
    assert_eq!(
        run(port.get_share(&"x".repeat(201))),
        Err(LegalPortalError::Invalid(
            "choose a current Legal portal share".to_owned()
        ))
    );
    assert!(map.calls().is_empty());
    let bad_slug = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "Bad Slug",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        Map::new(&[]),
    );
    assert_eq!(
        run(bad_slug.list_shares()),
        Err(LegalPortalError::Invalid(
            "choose a current Legal portal".to_owned()
        ))
    );
}

#[test]
fn http_list_rejects_malformed_rows() {
    let url = BASE.to_owned();
    let extra = r#"{"data":[{"id":"s1","document_id":"d1","expires_at":1800000000000,"user_id":null,"name":"NDA draft","version":2,"checksum":"sum1","secret":"x"}]}"#;
    let map = Map::new(&[(&url, 200, extra)]);
    assert!(matches!(
        run(http_map(map).list_shares()),
        Err(LegalPortalError::Unavailable(_))
    ));
    let many = format!(r#"{{"data":[{}]}}"#, vec![SHARE_ROW; 101].join(","));
    let map = Map::new(&[(&url, 200, &many)]);
    assert!(matches!(
        run(http_map(map).list_shares()),
        Err(LegalPortalError::Unavailable(_))
    ));
    let denied = Map::new(&[(
        &url,
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    )]);
    assert_eq!(
        run(http_map(denied).list_shares()),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
}

fn snapshot_body(selected: Option<&str>) -> String {
    let scope = "a".repeat(64);
    match selected {
        Some(id) => {
            let detail = detail_body(id, "counsel").replace(
                r#""shareId":"#,
                r#""purchase":{"settleExisting":true,"history":false,"revision":"rev-1"},"signingEnabled":false,"shareId":"#,
            );
            let inner = detail
                .strip_prefix(r#"{"data":"#)
                .and_then(|text| text.strip_suffix("}"))
                .expect("detail envelope");
            format!(
                r#"{{"data":{{"initial":[{SHARE_ROW}],"initialDetail":{inner},"preferences":{{"pinnedIds":["share:s1"],"version":3}},"commandScope":"{scope}"}}}}"#
            )
        }
        None => format!(
            r#"{{"data":{{"initial":[{SHARE_ROW}],"preferences":{{"pinnedIds":null,"version":1}},"commandScope":"{scope}"}}}}"#
        ),
    }
}

#[test]
fn http_snapshot_without_selection_hits_only_snapshot_route() {
    let url = format!("{BASE}/presentation-snapshot");
    let body = snapshot_body(None);
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    let snap = run(port.snapshot(None)).expect("snapshot");
    assert_eq!(snap.shares.len(), 1);
    assert_eq!(snap.detail, None);
    assert_eq!(snap.preferences.pinned_ids, None);
    assert_eq!(snap.preferences.version, 1);
    assert_eq!(snap.command_scope, "a".repeat(64));
    assert_eq!(map.urls(), vec![url]);
}

#[test]
fn http_snapshot_with_selection_reads_server_detail_by_id() {
    let url = format!("{BASE}/presentation-snapshot?share=s1");
    let body = snapshot_body(Some("s1"));
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    let snap = run(port.snapshot(Some("s1"))).expect("snapshot");
    let detail = snap.detail.expect("selected detail");
    assert_eq!(detail.share_id, "s1");
    assert_eq!(detail.kind, "counsel");
    assert!(!detail.signing_enabled);
    assert_eq!(
        detail.purchase,
        Some(erpx_legal_portal_product_ui::port::PortalPurchase {
            settle_existing: true,
            history: false,
            revision: "rev-1".to_owned(),
        })
    );
    assert_eq!(snap.preferences.version, 3);
    assert_eq!(map.urls(), vec![url]);
}

#[test]
fn mock_snapshot_detail_carries_purchase_denial_to_screen_gates() {
    let mut frozen = sample_detail("s1", "counsel");
    frozen.purchase = Some(erpx_legal_portal_product_ui::port::PortalPurchase {
        settle_existing: false,
        history: false,
        revision: "rev-1".to_owned(),
    });
    let mock = Mock {
        shares: vec![sample_share("s1")],
        details: vec![frozen],
        fail: None,
    };
    let snap = run(mock.snapshot(Some("s1"))).expect("snapshot");
    let detail = snap.detail.expect("selected detail");
    assert!(!can_submit(&detail.purchase));
    assert!(!can_recover(&detail.purchase));
    let plain = run(mock.snapshot(None)).expect("snapshot");
    assert!(plain.detail.is_none());
}

#[test]
fn http_snapshot_rejects_detail_without_selection_and_bad_scope() {
    let url = format!("{BASE}/presentation-snapshot");
    let body = snapshot_body(Some("s1"));
    let map = Map::new(&[(&url, 200, &body)]);
    assert!(matches!(
        run(http_map(map).snapshot(None)),
        Err(LegalPortalError::Unavailable(_))
    ));
    let bad_scope = snapshot_body(None).replace(&"a".repeat(64), "not-hex");
    let map = Map::new(&[(&url, 200, &bad_scope)]);
    assert!(matches!(
        run(http_map(map).snapshot(None)),
        Err(LegalPortalError::Unavailable(_))
    ));
    let picked_url = format!("{BASE}/presentation-snapshot?share=s1");
    let wrong = snapshot_body(Some("s2"));
    let map = Map::new(&[(&picked_url, 200, &wrong)]);
    assert_eq!(
        run(http_map(map).snapshot(Some("s1"))),
        Err(LegalPortalError::Unavailable(
            "share id mismatch in Legal portal response".to_owned()
        ))
    );
}

#[test]
fn http_snapshot_rejects_signing_enabled_detail_on_scoped_request() {
    let url = format!("{BASE}/presentation-snapshot?share=s1");
    let body = snapshot_body(Some("s1"))
        .replace("\"signingEnabled\":false", "\"signingEnabled\":true");
    let map = Map::new(&[(&url, 200, &body)]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.snapshot(Some("s1"))),
        Err(LegalPortalError::Unavailable(
            "malformed row in Legal portal response".to_owned()
        ))
    );
    assert_eq!(map.urls(), vec![url]);
    let calls = map.calls();
    assert_eq!(
        header_value(&calls[0].2, "x-erpx-context-company"),
        Some("company-1")
    );
}

#[test]
fn http_preferences_hit_quick_access_route() {
    let url = format!("{BASE}/quick-access");
    let body = r#"{"data":{"pinnedIds":["share:s1","share:s2"],"version":4}}"#;
    let map = Map::new(&[(&url, 200, body)]);
    let port = http_map(map.clone());
    let pref = run(port.preferences()).expect("preferences");
    assert_eq!(
        pref.pinned_ids,
        Some(vec!["share:s1".to_owned(), "share:s2".to_owned()])
    );
    assert_eq!(pref.version, 4);
    assert_eq!(map.urls(), vec![url.clone()]);
    let dup = r#"{"data":{"pinnedIds":["share:s1","share:s1"],"version":4}}"#;
    let map = Map::new(&[(&url, 200, dup)]);
    assert!(matches!(
        run(http_map(map).preferences()),
        Err(LegalPortalError::Unavailable(_))
    ));
    let denied = Map::new(&[(
        &url,
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    )]);
    assert_eq!(
        run(http_map(denied).preferences()),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
}

#[test]
fn http_continue_target_reads_server_recheck() {
    let url = format!("{BASE}/continue?share=s1");
    let body = r#"{"data":{"target":"/legal-portal/acme?share=s1"}}"#;
    let map = Map::new(&[(&url, 200, body)]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.continue_target("s1")),
        Ok("/legal-portal/acme?share=s1".to_owned())
    );
    assert_eq!(map.urls(), vec![url.clone()]);
    let missing = Map::new(&[(
        &url,
        404,
        r#"{"error":{"code":"LEGAL_SHARE_UNAVAILABLE","message":"This share expired or is unavailable."}}"#,
    )]);
    assert_eq!(
        run(http_map(missing).continue_target("s1")),
        Err(LegalPortalError::NotFound)
    );
    let invalid = Map::new(&[(
        &url,
        422,
        r#"{"error":{"code":"INVALID_INVITATION_RETURN","message":"Invalid invitation return."}}"#,
    )]);
    assert_eq!(
        run(http_map(invalid).continue_target("s1")),
        Err(LegalPortalError::Invalid(
            "Invalid invitation return.".to_owned()
        ))
    );
    let evil = Map::new(&[(
        &url,
        200,
        r#"{"data":{"target":"https://example.test/legal-portal/acme?share=s1"}}"#,
    )]);
    assert!(matches!(
        run(http_map(evil).continue_target("s1")),
        Err(LegalPortalError::Unavailable(_))
    ));
    for target in [
        "/legal-portal/other?share=s1",
        "/legal-portal/acme/../other?share=s1",
        "/legal-portal/acme?share=../s1",
        "/legal-portal/acme//x?share=s1",
    ] {
        let body = format!(r#"{{"data":{{"target":"{target}"}}}}"#);
        let map = Map::new(&[(&url, 200, &body)]);
        assert!(
            matches!(
                run(http_map(map).continue_target("s1")),
                Err(LegalPortalError::Unavailable(_))
            ),
            "{target}"
        );
    }
    let empty_map = Map::new(&[]);
    let port = http_map(empty_map.clone());
    assert_eq!(
        run(port.continue_target("")),
        Err(LegalPortalError::Invalid(
            "record id is required".to_owned()
        ))
    );
    assert!(empty_map.calls().is_empty());
}

#[test]
fn continue_ready_gates_the_screen_before_any_call() {
    assert!(continue_ready("s1"));
    assert!(continue_ready(&"x".repeat(200)));
    assert!(!continue_ready(""));
    assert!(!continue_ready("a/b"));
    assert!(!continue_ready("a\u{0007}b"));
    assert!(!continue_ready(&"x".repeat(201)));
    let mock = Mock::sample();
    assert_eq!(
        run(mock.continue_target("s1")),
        Ok("/legal-portal/acme?share=s1".to_owned())
    );
}

#[test]
fn http_detail_accepts_valid_purchase_and_rejects_extra_keys() {
    let url = format!("{BASE}/s1");
    let body = detail_body("s1", "request").replace(
        r#""shareId":"s1""#,
        r#""shareId":"s1","purchase":{"settleExisting":false,"history":true,"revision":"rev-9"}"#,
    );
    let map = Map::new(&[(&url, 200, &body)]);
    let detail = run(http_map(map).get_share("s1"))
        .expect("detail read")
        .expect("present");
    assert_eq!(
        detail.purchase.as_ref().map(|buy| buy.revision.as_str()),
        Some("rev-9")
    );
    assert_eq!(
        detail.purchase.as_ref().map(|buy| buy.settle_existing),
        Some(false)
    );
    let bad = detail_body("s1", "request").replace(
        r#""shareId":"s1""#,
        r#""shareId":"s1","purchase":{"settleExisting":false,"history":true,"revision":"rev-9","extra":1}"#,
    );
    let map = Map::new(&[(&url, 200, &bad)]);
    assert!(matches!(
        run(http_map(map).get_share("s1")),
        Err(LegalPortalError::Unavailable(_))
    ));
}

fn cmd_source() -> CommandSource {
    CommandSource {
        share_id: "s1".to_owned(),
        version: 2,
        checksum: "sum1".to_owned(),
    }
}

fn cmd_scope() -> String {
    "a".repeat(64)
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn pdf_file(name: &str, marker: &str) -> UploadFile {
    UploadFile {
        name: name.to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: Arc::new(format!("%PDF-1.7 {marker}").into_bytes()),
    }
}

#[test]
fn http_accept_posts_exact_body_uuid_key_and_clears() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], false);
    let port = http_map(map.clone());
    let ack = run(port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept()))
        .expect("accept command");
    assert_eq!(ack.id, "s1");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, BASE);
    assert_eq!(
        String::from_utf8_lossy(&posts[0].2),
        r#"{"action":"accept","shareId":"s1"}"#
    );
    let key = header_value(&posts[0].1, "idempotency-key").expect("key header");
    assert!(valid_uuid(key), "{key}");
    assert_eq!(
        header_value(&posts[0].1, "content-type"),
        Some("application/json")
    );
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn http_comment_sign_decline_and_view_validation_never_reach_transport() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], false);
    let port = http_map(map.clone());
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::comment("  ".to_owned())
            )
        ),
        Err(LegalPortalError::Invalid("Enter a comment.".into()))
    );
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::comment("x".repeat(20_001))
            )
        ),
        Err(LegalPortalError::Invalid("Invalid portal command.".into()))
    );
    for bad in [
        PortalCommandInput::sign(String::new(), "I agree".to_owned()),
        PortalCommandInput::sign("e1".to_owned(), String::new()),
        PortalCommandInput::sign("e1".to_owned(), "x".repeat(20_001)),
        PortalCommandInput::decline(String::new()),
        PortalCommandInput::decline("a/b".to_owned()),
    ] {
        assert_eq!(
            run(port.command(&cmd_source(), &cmd_scope(), &bad)),
            Err(LegalPortalError::Invalid(
                "Signing through ERPX is unavailable in this release. Import the signed original for independent review."
                    .into()
            ))
        );
    }
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::view(String::new())
            )
        ),
        Err(LegalPortalError::Invalid("Invalid portal command.".into()))
    );
    assert!(map.post_calls().is_empty());
}

#[test]
fn http_sign_is_refused_before_transport_without_retry() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], false);
    let port = http_map(map.clone());
    let sign = PortalCommandInput::sign("e1".to_owned(), "I agree".to_owned());
    let refused = LegalPortalError::Invalid(
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review."
            .into(),
    );
    let err = run(port.command(&cmd_source(), &cmd_scope(), &sign)).expect_err("sign refused");
    assert_eq!(err, refused);
    assert!(!retryable(&err));
    assert!(map.post_calls().is_empty());
    assert_eq!(port.pending(&cmd_scope()), None);
    let again =
        run(port.command(&cmd_source(), &cmd_scope(), &sign)).expect_err("sign refused again");
    assert_eq!(again, refused);
    assert!(!retryable(&again));
    assert!(map.post_calls().is_empty());
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn http_decline_is_refused_before_transport_without_retry() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], false);
    let port = http_map(map.clone());
    let decline = PortalCommandInput::decline("e1".to_owned());
    let refused = LegalPortalError::Invalid(
        "Signing through ERPX is unavailable in this release. Import the signed original for independent review."
            .into(),
    );
    let err =
        run(port.command(&cmd_source(), &cmd_scope(), &decline)).expect_err("decline refused");
    assert_eq!(err, refused);
    assert!(!retryable(&err));
    assert!(map.post_calls().is_empty());
    assert_eq!(port.pending(&cmd_scope()), None);
    let again = run(port.command(&cmd_source(), &cmd_scope(), &decline))
        .expect_err("decline refused again");
    assert_eq!(again, refused);
    assert!(!retryable(&again));
    assert!(map.post_calls().is_empty());
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn sign_and_decline_gates_follow_signing_state() {
    let mut detail = sample_detail("s1", "request");
    let sent = detail.envelopes[0].clone();
    assert!(!can_sign(&detail, &sent));
    assert!(!can_decline(&detail, &sent));
    detail.signing_enabled = true;
    assert!(!can_sign(&detail, &sent));
    assert!(!can_decline(&detail, &sent));
    let mut no_consent = sent.clone();
    no_consent.consent = String::new();
    assert!(!can_sign(&detail, &no_consent));
    assert!(!can_decline(&detail, &no_consent));
    let mut viewed = sent.clone();
    viewed.signer_state = "viewed".to_owned();
    assert!(!can_sign(&detail, &viewed));
    assert!(!can_decline(&detail, &viewed));
    let mut completed = sent;
    completed.state = "completed".to_owned();
    assert!(!can_sign(&detail, &completed));
    assert!(!can_decline(&detail, &completed));
}

#[test]
fn envelope_view_gate_follows_pending_signer_only() {
    let detail = sample_detail("s1", "request");
    let sent = detail.envelopes[0].clone();
    assert!(!detail.signing_enabled);
    assert!(can_view(&sent));
    let mut viewed = sent.clone();
    viewed.signer_state = "viewed".to_owned();
    assert!(!can_view(&viewed));
    let mut completed = sent;
    completed.state = "completed".to_owned();
    assert!(!can_view(&completed));
}

#[test]
fn counsel_billing_gate_follows_share_kind() {
    assert!(can_bill(&sample_detail("s1", "counsel")));
    assert!(!can_bill(&sample_detail("s2", "request")));
    assert!(!can_bill(&sample_detail("s3", "")));
    assert_eq!(home_href("acme"), "/legal-portal/acme");
    assert_eq!(home_href("a b+c"), "/legal-portal/a%20b%2Bc");
}

#[test]
fn billing_ready_mirrors_port_bounds() {
    assert!(billing_ready("time", "Review", "30", "0", "Notes"));
    assert!(billing_ready("fee", "Filing fee", "0", "500", "Invoice"));
    assert!(billing_ready("invoice", "Invoice", " 15 ", " 5 ", "Evidence"));
    assert!(!billing_ready("time", "", "30", "0", "Notes"));
    assert!(!billing_ready("time", " ab ", "30", "0", "Notes"));
    assert!(!billing_ready("time", "Review", "30", "0", " x "));
    assert!(!billing_ready("time", "Review", "", "0", "Notes"));
    assert!(!billing_ready("time", "Review", "-1", "0", "Notes"));
    assert!(!billing_ready("time", "Review", "100001", "0", "Notes"));
    assert!(!billing_ready("fee", "Review", "0", "-5", "Notes"));
    assert!(!billing_ready("fee", "Review", "0", "x", "Notes"));
    assert!(!billing_ready("time", "Review", "30", "5", "Notes"));
    assert!(!billing_ready("expense", "Review", "30", "0", "Notes"));
}

fn billing_input(
    entry_type: &str,
    description: &str,
    minutes: &str,
    amount: &str,
    evidence: &str,
) -> PortalCommandInput {
    PortalCommandInput::billing(BillingInput {
        entry_type: entry_type.to_owned(),
        description: description.to_owned(),
        minutes: minutes.to_owned(),
        amount: amount.to_owned(),
        evidence: evidence.to_owned(),
    })
}

#[test]
fn http_billing_validation_mirrors_server_bounds() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], false);
    let port = http_map(map.clone());
    let invalid = LegalPortalError::Invalid("Invalid billing submission.".into());
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &billing_input("time", "Court filing", "30", "5", "docket-9")
            )
        ),
        Err(LegalPortalError::Invalid(
            "Submit charges separately as a fee or invoice.".into()
        ))
    );
    for input in [
        billing_input("fee", "Court filing", "100001", "500", "docket-9"),
        billing_input("fee", "ab", "30", "500", "docket-9"),
        billing_input("bogus", "Court filing", "30", "500", "docket-9"),
        billing_input("fee", "Court filing", "30", "-1", "docket-9"),
    ] {
        assert_eq!(
            run(port.command(&cmd_source(), &cmd_scope(), &input)),
            Err(invalid.clone()),
            "{input:?}"
        );
    }
    assert!(map.post_calls().is_empty());
    let ack = run(
        port.command(
            &cmd_source(),
            &cmd_scope(),
            &billing_input("fee", "Court filing", "30", "500", "docket-9"),
        ),
    )
    .expect("valid billing");
    assert_eq!(ack.id, "s1");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    let body = String::from_utf8_lossy(&posts[0].2);
    assert!(body.contains(r#""action":"billing.submit""#), "{body}");
    assert!(body.contains(r#""minutes":"30""#), "{body}");
}

#[test]
fn http_uncertain_command_retains_key_blocks_change_and_recovers() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], true);
    let port = http_map(map.clone());
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::comment("hello".to_owned())
            )
        ),
        Err(LegalPortalError::Unavailable(
            "connection refused".to_owned()
        ))
    );
    assert_eq!(
        port.pending(&cmd_scope()),
        Some(PendingAction {
            kind: PendingKind::Command,
            share_id: "s1".to_owned(),
            needs_file: false,
            name: None,
        })
    );
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::comment("changed".to_owned())
            )
        ),
        Err(LegalPortalError::Invalid(
            "A previous action has an uncertain result. Check its original details before sending a different action."
                .into()
        ))
    );
    assert_eq!(map.post_calls().len(), 1);
    let ack = run(port.recover(&cmd_scope(), None))
        .expect("recover read")
        .expect("recover ack");
    assert_eq!(ack.id, "s1");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    assert_eq!(
        header_value(&posts[0].1, "idempotency-key"),
        header_value(&posts[1].1, "idempotency-key")
    );
    assert_eq!(posts[0].2, posts[1].2);
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn http_uncertain_command_denied_retry_keeps_key_and_selection() {
    let map = Map::scripted(
        &[
            (
                403,
                r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
            ),
            (200, r#"{"data":{"id":"s1"}}"#),
        ],
        true,
    );
    let port = http_map(map.clone());
    let held = Some(PendingAction {
        kind: PendingKind::Command,
        share_id: "s1".to_owned(),
        needs_file: false,
        name: None,
    });
    assert_eq!(
        run(port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept())),
        Err(LegalPortalError::Unavailable(
            "connection refused".to_owned()
        ))
    );
    assert_eq!(port.pending(&cmd_scope()), held.clone());
    assert_eq!(
        run(
            port.command(
                &cmd_source(),
                &cmd_scope(),
                &PortalCommandInput::comment("changed".to_owned())
            )
        ),
        Err(LegalPortalError::Invalid(
            "A previous action has an uncertain result. Check its original details before sending a different action."
                .into()
        ))
    );
    assert_eq!(map.post_calls().len(), 1);
    assert_eq!(
        run(port.recover(&cmd_scope(), None)),
        Err(LegalPortalError::Invalid("No access.".into()))
    );
    assert_eq!(port.pending(&cmd_scope()), held);
    let ack = run(port.recover(&cmd_scope(), None))
        .expect("recover read")
        .expect("recover ack");
    assert_eq!(ack.id, "s1");
    assert_eq!(port.pending(&cmd_scope()), None);
    let posts = map.post_calls();
    assert_eq!(posts.len(), 3);
    assert_eq!(posts[0].2, posts[1].2);
    assert_eq!(posts[1].2, posts[2].2);
    assert_eq!(
        header_value(&posts[0].1, "idempotency-key"),
        header_value(&posts[1].1, "idempotency-key")
    );
    assert_eq!(
        header_value(&posts[1].1, "idempotency-key"),
        header_value(&posts[2].1, "idempotency-key")
    );
}

#[test]
fn http_uncertain_source_change_blocks_same_body() {
    let map = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1"}}"#)], true);
    let port = http_map(map.clone());
    assert!(run(
        port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept())
    )
    .is_err());
    let moved = CommandSource {
        version: 3,
        ..cmd_source()
    };
    assert_eq!(
        run(
            port.command(&moved, &cmd_scope(), &PortalCommandInput::accept())
        ),
        Err(LegalPortalError::Invalid(
            "A previous action has an uncertain result. Check its original details before sending a different action."
                .into()
        ))
    );
    assert_eq!(map.post_calls().len(), 1);
}

#[test]
fn http_definitive_rejection_clears_and_ack_mismatch_keeps() {
    let denied = Map::posting(
        &[(
            BASE,
            400,
            r#"{"error":{"code":"LEGAL_INVALID","message":"Invalid portal command."}}"#,
        )],
        false,
    );
    let port = http_map(denied);
    assert_eq!(
        run(port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept())),
        Err(LegalPortalError::Invalid(
            "Invalid portal command.".into()
        ))
    );
    assert_eq!(port.pending(&cmd_scope()), None);
    let mismatched = Map::posting(&[(BASE, 200, r#"{"data":{"id":"other"}}"#)], false);
    let port = http_map(mismatched);
    assert_eq!(
        run(port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept())),
        Err(LegalPortalError::Invalid(
            "The response did not acknowledge this exact shared-document action. Check the previous result."
                .into()
        ))
    );
    assert!(port.pending(&cmd_scope()).is_some());
    let extra = Map::posting(&[(BASE, 200, r#"{"data":{"id":"s1","extra":1}}"#)], false);
    let port = http_map(extra);
    assert_eq!(
        run(port.command(&cmd_source(), &cmd_scope(), &PortalCommandInput::accept())),
        Err(LegalPortalError::Invalid(
            "The response did not acknowledge this exact shared-document action. Check the previous result."
                .into()
        ))
    );
    assert!(port.pending(&cmd_scope()).is_some());
}

#[test]
fn http_upload_posts_bytes_with_recovery_headers() {
    let map = Map::posting(&[], false);
    let port = http_map(map.clone());
    let file = pdf_file("a.pdf", "one");
    let ack = run(port.upload(&cmd_source(), &cmd_scope(), &file)).expect("upload");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, format!("{BASE}/s1/upload"));
    assert_eq!(&posts[0].2, file.bytes.as_slice());
    assert_eq!(
        header_value(&posts[0].1, "content-type"),
        Some("application/pdf")
    );
    assert_eq!(
        header_value(&posts[0].1, "x-legal-upload-recovery"),
        Some("status-v1")
    );
    assert_eq!(
        header_value(&posts[0].1, "x-file-name"),
        Some("a.pdf")
    );
    assert_eq!(
        header_value(&posts[0].1, "idempotency-key"),
        Some(ack.id.as_str())
    );
    assert!(valid_uuid(&ack.id));
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn http_upload_not_applied_outcome_verified_and_tamper_keeps() {
    let map = Map::posting(&[], false);
    *map.upload_mode.lock().expect("upload mode lock") = 1;
    let port = http_map(map.clone());
    assert_eq!(
        run(
            port.upload(&cmd_source(), &cmd_scope(), &pdf_file("a.pdf", "one"))
        ),
        Err(LegalPortalError::Invalid(
            "The previous upload was not applied because its source changed. Your selected file was retained. Review it and submit again with a new key."
                .into()
        ))
    );
    assert_eq!(port.pending(&cmd_scope()), None);
    let tampered = Map::posting(&[], false);
    *tampered.upload_mode.lock().expect("upload mode lock") = 2;
    let port = http_map(tampered);
    assert_eq!(
        run(
            port.upload(&cmd_source(), &cmd_scope(), &pdf_file("a.pdf", "one"))
        ),
        Err(LegalPortalError::Invalid(
            "The previous upload outcome could not be confirmed. Check its original request."
                .into()
        ))
    );
    assert_eq!(
        port.pending(&cmd_scope()),
        Some(PendingAction {
            kind: PendingKind::Upload,
            share_id: "s1".to_owned(),
            needs_file: false,
            name: Some("a.pdf".to_owned()),
        })
    );
}

#[test]
fn http_upload_validation_and_recover_file_matching() {
    let map = Map::posting(&[], true);
    let port = http_map(map.clone());
    let wrong_magic = UploadFile {
        name: "a.pdf".to_owned(),
        media_type: "application/pdf".to_owned(),
        bytes: Arc::new(b"PK\x03\x04rest".to_vec()),
    };
    assert_eq!(
        run(port.upload(&cmd_source(), &cmd_scope(), &wrong_magic)),
        Err(LegalPortalError::Invalid(
            "Select a PDF or DOCX between 1 byte and 10 MB.".into()
        ))
    );
    assert!(map.post_calls().is_empty());
    let file = pdf_file("a.pdf", "one");
    assert_eq!(
        run(port.upload(&cmd_source(), &cmd_scope(), &file)),
        Err(LegalPortalError::Unavailable(
            "connection refused".to_owned()
        ))
    );
    assert_eq!(
        run(
            port.recover(
                &cmd_scope(),
                Some(&pdf_file("a.pdf", "different"))
            )
        ),
        Err(LegalPortalError::Invalid(
            "A previous action has an uncertain result. Check its original details before sending a different file or action."
                .into()
        ))
    );
    assert_eq!(map.post_calls().len(), 1);
    let ack = run(port.recover(&cmd_scope(), Some(&file)))
        .expect("recover read")
        .expect("recover ack");
    assert!(valid_uuid(&ack.id));
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    assert_eq!(
        header_value(&posts[0].1, "idempotency-key"),
        header_value(&posts[1].1, "idempotency-key")
    );
    assert_eq!(port.pending(&cmd_scope()), None);
}

#[test]
fn http_download_url_and_purchase_gates() {
    let port = http_map(Map::new(&[]));
    assert_eq!(
        port.download_url("s1"),
        Ok(format!("{BASE}/s1/download"))
    );
    assert_eq!(
        port.download_url("continue"),
        Err(LegalPortalError::Invalid(
            "choose a current Legal portal share".into()
        ))
    );
    assert!(port.download_url("a/b").is_err());
    assert!(can_submit(&None));
    assert!(can_recover(&None));
    let frozen = PortalPurchase {
        settle_existing: false,
        history: false,
        revision: "rev-1".to_owned(),
    };
    assert!(!can_submit(&Some(frozen.clone())));
    assert!(!can_recover(&Some(frozen)));
    let open = PortalPurchase {
        settle_existing: true,
        history: true,
        revision: "rev-1".to_owned(),
    };
    assert!(can_submit(&Some(open.clone())));
    assert!(can_recover(&Some(open)));
}

#[test]
fn toggle_pin_adds_removes_and_caps_at_six() {
    assert_eq!(pin_id("s1"), "share:s1");
    assert_eq!(toggle_pin(&None, "s1"), Some(vec!["share:s1".to_owned()]));
    let one = Some(vec!["share:s1".to_owned()]);
    assert_eq!(
        toggle_pin(&one, "s2"),
        Some(vec!["share:s1".to_owned(), "share:s2".to_owned()])
    );
    assert_eq!(toggle_pin(&one, "s1"), Some(Vec::new()));
    let full: Vec<String> = (1..=6).map(|n| format!("share:s{n}")).collect();
    assert_eq!(toggle_pin(&Some(full.clone()), "s9"), None);
    assert_eq!(
        toggle_pin(&Some(full.clone()), "s3"),
        Some(
            full.iter()
                .filter(|pin| *pin != "share:s3")
                .cloned()
                .collect::<Vec<_>>()
        )
    );
}

#[test]
fn mock_save_preferences_echoes_pins_and_bumps_version() {
    let mock = Mock::sample();
    let saved = run(mock.save_preferences(&PreferenceInput {
        pinned_ids: Some(vec!["share:s2".to_owned()]),
        expected_version: 4,
    }))
    .expect("save preferences");
    assert_eq!(saved.pinned_ids, Some(vec!["share:s2".to_owned()]));
    assert_eq!(saved.version, 5);
    let cleared = run(mock.save_preferences(&PreferenceInput {
        pinned_ids: None,
        expected_version: 5,
    }))
    .expect("clear preferences");
    assert_eq!(cleared.pinned_ids, None);
    assert_eq!(cleared.version, 6);
}

fn pin_input(pins: Option<Vec<String>>, version: i64) -> PreferenceInput {
    PreferenceInput {
        pinned_ids: pins,
        expected_version: version,
    }
}

#[test]
fn http_save_preferences_posts_exact_body_key_and_saved_value() {
    let url = format!("{BASE}/quick-access");
    let map = Map::scripted(
        &[
            (200, r#"{"data":{"pinnedIds":["share:s2"],"version":5}}"#),
            (200, r#"{"data":{"pinnedIds":null,"version":6}}"#),
        ],
        false,
    );
    let port = http_map(map.clone());
    let saved = run(port.save_preferences(&pin_input(
        Some(vec!["share:s2".to_owned()]),
        4,
    )))
    .expect("save preferences");
    assert_eq!(saved.pinned_ids, Some(vec!["share:s2".to_owned()]));
    assert_eq!(saved.version, 5);
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, url);
    let body = String::from_utf8_lossy(&posts[0].2);
    assert!(body.contains(r#""expectedVersion":4"#), "{body}");
    assert!(body.contains(r#""pinnedIds":["share:s2"]"#), "{body}");
    let key = header_value(&posts[0].1, "idempotency-key").expect("key header");
    assert!(valid_uuid(key), "{key}");
    assert_eq!(
        header_value(&posts[0].1, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header_value(&posts[0].1, "x-erpx-context-company"),
        Some("company-1")
    );
    let cleared = run(port.save_preferences(&pin_input(None, 5))).expect("clear pins");
    assert_eq!(cleared.pinned_ids, None);
    assert_eq!(cleared.version, 6);
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    let body = String::from_utf8_lossy(&posts[1].2);
    assert!(body.contains(r#""pinnedIds":null"#), "{body}");
    assert!(body.contains(r#""expectedVersion":5"#), "{body}");
}

#[test]
fn http_save_preferences_validation_never_reaches_transport() {
    let map = Map::posting(&[], false);
    let port = http_map(map.clone());
    let invalid = LegalPortalError::Invalid("Choose up to six unique shortcuts.".into());
    let seven: Vec<String> = (1..=7).map(|n| format!("share:s{n}")).collect();
    for input in [
        pin_input(Some(seven), 1),
        pin_input(
            Some(vec!["share:s1".to_owned(), "share:s1".to_owned()]),
            1,
        ),
        pin_input(Some(vec![String::new()]), 1),
        pin_input(Some(vec!["x".repeat(241)]), 1),
        pin_input(Some(vec!["share:s1".to_owned()]), -1),
    ] {
        assert_eq!(
            run(port.save_preferences(&input)),
            Err(invalid.clone()),
            "{input:?}"
        );
    }
    let wide: Vec<String> = (1..=6)
        .map(|n| format!("{n}{}", "€".repeat(239)))
        .collect();
    assert_eq!(
        run(port.save_preferences(&pin_input(Some(wide), 1))),
        Err(LegalPortalError::Invalid("Request exceeds 4 KB.".into()))
    );
    assert!(map.post_calls().is_empty());
}

#[test]
fn http_save_preferences_retry_reuses_key_until_a_reply_arrives() {
    let url = format!("{BASE}/quick-access");
    let map = Map::posting(
        &[(&url, 200, r#"{"data":{"pinnedIds":["share:s1"],"version":2}}"#)],
        true,
    );
    let port = http_map(map.clone());
    let input = pin_input(Some(vec!["share:s1".to_owned()]), 1);
    assert_eq!(
        run(port.save_preferences(&input)),
        Err(LegalPortalError::Unavailable(
            "connection refused".to_owned()
        ))
    );
    let saved = run(port.save_preferences(&input)).expect("retry save");
    assert_eq!(saved.version, 2);
    let again = run(port.save_preferences(&input)).expect("save after reply");
    assert_eq!(again.version, 2);
    let posts = map.post_calls();
    assert_eq!(posts.len(), 3);
    let key = |index: usize| {
        header_value(&posts[index].1, "idempotency-key")
            .expect("key header")
            .to_owned()
    };
    assert_eq!(key(0), key(1));
    assert_ne!(key(1), key(2));
    assert_eq!(posts[0].2, posts[1].2);
}

#[test]
fn http_save_preferences_conflict_denied_and_malformed_stay_errors() {
    let url = format!("{BASE}/quick-access");
    let conflicted = Map::posting(
        &[(
            &url,
            409,
            r#"{"error":{"code":"VERSION_CONFLICT","message":"The saved shortcuts changed."}}"#,
        )],
        false,
    );
    let port = http_map(conflicted.clone());
    let input = pin_input(Some(vec!["share:s1".to_owned()]), 1);
    assert_eq!(
        run(port.save_preferences(&input)),
        Err(LegalPortalError::Conflict(
            "The saved shortcuts changed.".to_owned()
        ))
    );
    assert!(run(port.save_preferences(&input)).is_err());
    let posts = conflicted.post_calls();
    assert_eq!(posts.len(), 2);
    assert_ne!(
        header_value(&posts[0].1, "idempotency-key"),
        header_value(&posts[1].1, "idempotency-key")
    );
    let denied = Map::posting(
        &[(
            &url,
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
        )],
        false,
    );
    assert_eq!(
        run(http_map(denied).save_preferences(&input)),
        Err(LegalPortalError::Forbidden("No access.".to_owned()))
    );
    let unauthenticated = Map::posting(
        &[(
            &url,
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in."}}"#,
        )],
        false,
    );
    assert_eq!(
        run(http_map(unauthenticated).save_preferences(&input)),
        Err(LegalPortalError::Unauthorized)
    );
    let malformed = Map::posting(
        &[(
            &url,
            200,
            r#"{"data":{"pinnedIds":null,"version":2,"extra":1}}"#,
        )],
        false,
    );
    assert!(matches!(
        run(http_map(malformed).save_preferences(&input)),
        Err(LegalPortalError::Unavailable(_))
    ));
}

fn enroll_input(token: &str, name: &str, password: &str) -> EnrollInput {
    EnrollInput {
        token: token.to_owned(),
        name: name.to_owned(),
        password: password.to_owned(),
    }
}

const ENROLL_URL: &str = "http://127.0.0.1:4100/api/legal-portal/enroll";

#[test]
fn mock_enroll_succeeds_and_surfaces_failures() {
    let mock = Mock::sample();
    assert_eq!(
        run(mock.enroll(&enroll_input(
            "tok",
            "Ada",
            "correct horse battery"
        ))),
        Ok(())
    );
    let failing = Mock {
        shares: Vec::new(),
        details: Vec::new(),
        fail: Some(LegalPortalError::NotFound),
    };
    assert_eq!(
        run(failing.enroll(&enroll_input(
            "tok",
            "Ada",
            "correct horse battery"
        ))),
        Err(LegalPortalError::NotFound)
    );
}

#[test]
fn http_enroll_posts_trimmed_body_to_unscoped_route() {
    let map = Map::posting(&[(ENROLL_URL, 200, r#"{"data":{"enrolled":true}}"#)], false);
    let port = http_map(map.clone());
    run(port.enroll(&enroll_input(
        "tok-1",
        "  Ada Lovelace  ",
        "correct horse battery",
    )))
    .expect("enroll");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, ENROLL_URL);
    let body = String::from_utf8_lossy(&posts[0].2);
    assert!(body.contains(r#""token":"tok-1""#), "{body}");
    assert!(body.contains(r#""name":"Ada Lovelace""#), "{body}");
    assert!(
        body.contains(r#""password":"correct horse battery""#),
        "{body}"
    );
    assert_eq!(
        header_value(&posts[0].1, "content-type"),
        Some("application/json")
    );
    assert_eq!(header_value(&posts[0].1, "x-erpx-context-company"), None);
    let key = header_value(&posts[0].1, "idempotency-key").expect("enroll idempotency key");
    assert!(valid_uuid(key), "{key}");
}

#[test]
fn http_enroll_never_sends_context_user() {
    let map = Map::posting(&[(ENROLL_URL, 200, r#"{"data":{"enrolled":true}}"#)], false);
    let port = HttpLegalPortalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale-company".to_owned(),
            ),
            (
                "x-erpx-context-assignment".to_owned(),
                "stale-assignment".to_owned(),
            ),
            (
                "x-erpx-context-revision".to_owned(),
                "stale-revision".to_owned(),
            ),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "stale-version".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "stale-branch".to_owned(),
            ),
            (
                "x-erpx-workspace-department".to_owned(),
                "stale-department".to_owned(),
            ),
        ],
        map.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.enroll(&enroll_input(
        "tok-1",
        "Ada Lovelace",
        "correct horse battery",
    )))
    .expect("enroll");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    for absent in [
        "x-erpx-context-user",
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(header_value(&posts[0].1, absent), None, "{absent}");
        assert!(
            !posts[0]
                .1
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(absent)),
            "{absent}"
        );
    }
    assert_eq!(
        header_value(&posts[0].1, "content-type"),
        Some("application/json")
    );
    let key = header_value(&posts[0].1, "idempotency-key").expect("enroll idempotency key");
    assert!(valid_uuid(key), "{key}");
}

#[test]
fn http_enroll_strips_session_stamps_and_pins_base_origin_and_host() {
    let values = |headers: &[(String, String)], name: &str| -> Vec<String> {
        headers
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
            .collect()
    };
    let stale = vec![
        ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
        ("Origin".to_owned(), "https://evil.example.test".to_owned()),
        ("Cookie".to_owned(), "session=secret".to_owned()),
        ("Authorization".to_owned(), "Bearer secret".to_owned()),
        ("x-erpx-custom".to_owned(), "stale-custom".to_owned()),
        ("X-Custom".to_owned(), "kept".to_owned()),
    ];
    let map = Map::posting(&[(ENROLL_URL, 200, r#"{"data":{"enrolled":true}}"#)], false);
    let port = HttpLegalPortalPort::new("http://127.0.0.1:4100", "acme", stale.clone(), map.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    run(port.enroll(&enroll_input(
        "tok-1",
        "Ada Lovelace",
        "correct horse battery",
    )))
    .expect("enroll");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].0, ENROLL_URL);
    for absent in ["cookie", "authorization", "x-erpx-custom"] {
        assert_eq!(values(&posts[0].1, absent), Vec::<String>::new(), "{absent}");
    }
    assert_eq!(values(&posts[0].1, "host"), vec!["127.0.0.1:4100".to_owned()]);
    assert_eq!(
        values(&posts[0].1, "origin"),
        vec!["http://127.0.0.1:4100".to_owned()]
    );
    assert_eq!(values(&posts[0].1, "x-custom"), vec!["kept".to_owned()]);

    let relative_url = "/api/legal-portal/enroll";
    let bare_map = Map::posting(
        &[(relative_url, 200, r#"{"data":{"enrolled":true}}"#)],
        false,
    );
    let bare_port = HttpLegalPortalPort::new("", "acme", stale, bare_map.clone())
        .with_context(ctx())
        .with_context_user("u-1");
    run(bare_port.enroll(&enroll_input(
        "tok-1",
        "Ada Lovelace",
        "correct horse battery",
    )))
    .expect("relative enroll");
    let bare_posts = bare_map.post_calls();
    assert_eq!(bare_posts.len(), 1);
    assert_eq!(bare_posts[0].0, relative_url);
    for absent in ["host", "origin", "cookie", "authorization"] {
        assert_eq!(
            values(&bare_posts[0].1, absent),
            Vec::<String>::new(),
            "{absent}"
        );
    }
    assert_eq!(
        values(&bare_posts[0].1, "x-custom"),
        vec!["kept".to_owned()]
    );
}

#[test]
fn http_enroll_validation_never_reaches_transport() {
    let map = Map::posting(&[], false);
    let port = http_map(map.clone());
    let invalid = LegalPortalError::Invalid("Invalid input.".into());
    for input in [
        enroll_input("tok", "   ", "correct horse battery"),
        enroll_input("tok", &"n".repeat(101), "correct horse battery"),
        enroll_input("tok", "Ada", "short"),
        enroll_input("tok", "Ada", &"p".repeat(201)),
        enroll_input(&"t".repeat(8001), "Ada", "correct horse battery"),
    ] {
        assert_eq!(
            run(port.enroll(&input)),
            Err(invalid.clone()),
            "{input:?}"
        );
    }
    let wide_token = "🔑".repeat(4000);
    assert_eq!(
        run(port.enroll(&enroll_input(
            &wide_token,
            "Ada",
            &"p".repeat(200)
        ))),
        Err(LegalPortalError::Invalid("Request exceeds 16 KB.".into()))
    );
    assert!(map.post_calls().is_empty());
}

#[test]
fn http_enroll_errors_stay_distinct_and_transport_is_generic() {
    let input = enroll_input("tok", "Ada", "correct horse battery");
    let gone = Map::posting(
        &[(
            ENROLL_URL,
            404,
            r#"{"error":{"code":"LEGAL_INVITATION_UNAVAILABLE","message":"Invitation expired or unavailable."}}"#,
        )],
        false,
    );
    assert_eq!(
        run(http_map(gone).enroll(&input)),
        Err(LegalPortalError::NotFound)
    );
    let central = Map::posting(
        &[(
            ENROLL_URL,
            403,
            r#"{"error":{"code":"LEGAL_ENROLLMENT_ACCOUNT_REQUIRED","message":"Continue invitation enrollment on ERPX Account."}}"#,
        )],
        false,
    );
    assert_eq!(
        run(http_map(central).enroll(&input)),
        Err(LegalPortalError::Forbidden(
            "Continue invitation enrollment on ERPX Account.".to_owned()
        ))
    );
    let limited = Map::posting(
        &[(
            ENROLL_URL,
            429,
            r#"{"error":{"code":"INVITATION_RATE_LIMIT","message":"Try again later or use the verification email already sent."}}"#,
        )],
        false,
    );
    assert_eq!(
        run(http_map(limited).enroll(&input)),
        Err(LegalPortalError::Unavailable(
            "Try again later or use the verification email already sent.".to_owned()
        ))
    );
    let malformed = Map::posting(&[(ENROLL_URL, 200, r#"{"data":{"enrolled":false}}"#)], false);
    assert!(matches!(
        run(http_map(malformed).enroll(&input)),
        Err(LegalPortalError::Unavailable(_))
    ));
    let down = Map::failing("connection refused");
    assert_eq!(
        run(http_map(down).enroll(&input)),
        Err(LegalPortalError::Unavailable(
            "Unable to complete enrollment. Try again.".to_owned()
        ))
    );
}

#[test]
fn http_enroll_retry_after_transport_loss_reuses_key_and_body() {
    let map = Map::posting(
        &[(ENROLL_URL, 200, r#"{"data":{"enrolled":true}}"#)],
        true,
    );
    let port = http_map(map.clone());
    let input = enroll_input("tok-1", "Ada Lovelace", "correct horse battery");
    assert_eq!(
        run(port.enroll(&input)),
        Err(LegalPortalError::Unavailable(
            "Unable to complete enrollment. Try again.".into()
        ))
    );
    run(port.enroll(&input)).expect("enroll replay");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].2, posts[1].2);
    let first = header_value(&posts[0].1, "idempotency-key").expect("first key");
    let second = header_value(&posts[1].1, "idempotency-key").expect("replay key");
    assert!(valid_uuid(first), "{first}");
    assert_eq!(first, second);
}

#[test]
fn http_enroll_changed_details_after_uncertain_outcome_stay_local() {
    let map = Map::posting(
        &[(ENROLL_URL, 200, r#"{"data":{"enrolled":true}}"#)],
        true,
    );
    let port = http_map(map.clone());
    let input = enroll_input("tok-1", "Ada Lovelace", "correct horse battery");
    assert!(run(port.enroll(&input)).is_err());
    assert_eq!(
        run(port.enroll(&enroll_input(
            "tok-1",
            "Ada Lovelace",
            "a different passphrase"
        ))),
        Err(LegalPortalError::Invalid(
            "Check the previous enrollment result before changing your details.".into()
        ))
    );
    assert_eq!(map.post_calls().len(), 1);
    run(port.enroll(&input)).expect("enroll replay");
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    assert_eq!(posts[0].2, posts[1].2);
    assert_eq!(
        header_value(&posts[0].1, "idempotency-key"),
        header_value(&posts[1].1, "idempotency-key")
    );
}

#[test]
fn http_enroll_definitive_reply_mints_a_fresh_key() {
    let map = Map::posting(
        &[(
            ENROLL_URL,
            403,
            r#"{"error":{"code":"LEGAL_ENROLLMENT_ACCOUNT_REQUIRED","message":"Continue invitation enrollment on ERPX Account."}}"#,
        )],
        false,
    );
    let port = http_map(map.clone());
    let input = enroll_input("tok-1", "Ada Lovelace", "correct horse battery");
    let denied = LegalPortalError::Forbidden(
        "Continue invitation enrollment on ERPX Account.".into(),
    );
    assert_eq!(run(port.enroll(&input)), Err(denied.clone()));
    assert_eq!(run(port.enroll(&input)), Err(denied));
    let posts = map.post_calls();
    assert_eq!(posts.len(), 2);
    let first = header_value(&posts[0].1, "idempotency-key").expect("first key");
    let second = header_value(&posts[1].1, "idempotency-key").expect("second key");
    assert!(valid_uuid(first), "{first}");
    assert!(valid_uuid(second), "{second}");
    assert_ne!(first, second);
}

#[test]
fn http_enroll_receipt_conflict_is_conflict() {
    let map = Map::posting(
        &[(
            ENROLL_URL,
            409,
            r#"{"error":{"code":"IDEMPOTENCY_CONFLICT","message":"This command key belongs to a different request."}}"#,
        )],
        false,
    );
    let port = http_map(map);
    assert_eq!(
        run(port.enroll(&enroll_input(
            "tok-1",
            "Ada Lovelace",
            "correct horse battery"
        ))),
        Err(LegalPortalError::Conflict(
            "This command key belongs to a different request.".into()
        ))
    );
}

#[test]
fn enroll_gates_and_hash_token_are_deterministic() {
    assert!(enroll_ready("tok", "Ada", "correct horse battery"));
    assert!(!enroll_ready("", "Ada", "correct horse battery"));
    assert!(!enroll_ready("tok", "Ada", "short"));
    assert!(!enroll_ready("tok", "   ", "correct horse battery"));
    assert_eq!(
        enroll_token_from_hash("#token=tok%20one&next=%2Fhome"),
        "tok one"
    );
    assert_eq!(enroll_token_from_hash("#token=a+b"), "a b");
    assert_eq!(enroll_token_from_hash("#other=1"), "");
    assert_eq!(enroll_token_from_hash(""), "");
    assert_eq!(
        central_enroll_href(
            "https://account.example/legal-portal/enroll",
            "tok/1"
        ),
        Some(
            "https://account.example/legal-portal/enroll#token=tok%2F1".to_owned()
        )
    );
    assert_eq!(
        central_enroll_href("https://account.example/legal-portal/enroll/", ""),
        None
    );
    assert_eq!(central_enroll_href("", "tok"), None);
}

#[test]
fn entry_view_allows_only_the_legal_portal_host() {
    assert_eq!(entry_view(Some("legal-portal")), EntryView::Guidance);
    assert_eq!(
        entry_text(EntryView::Guidance),
        Some(("Legal Portal", "Use your verified document invitation."))
    );
    for host in [None, Some(""), Some("portal"), Some("forms"), Some("Legal-Portal")] {
        assert_eq!(entry_view(host), EntryView::NotFound, "{host:?}");
        assert_eq!(entry_text(entry_view(host)), None, "{host:?}");
    }
}

#[test]
fn launch_target_keeps_holding_path_and_strips_credentials() {
    let host = Some("legal-portal");
    assert_eq!(
        launch_target(host, Some("/legal-portal/acme")),
        Some("/legal-portal/acme".to_owned())
    );
    assert_eq!(
        launch_target(host, Some("/legal-portal/acme?share=s1&holding=acme")),
        Some("/legal-portal/acme?share=s1&holding=acme".to_owned())
    );
    assert_eq!(
        launch_target(
            host,
            Some("/legal-portal/acme?code=c&share=s1&state=x&token=t&session_token=s&_rsc=r&share=s2")
        ),
        Some("/legal-portal/acme?share=s1&share=s2".to_owned())
    );
    assert_eq!(
        launch_target(host, Some("/legal-portal/acme?token=t")),
        Some("/legal-portal/acme".to_owned())
    );
    assert_eq!(
        launch_target(host, Some("/legal-portal/acme?share=s1#frag")),
        Some("/legal-portal/acme?share=s1#frag".to_owned())
    );
    assert_eq!(
        launch_target(host, Some("/legal-portal/acme#")),
        Some("/legal-portal/acme".to_owned())
    );
}

#[test]
fn launch_target_denies_foreign_and_malformed_destinations() {
    let host = Some("legal-portal");
    for next in [
        None,
        Some(""),
        Some("legal-portal/acme"),
        Some("//evil.test/legal-portal/acme"),
        Some("/legal-portal/acme\\share"),
        Some("/legal-portal/acme share"),
        Some("/legal-portal/acme\tshare"),
        Some("/legal-portal/%2facme"),
        Some("/legal-portal/acme%5cshare"),
        Some("/legal-portal/acme%00share"),
        Some("/legal-portal/ac%zzme"),
        Some("/legal-portal/acme%"),
        Some("/legal-portal/acme%ff"),
        Some("/legal-portal/enroll"),
        Some("/legal-portal/continue?holding=acme&share=s1"),
        Some("/legal-portal/"),
        Some("/legal-portal"),
        Some("/legal-portal/acme/extra"),
        Some("/legal-portal/acme/"),
        Some("/customer-portal/acme"),
        Some("/forms/acme/f1"),
        Some("https://evil.test/legal-portal/acme"),
    ] {
        assert_eq!(launch_target(host, next), None, "{next:?}");
    }
    assert_eq!(launch_target(Some("portal"), Some("/legal-portal/acme")), None);
    assert_eq!(launch_target(None, Some("/legal-portal/acme")), None);
    let long = format!("/legal-portal/{}", "a".repeat(2000));
    assert_eq!(launch_target(host, Some(&long)), None);
}
