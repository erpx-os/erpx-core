use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_apps_product_ui::calendar::{CalendarPage, Milestone};
use erpx_apps_product_ui::compose::{
    DRAFT_UNCERTAIN_LINE, DraftIntent, POST_UNCERTAIN_LINE, PostIntent, audience_label,
    default_audience, draft_op_locked, draft_published_line, draft_saved_line, post_draft,
    post_locked, same_draft_intent, same_post_intent,
};
use erpx_apps_product_ui::feed_actions::{
    CommentRecordIntent, CommentRecordKind, PostRecordIntent, PostRecordKind, ReportIntent,
    StoryArchiveIntent, StoryIntent, TopicFollowIntent, comment_record_draft, comment_record_line,
    comment_record_locked, same_comment_record_intent, same_post_record_intent, same_report_intent,
    same_story_archive_intent, same_story_intent, same_topic_follow_intent, story_archive_locked,
    story_draft, story_locked, story_row, tag_draft, topic_follow_line, topic_follow_locked,
    post_record_draft, post_record_line, post_record_locked, report_draft, report_locked,
    revision_row,
};
use erpx_apps_product_ui::events::{
    CAL_ACTION_UNCERTAIN_LINE, CAL_SAVE_UNCERTAIN_LINE, CalAction, CalActionIntent,
    CalAnnouncementIntent, CalSaveIntent, announcement_draft, appointment_draft, cal_action_line,
    cal_action_locked, cal_announcement_locked, cal_save_locked, can_action, event_cursor,
    event_row, event_rows, join_event_pages, participant_ids, same_cal_action_intent,
    same_cal_announcement_intent, same_cal_save_intent, status_label,
};
use erpx_apps_product_ui::handbook::{
    HANDBOOK_UNCERTAIN_LINE, HandbookIntent, handbook_action_line, handbook_cursor, handbook_draft,
    handbook_locked, handbook_publishable, handbook_record_current, handbook_record_key,
    handbook_rows, join_handbook_pages,
};
use erpx_apps_product_ui::executive::{
    executive_draft, executive_rows, executive_value_text, executive_widget_row,
    executive_widget_sub,
};
use erpx_apps_product_ui::messages::{
    MSG_CREATE_UNCERTAIN_LINE, MSG_MANAGE_UNCERTAIN_LINE, MSG_READ_UNCERTAIN_LINE,
    MSG_SEND_UNCERTAIN_LINE, ReadIntent, RoomCreateIntent, SendIntent, join_older, member_ids,
    message_draft, older_cursor, read_locked, room_create_locked, room_draft, room_row, send_locked,
    team_draft, team_row,
};
use erpx_apps_product_ui::port::{
    AppsError, AppsPort, CAL_MAX_VERSION, CalAnnouncementStatus, CalAppointmentDraft,
    CalAppointmentStatus, CalDetails, CalEvent, CalHierarchy, CalNode, CalPage, CalParticipant,
    CalPerson, CalQuery, CalReceipt, CalResponse, CalScope, CalSource, ChannelsPage, CommentPage,
    ConversationOverview, ConversationPage, EXECUTIVE_MAX_VERSION, ExecutiveAccessSetup,
    ExecutiveAppearance, ExecutiveData, ExecutiveDefinition, ExecutiveFilters, ExecutiveLibrary,
    ExecutiveReport, ExecutiveRevision, ExecutiveShare, ExecutiveSummary, ExecutiveWidget, Fut,
    HANDBOOK_MAX_VERSION, HandbookAction,
    HandbookArticle, HandbookCategory, HandbookDetail, HandbookEditor, HandbookEditors,
    HandbookHistory, HandbookPage, HandbookReceipt, HandbookRevision, HttpAppsPort, InboxPerson,
    MSG_MAX_SEQ,
    FeedActionReceipt, MembersPage, MenuFieldDef, MenuFieldKind, MsgChannel, MsgMessage, MsgPerson,
    MsgRoom, MsgRoomKind, MsgRoomReceipt, MsgTeam, MsgTeamReceipt, Notice, NoticeAudience,
    NoticePage, Notification, NotificationCategory, NotificationPage, NotificationStateReceipt,
    NotificationView, Post, PostAudience, PostDraftReceipt, PostPage, PostRevision,
    PostStateReceipt, PostedComment, PostedNotice, PostedPost, PublishedAnnouncements,
    PublishedMenu, PublishedMenuPage, Story,
    StoryAudience, StoryReceipt, StoryTheme, SubmittedMenu,
};
use erpx_apps_product_ui::screens::{
    ACTION_UNCERTAIN_LINE, COMMENT_UNCERTAIN_LINE, CommentIntent, FIELD_BLOCKED, MenuIntent,
    NOTICE_UNCERTAIN_LINE, NOTIFICATION_UNCERTAIN_LINE, NoticeIntent, NotificationStateIntent,
    PostActionIntent, PostActionKind, UNCERTAIN_LINE, action_locked, action_notice,
    browse_cleared, build_values, bump_notice_revision, comment_draft, comment_locked, count_after,
    default_notice_audience, error_line, field_errors, follow_label, held_uncertain,
    join_notifications, latch_after, list_cleared, menu_stamp, notice_audience_label,
    notice_compose_ready, notice_draft, notice_locked,
    notice_revision_of, notice_rows, notification_rows, notification_state_line,
    notifications_cursor, parse_field, post_rows, reaction_label, reply_escape_clears, retryable,
    same_action_intent, same_comment_intent, same_menu_intent, same_notice_intent,
    toggle_notice_recipient,
    menu_entry, restore_entry, same_notification_intent, scoped_menus, state_locked,
};
use erpx_apps_product_ui::staff::{
    staff_open_id, staff_record_current, staff_record_key, staff_rows,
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

    fn postable_with_readback(
        post_status: u16,
        post_body: &str,
        get_status: u16,
        get_body: &str,
    ) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((get_status, get_body.to_owned()))),
            post_reply: Arc::new(Some(Ok((post_status, post_body.to_owned())))),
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
    inbox_people: Vec<InboxPerson>,
    notifications: Vec<Notification>,
    stories: Vec<Story>,
    revisions: Vec<PostRevision>,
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
                    version: Some(3),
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
                    version: Some(1),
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
            inbox_people: vec![
                InboxPerson {
                    id: "user-1".to_owned(),
                    name: "Ada Lovelace".to_owned(),
                    email: "ada@example.test".to_owned(),
                },
                InboxPerson {
                    id: "user-2".to_owned(),
                    name: "Bo".to_owned(),
                    email: String::new(),
                },
            ],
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
            stories: vec![
                Story {
                    id: "story1".to_owned(),
                    author_id: "user1".to_owned(),
                    author_name: "Ada".to_owned(),
                    title: "Launch day".to_owned(),
                    body: "We shipped the holding feed.".to_owned(),
                    theme: "sunset".to_owned(),
                    audience: "Holding".to_owned(),
                    version: 2,
                    created_at: 40,
                },
                Story {
                    id: "story2".to_owned(),
                    author_id: "user2".to_owned(),
                    author_name: "Bo".to_owned(),
                    title: "Branch news".to_owned(),
                    body: "Bangkok branch opens Saturday.".to_owned(),
                    theme: "sky".to_owned(),
                    audience: "Branch".to_owned(),
                    version: 1,
                    created_at: 50,
                },
            ],
            revisions: vec![
                PostRevision {
                    prior_version: 2,
                    action: "edit".to_owned(),
                    body: "Hello holding, revised".to_owned(),
                    created_at: 15,
                },
                PostRevision {
                    prior_version: 1,
                    action: "publish".to_owned(),
                    body: "Hello holding".to_owned(),
                    created_at: 10,
                },
            ],
            fail: None,
            act: true,
        }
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

fn sample_conversation_page(before: Option<i64>, after: Option<i64>) -> ConversationPage {
    let room = sample_msg_room();
    if before == Some(40) {
        return ConversationPage {
            room,
            messages: vec![sample_msg_message(39, "Earlier note", 0)],
            has_more: false,
        };
    }
    if after.is_some() {
        return ConversationPage {
            room,
            messages: vec![sample_msg_message(42, "Just in", 0)],
            has_more: false,
        };
    }
    ConversationPage {
        room,
        messages: vec![
            sample_msg_message(40, "Plan is set", 0),
            sample_msg_message(41, "See you at nine", 1),
        ],
        has_more: true,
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
            "appointment.cancelled".to_owned(),
            "appointment.completed".to_owned(),
            "appointment.no_show".to_owned(),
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
            "announcement.withdrawn".to_owned(),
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
            widgets: 2,
        }],
        catalog: vec![serde_json::json!({"id": "invoiced-sales", "available": true})],
        coverage: serde_json::json!({"coverage": "holding"}),
        eligible: true,
        access_setup: vec![ExecutiveAccessSetup {
            id: "p1".to_owned(),
            name: "Prim".to_owned(),
            level: 1,
            ready: true,
        }],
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
            widgets: vec![
                ExecutiveWidget {
                    id: "w1".to_owned(),
                    title: "Sales".to_owned(),
                    metric: "invoiced-sales".to_owned(),
                    kind: "chart".to_owned(),
                    html: None,
                    css: None,
                    breakdown: None,
                    compare_period: None,
                    columns: Some(2),
                    height: None,
                    width: "half".to_owned(),
                    section: "main".to_owned(),
                    description: "Invoiced sales".to_owned(),
                },
                ExecutiveWidget {
                    id: "w2".to_owned(),
                    title: "Stock".to_owned(),
                    metric: "available-stock".to_owned(),
                    kind: "chart".to_owned(),
                    html: None,
                    css: None,
                    breakdown: Some("warehouse".to_owned()),
                    compare_period: Some("previous-period".to_owned()),
                    columns: None,
                    height: None,
                    width: "half".to_owned(),
                    section: "main".to_owned(),
                    description: "Available stock".to_owned(),
                },
            ],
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
        comparisons: BTreeMap::from([(
            "w2".to_owned(),
            serde_json::json!({"metric": "available-stock"}),
        )]),
        documents: BTreeMap::from([(
            "w3".to_owned(),
            serde_json::json!({"title": "People"}),
        )]),
        updated_at: 456,
        version: 4,
        share_version: 0,
        mode: "owner".to_owned(),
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

    fn list_inbox_people<'a>(&'a self, search: Option<&'a str>) -> Fut<'a, Vec<InboxPerson>> {
        let needle = search.unwrap_or_default().trim().to_lowercase();
        let people: Vec<InboxPerson> = self
            .inbox_people
            .iter()
            .filter(|person| {
                needle.is_empty()
                    || person.name.to_lowercase().contains(&needle)
                    || person.email.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(people),
            }
        })
    }

    fn publish_notice_to_recipients<'a>(
        &'a self,
        _title: &'a str,
        _body: &'a str,
        recipients: &'a [String],
        _key: &'a str,
    ) -> Fut<'a, PostedNotice> {
        let count = recipients.len() as i64;
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(PostedNotice {
                    id: "notice-new".to_owned(),
                    recipient_count: count,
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
        search: Option<&'a str>,
        _team_id: Option<&'a str>,
    ) -> Fut<'a, Vec<MsgPerson>> {
        let fail = self.fail.clone();
        let people = vec![
            sample_msg_person("user1", "Ada", "ada@example.test"),
            sample_msg_person("user2", "Bo", "bo@example.test"),
            sample_msg_person("user3", "Cy", "cy@example.test"),
        ];
        let search = search.map(str::to_owned);
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(match search.as_deref() {
                    None => people,
                    Some(query) => people
                        .into_iter()
                        .filter(|person| {
                            person
                                .name
                                .to_lowercase()
                                .contains(&query.to_lowercase())
                                || person
                                    .email
                                    .to_lowercase()
                                    .contains(&query.to_lowercase())
                        })
                        .collect(),
                }),
            }
        })
    }

    fn list_room_messages<'a>(
        &'a self,
        room_id: &'a str,
        before: Option<i64>,
        after: Option<i64>,
    ) -> Fut<'a, Option<ConversationPage>> {
        let fail = self.fail.clone();
        let found = if room_id == "room1" {
            Some(sample_conversation_page(before, after))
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
        let stories = self.stories.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(stories),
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
        let revisions = self.revisions.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(revisions),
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
    assert!(retryable(&AppsError::Forbidden("denied".to_owned())));
    assert!(browse_cleared(Some(&AppsError::Unauthorized)));
    assert!(browse_cleared(Some(&AppsError::Forbidden("denied".to_owned()))));
    assert!(!browse_cleared(Some(&AppsError::Unavailable("down".to_owned()))));
    assert_eq!(
        error_line(&AppsError::Forbidden("role denied".to_owned())),
        "role denied"
    );
    let scope = AppsError::BroadcastScope("Choose an audience inside your current scope.".to_owned());
    assert_eq!(
        error_line(&scope),
        "Choose an audience inside your current scope."
    );
    assert_ne!(error_line(&scope), error_line(&AppsError::Unauthorized));
    assert!(retryable(&scope));
    assert!(browse_cleared(Some(&scope)));
    assert_eq!(scope.code(), Some("BROADCAST_SCOPE"));
    assert!(scope.is_forbidden());
    assert_ne!(scope, AppsError::Unauthorized);
    assert_ne!(
        scope,
        AppsError::Forbidden("Choose an audience inside your current scope.".to_owned())
    );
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
fn http_context_user_stamp_reaches_list_get_and_publish_post_once() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
    );
    let port = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.publish_post("Hello holding", PostAudience::Holding, "key-00000001"))
        .expect("posted post");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls[0].0.starts_with("POST "));
    assert_eq!(user_headers(&calls[0].2), vec!["u-1"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1"
    );
    assert_eq!(user_headers(&calls[1].2), vec!["u-1"]);
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
}

