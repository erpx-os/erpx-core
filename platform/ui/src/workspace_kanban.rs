use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_contracts::workspace::{MAX_ID_CHARS, MAX_LABEL_CHARS, MAX_TEXT_CHARS, MAX_TITLE_CHARS};

use crate::workspace_form::dom_id_ok;
use crate::workspace_grid::{MEDIUM_MIN_WIDTH, WIDE_MIN_WIDTH};

pub const MAX_COLUMNS: usize = 64;
pub const MAX_CARDS: usize = 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KanbanLayout {
    #[default]
    Row,
    Scroll,
    Stack,
}

impl KanbanLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Row => "Columns",
            Self::Scroll => "Scrolling columns",
            Self::Stack => "Stacked columns",
        }
    }
}

pub fn layout_for_width(width: u32) -> KanbanLayout {
    if width >= WIDE_MIN_WIDTH {
        KanbanLayout::Row
    } else if width >= MEDIUM_MIN_WIDTH {
        KanbanLayout::Scroll
    } else {
        KanbanLayout::Stack
    }
}

pub fn board_style(layout: KanbanLayout) -> String {
    match layout {
        KanbanLayout::Row => {
            "display:flex;flex-direction:row;gap:0.75rem;align-items:flex-start;overflow-x:auto;"
                .to_owned()
        }
        KanbanLayout::Scroll => {
            "display:flex;flex-direction:row;gap:0.75rem;align-items:flex-start;overflow-x:auto;scroll-snap-type:x mandatory;"
                .to_owned()
        }
        KanbanLayout::Stack => {
            "display:flex;flex-direction:column;gap:0.75rem;align-items:stretch;".to_owned()
        }
    }
}

