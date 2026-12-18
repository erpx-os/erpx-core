use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_apps_product_ui::calendar::{CalendarPage, Milestone};
use erpx_apps_product_ui::compose::{
    POST_UNCERTAIN_LINE, PostIntent, audience_label, default_audience, post_draft, post_locked,
    same_post_intent,
};
use erpx_apps_product_ui::port::{
    AppsError, AppsPort, CommentPage, Fut, HttpAppsPort, MenuFieldDef, MenuFieldKind, Notice,
    NoticeAudience, NoticePage, Notification, NotificationCategory, NotificationPage,
    NotificationStateReceipt, NotificationView, Post, PostAudience, PostPage, PostStateReceipt,
    PostedComment, PostedNotice, PostedPost, PublishedMenu, PublishedMenuPage, SubmittedMenu,
};
use erpx_apps_product_ui::screens::{
    ACTION_UNCERTAIN_LINE, COMMENT_UNCERTAIN_LINE, CommentIntent, FIELD_BLOCKED, MenuIntent,
    NOTICE_UNCERTAIN_LINE, NOTIFICATION_UNCERTAIN_LINE, NoticeIntent, NotificationStateIntent,
    PostActionIntent, PostActionKind, UNCERTAIN_LINE, action_locked, action_notice,
    build_values, bump_notice_revision, comment_draft, comment_locked, count_after,
    default_notice_audience, error_line, field_errors, follow_label, held_uncertain,
    join_notifications, latch_after, notice_audience_label, notice_draft, notice_locked,
    notice_revision_of, notice_rows, notification_rows, notification_state_line,
    notifications_cursor, parse_field, post_rows, reaction_label, reply_escape_clears, retryable,
    same_action_intent, same_comment_intent, same_menu_intent, same_notice_intent,
    same_notification_intent, state_locked,
};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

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

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
    post_reply: Arc<Option<Result<(u16, String), String>>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
            post_reply: Arc::new(None),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
            post_reply: Arc::new(None),
        }
    }

    fn postable(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err("get is not used by writes".to_owned())),
            post_reply: Arc::new(Some(Ok((status, body.to_owned())))),
        }
    }

    fn post_unavailable(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err("get is not used by writes".to_owned())),
            post_reply: Arc::new(Some(Err(message.to_owned()))),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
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
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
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
        match self.post_reply.as_ref() {
            Some(Ok((status, reply_body))) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Some(Err(message)) => Err(message.clone()),
            None => Err("post is not used by reads".to_owned()),
        }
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
        match self.post_reply.as_ref() {
            Some(Ok((status, reply_body))) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Some(Err(message)) => Err(message.clone()),
            None => Err("patch is not used by reads".to_owned()),
        }
    }
}

struct Mock {
    posts: Vec<Post>,
    notices: Vec<Notice>,
    notifications: Vec<Notification>,
    fail: Option<AppsError>,
    act: bool,
}

impl Mock {
    fn sample() -> Self {
        Self {
            posts: vec![
                Post {
                    id: "post1".to_owned(),
                    kind: "post".to_owned(),
                    author_name: "Ada".to_owned(),
                    body: "Hello holding".to_owned(),
                    audience: "holding".to_owned(),
                    comment_count: 3,
                    appreciation_count: 2,
                    appreciated: true,
                    followed: false,
                    created_at: 10,
                },
                Post {
                    id: "post2".to_owned(),
                    kind: "milestone".to_owned(),
                    author_name: "Bo".to_owned(),
                    body: "Shipped".to_owned(),
                    audience: "branch".to_owned(),
                    comment_count: 0,
                    appreciation_count: 0,
                    appreciated: false,
                    followed: true,
                    created_at: 20,
                },
            ],
            notices: vec![Notice {
                id: "notice1".to_owned(),
                title: "Road closure".to_owned(),
                body: "Gate B closed".to_owned(),
                accepted: 12,
                delivered: 12,
                created_at: 30,
            }],
            notifications: vec![
                Notification {
                    id: "n1".to_owned(),
                    event_id: "e1".to_owned(),
                    category: "work".to_owned(),
                    message: "Gate B closed".to_owned(),
                    href: None,
                    created_at: 200,
                    read_at: None,
                    archived_at: None,
                    source_type: "task".to_owned(),
                    source_id: "t1".to_owned(),
                },
                Notification {
                    id: "n2".to_owned(),
                    event_id: "e2".to_owned(),
                    category: "notice".to_owned(),
                    message: "Road closure".to_owned(),
                    href: Some("/holdings/acme/home".to_owned()),
                    created_at: 100,
                    read_at: Some(150),
                    archived_at: None,
                    source_type: "notice".to_owned(),
                    source_id: "nt1".to_owned(),
                },
            ],
            fail: None,
            act: true,
        }
    }
}

impl AppsPort for Mock {
    fn list_posts<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, PostPage> {
        let page = PostPage {
            items: self.posts.clone(),
            next_cursor: None,
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_post<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Post>> {
        let found = self.posts.iter().find(|post| post.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_notices<'a>(&'a self) -> Fut<'a, NoticePage> {
        let page = NoticePage {
            items: self.notices.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_notice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Notice>> {
        let found = self.notices.iter().find(|notice| notice.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_published_menu<'a>(&'a self, _menu_id: &'a str) -> Fut<'a, Option<PublishedMenu>> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(None),
            }
        })
    }

    fn list_published_menus<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PublishedMenuPage {
                    items: Vec::new(),
                    next_cursor: None,
                }),
            }
        })
    }

    fn list_post_comments<'a>(
        &'a self,
        _post_id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, CommentPage> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CommentPage {
                    items: Vec::new(),
                    next_cursor: None,
                }),
            }
        })
    }

    fn list_milestones<'a>(&'a self, tag: Option<&'a str>) -> Fut<'a, CalendarPage> {
        let milestones: Vec<Milestone> = self
            .posts
            .iter()
            .filter(|post| post.kind == "milestone" && tag.is_none_or(|tag| post.kind == tag))
            .map(|post| Milestone {
                id: post.id.clone(),
                kind: post.kind.clone(),
                author_name: post.author_name.clone(),
                body: post.body.clone(),
                audience_label: post.audience.clone(),
                comment_count: post.comment_count,
                created_at: post.created_at,
            })
            .collect();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalendarPage {
                    milestones,
                    source_only: false,
                }),
            }
        })
    }

    fn publish_post<'a>(
        &'a self,
        _body: &'a str,
        _audience: PostAudience,
        _key: &'a str,
    ) -> Fut<'a, PostedPost> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostedPost {
                    id: "post-new".to_owned(),
                    version: 1,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn publish_notice<'a>(
        &'a self,
        _title: &'a str,
        _body: &'a str,
        _audience: NoticeAudience,
        _audience_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostedNotice {
                    id: "notice-new".to_owned(),
                    recipient_count: 3,
                }),
            }
        })
    }

    fn list_notifications<'a>(
        &'a self,
        view: NotificationView,
        category: Option<NotificationCategory>,
        search: Option<&'a str>,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, NotificationPage> {
        let needle = search.unwrap_or_default().trim().to_lowercase();
        let items: Vec<Notification> = self
            .notifications
            .iter()
            .filter(|item| view == NotificationView::All || item.read_at.is_none())
            .filter(|item| category.is_none_or(|picked| item.category == picked.as_str()))
            .filter(|item| needle.is_empty() || item.message.to_lowercase().contains(&needle))
            .cloned()
            .collect();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(NotificationPage {
                    items,
                    next_cursor: None,
                }),
            }
        })
    }

    fn set_notification_state<'a>(
        &'a self,
        id: &'a str,
        read: Option<bool>,
        archived: Option<bool>,
        _key: &'a str,
    ) -> Fut<'a, NotificationStateReceipt> {
        let fail = self.fail.clone();
        let receipt = NotificationStateReceipt {
            id: id.to_owned(),
            read_at: if read == Some(true) { Some(111) } else { None },
            archived_at: if archived == Some(true) { Some(222) } else { None },
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(receipt),
            }
        })
    }

    fn publish_comment<'a>(
        &'a self,
        _post_id: &'a str,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PostedComment> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostedComment {
                    id: "comment-new".to_owned(),
                    version: 1,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn publish_comment_reply<'a>(
        &'a self,
        _post_id: &'a str,
        _parent_comment_id: &'a str,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, PostedComment> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostedComment {
                    id: "comment-new".to_owned(),
                    version: 1,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn set_post_reaction<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        _key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        let fail = self.fail.clone();
        let id = post_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostStateReceipt {
                    id,
                    version: 1,
                    status: if active { "active" } else { "inactive" }.to_owned(),
                }),
            }
        })
    }

    fn set_post_follow<'a>(
        &'a self,
        post_id: &'a str,
        active: bool,
        _key: &'a str,
    ) -> Fut<'a, PostStateReceipt> {
        let fail = self.fail.clone();
        let id = post_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostStateReceipt {
                    id,
                    version: 1,
                    status: if active { "followed" } else { "unfollowed" }.to_owned(),
                }),
            }
        })
    }

    fn submit_menu<'a>(
        &'a self,
        menu_id: &'a str,
        expected_version: i64,
        _values: &'a BTreeMap<String, Value>,
        _key: &'a str,
    ) -> Fut<'a, SubmittedMenu> {
        let fail = self.fail.clone();
        let menu_id = menu_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(SubmittedMenu {
                    menu_id,
                    company_id: "co1".to_owned(),
                    version: expected_version,
                    collection: "ext_new".to_owned(),
                }),
            }
        })
    }

    fn company_audience(&self) -> Option<String> {
        self.act.then(|| "co1".to_owned())
    }

    fn branch_audience(&self) -> Option<String> {
        self.act.then(|| "bkk".to_owned())
    }

    fn department_audience(&self) -> Option<String> {
        self.act.then(|| "ops".to_owned())
    }
}

