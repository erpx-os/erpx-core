use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_apps_product_ui::calendar::{Calendar, CalendarViewAt, Milestone};
use erpx_apps_product_ui::compose::PostCompose;
use erpx_apps_product_ui::port::{
    AppsError, AppsPort, Fut, MenuFieldDef, MenuFieldKind, Notice, NoticeAudience, NoticePage,
    Notification, NotificationCategory, NotificationPage, NotificationStateReceipt,
    NotificationView, Post, PostAudience, PostComment, PostPage, PostStateReceipt,
    PostedComment, PostedNotice, PostedPost, PublishedMenu, PublishedMenuPage,
    PublishedMenuSummary, SubmittedMenu,
};
use erpx_apps_product_ui::screens::{
    AppsHome, MenuForm, NoticeCompose, NoticeList, NoticeRecord, NotificationList, PostActions,
    PostComments, PostList, PostRecord,
};
use serde_json::Value;

#[derive(Clone)]
struct Port(Arc<dyn AppsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
    post: Post,
    milestones: Vec<Milestone>,
}

fn home_root(props: RootProps) -> Element {
    AppsHome(props.port.0, props.holding_slug)
}

fn post_list_root(props: RootProps) -> Element {
    PostList(props.port.0, props.holding_slug)
}

fn post_record_root(props: RootProps) -> Element {
    PostRecord(props.port.0, props.holding_slug, props.id)
}

fn post_actions_root(props: RootProps) -> Element {
    PostActions(props.port.0, props.holding_slug, props.post)
}

fn post_comments_root(props: RootProps) -> Element {
    PostComments(props.port.0, props.holding_slug, props.id, "record")
}

fn post_compose_root(props: RootProps) -> Element {
    PostCompose(props.port.0, props.holding_slug, "list")
}

fn notice_compose_root(props: RootProps) -> Element {
    NoticeCompose(props.port.0, props.holding_slug, "list")
}

fn notice_list_root(props: RootProps) -> Element {
    NoticeList(props.port.0, props.holding_slug)
}

fn notice_record_root(props: RootProps) -> Element {
    NoticeRecord(props.port.0, props.holding_slug, props.id)
}

fn notification_root(props: RootProps) -> Element {
    NotificationList(props.port.0, props.holding_slug)
}

fn menu_form_root(props: RootProps) -> Element {
    MenuForm(props.port.0, props.holding_slug)
}

fn calendar_root(props: RootProps) -> Element {
    Calendar(props.port.0, props.holding_slug, 0)
}

fn calendar_view_root(props: RootProps) -> Element {
    CalendarViewAt(props.milestones, 0)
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

fn sample_post1() -> Post {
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
    }
}

fn sample_post2() -> Post {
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
    }
}

fn sample_milestones() -> Vec<Milestone> {
    vec![Milestone {
        id: "post2".to_owned(),
        kind: "milestone".to_owned(),
        author_name: "Bo".to_owned(),
        body: "Shipped".to_owned(),
        audience_label: "branch".to_owned(),
        comment_count: 0,
        created_at: 20,
    }]
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
        post: sample_post1(),
        milestones: sample_milestones(),
    }
}

#[derive(Clone)]
struct Fake {
    posts: Vec<Post>,
    notices: Vec<Notice>,
    notifications: Vec<Notification>,
    comments: Vec<PostComment>,
    menus: Vec<PublishedMenuSummary>,
    menu: Option<PublishedMenu>,
    fail: Option<AppsError>,
    act: bool,
}