#[test]
fn http_mixed_case_stale_user_dropped_without_valid_replacement() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn preload() -> Vec<(String, String)> {
        vec![
            ("X-ERPX-Context-User".to_owned(), "stale-mixed-a".to_owned()),
            ("x-erpx-CONTEXT-user".to_owned(), "stale-mixed-b".to_owned()),
        ]
    }
    let page = r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#;
    let bad: Vec<Option<String>> = vec![
        None,
        Some(String::new()),
        Some("bad\u{000a}user".to_owned()),
        Some("u".repeat(257)),
        Some("user-\u{2713}".to_owned()),
    ];
    for replacement in &bad {
        let rec = Rec::new(200, page);
        let mut port =
            HttpAppsPort::new("http://127.0.0.1:4100", "acme", preload(), rec.clone())
                .with_context(ctx());
        if let Some(user) = replacement {
            port = port.with_context_user(user.as_str());
        }
        run(port.list_posts(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        for (_, value) in &calls[0].2 {
            assert_ne!(value, "stale-mixed-a");
            assert_ne!(value, "stale-mixed-b");
        }
    }
    for replacement in ["", "bad\u{000a}user"] {
        let rec = Rec::postable_with_readback(
            200,
            r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
            200,
            r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
        );
        let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", preload(), rec.clone())
            .with_context(ctx())
            .with_context_user(replacement);
        run(port.publish_post("Hello holding", PostAudience::Holding, "key-00000001"))
            .expect("posted post");
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(user_headers(&calls[0].2), Vec::<&str>::new());
        assert_eq!(user_headers(&calls[1].2), Vec::<&str>::new());
    }
    let rec = Rec::new(200, page);
    let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", preload(), rec.clone())
        .with_context(ctx())
        .with_context_user("u-fresh");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), vec!["u-fresh"]);
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
    );
    let port = HttpAppsPort::new("http://127.0.0.1:4100", "acme", preload(), rec.clone())
        .with_context(ctx())
        .with_context_user("u-fresh");
    run(port.publish_post("Hello holding", PostAudience::Holding, "key-00000001"))
        .expect("posted post");
    let calls = rec.calls();
    assert_eq!(user_headers(&calls[0].2), vec!["u-fresh"]);
}

#[test]
fn http_sequential_user_switch_replaces_valid_actor() {
    fn user_headers(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let mut port = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-user".to_owned(), "stale-user".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-seq-a");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_headers(&calls[0].2), vec!["u-seq-a"]);
    port = port.with_context_user("bad\u{000a}user");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(user_headers(&calls[1].2), Vec::<&str>::new());
    for (_, value) in &calls[1].2 {
        assert_ne!(value, "u-seq-a");
        assert_ne!(value, "stale-user");
    }
    port = port.with_context_user("u-seq-c");
    run(port.list_posts(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(user_headers(&calls[2].2), vec!["u-seq-c"]);
    for (_, value) in &calls[2].2 {
        assert_ne!(value, "u-seq-a");
        assert_ne!(value, "stale-user");
    }
}

#[test]
fn http_window_switch_rebinds_context_and_invalid_window_sends_nothing() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let stale = || {
        vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-context-assignment".to_owned(), "stale".to_owned()),
            ("x-erpx-context-revision".to_owned(), "stale".to_owned()),
            (
                "x-erpx-context-assignment-version".to_owned(),
                "stale".to_owned(),
            ),
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "stale".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale".to_owned()),
        ]
    };
    let win_a = HttpAppsPort::new("http://127.0.0.1:4100", "acme", stale(), rec.clone())
        .with_context(
            Context::new(
                "co1",
                "asg1",
                7,
                3,
                Some("bkk".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("window a context"),
        )
        .with_context_user("u-win-a");
    let win_b =
        HttpAppsPort::new("http://127.0.0.1:4100", "northstar", stale(), rec.clone())
            .with_context(
                Context::new(
                    "co2",
                    "asg2",
                    8,
                    4,
                    None,
                    Some("fin".to_owned()),
                )
                .expect("window b context"),
            )
            .with_context_user("u-win-b");
    let invalid = HttpAppsPort::new("http://127.0.0.1:4100", "", stale(), rec.clone())
        .with_context(
            Context::new(
                "co3",
                "asg3",
                9,
                5,
                Some("sin".to_owned()),
                None,
            )
            .expect("invalid window context"),
        );
    assert!(run(win_a.list_posts(None))
        .expect("window a page")
        .items
        .is_empty());
    assert!(run(win_b.list_posts(None))
        .expect("window b page")
        .items
        .is_empty());
    let err = run(invalid.list_posts(None)).expect_err("empty holding slug must fail");
    assert_eq!(
        err,
        AppsError::Invalid("holding slug is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 2);
    assert!(Context::new("co3", "asg3", 9, 0, Some("sin".to_owned()), None).is_none());
    assert!(
        Context::new(
            "co3",
            "asg3",
            9,
            5,
            Some("Bad Branch".to_owned()),
            None,
        )
        .is_none()
    );
    assert!(Context::new("", "asg3", 9, 5, None, None).is_none());
    assert_eq!(rec.calls().len(), 2);
    assert!(run(win_a.list_posts(None))
        .expect("window a revisit")
        .items
        .is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    for (call, slug, company, assignment, revision, version, branch, dept, user) in [
        (
            &calls[0],
            "acme",
            "co1",
            "asg1",
            "7",
            "3",
            Some("bkk"),
            Some("ops"),
            "u-win-a",
        ),
        (
            &calls[1],
            "northstar",
            "co2",
            "asg2",
            "8",
            "4",
            None,
            Some("fin"),
            "u-win-b",
        ),
        (
            &calls[2],
            "acme",
            "co1",
            "asg1",
            "7",
            "3",
            Some("bkk"),
            Some("ops"),
            "u-win-a",
        ),
    ] {
        assert_eq!(
            call.1,
            format!("http://127.0.0.1:4100/api/v1/holdings/{slug}/feed")
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some(company));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment"),
            Some(assignment)
        );
        assert_eq!(header(&call.2, "x-erpx-context-revision"), Some(revision));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment-version"),
            Some(version)
        );
        assert_eq!(header(&call.2, "x-erpx-workspace-branch"), branch);
        assert_eq!(header(&call.2, "x-erpx-workspace-department"), dept);
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some(user));
        for (_, value) in &call.2 {
            assert_ne!(value, "stale");
        }
    }
    let denied_rec = Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"This role cannot open the northstar feed."}}"#,
    );
    let denied = HttpAppsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        stale(),
        denied_rec.clone(),
    )
    .with_context(
        Context::new("co2", "asg2", 8, 4, None, Some("fin".to_owned()))
            .expect("denied window context"),
    )
    .with_context_user("u-win-b");
    let err = run(denied.list_posts(None)).expect_err("denied window must fail");
    assert_eq!(
        err,
        AppsError::Forbidden("This role cannot open the northstar feed.".to_owned())
    );
    let calls = denied_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/feed"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("fin")
    );
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-user"),
        Some("u-win-b")
    );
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
fn http_list_posts_parse_public_list_envelope() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"hasMore":true,"nextCursor":"cur2","context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_posts(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let post = &page.items[0];
    assert_eq!(post.id, "post1");
    assert_eq!(post.body, "Hello");
    assert_eq!(post.author_name, "Ada");
    assert_eq!(post.created_at, 10);
}

#[test]
fn http_list_posts_parse_public_list_last_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"hasMore":false,"nextCursor":null,"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_posts(None)).expect("page");
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items.len(), 1);
}

#[test]
fn http_list_posts_rejects_malformed_public_list_page() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"nextCursor":null,"context":{}}"#,
    );
    let port = http(rec);
    run(port.list_posts(None)).expect_err("missing root hasMore must fail");
    let rec = Rec::new(
        200,
        r#"{"data":[],"hasMore":true,"nextCursor":null,"context":{}}"#,
    );
    let port = http(rec);
    run(port.list_posts(None)).expect_err("inconsistent public page must fail");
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
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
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
    let err = run(port.get_notice("notice1")).expect_err("must be forbidden");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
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
    assert_eq!(
        err,
        AppsError::Forbidden("Choose the current authorized Company workspace.".to_owned())
    );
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
        recipients: vec![],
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
        "b-1",
        &[]
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Company,
        "b-1",
        &[]
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Changed",
        NoticeAudience::Branch,
        "b-1",
        &[]
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Branch,
        "b-2",
        &[]
    ));
    assert!(!same_notice_intent(
        &held,
        "Hi",
        "Body",
        NoticeAudience::Branch,
        "b-1",
        &["user-1".to_owned()]
    ));
}