#[test]
fn mock_post_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_posts(None)).expect("post page");
    let rows = post_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Ada");
    assert_eq!(rows[0].sub, "post · holding");
    assert_eq!(rows[0].meta, "3 comments");
    let found = run(mock.get_post("post2")).expect("post read");
    assert_eq!(found.map(|post| post.body), Some("Shipped".to_owned()));
    let absent = run(mock.get_post("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_notice_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_notices()).expect("notice page");
    let rows = notice_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Road closure");
    assert_eq!(rows[0].sub, "12 accepted");
    assert_eq!(rows[0].meta, "12 delivered");
    let found = run(mock.get_notice("notice1")).expect("notice read");
    assert_eq!(found.map(|notice| notice.body), Some("Gate B closed".to_owned()));
    let absent = run(mock.get_notice("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn empty_pages_have_no_rows() {
    let posts = PostPage {
        items: Vec::new(),
        next_cursor: None,
    };
    let notices = NoticePage { items: Vec::new() };
    assert!(post_rows(&posts).is_empty());
    assert!(notice_rows(&notices).is_empty());
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&AppsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&AppsError::Unauthorized));
    assert_eq!(
        error_line(&AppsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&AppsError::NotFound));
    assert_eq!(
        error_line(&AppsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&AppsError::Unavailable("down".to_owned())));
    assert!(!retryable(&AppsError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(AppsError::Unavailable("down".to_owned()));
    let err = run(mock.list_posts(None)).expect_err("page must fail");
    assert_eq!(err, AppsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpAppsPort<Rec> {
    HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_posts_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_posts(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed?cursor=cur%2F1"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_posts_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"nextCursor":"cur2","hasMore":true},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_posts(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let post = &page.items[0];
    assert_eq!(post.id, "post1");
    assert_eq!(post.kind, "post");
    assert_eq!(post.author_name, "Ada");
    assert_eq!(post.body, "Hello");
    assert_eq!(post.audience, "Holding");
    assert_eq!(post.comment_count, 3);
    assert_eq!(post.appreciation_count, 2);
    assert!(post.appreciated);
    assert!(!post.followed);
    assert_eq!(post.created_at, 10);
}

#[test]
fn http_list_notices_parse_array() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"notice1","title":"Road closure","accepted_count":12,"created_at":30,"delivered_count":9}],"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_notices()).expect("page");
    assert_eq!(page.items.len(), 1);
    let notice = &page.items[0];
    assert_eq!(notice.id, "notice1");
    assert_eq!(notice.title, "Road closure");
    assert_eq!(notice.accepted, 12);
    assert_eq!(notice.delivered, 9);
    assert_eq!(notice.created_at, 30);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices"
    );
}

#[test]
fn http_get_post_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"post1","kind":"post","author_name":"Ada","body":"Hello","audienceLabel":"Everyone in the company","commentCount":3,"appreciationCount":5,"appreciated":false,"followed":true,"created_at":10},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_post("post1")).expect("post");
    let post = got.expect("some post");
    assert_eq!(post.id, "post1");
    assert_eq!(post.kind, "post");
    assert_eq!(post.author_name, "Ada");
    assert_eq!(post.body, "Hello");
    assert_eq!(post.audience, "Everyone in the company");
    assert_eq!(post.comment_count, 3);
    assert_eq!(post.appreciation_count, 5);
    assert!(!post.appreciated);
    assert!(post.followed);
    assert_eq!(post.created_at, 10);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post1"
    );
}

#[test]
fn http_get_notice_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"notice1","title":"Road closure","body":"Gate B closed","recipient_count":12,"created_at":30,"acceptedCount":12,"completedCount":12},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_notice("notice1")).expect("notice");
    let notice = got.expect("some notice");
    assert_eq!(notice.body, "Gate B closed");
    assert_eq!(notice.accepted, 12);
    assert_eq!(notice.delivered, 12);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices/notice1"
    );
}

#[test]
fn http_get_published_menu_by_id_semantics() {
    let rec = Rec::new(
        200,
        r#"{"data":{"definition":{"id":"shift-record","companyId":"company","title":"Shift record","version":2,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]}}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_published_menu("shift-record")).expect("menu read");
    let menu = got.expect("some menu");
    assert_eq!(menu.id, "shift-record");
    assert_eq!(menu.version, 2);
    assert_eq!(menu.collection, "ext_shift_records");
    assert_eq!(menu.fields.len(), 1);
    assert_eq!(menu.fields[0].name, "note");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/published"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MENU_PUBLISHED_NOT_FOUND","message":"No published supplementary menu exists for this menu."}}"#,
    ));
    assert_eq!(run(port.get_published_menu("missing")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_published_menu("shift-record")).expect_err("generic 404 must fail");
    assert_eq!(err, AppsError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_published_menu("shift-record")).expect_err("denied must fail");
    assert_eq!(err, AppsError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_published_menu("shift-record")).expect_err("transport must fail");
    assert_eq!(
        err,
        AppsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"definition":{"id":"other-record","companyId":"company","title":"Other","version":1,"state":"published","storage":{"collection":"ext_shift_records"},"fields":[{"name":"note","label":"Note","kind":"text","required":true,"extensionField":"shift.note"}]}}}"#,
    ));
    let err = run(port.get_published_menu("shift-record")).expect_err("mismatch must fail");
    assert_eq!(
        err,
        AppsError::Unavailable("published menu id mismatch".to_owned())
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_posts(None)).expect_err("must be unauthorized");
    assert_eq!(err, AppsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    ));
    let err = run(port.get_notice("notice1")).expect_err("must be unauthorized");
    assert_eq!(err, AppsError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"POST_NOT_FOUND","message":"The update is unavailable in this work scope."}}"#,
    ));
    assert_eq!(run(port.get_post("post9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOTICE_NOT_FOUND","message":"Notice unavailable."}}"#,
    ));
    assert_eq!(run(port.get_notice("notice9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_post("post9")).expect_err("generic 404 must fail");
    assert_eq!(err, AppsError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_notice("notice9")).expect_err("generic 404 must fail");
    assert_eq!(err, AppsError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_notices()).expect_err("list 404 must fail");
    assert_eq!(err, AppsError::NotFound);
}

fn unavailable<T>(result: Result<T, AppsError>) -> bool {
    matches!(result, Err(AppsError::Unavailable(_)))
}

#[test]
fn http_list_posts_malformed_replies_are_unavailable() {
    let cases = [
        r#"{"data":{}}"#,
        r#"{"data":{"items":{},"nextCursor":null,"hasMore":false}}"#,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorId":"u1","body":"Hello","audience":"Holding","commentCount":3,"createdAt":10}],"nextCursor":null,"hasMore":false}}"#,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorName":"Ada","body":"Hello","audience":"Holding","createdAt":10}],"nextCursor":null,"hasMore":false}}"#,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"createdAt":10}],"nextCursor":null,"hasMore":false}}"#,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":-1,"appreciated":true,"followed":false,"createdAt":10}],"nextCursor":null,"hasMore":false}}"#,
        r#"{"data":{"items":[],"nextCursor":7,"hasMore":true}}"#,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":true}}"#,
        r#"{"data":[{"id":"post1"}]}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert!(
            unavailable(run(port.list_posts(None))),
            "must be unavailable: {body}"
        );
    }
}

#[test]
fn http_list_notices_malformed_replies_are_unavailable() {
    let cases = [
        r#"{"data":{"items":[]}}"#,
        r#"{"data":[{"id":"notice1","accepted_count":12,"created_at":30,"delivered_count":9}]}"#,
        r#"{"data":[{"id":"notice1","title":"Road closure","accepted_count":12,"created_at":30}]}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert!(
            unavailable(run(port.list_notices())),
            "must be unavailable: {body}"
        );
    }
}

#[test]
fn http_get_post_malformed_replies_are_unavailable() {
    let cases = [
        r#"{"data":{"posts":[{"id":"post1","kind":"post","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"createdAt":10}]}}"#,
        r#"{"data":{"id":"post1","kind":"post","author_name":"Ada","body":"Hello","commentCount":3,"created_at":10}}"#,
        r#"{"data":{"id":"post1","kind":"post","authorName":"Ada","body":"Hello","audienceLabel":"Everyone in the company","commentCount":3,"created_at":10}}"#,
        r#"{"data":{"id":"other","kind":"post","author_name":"Ada","body":"Hello","audienceLabel":"Everyone in the company","commentCount":3,"created_at":10}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert!(
            unavailable(run(port.get_post("post1"))),
            "must be unavailable: {body}"
        );
    }
}

