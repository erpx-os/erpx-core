use std::collections::BTreeMap;
use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_apps_product_ui::calendar::{Calendar, CalendarViewAt, Milestone};
use erpx_apps_product_ui::compose::{PostCompose, PostDraftCompose};
use erpx_apps_product_ui::events::{Announcements, Appointments, HierarchyList};
use erpx_apps_product_ui::port::{
    AppsError, AppsPort, CalAnnouncementStatus, CalAppointmentDraft, CalAppointmentStatus,
    CalDetails, CalEvent, CalHierarchy, CalNode, CalPage, CalParticipant, CalPerson, CalQuery,
    CalReceipt, CalResponse, CalScope, CalSource, ChannelsPage, ConversationOverview,
    ConversationPage, ExecutiveAppearance, ExecutiveData,
    ExecutiveDefinition, ExecutiveFilters, ExecutiveLibrary, ExecutiveReport, ExecutiveRevision,
    ExecutiveShare, ExecutiveSummary, ExecutiveWidget, Fut, HandbookAction, HandbookArticle,
    HandbookCategory, HandbookDetail,
    HandbookEditor, HandbookEditors, HandbookHistory, HandbookPage, HandbookReceipt,
    HandbookRevision, MembersPage, MenuFieldDef, MenuFieldKind, MsgChannel, MsgMessage,
    MsgPerson, MsgRoom, MsgRoomKind, MsgRoomReceipt, MsgTeam, MsgTeamReceipt, Notice,
    NoticeAudience, NoticePage, Notification, NotificationCategory, NotificationPage,
    FeedActionReceipt, NotificationStateReceipt, NotificationView, Post, PostAudience,
    PostComment, PostDraftReceipt, PostPage, PostRevision, PostStateReceipt, PostedComment,
    PostedNotice, PostedPost,
    PublishedAnnouncements, PublishedMenu, PublishedMenuPage, PublishedMenuSummary, Story,
    StoryAudience, StoryReceipt, StoryTheme, SubmittedMenu,
};
use erpx_apps_product_ui::executive::{ExecutiveList, ExecutiveRecord};
use erpx_apps_product_ui::handbook::{HandbookEditorList, HandbookList, HandbookRecord};
use erpx_apps_product_ui::messages::{Conversation, ConversationList, PeopleList, TeamScreen};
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