impl Fake {
    fn sample() -> Self {
        Self {
            posts: vec![sample_post1(), sample_post2()],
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
            comments: vec![
                PostComment {
                    id: "c1".to_owned(),
                    post_id: "post1".to_owned(),
                    author_name: "Ada".to_owned(),
                    body: "First comment".to_owned(),
                    created_at: 11,
                    parent_comment_id: None,
                    parent_author_name: None,
                },
                PostComment {
                    id: "c2".to_owned(),
                    post_id: "post1".to_owned(),
                    author_name: "Bo".to_owned(),
                    body: "Reply text".to_owned(),
                    created_at: 12,
                    parent_comment_id: Some("c1".to_owned()),
                    parent_author_name: Some("Ada".to_owned()),
                },
            ],
            menus: vec![PublishedMenuSummary {
                id: "shift-record".to_owned(),
                title: "Shift record".to_owned(),
                version: 2,
            }],
            menu: Some(PublishedMenu {
                id: "shift-record".to_owned(),
                title: "Shift record".to_owned(),
                version: 2,
                collection: "ext_shift_records".to_owned(),
                fields: vec![
                    MenuFieldDef {
                        name: "note".to_owned(),
                        label: "Note".to_owned(),
                        kind: MenuFieldKind::Text,
                        required: true,
                        min_length: None,
                        max_length: None,
                        min_value: None,
                        max_value: None,
                        default: None,
                        audience: Vec::new(),
                    },
                    MenuFieldDef {
                        name: "reviewed".to_owned(),
                        label: "Reviewed".to_owned(),
                        kind: MenuFieldKind::Boolean,
                        required: false,
                        min_length: None,
                        max_length: None,
                        min_value: None,
                        max_value: None,
                        default: None,
                        audience: Vec::new(),
                    },
                ],
            }),
            fail: None,
            act: true,
        }
    }

    fn failing(error: AppsError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl AppsPort for Fake {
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
        let found = self.menu.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_published_menus<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, PublishedMenuPage> {
        let page = PublishedMenuPage {
            items: self.menus.clone(),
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
                    collection: "ext_shift_records".to_owned(),
                }),
            }
        })
    }

    fn list_post_comments<'a>(
        &'a self,
        post_id: &'a str,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, erpx_apps_product_ui::port::CommentPage> {
        let items: Vec<PostComment> = self
            .comments
            .iter()
            .filter(|comment| comment.post_id == post_id)
            .cloned()
            .collect();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(erpx_apps_product_ui::port::CommentPage {
                    items,
                    next_cursor: None,
                }),
            }
        })
    }

    fn list_milestones<'a>(
        &'a self,
        _tag: Option<&'a str>,
    ) -> Fut<'a, erpx_apps_product_ui::calendar::CalendarPage> {
        let milestones: Vec<Milestone> = self
            .posts
            .iter()
            .filter(|post| post.kind == "milestone")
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
                None => Ok(erpx_apps_product_ui::calendar::CalendarPage {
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
fn apps_home_renders_tiles_rows_and_embeds() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Apps home");
    assert_has(&rendered, "Posts");
    assert_has(&rendered, "Notices");
    assert_has(&rendered, "Find and open");
    assert_has(&rendered, "Showing 3 results");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "Bo");
    assert_has(&rendered, "Road closure");
    assert_has(&rendered, "12 accepted");
    assert_has(&rendered, "12 delivered");
    assert_has(&rendered, "Share an update");
    assert_has(&rendered, "Calendar");
    assert_has(&rendered, "January 1970");
    assert_has(&rendered, "Shipped");
    assert_has(&rendered, "Notifications");
    assert_has(&rendered, "Gate B closed");
    assert_has(&rendered, "Published form");
    assert_has(&rendered, "Shift record");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn post_list_renders_rows_and_compose() {
    let rendered = render(post_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Posts");
    assert_has(&rendered, "Showing 2 posts");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "Bo");
    assert_has(&rendered, "post · holding");
    assert_has(&rendered, "milestone · branch");
    assert_has(&rendered, "3 comments");
    assert_has(&rendered, "0 comments");
    assert_has(&rendered, "Search loaded posts");
    assert_has(&rendered, "Share an update");
    assert_has(&rendered, "Post update");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn post_record_renders_detail_actions_and_comments() {
    let rendered = render(post_record_root, props(Fake::sample(), "post1"));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Post");
    assert_has(&rendered, "Author");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "Kind");
    assert_has(&rendered, "Body");
    assert_has(&rendered, "Hello holding");
    assert_has(&rendered, "Appreciated");
    assert_has(&rendered, "Follow");
    assert_has(&rendered, "2 appreciations");
    assert_has(&rendered, "Comments");
    assert_has(&rendered, "First comment");
    assert_has(&rendered, "Reply text");
    assert_has(&rendered, "Reply to Ada");
    assert_has(&rendered, "Showing 2 comments");
    assert_has(&rendered, "Post comment");
}

#[test]
fn post_actions_renders_unappreciated_and_following_labels() {
    let mut root = props(Fake::sample(), "post2");
    root.post = sample_post2();
    let rendered = render(post_actions_root, root);
    assert_has(&rendered, "Appreciate");
    assert_has(&rendered, "Following");
    assert_has(&rendered, "0 appreciations");
    assert_lacks(&rendered, "Appreciated");
}

#[test]
fn post_comments_renders_reply_rows() {
    let rendered = render(post_comments_root, props(Fake::sample(), "post1"));
    assert_has(&rendered, "Comments");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "First comment");
    assert_has(&rendered, "Bo");
    assert_has(&rendered, "Reply text");
    assert_has(&rendered, "Reply to Ada");
    assert_has(&rendered, "Showing 2 comments");
    assert_has(&rendered, "Write a comment");
    assert_has(&rendered, "Post comment");
    assert_lacks(&rendered, "No comments yet");
}