#[test]
fn http_get_notice_malformed_replies_are_unavailable() {
    let cases = [
        r#"{"data":{"id":"notice1","title":"Road closure","acceptedCount":12,"completedCount":12,"created_at":30}}"#,
        r#"{"data":{"id":"notice1","body":"Gate B closed","acceptedCount":12,"completedCount":12,"created_at":30}}"#,
        r#"{"data":{"id":"other","title":"Road closure","body":"Gate B closed","acceptedCount":12,"completedCount":12,"created_at":30}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert!(
            unavailable(run(port.get_notice("notice1"))),
            "must be unavailable: {body}"
        );
    }
}

#[test]
fn http_detail_denied_and_transport_are_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"COLLABORATION_SCOPE_REQUIRED","message":"Choose the current authorized Company workspace."}}"#,
    ));
    let err = run(port.get_post("post1")).expect_err("denied post must fail");
    assert_eq!(err, AppsError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_post("post1")).expect_err("transport post must fail");
    assert_eq!(
        err,
        AppsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"COLLABORATION_UNAVAILABLE","message":"The Collaboration service is unavailable."}}"#,
    ));
    let err = run(port.get_notice("notice1")).expect_err("server notice must fail");
    assert_eq!(
        err,
        AppsError::Unavailable("The Collaboration service is unavailable.".to_owned())
    );
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_notices()).expect_err("must be unavailable");
    assert_eq!(
        err,
        AppsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FEED_READ_UNAVAILABLE","message":"The feed is unavailable."}}"#,
    ));
    let err = run(port.list_posts(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        AppsError::Unavailable("The feed is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_posts(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        AppsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_post("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        AppsError::Invalid("post id is required".to_owned())
    );
    let err = run(port.get_notice("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        AppsError::Invalid("notice id is required".to_owned())
    );
}

#[test]
fn mock_record_kinds_derive_from_fixture_stores() {
    let mock = Mock::sample();
    assert_eq!(run(mock.get_published_menu("shift-record")), Ok(None));
    let menus = run(mock.list_published_menus(None)).expect("menu page");
    assert!(menus.items.is_empty());
    assert_eq!(menus.next_cursor, None);
    let comments = run(mock.list_post_comments("post1", None)).expect("comment page");
    assert!(comments.items.is_empty());
    assert_eq!(comments.next_cursor, None);
    let page = run(mock.list_milestones(None)).expect("milestone page");
    assert!(!page.source_only);
    assert_eq!(page.milestones.len(), 1);
    assert_eq!(page.milestones[0].id, "post2");
    assert_eq!(page.milestones[0].kind, "milestone");
    assert_eq!(page.milestones[0].body, "Shipped");
    assert_eq!(page.milestones[0].audience_label, "branch");
    let tagged = run(mock.list_milestones(Some("ops"))).expect("tagged page");
    assert!(tagged.milestones.is_empty());

    let mut failing = Mock::sample();
    failing.fail = Some(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.get_published_menu("shift-record")),
        Err(AppsError::Unavailable("down".to_owned()))
    );
    assert_eq!(
        run(failing.list_milestones(None)),
        Err(AppsError::Unavailable("down".to_owned()))
    );
}

#[test]
fn notice_draft_trims_and_bounds_by_utf16() {
    assert_eq!(
        notice_draft("  Hi  ", " Body "),
        Ok(("Hi".to_owned(), "Body".to_owned()))
    );
    assert!(notice_draft("  ", "Body").is_err());
    assert!(notice_draft("Title", "  ").is_err());
    assert!(notice_draft(&"x".repeat(161), "Body").is_err());
    assert!(notice_draft("Title", &"x".repeat(5001)).is_err());
    assert!(notice_draft(&"\u{1f600}".repeat(81), "Body").is_err());
    assert!(notice_draft(&"\u{1f600}".repeat(80), "Body").is_ok());
    assert!(notice_draft("Title", &"\u{1f600}".repeat(2501)).is_err());
    assert!(notice_draft("Title", &"\u{1f600}".repeat(2500)).is_ok());
}

#[test]
fn notice_audience_defaults_to_first_available_scope() {
    assert_eq!(
        default_notice_audience(Some("c"), Some("b"), Some("d")),
        Some(NoticeAudience::Company)
    );
    assert_eq!(
        default_notice_audience(None, Some("b"), Some("d")),
        Some(NoticeAudience::Branch)
    );
    assert_eq!(
        default_notice_audience(None, None, Some("d")),
        Some(NoticeAudience::Department)
    );
    assert_eq!(default_notice_audience(None, None, None), None);
    assert_eq!(NoticeAudience::Company.as_str(), "company");
    assert_eq!(NoticeAudience::Branch.as_str(), "branch");
    assert_eq!(NoticeAudience::Department.as_str(), "department");
    assert_eq!(
        notice_audience_label(NoticeAudience::Department),
        "your department"
    );
}

#[test]
fn notice_locked_holds_only_uncertain_outcomes_with_the_same_key() {
    let held = NoticeIntent {
        title: "Hi".to_owned(),
        body: "Body".to_owned(),
        audience: NoticeAudience::Branch,
        audience_id: "b-1".to_owned(),
    };
    let down = AppsError::Unavailable("down".to_owned());
    assert!(notice_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(notice_locked(Some(&held), "key-0001", None, true));
    assert!(!notice_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!notice_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!notice_locked(Some(&held), "", Some(&down), true));
    assert!(!notice_locked(None, "key-0001", Some(&down), true));
    assert!(same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Branch,
        "b-1"
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Company,
        "b-1"
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Changed",
        NoticeAudience::Branch,
        "b-1"
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Branch,
        "b-2"
    ));
}

#[test]
fn post_action_helpers_track_state_counts_and_locks() {
    assert_eq!(count_after(2, false, true), 3);
    assert_eq!(count_after(2, true, false), 1);
    assert_eq!(count_after(0, true, false), 0);
    assert_eq!(count_after(2, true, true), 2);
    assert_eq!(count_after(2, false, false), 2);
    assert_eq!(reaction_label(false), "Appreciate");
    assert_eq!(reaction_label(true), "Appreciated");
    assert_eq!(follow_label(false), "Follow");
    assert_eq!(follow_label(true), "Following");
    assert_eq!(
        action_notice(PostActionKind::Appreciate, true),
        "Appreciation added."
    );
    assert_eq!(
        action_notice(PostActionKind::Appreciate, false),
        "Appreciation removed."
    );
    assert_eq!(
        action_notice(PostActionKind::Follow, true),
        "Following this post."
    );
    assert_eq!(
        action_notice(PostActionKind::Follow, false),
        "Unfollowed this post."
    );
    let held = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Appreciate,
        active: true,
    };
    assert!(same_action_intent(
        &held,
        "post1",
        PostActionKind::Appreciate,
        true
    ));
    assert!(!same_action_intent(
        &held,
        "post1",
        PostActionKind::Appreciate,
        false
    ));
    assert!(!same_action_intent(
        &held,
        "post1",
        PostActionKind::Follow,
        true
    ));
    assert!(!same_action_intent(
        &held,
        "post2",
        PostActionKind::Appreciate,
        true
    ));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(action_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(action_locked(Some(&held), "key-0001", None, true));
    assert!(!action_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!action_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!action_locked(Some(&held), "", Some(&down), true));
    assert!(!action_locked(None, "key-0001", Some(&down), true));
}

#[test]
fn notice_revision_bumps_only_its_own_stamp() {
    let mut map: BTreeMap<String, u64> = BTreeMap::new();
    assert_eq!(notice_revision_of(&map, "acme\u{1f}one"), 0);
    bump_notice_revision(&mut map, "acme\u{1f}one");
    assert_eq!(notice_revision_of(&map, "acme\u{1f}one"), 1);
    assert_eq!(notice_revision_of(&map, "acme\u{1f}two"), 0);
    bump_notice_revision(&mut map, "acme\u{1f}one");
    assert_eq!(notice_revision_of(&map, "acme\u{1f}one"), 2);
}

fn sent_body(calls: &[(String, String, Vec<(String, String)>)]) -> Value {
    serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
        .expect("json body")
}

#[test]
fn http_publish_post_with_context_headers_and_receipt() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_post(
        "  Hello holding  ",
        PostAudience::Holding,
        "key-00000001",
    ))
    .expect("posted post");
    assert_eq!(done.id, "post-1");
    assert_eq!(done.version, 1);
    assert_eq!(done.status, "published");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/feed");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
    assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent = sent_body(&calls);
    assert_eq!(sent["body"], "Hello holding");
    assert_eq!(sent["audience"], "holding");
}

#[test]
fn http_publish_post_role_forbidden_is_not_success() {
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your current role cannot share with the whole company."}}"#,
    );
    let port = http(rec);
    let err = run(port.publish_post(
        "Hello",
        PostAudience::Holding,
        "key-00000001",
    ))
    .expect_err("role denial must fail");
    assert_eq!(
        err,
        AppsError::Forbidden(
            "Your current role cannot share with the whole company.".to_owned()
        )
    );
}