#[test]
fn mock_inbox_people_and_recipient_notice_round_trip_and_helpers() {
    let mock = Mock::sample();
    let people = run(mock.list_inbox_people(Some(" ada "))).expect("inbox people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].id, "user-1");
    assert_eq!(people[0].email, "ada@example.test");
    let all = run(mock.list_inbox_people(None)).expect("all inbox people");
    assert_eq!(all.len(), 2);
    let recipients = vec!["user-1".to_owned(), "user-2".to_owned()];
    let done = run(mock.publish_notice_to_recipients(
        "Title",
        "Body",
        &recipients,
        "key-00000001",
    ))
    .expect("recipient notice");
    assert_eq!(done.id, "notice-new");
    assert_eq!(done.recipient_count, 2);
    let mut failing = Mock::sample();
    failing.fail = Some(AppsError::Unavailable("down".to_owned()));
    assert_eq!(
        run(failing.list_inbox_people(None)),
        Err(AppsError::Unavailable("down".to_owned()))
    );
    assert_eq!(
        toggle_notice_recipient(&[], "user-1"),
        vec!["user-1".to_owned()]
    );
    assert_eq!(
        toggle_notice_recipient(
            &["user-1".to_owned(), "user-2".to_owned()],
            "user-1"
        ),
        vec!["user-2".to_owned()]
    );
    let held = NoticeIntent {
        title: "Title".to_owned(),
        body: "Body".to_owned(),
        audience: NoticeAudience::Company,
        audience_id: String::new(),
        recipients: recipients.clone(),
    };
    assert!(same_notice_intent(
        &held,
        "Title",
        "Body",
        NoticeAudience::Company,
        "",
        &recipients
    ));
    assert!(!same_notice_intent(
        &held,
        "Title",
        "Body",
        NoticeAudience::Company,
        "",
        &[]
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
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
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
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1"
    );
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
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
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
        r#"{"data":{"menuId":"shift-record","companyId":"company","version":2,"collection":"ext_shift_records","values":{"note":"ok"},"extensionValues":{"shift.note":"ok"}}}"#,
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
    let receipt = run(mock.set_notification_state("n1", Some(false), None, "key-00000001"))
        .expect("unread receipt");
    assert_eq!(receipt.read_at, None);
    assert_eq!(receipt.archived_at, None);
    assert_eq!(notification_state_line(Some(false), None), "Marked unread.");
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
fn write_draft_intent_lock_and_line_matrix() {
    let saved = ("draft-1".to_owned(), 2);
    let held = DraftIntent {
        body: "hello".to_owned(),
        audience: PostAudience::Holding,
        saved: Some(saved.clone()),
        publish: false,
    };
    assert!(same_draft_intent(
        &held,
        "hello",
        PostAudience::Holding,
        Some(&saved),
        false
    ));
    assert!(!same_draft_intent(
        &held,
        "hello",
        PostAudience::Holding,
        Some(&saved),
        true
    ));
    assert!(!same_draft_intent(
        &held,
        "hello",
        PostAudience::Holding,
        None,
        false
    ));
    let down = AppsError::Unavailable("down".to_owned());
    assert!(draft_op_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(draft_op_locked(Some(&held), "key-0001", None, true));
    assert!(!draft_op_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!draft_op_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Conflict("changed".to_owned())),
        false
    ));
    assert!(!draft_op_locked(Some(&held), "", Some(&down), true));
    assert_eq!(
        draft_saved_line(2),
        "Draft saved (version 2). Publish it when ready."
    );
    assert_eq!(
        draft_published_line(PostAudience::Branch),
        "Draft shared with your branch."
    );
    assert!(DRAFT_UNCERTAIN_LINE.contains("cannot duplicate"));
}

#[test]
fn draft_port_round_trips_save_update_publish() {
    let mock = Mock::sample();
    let saved = run(mock.save_post_draft("Later", PostAudience::Holding, "key-00000001"))
        .expect("saved draft");
    assert_eq!(saved.id, "draft-1");
    assert_eq!(saved.version, 1);
    assert_eq!(saved.status, "draft");
    let updated = run(mock.update_post_draft(
        &saved.id,
        saved.version,
        "Later revised",
        PostAudience::Holding,
        "key-00000002",
    ))
    .expect("updated draft");
    assert_eq!(updated.id, "draft-1");
    assert_eq!(updated.version, 2);
    let published = run(mock.publish_post_draft(
        &updated.id,
        updated.version,
        "key-00000003",
    ))
    .expect("published draft");
    assert_eq!(published.id, "post-new");
    assert_eq!(published.status, "published");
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
        recipients: vec![],
    };
    assert!(!same_notice_intent(
        &held,
        "Changed title",
        "Body",
        NoticeAudience::Branch,
        "b-1",
        &[]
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
        recipients: vec![],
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
        "Marked unread."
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
    for body in [
        r#"{"data":{"id":"n1","readAt":null,"archivedAt":null}}"#,
        r#"{"data":{"id":"n1","archivedAt":null}}"#,
    ] {
        let port = http(Rec::postable(200, body));
        assert_eq!(
            run(port.set_notification_state("n1", Some(true), None, "key-00000001")),
            Err(AppsError::Unavailable(
                "malformed notification receipt".to_owned()
            ))
        );
    }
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
        recipients: vec![],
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

#[test]
fn mock_handbook_list_detail_and_editors_roundtrip() {
    let mock = Mock::sample();
    let page = run(mock.list_handbook(None, false, None)).expect("handbook page");
    let rows = handbook_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "hb1");
    assert_eq!(rows[0].title, "Leave policy");
    assert_eq!(rows[0].meta, "Published");
    assert!(page.editor);
    let detail = run(mock.get_handbook_article("hb1", true, None))
        .expect("detail read")
        .expect("detail present");
    assert_eq!(detail.revision.body, "Leave body");
    assert_eq!(detail.draft_revision, Some(2));
    assert_eq!(detail.history.len(), 1);
    let absent = run(mock.get_handbook_article("gone", false, None)).expect("missing read");
    assert_eq!(absent, None);
    let editors = run(mock.list_handbook_editors()).expect("editors read");
    assert_eq!(editors.version, 1);
    assert_eq!(editors.editors[0].user_id, "editor1");
}

#[test]
fn mock_handbook_writes_return_receipts() {
    let mock = Mock::sample();
    let created = run(mock.create_handbook_article(
        "Leave policy",
        HandbookCategory::Policy,
        "Leave body",
        "key-00000001",
    ))
    .expect("created");
    assert_eq!(created.id, "hb-new");
    assert_eq!(created.status, "draft");
    let updated = run(mock.update_handbook_article(
        "hb1",
        2,
        "Leave policy",
        HandbookCategory::Policy,
        "New body",
        "key-00000002",
    ))
    .expect("updated");
    assert_eq!(updated.version, 3);
    let published = run(mock.set_handbook_action("hb1", HandbookAction::Publish, 2, "k"))
        .expect("published");
    assert_eq!(published.status, "published");
    assert_eq!(published.revision, 2);
    let archived = run(mock.set_handbook_action("hb1", HandbookAction::Archive, 3, "k"))
        .expect("archived");
    assert_eq!(archived.revision, 0);
    let editor = run(mock.set_handbook_editor("editor2", true, 0, "k")).expect("editor");
    assert_eq!(editor.version, 1);
    assert_eq!(editor.status, "active");
}

#[test]
fn mock_handbook_failures_map_without_success() {
    let mut mock = Mock::sample();
    mock.fail = Some(AppsError::Forbidden("no".to_owned()));
    assert_eq!(
        run(mock.list_handbook(None, false, None)),
        Err(AppsError::Forbidden("no".to_owned()))
    );
    assert_eq!(
        run(mock.create_handbook_article(
            "Title",
            HandbookCategory::Policy,
            "Body",
            "key-00000001",
        )),
        Err(AppsError::Forbidden("no".to_owned()))
    );
    assert_eq!(
        run(mock.set_handbook_action("hb1", HandbookAction::Publish, 2, "key-1")),
        Err(AppsError::Forbidden("no".to_owned()))
    );
}

#[test]
fn http_handbook_list_success_records_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"access":{"owner":false,"editor":true},"articles":[{"id":"hb1","page_key":"leave-policy","version":2,"archived":0,"revision":1,"title":"Leave policy","category":"policy","excerpt":"How leave works","published_at":100}],"previousCursor":null,"nextCursor":null,"hasMore":false}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let page = run(port.list_handbook(Some("leave"), false, None)).expect("page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].category, HandbookCategory::Policy);
    assert!(!page.owner && page.editor);
    let calls = kept.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/handbook?limit=100&q=leave"
    );
}

#[test]
fn http_handbook_validation_makes_no_calls() {
    let rec = Rec::postable(200, "{}");
    let kept = rec.clone();
    let port = http(rec);
    assert_eq!(
        run(port.create_handbook_article(
            "   ",
            HandbookCategory::Policy,
            "Body",
            "key-00000001",
        )),
        Err(AppsError::Invalid("handbook title is required".into()))
    );
    assert_eq!(
        run(port.update_handbook_article(
            "hb1",
            0,
            "Title",
            HandbookCategory::Policy,
            "Body",
            "key-00000001",
        )),
        Err(AppsError::Invalid("handbook version is required".into()))
    );
    assert_eq!(
        run(port.set_handbook_editor("", true, 0, "key-00000001")),
        Err(AppsError::Invalid("handbook editor is required".into()))
    );
    assert!(kept.calls().is_empty());
    assert_eq!(HANDBOOK_MAX_VERSION, 9_007_199_254_740_991);
}

#[test]
fn http_handbook_forbidden_maps_without_success() {
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"HANDBOOK_EDITOR_REQUIRED","message":"editor required"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.create_handbook_article(
            "Title",
            HandbookCategory::Policy,
            "Body",
            "key-00000001",
        )),
        Err(AppsError::Forbidden("editor required".into()))
    );
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"HANDBOOK_OWNER_REQUIRED","message":"owner required"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.set_handbook_editor("editor2", true, 1, "key-00000001")),
        Err(AppsError::Forbidden("owner required".into()))
    );
}

#[test]
fn http_handbook_create_replay_reuses_key_and_body() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"hb-new","revision":1,"status":"draft","version":1}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let first = run(port.create_handbook_article(
        "Leave policy",
        HandbookCategory::Policy,
        "Leave body",
        "key-00000001",
    ))
    .expect("first");
    let second = run(port.create_handbook_article(
        "Leave policy",
        HandbookCategory::Policy,
        "Leave body",
        "key-00000001",
    ))
    .expect("second");
    assert_eq!(first, second);
    let calls = kept.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].0, calls[1].0);
    let key_of = |call: &(String, String, Vec<(String, String)>)| {
        call.2.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
    };
    assert_eq!(key_of(&calls[0]), key_of(&calls[1]));
    assert_eq!(key_of(&calls[0]).as_deref(), Some("key-00000001"));
}

#[test]
fn http_handbook_detail_not_found_and_malformed() {
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"ARTICLE_NOT_FOUND","message":"Article revision not found."}}"#,
    );
    let port = http(missing);
    assert_eq!(run(port.get_handbook_article("gone", false, None)), Ok(None));

    let malformed = Rec::new(200, r#"{"data":{"access":{"editor":true}}}"#);
    let port = http(malformed);
    assert_eq!(
        run(port.get_handbook_article("hb1", false, None)),
        Err(AppsError::Unavailable("malformed handbook article".into()))
    );
}

#[test]
fn handbook_locked_holds_only_uncertain_outcomes() {
    let held = HandbookIntent {
        title: "Leave policy".to_owned(),
        body: "Leave body".to_owned(),
        category: HandbookCategory::Policy,
    };
    let down = AppsError::Unavailable("down".to_owned());
    assert!(handbook_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(handbook_locked(Some(&held), "key-0001", None, true));
    assert!(!handbook_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!handbook_locked(Some(&held), "", Some(&down), false));
    assert!(latch_after(false, Some(&down), false));
    assert!(!latch_after(
        true,
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(HANDBOOK_UNCERTAIN_LINE.contains("same reference"));
    assert_eq!(handbook_action_line(HandbookAction::Publish), "Article published.");
    assert!(handbook_publishable("Leave policy", "Leave body"));
    assert!(!handbook_publishable("L", "Leave body"));
    assert_eq!(
        handbook_draft("  Leave policy ", "Leave body"),
        Ok(("Leave policy".to_owned(), "Leave body".to_owned()))
    );
    let joined = join_handbook_pages(Vec::new());
    assert!(joined.items.is_empty());
    assert_eq!(handbook_cursor(None, &joined), None);
}

#[test]
fn mock_messaging_reads_roundtrip() {
    let mock = Mock::sample();
    let overview = run(mock.list_conversations()).expect("overview");
    assert_eq!(overview.rooms.len(), 1);
    assert_eq!(overview.teams.len(), 1);
    assert_eq!(room_row(&overview.rooms[0]).title, "Launch planning");
    assert_eq!(team_row(&overview.teams[0]).title, "Product team");
    let page = run(mock.list_room_messages("room1", None, None))
        .expect("history")
        .expect("room found");
    assert_eq!(page.messages.len(), 2);
    assert!(page.has_more);
    assert_eq!(older_cursor(&page), Some(40));
    let older = run(mock.list_room_messages("room1", Some(40), None))
        .expect("older")
        .expect("room found");
    let joined = join_older(page, older);
    assert_eq!(joined.messages.len(), 3);
    assert_eq!(joined.messages[0].seq, 39);
    assert!(!joined.has_more);
    let missing = run(mock.list_room_messages("gone", None, None)).expect("missing read");
    assert_eq!(missing, None);
    let members = run(mock.list_room_members("room1"))
        .expect("members")
        .expect("room found");
    assert_eq!(members.members.len(), 2);
    assert!(!members.is_team);
    let channels = run(mock.list_team_channels("team1"))
        .expect("channels")
        .expect("team found");
    assert_eq!(channels.team.name, "Product team");
    assert_eq!(channels.channels.len(), 1);
    let people = run(mock.list_people(None, None)).expect("people");
    assert_eq!(people.len(), 3);
}

#[test]
fn mock_messaging_writes_return_receipts() {
    let mock = Mock::sample();
    let room = run(mock.create_room(
        MsgRoomKind::Group,
        "Launch",
        &["user2".to_owned()],
        "key-00000001",
    ))
    .expect("room");
    assert_eq!(room.status, "created");
    assert_eq!(room.seq, 0);
    let sent = run(mock.send_message("room1", "Hello", "key-00000001")).expect("send");
    assert_eq!(sent.id, "message-key-00000001");
    assert_eq!(sent.seq, 42);
    let read = run(mock.mark_room_read("room1", 41, "key-00000001")).expect("read");
    assert_eq!(read.id, "room1");
    assert_eq!(read.seq, 41);
    let managed = run(mock.manage_room(
        "room1",
        "Renamed",
        &["user2".to_owned()],
        2,
        "key-00000001",
    ))
    .expect("manage room");
    assert_eq!(managed.version, 3);
    let team = run(mock.create_team("Ops", &[], "key-00000001")).expect("team");
    assert_eq!(team.room_id.as_deref(), Some("general-key-00000001"));
    let channel = run(mock.create_channel("team1", "Design", false, &[], "key-00000001"))
        .expect("channel");
    assert_eq!(channel.room_id, None);
    let managed_team = run(mock.manage_team("team1", "Ops two", &[], 1, "key-00000001"))
        .expect("manage team");
    assert_eq!(managed_team.version, 2);
}

#[test]
fn mock_messaging_failures_map_without_success() {
    let mut mock = Mock::sample();
    mock.fail = Some(AppsError::Forbidden("members only".to_owned()));
    assert_eq!(
        run(mock.send_message("room1", "Hello", "key-00000001")),
        Err(AppsError::Forbidden("members only".to_owned()))
    );
    assert_eq!(
        run(mock.list_conversations()),
        Err(AppsError::Forbidden("members only".to_owned()))
    );
}

#[test]
fn http_messaging_overview_success_records_request() {
    let rec = Rec::new(
        200,
        r#"{"data":{"teams":[{"id":"team1","organizationManaged":false,"companyId":"co1","name":"Product team","ownerId":"user1","version":1,"members":["user1","user2"],"createdAt":10}],"rooms":[{"id":"room1","organizationNodeId":null,"kind":"group","name":"Launch planning","ownerId":"user1","teamId":null,"private":false,"version":2,"lastSeq":41,"unread":2,"preview":"See you at nine","members":["user1","user2"],"lastMessageAt":400,"updatedAt":400}],"purchase":{"newWork":true,"settleExisting":true,"history":true,"revision":"r1","codes":{"newWork":"ok","settleExisting":"ok","history":"ok"}}}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let overview = run(port.list_conversations()).expect("overview");
    assert_eq!(overview.rooms[0].unread, 2);
    assert_eq!(overview.teams[0].name, "Product team");
    assert_eq!(overview.history_access, Some(true));
    assert_eq!(overview.new_work, Some(true));
    let calls = kept.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/messaging"
    );
}

#[test]
fn http_messaging_history_success_and_cursors() {
    let rec = Rec::new(
        200,
        r#"{"data":{"room":{"id":"room1","organizationNodeId":null,"kind":"group","name":"Launch planning","ownerId":"user1","teamId":null,"private":false,"version":2,"lastSeq":41,"unread":2,"preview":"See you at nine","members":["user1","user2"],"lastMessageAt":400,"updatedAt":400},"messages":[{"id":"message-40","roomId":"room1","seq":40,"senderId":"user2","senderName":"Bo","body":"Plan is set","createdAt":340,"files":[]},{"id":"message-41","roomId":"room1","seq":41,"senderId":"user2","senderName":"Bo","body":"","createdAt":341,"files":[{"id":"file-1"}]}],"hasMore":true}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let page = run(port.list_room_messages("room1", Some(50), None))
        .expect("history")
        .expect("room found");
    assert_eq!(page.messages.len(), 2);
    assert_eq!(page.messages[1].file_count, 1);
    assert_eq!(older_cursor(&page), Some(40));
    let calls = kept.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/messaging/rooms/room1/messages?limit=50&before=50"
    );
}

#[test]
fn http_messaging_history_not_found_codes() {
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"ROOM_NOT_FOUND","message":"gone"}}"#,
    );
    let port = http(missing);
    assert_eq!(
        run(port.list_room_messages("gone", None, None)),
        Ok(None)
    );
    let generic = Rec::new(404, r#"{"error":{"code":"OTHER_NOT_FOUND","message":"gone"}}"#);
    let port = http(generic);
    assert_eq!(
        run(port.list_room_messages("gone", None, None)),
        Err(AppsError::NotFound)
    );
    let chat = Rec::new(
        404,
        r#"{"error":{"code":"CHAT_NOT_FOUND","message":"gone"}}"#,
    );
    let port = http(chat);
    assert_eq!(run(port.list_room_members("gone")), Ok(None));
}

#[test]
fn http_messaging_validation_makes_no_calls() {
    let rec = Rec::postable(200, "{}");
    let kept = rec.clone();
    let port = http(rec);
    assert_eq!(
        run(port.send_message("room1", "   ", "key-00000001")),
        Err(AppsError::Invalid("message text is required".into()))
    );
    assert_eq!(
        run(port.send_message(
            "room1",
            &"x".repeat(5001),
            "key-00000001"
        )),
        Err(AppsError::Invalid("message text is too long".into()))
    );
    assert_eq!(
        run(port.create_room(MsgRoomKind::Group, "  ", &[], "key-00000001")),
        Err(AppsError::Invalid("conversation name is required".into()))
    );
    assert_eq!(
        run(port.create_room(
            MsgRoomKind::Direct,
            "",
            &["user2".to_owned(), "user3".to_owned()],
            "key-00000001",
        )),
        Err(AppsError::Invalid("choose one person for a direct chat".into()))
    );
    assert_eq!(
        run(port.manage_room("room1", "Name", &[], 0, "key-00000001")),
        Err(AppsError::Invalid("conversation version is required".into()))
    );
    assert_eq!(
        run(port.mark_room_read("room1", -1, "key-00000001")),
        Err(AppsError::Invalid("message position is invalid".into()))
    );
    assert_eq!(
        run(port.list_room_messages("room1", Some(1), Some(2))),
        Err(AppsError::Invalid("choose one message cursor".into()))
    );
    assert_eq!(
        run(port.send_message("", "Hello", "key-00000001")),
        Err(AppsError::Invalid("conversation id is required".into()))
    );
    assert_eq!(
        run(port.send_message("room1", "Hello", "short")),
        Err(AppsError::Invalid("a valid posting key is required".into()))
    );
    assert_eq!(
        run(port.list_people(Some(&"x".repeat(161)), None)),
        Err(AppsError::Invalid("people search is too long".into()))
    );
    assert!(kept.calls().is_empty());
    assert_eq!(MSG_MAX_SEQ, 9_007_199_254_740_991);
}

#[test]
fn http_messaging_forbidden_maps_without_success() {
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"OWNER_REQUIRED","message":"owner only"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.manage_room("room1", "Name", &[], 2, "key-00000001")),
        Err(AppsError::Forbidden("owner only".into()))
    );
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"ROOM_MEMBER_REQUIRED","message":"members only"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.send_message("room1", "Hello", "key-00000001")),
        Err(AppsError::Forbidden("members only".into()))
    );
}