#[test]
fn post_compose_renders_audience_selector() {
    let rendered = render(post_compose_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Share an update");
    assert_has(&rendered, "Share with");
    assert_has(&rendered, "My branch");
    assert_has(&rendered, "Whole company");
    assert_has(&rendered, "Write a post");
    assert_has(&rendered, "Post update");
    assert_has(&rendered, "Branch sharing needs a branch in your work context.");
}

#[test]
fn notice_compose_renders_audience_selector() {
    let rendered = render(notice_compose_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Send a notice");
    assert_has(&rendered, "Send to");
    assert_has(&rendered, "Whole company");
    assert_has(&rendered, "My branch");
    assert_has(&rendered, "My department");
    assert_has(&rendered, "Notice title");
    assert_has(&rendered, "Notice body");
    assert_has(&rendered, "Send notice");
    assert_lacks(&rendered, "Broadcast needs a company");
}

#[test]
fn notice_list_renders_rows() {
    let rendered = render(notice_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Notices");
    assert_has(&rendered, "Road closure");
    assert_has(&rendered, "12 accepted");
    assert_has(&rendered, "12 delivered");
    assert_has(&rendered, "Showing 1 notice");
    assert_has(&rendered, "Send a notice");
    assert_has(&rendered, "Search notices");
}

#[test]
fn notice_record_renders_detail() {
    let rendered = render(notice_record_root, props(Fake::sample(), "notice1"));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Notice");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Road closure");
    assert_has(&rendered, "Body");
    assert_has(&rendered, "Gate B closed");
    assert_has(&rendered, "Accepted");
    assert_has(&rendered, "Delivered");
}

#[test]
fn notification_list_renders_unread_rows() {
    let rendered = render(notification_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Notifications");
    assert_has(&rendered, "Gate B closed");
    assert_has(&rendered, "work");
    assert_has(&rendered, "Unread");
    assert_has(&rendered, "Mark read");
    assert_has(&rendered, "Archive");
    assert_has(&rendered, "Showing 1 notification");
    assert_lacks(&rendered, "Road closure");
}

#[test]
fn menu_form_renders_available_choices() {
    let rendered = render(menu_form_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Published form");
    assert_has(&rendered, "Published form reference");
    assert_has(&rendered, "Load published form");
    assert_has(&rendered, "Available forms");
    assert_has(&rendered, "Shift record");
    assert_has(&rendered, "version 2");
    assert_has(&rendered, "shift-record");
}

#[test]
fn calendar_renders_milestone_from_port() {
    let rendered = render(calendar_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Calendar");
    assert_has(&rendered, "January 1970 — 1 milestones");
    assert_has(&rendered, "Search milestones");
    assert_has(&rendered, "Month");
    assert_has(&rendered, "Week");
    assert_has(&rendered, "Shipped");
    assert_has(&rendered, "1970-01-01 · Bo · branch");
}

#[test]
fn calendar_view_renders_given_milestones() {
    let mut root = props(Fake::sample(), "");
    root.milestones = vec![Milestone {
        id: "m2".to_owned(),
        kind: "system".to_owned(),
        author_name: "Ada".to_owned(),
        body: "Ship it".to_owned(),
        audience_label: "Everyone in the company".to_owned(),
        comment_count: 2,
        created_at: 1_704_153_600_000,
    }];
    let rendered = render(calendar_view_root, root);
    assert_has(&rendered, "Calendar");
    assert_has(&rendered, "January 2024 — 1 milestones");
    assert_has(&rendered, "Ship it");
    assert_has(&rendered, "2024-01-02 · Ada · Everyone in the company · 2 comments");
    assert_has(&rendered, "UTC+00:00");
}

#[test]
fn post_list_empty_shows_no_posts_yet() {
    let mut fake = Fake::sample();
    fake.posts = Vec::new();
    let rendered = render(post_list_root, props(fake, ""));
    assert_has(&rendered, "No posts yet");
    assert_has(&rendered, "New posts will appear here as soon as they arrive.");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn post_list_unauthorized_shows_sign_in() {
    let rendered = render(
        post_list_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Ada");
}

#[test]
fn post_record_missing_shows_not_found() {
    let rendered = render(post_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Post not found");
    assert_has(&rendered, "It may belong to another workspace, or it may no longer exist.");
    assert_lacks(&rendered, "Hello holding");
}

#[test]
fn post_record_unavailable_shows_error_message() {
    let rendered = render(
        post_record_root,
        props(
            Fake::failing(AppsError::Unavailable("down".to_owned())),
            "post1",
        ),
    );
    assert_has(&rendered, "down");
    assert_lacks(&rendered, "Hello holding");
}

#[test]
fn post_comments_empty_shows_no_comments_yet() {
    let mut fake = Fake::sample();
    fake.comments = Vec::new();
    let rendered = render(post_comments_root, props(fake, "post1"));
    assert_has(&rendered, "No comments yet");
    assert_has(&rendered, "Be the first to comment on this post.");
    assert_lacks(&rendered, "First comment");
}

#[test]
fn notice_list_empty_shows_no_notices_yet() {
    let mut fake = Fake::sample();
    fake.notices = Vec::new();
    let rendered = render(notice_list_root, props(fake, ""));
    assert_has(&rendered, "No notices yet");
    assert_has(&rendered, "New notices will appear here as soon as they arrive.");
    assert_lacks(&rendered, "12 accepted");
}

#[test]
fn notice_record_missing_shows_not_found() {
    let rendered = render(notice_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Notice not found");
    assert_lacks(&rendered, "Gate B closed");
}

#[test]
fn notification_list_empty_shows_no_notifications() {
    let mut fake = Fake::sample();
    fake.notifications = Vec::new();
    let rendered = render(notification_root, props(fake, ""));
    assert_has(&rendered, "No notifications");
    assert_has(&rendered, "Notifications will appear here as soon as they arrive.");
    assert_lacks(&rendered, "Gate B closed");
}

#[test]
fn apps_home_unauthorized_shows_sign_in() {
    let rendered = render(
        home_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "Shipped");
    assert_lacks(&rendered, "Shift record");
}

#[test]
fn calendar_unauthorized_shows_sign_in() {
    let rendered = render(
        calendar_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Calendar");
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Shipped");
}

#[test]
fn menu_form_unavailable_choices_shows_fallback() {
    let rendered = render(
        menu_form_root,
        props(Fake::failing(AppsError::Unavailable("down".to_owned())), ""),
    );
    assert_has(&rendered, "Published form");
    assert_has(
        &rendered,
        "Available forms are unavailable right now. You can still open a form by reference above.",
    );
    assert_lacks(&rendered, "Shift record");
}