#[test]
fn http_publish_notice_shape_and_generic_denied() {
    let rec = Rec::postable(
        201,
        r#"{"data":{"id":"notice-1","recipientCount":12}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_notice(
        "Road closure",
        "Gate B closed",
        NoticeAudience::Company,
        "co1",
        "key-00000001",
    ))
    .expect("posted notice");
    assert_eq!(done.id, "notice-1");
    assert_eq!(done.recipient_count, 12);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notices"
    );
    let sent = sent_body(&calls);
    assert_eq!(sent["title"], "Road closure");
    assert_eq!(sent["audience"]["kind"], "company");
    assert_eq!(sent["audience"]["id"], "co1");
    let denied = Rec::postable(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let port = http(denied);
    let err = run(port.publish_notice(
        "Road closure",
        "Gate B closed",
        NoticeAudience::Company,
        "co1",
        "key-00000001",
    ))
    .expect_err("generic denial must fail");
    assert_eq!(err, AppsError::Unauthorized);
}

#[test]
fn http_comment_reply_and_post_state_receipts() {
    let rec = Rec::postable(
        201,
        r#"{"data":{"id":"c9","version":1,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_comment_reply("post1", "c1", "Thanks", "key-00000001"))
        .expect("posted reply");
    assert_eq!(done.id, "c9");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post1/comments"
    );
    let sent = sent_body(&calls);
    assert_eq!(sent["body"], "Thanks");
    assert_eq!(sent["parentCommentId"], "c1");

    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":2,"status":"active"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.set_post_reaction("post1", true, "key-00000001"))
        .expect("reaction receipt");
    assert_eq!(done.status, "active");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/reactions"
    );
    assert_eq!(sent_body(&calls)["active"], true);

    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":2,"status":"unfollowed"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.set_post_follow("post1", false, "key-00000001"))
        .expect("follow receipt");
    assert_eq!(done.status, "unfollowed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/follows"
    );
    assert_eq!(sent_body(&calls)["active"], false);
}

#[test]
fn http_submit_menu_receipt_with_context() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"}}}"#,
    );
    let port = http(rec.clone());
    let mut values = BTreeMap::new();
    values.insert("note".to_owned(), Value::String("ok".to_owned()));
    let done = run(port.submit_menu("shift-record", 2, &values, "key-00000001"))
        .expect("submission receipt");
    assert_eq!(done.menu_id, "shift-record");
    assert_eq!(done.company_id, "company");
    assert_eq!(done.version, 2);
    assert_eq!(done.collection, "ext_shift_records");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/agent/supplementary-menus/shift-record/submissions");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let sent = sent_body(&calls);
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["values"]["note"], "ok");
}