#[test]
fn http_messaging_send_replay_reuses_key_and_body() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"resource":"room","id":"message-key-00000001","version":1,"status":"sent","seq":42}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let first = run(port.send_message("room1", "  Hello there  ", "key-00000001")).expect("first");
    let second = run(port.send_message("room1", "Hello there", "key-00000001")).expect("second");
    assert_eq!(first, second);
    assert_eq!(first.seq, 42);
    let calls = kept.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(calls[0].0, calls[1].0);
    let key_of = |call: &(String, String, Vec<(String, String)>)| {
        call.2.iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
            .map(|(_, value)| value.clone())
    };
    assert_eq!(key_of(&calls[0]), key_of(&calls[1]));
    assert_eq!(key_of(&calls[0]).as_deref(), Some("key-00000001"));
}

#[test]
fn http_messaging_create_team_replay_checks_general_room() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"resource":"team","id":"team-new","version":1,"status":"created","roomId":"general-key-00000001"}}"#,
    );
    let port = http(rec);
    let team = run(port.create_team("Ops", &[], "key-00000001")).expect("team");
    assert_eq!(team.room_id.as_deref(), Some("general-key-00000001"));
    let wrong = Rec::postable(
        200,
        r#"{"data":{"resource":"team","id":"team-new","version":1,"status":"created","roomId":"general-other-key"}}"#,
    );
    let port = http(wrong);
    assert_eq!(
        run(port.create_team("Ops", &[], "key-00000001")),
        Err(AppsError::Unavailable("malformed team receipt".into()))
    );
}

#[test]
fn http_messaging_receipt_mismatch_fails_closed() {
    let stale = Rec::postable(
        200,
        r#"{"data":{"resource":"room","id":"room1","version":2,"status":"updated","seq":0}}"#,
    );
    let port = http(stale);
    assert_eq!(
        run(port.manage_room("room1", "Name", &[], 2, "key-00000001")),
        Err(AppsError::Unavailable("malformed conversation receipt".into()))
    );
    let wrong_resource = Rec::postable(
        200,
        r#"{"data":{"resource":"team","id":"room1","version":1,"status":"updated","seq":0}}"#,
    );
    let port = http(wrong_resource);
    assert_eq!(
        run(port.manage_room("room1", "Name", &[], 2, "key-00000001")),
        Err(AppsError::Unavailable("malformed conversation receipt".into()))
    );
}

#[test]
fn http_messaging_malformed_rows_fail_closed() {
    let bad_room = Rec::new(
        200,
        r#"{"data":{"teams":[],"rooms":[{"id":"room1","kind":"group","name":"Launch","ownerId":"user1","private":false,"version":1,"lastSeq":0}]}}"#,
    );
    let port = http(bad_room);
    assert_eq!(
        run(port.list_conversations()),
        Err(AppsError::Unavailable("malformed conversation".into()))
    );
    let bad_page = Rec::new(
        200,
        r#"{"data":{"room":{"id":"room1","organizationNodeId":null,"kind":"group","name":"Launch","ownerId":"user1","teamId":null,"private":false,"version":1,"lastSeq":2,"unread":0,"preview":null,"members":["user1"],"lastMessageAt":null,"updatedAt":null},"messages":[{"id":"m2","roomId":"room1","seq":2,"senderId":"user1","senderName":"Ada","body":"second","createdAt":2,"files":[]},{"id":"m1","roomId":"room1","seq":1,"senderId":"user1","senderName":"Ada","body":"first","createdAt":1,"files":[]}],"hasMore":false}}"#,
    );
    let port = http(bad_page);
    assert_eq!(
        run(port.list_room_messages("room1", None, None)),
        Err(AppsError::Unavailable("malformed message row".into()))
    );
}

#[test]
fn http_messaging_people_success_records_request() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"user2","name":"Bo","email":null}]}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let people = run(port.list_people(Some(" bo "), Some("team1"))).expect("people");
    assert_eq!(people.len(), 1);
    assert_eq!(people[0].email, "");
    let calls = kept.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/messaging/people?q=bo&team=team1"
    );
}

