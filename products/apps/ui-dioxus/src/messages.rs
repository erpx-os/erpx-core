use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AppsError, AppsPort, ConversationOverview, ConversationPage, MembersPage, MsgChannel,
    MsgMessage, MsgPerson, MsgRoom, MsgRoomKind, MsgTeam,
};
use crate::screens::{
    Row, View, browse_cleared, fail_block, finds, latch_after, list_cleared, menu_stamp,
    showing_line, view,
};

const CSS: &str = include_str!("apps.css");

pub const MSG_SEND_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this message may already have been sent. Try again resends exactly this text under the same reference, so it cannot send a duplicate. Sending is locked until this resolves; changing conversation or workspace scope discards the held reference.";
pub const MSG_CREATE_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this conversation may already have been created. Try again resends exactly these details under the same reference, so it cannot create a duplicate. Creating is locked until this resolves; changing workspace scope discards the held reference.";
pub const MSG_MANAGE_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this change may already have been recorded. Try again resends exactly these details under the same reference, so it cannot record a duplicate. Changes are locked until this resolves; changing workspace scope discards the held reference.";
pub const MSG_READ_UNCERTAIN_LINE: &str = "Result unknown \u{2014} this read position may already have been recorded. Try again resends exactly this position under the same reference. The position stays held until this resolves; changing conversation or workspace scope discards it.";

pub fn kind_label(kind: MsgRoomKind) -> &'static str {
    match kind {
        MsgRoomKind::Direct => "Direct message",
        MsgRoomKind::Group => "Group chat",
        MsgRoomKind::Channel => "Channel",
    }
}

pub fn room_title(room: &MsgRoom) -> String {
    if room.name.trim().is_empty() {
        kind_label(room.kind).to_owned()
    } else {
        room.name.clone()
    }
}

pub fn room_row(room: &MsgRoom) -> Row {
    Row {
        id: room.id.clone(),
        title: room_title(room),
        sub: room
            .preview
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| kind_label(room.kind).to_owned()),
        meta: if room.unread > 0 {
            format!("{} unread", room.unread)
        } else {
            room.id.clone()
        },
    }
}

pub fn team_row(team: &MsgTeam) -> Row {
    Row {
        id: team.id.clone(),
        title: team.name.clone(),
        sub: "Team".to_owned(),
        meta: format!("{} members", team.members.len()),
    }
}

pub fn channel_row(channel: &MsgChannel) -> Row {
    Row {
        id: channel.id.clone(),
        title: channel.name.clone(),
        sub: if channel.private {
            "Private channel".to_owned()
        } else {
            "Standard channel".to_owned()
        },
        meta: format!("{} messages", channel.last_seq),
    }
}

pub fn person_row(person: &MsgPerson) -> Row {
    Row {
        id: person.id.clone(),
        title: person.name.clone(),
        sub: person.email.clone(),
        meta: person.id.clone(),
    }
}

pub fn member_ids(text: &str) -> Result<Vec<String>, String> {
    let mut seen = BTreeSet::new();
    let mut members = Vec::new();
    for part in text.split(',') {
        let member = part.trim();
        if member.is_empty() {
            continue;
        }
        if member.encode_utf16().count() > 160 {
            return Err("Keep member ids under 160 characters.".to_owned());
        }
        if seen.insert(member.to_owned()) {
            members.push(member.to_owned());
        }
    }
    if members.len() > 100 {
        return Err("Keep members under 100 people.".to_owned());
    }
    Ok(members)
}

pub fn message_draft(body: &str) -> Result<String, String> {
    let body = body.trim();
    if body.is_empty() {
        return Err("Write a message first.".to_owned());
    }
    if body.encode_utf16().count() > 5000 {
        return Err("Keep messages under 5,000 characters.".to_owned());
    }
    Ok(body.to_owned())
}

pub fn room_draft(
    kind: MsgRoomKind,
    name: &str,
    members: &[String],
) -> Result<(String, Vec<String>), String> {
    let name = name.trim();
    if kind == MsgRoomKind::Direct {
        let mut unique = BTreeSet::new();
        for member in members {
            unique.insert(member.clone());
        }
        if unique.len() != 1 {
            return Err("Choose one person for a direct chat.".to_owned());
        }
        if name.encode_utf16().count() > 120 {
            return Err("Keep conversation names under 120 characters.".to_owned());
        }
        let wire = if name.is_empty() {
            "Direct chat".to_owned()
        } else {
            name.to_owned()
        };
        return Ok((wire, members.to_owned()));
    }
    if name.is_empty() {
        return Err("Write a conversation name first.".to_owned());
    }
    if name.encode_utf16().count() > 120 {
        return Err("Keep conversation names under 120 characters.".to_owned());
    }
    Ok((name.to_owned(), members.to_owned()))
}

pub fn team_draft(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Write a team name first.".to_owned());
    }
    if name.encode_utf16().count() > 120 {
        return Err("Keep team names under 120 characters.".to_owned());
    }
    Ok(name.to_owned())
}