pub fn column_style(layout: KanbanLayout) -> String {
    match layout {
        KanbanLayout::Row => "flex:1 0 16rem;min-width:16rem;scroll-snap-align:start;".to_owned(),
        KanbanLayout::Scroll => "flex:0 0 70%;min-width:16rem;scroll-snap-align:start;".to_owned(),
        KanbanLayout::Stack => "flex:1 1 auto;min-width:0;".to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanColumn {
    pub id: String,
    pub label: String,
}

impl KanbanColumn {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanCard {
    pub id: String,
    pub column_id: String,
    pub title: String,
    pub detail: Option<String>,
    pub position: u32,
    pub version: u64,
    pub movable: bool,
}

impl KanbanCard {
    pub fn new(
        id: impl Into<String>,
        column_id: impl Into<String>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            column_id: column_id.into(),
            title: title.into(),
            detail: None,
            position: 0,
            version: 1,
            movable: true,
        }
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn position(mut self, position: u32) -> Self {
        self.position = position;
        self
    }

    pub fn version(mut self, version: u64) -> Self {
        self.version = version;
        self
    }

    pub fn movable(mut self, movable: bool) -> Self {
        self.movable = movable;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanBoardView {
    pub id: String,
    pub title: String,
    pub version: u64,
    pub columns: Vec<KanbanColumn>,
    pub cards: Vec<KanbanCard>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanTransition {
    pub key: String,
    pub card_id: String,
    pub from_column: String,
    pub to_column: String,
    pub to_index: usize,
    pub expected_board_version: u64,
    pub expected_card_version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanReceipt {
    pub key: String,
    pub card_id: String,
    pub card_version: u64,
    pub board_version: u64,
}

pub trait KanbanPort: Send + Sync {
    fn transition(&self, transition: &KanbanTransition) -> Result<KanbanReceipt, KanbanError>;
}

#[derive(Clone)]
pub struct KanbanPortHandle(pub Arc<dyn KanbanPort>);

impl PartialEq for KanbanPortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KanbanError {
    Schema(String),
    UnknownCard(String),
    UnknownColumn(String),
    Duplicate(String),
    Denied(String),
    StaleCard(String),
    StaleBoard,
    Pending,
    Rejected(String),
}

impl fmt::Display for KanbanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", kanban_error_copy(self))
    }
}

impl std::error::Error for KanbanError {}

pub fn kanban_error_copy(error: &KanbanError) -> String {
    match error {
        KanbanError::Schema(message) => message.clone(),
        KanbanError::UnknownCard(id) => format!("Unknown card: {id}."),
        KanbanError::UnknownColumn(id) => format!("Unknown column: {id}."),
        KanbanError::Duplicate(id) => format!("Duplicate id: {id}."),
        KanbanError::Denied(id) => format!("Card {id} cannot be moved."),
        KanbanError::StaleCard(id) => format!("Card {id} changed. Reload before moving it."),
        KanbanError::StaleBoard => "Board changed. Reload before moving a card.".to_owned(),
        KanbanError::Pending => "Wait for the current move to finish.".to_owned(),
        KanbanError::Rejected(message) => message.clone(),
    }
}

fn bounded(value: &str, max: usize) -> bool {
    value.chars().count() <= max
        && !value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
}

fn id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(char::is_control)
        && !value.chars().any(char::is_whitespace)
}

fn label_ok(value: &str) -> bool {
    !value.trim().is_empty() && value.trim() == value && bounded(value, MAX_LABEL_CHARS)
}

fn title_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.trim() == value
        && value.chars().count() <= MAX_TITLE_CHARS
        && !value.chars().any(char::is_control)
}

fn schema_of(view: &KanbanBoardView) -> Option<KanbanError> {
    if !id_ok(&view.id) {
        return Some(KanbanError::Schema("Board id is invalid.".to_owned()));
    }
    if !title_ok(&view.title) {
        return Some(KanbanError::Schema("Board title is invalid.".to_owned()));
    }
    if view.version == 0 {
        return Some(KanbanError::Schema("Board version is invalid.".to_owned()));
    }
    if view.columns.is_empty() {
        return Some(KanbanError::Schema("Board has no columns.".to_owned()));
    }
    if view.columns.len() > MAX_COLUMNS {
        return Some(KanbanError::Schema(
            "Board has too many columns.".to_owned(),
        ));
    }
    if view.cards.len() > MAX_CARDS {
        return Some(KanbanError::Schema("Board has too many cards.".to_owned()));
    }
    let mut column_ids: BTreeSet<&str> = BTreeSet::new();
    for column in &view.columns {
        if !id_ok(&column.id) {
            return Some(KanbanError::Schema(format!(
                "Column id is invalid: {}.",
                column.id
            )));
        }
        if !column_ids.insert(column.id.as_str()) {
            return Some(KanbanError::Duplicate(column.id.clone()));
        }
        if !label_ok(&column.label) {
            return Some(KanbanError::Schema(format!(
                "Column {} label is invalid.",
                column.id
            )));
        }
    }
    let mut card_ids: BTreeSet<&str> = BTreeSet::new();
    for card in &view.cards {
        if !id_ok(&card.id) {
            return Some(KanbanError::Schema(format!(
                "Card id is invalid: {}.",
                card.id
            )));
        }
        if !card_ids.insert(card.id.as_str()) {
            return Some(KanbanError::Duplicate(card.id.clone()));
        }
        if !column_ids.contains(card.column_id.as_str()) {
            return Some(KanbanError::UnknownColumn(card.column_id.clone()));
        }
        if !title_ok(&card.title) {
            return Some(KanbanError::Schema(format!(
                "Card {} title is invalid.",
                card.id
            )));
        }
        if card
            .detail
            .as_deref()
            .is_some_and(|detail| !bounded(detail, MAX_TEXT_CHARS))
        {
            return Some(KanbanError::Schema(format!(
                "Card {} detail is invalid.",
                card.id
            )));
        }
        if card.version == 0 {
            return Some(KanbanError::Schema(format!(
                "Card {} version is invalid.",
                card.id
            )));
        }
    }
    None
}

pub fn ordered_cards<'a>(cards: &'a [KanbanCard], column_id: &str) -> Vec<&'a KanbanCard> {
    let mut ordered: Vec<&KanbanCard> = cards
        .iter()
        .filter(|card| card.column_id == column_id)
        .collect();
    ordered.sort_by(|left, right| (left.position, &left.id).cmp(&(right.position, &right.id)));
    ordered
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KanbanKey {
    Earlier,
    Later,
    First,
    Last,
    PrevColumn,
    NextColumn,
}

pub fn key_move(key: &Key) -> Option<KanbanKey> {
    match key {
        Key::Named(NamedKey::ArrowUp) => Some(KanbanKey::Earlier),
        Key::Named(NamedKey::ArrowDown) => Some(KanbanKey::Later),
        Key::Named(NamedKey::Home) => Some(KanbanKey::First),
        Key::Named(NamedKey::End) => Some(KanbanKey::Last),
        Key::Named(NamedKey::ArrowLeft) => Some(KanbanKey::PrevColumn),
        Key::Named(NamedKey::ArrowRight) => Some(KanbanKey::NextColumn),
        _ => None,
    }
}

pub fn key_target(
    columns: &[KanbanColumn],
    cards: &[KanbanCard],
    card_id: &str,
    move_kind: KanbanKey,
) -> Option<(String, usize)> {
    let card = cards.iter().find(|card| card.id == card_id)?;
    let column_index = columns
        .iter()
        .position(|column| column.id == card.column_id)?;
    let in_column = ordered_cards(cards, &card.column_id);
    let index = in_column.iter().position(|entry| entry.id == card_id)?;
    match move_kind {
        KanbanKey::Earlier => Some((card.column_id.clone(), index.saturating_sub(1))),
        KanbanKey::Later => Some((
            card.column_id.clone(),
            (index + 1).min(in_column.len().saturating_sub(1)),
        )),
        KanbanKey::First => Some((card.column_id.clone(), 0)),
        KanbanKey::Last => Some((card.column_id.clone(), in_column.len().saturating_sub(1))),
        KanbanKey::PrevColumn | KanbanKey::NextColumn => {
            let neighbor = match move_kind {
                KanbanKey::PrevColumn => column_index.checked_sub(1)?,
                _ => column_index + 1,
            };
            let column = columns.get(neighbor)?;
            let target_len = ordered_cards(cards, &column.id).len();
            Some((column.id.clone(), index.min(target_len)))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct PendingMove {
    before: Vec<KanbanCard>,
    transition: KanbanTransition,
    key: String,
    card_id: String,
    expected_board_version: u64,
    expected_card_version: u64,
}

#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    board_id: String,
    board_version: u64,
    columns: Vec<String>,
    cards: Vec<(String, String, u32, u64, bool)>,
    can_move: bool,
    permissions: Vec<String>,
    required_permission: Option<String>,
    pending: Option<String>,
    attempt: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KanbanState {
    board_id: String,
    title: String,
    base_version: u64,
    columns: Vec<KanbanColumn>,
    base: Vec<KanbanCard>,
    cards: Vec<KanbanCard>,
    pending: Option<PendingMove>,
    can_move: bool,
    permissions: Vec<String>,
    required_permission: Option<String>,
    width: u32,
    selected: Option<String>,
    error: Option<KanbanError>,
    announcement: Option<String>,
    schema: Option<KanbanError>,
    attempt: u64,
}

impl KanbanState {
    pub fn new(
        view: KanbanBoardView,
        can_move: bool,
        permissions: Vec<String>,
        required_permission: Option<String>,
        width: u32,
    ) -> Self {
        let schema = schema_of(&view);
        Self {
            board_id: view.id,
            title: view.title,
            base_version: view.version,
            columns: view.columns,
            base: view.cards.clone(),
            cards: view.cards,
            pending: None,
            can_move,
            permissions,
            required_permission,
            width,
            selected: None,
            error: None,
            announcement: None,
            schema,
            attempt: 0,
        }
    }

    pub fn board_id(&self) -> &str {
        &self.board_id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn board_version(&self) -> u64 {
        self.base_version
    }

    pub fn columns(&self) -> &[KanbanColumn] {
        &self.columns
    }

    pub fn cards(&self) -> &[KanbanCard] {
        &self.cards
    }

    pub fn card(&self, id: &str) -> Option<&KanbanCard> {
        self.cards.iter().find(|card| card.id == id)
    }

    pub fn column_cards(&self, column_id: &str) -> Vec<KanbanCard> {
        ordered_cards(&self.cards, column_id)
            .iter()
            .map(|card| (*card).clone())
            .collect()
    }

    pub fn column_label(&self, column_id: &str) -> Option<&str> {
        self.columns
            .iter()
            .find(|column| column.id == column_id)
            .map(|column| column.label.as_str())
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn layout(&self) -> KanbanLayout {
        layout_for_width(self.width)
    }

    pub fn schema(&self) -> Option<&KanbanError> {
        self.schema.as_ref()
    }

    pub fn error(&self) -> Option<&KanbanError> {
        self.error.as_ref()
    }

    pub fn announcement(&self) -> Option<&str> {
        self.announcement.as_deref()
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn pending_card(&self) -> Option<&str> {
        self.pending.as_ref().map(|pending| pending.card_id.as_str())
    }

    pub fn pending_transition(&self) -> Option<KanbanTransition> {
        self.pending.as_ref().map(|pending| pending.transition.clone())
    }

    pub fn is_stale(&self, version: u64) -> bool {
        version < self.base_version
    }

    pub fn view(&self) -> KanbanBoardView {
        KanbanBoardView {
            id: self.board_id.clone(),
            title: self.title.clone(),
            version: self.base_version,
            columns: self.columns.clone(),
            cards: self.cards.clone(),
        }
    }

    pub fn base_view(&self) -> KanbanBoardView {
        KanbanBoardView {
            id: self.board_id.clone(),
            title: self.title.clone(),
            version: self.base_version,
            columns: self.columns.clone(),
            cards: self.base.clone(),
        }
    }

    pub fn keyboard_order(&self) -> Vec<String> {
        let mut order = Vec::with_capacity(self.cards.len());
        for column in &self.columns {
            for card in ordered_cards(&self.cards, &column.id) {
                order.push(card.id.clone());
            }
        }
        order
    }

    fn stamp(&self) -> Stamp {
        Stamp {
            board_id: self.board_id.clone(),
            board_version: self.base_version,
            columns: self
                .columns
                .iter()
                .map(|column| column.id.clone())
                .collect(),
            cards: self
                .cards
                .iter()
                .map(|card| {
                    (
                        card.id.clone(),
                        card.column_id.clone(),
                        card.position,
                        card.version,
                        card.movable,
                    )
                })
                .collect(),
            can_move: self.can_move,
            permissions: self.permissions.clone(),
            required_permission: self.required_permission.clone(),
            pending: self
                .pending
                .as_ref()
                .map(|pending| pending.key.clone()),
            attempt: self.attempt,
        }
    }

    fn matches_stamp(&self, stamp: &Stamp) -> bool {
        &self.stamp() == stamp
    }

    pub fn can_move_card(&self, card_id: &str) -> bool {
        if self.schema.is_some() || !self.can_move {
            return false;
        }
        if let Some(required) = self.required_permission.as_deref() {
            if !self.permissions.iter().any(|held| held == required) {
                return false;
            }
        }
        self.card(card_id).is_some_and(|card| card.movable)
    }
}

fn renumber(cards: &mut [KanbanCard], column_id: &str) {
    let ordered: Vec<String> = ordered_cards(cards, column_id)
        .iter()
        .map(|card| card.id.clone())
        .collect();
    for (position, card_id) in ordered.iter().enumerate() {
        if let Some(card) = cards.iter_mut().find(|card| &card.id == card_id) {
            card.position = u32::try_from(position).unwrap_or(u32::MAX);
        }
    }
}

fn apply_move(cards: &mut Vec<KanbanCard>, card_id: &str, to_column: &str, to_index: usize) {
    let Some(card) = cards.iter_mut().find(|card| card.id == card_id) else {
        return;
    };
    let from_column = card.column_id.clone();
    card.column_id = to_column.to_owned();
    let same_column = from_column == to_column;
    let mut target: Vec<String> = ordered_cards(cards, to_column)
        .iter()
        .filter(|entry| entry.id != card_id)
        .map(|entry| entry.id.clone())
        .collect();
    let index = to_index.min(target.len());
    target.insert(index, card_id.to_owned());
    for (position, entry_id) in target.iter().enumerate() {
        if let Some(entry) = cards.iter_mut().find(|entry| &entry.id == entry_id) {
            entry.position = u32::try_from(position).unwrap_or(u32::MAX);
        }
    }
    if !same_column {
        renumber(cards, &from_column);
    }
}

fn key_parts(key: &str) -> Option<(&str, u64)> {
    let (board, attempt) = key.rsplit_once(':')?;
    Some((board, attempt.parse().ok()?))
}

fn stale_receipt_key(receipt_key: &str, pending_key: &str, board_id: &str) -> bool {
    let Some((_, pending_attempt)) = key_parts(pending_key) else {
        return false;
    };
    match key_parts(receipt_key) {
        Some((board, attempt)) => board != board_id || attempt < pending_attempt,
        None => false,
    }
}

impl KanbanState {
    pub fn sync(
        &mut self,
        view: KanbanBoardView,
        can_move: bool,
        permissions: Vec<String>,
        required_permission: Option<String>,
    ) -> bool {
        let access_changed = self.can_move != can_move
            || self.permissions != permissions
            || self.required_permission != required_permission;
        self.can_move = can_move;
        self.permissions = permissions;
        self.required_permission = required_permission;
        let lost_permission = self
            .pending
            .as_ref()
            .map(|pending| pending.card_id.clone())
            .filter(|card_id| !self.can_move_card(card_id));
        if view.id != self.board_id {
            self.replace(view);
            if let Some(card_id) = lost_permission {
                self.error = Some(KanbanError::Denied(card_id));
            }
            return true;
        }
        if view.version < self.base_version {
            let dropped = self.drop_denied_pending();
            return access_changed || dropped;
        }
        let incoming = KanbanBoardView {
            id: self.board_id.clone(),
            title: self.title.clone(),
            version: self.base_version,
            columns: self.columns.clone(),
            cards: self.base.clone(),
        };
        let same_base = view.version == self.base_version
            && view.title == incoming.title
            && view.columns == incoming.columns
            && view.cards == incoming.cards;
        if same_base {
            let dropped = self.drop_denied_pending();
            return access_changed || dropped;
        }
        self.replace(view);
        if let Some(card_id) = lost_permission {
            self.error = Some(KanbanError::Denied(card_id));
        }
        true
    }

    fn replace(&mut self, view: KanbanBoardView) {
        self.schema = schema_of(&view);
        self.board_id = view.id;
        self.title = view.title;
        self.base_version = view.version;
        self.columns = view.columns;
        self.base = view.cards.clone();
        self.cards = view.cards;
        self.pending = None;
        self.error = None;
        self.announcement = None;
        if let Some(id) = self.selected.clone() {
            if !self.cards.iter().any(|card| card.id == id) {
                self.selected = None;
            }
        }
    }

    pub fn set_width(&mut self, width: u32) {
        self.width = width;
    }

    pub fn select(&mut self, id: &str) -> bool {
        if self.cards.iter().any(|card| card.id == id) {
            self.selected = Some(id.to_owned());
            true
        } else {
            false
        }
    }

    pub fn deselect(&mut self) {
        self.selected = None;
    }

    fn guard(&self, card_id: &str, column_id: &str) -> Result<(), KanbanError> {
        if let Some(error) = self.schema.as_ref() {
            return Err(error.clone());
        }
        if self.pending.is_some() {
            return Err(KanbanError::Pending);
        }
        if !self.columns.iter().any(|column| column.id == column_id) {
            return Err(KanbanError::UnknownColumn(column_id.to_owned()));
        }
        let Some(card) = self.card(card_id) else {
            return Err(KanbanError::UnknownCard(card_id.to_owned()));
        };
        if !self.can_move_card(card_id) {
            return Err(KanbanError::Denied(card.id.clone()));
        }
        Ok(())
    }

    pub fn move_to(
        &mut self,
        card_id: &str,
        to_column: &str,
        to_index: usize,
        expected_board_version: u64,
        expected_card_version: u64,
    ) -> Result<Option<KanbanTransition>, KanbanError> {
        if let Err(error) = self.guard(card_id, to_column) {
            if matches!(error, KanbanError::Denied(_)) {
                self.error = Some(error.clone());
            }
            return Err(error);
        }
        if expected_board_version != self.base_version {
            self.error = Some(KanbanError::StaleBoard);
            return Err(KanbanError::StaleBoard);
        }
        let Some(card) = self.card(card_id).cloned() else {
            return Err(KanbanError::UnknownCard(card_id.to_owned()));
        };
        if expected_card_version != card.version {
            self.error = Some(KanbanError::StaleCard(card_id.to_owned()));
            return Err(KanbanError::StaleCard(card_id.to_owned()));
        }
        let from_column = card.column_id.clone();
        let current_index = ordered_cards(&self.cards, &from_column)
            .iter()
            .position(|entry| entry.id == card_id)
            .unwrap_or(0);
        if from_column == to_column {
            let excluded_len = ordered_cards(&self.cards, to_column)
                .len()
                .saturating_sub(1);
            if to_index.min(excluded_len) == current_index {
                return Ok(None);
            }
        }
        let mut candidate = self.cards.clone();
        apply_move(&mut candidate, card_id, to_column, to_index);
        if candidate == self.cards {
            return Ok(None);
        }
        let effective_index = ordered_cards(&candidate, to_column)
            .iter()
            .position(|entry| entry.id == card_id)
            .unwrap_or(to_index);
        let key = format!("{}:{}", self.board_id, self.attempt);
        self.attempt = self.attempt.saturating_add(1);
        let transition = KanbanTransition {
            key: key.clone(),
            card_id: card_id.to_owned(),
            from_column: from_column.clone(),
            to_column: to_column.to_owned(),
            to_index: effective_index,
            expected_board_version,
            expected_card_version,
        };
        self.pending = Some(PendingMove {
            before: std::mem::replace(&mut self.cards, candidate),
            transition: transition.clone(),
            key,
            card_id: card_id.to_owned(),
            expected_board_version,
            expected_card_version,
        });
        self.error = None;
        self.selected = Some(card_id.to_owned());
        let column_label = self.column_label(to_column).unwrap_or(to_column).to_owned();
        self.announcement = Some(format!("Moving {} to {}.", card.title, column_label));
        Ok(Some(transition))
    }

    pub fn move_by_key(
        &mut self,
        card_id: &str,
        key: &Key,
    ) -> Result<Option<KanbanTransition>, KanbanError> {
        let Some(move_kind) = key_move(key) else {
            return Ok(None);
        };
        let (to_column, to_index) = match key_target(&self.columns, &self.cards, card_id, move_kind)
        {
            Some(target) => target,
            None => {
                if self.card(card_id).is_some() {
                    return Ok(None);
                }
                return Err(KanbanError::UnknownCard(card_id.to_owned()));
            }
        };
        let board_version = self.base_version;
        let card_version = self.card(card_id).map_or(0, |card| card.version);
        self.move_to(card_id, &to_column, to_index, board_version, card_version)
    }

    pub fn drag_to(
        &mut self,
        card_id: &str,
        to_column: &str,
        to_index: usize,
    ) -> Result<Option<KanbanTransition>, KanbanError> {
        let board_version = self.base_version;
        let card_version = self.card(card_id).map_or(0, |card| card.version);
        self.move_to(card_id, to_column, to_index, board_version, card_version)
    }

    pub fn accept(&mut self) -> bool {
        let _ = self.pending.as_ref();
        false
    }

    pub fn succeed(&mut self, receipt: KanbanReceipt) -> bool {
        let Some(pending) = self.pending.clone() else {
            return false;
        };
        if receipt.key != pending.key || receipt.card_id != pending.card_id {
            if receipt.key != pending.key
                && stale_receipt_key(&receipt.key, &pending.key, &self.board_id)
            {
                return false;
            }
            self.error = Some(KanbanError::Rejected(
                "Owner returned an invalid receipt.".to_owned(),
            ));
            return false;
        }
        let Some(card) = self.card(&receipt.card_id).cloned() else {
            self.error = Some(KanbanError::StaleCard(receipt.card_id.clone()));
            self.rollback();
            return false;
        };
        if !self.can_move_card(&pending.card_id) {
            self.error = Some(KanbanError::Denied(pending.card_id.clone()));
            self.rollback();
            return false;
        }
        if self.base_version != pending.expected_board_version {
            self.error = Some(KanbanError::StaleBoard);
            self.rollback();
            return false;
        }
        if card.version != pending.expected_card_version {
            self.error = Some(KanbanError::StaleCard(receipt.card_id.clone()));
            self.rollback();
            return false;
        }
        if receipt.board_version <= self.base_version {
            self.error = Some(KanbanError::StaleBoard);
            self.rollback();
            return false;
        }
        if receipt.card_version <= card.version {
            self.error = Some(KanbanError::StaleCard(receipt.card_id.clone()));
            self.rollback();
            return false;
        }
        self.pending = None;
        if let Some(entry) = self
            .cards
            .iter_mut()
            .find(|entry| entry.id == receipt.card_id)
        {
            entry.version = receipt.card_version;
        }
        self.base_version = receipt.board_version;
        self.base = self.cards.clone();
        self.error = None;
        let column_label = self
            .column_label(&card.column_id)
            .unwrap_or(&card.column_id)
            .to_owned();
        self.announcement = Some(format!("Moved {} to {}.", card.title, column_label));
        true
    }

    pub fn reject(&mut self, reason: KanbanError) -> bool {
        if self.pending.is_none() {
            return false;
        }
        self.error = Some(reason);
        self.rollback()
    }

    fn drop_denied_pending(&mut self) -> bool {
        let denied = self
            .pending
            .as_ref()
            .map(|pending| pending.card_id.clone())
            .filter(|card_id| !self.can_move_card(card_id));
        match denied {
            Some(card_id) => self.reject(KanbanError::Denied(card_id)),
            None => false,
        }
    }

    pub fn rollback(&mut self) -> bool {
        let Some(pending) = self.pending.take() else {
            return false;
        };
        if pending.expected_board_version == self.base_version {
            self.cards = pending.before;
        } else {
            self.cards = self.base.clone();
        }
        self.announcement = None;
        true
    }

    pub fn discard(&mut self) -> bool {
        if self.rollback() {
            self.error = None;
            true
        } else {
            false
        }
    }

    pub fn revert(&mut self) -> bool {
        let changed = self.cards != self.base || self.pending.is_some();
        self.cards = self.base.clone();
        self.pending = None;
        self.error = None;
        self.announcement = None;
        changed
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    use web_sys::wasm_bindgen::JsCast;
    if let Some(el) = web_sys::window()
        .and_then(|w| w.document())
        .and_then(|d| d.get_element_by_id(id))
    {
        if !el.has_attribute("disabled") {
            if let Ok(el) = el.dyn_into::<web_sys::HtmlElement>() {
                let _ = el.focus();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

fn pending_matches(board: &KanbanState, transition: &KanbanTransition) -> bool {
    board.pending.as_ref().is_some_and(|pending| {
        pending.key == transition.key && pending.card_id == transition.card_id
    })
}

fn settle_port(
    board: &mut KanbanState,
    port: &dyn KanbanPort,
    transition: &KanbanTransition,
) -> bool {
    if !pending_matches(board, transition) {
        return false;
    }
    match port.transition(transition) {
        Ok(receipt) => {
            if board.succeed(receipt) {
                return true;
            }
            if pending_matches(board, transition) {
                board.reject(KanbanError::Rejected(
                    "Owner returned an invalid receipt.".to_owned(),
                ));
            }
            false
        }
        Err(KanbanError::Pending) => {
            if pending_matches(board, transition) {
                board.error = Some(KanbanError::Pending);
            }
            false
        }
        Err(error) => {
            if pending_matches(board, transition) {
                board.reject(error);
            }
            false
        }
    }
}

fn resume_pending(
    board: &mut KanbanState,
    port: &dyn KanbanPort,
) -> Option<KanbanTransition> {
    let transition = board.pending_transition()?;
    if settle_port(board, port, &transition) {
        Some(transition)
    } else {
        None
    }
}

fn settle(
    mut state: Signal<KanbanState>,
    outcome: Result<Option<KanbanTransition>, KanbanError>,
    port: &Option<KanbanPortHandle>,
    on_change: &Option<EventHandler<KanbanTransition>>,
) -> bool {
    let Ok(Some(transition)) = outcome else {
        return false;
    };
    let Some(port) = port.as_ref() else {
        state
            .write()
            .reject(KanbanError::Denied(transition.card_id.clone()));
        return false;
    };
    let settled = {
        let mut board = state.write();
        settle_port(&mut board, port.0.as_ref(), &transition)
    };
    if !settled {
        return false;
    }
    if let Some(handler) = on_change.as_ref() {
        handler.call(transition);
    }
    true
}

fn resume(
    mut state: Signal<KanbanState>,
    port: &Option<KanbanPortHandle>,
    on_change: &Option<EventHandler<KanbanTransition>>,
) -> bool {
    let Some(port) = port.as_ref() else {
        return false;
    };
    let settled = {
        let mut board = state.write();
        resume_pending(&mut board, port.0.as_ref())
    };
    match settled {
        Some(transition) => {
            if let Some(handler) = on_change.as_ref() {
                handler.call(transition);
            }
            true
        }
        None => false,
    }
}

fn send_move(
    mut state: Signal<KanbanState>,
    port: Option<KanbanPortHandle>,
    on_change: Option<EventHandler<KanbanTransition>>,
    stamp: Stamp,
    card_id: &str,
    to_column: &str,
    to_index: usize,
) -> bool {
    let versions = {
        let board = state.peek();
        match board.guard(card_id, to_column) {
            Ok(()) => {}
            Err(error) => {
                let denied = matches!(error, KanbanError::Denied(_));
                drop(board);
                if denied {
                    state.write().error = Some(error);
                }
                return false;
            }
        }
        if !board.matches_stamp(&stamp) {
            return false;
        }
        (
            board.base_version,
            board.card(card_id).map_or(0, |card| card.version),
        )
    };
    let outcome = {
        let mut board = state.write();
        board.move_to(card_id, to_column, to_index, versions.0, versions.1)
    };
    settle(state, outcome, &port, &on_change)
}

fn send_drag(
    state: Signal<KanbanState>,
    port: Option<KanbanPortHandle>,
    on_change: Option<EventHandler<KanbanTransition>>,
    stamp: Stamp,
    card_id: &str,
    to_column: &str,
    to_index: usize,
) -> bool {
    send_move(state, port, on_change, stamp, card_id, to_column, to_index)
}

#[allow(clippy::too_many_arguments)]
fn card_view(
    dom: &str,
    card: &KanbanCard,
    column_label: &str,
    own_index: usize,
    prev_column: Option<String>,
    next_column: Option<String>,
    state: Signal<KanbanState>,
    mut drag: Signal<Option<String>>,
    mut hover: Signal<Option<String>>,
    port: Option<KanbanPortHandle>,
    on_change: Option<EventHandler<KanbanTransition>>,
    stamp: Stamp,
) -> Element {
    let snapshot = state.read();
    let busy = snapshot.has_pending();
    let movable = snapshot.can_move_card(&card.id);
    let is_drag = drag.read().as_deref() == Some(card.id.as_str());
    let is_hover = hover.read().as_deref() == Some(card.id.as_str());
    drop(snapshot);
    let el_id = format!("{dom}-card-{}", card.id);
    let drag_attr = if movable && !busy { "true" } else { "false" };
    let tab_attr = if movable { "0" } else { "-1" };
    let mut card_class = "workspace-kanban-card".to_owned();
    if is_drag {
        card_class.push_str(" workspace-kanban-drag");
    }
    if is_hover {
        card_class.push_str(" workspace-kanban-hover");
    }
    let aria = format!("{}, in {}", card.title, column_label);
    let start_id = card.id.clone();
    let over_id = card.id.clone();
    let key_id = card.id.clone();
    let focus_el = el_id.clone();
    let prev_id = card.id.clone();
    let next_id = card.id.clone();
    let prev_port = port.clone();
    let next_port = port.clone();
    let prev_change = on_change.clone();
    let next_change = on_change.clone();
    let key_port = port.clone();
    let key_change = on_change.clone();
    let key_stamp = stamp.clone();
    let prev_stamp = stamp.clone();
    let next_stamp = stamp;
    let prev_focus = focus_el.clone();
    let next_focus = focus_el.clone();
    let prev_label = format!("Move {} to the previous column", card.title);
    let next_label = format!("Move {} to the next column", card.title);
    let show_prev = prev_column.is_some();
    let show_next = next_column.is_some();
    let prev_target = prev_column.unwrap_or_default();
    let next_target = next_column.unwrap_or_default();
    rsx! {
        article {
            key: "{card.id}",
            id: "{el_id}",
            class: "{card_class}",
            draggable: "{drag_attr}",
            tabindex: "{tab_attr}",
            aria_label: "{aria}",
            ondragstart: move |_| {
                drag.set(Some(start_id.clone()));
                hover.set(Some(start_id.clone()));
            },
            ondragover: move |evt| {
                evt.prevent_default();
                hover.set(Some(over_id.clone()));
            },
            ondragend: move |_| {
                drag.set(None);
                hover.set(None);
            },
            onkeydown: move |evt| {
                if key_move(&evt.key()).is_some() {
                    evt.prevent_default();
                    let _ = send_key(state, key_port.clone(), key_change.clone(), key_stamp.clone(), &key_id, &evt.key());
                    focus_id(&focus_el);
                }
            },
            span { class: "workspace-kanban-card-title", "{card.title}" }
            if let Some(detail) = card.detail.as_deref() {
                p { class: "fx-muted", "{detail}" }
            }
            if movable && show_prev {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{prev_label}",
                    disabled: busy,
                    onclick: move |_| {
                        if !send_drag(state, prev_port.clone(), prev_change.clone(), prev_stamp.clone(), &prev_id, &prev_target, own_index) {
                            focus_id(&prev_focus);
                        }
                    },
                    "Previous"
                }
            }
            if movable && show_next {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{next_label}",
                    disabled: busy,
                    onclick: move |_| {
                        if !send_drag(state, next_port.clone(), next_change.clone(), next_stamp.clone(), &next_id, &next_target, own_index) {
                            focus_id(&next_focus);
                        }
                    },
                    "Next"
                }
            }
        }
    }
}

fn send_key(
    state: Signal<KanbanState>,
    port: Option<KanbanPortHandle>,
    on_change: Option<EventHandler<KanbanTransition>>,
    stamp: Stamp,
    card_id: &str,
    key: &Key,
) -> bool {
    let target = {
        let board = state.peek();
        match key_move(key) {
            Some(move_kind) => key_target(&board.columns, &board.cards, card_id, move_kind),
            None => None,
        }
    };
    match target {
        Some((to_column, to_index)) => {
            send_move(state, port, on_change, stamp, card_id, &to_column, to_index)
        }
        None => false,
    }
}

#[component]
pub fn WorkspaceKanban(
    dom_id: String,
    board: KanbanBoardView,
    width: u32,
    can_move: bool,
    permissions: Vec<String>,
    required_permission: Option<String>,
    port: Option<KanbanPortHandle>,
    on_change: Option<EventHandler<KanbanTransition>>,
) -> Element {
    let move_enabled = can_move && port.is_some();
    let mut state = use_signal(|| {
        KanbanState::new(
            board.clone(),
            move_enabled,
            permissions.clone(),
            required_permission.clone(),
            width,
        )
    });
    let mut drag = use_signal(|| None::<String>);
    let mut hover = use_signal(|| None::<String>);
    let changed = {
        let mut current = state.write();
        let synced = current.sync(
            board.clone(),
            move_enabled,
            permissions.clone(),
            required_permission.clone(),
        );
        let rolled_back = if port.is_none() {
            let pending_id = current.pending_card().map(str::to_owned);
            match pending_id {
                Some(card_id) => current.reject(KanbanError::Denied(card_id)),
                None => false,
            }
        } else {
            false
        };
        current.set_width(width);
        synced || rolled_back
    };
    if changed {
        drag.set(None);
        hover.set(None);
    }
    let dom_ok = dom_id_ok(&dom_id);
    let dom = if dom_ok {
        dom_id.clone()
    } else {
        "wk".to_owned()
    };
    let snapshot = state.read();
    let schema = snapshot.schema().cloned();
    let title = snapshot.title().to_owned();
    let layout = snapshot.layout();
    let layout_text = layout.label().to_owned();
    let pending = snapshot.has_pending();
    let error_text = snapshot.error().map(kanban_error_copy);
    let announcement = snapshot.announcement().map(str::to_owned);
    let stamp = snapshot.stamp();
    let groups: Vec<(KanbanColumn, Vec<KanbanCard>)> = snapshot
        .columns()
        .iter()
        .map(|column| (column.clone(), snapshot.column_cards(&column.id)))
        .collect();
    let column_count = groups.len();
    let card_count: usize = groups.iter().map(|(_, cards)| cards.len()).sum();
    drop(snapshot);
    let can_retry = port.is_some();
    let retry_port = port.clone();
    let retry_change = on_change.clone();
    match schema {
        Some(error) => rsx! {
            div { class: "workspace-kanban", role: "region", aria_label: "Kanban board",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Kanban unavailable" }
                    p { class: "fx-error", "{kanban_error_copy(&error)}" }
                }
            }
        },
        None => rsx! {
            div { class: "workspace-kanban", role: "region", aria_label: "{title}",
                div { class: "workspace-kanban-bar",
                    h2 { class: "workspace-kanban-title", "{title}" }
                    span { class: "fx-muted", "{column_count} columns · {card_count} cards · {layout_text}" }
                    if pending && can_retry {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                resume(state, &retry_port, &retry_change);
                            },
                            "Retry move"
                        }
                    }
                    if pending {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            onclick: move |_| {
                                state.write().discard();
                            },
                            "Discard move"
                        }
                    }
                }
                if let Some(message) = error_text.as_ref() {
                    p { class: "fx-error", role: "alert", "{message}" }
                }
                if let Some(message) = announcement.as_ref() {
                    p { class: "fx-muted", role: "status", aria_live: "polite", "{message}" }
                }
                if move_enabled {
                    p { class: "fx-muted", "Arrow keys move the focused card. Drag cards between columns or use Previous and Next." }
                }
                div { class: "workspace-kanban-board", style: "{board_style(layout)}",

                    for (col_idx, (column, cards)) in groups.iter().enumerate() {
                        {
                            let col_id = column.id.clone();
                            let label = column.label.clone();
                            let count = cards.len();
                            let col_title = format!("{label} ({count})");
                            let heading_id = format!("{dom}-col-{col_id}");
                            let style = column_style(layout);
                            let prev_column = if col_idx == 0 {
                                None
                            } else {
                                groups.get(col_idx - 1).map(|(prev, _)| prev.id.clone())
                            };
                            let next_column = groups.get(col_idx + 1).map(|(next, _)| next.id.clone());
                            let drop_port = port.clone();
                            let drop_change = on_change.clone();
                            let drop_stamp = stamp.clone();
                            let drop_col = col_id.clone();
                            rsx! {
                                section {
                                    key: "{col_id}",
                                    class: "workspace-kanban-column",
                                    style: "{style}",
                                    aria_label: "{col_title}",
                                    ondragover: move |evt| {
                                        evt.prevent_default();
                                    },
                                    ondrop: move |_| {
                                        let source_card = drag.read().clone();
                                        let hover_card = hover.read().clone();
                                        let (target_index, can_drop) = {
                                            let board_state = state.read();
                                            let ids: Vec<String> = board_state.column_cards(&drop_col).iter().map(|entry| entry.id.clone()).collect();
                                            let found = hover_card.as_ref().and_then(|hovered| ids.iter().position(|entry| entry == hovered));
                                            (found.unwrap_or(ids.len()), source_card.is_some())
                                        };
                                        drag.set(None);
                                        hover.set(None);
                                        if can_drop {
                                            if let Some(source) = source_card {
                                                send_drag(state, drop_port.clone(), drop_change.clone(), drop_stamp.clone(), &source, &drop_col, target_index);
                                            }
                                        }
                                    },
                                    h3 { id: "{heading_id}", class: "workspace-kanban-column-title", "{col_title}" }
                                    if cards.is_empty() {
                                        p { class: "fx-muted", "No cards" }
                                    }
                                    for (card_idx, card) in cards.iter().enumerate() {
                                        {
                                            card_view(&dom, card, &label, card_idx, prev_column.clone(), next_column.clone(), state, drag, hover, port.clone(), on_change.clone(), stamp.clone())
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(id: &str, label: &str) -> KanbanColumn {
        KanbanColumn::new(id, label)
    }

    fn card(id: &str, column: &str, title: &str, position: u32) -> KanbanCard {
        KanbanCard::new(id, column, title).position(position)
    }

    fn board() -> KanbanBoardView {
        KanbanBoardView {
            id: "board-1".to_owned(),
            title: "Work".to_owned(),
            version: 3,
            columns: vec![
                col("todo", "To do"),
                col("doing", "Doing"),
                col("done", "Done"),
            ],
            cards: vec![
                card("a", "todo", "Alpha", 0),
                card("b", "todo", "Beta", 1),
                card("c", "doing", "Gamma", 0),
                card("d", "done", "Delta", 0),
            ],
        }
    }

    fn state() -> KanbanState {
        KanbanState::new(
            board(),
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        )
    }

    fn ids(board_state: &KanbanState, column: &str) -> Vec<String> {
        board_state
            .column_cards(column)
            .iter()
            .map(|entry| entry.id.clone())
            .collect()
    }

    fn base_ids(board_state: &KanbanState, column: &str) -> Vec<String> {
        ordered_cards(&board_state.base_view().cards, column)
            .iter()
            .map(|entry| entry.id.clone())
            .collect()
    }

    #[test]
    fn layout_modes_follow_width_breakpoints() {
        assert_eq!(layout_for_width(1600), KanbanLayout::Row);
        assert_eq!(layout_for_width(WIDE_MIN_WIDTH), KanbanLayout::Row);
        assert_eq!(layout_for_width(WIDE_MIN_WIDTH - 1), KanbanLayout::Scroll);
        assert_eq!(layout_for_width(MEDIUM_MIN_WIDTH), KanbanLayout::Scroll);
        assert_eq!(layout_for_width(MEDIUM_MIN_WIDTH - 1), KanbanLayout::Stack);
        assert_eq!(layout_for_width(0), KanbanLayout::Stack);
        assert!(board_style(KanbanLayout::Row).contains("flex-direction:row"));
        assert!(board_style(KanbanLayout::Scroll).contains("scroll-snap-type"));
        assert!(board_style(KanbanLayout::Stack).contains("flex-direction:column"));
        assert!(column_style(KanbanLayout::Stack).contains("min-width:0"));
        assert!(column_style(KanbanLayout::Row).contains("min-width:16rem"));
    }

    #[test]
    fn keyboard_order_is_column_major_in_every_layout() {
        let mut board_state = state();
        assert_eq!(board_state.keyboard_order(), vec!["a", "b", "c", "d"]);
        assert_eq!(board_state.layout(), KanbanLayout::Row);
        board_state.set_width(MEDIUM_MIN_WIDTH);
        assert_eq!(board_state.layout(), KanbanLayout::Scroll);
        assert_eq!(board_state.keyboard_order(), vec!["a", "b", "c", "d"]);
        board_state.set_width(0);
        assert_eq!(board_state.layout(), KanbanLayout::Stack);
        assert_eq!(board_state.keyboard_order(), vec!["a", "b", "c", "d"]);
    }

    #[test]
    fn ordered_cards_sort_by_position_then_id() {
        let cards = vec![
            card("b", "todo", "Beta", 5),
            card("a", "todo", "Alpha", 5),
            card("c", "todo", "Gamma", 1),
            card("d", "done", "Delta", 0),
        ];
        let ordered = ordered_cards(&cards, "todo");
        let got: Vec<&str> = ordered.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(got, vec!["c", "a", "b"]);
    }

    #[test]
    fn key_move_maps_arrows_home_and_end() {
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowUp)),
            Some(KanbanKey::Earlier)
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowDown)),
            Some(KanbanKey::Later)
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::Home)),
            Some(KanbanKey::First)
        );
        assert_eq!(key_move(&Key::Named(NamedKey::End)), Some(KanbanKey::Last));
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowLeft)),
            Some(KanbanKey::PrevColumn)
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowRight)),
            Some(KanbanKey::NextColumn)
        );
        assert_eq!(key_move(&Key::Named(NamedKey::Escape)), None);
    }

    #[test]
    fn key_target_clamps_and_stays_in_bounds() {
        let view = board();
        assert_eq!(
            key_target(&view.columns, &view.cards, "b", KanbanKey::Later),
            Some(("todo".to_owned(), 1))
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "b", KanbanKey::Earlier),
            Some(("todo".to_owned(), 0))
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "a", KanbanKey::Last),
            Some(("todo".to_owned(), 1))
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "b", KanbanKey::NextColumn),
            Some(("doing".to_owned(), 1))
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "a", KanbanKey::PrevColumn),
            None
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "d", KanbanKey::NextColumn),
            None
        );
        assert_eq!(
            key_target(&view.columns, &view.cards, "missing", KanbanKey::Later),
            None
        );
    }

    #[test]
    fn keyboard_move_is_optimistic_until_accept() {
        let mut board_state = state();
        let transition = board_state
            .move_by_key("a", &Key::Named(NamedKey::ArrowRight))
            .unwrap()
            .unwrap();
        assert_eq!(transition.card_id, "a");
        assert_eq!(transition.from_column, "todo");
        assert_eq!(transition.to_column, "doing");
        assert_eq!(transition.to_index, 0);
        assert_eq!(transition.expected_board_version, 3);
        assert_eq!(transition.expected_card_version, 1);
        assert!(transition.key.starts_with("board-1:"));
        assert_eq!(ids(&board_state, "doing"), vec!["a", "c"]);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(board_state.has_pending());
        assert!(board_state.announcement().unwrap().contains("Alpha"));
        assert!(!board_state.accept());
        assert!(board_state.has_pending());
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        let receipt = KanbanReceipt {
            key: transition.key.clone(),
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        };
        assert!(board_state.succeed(receipt));
        assert!(!board_state.has_pending());
        assert_eq!(base_ids(&board_state, "doing"), vec!["a", "c"]);
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().version, 2);
        assert!(!board_state.accept());
    }

    #[test]
    fn rejected_move_rolls_back_to_base_and_keeps_error() {
        let mut board_state = state();
        let moved = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(moved.to_column, "done");
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        let reason = KanbanError::Rejected("Owner denied the move.".to_owned());
        assert!(board_state.reject(reason.clone()));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), Some(&reason));
        assert_eq!(board_state.announcement(), None);
        assert!(!board_state.reject(reason));
        assert!(!board_state.rollback());
    }

    #[test]
    fn port_receipt_confirms_and_wrong_key_is_ignored() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 1).unwrap().unwrap();
        let wrong = KanbanReceipt {
            key: "board-1:99".to_owned(),
            card_id: "a".to_owned(),
            card_version: 5,
            board_version: 9,
        };
        assert!(!board_state.succeed(wrong));
        assert!(board_state.has_pending());
        assert_eq!(board_state.board_version(), 3);
        let receipt = KanbanReceipt {
            key: transition.key.clone(),
            card_id: "a".to_owned(),
            card_version: 5,
            board_version: 9,
        };
        assert!(board_state.succeed(receipt));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.board_version(), 9);
        assert_eq!(board_state.card("a").unwrap().version, 5);
        assert_eq!(base_ids(&board_state, "done"), vec!["d", "a"]);
        assert!(!state().succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 6,
            board_version: 10,
        }));
    }

    #[test]
    fn local_accept_never_confirms_a_move() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(!board_state.accept());
        assert!(board_state.has_pending());
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
    }

    #[test]
    fn stale_board_and_card_versions_block_without_change() {
        let mut board_state = state();
        assert_eq!(
            board_state.move_to("a", "done", 0, 2, 1),
            Err(KanbanError::StaleBoard)
        );
        assert_eq!(board_state.error(), Some(&KanbanError::StaleBoard));
        assert_eq!(
            board_state.move_to("a", "done", 0, 3, 7),
            Err(KanbanError::StaleCard("a".to_owned()))
        );
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::StaleCard("a".to_owned()))
        );
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert!(!board_state.has_pending());
        assert!(board_state.is_stale(2));
        assert!(!board_state.is_stale(3));
    }

    #[test]
    fn stale_receipt_rolls_back_move_without_committing() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 99).unwrap().unwrap();
        assert_eq!(transition.to_index, 1);
        assert_eq!(
            board_state.announcement(),
            Some("Moving Alpha to Done.")
        );
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key.clone(),
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 3,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(board_state.column_cards("todo")[0].position, 0);
        assert_eq!(board_state.column_cards("todo")[1].position, 1);
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(board_state.error(), Some(&KanbanError::StaleBoard));
        assert_eq!(board_state.announcement(), None);
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 0,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::StaleCard("a".to_owned()))
        );
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(
            board_state.announcement(),
            Some("Moved Alpha to Done.")
        );
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
    }

    #[test]
    fn permission_denial_blocks_keyboard_drag_and_locked_cards() {
        let locked = KanbanState::new(
            board(),
            false,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        );
        let mut board_state = locked;
        assert!(!board_state.can_move_card("a"));
        assert_eq!(
            board_state.drag_to("a", "done", 0),
            Err(KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(
            board_state.move_by_key("a", &Key::Named(NamedKey::ArrowRight)),
            Err(KanbanError::Denied("a".to_owned()))
        );
        let denied = KanbanState::new(
            board(),
            true,
            Vec::new(),
            Some("kanban.move".to_owned()),
            1600,
        );
        let mut board_state = denied;
        assert_eq!(
            board_state.drag_to("a", "done", 0),
            Err(KanbanError::Denied("a".to_owned()))
        );
        let mut view = board();
        view.cards[3] = view.cards[3].clone().movable(false);
        let mut board_state = KanbanState::new(view, true, Vec::new(), None, 1600);
        assert!(!board_state.can_move_card("d"));
        assert_eq!(
            board_state.drag_to("d", "todo", 0),
            Err(KanbanError::Denied("d".to_owned()))
        );
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert!(!board_state.has_pending());
    }

    #[test]
    fn unknown_ids_are_rejected_without_change() {
        let mut board_state = state();
        assert_eq!(
            board_state.drag_to("missing", "done", 0),
            Err(KanbanError::UnknownCard("missing".to_owned()))
        );
        assert_eq!(
            board_state.drag_to("a", "missing", 0),
            Err(KanbanError::UnknownColumn("missing".to_owned()))
        );
        assert_eq!(
            board_state.move_by_key("missing", &Key::Named(NamedKey::ArrowDown)),
            Err(KanbanError::UnknownCard("missing".to_owned()))
        );
        assert_eq!(board_state.keyboard_order(), vec!["a", "b", "c", "d"]);
        assert!(!board_state.has_pending());
    }

    #[test]
    fn pending_blocks_second_move_and_bounds_are_no_ops() {
        let mut board_state = state();
        assert_eq!(
            board_state.move_by_key("a", &Key::Named(NamedKey::ArrowLeft)),
            Ok(None)
        );
        assert_eq!(
            board_state.move_by_key("a", &Key::Named(NamedKey::ArrowUp)),
            Ok(None)
        );
        assert_eq!(board_state.drag_to("a", "todo", 0), Ok(None));
        assert_eq!(board_state.drag_to("b", "todo", 1), Ok(None));
        assert!(board_state.drag_to("a", "doing", 0).unwrap().is_some());
        assert_eq!(
            board_state.drag_to("b", "done", 0),
            Err(KanbanError::Pending)
        );
        assert_eq!(
            board_state.move_by_key("b", &Key::Named(NamedKey::ArrowDown)),
            Err(KanbanError::Pending)
        );
        assert!(board_state.rollback());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(!board_state.has_pending());
    }

    #[test]
    fn drag_to_clamped_same_spot_is_noop_with_sparse_positions() {
        let mut view = board();
        view.cards[0] = view.cards[0].clone().position(10);
        view.cards[1] = view.cards[1].clone().position(20);
        let mut board_state = KanbanState::new(
            view,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        );
        assert_eq!(board_state.drag_to("b", "todo", 99), Ok(None));
        assert_eq!(board_state.drag_to("b", "todo", 2), Ok(None));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        let todo = board_state.column_cards("todo");
        assert_eq!(todo[0].position, 10);
        assert_eq!(todo[1].position, 20);
        let transition = board_state.drag_to("a", "todo", 99).unwrap().unwrap();
        assert_eq!(transition.to_index, 1);
        assert_eq!(ids(&board_state, "todo"), vec!["b", "a"]);
        assert!(board_state.rollback());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(board_state.column_cards("todo")[0].position, 10);
        assert_eq!(board_state.column_cards("todo")[1].position, 20);
    }

    #[test]
    fn denied_move_restores_actual_source_position() {
        let mut view = board();
        view.cards[0] = view.cards[0].clone().position(10);
        view.cards[1] = view.cards[1].clone().position(20);
        let mut board_state = KanbanState::new(
            view,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        );
        let before = board_state.base_view().cards.clone();
        let transition = board_state
            .move_by_key("b", &Key::Named(NamedKey::ArrowRight))
            .unwrap()
            .unwrap();
        assert_eq!(transition.from_column, "todo");
        assert_eq!(transition.to_column, "doing");
        assert!(board_state.has_pending());
        assert_eq!(
            board_state.drag_to("b", "done", 0),
            Err(KanbanError::Pending)
        );
        assert_eq!(
            board_state.move_by_key("b", &Key::Named(NamedKey::ArrowDown)),
            Err(KanbanError::Pending)
        );
        assert!(board_state.reject(KanbanError::Denied("b".to_owned())));
        assert_eq!(board_state.cards(), before.as_slice());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        let restored = board_state.column_cards("todo");
        assert_eq!(restored[1].id, "b");
        assert_eq!(restored[1].position, 20);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("b".to_owned()))
        );
        assert!(!board_state.has_pending());
        let mut locked_view = board();
        locked_view.cards[1] = locked_view.cards[1].clone().movable(false);
        let mut locked = KanbanState::new(locked_view, true, Vec::new(), None, 1600);
        assert_eq!(
            locked.move_by_key("b", &Key::Named(NamedKey::ArrowRight)),
            Err(KanbanError::Denied("b".to_owned()))
        );
        assert_eq!(ids(&locked, "todo"), vec!["a", "b"]);
        assert_eq!(locked.column_cards("todo")[1].position, 1);
        assert!(!locked.has_pending());
    }

    #[test]
    fn rejected_move_restores_source_then_late_reject_keeps_newer_refresh() {
        let mut view = board();
        view.cards[0] = view.cards[0].clone().position(10);
        view.cards[1] = view.cards[1].clone().position(20);
        let mut board_state = KanbanState::new(
            view,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        );
        let transition = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        assert!(board_state.reject(KanbanError::Rejected(
            "Owner denied the move.".to_owned()
        )));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        let todo = board_state.column_cards("todo");
        assert_eq!(todo[0].position, 10);
        assert_eq!(todo[1].position, 20);
        let permissions = vec!["kanban.move".to_owned()];
        let required = Some("kanban.move".to_owned());
        let mut refreshed = board();
        refreshed.version = 4;
        refreshed.cards[0] = refreshed.cards[0]
            .clone()
            .position(3);
        refreshed.cards[0].title = "Alpha renamed".to_owned();
        refreshed.cards[1] = refreshed.cards[1].clone().position(9);
        assert!(board_state.sync(
            refreshed,
            true,
            permissions.clone(),
            required.clone(),
        ));
        assert_eq!(board_state.board_version(), 4);
        let mut refreshed = board_state.base_view();
        refreshed.version = 5;
        refreshed.cards[0].title = "Alpha final".to_owned();
        assert!(board_state.sync(refreshed, true, permissions, required));
        assert_eq!(board_state.board_version(), 5);
        assert!(!board_state.reject(KanbanError::Rejected(
            "Owner denied the move.".to_owned()
        )));
        assert!(!board_state.rollback());
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 6,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.board_version(), 5);
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        let todo = board_state.column_cards("todo");
        assert_eq!(todo[0].title, "Alpha final");
        assert_eq!(todo[0].position, 3);
        assert_eq!(todo[1].position, 9);
    }

    #[test]
    fn drag_to_clamps_index_and_renumbers_positions() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 99).unwrap().unwrap();
        assert_eq!(transition.to_column, "done");
        assert_eq!(ids(&board_state, "done"), vec!["d", "a"]);
        assert_eq!(ids(&board_state, "todo"), vec!["b"]);
        let done = board_state.column_cards("done");
        assert_eq!(done[0].position, 0);
        assert_eq!(done[1].position, 1);
        assert_eq!(board_state.column_cards("todo")[0].position, 0);
        assert!(!board_state.accept());
        assert!(board_state.has_pending());
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key.clone(),
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().version, 2);
        let mut board_state = state();
        assert!(board_state.drag_to("a", "todo", 1).unwrap().is_some());
        assert_eq!(ids(&board_state, "todo"), vec!["b", "a"]);
        let todo = board_state.column_cards("todo");
        assert_eq!(todo[0].position, 0);
        assert_eq!(todo[1].position, 1);
    }

    #[test]
    fn sync_ignores_stale_push_and_replaces_on_newer_board() {
        let mut board_state = state();
        assert!(board_state.drag_to("a", "done", 0).unwrap().is_some());
        assert!(board_state.has_pending());
        let permissions = vec!["kanban.move".to_owned()];
        let required = Some("kanban.move".to_owned());
        assert!(!board_state.sync(
            KanbanBoardView {
                version: 2,
                ..board()
            },
            true,
            permissions.clone(),
            required.clone(),
        ));
        assert!(board_state.has_pending());
        assert_eq!(ids(&board_state, "done"), vec!["a", "d"]);
        assert!(!board_state.sync(board(), true, permissions.clone(), required.clone()));
        assert!(board_state.has_pending());
        let mut newer = board();
        newer.version = 4;
        newer.cards[0].title = "Alpha renamed".to_owned();
        assert!(board_state.sync(newer, true, permissions, required));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().title, "Alpha renamed");
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(!board_state.revert());
    }

    #[test]
    fn schema_rejects_duplicate_unknown_column_and_bad_versions() {
        let mut dup = board();
        dup.cards.push(card("a", "done", "Copy", 1));
        let board_state = KanbanState::new(dup, true, Vec::new(), None, 1600);
        assert_eq!(
            board_state.schema(),
            Some(&KanbanError::Duplicate("a".to_owned()))
        );
        let mut stray = board();
        stray.cards[0].column_id = "missing".to_owned();
        let board_state = KanbanState::new(stray, true, Vec::new(), None, 1600);
        assert_eq!(
            board_state.schema(),
            Some(&KanbanError::UnknownColumn("missing".to_owned()))
        );
        let mut empty = board();
        empty.columns = Vec::new();
        empty.cards = Vec::new();
        let mut board_state = KanbanState::new(empty, true, Vec::new(), None, 1600);
        assert!(matches!(board_state.schema(), Some(KanbanError::Schema(_))));
        assert!(board_state.drag_to("a", "todo", 0).is_err());
        let mut unversioned = board();
        unversioned.version = 0;
        let board_state = KanbanState::new(unversioned, true, Vec::new(), None, 1600);
        assert!(matches!(board_state.schema(), Some(KanbanError::Schema(_))));
    }

    #[test]
    fn board_limits_are_enforced() {
        let mut wide = board();
        wide.columns = (0..MAX_COLUMNS + 1)
            .map(|index| col(&format!("col{index}"), "Column"))
            .collect();
        wide.cards = vec![card("a", "col0", "Alpha", 0)];
        let board_state = KanbanState::new(wide, true, Vec::new(), None, 1600);
        assert!(matches!(board_state.schema(), Some(KanbanError::Schema(_))));
        let mut crowded = board();
        crowded.cards = (0..MAX_CARDS + 1)
            .map(|index| {
                card(
                    &format!("card{index}"),
                    "todo",
                    "Card",
                    index.try_into().unwrap(),
                )
            })
            .collect();
        let board_state = KanbanState::new(crowded, true, Vec::new(), None, 1600);
        assert!(matches!(board_state.schema(), Some(KanbanError::Schema(_))));
    }

    #[test]
    fn permission_loss_while_pending_rolls_back_and_blocks_commit() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.has_pending());
        assert_eq!(ids(&board_state, "done"), vec!["a", "d"]);
        assert!(board_state.sync(
            board(),
            false,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(board_state.announcement(), None);
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        let mut board_state = state();
        let transition = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert!(board_state.has_pending());
        assert!(board_state.sync(
            KanbanBoardView {
                version: 2,
                ..board()
            },
            true,
            Vec::new(),
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("b".to_owned()))
        );
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
    }

    #[test]
    fn stale_revision_after_pending_blocks_commit() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.has_pending());
        let mut newer = board();
        newer.version = 4;
        newer.cards[0].title = "Alpha renamed".to_owned();
        assert!(board_state.sync(
            newer,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.board_version(), 4);
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 5,
        }));
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(board_state.card("a").unwrap().title, "Alpha renamed");
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
    }

    #[test]
    fn error_copy_covers_stale_denied_and_pending() {
        assert!(kanban_error_copy(&KanbanError::StaleBoard).contains("Reload"));
        assert!(kanban_error_copy(&KanbanError::StaleCard("a".to_owned())).contains("a"));
        assert!(kanban_error_copy(&KanbanError::Denied("a".to_owned())).contains("cannot be moved"));
        assert!(kanban_error_copy(&KanbanError::Pending).contains("Wait"));
        assert_eq!(
            KanbanError::StaleBoard.to_string(),
            kanban_error_copy(&KanbanError::StaleBoard)
        );
    }

    #[test]
    fn stamp_invalidates_after_pending_success_refresh_and_revocation() {
        let mut board_state = state();
        let stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&stamp));
        let transition = board_state.drag_to("a", "doing", 0).unwrap().unwrap();
        assert!(!board_state.matches_stamp(&stamp));
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.matches_stamp(&stamp));
        let stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&stamp));
        let mut refreshed = board_state.base_view();
        refreshed.version = 5;
        refreshed.cards[0].position = 7;
        assert!(board_state.sync(
            refreshed,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.matches_stamp(&stamp));
        let stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&stamp));
        assert!(board_state.sync(
            board_state.base_view(),
            true,
            Vec::new(),
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.matches_stamp(&stamp));
    }

    #[test]
    fn keyboard_pending_permission_loss_rolls_back_like_pointer() {
        let mut board_state = state();
        let transition = board_state
            .move_by_key("b", &Key::Named(NamedKey::ArrowRight))
            .unwrap()
            .unwrap();
        assert_eq!(transition.to_column, "doing");
        assert!(board_state.has_pending());
        assert!(board_state.sync(
            board(),
            true,
            Vec::new(),
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("b".to_owned()))
        );
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "doing"), vec!["c"]);
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
        let mut board_state = state();
        let transition = board_state
            .move_by_key("b", &Key::Named(NamedKey::ArrowRight))
            .unwrap()
            .unwrap();
        assert!(board_state.has_pending());
        assert!(board_state.sync(
            KanbanBoardView {
                version: 2,
                ..board()
            },
            true,
            Vec::new(),
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("b".to_owned()))
        );
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
    }

    #[test]
    fn permission_loss_between_drag_and_drop_blocks_both_paths_identically() {
        let mut board_state = state();
        let stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&stamp));
        assert!(board_state.sync(
            board(),
            false,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.matches_stamp(&stamp));
        assert_eq!(
            board_state.drag_to("a", "done", 0),
            Err(KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(
            board_state.move_by_key("a", &Key::Named(NamedKey::ArrowRight)),
            Err(KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert!(!board_state.has_pending());
    }

    struct CountingPort {
        calls: std::sync::atomic::AtomicUsize,
        mode: u8,
    }

    impl KanbanPort for CountingPort {
        fn transition(
            &self,
            transition: &KanbanTransition,
        ) -> Result<KanbanReceipt, KanbanError> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            match self.mode {
                0 => Err(KanbanError::Rejected(
                    "Owner denied the move.".to_owned(),
                )),
                1 => Ok(KanbanReceipt {
                    key: transition.key.clone(),
                    card_id: transition.card_id.clone(),
                    card_version: 2,
                    board_version: 3,
                }),
                _ => Ok(KanbanReceipt {
                    key: format!("{}:bogus", transition.key),
                    card_id: transition.card_id.clone(),
                    card_version: 2,
                    board_version: 4,
                }),
            }
        }
    }

    #[test]
    fn rejected_port_move_restores_lane_with_single_command() {
        let mut board_state = state();
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 0,
        };
        let transition = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        let Err(error) = port.transition(&transition) else {
            panic!("port must reject");
        };
        assert_eq!(
            port.calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert!(board_state.reject(error.clone()));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(board_state.column_cards("todo")[1].position, 1);
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), Some(&error));
        assert!(!board_state.reject(error));
        assert!(!board_state.rollback());
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key.clone(),
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("b").unwrap().version, 1);
        assert_eq!(
            port.calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        let mut board_state = state();
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 1,
        };
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let receipt = port.transition(&transition).unwrap();
        assert_eq!(
            port.calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert!(!board_state.succeed(receipt));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), Some(&KanbanError::StaleBoard));
        assert!(!board_state.reject(KanbanError::Rejected(
            "Owner returned an invalid receipt.".to_owned()
        )));
        assert_eq!(board_state.error(), Some(&KanbanError::StaleBoard));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        let mut board_state = state();
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 2,
        };
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let receipt = port.transition(&transition).unwrap();
        assert_eq!(
            port.calls.load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        assert!(!board_state.succeed(receipt));
        assert!(board_state.has_pending());
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Rejected(
                "Owner returned an invalid receipt.".to_owned()
            ))
        );
        assert_eq!(
            board_state.drag_to("b", "done", 0),
            Err(KanbanError::Pending)
        );
        assert_eq!(ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(board_state.board_version(), 3);
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(board_state.board_version(), 4);
    }

    #[test]
    fn unknown_outcome_receipt_locks_move_until_correct_receipt() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let bogus = KanbanReceipt {
            key: format!("{}:bogus", transition.key),
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        };
        assert!(!board_state.succeed(bogus));
        assert!(board_state.has_pending());
        assert_eq!(board_state.pending_card(), Some("a"));
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Rejected(
                "Owner returned an invalid receipt.".to_owned()
            ))
        );
        assert_eq!(board_state.announcement(), Some("Moving Alpha to Done."));
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        assert_eq!(base_ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(base_ids(&board_state, "done"), vec!["d"]);
        assert_eq!(
            board_state.drag_to("b", "todo", 0),
            Err(KanbanError::Pending)
        );
        assert_eq!(
            board_state.move_by_key("b", &Key::Named(NamedKey::ArrowDown)),
            Err(KanbanError::Pending)
        );
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        assert_eq!(board_state.announcement(), Some("Moved Alpha to Done."));
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().version, 2);
    }

    struct FlakyPort {
        calls: std::sync::atomic::AtomicUsize,
        mode: u8,
    }

    impl KanbanPort for FlakyPort {
        fn transition(
            &self,
            transition: &KanbanTransition,
        ) -> Result<KanbanReceipt, KanbanError> {
            let call = self
                .calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if self.mode == 0 {
                return Err(KanbanError::Rejected(
                    "Owner denied the move.".to_owned(),
                ));
            }
            if self.mode == 2 || (self.mode == 1 && call == 0) {
                return Ok(KanbanReceipt {
                    key: format!("{}:bogus", transition.key),
                    card_id: transition.card_id.clone(),
                    card_version: 2,
                    board_version: 4,
                });
            }
            Ok(KanbanReceipt {
                key: transition.key.clone(),
                card_id: transition.card_id.clone(),
                card_version: 2,
                board_version: 4,
            })
        }
    }

    #[test]
    fn settle_port_failed_transition_restores_position_without_duplicate_call() {
        let mut view = board();
        view.cards[0] = view.cards[0].clone().position(10);
        view.cards[1] = view.cards[1].clone().position(20);
        let mut board_state = KanbanState::new(
            view,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
            1600,
        );
        let transition = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        let port = FlakyPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 1,
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        let todo = board_state.column_cards("todo");
        assert_eq!(todo[0].position, 10);
        assert_eq!(todo[1].position, 20);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Rejected(
                "Owner returned an invalid receipt.".to_owned()
            ))
        );
        assert_eq!(board_state.announcement(), None);
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("b").unwrap().version, 1);
        assert!(!board_state.succeed(KanbanReceipt {
            key: transition.key.clone(),
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
    }

    #[test]
    fn settle_port_mismatched_receipt_rolls_back_and_unlocks() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let port = FlakyPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 2,
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Rejected(
                "Owner returned an invalid receipt.".to_owned()
            ))
        );
        assert_eq!(board_state.announcement(), None);
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let port = FlakyPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 0,
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(!board_state.has_pending());
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Rejected(
                "Owner denied the move.".to_owned()
            ))
        );
    }

    struct PendingPort {
        calls: std::sync::atomic::AtomicUsize,
    }

    impl KanbanPort for PendingPort {
        fn transition(
            &self,
            _transition: &KanbanTransition,
        ) -> Result<KanbanReceipt, KanbanError> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(KanbanError::Pending)
        }
    }

    #[test]
    fn pending_port_outcome_keeps_move_and_blocks_duplicates_until_receipt() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let port = PendingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(board_state.has_pending());
        assert_eq!(board_state.pending_card(), Some("a"));
        assert_eq!(ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(ids(&board_state, "todo"), vec!["b"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Pending)
        );
        assert_eq!(
            board_state.announcement(),
            Some("Moving Alpha to Done.")
        );
        assert_eq!(
            board_state.drag_to("b", "done", 0),
            Err(KanbanError::Pending)
        );
        assert_eq!(
            board_state.move_by_key("b", &Key::Named(NamedKey::ArrowDown)),
            Err(KanbanError::Pending)
        );
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(board_state.succeed(KanbanReceipt {
            key: transition.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(board_state.board_version(), 4);
    }

    struct PendingThenOkPort {
        calls: std::sync::atomic::AtomicUsize,
        keys: std::sync::Mutex<Vec<String>>,
    }

    impl KanbanPort for PendingThenOkPort {
        fn transition(
            &self,
            transition: &KanbanTransition,
        ) -> Result<KanbanReceipt, KanbanError> {
            let call = self
                .calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.keys
                .lock()
                .unwrap()
                .push(transition.key.clone());
            if call == 0 {
                return Err(KanbanError::Pending);
            }
            Ok(KanbanReceipt {
                key: transition.key.clone(),
                card_id: transition.card_id.clone(),
                card_version: 2,
                board_version: 4,
            })
        }
    }

    #[test]
    fn pending_resume_re_settles_same_key_and_commits() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert_eq!(
            board_state.pending_transition(),
            Some(transition.clone())
        );
        let port = PendingThenOkPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            keys: std::sync::Mutex::new(Vec::new()),
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(board_state.has_pending());
        assert_eq!(board_state.error(), Some(&KanbanError::Pending));
        assert_eq!(
            resume_pending(&mut board_state, &port),
            Some(transition.clone())
        );
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            port.keys.lock().unwrap().clone(),
            vec![transition.key.clone(), transition.key.clone()]
        );
        assert!(!board_state.has_pending());
        assert_eq!(board_state.pending_transition(), None);
        assert_eq!(board_state.error(), None);
        assert_eq!(
            board_state.announcement(),
            Some("Moved Alpha to Done.")
        );
        assert_eq!(base_ids(&board_state, "done"), vec!["a", "d"]);
        assert_eq!(board_state.board_version(), 4);
        assert_eq!(board_state.card("a").unwrap().version, 2);
        assert_eq!(resume_pending(&mut board_state, &port), None);
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn discard_clears_pending_error_and_restores_cards() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let port = PendingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert!(board_state.has_pending());
        assert_eq!(board_state.error(), Some(&KanbanError::Pending));
        assert!(board_state.discard());
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        assert_eq!(board_state.announcement(), None);
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(board_state.board_version(), 3);
        assert!(!board_state.discard());
        assert!(board_state.drag_to("b", "done", 0).unwrap().is_some());
        assert!(board_state.reject(KanbanError::Denied("b".to_owned())));
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("b".to_owned()))
        );
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
    }

    #[test]
    fn late_settle_after_permission_loss_never_recalls_port_or_resurrects() {
        let mut board_state = state();
        let transition = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.sync(
            board(),
            false,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("a".to_owned()))
        );
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 1,
        };
        assert!(!settle_port(&mut board_state, &port, &transition));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert_eq!(ids(&board_state, "done"), vec!["d"]);
        assert_eq!(
            board_state.error(),
            Some(&KanbanError::Denied("a".to_owned()))
        );
        assert_eq!(board_state.board_version(), 3);
        assert_eq!(board_state.card("a").unwrap().version, 1);
    }

    #[test]
    fn late_settle_for_superseded_transition_preserves_new_pending() {
        let mut board_state = state();
        let stale = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.reject(KanbanError::Rejected(
            "Owner denied the move.".to_owned()
        )));
        let fresh = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(board_state.pending_card(), Some("b"));
        assert_eq!(board_state.error(), None);
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 1,
        };
        assert!(!settle_port(&mut board_state, &port, &stale));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(board_state.has_pending());
        assert_eq!(board_state.pending_card(), Some("b"));
        assert_eq!(board_state.error(), None);
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        assert_eq!(ids(&board_state, "todo"), vec!["a"]);
        assert!(board_state.succeed(KanbanReceipt {
            key: fresh.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(!board_state.has_pending());
        assert_eq!(base_ids(&board_state, "done"), vec!["b", "d"]);
        assert_eq!(board_state.board_version(), 4);
    }

    #[test]
    fn stale_receipt_after_board_switch_does_not_disturb_new_pending() {
        let mut board_state = state();
        let stale = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let other = KanbanBoardView {
            id: "board-2".to_owned(),
            title: "Other".to_owned(),
            version: 1,
            columns: vec![col("todo", "To do"), col("done", "Done")],
            cards: vec![
                card("x", "todo", "Xray", 0),
                card("y", "done", "Yankee", 0),
            ],
        };
        assert!(board_state.sync(
            other,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        assert!(!board_state.has_pending());
        let fresh = board_state.drag_to("x", "done", 0).unwrap().unwrap();
        assert_eq!(fresh.key, "board-2:1");
        assert!(!board_state.succeed(KanbanReceipt {
            key: stale.key.clone(),
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 2,
        }));
        assert!(board_state.has_pending());
        assert_eq!(board_state.pending_card(), Some("x"));
        assert_eq!(board_state.error(), None);
        assert_eq!(board_state.announcement(), Some("Moving Xray to Done."));
        assert_eq!(ids(&board_state, "done"), vec!["x", "y"]);
        assert_eq!(board_state.board_version(), 1);
        assert_eq!(board_state.card("x").unwrap().version, 1);
        assert!(board_state.succeed(KanbanReceipt {
            key: fresh.key,
            card_id: "x".to_owned(),
            card_version: 2,
            board_version: 2,
        }));
        assert_eq!(base_ids(&board_state, "done"), vec!["x", "y"]);
        assert_eq!(board_state.board_version(), 2);
    }

    #[test]
    fn superseded_receipt_does_not_disturb_new_pending_same_board() {
        let mut board_state = state();
        let stale = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        assert!(board_state.reject(KanbanError::Rejected(
            "Owner denied the move.".to_owned()
        )));
        let fresh = board_state.drag_to("b", "done", 0).unwrap().unwrap();
        assert_eq!(fresh.key, "board-1:1");
        assert!(!board_state.succeed(KanbanReceipt {
            key: stale.key,
            card_id: "a".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert!(board_state.has_pending());
        assert_eq!(board_state.pending_card(), Some("b"));
        assert_eq!(board_state.error(), None);
        assert_eq!(board_state.announcement(), Some("Moving Beta to Done."));
        assert_eq!(ids(&board_state, "done"), vec!["b", "d"]);
        assert_eq!(ids(&board_state, "todo"), vec!["a"]);
        assert!(board_state.succeed(KanbanReceipt {
            key: fresh.key,
            card_id: "b".to_owned(),
            card_version: 2,
            board_version: 4,
        }));
        assert_eq!(base_ids(&board_state, "done"), vec!["b", "d"]);
        assert_eq!(board_state.board_version(), 4);
    }

    #[test]
    fn late_settle_after_board_switch_never_calls_port_or_loses_cards() {
        let mut board_state = state();
        let stale = board_state.drag_to("a", "done", 0).unwrap().unwrap();
        let other = KanbanBoardView {
            id: "board-2".to_owned(),
            title: "Other".to_owned(),
            version: 1,
            columns: vec![col("todo", "To do"), col("done", "Done")],
            cards: vec![
                card("x", "todo", "Xray", 0),
                card("y", "done", "Yankee", 0),
            ],
        };
        assert!(board_state.sync(
            other,
            true,
            vec!["kanban.move".to_owned()],
            Some("kanban.move".to_owned()),
        ));
        let port = CountingPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 1,
        };
        assert!(!settle_port(&mut board_state, &port, &stale));
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert!(!board_state.has_pending());
        assert_eq!(board_state.error(), None);
        assert_eq!(ids(&board_state, "todo"), vec!["x"]);
        assert_eq!(ids(&board_state, "done"), vec!["y"]);
        assert_eq!(board_state.board_version(), 1);
    }

    #[test]
    fn settled_attempt_invalidates_pre_move_stamp_after_rollback() {
        let mut board_state = state();
        let stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&stamp));
        assert!(board_state.drag_to("a", "done", 0).unwrap().is_some());
        assert!(board_state.reject(KanbanError::Denied("a".to_owned())));
        assert_eq!(ids(&board_state, "todo"), vec!["a", "b"]);
        assert!(!board_state.matches_stamp(&stamp));
        let fresh_stamp = board_state.stamp();
        assert!(board_state.matches_stamp(&fresh_stamp));
    }

    #[derive(Clone, PartialEq)]
    struct SettleProbeProps {
        port: Option<KanbanPortHandle>,
        changes: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    }

    fn settle_probe(props: SettleProbeProps) -> Element {
        let mut state = use_signal(|| {
            let mut view = board();
            view.cards[0] = view.cards[0].clone().position(10);
            view.cards[1] = view.cards[1].clone().position(20);
            KanbanState::new(
                view,
                true,
                vec!["kanban.move".to_owned()],
                Some("kanban.move".to_owned()),
                1600,
            )
        });
        let mut done = use_signal(|| false);
        if !*done.peek() {
            *done.write() = true;
            let changes = props.changes.clone();
            let on_change = Some(EventHandler::new(move |moved: KanbanTransition| {
                changes.borrow_mut().push(moved.key);
            }));
            let outcome = state.write().move_to("b", "done", 0, 3, 1);
            settle(state, outcome, &props.port, &on_change);
        }
        let snapshot = state.read();
        let todo: Vec<String> = snapshot
            .column_cards("todo")
            .iter()
            .map(|card| format!("{}@{}", card.id, card.position))
            .collect();
        let done_cards: Vec<String> = snapshot
            .column_cards("done")
            .iter()
            .map(|card| format!("{}@{}", card.id, card.position))
            .collect();
        let text = format!(
            "todo:{};done:{};pending:{}",
            todo.join(","),
            done_cards.join(","),
            snapshot.has_pending()
        );
        rsx! {
            div { "{text}" }
        }
    }

    #[test]
    fn mounted_settle_failed_transition_restores_ordering_without_duplicate_command() {
        let flaky = std::sync::Arc::new(FlakyPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            mode: 0,
        });
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            settle_probe,
            SettleProbeProps {
                port: Some(KanbanPortHandle(flaky.clone())),
                changes: changes.clone(),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("todo:a@10,b@20"), "{text}");
        assert!(text.contains("done:d@0"), "{text}");
        assert!(text.contains("pending:false"), "{text}");
        assert_eq!(flaky.calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(changes.borrow().is_empty());
    }

    fn resume_probe(props: SettleProbeProps) -> Element {
        let mut state = use_signal(|| {
            KanbanState::new(
                board(),
                true,
                vec!["kanban.move".to_owned()],
                Some("kanban.move".to_owned()),
                1600,
            )
        });
        let mut done = use_signal(|| false);
        if !*done.peek() {
            *done.write() = true;
            let changes = props.changes.clone();
            let on_change = Some(EventHandler::new(move |moved: KanbanTransition| {
                changes.borrow_mut().push(moved.key);
            }));
            let outcome = state.write().drag_to("b", "done", 0);
            settle(state, outcome, &props.port, &on_change);
            resume(state, &props.port, &on_change);
        }
        let snapshot = state.read();
        let done_ids: Vec<String> = snapshot
            .column_cards("done")
            .iter()
            .map(|card| card.id.clone())
            .collect();
        let text = format!(
            "done:{};pending:{}",
            done_ids.join(","),
            snapshot.has_pending()
        );
        rsx! {
            div { "{text}" }
        }
    }

    #[test]
    fn mounted_pending_resume_commits_and_fires_on_change_once() {
        let port = std::sync::Arc::new(PendingThenOkPort {
            calls: std::sync::atomic::AtomicUsize::new(0),
            keys: std::sync::Mutex::new(Vec::new()),
        });
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            resume_probe,
            SettleProbeProps {
                port: Some(KanbanPortHandle(port.clone())),
                changes: changes.clone(),
            },
        );
        let text = format!("{:?}", dom.rebuild_to_vec());
        assert!(text.contains("done:b,d"), "{text}");
        assert!(text.contains("pending:false"), "{text}");
        assert_eq!(port.calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            port.keys.lock().unwrap().clone(),
            vec!["board-1:0".to_owned(), "board-1:0".to_owned()]
        );
        assert_eq!(changes.borrow().clone(), vec!["board-1:0".to_owned()]);
    }

    #[test]
    fn card_title_uses_title_limits() {
        let invalid = KanbanError::Schema("Card a title is invalid.".to_owned());
        let mut long = board();
        long.cards[0].title = "x".repeat(MAX_TITLE_CHARS + 1);
        assert_eq!(
            KanbanState::new(long, true, Vec::new(), None, 1600).schema(),
            Some(&invalid)
        );
        let mut multiline = board();
        multiline.cards[0].title = "Alpha\nBeta".to_owned();
        assert_eq!(
            KanbanState::new(multiline, true, Vec::new(), None, 1600).schema(),
            Some(&invalid)
        );
        let mut tabbed = board();
        tabbed.cards[0].title = "Alpha\tBeta".to_owned();
        assert_eq!(
            KanbanState::new(tabbed, true, Vec::new(), None, 1600).schema(),
            Some(&invalid)
        );
        let mut at_limit = board();
        at_limit.cards[0].title = "x".repeat(MAX_TITLE_CHARS);
        assert_eq!(
            KanbanState::new(at_limit, true, Vec::new(), None, 1600).schema(),
            None
        );
    }
}