#[test]
fn messaging_draft_and_lock_helpers() {
    let held = SendIntent {
        room_id: "room1".to_owned(),
        body: "Hello".to_owned(),
    };
    let down = AppsError::Unavailable("down".to_owned());
    assert!(send_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(send_locked(Some(&held), "key-0001", None, true));
    assert!(!send_locked(
        Some(&held),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!send_locked(Some(&held), "", Some(&down), false));
    let read_held = ReadIntent {
        room_id: "room1".to_owned(),
        seq: 41,
    };
    assert!(read_locked(Some(&read_held), "key-0001", Some(&down), false));
    let room_held = RoomCreateIntent {
        kind: MsgRoomKind::Group,
        name: "Launch".to_owned(),
        members: vec!["user2".to_owned()],
    };
    assert!(room_create_locked(
        Some(&room_held),
        "key-0001",
        Some(&down),
        false
    ));
    assert!(MSG_SEND_UNCERTAIN_LINE.contains("same reference"));
    assert!(MSG_CREATE_UNCERTAIN_LINE.contains("same reference"));
    assert!(MSG_MANAGE_UNCERTAIN_LINE.contains("same reference"));
    assert!(MSG_READ_UNCERTAIN_LINE.contains("same reference"));
    assert_eq!(message_draft("  Hello  "), Ok("Hello".to_owned()));
    assert_eq!(message_draft("   "), Err("Write a message first.".to_owned()));
    assert_eq!(
        member_ids(" user2, user3,,user2 "),
        Ok(vec!["user2".to_owned(), "user3".to_owned()])
    );
    assert_eq!(
        room_draft(MsgRoomKind::Direct, "", &["user2".to_owned()]),
        Ok(("Direct chat".to_owned(), vec!["user2".to_owned()]))
    );
    assert_eq!(
        room_draft(MsgRoomKind::Group, " Launch ", &["user2".to_owned()]),
        Ok(("Launch".to_owned(), vec!["user2".to_owned()]))
    );
    assert_eq!(team_draft(" Ops "), Ok("Ops".to_owned()));
    assert!(!latch_after(
        true,
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
}

#[test]
fn calendar_drafts_validate_and_trim() {
    assert_eq!(
        announcement_draft("branch-1", "  Holiday  ", "  Closed  ", "2026-12-24", "2026-12-26"),
        Ok((
            "branch-1".to_owned(),
            "Holiday".to_owned(),
            "Closed".to_owned(),
            "2026-12-24".to_owned(),
            "2026-12-26".to_owned()
        ))
    );
    assert!(announcement_draft("branch-1", "  ", "Body", "2026-12-24", "2026-12-26").is_err());
    assert!(announcement_draft("bad id", "Title", "Body", "2026-12-24", "2026-12-26").is_err());
    assert!(announcement_draft("branch-1", "Title", "Body", "2026-12-26", "2026-12-24").is_err());
    assert!(announcement_draft("branch-1", "Title", &"x".repeat(5001), "2026-12-24", "2026-12-26").is_err());

    let timed = appointment_draft(
        "  Planning  ",
        "Weekly",
        "2026-12-02T09:00",
        "2026-12-02T10:00",
        "",
        "",
        false,
        "",
        "Room A",
        "",
        true,
        vec!["person-1".to_owned()],
    )
    .expect("timed draft");
    assert_eq!(timed.title, "Planning");
    assert_eq!(timed.timezone, "Asia/Bangkok");
    assert_eq!(timed.start_local.as_deref(), Some("2026-12-02T09:00"));
    assert!(timed.start_date.is_none());

    let all_day = appointment_draft(
        "Retreat",
        "",
        "",
        "",
        "2026-12-02",
        "2026-12-04",
        true,
        "UTC",
        "",
        "",
        false,
        Vec::new(),
    )
    .expect("all-day draft");
    assert!(all_day.all_day);
    assert_eq!(all_day.end_date.as_deref(), Some("2026-12-04"));

    assert!(appointment_draft("T", "", "2026-12-02T10:00", "2026-12-02T09:00", "", "", false, "UTC", "", "", true, Vec::new()).is_err());
    assert!(appointment_draft("T", "", "2026-12-02T09:00", "2026-12-02T10:00", "", "", false, "UTC", "", "ftp://x.test", true, Vec::new()).is_err());
    assert!(appointment_draft("T", "", "", "", "2026-12-02", "2026-12-02", true, "UTC", "", "", true, Vec::new()).is_err());
    assert!(appointment_draft("  ", "", "2026-12-02T09:00", "2026-12-02T10:00", "", "", false, "UTC", "", "", true, Vec::new()).is_err());

    assert_eq!(
        participant_ids(" person-1, person-2,,person-1 "),
        Ok(vec!["person-1".to_owned(), "person-2".to_owned()])
    );
    assert!(participant_ids("bad person").is_err());
    let many = (0..101).map(|index| format!("person-{index}")).collect::<Vec<_>>().join(",");
    assert!(participant_ids(&many).is_err());
}

#[test]
fn calendar_rows_join_cursor_and_gates() {
    let appointment = sample_cal_appointment();
    let row = event_row(&appointment);
    assert_eq!(row.title, "Planning");
    assert!(row.meta.contains("Scheduled"));
    assert!(row.meta.contains("v3"));

    let mut redacted = appointment.clone();
    redacted.redacted = true;
    let hidden = event_row(&redacted);
    assert_eq!(hidden.title, "Unavailable details");
    assert_eq!(hidden.sub, "Appointment");

    let page = sample_cal_page(vec![sample_cal_appointment(), sample_cal_announcement()], "appointments");
    assert_eq!(event_rows(&page).len(), 2);
    assert!(can_action(&appointment, "appointment.respond"));
    assert!(can_action(&appointment, "appointment.cancelled"));
    assert!(!can_action(&appointment, "appointment.status"));
    assert!(!can_action(&appointment, "announcement.status"));
    assert_eq!(status_label("no_show"), "No show");

    let mut occurrence = sample_cal_appointment();
    occurrence.occurrence_id = Some("2026-12-02T09:00".to_owned());
    let mut first = sample_cal_page(vec![sample_cal_appointment(), occurrence.clone()], "appointments");
    first.next_cursor = Some(5);
    let mut second = sample_cal_page(vec![sample_cal_appointment(), sample_cal_announcement()], "appointments");
    second.next_cursor = Some(9);
    let joined = join_event_pages(vec![first.clone(), second]);
    assert_eq!(joined.items.len(), 3);
    assert_eq!(joined.next_cursor, Some(9));
    assert_eq!(event_cursor(None, &first), Some(5));
    assert_eq!(event_cursor(Some(5), &first), None);
    let mut end = sample_cal_page(Vec::new(), "appointments");
    end.next_cursor = None;
    assert_eq!(event_cursor(None, &end), None);
}

#[test]
fn calendar_intents_and_locks_hold_only_uncertain_outcomes() {
    let draft = appointment_draft(
        "Planning",
        "",
        "2026-12-02T09:00",
        "2026-12-02T10:00",
        "",
        "",
        false,
        "UTC",
        "",
        "",
        true,
        Vec::new(),
    )
    .expect("draft");
    let held = CalSaveIntent {
        id: Some("appt-1".to_owned()),
        expected_version: Some(3),
        draft: draft.clone(),
    };
    assert!(same_cal_save_intent(&held, Some("appt-1"), Some(3), &draft));
    let mut changed = draft.clone();
    changed.title = "Other".to_owned();
    assert!(!same_cal_save_intent(&held, Some("appt-1"), Some(3), &changed));

    let announcement = CalAnnouncementIntent {
        id: None,
        expected_version: None,
        audience_id: "branch-1".to_owned(),
        title: "Holiday".to_owned(),
        content: "Closed".to_owned(),
        start_date: "2026-12-24".to_owned(),
        end_date: "2026-12-26".to_owned(),
    };
    assert!(same_cal_announcement_intent(
        &announcement, None, None, "branch-1", "Holiday", "Closed", "2026-12-24", "2026-12-26"
    ));
    assert!(!same_cal_announcement_intent(
        &announcement, None, None, "branch-1", "Holiday", "Closed", "2026-12-24", "2026-12-27"
    ));

    let action = CalAction::Respond {
        response: CalResponse::Accepted,
        occurrence_id: None,
        scope: CalScope::Series,
    };
    let held_action = CalActionIntent {
        id: "appt-1".to_owned(),
        expected_version: 3,
        action: action.clone(),
    };
    assert!(same_cal_action_intent(&held_action, "appt-1", 3, &action));
    assert!(!same_cal_action_intent(
        &held_action,
        "appt-1",
        3,
        &CalAction::Reminder { minutes: Some(15) }
    ));
    assert_eq!(cal_action_line(&action), "Response recorded: accepted.");

    let down = AppsError::Unavailable("down".to_owned());
    let denied = AppsError::Forbidden("no".to_owned());
    assert!(cal_save_locked(Some(&held), "key-0001", Some(&down), false));
    assert!(cal_save_locked(Some(&held), "key-0001", None, true));
    assert!(!cal_save_locked(Some(&held), "key-0001", Some(&denied), false));
    assert!(!cal_save_locked(Some(&held), "", Some(&down), false));
    assert!(!cal_save_locked(None, "key-0001", Some(&down), false));
    assert!(cal_announcement_locked(Some(&announcement), "key-0001", Some(&down), false));
    assert!(!cal_announcement_locked(
        Some(&announcement),
        "key-0001",
        Some(&AppsError::Conflict("changed".to_owned())),
        false
    ));
    assert!(cal_action_locked(Some(&held_action), "key-0001", Some(&down), false));
    assert!(!cal_action_locked(Some(&held_action), "key-0001", Some(&denied), false));
    assert!(CAL_SAVE_UNCERTAIN_LINE.contains("same reference"));
    assert!(CAL_ACTION_UNCERTAIN_LINE.contains("same reference"));
    assert_eq!(CAL_MAX_VERSION, 9_007_199_254_740_991);
}

#[test]
fn calendar_mock_lists_and_writes_succeed_and_replay() {
    let mock = Mock::sample();
    let page = run(mock.list_appointments(&CalQuery::default())).expect("appointments");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "appt-1");
    assert!(page.can_schedule);
    let announcements = run(mock.list_announcements(&CalQuery::default())).expect("announcements");
    assert_eq!(announcements.items[0].kind, "announcement");
    let published = run(mock.list_published_announcements()).expect("published");
    assert_eq!(published.items[0].id, "ann-1");
    assert_eq!(published.items[0].status, "published");
    let hierarchy = run(mock.list_calendar_hierarchy(0, "", 200)).expect("hierarchy");
    assert_eq!(hierarchy.people[0].name, "Ada");
    assert_eq!(hierarchy.nodes[0].kind, "company");

    let created = run(mock.create_announcement(
        "branch-1",
        "Title",
        "Body",
        "2026-12-24",
        "2026-12-26",
        "key-0001",
    ))
    .expect("create announcement");
    assert_eq!(created.status, "draft");
    assert_eq!(created.version, 1);
    let updated = run(mock.update_announcement(
        "ann-1",
        2,
        CalAnnouncementStatus::Published,
        "branch-1",
        "Title",
        "Body",
        "2026-12-24",
        "2026-12-26",
        "key-0002",
    ))
    .expect("update announcement");
    assert_eq!(updated.version, 3);
    assert_eq!(updated.status, "published");

    let draft = appointment_draft(
        "Planning",
        "",
        "2026-12-02T09:00",
        "2026-12-02T10:00",
        "",
        "",
        false,
        "UTC",
        "",
        "",
        true,
        Vec::new(),
    )
    .expect("draft");
    let first = run(mock.create_appointment(&draft, "key-0003")).expect("first");
    let second = run(mock.create_appointment(&draft, "key-0003")).expect("replay");
    assert_eq!(first, second);
    assert_eq!(first.status, "scheduled");
    let responded = run(mock.respond_appointment(
        "appt-1",
        3,
        CalResponse::Declined,
        None,
        CalScope::Series,
        "key-0004",
    ))
    .expect("respond");
    assert_eq!(responded.version, 4);
    let scoped = run(mock.set_appointment_status(
        "appt-1",
        4,
        CalAppointmentStatus::Cancelled,
        Some("2026-12-02T09:00"),
        Some(CalScope::Single),
        "key-0005",
    ))
    .expect("scoped status");
    assert_eq!(scoped.status, "scheduled");
}

#[test]
fn calendar_mock_forbidden_fails_closed() {
    let mut mock = Mock::sample();
    mock.fail = Some(AppsError::Forbidden("no role".to_owned()));
    let draft = appointment_draft(
        "Planning",
        "",
        "2026-12-02T09:00",
        "2026-12-02T10:00",
        "",
        "",
        false,
        "UTC",
        "",
        "",
        true,
        Vec::new(),
    )
    .expect("draft");
    assert_eq!(
        run(mock.create_appointment(&draft, "key-0006")),
        Err(AppsError::Forbidden("no role".to_owned()))
    );
    assert_eq!(
        run(mock.set_appointment_reminder("appt-1", 3, Some(15), "key-0006")),
        Err(AppsError::Forbidden("no role".to_owned()))
    );
    assert_eq!(
        run(mock.list_appointments(&CalQuery::default())),
        Err(AppsError::Forbidden("no role".to_owned()))
    );
    assert_eq!(
        run(mock.create_announcement("branch-1", "T", "B", "2026-12-24", "2026-12-26", "key-0006")),
        Err(AppsError::Forbidden("no role".to_owned()))
    );
}

#[test]
fn feed_story_and_revision_rows_populated() {
    let mock = Mock::sample();
    let stories = run(mock.list_stories()).expect("stories");
    assert_eq!(stories.len(), 2);
    let row = story_row(&stories[0]);
    assert_eq!(row.id, "story1");
    assert_eq!(row.title, "Launch day");
    assert_eq!(row.sub, "Ada \u{00b7} Holding");
    assert_eq!(row.meta, "sunset \u{00b7} version 2");
    let revisions = run(mock.list_post_revisions("post1")).expect("revisions");
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0].prior_version, 2);
    let row = revision_row(&revisions[0]);
    assert_eq!(row.id, "v2");
    assert_eq!(row.title, "edit \u{00b7} version 2");
    assert_eq!(row.sub, "Hello holding, revised");
}

#[test]
fn http_stories_list_parse_and_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"story1","authorId":"user1","authorName":"Ada","title":"Launch day","body":"We shipped.","theme":"sunset","audience":"Holding","version":2,"createdAt":40},{"id":"story2","authorId":"user2","authorName":"Bo","title":"Branch news","body":"Opens Saturday.","theme":"sky","audience":"Branch","version":1,"createdAt":50}],"context":{}}"#,
    );
    let port = http(rec.clone());
    let stories = run(port.list_stories()).expect("stories");
    assert_eq!(stories.len(), 2);
    assert_eq!(stories[0].title, "Launch day");
    assert_eq!(stories[0].version, 2);
    assert_eq!(stories[1].audience, "Branch");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stories"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_stories_malformed_rows_unavailable() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"story1","authorId":"user1","authorName":"Ada","title":"Launch day","body":"We shipped.","theme":"neon","audience":"Holding","version":2,"createdAt":40}]}"#,
    );
    let port = http(rec);
    assert!(matches!(
        run(port.list_stories()),
        Err(AppsError::Unavailable(_))
    ));
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"story1","authorId":"user1","authorName":"Ada","title":"Launch day","body":"We shipped.","theme":"sage","audience":"Holding","createdAt":40}]}"#,
    );
    let port = http(rec);
    assert!(matches!(
        run(port.list_stories()),
        Err(AppsError::Unavailable(_))
    ));
    let rec = Rec::new(200, r#"{"data":{"items":[]}}"#);
    let port = http(rec);
    assert!(matches!(
        run(port.list_stories()),
        Err(AppsError::Unavailable(_))
    ));
}

#[test]
fn http_publish_story_shape_receipt_and_replay() {
    let rec = Rec::postable(
        201,
        r#"{"data":{"id":"story-9","version":1,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_story(
        "  Launch day  ",
        "  We shipped.  ",
        StoryAudience::Branch,
        StoryTheme::Plum,
        "key-00000001",
    ))
    .expect("story receipt");
    assert_eq!(done.id, "story-9");
    assert_eq!(done.version, 1);
    assert_eq!(done.status, "published");
    let again = run(port.publish_story(
        "  Launch day  ",
        "  We shipped.  ",
        StoryAudience::Branch,
        StoryTheme::Plum,
        "key-00000001",
    ))
    .expect("story replay receipt");
    assert_eq!(again.id, "story-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, calls[1].0);
    assert_eq!(calls[0].1, calls[1].1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stories"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-00000001"));
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some("key-00000001"));
    assert_eq!(header(&calls[0].2, "origin"), Some("http://127.0.0.1:4100"));
    let sent = sent_body(&calls);
    assert_eq!(sent["title"], "Launch day");
    assert_eq!(sent["body"], "We shipped.");
    assert_eq!(sent["audience"], "branch");
    assert_eq!(sent["theme"], "plum");
}

#[test]
fn http_archive_story_versioned_receipt() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"story1","version":3,"status":"archived"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.archive_story("story1", 2, "key-00000001")).expect("archive receipt");
    assert_eq!(done.id, "story1");
    assert_eq!(done.version, 3);
    assert_eq!(done.status, "archived");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/stories/story1/archive"
    );
    assert_eq!(sent_body(&calls)["expectedVersion"], 2);
    let stale = Rec::postable(
        200,
        r#"{"data":{"id":"story1","version":2,"status":"archived"}}"#,
    );
    let port = http(stale);
    assert!(matches!(
        run(port.archive_story("story1", 2, "key-00000001")),
        Err(AppsError::Unavailable(_))
    ));
}

#[test]
fn http_revisions_parse_and_not_found() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"prior_version":2,"action":"edit","body":"Hello holding, revised","created_at":15},{"prior_version":1,"action":"publish","body":"Hello holding","created_at":10}]}"#,
    );
    let port = http(rec.clone());
    let revisions = run(port.list_post_revisions("post1")).expect("revisions");
    assert_eq!(revisions.len(), 2);
    assert_eq!(revisions[0].prior_version, 2);
    assert_eq!(revisions[0].action, "edit");
    assert_eq!(revisions[1].body, "Hello holding");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/revisions"
    );
    let missing = Rec::new(
        404,
        r#"{"error":{"code":"POST_NOT_FOUND","message":"unavailable"}}"#,
    );
    let port = http(missing);
    assert_eq!(
        run(port.list_post_revisions("post1")),
        Err(AppsError::NotFound)
    );
    let malformed = Rec::new(
        200,
        r#"{"data":[{"prior_version":0,"action":"edit","body":"x","created_at":1}]}"#,
    );
    let port = http(malformed);
    assert!(matches!(
        run(port.list_post_revisions("post1")),
        Err(AppsError::Unavailable(_))
    ));
}

