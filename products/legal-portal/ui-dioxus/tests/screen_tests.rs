use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_legal_portal_product_ui::port::{
    BillingRow, CommentRow, DocSummary, EnvelopeRow, Fut, HttpLegalPortalPort, LegalPortalError,
    LegalPortalPort, PortalPreference, Share, ShareDetail, Snapshot,
};
use erpx_legal_portal_product_ui::screens::{
    detail_matches, error_line, quick_items, retryable, share_rows,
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

#[derive(Clone)]
struct Map {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    by: Arc<HashMap<String, (u16, String)>>,
    down: Arc<Option<String>>,
}

impl Map {
    fn new(pairs: &[(&str, u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(
                pairs
                    .iter()
                    .map(|(url, status, body)| ((*url).to_owned(), (*status, (*body).to_owned())))
                    .collect(),
            ),
            down: Arc::new(None),
        }
    }

    fn failing(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(HashMap::new()),
            down: Arc::new(Some(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }

    fn urls(&self) -> Vec<String> {
        self.calls().into_iter().map(|(_, url, _)| url).collect()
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
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("post is not used by reads".to_owned())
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