#[test]
fn http_writes_fail_locally_or_unavailable_without_success() {
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.publish_post("   ", PostAudience::Holding, "key-00000001")),
        Err(AppsError::Invalid("post text is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice(
            "Road closure",
            "Gate B closed",
            NoticeAudience::Company,
            "co1",
            "short",
        )),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    let values = BTreeMap::new();
    assert_eq!(
        run(port.submit_menu("shift-record", 0, &values, "key-00000001")),
        Err(AppsError::Invalid(
            "published menu version is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.publish_comment("post1", "Hi", "key-00000001")),
        Err(AppsError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn mock_writes_receipts_failures_and_scope_gate() {
    let mock = Mock::sample();
    assert!(mock.in_scope());
    assert_eq!(
        run(mock.publish_post("Hi", PostAudience::Holding, "key-00000001"))
            .expect("post")
            .status,
        "published"
    );
    assert_eq!(
        run(mock.publish_notice(
            "Road closure",
            "Gate B closed",
            NoticeAudience::Company,
            "co1",
            "key-00000001",
        ))
        .expect("notice")
        .recipient_count,
        3
    );
    assert_eq!(
        run(mock.publish_comment("post1", "Hi", "key-00000001"))
            .expect("comment")
            .id,
        "comment-new"
    );
    assert_eq!(
        run(mock.publish_comment_reply("post1", "c1", "Thanks", "key-00000001"))
            .expect("reply")
            .id,
        "comment-new"
    );
    assert_eq!(
        run(mock.set_post_reaction("post1", true, "key-00000001"))
            .expect("reaction")
            .status,
        "active"
    );
    assert_eq!(
        run(mock.set_post_reaction("post1", false, "key-00000001"))
            .expect("reaction off")
            .status,
        "inactive"
    );
    assert_eq!(
        run(mock.set_post_follow("post1", true, "key-00000001"))
            .expect("follow")
            .status,
        "followed"
    );
    let mut values = BTreeMap::new();
    values.insert("note".to_owned(), Value::String("ok".to_owned()));
    assert_eq!(
        run(mock.submit_menu("shift-record", 2, &values, "key-00000001"))
            .expect("submission")
            .version,
        2
    );
    let mut failing = Mock::sample();
    failing.fail = Some(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.publish_post("Hi", PostAudience::Holding, "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
    assert_eq!(
        run(failing.set_post_reaction("post1", true, "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
    let mut blind = Mock::sample();
    blind.act = false;
    assert!(!blind.in_scope());
    let plain = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![],
        Rec::new(200, "{}"),
    );
    assert!(!plain.in_scope());
    assert!(http(Rec::new(200, "{}")).in_scope());
}

#[test]
fn mock_notification_filters_and_state_receipts() {
    let mock = Mock::sample();
    let unread = run(mock.list_notifications(
        NotificationView::Unread,
        None,
        None,
        None,
    ))
    .expect("unread page");
    let rows = notification_rows(&unread);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Gate B closed");
    assert_eq!(rows[0].sub, "work");
    assert_eq!(rows[0].meta, "Unread");
    let notices = run(mock.list_notifications(
        NotificationView::All,
        Some(NotificationCategory::Notice),
        None,
        None,
    ))
    .expect("notice page");
    assert_eq!(notices.items.len(), 1);
    assert_eq!(notices.items[0].read_at, Some(150));
    let searched = run(mock.list_notifications(
        NotificationView::All,
        None,
        Some("gate"),
        None,
    ))
    .expect("search page");
    assert_eq!(searched.items.len(), 1);
    assert_eq!(searched.items[0].id, "n1");
    let joined = join_notifications(vec![unread, notices]);
    assert_eq!(joined.items.len(), 2);
    assert_eq!(notifications_cursor(None, &joined), None);
    let receipt = run(mock.set_notification_state("n1", Some(true), None, "key-00000001"))
        .expect("read receipt");
    assert_eq!(receipt.read_at, Some(111));
    assert_eq!(receipt.archived_at, None);
    let receipt = run(mock.set_notification_state("n1", None, Some(true), "key-00000001"))
        .expect("archive receipt");
    assert_eq!(receipt.archived_at, Some(222));
    assert_eq!(notification_state_line(Some(true), None), "Marked read.");
    assert_eq!(
        notification_state_line(None, Some(true)),
        "Notification archived."
    );
    let held = NotificationStateIntent {
        id: "n1".to_owned(),
        read: Some(true),
        archived: None,
    };
    assert!(same_notification_intent(&held, "n1", Some(true), None));
    assert!(state_locked(
        Some(&held),
        "key-00000001",
        Some(&AppsError::Unavailable("down".to_owned())),
        false
    ));
    let mut failing = Mock::sample();
    failing.fail = Some(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.set_notification_state("n1", Some(true), None, "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
}

#[test]
fn http_notification_list_and_state_use_recording_transport() {
    let body = r#"{"data":{"items":[{"id":"n1","eventId":"e1","category":"work","message":"Gate B closed","href":null,"createdAt":200,"readAt":null,"archivedAt":null,"sourceType":"task","sourceId":"t1"}],"hasMore":false,"nextCursor":null}}"#;
    let rec = Rec::new(200, body);
    let calls = rec.clone();
    let port = http(rec);
    let page = run(port.list_notifications(
        NotificationView::Unread,
        Some(NotificationCategory::Work),
        Some("gate"),
        None,
    ))
    .expect("http notification page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].category, "work");
    let logged = calls.calls();
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].0, "GET");
    assert_eq!(
        logged[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications?view=unread&limit=100&category=work&search=gate"
    );
    let rec = Rec::postable(200, r#"{"data":{"id":"n1","readAt":111,"archivedAt":null}}"#);
    let calls = rec.clone();
    let port = http(rec);
    let receipt = run(port.set_notification_state("n1", Some(true), None, "key-00000001"))
        .expect("http read receipt");
    assert_eq!(receipt.read_at, Some(111));
    let logged = calls.calls();
    assert_eq!(logged.len(), 1);
    assert!(logged[0].0.contains("\"read\":true"));
    assert_eq!(
        logged[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications/n1/state"
    );
    assert_eq!(
        logged[0]
            .2
            .iter()
            .filter(|(name, value)| name == "idempotency-key" && value == "key-00000001")
            .count(),
        1
    );
    assert_eq!(
        logged[0]
            .2
            .iter()
            .filter(|(name, value)| name == "origin" && value == "http://127.0.0.1:4100")
            .count(),
        1
    );
}

fn failing_mock(error: AppsError) -> Mock {
    let mut mock = Mock::sample();
    mock.fail = Some(error);
    mock
}

fn menu_field(name: &str, kind: MenuFieldKind) -> MenuFieldDef {
    MenuFieldDef {
        name: name.to_owned(),
        label: name.to_owned(),
        kind,
        required: false,
        min_length: None,
        max_length: None,
        min_value: None,
        max_value: None,
        default: None,
        audience: Vec::new(),
    }
}

fn menu_form() -> PublishedMenu {
    let mut note = menu_field("note", MenuFieldKind::Text);
    note.required = true;
    note.min_length = Some(2);
    note.max_length = Some(9);
    let mut hours = menu_field("hours", MenuFieldKind::Number);
    hours.min_value = Some(0);
    hours.max_value = Some(24);
    hours.default = Some(Value::from(4));
    let mut amount = menu_field("amount", MenuFieldKind::Money);
    amount.default = Some(Value::from(150));
    let mut reviewed = menu_field("reviewed", MenuFieldKind::Boolean);
    reviewed.default = Some(Value::Bool(true));
    let mut starts = menu_field("starts_on", MenuFieldKind::Date);
    starts.required = true;
    PublishedMenu {
        id: "shift-record".to_owned(),
        title: "Shift record".to_owned(),
        version: 2,
        collection: "ext_shift_records".to_owned(),
        fields: vec![note, hours, amount, reviewed, starts],
    }
}

fn menu_values() -> BTreeMap<String, Value> {
    let mut values = BTreeMap::new();
    values.insert("note".to_owned(), Value::String("ok".to_owned()));
    values
}

#[test]
fn write_post_draft_lock_and_intent_matrix() {
    assert_eq!(post_draft("  hello  "), Ok("hello".to_owned()));
    assert_eq!(post_draft("   "), Err("Write a post first.".to_owned()));
    assert_eq!(post_draft(""), Err("Write a post first.".to_owned()));
    assert_eq!(
        post_draft(&"x".repeat(3001)),
        Err("Keep posts under 3,000 characters.".to_owned())
    );
    assert!(post_draft(&"\u{1f600}".repeat(3000)).is_ok());
    assert!(post_draft(&"\u{1f600}".repeat(3001)).is_err());
    assert_eq!(default_audience(true), PostAudience::Branch);
    assert_eq!(default_audience(false), PostAudience::Holding);
    assert_eq!(audience_label(PostAudience::Holding), "the whole company");
    assert_eq!(audience_label(PostAudience::Branch), "your branch");
    let held = PostIntent {
        body: "hello".to_owned(),
        audience: PostAudience::Branch,
    };
    assert!(same_post_intent(&held, "hello", PostAudience::Branch));
    assert!(!same_post_intent(&held, "hello", PostAudience::Holding));
    assert!(!same_post_intent(&held, "changed", PostAudience::Branch));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(post_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(post_locked(Some(&held), "key-0001", None, true));
    assert!(!post_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!post_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!post_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!post_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::NotFound),
        false
    ));
    assert!(!post_locked(Some(&held), "", Some(&down), true));
    assert!(!post_locked(None, "key-0001", Some(&down), true));
    assert!(POST_UNCERTAIN_LINE.contains("Result unknown"));
    assert!(POST_UNCERTAIN_LINE.contains("same reference"));
    assert!(POST_UNCERTAIN_LINE.contains("locked"));
}

#[test]
fn write_post_http_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(200, r#"{"data":{"id":"p1","version":1,"status":"published"}}"#);
    let port = http(rec.clone());
    assert_eq!(
        run(port.publish_post(&"x".repeat(3001), PostAudience::Branch, "key-00000001")),
        Err(AppsError::Invalid("post text is too long".to_owned()))
    );
    assert_eq!(
        run(port.publish_post("Hello", PostAudience::Branch, "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::postable(200, "{}");
    let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.publish_post("Hello", PostAudience::Holding, "key-00000001")),
        Err(AppsError::Invalid("holding slug is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let held = PostIntent {
        body: "Hello".to_owned(),
        audience: PostAudience::Holding,
    };
    let forbidden = AppsError::Forbidden("role denied".to_owned());
    assert!(!post_locked(Some(&held), "key-0001", Some(&forbidden), false));
    assert!(!latch_after(false, Some(&forbidden), false));
    assert!(!latch_after(true, Some(&forbidden), false));
    assert_eq!(error_line(&forbidden), "role denied");
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.publish_post("Hello", PostAudience::Holding, "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(post_locked(Some(&held), "key-0001", Some(&err), false));
    assert!(latch_after(false, Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"draft"}}"#,
    ));
    assert_eq!(
        run(port.publish_post("Hello", PostAudience::Branch, "key-00000001")),
        Err(AppsError::Unavailable("malformed post receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.publish_post("Hi", PostAudience::Branch, "key-00000001")),
        Err(AppsError::Unavailable("down".to_owned()))
    );
}

#[test]
fn write_comment_draft_lock_and_reply_intent_matrix() {
    assert_eq!(comment_draft("  hello  "), Ok("hello".to_owned()));
    assert_eq!(
        comment_draft("   "),
        Err("Write a comment first.".to_owned())
    );
    assert_eq!(comment_draft(""), Err("Write a comment first.".to_owned()));
    assert_eq!(
        comment_draft(&"x".repeat(24_001)),
        Err("Keep comments shorter than that.".to_owned())
    );
    assert!(comment_draft(&"x".repeat(24_000)).is_ok());
    let held = CommentIntent {
        post_id: "post1".to_owned(),
        body: "hello".to_owned(),
        parent_comment_id: None,
    };
    assert!(same_comment_intent(&held, "post1", "hello", None));
    assert!(!same_comment_intent(&held, "post2", "hello", None));
    assert!(!same_comment_intent(&held, "post1", "changed", None));
    assert!(!same_comment_intent(&held, "post1", "hello", Some("c1")));
    let reply = CommentIntent {
        post_id: "post1".to_owned(),
        body: "hello".to_owned(),
        parent_comment_id: Some("c1".to_owned()),
    };
    assert!(same_comment_intent(&reply, "post1", "hello", Some("c1")));
    assert!(!same_comment_intent(&reply, "post1", "hello", None));
    assert!(!same_comment_intent(&reply, "post1", "hello", Some("c2")));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(comment_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(comment_locked(Some(&reply), "key-0001", None, true));
    assert!(!comment_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!comment_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!comment_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!comment_locked(Some(&held), "", Some(&down), true));
    assert!(!comment_locked(None, "key-0001", Some(&down), true));
    assert!(reply_escape_clears(true, false, false));
    assert!(!reply_escape_clears(false, false, false));
    assert!(!reply_escape_clears(true, true, false));
    assert!(!reply_escape_clears(true, false, true));
    assert!(COMMENT_UNCERTAIN_LINE.contains("Result unknown"));
    assert!(COMMENT_UNCERTAIN_LINE.contains("same reference"));
    assert!(COMMENT_UNCERTAIN_LINE.contains("locked"));
}

#[test]
fn write_comment_http_success_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(
        201,
        r#"{"data":{"id":"c9","version":1,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_comment("post1", "  Hello there  ", "key-00000001"))
        .expect("posted comment");
    assert_eq!(done.id, "c9");
    assert_eq!(done.version, 1);
    assert_eq!(done.status, "published");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post1/comments"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
    let sent = sent_body(&calls);
    assert_eq!(sent["body"], "Hello there");
    assert!(sent.get("parentCommentId").is_none());
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.publish_comment("post1", "   ", "key-00000001")),
        Err(AppsError::Invalid("comment text is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_comment("post1", &"x".repeat(24_001), "key-00000001")),
        Err(AppsError::Invalid("comment text is too long".to_owned()))
    );
    assert_eq!(
        run(port.publish_comment("post1", "Hi", "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert_eq!(
        run(port.publish_comment("", "Hi", "key-00000001")),
        Err(AppsError::Invalid("post id is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let held = CommentIntent {
        post_id: "post1".to_owned(),
        body: "Hi".to_owned(),
        parent_comment_id: None,
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot comment here."}}"#,
    ));
    let err = run(port.publish_comment("post1", "Hi", "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot comment here.".to_owned())
    );
    assert!(!comment_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.publish_comment("post1", "Hi", "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(comment_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"c9","version":1,"status":"draft"}}"#,
    ));
    assert_eq!(
        run(port.publish_comment("post1", "Hi", "key-00000001")),
        Err(AppsError::Unavailable("malformed comment receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.publish_comment("post1", "Hi", "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
}

#[test]
fn write_comment_reply_http_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.publish_comment_reply("post1", "", "Thanks", "key-00000001")),
        Err(AppsError::Invalid(
            "a valid parent comment is required".to_owned()
        ))
    );
    assert_eq!(
        run(port.publish_comment_reply("post1", &"x".repeat(181), "Thanks", "key-00000001")),
        Err(AppsError::Invalid(
            "a valid parent comment is required".to_owned()
        ))
    );
    assert_eq!(
        run(port.publish_comment_reply("post1", "c1", "   ", "key-00000001")),
        Err(AppsError::Invalid("comment text is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_comment_reply("", "c1", "Thanks", "key-00000001")),
        Err(AppsError::Invalid("post id is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let held = CommentIntent {
        post_id: "post1".to_owned(),
        body: "Thanks".to_owned(),
        parent_comment_id: Some("c1".to_owned()),
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot reply here."}}"#,
    ));
    let err = run(port.publish_comment_reply("post1", "c1", "Thanks", "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot reply here.".to_owned())
    );
    assert!(!comment_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.publish_comment_reply("post1", "c1", "Thanks", "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(comment_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        201,
        r#"{"data":{"id":"c9","version":0,"status":"published"}}"#,
    ));
    assert_eq!(
        run(port.publish_comment_reply("post1", "c1", "Thanks", "key-00000001")),
        Err(AppsError::Unavailable("malformed comment receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.publish_comment_reply("post1", "c1", "Thanks", "key-00000001")),
        Err(AppsError::Unavailable("down".to_owned()))
    );
}

#[test]
fn write_post_action_follow_intent_and_lock_matrix() {
    let held = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Follow,
        active: false,
    };
    assert!(same_action_intent(
        &held,
        "post1",
        PostActionKind::Follow,
        false
    ));
    assert!(!same_action_intent(
        &held,
        "post1",
        PostActionKind::Follow,
        true
    ));
    assert!(!same_action_intent(
        &held,
        "post1",
        PostActionKind::Appreciate,
        false
    ));
    assert!(!same_action_intent(
        &held,
        "post2",
        PostActionKind::Follow,
        false
    ));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(action_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(action_locked(Some(&held), "key-0001", None, true));
    assert!(!action_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!action_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!action_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::NotFound),
        false
    ));
    assert!(!action_locked(Some(&held), "", Some(&down), true));
    assert!(!action_locked(None, "key-0001", Some(&down), true));
    assert!(ACTION_UNCERTAIN_LINE.contains("Result unknown"));
    assert!(ACTION_UNCERTAIN_LINE.contains("same reference"));
    assert!(ACTION_UNCERTAIN_LINE.contains("locked"));
}

#[test]
fn write_reaction_http_off_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":2,"status":"inactive"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.set_post_reaction("post1", false, "key-00000001"))
        .expect("reaction off receipt");
    assert_eq!(done.id, "post1");
    assert_eq!(done.status, "inactive");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/reactions"
    );
    assert_eq!(sent_body(&calls)["active"], false);
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.set_post_reaction("", true, "key-00000001")),
        Err(AppsError::Invalid("post id is required".to_owned()))
    );
    assert_eq!(
        run(port.set_post_reaction("post1", true, "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let held = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Appreciate,
        active: true,
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this post."}}"#,
    ));
    let err = run(port.set_post_reaction("post1", true, "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot change this post.".to_owned())
    );
    assert!(!action_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.set_post_reaction("post1", true, "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(action_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":2,"status":"inactive"}}"#,
    ));
    assert_eq!(
        run(port.set_post_reaction("post1", true, "key-00000001")),
        Err(AppsError::Unavailable("malformed post state receipt".to_owned()))
    );
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"other","version":2,"status":"active"}}"#,
    ));
    assert_eq!(
        run(port.set_post_reaction("post1", true, "key-00000001")),
        Err(AppsError::Unavailable("malformed post state receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.set_post_reaction("post1", true, "key-00000001")),
        Err(AppsError::Unavailable("down".to_owned()))
    );
}

#[test]
fn write_follow_http_on_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":2,"status":"followed"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.set_post_follow("post1", true, "key-00000001")).expect("follow receipt");
    assert_eq!(done.status, "followed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/follows"
    );
    assert_eq!(sent_body(&calls)["active"], true);
    let mock = Mock::sample();
    assert_eq!(
        run(mock.set_post_follow("post1", false, "key-00000001"))
            .expect("mock unfollow")
            .status,
        "unfollowed"
    );
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.set_post_follow("", true, "key-00000001")),
        Err(AppsError::Invalid("post id is required".to_owned()))
    );
    assert_eq!(
        run(port.set_post_follow("post1", true, "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let held = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Follow,
        active: true,
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot follow this post."}}"#,
    ));
    let err = run(port.set_post_follow("post1", true, "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot follow this post.".to_owned())
    );
    assert!(!action_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.set_post_follow("post1", true, "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(action_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"other","version":2,"status":"followed"}}"#,
    ));
    assert_eq!(
        run(port.set_post_follow("post1", true, "key-00000001")),
        Err(AppsError::Unavailable("malformed post state receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.set_post_follow("post1", true, "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
}

#[test]
fn write_notice_local_validation_and_lock_matrix() {
    assert_eq!(
        notice_draft("  ", "Body"),
        Err("Write a notice title first.".to_owned())
    );
    assert_eq!(
        notice_draft("Title", "  "),
        Err("Write a notice body first.".to_owned())
    );
    assert_eq!(
        notice_draft(&"x".repeat(161), "Body"),
        Err("Keep notice titles under 160 characters.".to_owned())
    );
    assert_eq!(
        notice_draft("Title", &"x".repeat(5001)),
        Err("Keep notice bodies under 5,000 characters.".to_owned())
    );
    assert_eq!(
        notice_audience_label(NoticeAudience::Company),
        "the whole company"
    );
    assert_eq!(notice_audience_label(NoticeAudience::Branch), "your branch");
    let held = NoticeIntent {
        title: "Hi".to_owned(),
        body: "Body".to_owned(),
        audience: NoticeAudience::Branch,
        audience_id: "b-1".to_owned(),
    };
    assert!(!same_notice_intent(
        &held,
        "Changed title",
        "Body",
        NoticeAudience::Branch,
        "b-1"
    ));
    assert!(!notice_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!notice_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::NotFound),
        false
    ));
    assert!(!notice_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Unauthorized),
        false
    ));
    assert!(NOTICE_UNCERTAIN_LINE.contains("Result unknown"));
    assert!(NOTICE_UNCERTAIN_LINE.contains("same reference"));
    assert!(NOTICE_UNCERTAIN_LINE.contains("locked"));
}

#[test]
fn write_notice_http_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(201, r#"{"data":{"id":"notice-1","recipientCount":3}}"#);
    let port = http(rec.clone());
    let done = run(port.publish_notice(
        "  Road closure  ",
        "  Gate B closed  ",
        NoticeAudience::Branch,
        "bkk",
        "key-00000001",
    ))
    .expect("posted branch notice");
    assert_eq!(done.id, "notice-1");
    assert_eq!(done.recipient_count, 3);
    let calls = rec.calls();
    let sent = sent_body(&calls);
    assert_eq!(sent["title"], "Road closure");
    assert_eq!(sent["body"], "Gate B closed");
    assert_eq!(sent["audience"]["kind"], "branch");
    assert_eq!(sent["audience"]["id"], "bkk");
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    let bad_title = "x".repeat(161);
    let bad_body = "x".repeat(5001);
    let bad_audience = "x".repeat(161);
    assert_eq!(
        run(port.publish_notice("  ", "Body", NoticeAudience::Company, "co1", "key-00000001")),
        Err(AppsError::Invalid("notice title is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice(&bad_title, "Body", NoticeAudience::Company, "co1", "key-00000001")),
        Err(AppsError::Invalid("notice title is too long".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice("Title", "  ", NoticeAudience::Company, "co1", "key-00000001")),
        Err(AppsError::Invalid("notice body is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice("Title", &bad_body, NoticeAudience::Company, "co1", "key-00000001")),
        Err(AppsError::Invalid("notice body is too long".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice("Title", "Body", NoticeAudience::Company, "", "key-00000001")),
        Err(AppsError::Invalid("notice audience is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice("Title", "Body", NoticeAudience::Company, &bad_audience, "key-00000001")),
        Err(AppsError::Invalid("notice audience is required".to_owned()))
    );
    assert_eq!(
        run(port.publish_notice("Title", "Body", NoticeAudience::Department, "ops", "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let held = NoticeIntent {
        title: "Title".to_owned(),
        body: "Body".to_owned(),
        audience: NoticeAudience::Company,
        audience_id: "co1".to_owned(),
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot send company notices."}}"#,
    ));
    let err = run(port.publish_notice(
        "Title",
        "Body",
        NoticeAudience::Company,
        "co1",
        "key-00000001",
    ))
    .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot send company notices.".to_owned())
    );
    assert!(!notice_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.publish_notice(
        "Title",
        "Body",
        NoticeAudience::Company,
        "co1",
        "key-00000001",
    ))
    .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(notice_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        201,
        r#"{"data":{"id":"notice-1","recipientCount":-1}}"#,
    ));
    assert_eq!(
        run(port.publish_notice(
            "Title",
            "Body",
            NoticeAudience::Company,
            "co1",
            "key-00000001",
        )),
        Err(AppsError::Unavailable("malformed notice receipt".to_owned()))
    );
    let failing = failing_mock(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.publish_notice(
            "Title",
            "Body",
            NoticeAudience::Company,
            "co1",
            "key-00000001",
        )),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
}

#[test]
fn write_notification_state_lock_and_intent_matrix() {
    let held = NotificationStateIntent {
        id: "n1".to_owned(),
        read: Some(true),
        archived: None,
    };
    assert!(same_notification_intent(&held, "n1", Some(true), None));
    assert!(!same_notification_intent(&held, "n2", Some(true), None));
    assert!(!same_notification_intent(&held, "n1", Some(false), None));
    assert!(!same_notification_intent(&held, "n1", None, Some(true)));
    assert!(!same_notification_intent(&held, "n1", Some(true), Some(true)));
    let archived = NotificationStateIntent {
        id: "n1".to_owned(),
        read: None,
        archived: Some(true),
    };
    assert!(same_notification_intent(&archived, "n1", None, Some(true)));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(state_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(state_locked(Some(&archived), "key-0001", None, true));
    assert!(!state_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!state_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!state_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!state_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::NotFound),
        false
    ));
    assert!(!state_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Unauthorized),
        false
    ));
    assert!(!state_locked(Some(&held), "", Some(&down), true));
    assert!(!state_locked(None, "key-0001", Some(&down), true));
    assert_eq!(
        notification_state_line(Some(true), Some(true)),
        "Notification archived."
    );
    assert_eq!(
        notification_state_line(Some(false), None),
        "Notification updated."
    );
    assert_eq!(
        notification_state_line(None, None),
        "Notification updated."
    );
    assert_eq!(
        notification_state_line(Some(false), Some(false)),
        "Notification updated."
    );
    assert!(NOTIFICATION_UNCERTAIN_LINE.contains("Result unknown"));
    assert!(NOTIFICATION_UNCERTAIN_LINE.contains("same reference"));
    assert!(NOTIFICATION_UNCERTAIN_LINE.contains("locked"));
}

#[test]
fn write_notification_state_http_archive_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"n1","readAt":null,"archivedAt":222}}"#,
    );
    let port = http(rec.clone());
    let receipt = run(port.set_notification_state("n1", None, Some(true), "key-00000001"))
        .expect("archive receipt");
    assert_eq!(receipt.read_at, None);
    assert_eq!(receipt.archived_at, Some(222));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/inbox/notifications/n1/state"
    );
    let sent = sent_body(&calls);
    assert_eq!(sent["archived"], true);
    assert!(sent.get("read").is_none());
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"n1","readAt":111,"archivedAt":222}}"#,
    );
    let port = http(rec);
    let receipt = run(port.set_notification_state(
        "n1",
        Some(true),
        Some(true),
        "key-00000001",
    ))
    .expect("read and archive receipt");
    assert_eq!(receipt.read_at, Some(111));
    assert_eq!(receipt.archived_at, Some(222));
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.set_notification_state("", Some(true), None, "key-00000001")),
        Err(AppsError::Invalid("notification id is required".to_owned()))
    );
    assert_eq!(
        run(port.set_notification_state(&"x".repeat(181), Some(true), None, "key-00000001")),
        Err(AppsError::Invalid(
            "a valid notification is required".to_owned()
        ))
    );
    assert_eq!(
        run(port.set_notification_state("n1", None, None, "key-00000001")),
        Err(AppsError::Invalid("notification state is required".to_owned()))
    );
    assert_eq!(
        run(port.set_notification_state("n1", Some(true), None, "short")),
        Err(AppsError::Invalid(
            "a valid posting key is required".to_owned()
        ))
    );
    assert!(rec.calls().is_empty());
    let held = NotificationStateIntent {
        id: "n1".to_owned(),
        read: Some(true),
        archived: None,
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot change this notification."}}"#,
    ));
    let err = run(port.set_notification_state("n1", Some(true), None, "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot change this notification.".to_owned())
    );
    assert!(!state_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.set_notification_state("n1", Some(true), None, "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(state_locked(Some(&held), "key-0001", Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"id":"other","readAt":111,"archivedAt":null}}"#,
    ));
    assert_eq!(
        run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
        Err(AppsError::Unavailable(
            "malformed notification receipt".to_owned()
        ))
    );
    let failing = failing_mock(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.set_notification_state("n1", Some(true), None, "key-00000001")),
        Err(AppsError::Unavailable("down".to_owned()))
    );
}

#[test]
fn write_menu_form_local_validation() {
    let form = menu_form();
    assert!(!form.submit_blocked());
    assert_eq!(form.visible_fields().len(), 5);
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    texts.insert("note".to_owned(), "night".to_owned());
    texts.insert("hours".to_owned(), String::new());
    texts.insert("amount".to_owned(), "250".to_owned());
    texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
    let mut flags: BTreeMap<String, bool> = BTreeMap::new();
    flags.insert("reviewed".to_owned(), false);
    let values = build_values(&form, &texts, &flags).expect("valid values");
    assert_eq!(values["note"], Value::String("night".to_owned()));
    assert_eq!(values["amount"], Value::from(250));
    assert_eq!(values["reviewed"], Value::Bool(false));
    assert_eq!(values["starts_on"], Value::String("2028-03-01".to_owned()));
    assert!(!values.contains_key("hours"));
    assert_eq!(values.len(), 4);
    let mut seeded: BTreeMap<String, String> = BTreeMap::new();
    seeded.insert("note".to_owned(), "day".to_owned());
    seeded.insert("starts_on".to_owned(), "2028-03-01".to_owned());
    let values = build_values(&form, &seeded, &BTreeMap::new()).expect("seeded values");
    assert_eq!(values["hours"], Value::from(4));
    assert_eq!(values["amount"], Value::from(150));
    assert_eq!(values["reviewed"], Value::Bool(true));
    let empty: BTreeMap<String, String> = BTreeMap::new();
    let errors = build_values(&form, &empty, &BTreeMap::new()).expect_err("required missing");
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().any(|message| message == "note is required."));
    assert!(errors
        .iter()
        .any(|message| message == "starts_on is required."));
    let mapped = field_errors(&form, &empty, &BTreeMap::new());
    assert_eq!(mapped["note"], "note is required.");
    assert_eq!(mapped["starts_on"], "starts_on is required.");
    let hours = &form.fields[1];
    assert_eq!(parse_field(hours, "7"), Ok(Some(Value::from(7))));
    assert_eq!(
        parse_field(hours, "7.5"),
        Err("hours needs a whole number.".to_owned())
    );
    assert_eq!(
        parse_field(hours, "-1"),
        Err("hours must be at least 0.".to_owned())
    );
    assert_eq!(
        parse_field(hours, "25"),
        Err("hours must be at most 24.".to_owned())
    );
    assert_eq!(parse_field(hours, ""), Ok(None));
    let note = &form.fields[0];
    assert_eq!(
        parse_field(note, "x"),
        Err("note needs at least 2 characters.".to_owned())
    );
    assert!(parse_field(note, "bad\u{1}text").is_err());
    let starts = &form.fields[4];
    assert_eq!(
        parse_field(starts, "2028-02-29"),
        Ok(Some(Value::String("2028-02-29".to_owned())))
    );
    assert_eq!(
        parse_field(starts, "2027-02-29"),
        Err("starts_on needs a valid date as YYYY-MM-DD.".to_owned())
    );
    assert!(parse_field(starts, "01/02/2028").is_err());
    let reviewed = &form.fields[3];
    assert_eq!(
        parse_field(reviewed, "true"),
        Err("reviewed is a yes-or-no field.".to_owned())
    );
    let mut with_ghost = seeded.clone();
    with_ghost.insert("ghost".to_owned(), "boo".to_owned());
    let errors = build_values(&form, &with_ghost, &BTreeMap::new()).expect_err("unknown field");
    assert!(errors
        .iter()
        .any(|message| message == "Unknown field ghost."));
    let mut bad: BTreeMap<String, String> = BTreeMap::new();
    bad.insert("hours".to_owned(), "25".to_owned());
    bad.insert("starts_on".to_owned(), "2028-03-01".to_owned());
    let mapped = field_errors(&form, &bad, &BTreeMap::new());
    assert_eq!(mapped.len(), 2);
    assert_eq!(mapped["note"], "note is required.");
    assert_eq!(mapped["hours"], "hours must be at most 24.");
    assert!(!mapped.contains_key("starts_on"));
}

#[test]
fn write_menu_form_gated_field_blocks_without_leaking() {
    let mut form = menu_form();
    let mut gated = menu_field("pay_band", MenuFieldKind::Money);
    gated.label = "Secret pay band".to_owned();
    gated.required = true;
    gated.audience = vec!["managers".to_owned()];
    form.fields.push(gated);
    assert!(form.submit_blocked());
    assert_eq!(form.visible_fields().len(), 5);
    assert!(form.visible_fields().iter().all(|field| field.visible()));
    let mut texts: BTreeMap<String, String> = BTreeMap::new();
    texts.insert("note".to_owned(), "night".to_owned());
    texts.insert("starts_on".to_owned(), "2028-03-01".to_owned());
    texts.insert("pay_band".to_owned(), "900".to_owned());
    let errors = build_values(&form, &texts, &BTreeMap::new()).expect_err("blocked");
    assert_eq!(errors, vec![FIELD_BLOCKED.to_owned()]);
    assert!(!errors[0].contains("Secret pay band"));
    assert!(!errors[0].contains("pay_band"));
    assert!(field_errors(&form, &texts, &BTreeMap::new()).is_empty());
}

#[test]
fn write_menu_submit_http_validation_forbidden_and_unavailable() {
    let rec = Rec::postable(200, "{}");
    let port = http(rec.clone());
    let values = menu_values();
    assert_eq!(
        run(port.submit_menu("", 2, &values, "key-00000001")),
        Err(AppsError::Invalid("menu reference is required".to_owned()))
    );
    assert_eq!(
        run(port.submit_menu("shift-record", -1, &values, "key-00000001")),
        Err(AppsError::Invalid(
            "published menu version is required".to_owned()
        ))
    );
    assert_eq!(
        run(port.submit_menu("shift-record", 2, &values, "short")),
        Err(AppsError::Invalid(
            "a valid submission key is required".to_owned()
        ))
    );
    let mut many: BTreeMap<String, Value> = BTreeMap::new();
    for index in 0..101 {
        many.insert(format!("f{index}"), Value::String("x".to_owned()));
    }
    assert_eq!(
        run(port.submit_menu("shift-record", 2, &many, "key-00000001")),
        Err(AppsError::Invalid("too many submitted fields".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::postable(200, "{}");
    let port = HttpAppsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    assert_eq!(
        run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
        Err(AppsError::Invalid("holding slug is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
    let held = MenuIntent {
        menu_id: "shift-record".to_owned(),
        version: 2,
        values: menu_values(),
    };
    let port = http(Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot submit this form."}}"#,
    ));
    let err = run(port.submit_menu("shift-record", 2, &values, "key-00000001"))
        .expect_err("forbidden must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("Your role cannot submit this form.".to_owned())
    );
    assert!(!held_uncertain(Some(&held), "key-0001", Some(&err), false));
    assert!(!latch_after(false, Some(&err), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let err = run(port.submit_menu("shift-record", 2, &values, "key-00000001"))
        .expect_err("transport must fail");
    assert_eq!(err, AppsError::Unavailable("connection refused".to_owned()));
    assert!(held_uncertain(Some(&held), "key-0001", Some(&err), false));
    assert!(latch_after(false, Some(&err), false));
    let port = http(Rec::postable(
        200,
        r#"{"data":{"menuId":"shift-record","companyId":"company","version":3,"collection":"ext_shift_records"}}"#,
    ));
    assert_eq!(
        run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
        Err(AppsError::Unavailable(
            "malformed submission receipt".to_owned()
        ))
    );
    let failing = failing_mock(AppsError::Forbidden("role denied".to_owned()));
    assert_eq!(
        run(failing.submit_menu("shift-record", 2, &values, "key-00000001")),
        Err(AppsError::Forbidden("role denied".to_owned()))
    );
}

#[test]
fn write_menu_lock_and_latch_matrix() {
    let held = MenuIntent {
        menu_id: "shift-record".to_owned(),
        version: 2,
        values: menu_values(),
    };
    assert!(same_menu_intent(
        &held,
        "shift-record",
        2,
        &menu_values()
    ));
    assert!(!same_menu_intent(
        &held,
        "leave-record",
        2,
        &menu_values()
    ));
    assert!(!same_menu_intent(
        &held,
        "shift-record",
        3,
        &menu_values()
    ));
    assert!(!same_menu_intent(
        &held,
        "shift-record",
        2,
        &BTreeMap::new()
    ));
    let down = AppsError::Unavailable("lost response".to_owned());
    assert!(held_uncertain(Some(&held), "key-0001", Some(&down), false));
    assert!(held_uncertain(Some(&held), "key-0001", None, true));
    assert!(!held_uncertain(
        Some(&held),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!held_uncertain(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!held_uncertain(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!held_uncertain(
        Some(&held),
        "key-0001",
        Some(&AppsError::NotFound),
        false
    ));
    assert!(!held_uncertain(Some(&held), "", Some(&down), true));
    assert!(!held_uncertain(None, "key-0001", Some(&down), true));
    assert!(latch_after(false, Some(&down), false));
    assert!(latch_after(true, Some(&down), false));
    assert!(!latch_after(true, Some(&down), true));
    assert!(!latch_after(false, None, true));
    assert!(!latch_after(
        true,
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
    assert!(!latch_after(
        true,
        Some(&AppsError::Conflict("wait".to_owned())),
        false
    ));
    assert!(!latch_after(
        true,
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!latch_after(true, Some(&AppsError::NotFound), false));
    assert!(latch_after(true, Some(&AppsError::Unauthorized), false));
    assert!(!latch_after(false, Some(&AppsError::Unauthorized), false));
    assert!(latch_after(true, None, false));
    assert!(!latch_after(false, None, false));
    for line in [
        UNCERTAIN_LINE,
        POST_UNCERTAIN_LINE,
        COMMENT_UNCERTAIN_LINE,
        ACTION_UNCERTAIN_LINE,
        NOTICE_UNCERTAIN_LINE,
        NOTIFICATION_UNCERTAIN_LINE,
    ] {
        assert!(line.contains("Result unknown"), "{line}");
        assert!(line.contains("same reference"), "{line}");
        assert!(line.contains("locked"), "{line}");
    }
}

#[test]
fn write_mock_forbidden_and_unavailable_for_every_write() {
    for error in [
        AppsError::Forbidden("role denied".to_owned()),
        AppsError::Unavailable("down".to_owned()),
    ] {
        let mock = failing_mock(error.clone());
        assert_eq!(
            run(mock.publish_post("Hi", PostAudience::Holding, "key-00000001")),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.publish_comment("post1", "Hi", "key-00000001")),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.publish_comment_reply("post1", "c1", "Thanks", "key-00000001")),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.set_post_reaction("post1", true, "key-00000001")),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.set_post_follow("post1", true, "key-00000001")),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.publish_notice(
                "Title",
                "Body",
                NoticeAudience::Company,
                "co1",
                "key-00000001",
            )),
            Err(error.clone())
        );
        assert_eq!(
            run(mock.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(error.clone())
        );
        let values = menu_values();
        assert_eq!(
            run(mock.submit_menu("shift-record", 2, &values, "key-00000001")),
            Err(error.clone())
        );
    }
}

#[test]
fn write_http_transport_unavailable_for_every_write() {
    let down = AppsError::Unavailable("connection refused".to_owned());
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.publish_post("Hi", PostAudience::Holding, "key-00000001")),
        Err(down.clone())
    );
    let held_post = PostIntent {
        body: "Hi".to_owned(),
        audience: PostAudience::Holding,
    };
    assert!(post_locked(Some(&held_post), "key-0001", Some(&down), false));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.publish_comment("post1", "Hi", "key-00000001")),
        Err(down.clone())
    );
    let held_comment = CommentIntent {
        post_id: "post1".to_owned(),
        body: "Hi".to_owned(),
        parent_comment_id: None,
    };
    assert!(comment_locked(
        Some(&held_comment),
        "key-0001",
        Some(&down),
        false
    ));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.publish_comment_reply("post1", "c1", "Thanks", "key-00000001")),
        Err(down.clone())
    );
    let held_reply = CommentIntent {
        post_id: "post1".to_owned(),
        body: "Thanks".to_owned(),
        parent_comment_id: Some("c1".to_owned()),
    };
    assert!(comment_locked(Some(&held_reply), "key-0001", Some(&down), false));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.set_post_reaction("post1", true, "key-00000001")),
        Err(down.clone())
    );
    let held_action = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Appreciate,
        active: true,
    };
    assert!(action_locked(
        Some(&held_action),
        "key-0001",
        Some(&down),
        false
    ));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.set_post_follow("post1", true, "key-00000001")),
        Err(down.clone())
    );
    let held_follow = PostActionIntent {
        post_id: "post1".to_owned(),
        kind: PostActionKind::Follow,
        active: true,
    };
    assert!(action_locked(
        Some(&held_follow),
        "key-0001",
        Some(&down),
        false
    ));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.publish_notice(
            "Title",
            "Body",
            NoticeAudience::Company,
            "co1",
            "key-00000001",
        )),
        Err(down.clone())
    );
    let held_notice = NoticeIntent {
        title: "Title".to_owned(),
        body: "Body".to_owned(),
        audience: NoticeAudience::Company,
        audience_id: "co1".to_owned(),
    };
    assert!(notice_locked(
        Some(&held_notice),
        "key-0001",
        Some(&down),
        false
    ));
    let port = http(Rec::post_unavailable("connection refused"));
    assert_eq!(
        run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
        Err(down.clone())
    );
    let held_state = NotificationStateIntent {
        id: "n1".to_owned(),
        read: Some(true),
        archived: None,
    };
    assert!(state_locked(Some(&held_state), "key-0001", Some(&down), false));
    let port = http(Rec::post_unavailable("connection refused"));
    let values = menu_values();
    assert_eq!(
        run(port.submit_menu("shift-record", 2, &values, "key-00000001")),
        Err(down.clone())
    );
    let held_menu = MenuIntent {
        menu_id: "shift-record".to_owned(),
        version: 2,
        values: menu_values(),
    };
    assert!(held_uncertain(
        Some(&held_menu),
        "key-0001",
        Some(&down),
        false
    ));
}