#[test]
fn http_post_edit_retract_hide_receipts() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":4,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.edit_post("post1", 3, "  Edited body  ", "key-00000001"))
        .expect("edit receipt");
    assert_eq!(done.version, 4);
    assert_eq!(done.status, "published");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/actions"
    );
    let sent = sent_body(&calls);
    assert_eq!(sent["action"], "edit");
    assert_eq!(sent["expectedVersion"], 3);
    assert_eq!(sent["body"], "Edited body");
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":4,"status":"archived"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.retract_post("post1", "key-00000001")).expect("retract receipt");
    assert_eq!(done.status, "archived");
    let calls = rec.calls();
    let sent = sent_body(&calls);
    assert_eq!(sent["action"], "retract");
    assert!(sent.get("expectedVersion").is_none());
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":3,"status":"moderated"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.hide_post("post1", "key-00000001")).expect("hide receipt");
    assert_eq!(done.status, "moderated");
    let calls = rec.calls();
    assert_eq!(sent_body(&calls)["action"], "hide");
}

#[test]
fn http_comment_edit_remove_receipts() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"c1","version":2,"status":"published"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.edit_comment("post1", "c1", "  Fixed typo  ", "key-00000001"))
        .expect("comment edit receipt");
    assert_eq!(done.id, "c1");
    assert_eq!(done.status, "published");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/comments/c1/actions"
    );
    let sent = sent_body(&calls);
    assert_eq!(sent["action"], "edit");
    assert_eq!(sent["body"], "Fixed typo");
    assert!(sent.get("expectedVersion").is_none());
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"c1","version":2,"status":"tombstoned"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.remove_comment("post1", "c1", "key-00000001"))
        .expect("comment remove receipt");
    assert_eq!(done.status, "tombstoned");
    let calls = rec.calls();
    assert_eq!(sent_body(&calls)["action"], "remove");
}

#[test]
fn http_report_and_topic_follow_receipts() {
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"post1","version":1,"status":"reported"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.report_post("post1", "  Spam links  ", "key-00000001"))
        .expect("report receipt");
    assert_eq!(done.version, 1);
    assert_eq!(done.status, "reported");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed/post1/reports"
    );
    assert_eq!(sent_body(&calls)["reason"], "Spam links");
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"safety","version":1,"status":"followed"}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.set_topic_follow(" Safety ", true, "key-00000001"))
        .expect("topic follow receipt");
    assert_eq!(done.id, "safety");
    assert_eq!(done.status, "followed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/topics/safety/follows"
    );
    assert_eq!(sent_body(&calls)["active"], true);
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"safety","version":2,"status":"unfollowed"}}"#,
    );
    let port = http(rec);
    let done = run(port.set_topic_follow("safety", false, "key-00000001"))
        .expect("topic unfollow receipt");
    assert_eq!(done.status, "unfollowed");
}

#[test]
fn http_feed_writes_validation_makes_no_calls() {
    macro_rules! check {
        ($call:expr) => {{
            let rec = Rec::postable(
                200,
                r#"{"data":{"id":"x","version":1,"status":"published"}}"#,
            );
            let port = http(rec.clone());
            let result = $call(&port);
            assert!(
                matches!(result, Err(AppsError::Invalid(_))),
                "expected local invalid, got {result:?}"
            );
            assert!(rec.calls().is_empty(), "validation must not call transport");
        }};
    }
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.publish_story("", "Body", StoryAudience::Holding, StoryTheme::Sage, "key-00000001"))
            .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.publish_story(
            &"\u{1f600}".repeat(81),
            "Body",
            StoryAudience::Holding,
            StoryTheme::Sage,
            "key-00000001",
        ))
        .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.publish_story("Title", "   ", StoryAudience::Holding, StoryTheme::Sage, "key-00000001"))
            .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.publish_story(
            "Title",
            &"x".repeat(501),
            StoryAudience::Holding,
            StoryTheme::Sage,
            "key-00000001",
        ))
        .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.archive_story("story1", 0, "key-00000001"))
            .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.archive_story("", 1, "key-00000001"))
            .map(|_| FeedActionReceipt { id: "x".into(), version: 1, status: "published".into() })
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.edit_post("post1", 0, "Body", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.edit_post("post1", 1, "   ", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.edit_post("post1", 1, &"x".repeat(3001), "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.retract_post("", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.hide_post("post1", "short"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.edit_comment("post1", "c1", "   ", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.edit_comment("post1", "c1", &"x".repeat(10_001), "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.remove_comment("post1", "", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.report_post("post1", "   ", "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.report_post("post1", &"x".repeat(2001), "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.set_topic_follow("", true, "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.set_topic_follow("-bad", true, "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.set_topic_follow("Bad Tag!", true, "key-00000001"))
    });
    check!(|p: &HttpAppsPort<Rec>| {
        run(p.set_topic_follow(&"x".repeat(41), true, "key-00000001"))
    });
}

#[test]
fn http_feed_writes_forbidden_and_mismatch() {
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"COMMENT_AUTHOR_REQUIRED","message":"Only the current author can edit this comment."}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.edit_comment("post1", "c1", "Body", "key-00000001")),
        Err(AppsError::Forbidden(
            "Only the current author can edit this comment.".to_owned()
        ))
    );
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.report_post("post1", "Spam", "key-00000001")),
        Err(AppsError::Forbidden("No access".to_owned()))
    );
    let rec = Rec::postable(
        409,
        r#"{"error":{"code":"POST_CONTENT_CHANGED","message":"changed"}}"#,
    );
    let port = http(rec);
    assert_eq!(
        run(port.edit_post("post1", 3, "Body", "key-00000001")),
        Err(AppsError::Conflict("changed".to_owned()))
    );
    for body in [
        r#"{"data":{"id":"post1","version":4,"status":"draft"}}"#,
        r#"{"data":{"id":"post2","version":4,"status":"published"}}"#,
        r#"{"data":{"id":"post1","version":3,"status":"published"}}"#,
        r#"{"data":{"id":"post1","status":"published"}}"#,
    ] {
        let rec = Rec::postable(200, body);
        let port = http(rec);
        assert!(
            matches!(
                run(port.edit_post("post1", 3, "Body", "key-00000001")),
                Err(AppsError::Unavailable(_))
            ),
            "mismatch must fail closed: {body}"
        );
    }
    let rec = Rec::postable(
        200,
        r#"{"data":{"id":"story-9","version":2,"status":"published"}}"#,
    );
    let port = http(rec);
    assert!(matches!(
        run(port.publish_story(
            "Title",
            "Body",
            StoryAudience::Holding,
            StoryTheme::Sage,
            "key-00000001",
        )),
        Err(AppsError::Unavailable(_))
    ));
    let rec = Rec::post_unavailable("connection refused");
    let port = http(rec);
    assert_eq!(
        run(port.set_topic_follow("safety", true, "key-00000001")),
        Err(AppsError::Unavailable("connection refused".to_owned()))
    );
}