fn post_draft_compose_root(props: RootProps) -> Element {
    PostDraftCompose(props.port.0, props.holding_slug, "list")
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

fn handbook_list_root(props: RootProps) -> Element {
    HandbookList(props.port.0, props.holding_slug)
}

fn handbook_record_root(props: RootProps) -> Element {
    HandbookRecord(props.port.0, props.holding_slug, props.id)
}

fn handbook_editors_root(props: RootProps) -> Element {
    HandbookEditorList(props.port.0, props.holding_slug)
}

fn executive_list_root(props: RootProps) -> Element {
    ExecutiveList(props.port.0, props.holding_slug)
}

fn executive_record_root(props: RootProps) -> Element {
    ExecutiveRecord(props.port.0, props.holding_slug, props.id)
}

fn conversation_list_root(props: RootProps) -> Element {
    ConversationList(props.port.0, props.holding_slug)
}

fn conversation_root(props: RootProps) -> Element {
    Conversation(props.port.0, props.holding_slug, props.id)
}

fn people_root(props: RootProps) -> Element {
    PeopleList(props.port.0, props.holding_slug)
}

fn team_root(props: RootProps) -> Element {
    TeamScreen(props.port.0, props.holding_slug, props.id)
}

fn appointments_root(props: RootProps) -> Element {
    Appointments(props.port.0, props.holding_slug)
}

fn announcements_root(props: RootProps) -> Element {
    Announcements(props.port.0, props.holding_slug)
}

fn hierarchy_root(props: RootProps) -> Element {
    HierarchyList(props.port.0, props.holding_slug)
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
        version: Some(3),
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
        version: Some(1),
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

fn sample_handbook_article() -> HandbookArticle {
    HandbookArticle {
        id: "hb1".to_owned(),
        page_key: "leave-policy".to_owned(),
        version: 2,
        archived: 0,
        revision: 1,
        title: "Leave policy".to_owned(),
        category: HandbookCategory::Policy,
        excerpt: "How leave works".to_owned(),
        published_at: Some(100),
    }
}

fn sample_handbook_detail(id: &str) -> HandbookDetail {
    HandbookDetail {
        id: id.to_owned(),
        version: 2,
        draft_revision: Some(2),
        published_revision: Some(1),
        archived: 0,
        editor: true,
        owner: false,
        revision: HandbookRevision {
            revision: 2,
            title: "Leave policy".to_owned(),
            category: HandbookCategory::Policy,
            body: "Leave body".to_owned(),
            created_by: "editor1".to_owned(),
            created_at: 90,
            published_by: None,
            published_at: None,
        },
        history: vec![HandbookHistory {
            revision: 1,
            title: "Leave policy".to_owned(),
            category: HandbookCategory::Policy,
            created_by: "editor1".to_owned(),
            created_at: 80,
            published_by: Some("editor1".to_owned()),
            published_at: Some(100),
        }],
    }
}

fn sample_msg_room() -> MsgRoom {
    MsgRoom {
        id: "room1".to_owned(),
        kind: MsgRoomKind::Group,
        name: "Launch planning".to_owned(),
        owner_id: "user1".to_owned(),
        team_id: None,
        organization_node_id: None,
        private: false,
        version: 2,
        last_seq: 41,
        unread: 2,
        preview: Some("See you at nine".to_owned()),
        members: vec!["user1".to_owned(), "user2".to_owned()],
        last_message_at: Some(400),
        updated_at: Some(400),
    }
}

fn sample_msg_team() -> MsgTeam {
    MsgTeam {
        id: "team1".to_owned(),
        organization_managed: false,
        name: "Product team".to_owned(),
        owner_id: "user1".to_owned(),
        version: 1,
        members: vec!["user1".to_owned(), "user2".to_owned()],
        created_at: 10,
    }
}

fn sample_msg_channel() -> MsgChannel {
    MsgChannel {
        id: "chan1".to_owned(),
        team_id: "team1".to_owned(),
        name: "Design".to_owned(),
        owner_id: "user1".to_owned(),
        version: 1,
        last_seq: 9,
        private: false,
        members: vec!["user1".to_owned(), "user2".to_owned()],
        created_at: 20,
    }
}

fn sample_msg_person(id: &str, name: &str, email: &str) -> MsgPerson {
    MsgPerson {
        id: id.to_owned(),
        name: name.to_owned(),
        email: email.to_owned(),
    }
}

fn sample_msg_message(seq: i64, body: &str, files: usize) -> MsgMessage {
    MsgMessage {
        id: format!("message-{seq}"),
        room_id: "room1".to_owned(),
        seq,
        sender_id: "user2".to_owned(),
        sender_name: "Bo".to_owned(),
        body: body.to_owned(),
        created_at: 300 + seq,
        file_count: files,
    }
}

fn sample_cal_appointment() -> CalEvent {
    CalEvent {
        id: "appt-1".to_owned(),
        source: "appointments".to_owned(),
        source_id: "appt-1".to_owned(),
        kind: "appointment".to_owned(),
        title: "Planning".to_owned(),
        description: Some("Weekly sync".to_owned()),
        all_day: false,
        start_date: None,
        end_date: None,
        starts_at: Some(1790000000000),
        ends_at: Some(1790003600000),
        timezone: "Asia/Bangkok".to_owned(),
        department_id: None,
        branch_id: Some("branch-1".to_owned()),
        participants: vec![CalParticipant {
            id: "person-1".to_owned(),
            name: "Ada".to_owned(),
        }],
        owner: Some("user-1".to_owned()),
        status: "scheduled".to_owned(),
        version: 3,
        permitted_actions: vec![
            "appointment.save".to_owned(),
            "appointment.reschedule".to_owned(),
            "appointment.status".to_owned(),
            "appointment.respond".to_owned(),
            "appointment.reminder.set".to_owned(),
        ],
        href: None,
        warnings: Vec::new(),
        history: Vec::new(),
        redacted: false,
        occurrence_id: None,
        series_id: None,
        my_response: Some("pending".to_owned()),
        recurrence: None,
        capacity: None,
        assigned: None,
        details: Some(CalDetails {
            location: Some("Room A".to_owned()),
            meeting_url: None,
            guests: Vec::new(),
            private: Some(true),
            organizer_person_id: Some("person-1".to_owned()),
            attendees: Vec::new(),
            case_id: None,
            responsibility: None,
            assignee_id: None,
            privileged: None,
            requires_reason: None,
            published: None,
        }),
    }
}

fn sample_cal_announcement() -> CalEvent {
    CalEvent {
        id: "ann-1".to_owned(),
        source: "announcements".to_owned(),
        source_id: "ann-1".to_owned(),
        kind: "announcement".to_owned(),
        title: "Holiday".to_owned(),
        description: Some("Closed Friday".to_owned()),
        all_day: true,
        start_date: Some("2026-12-24".to_owned()),
        end_date: Some("2026-12-26".to_owned()),
        starts_at: None,
        ends_at: None,
        timezone: "Asia/Bangkok".to_owned(),
        department_id: None,
        branch_id: None,
        participants: Vec::new(),
        owner: Some("user-1".to_owned()),
        status: "published".to_owned(),
        version: 2,
        permitted_actions: vec![
            "announcement.save".to_owned(),
            "announcement.reschedule".to_owned(),
            "announcement.status".to_owned(),
        ],
        href: None,
        warnings: Vec::new(),
        history: Vec::new(),
        redacted: false,
        occurrence_id: None,
        series_id: None,
        my_response: None,
        recurrence: None,
        capacity: None,
        assigned: None,
        details: None,
    }
}

fn sample_cal_page(items: Vec<CalEvent>, source: &str) -> CalPage {
    CalPage {
        from: "2026-12-01".to_owned(),
        to: "2026-12-08".to_owned(),
        items,
        next_cursor: None,
        sources: vec![CalSource {
            source: source.to_owned(),
            status: "ready".to_owned(),
            message: None,
        }],
        partial: false,
        can_schedule: true,
        can_announce: true,
        team_default: false,
        self_person_id: Some("person-1".to_owned()),
    }
}

fn sample_cal_hierarchy() -> CalHierarchy {
    CalHierarchy {
        nodes: vec![CalNode {
            id: "node-1".to_owned(),
            parent_id: None,
            name: "Acme".to_owned(),
            kind: "company".to_owned(),
            branch_id: None,
            in_scope: Some(true),
        }],
        people: vec![CalPerson {
            id: "person-1".to_owned(),
            name: "Ada".to_owned(),
            user_id: Some("user-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
            branch_id: None,
            manager_id: None,
            status: "active".to_owned(),
        }],
        next_cursor: None,
        self_person_id: Some("person-1".to_owned()),
    }
}

fn sample_executive_library() -> ExecutiveLibrary {
    ExecutiveLibrary {
        can_create: true,
        reports: vec![ExecutiveSummary {
            id: "report-1".to_owned(),
            title: "Owner title".to_owned(),
            description: "Quarterly sales".to_owned(),
            theme: "pulse".to_owned(),
            version: 4,
            updated_at: 123,
            owner: true,
            shared: false,
            widgets: 1,
        }],
        catalog: vec![serde_json::json!({"id": "invoiced-sales", "available": true})],
        coverage: serde_json::json!({"coverage": "holding"}),
        eligible: true,
        access_setup: Vec::new(),
    }
}

fn sample_executive_report(id: &str) -> ExecutiveReport {
    ExecutiveReport {
        id: id.to_owned(),
        definition_version: 1,
        owner: true,
        can_edit: true,
        can_share: true,
        version: 4,
        definition: ExecutiveDefinition {
            title: "Owner title".to_owned(),
            description: "Quarterly sales".to_owned(),
            theme: "pulse".to_owned(),
            color_mode: None,
            accent: "#2f69f5".to_owned(),
            density: "comfortable".to_owned(),
            navigation: "tabs".to_owned(),
            appearance: Some(ExecutiveAppearance {
                font: "inter".to_owned(),
                corners: "round".to_owned(),
                surface: "card".to_owned(),
            }),
            widgets: vec![ExecutiveWidget {
                id: "w1".to_owned(),
                title: "Sales".to_owned(),
                metric: "invoiced-sales".to_owned(),
                kind: "chart".to_owned(),
                html: None,
                css: None,
                breakdown: None,
                compare_period: None,
                columns: None,
                height: None,
                width: "half".to_owned(),
                section: "main".to_owned(),
                description: "Invoiced sales".to_owned(),
            }],
        },
        filters: ExecutiveFilters {
            from: "2026-01-01".to_owned(),
            to: "2026-12-31".to_owned(),
            currency: "THB".to_owned(),
        },
        locked_filters: false,
        updated_at: 123,
        shares: vec![ExecutiveShare {
            id: "share-1".to_owned(),
            recipient_id: "viewer-1".to_owned(),
            name: "Viewer One".to_owned(),
            role: "viewer".to_owned(),
            mode: "viewer".to_owned(),
            widget_ids: vec!["w1".to_owned()],
            expires_at: None,
            version: 2,
        }],
        revisions: vec![ExecutiveRevision {
            version: 3,
            created_at: 900,
        }],
    }
}

fn sample_executive_data() -> ExecutiveData {
    ExecutiveData {
        metrics: BTreeMap::from([(
            "invoiced-sales".to_owned(),
            serde_json::json!({"total": 1500}),
        )]),
        comparisons: BTreeMap::new(),
        documents: BTreeMap::new(),
        updated_at: 456,
        version: 4,
        share_version: 0,
        mode: "owner".to_owned(),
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

    fn list_handbook<'a>(
        &'a self,
        _query: Option<&'a str>,
        _editing: bool,
        _cursor: Option<&'a str>,
    ) -> Fut<'a, HandbookPage> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookPage {
                    items: vec![sample_handbook_article()],
                    editor: true,
                    owner: false,
                    next_cursor: None,
                    previous_cursor: None,
                }),
            }
        })
    }

    fn get_handbook_article<'a>(
        &'a self,
        id: &'a str,
        _editing: bool,
        _revision: Option<i64>,
    ) -> Fut<'a, Option<HandbookDetail>> {
        let fail = self.fail.clone();
        let found = if id == "hb1" {
            Some(sample_handbook_detail(id))
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_handbook_editors<'a>(&'a self) -> Fut<'a, HandbookEditors> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookEditors {
                    version: 1,
                    editors: vec![HandbookEditor {
                        user_id: "editor1".to_owned(),
                        granted_at: 50,
                    }],
                }),
            }
        })
    }

    fn create_handbook_article<'a>(
        &'a self,
        _title: &'a str,
        _category: HandbookCategory,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookReceipt {
                    id: "hb-new".to_owned(),
                    version: 1,
                    revision: 1,
                    status: "draft".to_owned(),
                }),
            }
        })
    }

    fn update_handbook_article<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _title: &'a str,
        _category: HandbookCategory,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookReceipt {
                    id,
                    version: expected_version + 1,
                    revision: 3,
                    status: "draft".to_owned(),
                }),
            }
        })
    }

    fn set_handbook_action<'a>(
        &'a self,
        id: &'a str,
        action: HandbookAction,
        expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let status = action.status().to_owned();
        let revision = match action {
            HandbookAction::Publish => 2,
            HandbookAction::Archive | HandbookAction::Restore => 0,
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookReceipt {
                    id,
                    version: expected_version + 1,
                    revision,
                    status,
                }),
            }
        })
    }

    fn set_handbook_editor<'a>(
        &'a self,
        user_id: &'a str,
        active: bool,
        expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, HandbookReceipt> {
        let fail = self.fail.clone();
        let user_id = user_id.to_owned();
        let version = if expected_version == 0 {
            1
        } else {
            expected_version + 1
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(HandbookReceipt {
                    id: user_id,
                    version,
                    revision: 0,
                    status: if active { "active" } else { "inactive" }.to_owned(),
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

    fn save_post_draft<'a>(
        &'a self,
        _body: &'a str,
        _audience: PostAudience,
        _key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostDraftReceipt {
                    id: "draft-1".to_owned(),
                    version: 1,
                    status: "draft".to_owned(),
                }),
            }
        })
    }

    fn update_post_draft<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _body: &'a str,
        _audience: PostAudience,
        _key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostDraftReceipt {
                    id,
                    version: expected_version + 1,
                    status: "draft".to_owned(),
                }),
            }
        })
    }

    fn publish_post_draft<'a>(
        &'a self,
        _id: &'a str,
        _expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, PostDraftReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostDraftReceipt {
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

    fn list_conversations<'a>(&'a self) -> Fut<'a, ConversationOverview> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(ConversationOverview {
                    teams: vec![sample_msg_team()],
                    rooms: vec![sample_msg_room()],
                    history_access: None,
                    new_work: None,
                }),
            }
        })
    }

    fn list_people<'a>(
        &'a self,
        _search: Option<&'a str>,
        _team_id: Option<&'a str>,
    ) -> Fut<'a, Vec<MsgPerson>> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(vec![
                    sample_msg_person("user1", "Ada", "ada@example.test"),
                    sample_msg_person("user2", "Bo", "bo@example.test"),
                ]),
            }
        })
    }

    fn list_room_messages<'a>(
        &'a self,
        room_id: &'a str,
        _before: Option<i64>,
        _after: Option<i64>,
    ) -> Fut<'a, Option<ConversationPage>> {
        let fail = self.fail.clone();
        let found = if room_id == "room1" {
            Some(ConversationPage {
                room: sample_msg_room(),
                messages: vec![
                    sample_msg_message(40, "Plan is set", 0),
                    sample_msg_message(41, "See you at nine", 1),
                ],
                has_more: true,
            })
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_room_members<'a>(&'a self, room_id: &'a str) -> Fut<'a, Option<MembersPage>> {
        let fail = self.fail.clone();
        let found = if room_id == "room1" {
            Some(MembersPage {
                id: "room1".to_owned(),
                is_team: false,
                members: vec![
                    sample_msg_person("user1", "Ada", "ada@example.test"),
                    sample_msg_person("user2", "Bo", "bo@example.test"),
                ],
            })
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_team_members<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<MembersPage>> {
        let fail = self.fail.clone();
        let found = if team_id == "team1" {
            Some(MembersPage {
                id: "team1".to_owned(),
                is_team: true,
                members: vec![
                    sample_msg_person("user1", "Ada", "ada@example.test"),
                    sample_msg_person("user2", "Bo", "bo@example.test"),
                ],
            })
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_team_channels<'a>(&'a self, team_id: &'a str) -> Fut<'a, Option<ChannelsPage>> {
        let fail = self.fail.clone();
        let found = if team_id == "team1" {
            Some(ChannelsPage {
                team: sample_msg_team(),
                channels: vec![sample_msg_channel()],
            })
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn create_room<'a>(
        &'a self,
        _kind: MsgRoomKind,
        _name: &'a str,
        _members: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgRoomReceipt {
                    id: "room-new".to_owned(),
                    version: 1,
                    status: "created".to_owned(),
                    seq: 0,
                }),
            }
        })
    }

    fn send_message<'a>(
        &'a self,
        _room_id: &'a str,
        _body: &'a str,
        key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        let fail = self.fail.clone();
        let id = format!("message-{key}");
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgRoomReceipt {
                    id,
                    version: 1,
                    status: "sent".to_owned(),
                    seq: 42,
                }),
            }
        })
    }

    fn mark_room_read<'a>(
        &'a self,
        room_id: &'a str,
        seq: i64,
        _key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        let fail = self.fail.clone();
        let id = room_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgRoomReceipt {
                    id,
                    version: 1,
                    status: "read".to_owned(),
                    seq,
                }),
            }
        })
    }

    fn manage_room<'a>(
        &'a self,
        room_id: &'a str,
        _name: &'a str,
        _members: &'a [String],
        expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, MsgRoomReceipt> {
        let fail = self.fail.clone();
        let id = room_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgRoomReceipt {
                    id,
                    version: expected_version + 1,
                    status: "updated".to_owned(),
                    seq: 0,
                }),
            }
        })
    }

    fn create_team<'a>(
        &'a self,
        _name: &'a str,
        _members: &'a [String],
        key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        let fail = self.fail.clone();
        let room_id = format!("general-{key}");
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgTeamReceipt {
                    id: "team-new".to_owned(),
                    version: 1,
                    status: "created".to_owned(),
                    room_id: Some(room_id),
                }),
            }
        })
    }

    fn create_channel<'a>(
        &'a self,
        _team_id: &'a str,
        _name: &'a str,
        _private: bool,
        _members: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgTeamReceipt {
                    id: "channel-new".to_owned(),
                    version: 1,
                    status: "created".to_owned(),
                    room_id: None,
                }),
            }
        })
    }

    fn list_appointments<'a>(&'a self, _query: &'a CalQuery) -> Fut<'a, CalPage> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(sample_cal_page(vec![sample_cal_appointment()], "appointments")),
            }
        })
    }

    fn list_announcements<'a>(&'a self, _query: &'a CalQuery) -> Fut<'a, CalPage> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(sample_cal_page(vec![sample_cal_announcement()], "announcements")),
            }
        })
    }

    fn list_published_announcements<'a>(&'a self) -> Fut<'a, PublishedAnnouncements> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PublishedAnnouncements {
                    items: vec![sample_cal_announcement()],
                    sources: vec![CalSource {
                        source: "announcements".to_owned(),
                        status: "ready".to_owned(),
                        message: None,
                    }],
                }),
            }
        })
    }

    fn list_calendar_hierarchy<'a>(
        &'a self,
        _cursor: i64,
        _search: &'a str,
        _limit: i64,
    ) -> Fut<'a, CalHierarchy> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(sample_cal_hierarchy()),
            }
        })
    }

    fn create_announcement<'a>(
        &'a self,
        _audience_id: &'a str,
        _title: &'a str,
        _content: &'a str,
        _start_date: &'a str,
        _end_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id: "ann-new".to_owned(),
                    version: 1,
                    status: "draft".to_owned(),
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn update_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        _audience_id: &'a str,
        _title: &'a str,
        _content: &'a str,
        _start_date: &'a str,
        _end_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let status = want_status.as_str().to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status,
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn set_announcement_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAnnouncementStatus,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let status = status.as_str().to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status,
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn reschedule_announcement<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: CalAnnouncementStatus,
        _start_date: &'a str,
        _end_date: &'a str,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let status = want_status.as_str().to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status,
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn create_appointment<'a>(
        &'a self,
        _draft: &'a CalAppointmentDraft,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id: "appt-new".to_owned(),
                    version: 1,
                    status: "scheduled".to_owned(),
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn update_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _draft: &'a CalAppointmentDraft,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status: "scheduled".to_owned(),
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn reschedule_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        want_status: &'a str,
        _start_local: &'a str,
        _end_local: &'a str,
        _timezone: &'a str,
        _occurrence_id: Option<&'a str>,
        _scope: Option<CalScope>,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let status = want_status.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status,
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn set_appointment_status<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        status: CalAppointmentStatus,
        _occurrence_id: Option<&'a str>,
        scope: Option<CalScope>,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        let text = match scope {
            Some(CalScope::Single) | Some(CalScope::Future) => "scheduled".to_owned(),
            _ => status.as_str().to_owned(),
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status: text,
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn respond_appointment<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _response: CalResponse,
        _occurrence_id: Option<&'a str>,
        _scope: CalScope,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status: "scheduled".to_owned(),
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn set_appointment_reminder<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _minutes: Option<i64>,
        _key: &'a str,
    ) -> Fut<'a, CalReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(CalReceipt {
                    id,
                    version: expected_version + 1,
                    status: "scheduled".to_owned(),
                    warnings: Vec::new(),
                }),
            }
        })
    }

    fn manage_team<'a>(
        &'a self,
        team_id: &'a str,
        _name: &'a str,
        _members: &'a [String],
        expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, MsgTeamReceipt> {
        let fail = self.fail.clone();
        let id = team_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(MsgTeamReceipt {
                    id,
                    version: expected_version + 1,
                    status: "updated".to_owned(),
                    room_id: None,
                }),
            }
        })
    }

    fn list_stories<'a>(&'a self) -> Fut<'a, Vec<Story>> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(vec![Story {
                    id: "story1".to_owned(),
                    author_id: "user1".to_owned(),
                    author_name: "Ada".to_owned(),
                    title: "Launch day".to_owned(),
                    body: "We shipped the holding feed.".to_owned(),
                    theme: "sunset".to_owned(),
                    audience: "Holding".to_owned(),
                    version: 2,
                    created_at: 40,
                }]),
            }
        })
    }

    fn publish_story<'a>(
        &'a self,
        _title: &'a str,
        _body: &'a str,
        _audience: StoryAudience,
        _theme: StoryTheme,
        _key: &'a str,
    ) -> Fut<'a, StoryReceipt> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(StoryReceipt {
                    id: "story-new".to_owned(),
                    version: 1,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn archive_story<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _key: &'a str,
    ) -> Fut<'a, StoryReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(StoryReceipt {
                    id,
                    version: expected_version + 1,
                    status: "archived".to_owned(),
                }),
            }
        })
    }

    fn list_post_revisions<'a>(&'a self, _post_id: &'a str) -> Fut<'a, Vec<PostRevision>> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(vec![PostRevision {
                    prior_version: 1,
                    action: "publish".to_owned(),
                    body: "Hello holding".to_owned(),
                    created_at: 10,
                }]),
            }
        })
    }

    fn edit_post<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: expected_version + 1,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn retract_post<'a>(
        &'a self,
        id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 4,
                    status: "archived".to_owned(),
                }),
            }
        })
    }

    fn hide_post<'a>(&'a self, id: &'a str, _key: &'a str) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 3,
                    status: "moderated".to_owned(),
                }),
            }
        })
    }

    fn edit_comment<'a>(
        &'a self,
        _post_id: &'a str,
        comment_id: &'a str,
        _body: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = comment_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 2,
                    status: "published".to_owned(),
                }),
            }
        })
    }

    fn remove_comment<'a>(
        &'a self,
        _post_id: &'a str,
        comment_id: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = comment_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 2,
                    status: "tombstoned".to_owned(),
                }),
            }
        })
    }

    fn report_post<'a>(
        &'a self,
        post_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = post_id.to_owned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 1,
                    status: "reported".to_owned(),
                }),
            }
        })
    }

    fn set_topic_follow<'a>(
        &'a self,
        tag: &'a str,
        active: bool,
        _key: &'a str,
    ) -> Fut<'a, FeedActionReceipt> {
        let fail = self.fail.clone();
        let id = tag.trim().to_ascii_lowercase();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(FeedActionReceipt {
                    id,
                    version: 1,
                    status: if active { "followed" } else { "unfollowed" }.to_owned(),
                }),
            }
        })
    }

    fn list_executive_reports<'a>(&'a self) -> Fut<'a, ExecutiveLibrary> {
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(sample_executive_library()),
            }
        })
    }

    fn get_executive_report<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ExecutiveReport>> {
        let fail = self.fail.clone();
        let found = if id == "report-1" {
            Some(sample_executive_report(id))
        } else {
            None
        };
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_executive_data<'a>(
        &'a self,
        id: &'a str,
        _filters: Option<&'a ExecutiveFilters>,
    ) -> Fut<'a, ExecutiveData> {
        let fail = self.fail.clone();
        let found = id == "report-1";
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None if found => Ok(sample_executive_data()),
                None => Err(AppsError::NotFound),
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
fn post_draft_compose_renders_save_and_publish_actions() {
    let rendered = render(post_draft_compose_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Draft an update");
    assert_has(&rendered, "Share with");
    assert_has(&rendered, "My branch");
    assert_has(&rendered, "Whole company");
    assert_has(&rendered, "Write a draft post");
    assert_has(&rendered, "Save draft");
    assert_has(&rendered, "Publish draft");
    assert_has(&rendered, "Branch sharing needs a branch in your work context.");
    assert_lacks(&rendered, "Publishing shares the last saved draft.");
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
fn notification_list_renders_safe_local_link() {
    let mut fake = Fake::sample();
    fake.notifications[0].href = Some("/holdings/acme/home".to_owned());
    let rendered = render(notification_root, props(fake, ""));
    assert_has(&rendered, "Gate B closed");
    assert_has(&rendered, "/holdings/acme/home");
    assert_has(&rendered, "Open: Gate B closed");
    assert_has(&rendered, "Open");
}

#[test]
fn notification_list_hides_unsafe_link() {
    let mut fake = Fake::sample();
    fake.notifications[0].href = Some("javascript:alert(1)".to_owned());
    let rendered = render(notification_root, props(fake, ""));
    assert_has(&rendered, "Gate B closed");
    assert_lacks(&rendered, "javascript:alert(1)");
    assert_lacks(&rendered, "Open: Gate B closed");
}

#[test]
fn notification_list_denied_hides_rows_and_links() {
    let rendered = render(
        notification_root,
        props(Fake::failing(AppsError::Forbidden("denied".to_owned())), ""),
    );
    assert_has(&rendered, "denied");
    assert_lacks(&rendered, "Gate B closed");
    assert_lacks(&rendered, "/holdings/acme/home");
    assert_lacks(&rendered, "Open: Gate B closed");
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

#[test]
fn handbook_list_renders_rows_and_compose() {
    let rendered = render(handbook_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Handbook");
    assert_has(&rendered, "Handbook articles");
    assert_has(&rendered, "Leave policy");
    assert_has(&rendered, "Policy");
    assert_has(&rendered, "Published");
    assert_has(&rendered, "Showing 1 article");
    assert_has(&rendered, "New handbook article");
    assert_has(&rendered, "Save draft");
    assert_has(&rendered, "Search articles");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn handbook_record_renders_detail_history_and_actions() {
    let rendered = render(handbook_record_root, props(Fake::sample(), "hb1"));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Handbook article");
    assert_has(&rendered, "Title");
    assert_has(&rendered, "Leave policy");
    assert_has(&rendered, "Body");
    assert_has(&rendered, "Leave body");
    assert_has(&rendered, "History");
    assert_has(&rendered, "Revision 1");
    assert_has(&rendered, "Publish article");
    assert_has(&rendered, "Archive article");
    assert_has(&rendered, "Edit draft");
}

#[test]
fn handbook_record_missing_shows_not_found() {
    let rendered = render(handbook_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Article not found");
    assert_lacks(&rendered, "Leave body");
}

#[test]
fn handbook_editors_renders_rows_and_form() {
    let rendered = render(handbook_editors_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Handbook editors");
    assert_has(&rendered, "editor1");
    assert_has(&rendered, "Editor user reference");
    assert_has(&rendered, "Make editor");
    assert_has(&rendered, "Remove editor");
}

#[test]
fn handbook_list_unauthorized_shows_sign_in() {
    let rendered = render(
        handbook_list_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Handbook");
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "How leave works");
    assert_lacks(&rendered, "Showing 1 article");
}

#[test]
fn conversation_list_renders_rooms_teams_and_compose() {
    let rendered = render(conversation_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Messages");
    assert_has(&rendered, "Launch planning");
    assert_has(&rendered, "See you at nine");
    assert_has(&rendered, "2 unread");
    assert_has(&rendered, "Product team");
    assert_has(&rendered, "New conversation");
    assert_has(&rendered, "New team");
    assert_has(&rendered, "Start chat");
    assert_has(&rendered, "Create team");
}

#[test]
fn conversation_renders_messages_composer_and_manage() {
    let rendered = render(conversation_root, props(Fake::sample(), "room1"));
    assert_has(&rendered, "Conversation");
    assert_has(&rendered, "Launch planning");
    assert_has(&rendered, "Plan is set");
    assert_has(&rendered, "See you at nine");
    assert_has(&rendered, "Load older messages");
    assert_has(&rendered, "Send a message");
    assert_has(&rendered, "Send message");
    assert_has(&rendered, "Members");
    assert_has(&rendered, "Manage conversation");
}

#[test]
fn conversation_missing_shows_not_found() {
    let rendered = render(conversation_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Conversation not found");
    assert_lacks(&rendered, "Plan is set");
}

#[test]
fn people_list_renders_rows() {
    let rendered = render(people_root, props(Fake::sample(), ""));
    assert_has(&rendered, "People");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "ada@example.test");
    assert_has(&rendered, "Bo");
}

#[test]
fn team_screen_renders_channels_members_and_forms() {
    let rendered = render(team_root, props(Fake::sample(), "team1"));
    assert_has(&rendered, "Team");
    assert_has(&rendered, "Product team");
    assert_has(&rendered, "Design");
    assert_has(&rendered, "Standard channel");
    assert_has(&rendered, "Members");
    assert_has(&rendered, "New channel");
    assert_has(&rendered, "Manage team");
}

#[test]
fn conversation_list_unauthorized_shows_sign_in() {
    let rendered = render(
        conversation_list_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Messages");
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Launch planning");
}

#[test]
fn appointments_renders_rows_and_compose() {
    let rendered = render(appointments_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Appointments");
    assert_has(&rendered, "Planning");
    assert_has(&rendered, "New appointment");
    assert_has(&rendered, "Scheduled");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn announcements_renders_rows_and_compose() {
    let rendered = render(announcements_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Announcements");
    assert_has(&rendered, "Holiday");
    assert_has(&rendered, "New announcement");
    assert_has(&rendered, "Published");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn appointments_unauthorized_shows_sign_in() {
    let rendered = render(
        appointments_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Appointments");
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Planning");
}

#[test]
fn hierarchy_renders_people() {
    let rendered = render(hierarchy_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Calendar people");
    assert_has(&rendered, "Ada");
    assert_has(&rendered, "active");
}

#[test]
fn executive_list_renders_reports() {
    let rendered = render(executive_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Executive reports");
    assert_has(&rendered, "Owner title");
    assert_has(&rendered, "Quarterly sales");
    assert_has(&rendered, "1 widgets");
    assert_has(&rendered, "Showing 1 report");
    assert_has(&rendered, "You can create executive reports.");
}

#[test]
fn executive_record_renders_detail_widgets_and_data() {
    let rendered = render(executive_record_root, props(Fake::sample(), "report-1"));
    assert_has(&rendered, "Apps · acme");
    assert_has(&rendered, "Executive report");
    assert_has(&rendered, "Owner title");
    assert_has(&rendered, "Widgets");
    assert_has(&rendered, "Sales");
    assert_has(&rendered, "invoiced-sales");
    assert_has(&rendered, "Shares");
    assert_has(&rendered, "Viewer One");
    assert_has(&rendered, "Revisions");
    assert_has(&rendered, "Revision 3");
    assert_has(&rendered, "Report data");
    assert_has(&rendered, "Load data");
    assert_has(&rendered, "Mode owner");
    assert_has(&rendered, "{\"total\":1500}");
}

#[test]
fn executive_record_missing_shows_not_found() {
    let rendered = render(executive_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Report not found");
    assert_lacks(&rendered, "Owner title");
}

#[test]
fn executive_list_unauthorized_shows_sign_in() {
    let rendered = render(
        executive_list_root,
        props(Fake::failing(AppsError::Unauthorized), ""),
    );
    assert_has(&rendered, "Executive reports");
    assert_has(&rendered, "Sign-in required");
    assert_lacks(&rendered, "Owner title");
}

#[test]
fn executive_record_forbidden_shows_denied_without_data() {
    let rendered = render(
        executive_record_root,
        props(
            Fake::failing(AppsError::Forbidden("role denied".to_owned())),
            "report-1",
        ),
    );
    assert_has(&rendered, "role denied");
    assert_lacks(&rendered, "Viewer One");
}
