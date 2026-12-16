//! Native HTTP read ingress for the workplace Inbox.
//!
//! The Inbox summary/page joins Work, Records, Mentions and Notices. Those
//! owner reads remain composition ports; this router only validates the exact
//! registered Holding host/slug and bounded list query, then returns the
//! composition backend's authorized rows. Write operations (notice broadcast
//! and delivery state) still require the Workflow ledger and stay with the
//! retained TypeScript consumer for now.
use crate::adapters::http_ingress::{bounded, error_response, unique_header, valid_origin};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Query, Request, Response, Router, State, header, routing::get,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const DEFAULT_PAGE: usize = 30;

pub type InboxHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxItemData {
    pub id: String,
    pub event_id: String,
    pub category: String,
    pub message: String,
    pub href: Option<String>,
    pub created_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
    pub source: Option<Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxPageData {
    pub items: Vec<InboxItemData>,
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
    #[serde(rename = "hasMore")]
    pub has_more: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct InboxCategoryCounts {
    pub work: i64,
    pub calendar: i64,
    pub mention: i64,
    pub notice: i64,
    pub system: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct InboxSummaryData {
    pub unread: i64,
    pub categories: InboxCategoryCounts,
}

#[derive(Clone)]
pub enum InboxReadKind {
    Summary,
    Notifications {
        view: Option<String>,
        category: Option<String>,
        search: String,
        cursor: Option<String>,
        limit: usize,
    },
    People {
        query: String,
    },
    Notices,
    Notice {
        id: String,
    },
}

pub struct InboxHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: InboxReadKind,
}

pub enum InboxHttpReadReply {
    Summary(Box<InboxSummaryData>),
    Page(Box<InboxPageData>),
    Notices(Value),
    Notice(Value),
    People(Value),
}

pub trait InboxHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: InboxHttpReadRequest<'a>,
    ) -> InboxHttpFuture<'a, InboxHttpReadReply>;
}

#[derive(Clone)]
pub struct InboxHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn InboxHttpBackend>,
}

pub struct InboxHttpState {
    targets: BTreeMap<(String, String), InboxHttpTarget>,
}

impl InboxHttpState {
    /// Validate exact distinct registered Holding targets.
    pub fn new(targets: Vec<InboxHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.host, &target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "INBOX_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }
}

#[derive(Deserialize)]
pub struct InboxQuery {
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<String>,
    #[serde(default)]
    pub q: Option<String>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn inbox_router(targets: Vec<InboxHttpTarget>) -> Result<Router, BusinessError> {
    let state = InboxHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/summary",
            get(read_summary),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/notifications",
            get(read_notifications),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/people",
            get(read_people),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/notices",
            get(read_notices),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/inbox/notices/{notice_id}",
            get(read_notice),
        )
        .with_state(Arc::new(state)))
}

/// Combined inbox router: the mounted read routes above plus the native
/// write routes (`POST /inbox/notices`,
/// `POST /inbox/notifications/{id}/state` from `inbox_post_http`), so one
/// composition mount serves the whole inbox surface. Target validation is
/// inherited from both routers; the write backend stays a composition port.
pub fn inbox_router_with_write(
    read_targets: Vec<InboxHttpTarget>,
    write_targets: Vec<crate::adapters::inbox_post_http::InboxWriteTarget>,
) -> Result<Router, BusinessError> {
    Ok(inbox_router(read_targets)?
        .merge(crate::adapters::inbox_post_http::inbox_write_router(write_targets)?))
}

fn target<'a>(
    state: &'a InboxHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a InboxHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn read_limit(value: Option<&str>) -> Result<usize, BusinessError> {
    match value {
        None => Ok(DEFAULT_PAGE),
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|value| (1..=100).contains(value))
            .ok_or_else(|| BusinessError::invalid("INBOX_LIMIT_INVALID", "Choose a smaller page.")),
    }
}