#[test]
fn mock_feed_slice_roundtrip_and_failures() {
    let mock = Mock::sample();
    let published = run(mock.publish_story(
        "Title",
        "Body",
        StoryAudience::Holding,
        StoryTheme::Sage,
        "key-0001",
    ))
    .expect("publish story");
    assert_eq!(published.status, "published");
    let archived = run(mock.archive_story("story1", 2, "key-0001")).expect("archive story");
    assert_eq!(archived.version, 3);
    assert_eq!(archived.status, "archived");
    let edited = run(mock.edit_post("post1", 3, "Body", "key-0001")).expect("edit post");
    assert_eq!(edited.version, 4);
    assert_eq!(run(mock.retract_post("post1", "key-0001")).expect("retract").status, "archived");
    assert_eq!(run(mock.hide_post("post1", "key-0001")).expect("hide").status, "moderated");
    assert_eq!(
        run(mock.edit_comment("post1", "c1", "Body", "key-0001")).expect("edit comment").status,
        "published"
    );
    assert_eq!(
        run(mock.remove_comment("post1", "c1", "key-0001")).expect("remove comment").status,
        "tombstoned"
    );
    assert_eq!(
        run(mock.report_post("post1", "Spam", "key-0001")).expect("report").status,
        "reported"
    );
    assert_eq!(
        run(mock.set_topic_follow("Safety", true, "key-0001")).expect("topic").id,
        "safety"
    );
    let denied = AppsError::Forbidden("no role".to_owned());
    let mock = failing_mock(denied.clone());
    assert_eq!(run(mock.list_stories()), Err(denied.clone()));
    assert_eq!(run(mock.list_post_revisions("post1")), Err(denied.clone()));
    assert_eq!(
        run(mock.publish_story("T", "B", StoryAudience::Holding, StoryTheme::Sage, "key-0001")),
        Err(denied.clone())
    );
    assert_eq!(run(mock.archive_story("story1", 2, "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.edit_post("post1", 3, "B", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.retract_post("post1", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.hide_post("post1", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.edit_comment("post1", "c1", "B", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.remove_comment("post1", "c1", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.report_post("post1", "Spam", "key-0001")), Err(denied.clone()));
    assert_eq!(run(mock.set_topic_follow("safety", true, "key-0001")), Err(denied));
}

#[test]
fn feed_draft_lock_and_intent_matrix() {
    assert_eq!(
        story_draft("  Title  ", "  Body  "),
        Ok(("Title".to_owned(), "Body".to_owned()))
    );
    assert!(story_draft("", "Body").is_err());
    assert!(story_draft("Title", "   ").is_err());
    assert!(story_draft(&"\u{1f600}".repeat(81), "Body").is_err());
    assert!(story_draft("Title", &"x".repeat(501)).is_err());
    assert_eq!(
        story_draft(&"\u{1f600}".repeat(80), &"x".repeat(500)).map(|(t, b)| {
            (t.chars().count(), b.chars().count())
        }),
        Ok((80, 500))
    );
    assert_eq!(report_draft("  Spam  "), Ok("Spam".to_owned()));
    assert!(report_draft("   ").is_err());
    assert!(report_draft(&"x".repeat(2001)).is_err());
    assert_eq!(post_record_draft("  Body  "), Ok("Body".to_owned()));
    assert!(post_record_draft("").is_err());
    assert!(post_record_draft(&"x".repeat(3001)).is_err());
    assert_eq!(comment_record_draft("  Body  "), Ok("Body".to_owned()));
    assert!(comment_record_draft("").is_err());
    assert!(comment_record_draft(&"x".repeat(10_001)).is_err());
    assert_eq!(tag_draft(" Safety "), Ok("safety".to_owned()));
    assert_eq!(tag_draft("a-b_c9"), Ok("a-b_c9".to_owned()));
    assert!(tag_draft("").is_err());
    assert!(tag_draft("-bad").is_err());
    assert!(tag_draft("Bad Tag!").is_err());
    assert!(tag_draft(&"x".repeat(41)).is_err());
    assert_eq!(topic_follow_line("safety", true), "Following #safety.");
    assert_eq!(topic_follow_line("safety", false), "Unfollowed #safety.");
    assert_eq!(post_record_line(PostRecordKind::Edit), "Post updated.");
    assert_eq!(post_record_line(PostRecordKind::Retract), "Post retracted.");
    assert_eq!(post_record_line(PostRecordKind::Hide), "Post hidden from the team.");
    assert_eq!(comment_record_line(CommentRecordKind::Edit), "Comment updated.");
    assert_eq!(comment_record_line(CommentRecordKind::Remove), "Comment removed.");
    let down = AppsError::Unavailable("down".to_owned());
    let held_story = StoryIntent {
        title: "Title".to_owned(),
        body: "Body".to_owned(),
        audience: StoryAudience::Holding,
        theme: StoryTheme::Sage,
    };
    assert!(same_story_intent(
        &held_story,
        "Title",
        "Body",
        StoryAudience::Holding,
        StoryTheme::Sage
    ));
    assert!(!same_story_intent(
        &held_story,
        "Title",
        "Body",
        StoryAudience::Branch,
        StoryTheme::Sage
    ));
    assert!(story_locked(Some(&held_story), "key-0001", Some(&down), false));
    assert!(story_locked(Some(&held_story), "key-0001", None, true));
    assert!(!story_locked(
        Some(&held_story),
        "key-0001",
        Some(&AppsError::Forbidden("no".to_owned())),
        false
    ));
    assert!(!story_locked(Some(&held_story), "", Some(&down), true));
    assert!(!story_locked(None, "key-0001", Some(&down), true));
    let held_archive = StoryArchiveIntent {
        id: "story1".to_owned(),
        expected_version: 2,
    };
    assert!(same_story_archive_intent(&held_archive, "story1", 2));
    assert!(!same_story_archive_intent(&held_archive, "story1", 3));
    assert!(story_archive_locked(
        Some(&held_archive),
        "key-0001",
        Some(&down),
        false
    ));
    let held_post = PostRecordIntent {
        id: "post1".to_owned(),
        kind: PostRecordKind::Edit,
        expected_version: Some(3),
        body: "Body".to_owned(),
    };
    assert!(same_post_record_intent(
        &held_post,
        "post1",
        PostRecordKind::Edit,
        Some(3),
        "Body"
    ));
    assert!(same_post_record_intent(
        &held_post,
        "post1",
        PostRecordKind::Retract,
        None,
        "anything"
    ) == false);
    assert!(post_record_locked(
        Some(&held_post),
        "key-0001",
        Some(&down),
        false
    ));
    let held_comment = CommentRecordIntent {
        post_id: "post1".to_owned(),
        comment_id: "c1".to_owned(),
        kind: CommentRecordKind::Edit,
        body: "Body".to_owned(),
    };
    assert!(same_comment_record_intent(
        &held_comment,
        "post1",
        "c1",
        CommentRecordKind::Edit,
        "Body"
    ));
    assert!(!same_comment_record_intent(
        &held_comment,
        "post1",
        "c1",
        CommentRecordKind::Edit,
        "Changed"
    ));
    assert!(comment_record_locked(
        Some(&held_comment),
        "key-0001",
        Some(&down),
        false
    ));
    let held_report = ReportIntent {
        post_id: "post1".to_owned(),
        reason: "Spam".to_owned(),
    };
    assert!(same_report_intent(&held_report, "post1", "Spam"));
    assert!(!same_report_intent(&held_report, "post1", "Other"));
    assert!(report_locked(Some(&held_report), "key-0001", Some(&down), false));
    let held_topic = TopicFollowIntent {
        tag: "safety".to_owned(),
        active: true,
    };
    assert!(same_topic_follow_intent(&held_topic, "safety", true));
    assert!(!same_topic_follow_intent(&held_topic, "safety", false));
    assert!(topic_follow_locked(
        Some(&held_topic),
        "key-0001",
        Some(&down),
        false
    ));
    assert!(!topic_follow_locked(
        Some(&held_topic),
        "key-0001",
        Some(&AppsError::Invalid("bad".to_owned())),
        false
    ));
}

#[test]
fn executive_draft_validates_dates_span_and_currency() {
    let ok = executive_draft(" 2026-01-01 ", "2026-12-31", " THB ").expect("draft");
    assert_eq!(ok.from, "2026-01-01");
    assert_eq!(ok.currency, "THB");
    assert!(executive_draft("2026-13-01", "2026-12-31", "THB").is_err());
    assert!(executive_draft("2026-02-30", "2026-12-31", "THB").is_err());
    assert!(executive_draft("2026-12-31", "2026-01-01", "THB").is_err());
    assert!(executive_draft("2026-01-01", "2027-01-03", "THB").is_err());
    assert!(executive_draft("2026-01-01", "2026-12-31", "thb").is_err());
    assert!(executive_draft("2026-01-01", "2026-12-31", "TH").is_err());
    assert!(executive_draft("", "2026-12-31", "THB").is_err());
    assert!(executive_draft("2026-01-01", "2027-01-02", "USD").is_ok());
}

#[test]
fn mock_executive_list_view_and_data_roundtrip() {
    let mock = Mock::sample();
    let library = run(mock.list_executive_reports()).expect("library");
    assert!(library.can_create);
    assert!(library.eligible);
    assert_eq!(library.access_setup[0].name, "Prim");
    let rows = executive_rows(&library);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "report-1");
    assert_eq!(rows[0].title, "Owner title");
    assert_eq!(rows[0].sub, "Quarterly sales");
    assert_eq!(rows[0].meta, "2 widgets");
    let report = run(mock.get_executive_report("report-1"))
        .expect("report read")
        .expect("report present");
    assert!(report.owner);
    assert!(report.can_edit);
    assert!(report.can_share);
    assert!(!report.locked_filters);
    assert_eq!(report.version, 4);
    assert_eq!(report.shares[0].recipient_id, "viewer-1");
    assert_eq!(report.shares[0].widget_ids, vec!["w1".to_owned()]);
    assert_eq!(report.revisions[0].version, 3);
    let widget = executive_widget_row(&report.definition.widgets[1]);
    assert_eq!(widget.sub, "available-stock · warehouse");
    assert_eq!(
        executive_widget_sub(&report.definition.widgets[0]),
        "invoiced-sales"
    );
    let absent = run(mock.get_executive_report("gone")).expect("missing read");
    assert_eq!(absent, None);
    let data = run(mock.get_executive_data("report-1", None)).expect("data read");
    assert_eq!(data.mode, "owner");
    assert_eq!(data.version, 4);
    assert_eq!(data.share_version, 0);
    assert_eq!(
        executive_value_text(&data.metrics["invoiced-sales"]),
        "{\"total\":1500}"
    );
    assert!(data.comparisons.contains_key("w2"));
    assert!(data.documents.contains_key("w3"));
    assert_eq!(
        run(mock.get_executive_data("gone", None)),
        Err(AppsError::NotFound)
    );
    let filters = ExecutiveFilters {
        from: "2026-02-01".to_owned(),
        to: "2026-03-31".to_owned(),
        currency: "USD".to_owned(),
    };
    let ranged = run(mock.get_executive_data("report-1", Some(&filters))).expect("ranged data");
    assert_eq!(ranged.mode, "owner");
}

#[test]
fn mock_executive_failures_map_without_success() {
    for error in [
        AppsError::Forbidden("role denied".to_owned()),
        AppsError::Unavailable("down".to_owned()),
        AppsError::Unauthorized,
    ] {
        let mut mock = Mock::sample();
        mock.fail = Some(error.clone());
        assert_eq!(run(mock.list_executive_reports()), Err(error.clone()));
        assert_eq!(run(mock.get_executive_report("report-1")), Err(error.clone()));
        assert_eq!(
            run(mock.get_executive_data("report-1", None)),
            Err(error)
        );
    }
}

#[test]
fn executive_max_version_matches_shared_bound() {
    assert_eq!(EXECUTIVE_MAX_VERSION, 9_007_199_254_740_991);
}

#[test]
fn notice_scope_change_and_denied_reload_clear_actionable_page() {
    let old_stamp = menu_stamp("acme", "actor-old\u{1f}company-old");
    let new_stamp = menu_stamp("acme", "actor-new\u{1f}company-new");
    let mut mock = Mock::sample();
    let shown = (
        old_stamp.clone(),
        run(mock.list_notices()).expect("notice page"),
    );
    let visible = |stamp: &str, error: Option<&AppsError>| -> Option<NoticePage> {
        if list_cleared(error) || shown.0 != stamp {
            None
        } else {
            Some(shown.1.clone())
        }
    };
    let page = visible(&old_stamp, None).expect("current scope page");
    assert_eq!(notice_rows(&page).len(), 1);
    assert_eq!(notice_rows(&page)[0].id, "notice1");
    assert!(notice_compose_ready(true, None));
    assert_eq!(visible(&new_stamp, None), None);
    for error in [
        AppsError::Forbidden("notice-denied".to_owned()),
        AppsError::Unauthorized,
        AppsError::BroadcastScope("wrong scope".to_owned()),
    ] {
        mock.fail = Some(error.clone());
        let reload = run(mock.list_notices()).expect_err("denied reload");
        assert_eq!(reload, error);
        assert!(list_cleared(Some(&reload)));
        assert_eq!(visible(&old_stamp, Some(&reload)), None);
        assert!(!notice_compose_ready(true, Some(&reload)));
    }
    mock.fail = Some(AppsError::Unavailable("down".to_owned()));
    let reload = run(mock.list_notices()).expect_err("unavailable reload");
    assert!(!list_cleared(Some(&reload)));
    assert!(visible(&old_stamp, Some(&reload)).is_some());
    assert!(notice_compose_ready(true, Some(&reload)));
}

#[test]
fn http_list_appointments_accepts_only_redacted_zero_version_rows() {
    fn body(item: &str) -> String {
        format!(
            r#"{{"data":{{"query":{{}},"from":"2026-12-01","to":"2026-12-08","items":[{item}],"nextCursor":null,"sources":[{{"source":"appointments","status":"ready"}}],"coverage":{{"shifts":0,"assigned":0,"open":0,"warnings":0,"partial":false}},"selfPersonId":"person-1","canManageRoster":false,"canSchedule":true,"canAnnounce":false,"teamDefault":false}}}}"#
        )
    }
    let item = r#"{"id":"appt-busy","source":"appointments","sourceId":"appt-busy","kind":"appointment","title":"Busy","allDay":false,"startDate":null,"endDate":null,"startsAt":1790000000000,"endsAt":1790003600000,"timezone":"Asia/Bangkok","departmentId":null,"branchId":"branch-1","participants":[],"owner":null,"status":"scheduled","version":0,"permittedActions":[],"warnings":[],"history":[],"myResponse":null,"occurrenceId":null,"seriesId":null,"redacted":true}"#;
    let rec = Rec::new(200, &body(item));
    let port = http(rec.clone());
    let page = run(port.list_appointments(&CalQuery::default())).expect("redacted page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "appt-busy");
    assert_eq!(page.items[0].version, 0);
    assert!(page.items[0].redacted);
    assert!(page.items[0].permitted_actions.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/calendar/appointments?view=week&timezone=Asia%2FBangkok&limit=100"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    for (_, value) in &calls[0].2 {
        assert_ne!(value, "stale");
    }
    let denied = [
        item.replace(",\"redacted\":true", ""),
        item.replace("\"redacted\":true", "\"redacted\":false"),
        item.replace(
            "\"permittedActions\":[]",
            "\"permittedActions\":[\"appointment.save\"]",
        ),
    ];
    for row in &denied {
        let rec = Rec::new(200, &body(row));
        let port = http(rec.clone());
        assert!(
            matches!(
                run(port.list_appointments(&CalQuery::default())),
                Err(AppsError::Unavailable(_))
            ),
            "row: {row}"
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn notice_retry_reuses_key_and_keeps_selection_until_denied_reload() {
    let mut mock = Mock::sample();
    let page = run(mock.list_notices()).expect("notice page");
    let picked = "notice1".to_owned();
    let (title, body) =
        notice_draft(" Road closure ", " Gate B closed ").expect("notice draft");
    let held = NoticeIntent {
        title,
        body,
        audience: NoticeAudience::Branch,
        audience_id: "bkk".to_owned(),
        recipients: vec![],
    };
    let rec = Rec::post_unavailable("connection refused");
    let port = http(rec.clone());
    let first = run(port.publish_notice(
        &held.title,
        &held.body,
        held.audience,
        &held.audience_id,
        "key-00000001",
    ))
    .expect_err("transport down");
    assert_eq!(
        first,
        AppsError::Unavailable("connection refused".to_owned())
    );
    assert!(notice_locked(
        Some(&held),
        "key-00000001",
        Some(&first),
        false
    ));
    assert!(!browse_cleared(Some(&first)));
    assert!(same_notice_intent(
        &held,
        "Road closure",
        "Gate B closed",
        NoticeAudience::Branch,
        "bkk",
        &[]
    ));
    let second = run(port.publish_notice(
        &held.title,
        &held.body,
        held.audience,
        &held.audience_id,
        "key-00000001",
    ))
    .expect_err("transport still down");
    assert_eq!(second, first);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        header(&calls[1].2, "idempotency-key"),
        Some("key-00000001")
    );
    assert_eq!(sent_body(&calls)["title"], "Road closure");
    mock.fail = Some(AppsError::Unavailable("down".to_owned()));
    let reload = run(mock.list_notices()).expect_err("unavailable reload");
    assert!(!list_cleared(Some(&reload)));
    let want = if list_cleared(Some(&reload)) {
        None
    } else {
        Some(picked.clone())
    };
    assert_eq!(want.as_deref(), Some("notice1"));
    assert_eq!(notice_rows(&page)[0].id, "notice1");
    assert!(notice_compose_ready(true, Some(&reload)));
    mock.fail = None;
    assert_eq!(
        run(mock.get_notice(&picked))
            .expect("notice record")
            .expect("picked notice")
            .id,
        "notice1"
    );
    mock.fail = Some(AppsError::Forbidden("notice-denied".to_owned()));
    let reload = run(mock.list_notices()).expect_err("denied reload");
    assert!(list_cleared(Some(&reload)));
    let want = if list_cleared(Some(&reload)) {
        None
    } else {
        Some(picked.clone())
    };
    assert_eq!(want, None);
    assert!(!notice_compose_ready(true, Some(&reload)));
    let rec = Rec::postable(
        403,
        r#"{"error":{"code":"AUDIENCE_FORBIDDEN","message":"Your role cannot send branch notices."}}"#,
    );
    let port = http(rec.clone());
    let denied = run(port.publish_notice(
        &held.title,
        &held.body,
        held.audience,
        &held.audience_id,
        "key-00000001",
    ))
    .expect_err("forbidden publish");
    assert_eq!(
        denied,
        AppsError::Forbidden("Your role cannot send branch notices.".to_owned())
    );
    assert!(!notice_locked(
        Some(&held),
        "key-00000001",
        Some(&denied),
        false
    ));
    assert!(browse_cleared(Some(&denied)));
    assert_eq!(
        notice_draft("", ""),
        Err("Write a notice title first.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_publish_post_feff_readback_matches_server_js_trim() {
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"Hello holding","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.publish_post(
        "\u{feff}  Hello holding  \u{feff}",
        PostAudience::Holding,
        "key-00000001",
    ))
    .expect("posted post verifies against js-trimmed readback");
    assert_eq!(done.id, "post-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[1].0, "GET");
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/posts/post-1"
    );
    assert_eq!(sent_body(&calls)["body"], "Hello holding");
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        "{\"data\":{\"id\":\"post-1\",\"kind\":\"post\",\"author_name\":\"Ada\",\"body\":\"Hello\\uFEFFholding\",\"audienceLabel\":\"Everyone in the company\",\"commentCount\":0,\"appreciationCount\":0,\"appreciated\":false,\"followed\":false,\"created_at\":10}}",
    );
    let port = http(rec.clone());
    run(port.publish_post(
        "Hello\u{feff}holding",
        PostAudience::Holding,
        "key-00000001",
    ))
    .expect("interior feff is preserved by server and readback");
    assert_eq!(sent_body(&rec.calls())["body"], "Hello\u{feff}holding");
}

#[test]
fn http_publish_post_feff_only_body_rejected_without_call() {
    let rec = Rec::postable_with_readback(
        200,
        r#"{"data":{"id":"post-1","version":1,"status":"published"}}"#,
        200,
        r#"{"data":{"id":"post-1","kind":"post","author_name":"Ada","body":"\ufeff","audienceLabel":"Everyone in the company","commentCount":0,"appreciationCount":0,"appreciated":false,"followed":false,"created_at":10}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.publish_post(
            "\u{feff} \u{feff}",
            PostAudience::Holding,
            "key-00000001"
        )),
        Err(AppsError::Invalid("post text is required".to_owned()))
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn social_drafts_strip_feff_edges_like_server_js_trim() {
    assert_eq!(
        post_draft("\u{feff}  Hello holding  \u{feff}"),
        Ok("Hello holding".to_owned())
    );
    assert_eq!(
        post_draft("\u{feff} \u{feff}"),
        Err("Write a post first.".to_owned())
    );
    assert_eq!(
        comment_draft("\u{feff}Thanks\u{feff}"),
        Ok("Thanks".to_owned())
    );
    assert_eq!(
        comment_draft("\u{feff}"),
        Err("Write a comment first.".to_owned())
    );
    assert_eq!(
        story_draft("\u{feff}Launch\u{feff}", "\u{feff}We shipped\u{feff}"),
        Ok(("Launch".to_owned(), "We shipped".to_owned()))
    );
    assert_eq!(
        story_draft("\u{feff}", "Body"),
        Err("Give the story a title first.".to_owned())
    );
    assert_eq!(
        notice_draft("\u{feff}Road closure\u{feff}", "\u{feff}Gate B closed\u{feff}"),
        Ok(("Road closure".to_owned(), "Gate B closed".to_owned()))
    );
    assert_eq!(
        notice_draft("\u{feff}", "Body"),
        Err("Write a notice title first.".to_owned())
    );
}

#[test]
fn entry_allowed_member_sees_holding_data_in_own_scope_only() {
    let mock = Mock::sample();
    let posts = run(mock.list_posts(None)).expect("member post page");
    assert_eq!(post_rows(&posts).len(), 2);
    assert_eq!(post_rows(&posts)[0].id, "post1");
    let notices = run(mock.list_notices()).expect("member notice page");
    assert_eq!(notice_rows(&notices).len(), 1);
    assert_eq!(notice_rows(&notices)[0].id, "notice1");
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"nextCursor":null,"hasMore":false},"context":{}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let page = run(port.list_posts(None)).expect("member http post page");
    assert_eq!(post_rows(&page).len(), 1);
    assert_eq!(post_rows(&page)[0].title, "Ada");
    assert_eq!(kept.calls().len(), 1);
    assert_eq!(
        kept.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/feed"
    );
    let acme_stamp = menu_stamp("acme", "actor-1");
    let northstar_stamp = menu_stamp("northstar", "actor-9");
    let own = menu_entry(&menu_form(), &acme_stamp);
    let mut foreign_form = menu_form();
    foreign_form.id = "leave-record".to_owned();
    foreign_form.title = "Leave record".to_owned();
    let foreign = menu_entry(&foreign_form, &northstar_stamp);
    let seen = vec![own.clone(), foreign.clone()];
    assert_eq!(scoped_menus(&seen, &acme_stamp), vec![own.clone()]);
    assert_eq!(scoped_menus(&seen, &northstar_stamp), vec![foreign.clone()]);
    assert_eq!(
        restore_entry(&seen, &acme_stamp, "shift-record"),
        Some(own.clone())
    );
    assert_eq!(restore_entry(&seen, &acme_stamp, "leave-record"), None);
    assert_eq!(restore_entry(&seen, &northstar_stamp, "shift-record"), None);
}

#[test]
fn entry_signed_out_and_other_holding_fail_closed_without_data() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_posts(None)).expect_err("signed-out posts must fail");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(error_line(&err).contains("Sign-in required"));
    assert!(list_cleared(Some(&err)));
    assert!(browse_cleared(Some(&err)));
    assert!(retryable(&err));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_notices()).expect_err("signed-out notices must fail");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(list_cleared(Some(&err)));
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let err = run(port.list_posts(None)).expect_err("other-holding posts must fail");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert_eq!(error_line(&err), "No access");
    assert_ne!(error_line(&err), error_line(&AppsError::Unauthorized));
    assert!(list_cleared(Some(&err)));
    assert!(browse_cleared(Some(&err)));
    let err = run(port.list_notices()).expect_err("other-holding notices must fail");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    assert_eq!(kept.calls().len(), 2);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"BROADCAST_SCOPE","message":"Choose an audience inside your current scope."}}"#,
    ));
    let err = run(port.list_notices()).expect_err("wrong-scope notices must fail");
    assert_eq!(
        err,
        AppsError::BroadcastScope("Choose an audience inside your current scope.".to_owned())
    );
    assert!(list_cleared(Some(&err)));
    assert!(browse_cleared(Some(&err)));
    let mut mock = Mock::sample();
    mock.fail = Some(AppsError::Forbidden("No access".to_owned()));
    let err = run(mock.list_posts(None)).expect_err("denied mock posts must fail");
    assert!(list_cleared(Some(&err)));
}