pub fn channel_draft(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Write a channel name first.".to_owned());
    }
    if name.encode_utf16().count() > 120 {
        return Err("Keep channel names under 120 characters.".to_owned());
    }
    Ok(name.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendIntent {
    pub room_id: String,
    pub body: String,
}

pub fn same_send_intent(held: &SendIntent, room_id: &str, body: &str) -> bool {
    held.room_id == room_id && held.body == body
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomCreateIntent {
    pub kind: MsgRoomKind,
    pub name: String,
    pub members: Vec<String>,
}

pub fn same_room_create_intent(
    held: &RoomCreateIntent,
    kind: MsgRoomKind,
    name: &str,
    members: &[String],
) -> bool {
    held.kind == kind && held.name == name && held.members == members
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamCreateIntent {
    pub name: String,
    pub members: Vec<String>,
}

pub fn same_team_create_intent(
    held: &TeamCreateIntent,
    name: &str,
    members: &[String],
) -> bool {
    held.name == name && held.members == members
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelCreateIntent {
    pub team_id: String,
    pub name: String,
    pub private: bool,
    pub members: Vec<String>,
}

pub fn same_channel_create_intent(
    held: &ChannelCreateIntent,
    team_id: &str,
    name: &str,
    private: bool,
    members: &[String],
) -> bool {
    held.team_id == team_id && held.name == name && held.private == private && held.members == members
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomManageIntent {
    pub room_id: String,
    pub name: String,
    pub members: Vec<String>,
    pub expected_version: i64,
}

pub fn same_room_manage_intent(
    held: &RoomManageIntent,
    room_id: &str,
    name: &str,
    members: &[String],
    expected_version: i64,
) -> bool {
    held.room_id == room_id
        && held.name == name
        && held.members == members
        && held.expected_version == expected_version
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamManageIntent {
    pub team_id: String,
    pub name: String,
    pub members: Vec<String>,
    pub expected_version: i64,
}

pub fn same_team_manage_intent(
    held: &TeamManageIntent,
    team_id: &str,
    name: &str,
    members: &[String],
    expected_version: i64,
) -> bool {
    held.team_id == team_id
        && held.name == name
        && held.members == members
        && held.expected_version == expected_version
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadIntent {
    pub room_id: String,
    pub seq: i64,
}

pub fn same_read_intent(held: &ReadIntent, room_id: &str, seq: i64) -> bool {
    held.room_id == room_id && held.seq == seq
}

pub fn send_locked(
    held: Option<&SendIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn room_create_locked(
    held: Option<&RoomCreateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn team_create_locked(
    held: Option<&TeamCreateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn channel_create_locked(
    held: Option<&ChannelCreateIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn room_manage_locked(
    held: Option<&RoomManageIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn team_manage_locked(
    held: Option<&TeamManageIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn read_locked(
    held: Option<&ReadIntent>,
    key: &str,
    error: Option<&AppsError>,
    latched: bool,
) -> bool {
    held.is_some()
        && !key.is_empty()
        && (latched || matches!(error, Some(AppsError::Unavailable(_))))
}

pub fn older_cursor(page: &ConversationPage) -> Option<i64> {
    if page.has_more {
        page.messages.first().map(|message| message.seq)
    } else {
        None
    }
}

pub fn join_older(current: ConversationPage, older: ConversationPage) -> ConversationPage {
    let mut by_seq: BTreeMap<i64, MsgMessage> = BTreeMap::new();
    for message in older.messages {
        by_seq.insert(message.seq, message);
    }
    for message in current.messages {
        by_seq.insert(message.seq, message);
    }
    ConversationPage {
        room: current.room.clone(),
        messages: by_seq.into_values().collect(),
        has_more: older.has_more,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConvOpen {
    Room(String),
    Team(String),
}

impl ConvOpen {
    pub fn id(&self) -> &str {
        match self {
            Self::Room(id) | Self::Team(id) => id,
        }
    }

    pub fn noun(&self) -> &'static str {
        match self {
            Self::Room(_) => "conversation",
            Self::Team(_) => "team",
        }
    }
}

pub fn conversation_hits(rooms: &[MsgRoom], query: &str) -> Vec<MsgRoom> {
    rooms
        .iter()
        .filter(|room| finds(&room_row(room), query))
        .cloned()
        .collect()
}

pub fn team_hits(teams: &[MsgTeam], query: &str) -> Vec<MsgTeam> {
    teams
        .iter()
        .filter(|team| finds(&team_row(team), query))
        .cloned()
        .collect()
}

static MSG_REVISIONS: GlobalSignal<BTreeMap<String, u64>> =
    GlobalSignal::new(|| BTreeMap::<String, u64>::new());

pub fn msg_revision_of(map: &BTreeMap<String, u64>, key: &str) -> u64 {
    map.get(key).copied().unwrap_or(0)
}

pub fn bump_msg_revision(map: &mut BTreeMap<String, u64>, key: &str) {
    let next = map.get(key).copied().unwrap_or(0) + 1;
    map.insert(key.to_owned(), next);
}

fn shared_msg_revision(key: &str) -> u64 {
    let store = MSG_REVISIONS.read();
    msg_revision_of(&store, key)
}

fn bump_shared_msg_revision(key: &str) {
    let mut store = MSG_REVISIONS.write();
    bump_msg_revision(&mut store, key);
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "app-head",
            p { class: "app-eyebrow", "Apps \u{00b7} {slug}" }
            h1 { class: "app-title", "{title}" }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "app-empty",
            p { class: "app-empty-title", "{title}" }
            p { class: "app-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut kind = use_signal(|| MsgRoomKind::Direct);
    let mut name = use_signal(String::new);
    let mut members_text = use_signal(String::new);
    let mut intent = use_signal(|| None::<RoomCreateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let create = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.create_room(want.kind, &want.name, &want.members, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        kind.set(MsgRoomKind::Direct);
        name.set(String::new());
        members_text.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = create;
        next.restart();
    });
    use_effect(move || {
        let got = create.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let id = receipt.id.clone();
                name.set(String::new());
                members_text.set(String::new());
                saved_line.set(format!("Conversation started as {id}."));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = create.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !name.read().is_empty() {
                name.set(String::new());
            }
            if !members_text.read().is_empty() {
                members_text.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_create = create.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_create).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_create).is_none();
    let locked = room_create_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let kind_now = *kind.read();
    let name_now = name.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_create = {
        let locked_now = locked;
        let busy_now = submitting;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            let cleaned = match member_ids(&members_text.read()) {
                Err(message) => {
                    validation.set(message);
                    return;
                }
                Ok(members) => members,
            };
            match room_draft(*kind.read(), &name.read(), &cleaned) {
                Err(message) => validation.set(message),
                Ok((wire_name, members)) => {
                    let picked = *kind.read();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_room_create_intent(want, picked, &wire_name, &members));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(RoomCreateIntent {
                        kind: picked,
                        name: wire_name,
                        members,
                    }));
                    let mut next = create;
                    next.restart();
                }
            }
        })
    };
    let retry_create = {
        let do_create = do_create.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            if has_intent && members_text.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure saving key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            do_create.call(());
        })
    };
    let name_id = format!("app-msg-{surface}-room-name");
    let members_id = format!("app-msg-{surface}-room-members");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "New conversation",
            h2 { class: "app-h2", "New conversation" }
            p { class: "app-muted", "Conversation type" }
            div { class: "app-scope-row", role: "group", aria_label: "Conversation type",
                for value in [MsgRoomKind::Direct, MsgRoomKind::Group] {
                    button {
                        key: "{value.as_str()}",
                        class: if kind_now == value { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                        aria_pressed: if kind_now == value { "true" } else { "false" },
                        disabled: submitting || locked,
                        onclick: move |_| {
                            if submitting || locked || kind_now == value {
                                return;
                            }
                            kind.set(value);
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                        "{kind_label(value)}"
                    }
                }
            }
            if kind_now == MsgRoomKind::Group {
                div { class: "app-form-field",
                    label { r#for: "{name_id}", "Conversation name" }
                    input {
                        id: "{name_id}",
                        class: "app-input",
                        r#type: "text",
                        placeholder: "Launch planning",
                        value: "{name_now}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked {
                                return;
                            }
                            name.set(evt.value());
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                    }
                }
            }
            div { class: "app-form-field",
                label { r#for: "{members_id}", if kind_now == MsgRoomKind::Direct { "Person id" } else { "Member ids" } }
                input {
                    id: "{members_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Person id",
                    value: "{members_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        members_text.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            p { class: "app-muted",
                if kind_now == MsgRoomKind::Direct {
                    "Enter one person id. Find ids in People."
                } else {
                    "Separate member ids with commas. The owner stays a member."
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_CREATE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_create.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this conversation, so it was not created. Correct the details above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot start conversations here. Ask a workspace owner for access." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not created." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_create.call(()),
                if submitting { "Starting\u{2026}" }
                if !submitting { "Start chat" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TeamCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    surface: &'static str,
) -> Element {
    let mut name = use_signal(String::new);
    let mut members_text = use_signal(String::new);
    let mut intent = use_signal(|| None::<TeamCreateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let create = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.create_team(&want.name, &want.members, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        name.set(String::new());
        members_text.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = create;
        next.restart();
    });
    use_effect(move || {
        let got = create.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let id = receipt.id.clone();
                let room = receipt.room_id.clone().unwrap_or_default();
                name.set(String::new());
                members_text.set(String::new());
                saved_line.set(format!("Team created as {id}. General channel {room}."));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = create.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !name.read().is_empty() {
                name.set(String::new());
            }
            if !members_text.read().is_empty() {
                members_text.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_create = create.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_create).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_create).is_none();
    let locked = team_create_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let name_now = name.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_create = {
        let locked_now = locked;
        let busy_now = submitting;
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            let cleaned = match member_ids(&members_text.read()) {
                Err(message) => {
                    validation.set(message);
                    return;
                }
                Ok(members) => members,
            };
            match team_draft(&name.read()) {
                Err(message) => validation.set(message),
                Ok(wire_name) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_team_create_intent(want, &wire_name, &cleaned));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(TeamCreateIntent {
                        name: wire_name,
                        members: cleaned,
                    }));
                    let mut next = create;
                    next.restart();
                }
            }
        })
    };
    let retry_create = {
        let do_create = do_create.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            if has_intent && name.read().trim().is_empty() && members_text.read().trim().is_empty()
            {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure saving key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            do_create.call(());
        })
    };
    let name_id = format!("app-msg-{surface}-team-name");
    let members_id = format!("app-msg-{surface}-team-members");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "New team",
            h2 { class: "app-h2", "New team" }
            div { class: "app-form-field",
                label { r#for: "{name_id}", "Team name" }
                input {
                    id: "{name_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Product team",
                    value: "{name_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        name.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{members_id}", "Member ids" }
                input {
                    id: "{members_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Member ids",
                    value: "{members_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        members_text.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            p { class: "app-muted", "Separate member ids with commas. The owner stays a member." }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_CREATE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_create.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this team, so it was not created. Correct the details above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Your current role cannot create teams here. Ask a workspace owner for access." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not created." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_create.call(()),
                if submitting { "Creating\u{2026}" }
                if !submitting { "Create team" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ChannelCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    team_id: String,
    surface: &'static str,
) -> Element {
    let mut name = use_signal(String::new);
    let mut private = use_signal(|| false);
    let mut members_text = use_signal(String::new);
    let mut intent = use_signal(|| None::<ChannelCreateIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let wanted_team = team_id.clone();
    let create = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.create_channel(&want.team_id, &want.name, want.private, &want.members, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        name.set(String::new());
        private.set(false);
        members_text.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = create;
        next.restart();
    });
    use_effect(move || {
        let got = create.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(receipt))) => {
                let id = receipt.id.clone();
                name.set(String::new());
                members_text.set(String::new());
                saved_line.set(format!("Channel created as {id}."));
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = create.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !name.read().is_empty() {
                name.set(String::new());
            }
            if !members_text.read().is_empty() {
                members_text.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_create = create.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_create).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_create).is_none();
    let locked = channel_create_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let name_now = name.read().clone();
    let private_now = *private.read();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let team_for_create = wanted_team.clone();
    let do_create = {
        let locked_now = locked;
        let busy_now = submitting;
        let team_id_now = team_for_create.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            let cleaned = if *private.read() {
                match member_ids(&members_text.read()) {
                    Err(message) => {
                        validation.set(message);
                        return;
                    }
                    Ok(members) => members,
                }
            } else {
                Vec::new()
            };
            match channel_draft(&name.read()) {
                Err(message) => validation.set(message),
                Ok(wire_name) => {
                    let picked_private = *private.read();
                    let same = matches!(intent.read().as_ref(), Some(want) if same_channel_create_intent(want, &team_id_now, &wire_name, picked_private, &cleaned));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(ChannelCreateIntent {
                        team_id: team_id_now.clone(),
                        name: wire_name,
                        private: picked_private,
                        members: cleaned,
                    }));
                    let mut next = create;
                    next.restart();
                }
            }
        })
    };
    let retry_create = {
        let do_create = do_create.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            if has_intent && name.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure saving key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = create;
                next.restart();
                return;
            }
            do_create.call(());
        })
    };
    let name_id = format!("app-msg-{surface}-channel-name");
    let members_id = format!("app-msg-{surface}-channel-members");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "New channel",
            h2 { class: "app-h2", "New channel" }
            p { class: "app-muted", "Access" }
            div { class: "app-scope-row", role: "group", aria_label: "Channel access",
                button {
                    class: if private_now { "app-btn app-btn-ghost" } else { "app-btn app-scope-active" },
                    aria_pressed: if private_now { "false" } else { "true" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked || !private_now {
                            return;
                        }
                        private.set(false);
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                    "Standard"
                }
                button {
                    class: if private_now { "app-btn app-scope-active" } else { "app-btn app-btn-ghost" },
                    aria_pressed: if private_now { "true" } else { "false" },
                    disabled: submitting || locked,
                    onclick: move |_| {
                        if submitting || locked || private_now {
                            return;
                        }
                        private.set(true);
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                    "Private"
                }
            }
            div { class: "app-form-field",
                label { r#for: "{name_id}", "Channel name" }
                input {
                    id: "{name_id}",
                    class: "app-input",
                    r#type: "text",
                    placeholder: "Design",
                    value: "{name_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        name.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            if private_now {
                div { class: "app-form-field",
                    label { r#for: "{members_id}", "Member ids" }
                    input {
                        id: "{members_id}",
                        class: "app-input",
                        r#type: "text",
                        placeholder: "Member ids",
                        value: "{members_now}",
                        disabled: submitting || locked,
                        oninput: move |evt| {
                            if submitting || locked {
                                return;
                            }
                            members_text.set(evt.value());
                            held_key.set(String::new());
                            saved_line.set(String::new());
                        },
                    }
                }
                p { class: "app-muted", "Separate member ids with commas." }
            }
            if !private_now {
                p { class: "app-muted", "Everyone in the team can read and send messages in this channel." }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_CREATE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_create.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this channel, so it was not created. Correct the details above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Only the team owner can add a channel." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not created." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_create.call(()),
                if submitting { "Creating\u{2026}" }
                if !submitting { "Create channel" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RoomManageForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    room: MsgRoom,
) -> Element {
    let first_name = room.name.clone();
    let first_members = room.members.join(", ");
    let room_id_now = room.id.clone();
    let version_now = room.version;
    let mut name = use_signal(move || first_name.clone());
    let mut members_text = use_signal(move || first_members.clone());
    let mut intent = use_signal(|| None::<RoomManageIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (room.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != room.id || seeded.read().1 != current_stamp {
        seeded.set((room.id.clone(), current_stamp.clone()));
        name.set(room.name.clone());
        members_text.set(room.members.join(", "));
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.manage_room(
                    &want.room_id,
                    &want.name,
                    &want.members,
                    want.expected_version,
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                saved_line.set("Conversation updated.".to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = room_manage_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let name_now = name.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let room_id = room_id_now.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            let cleaned = match member_ids(&members_text.read()) {
                Err(message) => {
                    validation.set(message);
                    return;
                }
                Ok(members) => members,
            };
            match team_draft(&name.read()) {
                Err(message) => validation.set(message),
                Ok(wire_name) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_room_manage_intent(want, &room_id, &wire_name, &cleaned, version_now));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(RoomManageIntent {
                        room_id: room_id.clone(),
                        name: wire_name,
                        members: cleaned,
                        expected_version: version_now,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let do_save = do_save.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            do_save.call(());
        })
    };
    let name_id = format!("app-msg-room-{room_id_now}-name");
    let members_id = format!("app-msg-room-{room_id_now}-members");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&publish_error, Some(AppsError::Conflict(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Manage conversation",
            h2 { class: "app-h2", "Manage conversation" }
            div { class: "app-form-field",
                label { r#for: "{name_id}", "Conversation name" }
                input {
                    id: "{name_id}",
                    class: "app-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        name.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{members_id}", "Member ids" }
                input {
                    id: "{members_id}",
                    class: "app-input",
                    r#type: "text",
                    value: "{members_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        members_text.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            p { class: "app-muted", "Separate member ids with commas. Only the conversation owner can save changes." }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_MANAGE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected these details, so nothing changed. Correct them above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Only the conversation owner can manage this chat." }
                }
                if is_conflict {
                    p { class: "app-muted", "This conversation changed since it was loaded. Reload it, then try again." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Save changes" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TeamManageForm(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    team: MsgTeam,
) -> Element {
    let first_name = team.name.clone();
    let first_members = team.members.join(", ");
    let team_id_now = team.id.clone();
    let version_now = team.version;
    let mut name = use_signal(move || first_name.clone());
    let mut members_text = use_signal(move || first_members.clone());
    let mut intent = use_signal(|| None::<TeamManageIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seeded = use_signal(|| (team.id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if seeded.read().0 != team.id || seeded.read().1 != current_stamp {
        seeded.set((team.id.clone(), current_stamp.clone()));
        name.set(team.name.clone());
        members_text.set(team.members.join(", "));
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
    }
    let save = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.manage_team(
                    &want.team_id,
                    &want.name,
                    &want.members,
                    want.expected_version,
                    &held,
                )
                .await
                .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = save;
        next.restart();
    });
    use_effect(move || {
        let got = save.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                saved_line.set("Team updated.".to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = save.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_save = save.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_save).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_save).is_none();
    let locked = team_manage_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let name_now = name.read().clone();
    let members_now = members_text.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let do_save = {
        let locked_now = locked;
        let busy_now = submitting;
        let team_id = team_id_now.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            let cleaned = match member_ids(&members_text.read()) {
                Err(message) => {
                    validation.set(message);
                    return;
                }
                Ok(members) => members,
            };
            match team_draft(&name.read()) {
                Err(message) => validation.set(message),
                Ok(wire_name) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_team_manage_intent(want, &team_id, &wire_name, &cleaned, version_now));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure saving key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(TeamManageIntent {
                        team_id: team_id.clone(),
                        name: wire_name,
                        members: cleaned,
                        expected_version: version_now,
                    }));
                    let mut next = save;
                    next.restart();
                }
            }
        })
    };
    let retry_save = {
        let do_save = do_save.clone();
        let locked_now = locked;
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = save;
                next.restart();
                return;
            }
            do_save.call(());
        })
    };
    let name_id = format!("app-msg-team-{team_id_now}-name");
    let members_id = format!("app-msg-team-{team_id_now}-members");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    let is_conflict = matches!(&publish_error, Some(AppsError::Conflict(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Manage team",
            h2 { class: "app-h2", "Manage team" }
            div { class: "app-form-field",
                label { r#for: "{name_id}", "Team name" }
                input {
                    id: "{name_id}",
                    class: "app-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        name.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            div { class: "app-form-field",
                label { r#for: "{members_id}", "Member ids" }
                input {
                    id: "{members_id}",
                    class: "app-input",
                    r#type: "text",
                    value: "{members_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        members_text.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            p { class: "app-muted", "Separate member ids with commas. Only the team owner can save changes." }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_MANAGE_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_save.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected these details, so nothing changed. Correct them above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Only the team owner can manage this team." }
                }
                if is_conflict {
                    p { class: "app-muted", "This team changed since it was loaded. Reload it, then try again." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt changed nothing." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_save.call(()),
                if submitting { "Saving\u{2026}" }
                if !submitting { "Save changes" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MessageCompose(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    room_id: String,
    surface: &'static str,
) -> Element {
    let mut body = use_signal(String::new);
    let mut intent = use_signal(|| None::<SendIntent>);
    let mut held_key = use_signal(String::new);
    let mut validation = use_signal(String::new);
    let mut saved_line = use_signal(String::new);
    let mut latched = use_signal(|| false);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_key = use_signal(|| (room_id.clone(), stamp_now.clone()));
    let mut seen_key = use_signal(|| (room_id.clone(), stamp_now.clone()));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (room_id.clone(), current_stamp.clone());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if *applied_key.read() != current_key {
        applied_key.set(current_key.clone());
    }
    let send = use_resource(move || async move {
        let p = live_port.read().clone();
        match intent.read().clone() {
            Some(want) => {
                let held = held_key.read().clone();
                p.send_message(&want.room_id, &want.body, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = applied_key.read().clone();
        if *seen_key.read() == current {
            return;
        }
        seen_key.set(current);
        body.set(String::new());
        intent.set(None);
        held_key.set(String::new());
        validation.set(String::new());
        saved_line.set(String::new());
        latched.set(false);
        let mut next = send;
        next.restart();
    });
    use_effect(move || {
        let got = send.read();
        let Some(want) = intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                body.set(String::new());
                saved_line.set("Message sent.".to_owned());
                intent.set(None);
                held_key.set(String::new());
                latched.set(false);
                validation.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    latched.set(next);
                }
            }
            _ => {}
        }
    });
    use_effect(move || {
        let got = send.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if browse_cleared(error.as_ref()) {
            if !body.read().is_empty() {
                body.set(String::new());
            }
            if !held_key.read().is_empty() {
                held_key.set(String::new());
            }
            if !validation.read().is_empty() {
                validation.set(String::new());
            }
            if !saved_line.read().is_empty() {
                saved_line.set(String::new());
            }
            if *latched.read() {
                latched.set(false);
            }
        }
    });
    let got_send = send.read();
    let intent_now = intent.read().clone();
    let publish_error = match ((*got_send).as_ref(), &intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let denied = browse_cleared(publish_error.as_ref());
    let submitting = intent_now.is_some() && (*got_send).is_none();
    let locked = send_locked(
        intent_now.as_ref(),
        &held_key.read(),
        publish_error.as_ref(),
        *latched.read(),
    );
    let body_now = body.read().clone();
    let validation_now = validation.read().clone();
    let saved_now = saved_line.read().clone();
    let room_for_send = room_id.clone();
    let do_send = {
        let locked_now = locked;
        let busy_now = submitting;
        let room_id = room_for_send.clone();
        Callback::new(move |_: ()| {
            if busy_now {
                return;
            }
            if locked_now {
                validation.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            match message_draft(&body.read()) {
                Err(message) => validation.set(message),
                Ok(text) => {
                    let same = matches!(intent.read().as_ref(), Some(want) if same_send_intent(want, &room_id, &text));
                    if !same || held_key.read().is_empty() {
                        match erpx_client::new_intent_nonce() {
                            Some(key) => held_key.set(key),
                            None => {
                                validation.set(
                                    "A secure sending key could not be created. Try again."
                                        .to_owned(),
                                );
                                return;
                            }
                        }
                    }
                    validation.set(String::new());
                    saved_line.set(String::new());
                    intent.set(Some(SendIntent {
                        room_id: room_id.clone(),
                        body: text,
                    }));
                    let mut next = send;
                    next.restart();
                }
            }
        })
    };
    let retry_send = {
        let do_send = do_send.clone();
        let locked_now = locked;
        let has_intent = intent_now.is_some();
        Callback::new(move |_: ()| {
            if locked_now {
                validation.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            if has_intent && body.read().trim().is_empty() {
                if held_key.read().is_empty() {
                    match erpx_client::new_intent_nonce() {
                        Some(key) => held_key.set(key),
                        None => {
                            validation.set(
                                "A secure sending key could not be created. Try again.".to_owned(),
                            );
                            return;
                        }
                    }
                }
                validation.set(String::new());
                saved_line.set(String::new());
                let mut next = send;
                next.restart();
                return;
            }
            do_send.call(());
        })
    };
    let body_id = format!("app-msg-{surface}-body");
    let is_invalid = matches!(&publish_error, Some(AppsError::Invalid(_)));
    let is_forbidden = matches!(&publish_error, Some(AppsError::Forbidden(_) | AppsError::BroadcastScope(_)));
    rsx! {
        section { class: "app-card app-compose", aria_label: "Send a message",
            h2 { class: "app-h2", "Send a message" }
            div { class: "app-form-field",
                label { r#for: "{body_id}", "Message" }
                textarea {
                    id: "{body_id}",
                    class: "app-input app-area",
                    rows: "3",
                    placeholder: "Write a message",
                    value: "{body_now}",
                    disabled: submitting || locked,
                    oninput: move |evt| {
                        if submitting || locked {
                            return;
                        }
                        body.set(evt.value());
                        held_key.set(String::new());
                        saved_line.set(String::new());
                    },
                }
            }
            if !validation_now.is_empty() {
                p { class: "app-error", role: "alert", "{validation_now}" }
            }
            if !saved_now.is_empty() {
                p { class: "app-muted", role: "status", "{saved_now}" }
            }
            if let Some(error) = &publish_error {
                if locked {
                    p { class: "app-muted", role: "alert", "{MSG_SEND_UNCERTAIN_LINE}" }
                }
                {fail_block(error, retry_send.clone())}
                if is_invalid {
                    p { class: "app-muted", "The server rejected this message, so it was not sent. Correct the text above and try again." }
                }
                if is_forbidden {
                    p { class: "app-muted", "Only current conversation members can send messages here." }
                }
            }
            if denied {
                p { class: "app-muted", "Sign in again, then try again. A denied attempt was not sent." }
            }
            button {
                class: "app-btn",
                disabled: submitting,
                onclick: move |_| do_send.call(()),
                if submitting { "Sending\u{2026}" }
                if !submitting { "Send message" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ConversationList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut query = use_signal(String::new);
    let mut picked = use_signal(|| None::<ConvOpen>);
    let mut shown = use_signal(|| None::<(String, ConversationOverview)>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    let mut seen_rev = use_signal(|| shared_msg_revision(&stamp_now));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let overview = use_resource(move || async move {
        let p = live_port.read().clone();
        p.list_conversations().await
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        if picked.read().is_some() {
            picked.set(None);
        }
        if !query.read().is_empty() {
            query.set(String::new());
        }
        let mut next = overview;
        next.restart();
    });
    use_effect(move || {
        let got = overview.read();
        if let Some(Ok(page)) = (*got).as_ref() {
            shown.set(Some((key_stamp.read().clone(), page.clone())));
        }
    });
    use_effect(move || {
        let current = shared_msg_revision(&key_stamp.read().clone());
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = overview;
        next.restart();
    });
    use_effect(move || {
        let got = overview.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if list_cleared(error.as_ref()) {
            if shown.read().is_some() {
                shown.set(None);
            }
            if picked.read().is_some() {
                picked.set(None);
            }
            if !query.read().is_empty() {
                query.set(String::new());
            }
        }
    });
    let got = overview.read();
    let stamp_key = key_stamp.read().clone();
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == stamp_key { Some(page) } else { None });
    let (teams, rooms, history_access, new_work, list_error, ready) = match &shown_page {
        Some(page) => (
            page.teams.clone(),
            page.rooms.clone(),
            page.history_access,
            page.new_work,
            match (*got).as_ref() {
                Some(Err(error)) => Some(error.clone()),
                _ => None,
            },
            true,
        ),
        None => match view((*got).as_ref()) {
            View::Ready(page) => (
                page.teams.clone(),
                page.rooms.clone(),
                page.history_access,
                page.new_work,
                None,
                true,
            ),
            View::Fail(error) => (Vec::new(), Vec::new(), None, None, Some(error.clone()), false),
            View::Wait => (Vec::new(), Vec::new(), None, None, None, false),
        },
    };
    let query_now = query.read().clone();
    let team_rows: Vec<Row> = team_hits(&teams, &query_now).iter().map(team_row).collect();
    let room_rows: Vec<Row> = conversation_hits(&rooms, &query_now)
        .iter()
        .map(room_row)
        .collect();
    let retry = Callback::new(move |_: ()| {
        let mut next = overview;
        next.restart();
    });
    let clear_query = Callback::new(move |_: ()| {
        query.set(String::new());
    });
    let search_id = "app-msg-conversations-search";
    let busy = (*got).is_none() && shown_page.is_none();
    let picked_now = picked.read().clone();
    let status_text = if let Some(open) = &picked_now {
        format!(
            "Opened {} {}. {}",
            open.noun(),
            open.id(),
            showing_line(room_rows.len(), Some(rooms.len()), "conversation", "conversations")
        )
    } else {
        showing_line(
            room_rows.len(),
            Some(rooms.len()),
            "conversation",
            "conversations",
        )
    };
    let no_matches = ready
        && !query_now.trim().is_empty()
        && room_rows.is_empty()
        && team_rows.is_empty();
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) {
                    if picked.read().is_some() {
                        picked.set(None);
                    } else if !query.read().is_empty() {
                        query.set(String::new());
                    }
                }
            },
            style { "{CSS}" }
            {head("Messages", &holding_slug)}
            section { class: "app-card", aria_label: "Conversations",
                h2 { class: "app-h2", "Conversations" }
                div { class: "app-search",
                    label { r#for: "{search_id}", "Search conversations" }
                    div { class: "app-search-row",
                        input {
                            id: "{search_id}",
                            class: "app-input",
                            r#type: "search",
                            placeholder: "Search by name or message",
                            value: "{query_now}",
                            oninput: move |evt| query.set(evt.value()),
                        }
                        if !query_now.trim().is_empty() {
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| clear_query.call(()),
                                "Clear search"
                            }
                        }
                    }
                }
                if busy {
                    p { class: "app-muted", "Loading\u{2026}" }
                }
                if let Some(error) = &list_error {
                    if shown_page.is_none() {
                        {fail_block(error, retry)}
                    } else {
                        p { class: "app-error", role: "alert", "Could not refresh conversations. Showing the last loaded list." }
                    }
                }
                if history_access == Some(false) {
                    p { class: "app-muted", "Message history is not included in your package." }
                }
                if ready {
                    p { class: "app-muted", role: "status", "{status_text}" }
                    if no_matches {
                        div { class: "app-empty",
                            p { class: "app-empty-title", "No matches" }
                            p { class: "app-muted", "Try a different search." }
                            button {
                                class: "app-btn app-btn-ghost",
                                onclick: move |_| clear_query.call(()),
                                "View all conversations"
                            }
                        }
                    }
                    if room_rows.is_empty() && !no_matches {
                        div { class: "app-empty",
                            p { class: "app-empty-title", "No conversations" }
                            p { class: "app-muted", "Start a chat below, or search with different words." }
                        }
                    }
                    div { class: "app-rows",
                        for row in room_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if matches!(&picked_now, Some(ConvOpen::Room(id)) if id == &row.id) { "app-row app-row-active" } else { "app-row" },
                                aria_pressed: if matches!(&picked_now, Some(ConvOpen::Room(id)) if id == &row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(ConvOpen::Room(row.id.clone()))),
                                span {
                                    span { class: "app-row-title", "{row.title}" }
                                    span { class: "app-row-sub", "{row.sub}" }
                                }
                                span { class: "app-row-amount", "{row.meta}" }
                            }
                        }
                    }
                    p { class: "app-muted", "Teams" }
                    if team_rows.is_empty() && !no_matches {
                        p { class: "app-muted", "No teams match." }
                    }
                    div { class: "app-rows",
                        for row in team_rows.clone() {
                            button {
                                key: "{row.id}",
                                class: if matches!(&picked_now, Some(ConvOpen::Team(id)) if id == &row.id) { "app-row app-row-active" } else { "app-row" },
                                aria_pressed: if matches!(&picked_now, Some(ConvOpen::Team(id)) if id == &row.id) { "true" } else { "false" },
                                onclick: move |_| picked.set(Some(ConvOpen::Team(row.id.clone()))),
                                span {
                                    span { class: "app-row-title", "{row.title}" }
                                    span { class: "app-row-sub", "{row.sub}" }
                                }
                                span { class: "app-row-amount", "{row.meta}" }
                            }
                        }
                    }
                }
            }
            if let Some(open) = &picked_now {
                match open {
                    ConvOpen::Room(id) => rsx! {
                        {Conversation(port.clone(), holding_slug.clone(), id.clone())}
                    },
                    ConvOpen::Team(id) => rsx! {
                        {TeamScreen(port.clone(), holding_slug.clone(), id.clone())}
                    },
                }
                div { class: "app-compose-actions",
                    button {
                        class: "app-btn app-btn-ghost",
                        onclick: move |_| picked.set(None),
                        "Close {open.noun()}"
                    }
                }
            }
            if new_work == Some(false) {
                section { class: "app-card", aria_label: "New conversations",
                    p { class: "app-muted", "Your package does not include starting new conversations." }
                }
            }
            if new_work != Some(false) {
                {RoomCompose(port.clone(), holding_slug.clone(), "list")}
                {TeamCompose(port.clone(), holding_slug.clone(), "list")}
            }
        }
    }
}

fn message_row(message: &MsgMessage) -> Row {
    Row {
        id: message.id.clone(),
        title: message.sender_name.clone(),
        sub: if message.body.is_empty() {
            "Attachment".to_owned()
        } else {
            message.body.clone()
        },
        meta: if message.file_count > 0 {
            format!("{} \u{00b7} {} files", message.seq, message.file_count)
        } else {
            format!("{}", message.seq)
        },
    }
}

fn room_fields(room: &MsgRoom) -> Element {
    rsx! {
        dl { class: "app-fields",
            div { class: "app-field", dt { "Title" } dd { "{room_title(room)}" } }
            div { class: "app-field", dt { "Type" } dd { "{kind_label(room.kind)}" } }
            div { class: "app-field", dt { "Version" } dd { "{room.version}" } }
            div { class: "app-field", dt { "Unread" } dd { "{room.unread}" } }
        }
    }
}

fn members_section(page: &MembersPage) -> Element {
    rsx! {
        p { class: "app-muted", "Members" }
        div { class: "app-rows",
            for person in page.members.iter() {
                div { class: "app-row", key: "{person.id}",
                    span {
                        span { class: "app-row-title", "{person.name}" }
                        span { class: "app-row-sub", "{person.email}" }
                    }
                    span { class: "app-row-amount", "{person.id}" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn Conversation(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    room_id: String,
) -> Element {
    let mut shown = use_signal(|| None::<((String, String), ConversationPage)>);
    let mut older_req = use_signal(|| None::<i64>);
    let mut older_done = use_signal(|| None::<i64>);
    let mut older_error = use_signal(|| None::<AppsError>);
    let mut read_intent = use_signal(|| None::<ReadIntent>);
    let mut read_key = use_signal(String::new);
    let mut read_latched = use_signal(|| false);
    let mut read_line = use_signal(String::new);
    let mut read_applied = use_signal(|| None::<(String, String, i64)>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_key = use_signal(|| (room_id.clone(), stamp_now.clone()));
    let mut seen_key = use_signal(|| (room_id.clone(), stamp_now.clone()));
    let mut room_now = use_signal(|| room_id.clone());
    let mut seen_rev = use_signal(|| shared_msg_revision(&stamp_now));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    if *room_now.read() != room_id {
        room_now.set(room_id.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (room_id.clone(), current_stamp.clone());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if *applied_key.read() != current_key {
        applied_key.set(current_key.clone());
    }
    let history = use_resource(move || {
        let p = live_port.read().clone();
        let want = room_now.read().clone();
        async move { p.list_room_messages(&want, None, None).await }
    });
    let older = use_resource(move || {
        let p = live_port.read().clone();
        let want = room_now.read().clone();
        async move {
            match older_req.read().clone() {
                Some(seq) => p.list_room_messages(&want, Some(seq), None).await,
                None => Ok(None),
            }
        }
    });
    let members = use_resource(move || {
        let p = live_port.read().clone();
        let want = room_now.read().clone();
        async move { p.list_room_members(&want).await }
    });
    let mark = use_resource(move || async move {
        let p = live_port.read().clone();
        match read_intent.read().clone() {
            Some(want) => {
                let held = read_key.read().clone();
                p.mark_room_read(&want.room_id, want.seq, &held)
                    .await
                    .map(Some)
            }
            None => Ok(None),
        }
    });
    use_effect(move || {
        let current = applied_key.read().clone();
        if *seen_key.read() == current {
            return;
        }
        seen_key.set(current.clone());
        shown.set(None);
        older_req.set(None);
        older_done.set(None);
        older_error.set(None);
        read_intent.set(None);
        read_key.set(String::new());
        read_latched.set(false);
        read_line.set(String::new());
        read_applied.set(None);
        seen_rev.set(shared_msg_revision(&current.1));
        let mut next = history;
        next.restart();
        let mut again = members;
        again.restart();
        let mut older_next = older;
        older_next.restart();
        let mut mark_next = mark;
        mark_next.restart();
    });
    use_effect(move || {
        let got = history.read();
        if let Some(Ok(Some(page))) = (*got).as_ref() {
            let key = (key_stamp.read().clone(), room_now.read().clone());
            shown.set(Some((key, page.clone())));
        }
    });
    use_effect(move || {
        let Some(seq) = older_req.read().clone() else {
            return;
        };
        if *older_done.read() == Some(seq) {
            return;
        }
        let got = older.read();
        match (*got).as_ref() {
            Some(Ok(Some(older_page))) => {
                older_done.set(Some(seq));
                older_req.set(None);
                older_error.set(None);
                let existing = shown.read().clone();
                if let Some((key, current_page)) = existing {
                    if older_page.room.id == current_page.room.id {
                        shown.set(Some((key, join_older(current_page, older_page.clone()))));
                    }
                }
            }
            Some(Ok(None)) => {
                older_done.set(Some(seq));
                older_req.set(None);
            }
            Some(Err(error)) => {
                older_done.set(Some(seq));
                older_req.set(None);
                older_error.set(Some(error.clone()));
            }
            None => {}
        }
    });
    use_effect(move || {
        let got = history.read();
        let error = match (*got).as_ref() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        if list_cleared(error.as_ref()) {
            if shown.read().is_some() {
                shown.set(None);
            }
            if older_req.read().is_some() {
                older_req.set(None);
            }
            if read_intent.read().is_some() {
                read_intent.set(None);
            }
            if !read_key.read().is_empty() {
                read_key.set(String::new());
            }
            if *read_latched.read() {
                read_latched.set(false);
            }
        }
    });
    use_effect(move || {
        let current = shared_msg_revision(&key_stamp.read().clone());
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = history;
        next.restart();
        let mut again = members;
        again.restart();
    });
    let shown_key = (current_stamp.clone(), room_id.clone());
    let shown_page = shown
        .read()
        .clone()
        .and_then(|(key, page)| if key == shown_key { Some(page) } else { None });
    let trigger_page = shown_page.clone();
    use_effect(move || {
        let Some(page) = trigger_page.clone() else {
            return;
        };
        let seq = page.room.last_seq;
        if seq < 1 {
            return;
        }
        let applied_now = (key_stamp.read().clone(), room_now.read().clone(), seq);
        if *read_applied.read() == Some(applied_now.clone()) {
            return;
        }
        if read_intent.read().is_some() {
            return;
        }
        read_applied.set(Some(applied_now));
        match erpx_client::new_intent_nonce() {
            Some(key) => {
                read_key.set(key);
                read_line.set(String::new());
                read_intent.set(Some(ReadIntent {
                    room_id: room_now.read().clone(),
                    seq,
                }));
                let mut next = mark;
                next.restart();
            }
            None => {
                read_line.set("A secure saving key could not be created. Try again.".to_owned());
            }
        }
    });
    use_effect(move || {
        let got = mark.read();
        let Some(want) = read_intent.read().clone() else {
            return;
        };
        match (*got).as_ref() {
            Some(Ok(Some(_))) => {
                read_intent.set(None);
                read_key.set(String::new());
                read_latched.set(false);
                read_line.set(String::new());
                let _ = want;
                bump_shared_msg_revision(&key_stamp.read().clone());
            }
            Some(Err(error)) => {
                let was = *read_latched.read();
                let next = latch_after(was, Some(error), false);
                if next != was {
                    read_latched.set(next);
                }
                if matches!(error, AppsError::Unavailable(_)) {
                    read_line.set(String::new());
                } else {
                    read_line.set(crate::screens::error_line(error));
                    if browse_cleared(Some(error)) {
                        read_intent.set(None);
                        read_key.set(String::new());
                        read_latched.set(false);
                    } else if !matches!(error, AppsError::Unauthorized) {
                        read_intent.set(None);
                        read_key.set(String::new());
                        read_latched.set(false);
                    }
                }
            }
            _ => {}
        }
    });
    let got_history = history.read();
    let retry = Callback::new(move |_: ()| {
        let mut next = history;
        next.restart();
    });
    let got_mark = mark.read();
    let read_intent_now = read_intent.read().clone();
    let read_error = match ((*got_mark).as_ref(), &read_intent_now) {
        (Some(Err(error)), Some(_)) => Some(error.clone()),
        _ => None,
    };
    let read_is_locked = read_locked(
        read_intent_now.as_ref(),
        &read_key.read(),
        read_error.as_ref(),
        *read_latched.read(),
    );
    let retry_read = Callback::new(move |_: ()| {
        let mut next = mark;
        next.restart();
    });
    let older_busy = older_req.read().is_some();
    let older_error_now = older_error.read().clone();
    let read_line_now = read_line.read().clone();
    let (effective_page, history_error, history_missing, history_wait) = match &shown_page {
        Some(page) => (
            Some(page.clone()),
            match (*got_history).as_ref() {
                Some(Err(error)) => Some(error.clone()),
                _ => None,
            },
            false,
            false,
        ),
        None => match view((*got_history).as_ref()) {
            View::Ready(Some(page)) => (Some(page.clone()), None, false, false),
            View::Ready(None) => (None, None, true, false),
            View::Fail(error) => (None, Some(error.clone()), false, false),
            View::Wait => (None, None, false, true),
        },
    };
    let older_seq_now = effective_page
        .as_ref()
        .and_then(|page| if page.has_more { older_cursor(page) } else { None });
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("Conversation", &holding_slug)}
            section { class: "app-card", aria_label: "Conversation",
                h2 { class: "app-h2", "Conversation {room_id}" }
                if history_wait {
                    p { class: "app-muted", "Loading\u{2026}" }
                }
                if let Some(error) = &history_error {
                    if shown_page.is_none() {
                        {fail_block(error, retry)}
                    } else {
                        p { class: "app-error", role: "alert", "Could not refresh this conversation. Showing the last loaded messages." }
                    }
                }
                if history_missing {
                    {not_found("Conversation not found")}
                }
                if let Some(page) = &effective_page {
                    {room_fields(&page.room)}
                    if read_is_locked {
                        p { class: "app-muted", role: "alert", "{MSG_READ_UNCERTAIN_LINE}" }
                        button {
                            class: "app-btn app-btn-ghost",
                            onclick: move |_| retry_read.call(()),
                            "Try marking read again"
                        }
                    }
                    if !read_line_now.is_empty() && !read_is_locked {
                        p { class: "app-muted", "{read_line_now}" }
                    }
                    if page.has_more {
                        button {
                            class: "app-btn app-btn-ghost",
                            disabled: older_busy,
                            onclick: move |_| {
                                if let Some(seq) = older_seq_now {
                                    older_done.set(None);
                                    older_error.set(None);
                                    older_req.set(Some(seq));
                                    let mut next = older;
                                    next.restart();
                                }
                            },
                            if older_busy { "Loading older messages\u{2026}" }
                            if !older_busy { "Load older messages" }
                        }
                    }
                    if let Some(error) = &older_error_now {
                        p { class: "app-error", role: "alert", "Older messages could not be loaded. {crate::screens::error_line(error)}" }
                    }
                    if page.messages.is_empty() {
                        div { class: "app-empty",
                            p { class: "app-empty-title", "No messages yet" }
                            p { class: "app-muted", "Send the first message below." }
                        }
                    }
                    div { class: "app-rows",
                        for message in page.messages.iter() {
                            div { class: "app-row", key: "{message.id}",
                                span {
                                    span { class: "app-row-title", "{message.sender_name}" }
                                    span { class: "app-row-sub", if message.body.is_empty() { "Attachment" } else { "{message.body}" } }
                                }
                                span { class: "app-row-amount", "{message_row(message).meta}" }
                            }
                        }
                    }
                    {MessageCompose(port.clone(), holding_slug.clone(), room_id.clone(), "record")}
                    match view((*members.read()).as_ref()) {
                        View::Wait => rsx! { p { class: "app-muted", "Loading members\u{2026}" } },
                        View::Fail(error) => rsx! { p { class: "app-error", role: "alert", "{crate::screens::error_line(error)}" } },
                        View::Ready(Some(members_page)) => members_section(members_page),
                        View::Ready(None) => rsx! { p { class: "app-muted", "Members unavailable." } },
                    }
                    if page.room.kind == MsgRoomKind::Group {
                        {RoomManageForm(port.clone(), holding_slug.clone(), page.room.clone())}
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PeopleList(port: Arc<dyn AppsPort>, holding_slug: String) -> Element {
    let mut draft = use_signal(String::new);
    let mut applied = use_signal(String::new);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_stamp = use_signal(|| stamp_now.clone());
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    let people = use_resource(move || async move {
        let p = live_port.read().clone();
        let query = applied.read().clone();
        let wanted = if query.trim().is_empty() {
            None
        } else {
            Some(query.as_str())
        };
        p.list_people(wanted, None).await
    });
    use_effect(move || {
        let current = key_stamp.read().clone();
        if *applied_stamp.read() == current {
            return;
        }
        applied_stamp.set(current);
        draft.set(String::new());
        applied.set(String::new());
        let mut next = people;
        next.restart();
    });
    let got = people.read();
    let retry = Callback::new(move |_: ()| {
        let mut next = people;
        next.restart();
    });
    let draft_now = draft.read().clone();
    let search_id = "app-msg-people-search";
    rsx! {
        div { class: "app-root",
            style { "{CSS}" }
            {head("People", &holding_slug)}
            section { class: "app-card", aria_label: "People",
                h2 { class: "app-h2", "People" }
                div { class: "app-form-field",
                    label { r#for: "{search_id}", "Search people" }
                    input {
                        id: "{search_id}",
                        class: "app-input",
                        r#type: "search",
                        placeholder: "Search by name or email",
                        value: "{draft_now}",
                        oninput: move |evt| draft.set(evt.value()),
                    }
                }
                button {
                    class: "app-btn app-btn-ghost",
                    onclick: move |_| {
                        applied.set(draft.read().clone());
                        let mut next = people;
                        next.restart();
                    },
                    "Search people"
                }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(people_list) => rsx! {
                        p { class: "app-muted", "{showing_line(people_list.len(), None, \"person\", \"people\")}" }
                        if people_list.is_empty() {
                            div { class: "app-empty",
                                p { class: "app-empty-title", "No matching people" }
                                p { class: "app-muted", "Try different words." }
                            }
                        }
                        div { class: "app-rows",
                            for person in people_list.iter() {
                                div { class: "app-row", key: "{person.id}",
                                    span {
                                        span { class: "app-row-title", "{person.name}" }
                                        span { class: "app-row-sub", "{person.email}" }
                                    }
                                    span { class: "app-row-amount", "{person.id}" }
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TeamScreen(
    port: Arc<dyn AppsPort>,
    holding_slug: String,
    team_id: String,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let stamp_now = menu_stamp(&holding_slug, &port.scope_stamp());
    let mut live_port = use_signal(|| port.clone());
    let mut key_stamp = use_signal(|| stamp_now.clone());
    let mut applied_key = use_signal(|| (team_id.clone(), stamp_now.clone()));
    let mut seen_key = use_signal(|| (team_id.clone(), stamp_now.clone()));
    let mut team_now = use_signal(|| team_id.clone());
    let mut seen_rev = use_signal(|| shared_msg_revision(&stamp_now));
    if !Arc::ptr_eq(&live_port.read(), &port) {
        live_port.set(port.clone());
    }
    if *team_now.read() != team_id {
        team_now.set(team_id.clone());
    }
    let current_stamp = menu_stamp(&holding_slug, &port.scope_stamp());
    let current_key = (team_id.clone(), current_stamp.clone());
    if *key_stamp.read() != current_stamp {
        key_stamp.set(current_stamp.clone());
    }
    if *applied_key.read() != current_key {
        applied_key.set(current_key.clone());
    }
    let channels = use_resource(move || {
        let p = live_port.read().clone();
        let want = team_now.read().clone();
        async move { p.list_team_channels(&want).await }
    });
    let members = use_resource(move || {
        let p = live_port.read().clone();
        let want = team_now.read().clone();
        async move { p.list_team_members(&want).await }
    });
    use_effect(move || {
        let current = applied_key.read().clone();
        if *seen_key.read() == current {
            return;
        }
        seen_key.set(current.clone());
        if picked.read().is_some() {
            picked.set(None);
        }
        seen_rev.set(shared_msg_revision(&current.1));
        let mut next = channels;
        next.restart();
        let mut again = members;
        again.restart();
    });
    use_effect(move || {
        let current = shared_msg_revision(&key_stamp.read().clone());
        if *seen_rev.read() == current {
            return;
        }
        seen_rev.set(current);
        let mut next = channels;
        next.restart();
        let mut again = members;
        again.restart();
    });
    let got = channels.read();
    let picked_now = picked.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut next = channels;
        next.restart();
    });
    rsx! {
        div { class: "app-root",
            onkeydown: move |evt| {
                if evt.key() == Key::Named(NamedKey::Escape) && picked.read().is_some() {
                    picked.set(None);
                }
            },
            style { "{CSS}" }
            {head("Team", &holding_slug)}
            section { class: "app-card", aria_label: "Team",
                h2 { class: "app-h2", "Team {team_id}" }
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "app-muted", "Loading\u{2026}" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(None) => not_found("Team not found"),
                    View::Ready(Some(page)) => rsx! {
                        dl { class: "app-fields",
                            div { class: "app-field", dt { "Name" } dd { "{page.team.name}" } }
                            div { class: "app-field", dt { "Version" } dd { "{page.team.version}" } }
                            div { class: "app-field", dt { "Members" } dd { "{page.team.members.len()}" } }
                        }
                        p { class: "app-muted", "Channels" }
                        if page.channels.is_empty() {
                            p { class: "app-muted", "No channels yet." }
                        }
                        div { class: "app-rows",
                            for channel in page.channels.clone() {
                                button {
                                    key: "{channel.id}",
                                    class: if picked_now.as_ref() == Some(&channel.id) { "app-row app-row-active" } else { "app-row" },
                                    aria_pressed: if picked_now.as_ref() == Some(&channel.id) { "true" } else { "false" },
                                    onclick: move |_| picked.set(Some(channel.id.clone())),
                                    span {
                                        span { class: "app-row-title", "{channel.name}" }
                                        span { class: "app-row-sub", "{channel_row(&channel).sub}" }
                                    }
                                    span { class: "app-row-amount", "{channel_row(&channel).meta}" }
                                }
                            }
                        }
                        match view((*members.read()).as_ref()) {
                            View::Wait => rsx! { p { class: "app-muted", "Loading members\u{2026}" } },
                            View::Fail(error) => rsx! { p { class: "app-error", role: "alert", "{crate::screens::error_line(error)}" } },
                            View::Ready(Some(members_page)) => members_section(members_page),
                            View::Ready(None) => rsx! { p { class: "app-muted", "Members unavailable." } },
                        }
                        {ChannelCompose(port.clone(), holding_slug.clone(), team_id.clone(), "record")}
                        {TeamManageForm(port.clone(), holding_slug.clone(), page.team.clone())}
                        if let Some(channel_id) = &picked_now {
                            {Conversation(port.clone(), holding_slug.clone(), channel_id.clone())}
                            div { class: "app-compose-actions",
                                button {
                                    class: "app-btn app-btn-ghost",
                                    onclick: move |_| picked.set(None),
                                    "Close channel"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(id: &str, name: &str, preview: Option<&str>) -> MsgRoom {
        MsgRoom {
            id: id.to_owned(),
            kind: MsgRoomKind::Group,
            name: name.to_owned(),
            owner_id: "owner-1".to_owned(),
            team_id: None,
            organization_node_id: None,
            private: false,
            version: 1,
            last_seq: 3,
            unread: 0,
            preview: preview.map(str::to_owned),
            members: vec!["owner-1".to_owned()],
            last_message_at: None,
            updated_at: None,
        }
    }

    fn team(id: &str, name: &str, members: usize) -> MsgTeam {
        MsgTeam {
            id: id.to_owned(),
            organization_managed: false,
            name: name.to_owned(),
            owner_id: "owner-1".to_owned(),
            version: 1,
            members: vec!["owner-1".to_owned(); members],
            created_at: 1,
        }
    }

    #[test]
    fn conv_open_carries_id_and_noun() {
        let room_open = ConvOpen::Room("room-1".to_owned());
        assert_eq!(room_open.id(), "room-1");
        assert_eq!(room_open.noun(), "conversation");
        let team_open = ConvOpen::Team("team-1".to_owned());
        assert_eq!(team_open.id(), "team-1");
        assert_eq!(team_open.noun(), "team");
        assert_ne!(room_open, ConvOpen::Team("room-1".to_owned()));
    }

    #[test]
    fn conversation_hits_match_title_preview_and_id() {
        let rooms = vec![
            room("room-1", "Launch planning", Some("See you at nine")),
            room("room-2", "Quiet corner", None),
        ];
        assert_eq!(conversation_hits(&rooms, "").len(), 2);
        let by_title = conversation_hits(&rooms, "launch");
        assert_eq!(by_title.len(), 1);
        assert_eq!(by_title[0].id, "room-1");
        let by_preview = conversation_hits(&rooms, "NINE");
        assert_eq!(by_preview.len(), 1);
        assert_eq!(by_preview[0].id, "room-1");
        let by_id = conversation_hits(&rooms, "room-2");
        assert_eq!(by_id.len(), 1);
        assert_eq!(by_id[0].id, "room-2");
        assert!(conversation_hits(&rooms, "absent").is_empty());
    }

    #[test]
    fn team_hits_match_name_and_member_count() {
        let teams = vec![team("team-1", "Product team", 4), team("team-2", "Ops", 1)];
        assert_eq!(team_hits(&teams, "").len(), 2);
        let by_name = team_hits(&teams, "product");
        assert_eq!(by_name.len(), 1);
        assert_eq!(by_name[0].id, "team-1");
        let by_meta = team_hits(&teams, "4 members");
        assert_eq!(by_meta.len(), 1);
        assert_eq!(by_meta[0].id, "team-1");
        assert!(team_hits(&teams, "absent").is_empty());
    }
}