fn bounded_text(
    value: Option<&str>,
    max: usize,
    code: &'static str,
) -> Result<Option<String>, BusinessError> {
    match value {
        None => Ok(None),
        Some(value) if value.encode_utf16().count() <= max => Ok(Some(value.to_owned())),
        Some(_) => Err(BusinessError::invalid(code, "Shorten the Inbox selection.")),
    }
}

fn category(value: Option<&str>) -> Result<Option<String>, BusinessError> {
    match value {
        None | Some("") => Ok(None),
        Some(value @ ("work" | "calendar" | "mention" | "notice" | "system")) => {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(BusinessError::invalid(
            "INBOX_CATEGORY_INVALID",
            "Choose a valid Inbox category.",
        )),
    }
}

pub async fn read_summary(
    State(state): State<Arc<InboxHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    read(state, slug, InboxReadKind::Summary, request).await
}

/// Exact retained JS `String.prototype.trim` set (WhiteSpace +
/// LineTerminator, including U+FEFF). Rust `char::is_whitespace` differs:
/// it also trims U+0085, which JS keeps, and it keeps U+FEFF, which JS trims.
pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(
            character,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

/// Retained JS `slice(0, max)` over UTF-16 code units, with a split
/// surrogate read back as U+FFFD, as the URL round trip in the retained
/// proxy produces.
pub(crate) fn utf16_window(value: &str, max: usize) -> String {
    let utf16: Vec<_> = value.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&utf16)
}

fn notification_search(value: Option<&str>) -> String {
    utf16_window(js_trim(value.unwrap_or_default()), 100)
}

fn people_search(value: Option<&str>) -> String {
    utf16_window(js_trim(value.unwrap_or_default()), 160)
}

pub async fn read_notifications(
    State(state): State<Arc<InboxHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<InboxQuery>,
    request: Request,
) -> Response {
    let kind = match (|| {
        Ok::<_, BusinessError>(InboxReadKind::Notifications {
            view: bounded_text(query.view.as_deref(), 40, "INBOX_VIEW_INVALID")?,
            category: category(query.category.as_deref())?,
            search: notification_search(query.search.as_deref()),
            cursor: bounded_text(
                query.cursor.as_deref().filter(|value| !value.is_empty()),
                crate::public::inbox::MAX_INBOX_CURSOR_LENGTH,
                "INVALID_CURSOR",
            )
            // Same code/message the retained TS cursor decode and the
            // native backend (`cursor_invalid` in inbox_pg) return.
            .map_err(|_| BusinessError::invalid("INVALID_CURSOR", "Restart the Inbox list."))?,
            limit: read_limit(query.limit.as_deref())?,
        })
    })() {
        Ok(kind) => kind,
        Err(error) => return error_response(error),
    };
    read(state, slug, kind, request).await
}

pub async fn read_people(
    State(state): State<Arc<InboxHttpState>>,
    Path(slug): Path<String>,
    Query(query): Query<InboxQuery>,
    request: Request,
) -> Response {
    let kind = InboxReadKind::People {
        query: people_search(query.q.as_deref()),
    };
    read(state, slug, kind, request).await
}

pub async fn read_notices(
    State(state): State<Arc<InboxHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    read(state, slug, InboxReadKind::Notices, request).await
}

pub async fn read_notice(
    State(state): State<Arc<InboxHttpState>>,
    Path((slug, notice_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read(
        state,
        slug,
        InboxReadKind::Notice { id: notice_id },
        request,
    )
    .await
}

async fn read(
    state: Arc<InboxHttpState>,
    slug: String,
    kind: InboxReadKind,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        target
            .backend
            .read(InboxHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
            })
            .await
    }
    .await;
    match result {
        Ok(InboxHttpReadReply::Summary(value)) => bounded(*value),
        Ok(InboxHttpReadReply::Page(value)) => bounded(*value),
        Ok(InboxHttpReadReply::Notice(value)) if value.is_null() => {
            error_response(BusinessError::new(
                FailureKind::NotFound,
                "NOTICE_NOT_FOUND",
                "Notice unavailable.",
            ))
        }
        Ok(InboxHttpReadReply::Notices(value))
        | Ok(InboxHttpReadReply::Notice(value))
        | Ok(InboxHttpReadReply::People(value)) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{
        StatusCode,
        body::{Body, to_bytes},
    };
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        reads: Mutex<Vec<(String, String, &'static str)>>,
        details: Mutex<Vec<String>>,
        failure: Option<BusinessError>,
    }

    impl InboxHttpBackend for FakeBackend {
        fn read<'a>(
            &'a self,
            request: InboxHttpReadRequest<'a>,
        ) -> InboxHttpFuture<'a, InboxHttpReadReply> {
            let kind = match &request.kind {
                InboxReadKind::Summary => "summary",
                InboxReadKind::Notifications { .. } => "notifications",
                InboxReadKind::People { .. } => "people",
                InboxReadKind::Notices => "notices",
                InboxReadKind::Notice { .. } => "notice",
            };
            self.reads.lock().unwrap().push((
                request.host.into(),
                request.holding_slug.into(),
                kind,
            ));
            match &request.kind {
                InboxReadKind::Notifications {
                    view,
                    category,
                    search,
                    cursor,
                    limit,
                } => self.details.lock().unwrap().push(format!(
                    "notifications|view={view:?}|category={category:?}|search={search:?}|cursor={cursor:?}|limit={limit}"
                )),
                InboxReadKind::People { query } => {
                    self.details.lock().unwrap().push(format!("people|q={query:?}"))
                }
                _ => {}
            }
            Box::pin(async move {
                if let Some(error) = &self.failure {
                    return Err(error.clone());
                }
                Ok(match request.kind {
                    InboxReadKind::Summary => {
                        InboxHttpReadReply::Summary(Box::new(InboxSummaryData {
                            unread: 2,
                            categories: InboxCategoryCounts {
                                mention: 2,
                                ..InboxCategoryCounts::default()
                            },
                        }))
                    }
                    InboxReadKind::Notifications { .. } => {
                        InboxHttpReadReply::Page(Box::new(InboxPageData {
                            items: vec![InboxItemData {
                                id: "delivery-1".into(),
                                event_id: "event-1".into(),
                                category: "mention".into(),
                                message: "You were mentioned".into(),
                                href: Some("/feed".into()),
                                created_at: 5,
                                read_at: None,
                                archived_at: None,
                                source_type: "social_comment".into(),
                                source_id: "comment-1".into(),
                                source: None,
                            }],
                            next_cursor: Some("cursor-1".into()),
                            has_more: true,
                        }))
                    }
                    InboxReadKind::People { .. } => {
                        InboxHttpReadReply::People(json!([{"id":"user-1","name":"User"}]))
                    }
                    InboxReadKind::Notices => InboxHttpReadReply::Notices(json!([])),
                    InboxReadKind::Notice { id } if id == "missing" => {
                        InboxHttpReadReply::Notice(Value::Null)
                    }
                    InboxReadKind::Notice { id } => {
                        InboxHttpReadReply::Notice(json!({"id": id, "acceptedCount": 1}))
                    }
                })
            })
        }
    }

    fn make_target(backend: Arc<FakeBackend>) -> InboxHttpTarget {
        InboxHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn state(target: InboxHttpTarget) -> Arc<InboxHttpState> {
        Arc::new(InboxHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
        })
    }

    fn query() -> InboxQuery {
        InboxQuery {
            view: None,
            category: None,
            search: None,
            cursor: None,
            limit: None,
            q: None,
        }
    }

    fn get_request() -> Request {
        Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap()
    }

    async fn body(response: Response) -> (StatusCode, Value) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[test]
    fn router_rejects_ambiguous_or_unregistered_targets() {
        let backend = Arc::new(FakeBackend::default());
        let mut target = make_target(backend.clone());
        target.origin = "http://acme.example.test".into();
        assert!(inbox_router(vec![target]).is_err());
        assert!(inbox_router(vec![make_target(backend.clone()), make_target(backend)]).is_err());
        assert!(inbox_router(vec![make_target(Arc::new(FakeBackend::default()))]).is_ok());
    }

    #[test]
    fn combined_router_merges_reads_with_the_post_state_route() {
        use crate::adapters::inbox_post_http::{
            InboxWriteBackend, InboxWriteFuture, InboxWriteKind, InboxWriteReply,
            InboxWriteRequest, InboxWriteTarget,
        };
        use crate::domain::inbox_write::{InboxStateReceipt, NoticeReceipt};

        struct FakeWriteBackend;

        impl InboxWriteBackend for FakeWriteBackend {
            fn write<'a>(
                &'a self,
                request: InboxWriteRequest<'a>,
            ) -> InboxWriteFuture<'a, InboxWriteReply> {
                Box::pin(async move {
                    Ok(match request.kind {
                        InboxWriteKind::SendNotice(_) => InboxWriteReply::Notice(NoticeReceipt {
                            id: "notice-1".into(),
                            recipient_count: 1,
                        }),
                        InboxWriteKind::ChangeState { id, .. } => {
                            InboxWriteReply::State(InboxStateReceipt {
                                id,
                                read_at: Some(5),
                                archived_at: None,
                            })
                        }
                    })
                })
            }
        }

        fn write_target() -> InboxWriteTarget {
            InboxWriteTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(FakeWriteBackend),
            }
        }

        let read = || make_target(Arc::new(FakeBackend::default()));
        assert!(inbox_router_with_write(vec![read()], vec![write_target()]).is_ok());
        // Write-side validation rides along: a bad origin or a duplicate
        // (host, slug) pair fails the whole combined router.
        let mut bad = write_target();
        bad.origin = "http://acme.example.test".into();
        assert!(inbox_router_with_write(vec![read()], vec![bad]).is_err());
        assert!(inbox_router_with_write(vec![read()], vec![write_target(), write_target()]).is_err());
        // Read-side validation is unchanged.
        let mut bad_read = read();
        bad_read.origin = "http://acme.example.test".into();
        assert!(inbox_router_with_write(vec![bad_read], vec![write_target()]).is_err());
    }

    #[tokio::test]
    async fn summary_and_page_reads_bind_the_exact_host_and_holding() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_summary(State(state.clone()), Path("acme".into()), get_request()).await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["unread"], 2);
        assert_eq!(value["data"]["categories"]["mention"], 2);
        let response = read_notifications(
            State(state.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                category: Some("mention".into()),
                search: Some(" mentioned ".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["items"][0]["id"], "delivery-1");
        assert_eq!(value["data"]["nextCursor"], "cursor-1");
        assert_eq!(backend.reads.lock().unwrap().len(), 2);
        let response = read_summary(State(state), Path("other".into()), get_request()).await;
        assert_eq!(body(response).await.0, StatusCode::NOT_FOUND);
    }

    #[test]
    fn search_uses_the_legacy_utf16_window() {
        let text = format!(" \u{feff}{}😀tail ", "x".repeat(99));
        assert_eq!(notification_search(Some(&text)), format!("{}�", "x".repeat(99)));
        assert_eq!(notification_search(None), "");
    }

    #[test]
    fn search_trim_uses_the_js_set_not_rust_whitespace() {
        // JS trim removes the full WhiteSpace + LineTerminator set,
        // including U+FEFF (which Rust is_whitespace keeps).
        for ch in [
            '\u{0009}', '\u{000a}', '\u{000b}', '\u{000c}', '\u{000d}', '\u{0020}', '\u{00a0}',
            '\u{1680}', '\u{2000}', '\u{200a}', '\u{2028}', '\u{2029}', '\u{202f}', '\u{205f}',
            '\u{3000}', '\u{feff}',
        ] {
            let text = format!("{ch}abc{ch}");
            assert_eq!(js_trim(&text), "abc", "U+{:04X}", ch as u32);
            assert_eq!(notification_search(Some(&text)), "abc", "U+{:04X}", ch as u32);
        }
        // JS trim keeps U+0085 NEL and U+200B (which Rust is_whitespace
        // would trim the former of).
        for ch in ['\u{0085}', '\u{200b}'] {
            let text = format!("{ch}abc{ch}");
            assert_eq!(js_trim(&text), text, "U+{:04X}", ch as u32);
            assert_eq!(notification_search(Some(&text)), text, "U+{:04X}", ch as u32);
        }
        assert_eq!(notification_search(Some("\u{0085}abc\u{0085}")), "\u{0085}abc\u{0085}");
        assert_eq!(notification_search(Some("\u{feff}abc\u{feff}")), "abc");
    }

    #[test]
    fn people_search_uses_js_trim_and_the_utf16_window() {
        // JS trim: U+FEFF is removed, U+0085 is kept.
        assert_eq!(people_search(Some("\u{feff} \u{0085}Ada\u{0085} \u{feff}")), "\u{0085}Ada\u{0085}");
        assert_eq!(people_search(Some("\u{feff}Ada\u{feff}")), "Ada");
        assert_eq!(people_search(None), "");
        // The 160 bound counts UTF-16 code units like JS slice(0, 160):
        // 160 astral characters (320 units) are cut to 80, and a split
        // surrogate reads back as U+FFFD.
        assert_eq!(people_search(Some(&"😀".repeat(160))), "😀".repeat(80));
        assert_eq!(people_search(Some(&"😀".repeat(80))), "😀".repeat(80));
        let split = format!("{}😀tail", "x".repeat(159));
        assert_eq!(people_search(Some(&split)), format!("{}�", "x".repeat(159)));
        assert_eq!(people_search(Some(&"u".repeat(200))), "u".repeat(160));
    }

    #[tokio::test]
    async fn notifications_and_people_forward_the_js_trimmed_searches() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(make_target(backend.clone()));
        let response = read_notifications(
            State(st.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                search: Some("\u{0085}needle\u{0085}".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(exact(response).await.0, StatusCode::OK);
        let response = read_people(
            State(st),
            Path("acme".into()),
            Query(InboxQuery {
                q: Some("\u{feff}\u{0085}Ada\u{0085}\u{feff}".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(exact(response).await.0, StatusCode::OK);
        assert_eq!(
            backend.details.lock().unwrap().as_slice(),
            [
                format!(
                    "notifications|view={:?}|category={:?}|search={:?}|cursor={:?}|limit={}",
                    None::<String>,
                    None::<String>,
                    "\u{0085}needle\u{0085}",
                    None::<String>,
                    30
                ),
                format!("people|q={:?}", "\u{0085}Ada\u{0085}"),
            ]
        );
    }

    #[tokio::test]
    async fn invalid_filters_are_rejected_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        for query in [
            InboxQuery {
                category: Some("bogus".into()),
                ..query()
            },
            InboxQuery {
                limit: Some("0".into()),
                ..query()
            },
            InboxQuery {
                limit: Some("101".into()),
                ..query()
            },
            InboxQuery {
                cursor: Some("x".repeat(crate::public::inbox::MAX_INBOX_CURSOR_LENGTH + 1)),
                ..query()
            },
        ] {
            let response = read_notifications(
                State(state.clone()),
                Path("acme".into()),
                Query(query),
                get_request(),
            )
            .await;
            assert_eq!(body(response).await.0, StatusCode::UNPROCESSABLE_ENTITY);
        }
        assert!(backend.reads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn notices_people_and_owner_denials_pass_through() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(make_target(backend.clone()));
        let response = read_notice(
            State(state.clone()),
            Path(("acme".into(), "notice-1".into())),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(value["data"]["id"], "notice-1");
        let response = read_notice(
            State(state.clone()),
            Path(("acme".into(), "missing".into())),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(value["error"]["code"], "NOTICE_NOT_FOUND");
        assert_eq!(value["error"]["message"], "Notice unavailable.");
        let response = read_people(
            State(state),
            Path("acme".into()),
            Query(InboxQuery {
                q: Some("User".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(body(response).await.0, StatusCode::OK);

        let denied = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Forbidden,
                "MEMBERSHIP_REQUIRED",
                "denied",
            )),
            ..FakeBackend::default()
        });
        let response = read_notices(
            State(state_target(denied)),
            Path("acme".into()),
            get_request(),
        )
        .await;
        let (status, value) = body(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(value["error"]["code"], "MEMBERSHIP_REQUIRED");
    }

    fn state_target(backend: Arc<FakeBackend>) -> Arc<InboxHttpState> {
        state(make_target(backend))
    }

    async fn exact(response: Response) -> (StatusCode, Vec<u8>) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    fn error_triple(error: &BusinessError) -> (FailureKind, &'static str, &'static str) {
        (error.kind, error.code, error.message)
    }

    #[tokio::test]
    async fn success_routes_pin_exact_bytes_and_security_headers() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(make_target(backend.clone()));
        let response = read_summary(State(st.clone()), Path("acme".into()), get_request()).await;
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response.headers().get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(
            exact(response).await,
            (
                StatusCode::OK,
                br#"{"data":{"categories":{"calendar":0,"mention":2,"notice":0,"system":0,"work":0},"unread":2}}"#.to_vec()
            )
        );

        let response = read_notifications(
            State(st.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                category: Some("mention".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::OK,
                br#"{"data":{"hasMore":true,"items":[{"archivedAt":null,"category":"mention","createdAt":5,"eventId":"event-1","href":"/feed","id":"delivery-1","message":"You were mentioned","readAt":null,"source":null,"sourceId":"comment-1","sourceType":"social_comment"}],"nextCursor":"cursor-1"}}"#.to_vec()
            )
        );

        let response = read_notices(State(st.clone()), Path("acme".into()), get_request()).await;
        assert_eq!(
            exact(response).await,
            (StatusCode::OK, br#"{"data":[]}"#.to_vec())
        );

        let response = read_people(
            State(st.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                q: Some("User".into()),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::OK,
                br#"{"data":[{"id":"user-1","name":"User"}]}"#.to_vec()
            )
        );

        let response = read_notice(
            State(st),
            Path(("acme".into(), "notice-1".into())),
            get_request(),
        )
        .await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::OK,
                br#"{"data":{"acceptedCount":1,"id":"notice-1"}}"#.to_vec()
            )
        );
    }

    #[tokio::test]
    async fn errors_pin_exact_status_and_bytes_and_skip_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(make_target(backend.clone()));
        let not_found = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_vec();

        // Unknown slug, unknown host and missing host all collapse to the
        // same 404 (`missing()`), matching the retained handler's 404 shape.
        let response = read_summary(State(st.clone()), Path("other".into()), get_request()).await;
        assert_eq!(exact(response).await, (StatusCode::NOT_FOUND, not_found.clone()));

        let mut wrong_host = get_request();
        wrong_host
            .headers_mut()
            .insert("host", "other.example.test".parse().unwrap());
        let response = read_summary(State(st.clone()), Path("acme".into()), wrong_host).await;
        assert_eq!(exact(response).await, (StatusCode::NOT_FOUND, not_found.clone()));

        let no_host = Request::builder()
            .method("GET")
            .body(Body::empty())
            .unwrap();
        let response = read_summary(State(st.clone()), Path("acme".into()), no_host).await;
        assert_eq!(exact(response).await, (StatusCode::NOT_FOUND, not_found));

        // Duplicate host header is a 422 request-shape error.
        let duplicate = Request::builder()
            .method("GET")
            .header("host", "acme.example.test")
            .header("host", "acme.example.test")
            .body(Body::empty())
            .unwrap();
        let response = read_summary(State(st.clone()), Path("acme".into()), duplicate).await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                br#"{"error":{"code":"COLLABORATION_REQUEST_INVALID","message":"Use one unambiguous request header value."}}"#.to_vec()
            )
        );

        // Missing notice: same code/message as the retained TS proxy.
        let response = read_notice(
            State(st.clone()),
            Path(("acme".into(), "missing".into())),
            get_request(),
        )
        .await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::NOT_FOUND,
                br#"{"error":{"code":"NOTICE_NOT_FOUND","message":"Notice unavailable."}}"#.to_vec()
            )
        );

        for (query, expected) in [
            (
                InboxQuery {
                    category: Some("bogus".into()),
                    ..query()
                },
                br#"{"error":{"code":"INBOX_CATEGORY_INVALID","message":"Choose a valid Inbox category."}}"#.to_vec(),
            ),
            (
                InboxQuery {
                    limit: Some("0".into()),
                    ..query()
                },
                br#"{"error":{"code":"INBOX_LIMIT_INVALID","message":"Choose a smaller page."}}"#.to_vec(),
            ),
            (
                InboxQuery {
                    limit: Some("101".into()),
                    ..query()
                },
                br#"{"error":{"code":"INBOX_LIMIT_INVALID","message":"Choose a smaller page."}}"#.to_vec(),
            ),
            (
                InboxQuery {
                    limit: Some("abc".into()),
                    ..query()
                },
                br#"{"error":{"code":"INBOX_LIMIT_INVALID","message":"Choose a smaller page."}}"#.to_vec(),
            ),
            (
                InboxQuery {
                    view: Some("v".repeat(41)),
                    ..query()
                },
                br#"{"error":{"code":"INBOX_VIEW_INVALID","message":"Shorten the Inbox selection."}}"#.to_vec(),
            ),
            (
                InboxQuery {
                    cursor: Some("x".repeat(crate::public::inbox::MAX_INBOX_CURSOR_LENGTH + 1)),
                    ..query()
                },
                br#"{"error":{"code":"INVALID_CURSOR","message":"Restart the Inbox list."}}"#.to_vec(),
            ),
        ] {
            let response = read_notifications(
                State(st.clone()),
                Path("acme".into()),
                Query(query),
                get_request(),
            )
            .await;
            assert_eq!(
                exact(response).await,
                (StatusCode::UNPROCESSABLE_ENTITY, expected)
            );
        }
        // Only the notice read above reached the backend; every rejection
        // above was decided by this router.
        assert_eq!(backend.reads.lock().unwrap().len(), 1);

        let denied = Arc::new(FakeBackend {
            failure: Some(BusinessError::new(
                FailureKind::Forbidden,
                "MEMBERSHIP_REQUIRED",
                "denied",
            )),
            ..FakeBackend::default()
        });
        let response = read_notices(
            State(state_target(denied)),
            Path("acme".into()),
            get_request(),
        )
        .await;
        assert_eq!(
            exact(response).await,
            (
                StatusCode::FORBIDDEN,
                br#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"denied"}}"#.to_vec()
            )
        );
    }

    #[test]
    fn filter_helpers_pin_exact_codes_messages_and_bounds() {
        assert_eq!(
            error_triple(&category(Some("bogus")).unwrap_err()),
            (
                FailureKind::InvalidInput,
                "INBOX_CATEGORY_INVALID",
                "Choose a valid Inbox category."
            )
        );
        assert_eq!(category(None).unwrap(), None);
        assert_eq!(category(Some("")).unwrap(), None);
        for valid in ["work", "calendar", "mention", "notice", "system"] {
            assert_eq!(category(Some(valid)).unwrap(), Some(valid.to_owned()));
        }

        assert_eq!(read_limit(None).unwrap(), DEFAULT_PAGE);
        assert_eq!(read_limit(Some("1")).unwrap(), 1);
        assert_eq!(read_limit(Some("100")).unwrap(), 100);
        for invalid in ["0", "101", "abc", "", "-1", " 30"] {
            assert_eq!(
                error_triple(&read_limit(Some(invalid)).unwrap_err()),
                (
                    FailureKind::InvalidInput,
                    "INBOX_LIMIT_INVALID",
                    "Choose a smaller page."
                ),
                "{invalid:?}"
            );
        }

        assert_eq!(
            error_triple(&bounded_text(Some(&"v".repeat(41)), 40, "INBOX_VIEW_INVALID").unwrap_err()),
            (
                FailureKind::InvalidInput,
                "INBOX_VIEW_INVALID",
                "Shorten the Inbox selection."
            )
        );
        assert_eq!(
            bounded_text(Some(&"v".repeat(40)), 40, "INBOX_VIEW_INVALID").unwrap(),
            Some("v".repeat(40))
        );

        assert_eq!(
            error_triple(&missing()),
            (FailureKind::NotFound, "NOT_FOUND", "Not found.")
        );
    }

    #[test]
    fn configuration_errors_pin_exact_code_message_and_kind() {
        let expected = (
            FailureKind::InvalidInput,
            "INBOX_HTTP_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        let backend = Arc::new(FakeBackend::default());
        let mut bad_origin = make_target(backend.clone());
        bad_origin.origin = "http://acme.example.test".into();
        assert_eq!(
            error_triple(&inbox_router(vec![bad_origin]).unwrap_err()),
            expected
        );
        let mut empty_host = make_target(backend.clone());
        empty_host.host = String::new();
        assert_eq!(
            error_triple(&inbox_router(vec![empty_host]).unwrap_err()),
            expected
        );
        let mut empty_slug = make_target(backend.clone());
        empty_slug.holding_slug = String::new();
        assert_eq!(
            error_triple(&inbox_router(vec![empty_slug]).unwrap_err()),
            expected
        );
        assert_eq!(
            error_triple(
                &inbox_router(vec![make_target(backend.clone()), make_target(backend)])
                    .unwrap_err()
            ),
            expected
        );
    }

    #[tokio::test]
    async fn notifications_and_people_forward_the_normalized_filters() {
        let backend = Arc::new(FakeBackend::default());
        let st = state(make_target(backend.clone()));
        let response = read_notifications(
            State(st.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                view: Some("all".into()),
                category: Some("".into()),
                search: Some("  mentioned  ".into()),
                cursor: Some(String::new()),
                limit: None,
                q: None,
            }),
            get_request(),
        )
        .await;
        assert_eq!(exact(response).await.0, StatusCode::OK);
        let response = read_notifications(
            State(st.clone()),
            Path("acme".into()),
            Query(InboxQuery {
                view: Some("unread".into()),
                category: Some("work".into()),
                search: None,
                cursor: Some("cursor-1".into()),
                limit: Some("7".into()),
                q: None,
            }),
            get_request(),
        )
        .await;
        assert_eq!(exact(response).await.0, StatusCode::OK);

        let long = format!("  {}  ", "u".repeat(200));
        let response = read_people(
            State(st),
            Path("acme".into()),
            Query(InboxQuery {
                q: Some(long),
                ..query()
            }),
            get_request(),
        )
        .await;
        assert_eq!(exact(response).await.0, StatusCode::OK);

        assert_eq!(
            backend.details.lock().unwrap().as_slice(),
            [
                r#"notifications|view=Some("all")|category=None|search="mentioned"|cursor=None|limit=30"#
                    .to_owned(),
                r#"notifications|view=Some("unread")|category=Some("work")|search=""|cursor=Some("cursor-1")|limit=7"#
                    .to_owned(),
                format!("people|q={:?}", "u".repeat(160)),
            ]
        );
    }
}