#[test]
fn screens_post_and_notice_duplicate_slots_allow_member_and_deny_other_holding() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"id":"post1","kind":"post","authorId":"u1","authorName":"Ada","body":"Hello","audience":"Holding","commentCount":3,"appreciationCount":2,"appreciated":true,"followed":false,"createdAt":10}],"nextCursor":null,"hasMore":false},"context":{}}"#,
    ));
    let page = run(port.list_posts(None)).expect("member main-slot posts");
    assert_eq!(post_rows(&page)[0].id, "post1");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"post1","kind":"post","author_name":"Ada","body":"Hello","audienceLabel":"Everyone in the company","commentCount":3,"appreciationCount":5,"appreciated":false,"followed":true,"created_at":10},"context":{}}"#,
    ));
    let post = run(port.get_post("post1"))
        .expect("member record-slot post")
        .expect("picked post");
    assert_eq!(post.id, "post1");
    assert_eq!(post.body, "Hello");
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"notice1","title":"Road closure","accepted_count":12,"created_at":30,"delivered_count":9}],"context":{}}"#,
    ));
    let page = run(port.list_notices()).expect("member main-slot notices");
    assert_eq!(notice_rows(&page)[0].id, "notice1");
    let port = http(Rec::new(
        200,
        r#"{"data":{"id":"notice1","title":"Road closure","body":"Gate B closed","recipient_count":12,"created_at":30,"acceptedCount":12,"completedCount":12},"context":{}}"#,
    ));
    let notice = run(port.get_notice("notice1"))
        .expect("member record-slot notice")
        .expect("picked notice");
    assert_eq!(notice.body, "Gate B closed");
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let err = run(port.list_posts(None)).expect_err("other-holding main-slot posts");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    let err = run(port.get_post("post1")).expect_err("other-holding record-slot post");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    let err = run(port.list_notices()).expect_err("other-holding main-slot notices");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    let err = run(port.get_notice("notice1")).expect_err("other-holding record-slot notice");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    let calls = kept.calls();
    assert_eq!(calls.len(), 4);
    assert!(calls[0].1.ends_with("/holdings/acme/feed"));
    assert!(calls[1].1.ends_with("/holdings/acme/posts/post1"));
    assert!(calls[2].1.ends_with("/holdings/acme/inbox/notices"));
    assert!(calls[3].1.ends_with("/holdings/acme/inbox/notices/notice1"));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_posts(None)).expect_err("signed-out main-slot posts");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(list_cleared(Some(&err)));
    let err = run(port.get_post("post1")).expect_err("signed-out record-slot post");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(list_cleared(Some(&err)));
}

#[test]
fn work_j7_staff_slots_allow_member_and_deny_other_holding() {
    let task = r#"{"id":"task-1","title":"Prepare meeting room","description":"Check supplies","creator_user_id":"user1","assignee_user_id":"user2","state":"ready","project_id":null,"due_at":null,"source_post_id":null,"blocked_reason":null,"revision":1,"version":1,"start_approvers_json":"[]","completion_approvers_json":"[]","active_delegation_id":null,"created_at":100,"updated_at":110}"#;
    let rec = Rec::new(200, &format!(r#"{{"data":[{task}]}}"#));
    let kept = rec.clone();
    let port = http(rec);
    let tasks = run(port.list_staff_tasks(None)).expect("member main-slot staff tasks");
    assert_eq!(tasks.len(), 1);
    let rows = staff_rows(&tasks);
    assert_eq!(rows[0].id, "task-1");
    assert_eq!(rows[0].title, "Prepare meeting room");
    assert_eq!(rows[0].meta, "Ready");
    assert_eq!(
        kept.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/staff-tasks"
    );
    let detail_body = format!(
        r#"{{"data":{{"task":{task},"permitted_actions":["save-progress"],"blocked_reason":null,"approval":{{"state":"pending","phase":null,"can_decide":false,"blocked_reason":null,"steps":[]}},"delegation":null,"delegation_history":[],"attachments":[]}}}}"#
    );
    let port = http(Rec::new(200, &detail_body));
    let detail = run(port.get_staff_task("task-1"))
        .expect("member record-slot staff task")
        .expect("picked staff task");
    assert_eq!(detail.task.id, "task-1");
    assert_eq!(detail.permitted_actions, vec!["save-progress".to_owned()]);
    assert!(!detail.can_decide);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let err = run(port.list_staff_tasks(None)).expect_err("other-holding main-slot staff");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    assert_eq!(
        staff_open_id(&Some("task-1".to_owned()), list_cleared(Some(&err))),
        None
    );
    assert_eq!(
        staff_open_id(&Some("task-1".to_owned()), false),
        Some("task-1".to_owned())
    );
    let err = run(port.get_staff_task("task-1")).expect_err("other-holding record-slot staff");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    assert_eq!(kept.calls().len(), 2);
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_staff_tasks(None)).expect_err("signed-out main-slot staff");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(list_cleared(Some(&err)));
    let own_key = staff_record_key(&menu_stamp("acme", "actor-1"), "task-1");
    let foreign_key = staff_record_key(&menu_stamp("northstar", "actor-9"), "task-1");
    assert!(staff_record_current(Some(&own_key), &own_key));
    assert!(!staff_record_current(Some(&own_key), &foreign_key));
}

#[test]
fn knowledge_j9_handbook_slots_allow_member_and_deny_other_holding() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"access":{"owner":false,"editor":true},"articles":[{"id":"hb1","page_key":"leave-policy","version":2,"archived":0,"revision":1,"title":"Leave policy","category":"policy","excerpt":"How leave works","published_at":100}],"previousCursor":null,"nextCursor":null,"hasMore":false}}"#,
    ));
    let page = run(port.list_handbook(None, false, None)).expect("member main-slot handbook");
    assert_eq!(handbook_rows(&page).len(), 1);
    assert_eq!(handbook_rows(&page)[0].id, "hb1");
    let port = http(Rec::new(
        200,
        r#"{"data":{"access":{"owner":true,"editor":true},"article":{"archived":0,"draft_revision":2,"id":"hb1","published_revision":1,"version":2},"history":[{"category":"policy","created_at":80,"created_by":"editor1","published_at":100,"published_by":"editor1","revision":1,"title":"Leave policy"}],"revision":{"body":"Leave body","category":"policy","created_at":90,"created_by":"editor1","published_at":null,"published_by":null,"revision":2,"title":"Leave policy"}}}"#,
    ));
    let detail = run(port.get_handbook_article("hb1", false, None))
        .expect("member record-slot handbook")
        .expect("picked handbook article");
    assert_eq!(detail.id, "hb1");
    assert_eq!(detail.version, 2);
    assert_eq!(detail.revision.body, "Leave body");
    assert_eq!(detail.history.len(), 1);
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"MEMBERSHIP_REQUIRED","message":"No access"}}"#,
    );
    let kept = rec.clone();
    let port = http(rec);
    let err = run(port.list_handbook(None, false, None))
        .expect_err("other-holding main-slot handbook");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    let err = run(port.get_handbook_article("hb1", false, None))
        .expect_err("other-holding record-slot handbook");
    assert_eq!(err, AppsError::Forbidden("No access".to_owned()));
    assert!(list_cleared(Some(&err)));
    assert_eq!(kept.calls().len(), 2);
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_handbook(None, false, None))
        .expect_err("signed-out main-slot handbook");
    assert_eq!(err, AppsError::Unauthorized);
    assert!(list_cleared(Some(&err)));
    let own_key = handbook_record_key(&menu_stamp("acme", "actor-1"), "hb1");
    let foreign_key = handbook_record_key(&menu_stamp("northstar", "actor-9"), "hb1");
    assert!(handbook_record_current(Some(&own_key), &own_key));
    assert!(!handbook_record_current(Some(&own_key), &foreign_key));
}
