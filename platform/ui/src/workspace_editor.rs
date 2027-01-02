use dioxus::prelude::*;
use std::fmt;

use crate::workspace_grid::{
    columns_for_width, compact_layout, keyboard_order, move_widget, remap_layout, GridError,
    Layout, MoveDir, Widget, COMPACT_COLS, MAX_SPAN, MEDIUM_COLS, MEDIUM_MIN_WIDTH, WIDE_COLS,
    WIDE_MIN_WIDTH,
};

pub const MAX_HISTORY: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkspaceBreakpoint {
    Wide,
    Medium,
    #[default]
    Compact,
}

impl WorkspaceBreakpoint {
    pub fn cols(self) -> u32 {
        match self {
            Self::Wide => WIDE_COLS,
            Self::Medium => MEDIUM_COLS,
            Self::Compact => COMPACT_COLS,
        }
    }

    pub fn width(self) -> u32 {
        match self {
            Self::Wide => WIDE_MIN_WIDTH,
            Self::Medium => MEDIUM_MIN_WIDTH,
            Self::Compact => MEDIUM_MIN_WIDTH.saturating_sub(1),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Wide => "Wide",
            Self::Medium => "Medium",
            Self::Compact => "Compact",
        }
    }
}

pub fn breakpoint_for_width(width: u32) -> WorkspaceBreakpoint {
    match columns_for_width(width) {
        WIDE_COLS => WorkspaceBreakpoint::Wide,
        MEDIUM_COLS => WorkspaceBreakpoint::Medium,
        _ => WorkspaceBreakpoint::Compact,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorError {
    Locked,
    Pending,
    Unknown(String),
    Rejected(GridError),
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Locked => write!(f, "layout editor is locked"),
            Self::Pending => write!(f, "previous move is awaiting a decision"),
            Self::Unknown(id) => write!(f, "unknown widget id: {id}"),
            Self::Rejected(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for EditorError {}

pub fn key_dir(key: &Key) -> Option<MoveDir> {
    match key {
        Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => Some(MoveDir::Earlier),
        Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => Some(MoveDir::Later),
        Key::Named(NamedKey::Home) => Some(MoveDir::First),
        Key::Named(NamedKey::End) => Some(MoveDir::Last),
        _ => None,
    }
}

pub fn key_resize(key: &Key, modifiers: Modifiers) -> Option<(i32, i32)> {
    if modifiers.contains(Modifiers::CONTROL) || modifiers.contains(Modifiers::META) {
        return None;
    }
    let resized = modifiers.contains(Modifiers::SHIFT) || modifiers.contains(Modifiers::ALT);
    match key {
        Key::Named(NamedKey::ArrowRight) if resized => Some((1, 0)),
        Key::Named(NamedKey::ArrowLeft) if resized => Some((-1, 0)),
        Key::Named(NamedKey::ArrowDown) if resized => Some((0, 1)),
        Key::Named(NamedKey::ArrowUp) if resized => Some((0, -1)),
        Key::Character(text) if text == "+" || text == "=" => Some((1, 0)),
        Key::Character(text) if text == "-" || text == "_" => Some((-1, 0)),
        _ => None,
    }
}

fn key_move(key: &Key, modifiers: Modifiers) -> Option<MoveDir> {
    if modifiers.contains(Modifiers::CONTROL)
        || modifiers.contains(Modifiers::META)
        || modifiers.contains(Modifiers::ALT)
    {
        return None;
    }
    key_dir(key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryKey {
    Undo,
    Redo,
}

pub fn key_history(key: &Key, modifiers: Modifiers) -> Option<HistoryKey> {
    if modifiers.contains(Modifiers::ALT) {
        return None;
    }
    if !modifiers.contains(Modifiers::CONTROL) && !modifiers.contains(Modifiers::META) {
        return None;
    }
    match key {
        Key::Character(text) if text.eq_ignore_ascii_case("z") => {
            if modifiers.contains(Modifiers::SHIFT) {
                Some(HistoryKey::Redo)
            } else {
                Some(HistoryKey::Undo)
            }
        }
        Key::Character(text) if text.eq_ignore_ascii_case("y") => Some(HistoryKey::Redo),
        _ => None,
    }
}

pub fn escape_handled(state: &EditorState) -> bool {
    state.editable() && (state.drag_capture().is_some() || state.has_pending())
}

pub fn history_handled(state: &EditorState, action: HistoryKey) -> bool {
    match action {
        HistoryKey::Undo => state.can_undo(),
        HistoryKey::Redo => state.can_redo(),
    }
}

fn sync_layout(
    state: &mut EditorState,
    seen: (u32, u32),
    width: u32,
    max_rows: u32,
) -> ((u32, u32), bool) {
    if seen == (width, max_rows) {
        return (seen, false);
    }
    let applied = matches!(state.set_layout(width, max_rows), Ok(true));
    ((width, max_rows), applied)
}

fn retry_layout_seen(state: &EditorState, prev: (u32, u32), synced: bool) -> (u32, u32) {
    if synced && state.layout_rejected && (state.width(), state.max_rows()) != prev {
        (state.width(), state.max_rows())
    } else {
        prev
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorState {
    base: Vec<Widget>,
    widgets: Vec<Widget>,
    undo: Vec<Vec<Widget>>,
    redo: Vec<Vec<Widget>>,
    pending: Option<Vec<Widget>>,
    pending_id: Option<String>,
    editable: bool,
    width: u32,
    max_rows: u32,
    selected: Option<String>,
    error: Option<GridError>,
    layout_rejected: bool,
    revision: u64,
    drag: Option<(String, u64)>,
}

impl EditorState {
    pub fn new(widgets: Vec<Widget>, editable: bool, width: u32, max_rows: u32) -> Self {
        Self {
            base: widgets.clone(),
            widgets,
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            pending_id: None,
            editable,
            width,
            max_rows,
            selected: None,
            error: None,
            layout_rejected: false,
            revision: 0,
            drag: None,
        }
    }

    pub fn base(&self) -> &[Widget] {
        &self.base
    }

    pub fn widgets(&self) -> &[Widget] {
        &self.widgets
    }

    pub fn editable(&self) -> bool {
        self.editable
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn max_rows(&self) -> u32 {
        self.max_rows
    }

    pub fn cols(&self) -> u32 {
        columns_for_width(self.width)
    }

    pub fn breakpoint(&self) -> WorkspaceBreakpoint {
        breakpoint_for_width(self.width)
    }

    pub fn error(&self) -> Option<&GridError> {
        self.error.as_ref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn drag_capture(&self) -> Option<(&str, u64)> {
        self.drag.as_ref().map(|(id, revision)| (id.as_str(), *revision))
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn span(&self, id: &str) -> Option<(u32, u32)> {
        self.widgets
            .iter()
            .find(|widget| widget.id == id)
            .map(|widget| (widget.col_span, widget.row_span))
    }

    pub fn order(&self) -> Vec<String> {
        let mut sorted: Vec<&Widget> = self.widgets.iter().collect();
        sorted.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        sorted.iter().map(|widget| widget.id.clone()).collect()
    }

    pub fn layout(&self) -> Result<Layout, GridError> {
        compact_layout(&self.widgets, self.cols(), self.max_rows)
    }

    pub fn is_dirty(&self) -> bool {
        self.widgets != self.base
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn can_undo(&self) -> bool {
        self.editable && (self.pending.is_some() || !self.undo.is_empty())
    }

    pub fn can_redo(&self) -> bool {
        self.editable && self.pending.is_none() && !self.redo.is_empty()
    }

    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
        if !editable {
            self.selected = None;
            if self.drag.is_some() {
                self.bump();
            }
        }
    }

    pub fn set_width(&mut self, width: u32) -> Result<bool, EditorError> {
        let max_rows = self.max_rows;
        self.remap(width, max_rows)
    }

    pub fn set_breakpoint(
        &mut self,
        breakpoint: WorkspaceBreakpoint,
    ) -> Result<bool, EditorError> {
        let max_rows = self.max_rows;
        self.remap(breakpoint.width(), max_rows)
    }

    pub fn set_max_rows(&mut self, max_rows: u32) -> Result<bool, EditorError> {
        let width = self.width;
        self.remap(width, max_rows)
    }

    pub fn set_layout(&mut self, width: u32, max_rows: u32) -> Result<bool, EditorError> {
        self.remap(width, max_rows)
    }

    fn remap(&mut self, width: u32, max_rows: u32) -> Result<bool, EditorError> {
        if width == self.width && max_rows == self.max_rows {
            return Ok(false);
        }
        let cols = columns_for_width(width);
        if cols != self.cols() || max_rows != self.max_rows {
            if let Err(error) = remap_layout(&self.widgets, cols, max_rows) {
                self.error = Some(error.clone());
                self.layout_rejected = true;
                return Err(EditorError::Rejected(error));
            }
            if let Some(before) = &self.pending {
                if let Err(error) = remap_layout(before, cols, max_rows) {
                    self.error = Some(error.clone());
                    self.layout_rejected = true;
                    return Err(EditorError::Rejected(error));
                }
            }
        }
        self.width = width;
        self.max_rows = max_rows;
        self.error = None;
        self.layout_rejected = false;
        self.bump();
        Ok(true)
    }

    pub fn select(&mut self, id: &str) -> bool {
        if !self.editable {
            return false;
        }
        if self.widgets.iter().any(|widget| widget.id == id) {
            self.selected = Some(id.to_owned());
            true
        } else {
            false
        }
    }

    pub fn deselect(&mut self) {
        self.selected = None;
    }

    pub fn sync(&mut self, widgets: Vec<Widget>) {
        self.base = widgets.clone();
        self.widgets = widgets;
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.pending_id = None;
        self.error = None;
        if let Some(id) = self.selected.clone() {
            if !self.widgets.iter().any(|widget| widget.id == id) {
                self.selected = None;
            }
        }
        self.bump();
    }

    pub fn move_by(&mut self, id: &str, dir: MoveDir) -> Result<bool, EditorError> {
        self.select(id);
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let before = self.order();
        let mut candidate = self.widgets.clone();
        if let Err(error) = move_widget(&mut candidate, id, dir) {
            self.error = Some(error.clone());
            return Err(EditorError::Rejected(error));
        }
        let mut sorted: Vec<&Widget> = candidate.iter().collect();
        sorted.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        if sorted.len() == before.len()
            && sorted
                .iter()
                .zip(before.iter())
                .all(|(widget, id)| &widget.id == id)
        {
            return Ok(false);
        }
        let changed = self.apply(candidate)?;
        if changed {
            self.selected = Some(id.to_owned());
            self.pending_id = Some(id.to_owned());
        }
        Ok(changed)
    }

    pub fn move_by_captured(
        &mut self,
        revision: u64,
        id: &str,
        dir: MoveDir,
    ) -> Result<bool, EditorError> {
        if !self.editable {
            return Err(EditorError::Locked);
        }
        if self.pending.is_some() {
            return Err(EditorError::Pending);
        }
        if revision != self.revision {
            return Ok(false);
        }
        self.move_by(id, dir)
    }

    pub fn drag_to(&mut self, id: &str, index: usize) -> Result<bool, EditorError> {
        self.select(id);
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let ids = self.order();
        let from = ids.iter().position(|existing| existing == id).unwrap_or(0);
        let to = index.min(ids.len().saturating_sub(1));
        if to == from {
            return Ok(false);
        }
        let mut candidate = self.widgets.clone();
        let mut next: Vec<String> = ids.clone();
        let moved = next.remove(from);
        next.insert(to, moved);
        set_orders(&mut candidate, &next);
        let changed = self.apply(candidate)?;
        if changed {
            self.selected = Some(id.to_owned());
            self.pending_id = Some(id.to_owned());
        }
        Ok(changed)
    }

    pub fn begin_drag(&mut self, id: &str) -> Result<u64, EditorError> {
        self.guard(id)?;
        if self.drag.is_some() {
            self.bump();
        }
        self.drag = Some((id.to_owned(), self.revision));
        Ok(self.revision)
    }

    pub fn cancel_drag(&mut self) -> bool {
        if self.drag.is_none() {
            return false;
        }
        self.bump();
        true
    }

    pub fn drag_to_captured(&mut self, revision: u64, index: usize) -> Result<bool, EditorError> {
        if !self.editable {
            return Err(EditorError::Locked);
        }
        if self.pending.is_some() {
            return Err(EditorError::Pending);
        }
        let Some((id, captured)) = self.drag.clone() else {
            return Ok(false);
        };
        if captured != revision {
            return Ok(false);
        }
        if captured != self.revision {
            self.drag = None;
            return Ok(false);
        }
        self.drag = None;
        self.drag_to(&id, index)
    }

    pub fn resize(&mut self, id: &str, col_span: u32, row_span: u32) -> Result<bool, EditorError> {
        self.select(id);
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let mut candidate = self.widgets.clone();
        if let Some(widget) = candidate.iter_mut().find(|widget| widget.id == id) {
            widget.col_span = col_span;
            widget.row_span = row_span;
        }
        let changed = self.apply(candidate)?;
        if changed {
            self.selected = Some(id.to_owned());
            self.pending_id = Some(id.to_owned());
        }
        Ok(changed)
    }

    pub fn resize_by(
        &mut self,
        id: &str,
        cols_delta: i32,
        rows_delta: i32,
    ) -> Result<bool, EditorError> {
        self.select(id);
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let (col_span, row_span) = self.span(id).unwrap_or((1, 1));
        let cols = self.cols();
        let shown = i64::from(col_span.min(cols).max(1));
        let next_cols = if cols_delta == 0 || (cols_delta > 0 && col_span >= cols) {
            col_span
        } else {
            u32::try_from((shown + i64::from(cols_delta)).clamp(1, i64::from(cols))).unwrap_or(1)
        };
        let next_rows = if rows_delta == 0 {
            row_span
        } else {
            u32::try_from(
                (i64::from(row_span) + i64::from(rows_delta)).clamp(1, i64::from(MAX_SPAN)),
            )
            .unwrap_or(1)
        };
        self.resize(id, next_cols, next_rows)
    }

    pub fn resize_by_captured(
        &mut self,
        revision: u64,
        id: &str,
        cols_delta: i32,
        rows_delta: i32,
    ) -> Result<bool, EditorError> {
        if !self.editable {
            return Err(EditorError::Locked);
        }
        if self.pending.is_some() {
            return Err(EditorError::Pending);
        }
        if revision != self.revision {
            return Ok(false);
        }
        self.resize_by(id, cols_delta, rows_delta)
    }

    pub fn accept(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        if self.pending.take().is_some() {
            self.pending_id = None;
            self.base = self.widgets.clone();
            self.error = None;
            self.bump();
            true
        } else {
            false
        }
    }

    pub fn reject(&mut self, reason: GridError) -> bool {
        if !self.editable || self.pending.is_none() {
            return false;
        }
        self.error = Some(reason);
        self.rollback()
    }

    pub fn rollback(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        let Some(before) = self.pending.as_ref() else {
            return false;
        };
        if let Err(error) = compact_layout(before, self.cols(), self.max_rows) {
            self.error = Some(error);
            return false;
        }
        let Some(before) = self.pending.take() else {
            return false;
        };
        self.pending_id = None;
        self.widgets = before;
        self.undo.pop();
        self.bump();
        true
    }

    pub fn cancel_pending(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        let focus = self.pending_id.clone();
        if !self.rollback() {
            return false;
        }
        if let Some(id) = focus {
            if self.widgets.iter().any(|widget| widget.id == id) {
                self.selected = Some(id);
            }
        }
        true
    }

    pub fn undo(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        if self.pending.is_some() {
            return self.rollback();
        }
        let Some(prev) = self.undo.last() else {
            return false;
        };
        if let Err(error) = compact_layout(prev, self.cols(), self.max_rows) {
            self.undo.pop();
            self.error = Some(error);
            return false;
        }
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.widgets.clone());
        self.widgets = prev;
        self.error = None;
        self.bump();
        true
    }

    pub fn redo(&mut self) -> bool {
        if !self.editable || self.pending.is_some() {
            return false;
        }
        let Some(next) = self.redo.last() else {
            return false;
        };
        if let Err(error) = compact_layout(next, self.cols(), self.max_rows) {
            self.redo.pop();
            self.error = Some(error);
            return false;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.push_undo(self.widgets.clone());
        self.widgets = next;
        self.error = None;
        self.bump();
        true
    }

    pub fn revert(&mut self) -> bool {
        if !self.editable {
            return false;
        }
        let changed = self.is_dirty() || self.pending.is_some();
        self.widgets = self.base.clone();
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.pending_id = None;
        self.error = None;
        self.bump();
        changed
    }

    fn guard(&self, id: &str) -> Result<(), EditorError> {
        if !self.editable {
            return Err(EditorError::Locked);
        }
        if self.pending.is_some() {
            return Err(EditorError::Pending);
        }
        if !self.widgets.iter().any(|widget| widget.id == id) {
            return Err(EditorError::Unknown(id.to_owned()));
        }
        Ok(())
    }

    fn apply(&mut self, candidate: Vec<Widget>) -> Result<bool, EditorError> {
        if candidate == self.widgets {
            return Ok(false);
        }
        let current_overflows = matches!(
            compact_layout(&self.widgets, self.cols(), self.max_rows),
            Ok(layout) if !layout.overflow.is_empty()
        );
        let candidate_layout = match compact_layout(&candidate, self.cols(), self.max_rows) {
            Ok(layout) => layout,
            Err(error) => {
                self.error = Some(error.clone());
                return Err(EditorError::Rejected(error));
            }
        };
        if !current_overflows {
            if let Some(id) = candidate_layout.overflow.first() {
                let error = GridError::Overflow(id.clone());
                self.error = Some(error.clone());
                return Err(EditorError::Rejected(error));
            }
        }
        self.push_undo(self.widgets.clone());
        self.redo.clear();
        self.pending = Some(std::mem::replace(&mut self.widgets, candidate));
        self.error = None;
        self.bump();
        Ok(true)
    }

    fn bump(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.drag = None;
    }

    fn push_undo(&mut self, snapshot: Vec<Widget>) {
        self.undo.push(snapshot);
        if self.undo.len() > MAX_HISTORY {
            self.undo.remove(0);
        }
    }
}

fn set_orders(widgets: &mut [Widget], ids: &[String]) {
    for (position, id) in ids.iter().enumerate() {
        if let Some(widget) = widgets.iter_mut().find(|widget| &widget.id == id) {
            widget.order = u32::try_from(position).unwrap_or(u32::MAX);
        }
    }
}

fn emit(on_change: &Option<EventHandler<Vec<Widget>>>, state: Signal<EditorState>) {
    if let Some(handler) = on_change {
        handler.call(state.read().widgets().to_vec());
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

static NEXT_SCOPE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_scope() -> u64 {
    NEXT_SCOPE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn dom_id(scope: u64, id: &str) -> String {
    format!("workspace-editor-{scope}-tile-{id}")
}

fn focus_selected(state: Signal<EditorState>, scope: u64) {
    if let Some(id) = state.read().selected().map(|id| id.to_owned()) {
        focus_id(&dom_id(scope, &id));
    }
}

fn tile_styles(layout: &Layout) -> Vec<(String, String)> {
    keyboard_order(layout)
        .into_iter()
        .map(|id| {
            let style = if let Some(placed) = layout.placed.iter().find(|p| p.id == id) {
                format!(
                    "grid-column:{} / span {};grid-row:{} / span {};",
                    placed.col.saturating_add(1),
                    placed.col_span,
                    placed.row.saturating_add(1),
                    placed.row_span
                )
            } else {
                let index = layout.overflow.iter().position(|o| o == &id).unwrap_or(0);
                let row = layout
                    .rows
                    .saturating_add(u32::try_from(index).unwrap_or(u32::MAX))
                    .saturating_add(1);
                format!("grid-column:1 / -1;grid-row:{row};")
            };
            (id, style)
        })
        .collect()
}

fn tile(
    id: &str,
    scope: u64,
    style: &str,
    logical: &[String],
    mut state: Signal<EditorState>,
    mut drag: Signal<Option<String>>,
    mut hover: Signal<Option<String>>,
    on_change: Option<EventHandler<Vec<Widget>>>,
) -> Element {
    let wid = id.to_owned();
    let dom = dom_id(scope, &wid);
    let position = logical
        .iter()
        .position(|existing| existing == id)
        .unwrap_or(0);
    let last = logical.len().saturating_sub(1);
    let snapshot = state.read();
    let editable = snapshot.editable();
    let busy = snapshot.has_pending();
    let (col_span, row_span) = snapshot.span(id).unwrap_or((1, 1));
    let cols = snapshot.cols();
    let key_revision = snapshot.revision();
    let shown_cols = col_span.min(cols).max(1);
    let is_drag = drag.read().as_deref() == Some(id);
    drop(snapshot);
    let drag_attr = if editable && !busy { "true" } else { "false" };
    let tab_attr = if editable { "0" } else { "-1" };
    let tile_class = if is_drag {
        "workspace-grid-tile workspace-editor-tile workspace-editor-drag"
    } else {
        "workspace-grid-tile workspace-editor-tile"
    };
    let start_id = wid.clone();
    let over_id = wid.clone();
    let drop_id = wid.clone();
    let key_id = wid.clone();
    let focus_id = wid.clone();
    let early_id = wid.clone();
    let late_id = wid.clone();
    let wide_id = wid.clone();
    let narrow_id = wid.clone();
    let tall_id = wid.clone();
    let short_id = wid.clone();
    let drop_change = on_change.clone();
    let key_change = on_change.clone();
    let resize_change = on_change.clone();
    let earlier = on_change.clone();
    let later = on_change.clone();
    let wider = on_change.clone();
    let narrower = on_change.clone();
    let taller = on_change.clone();
    let shorter = on_change.clone();
    let label = format!("Move {wid} earlier");
    let later_label = format!("Move {wid} later");
    let size_label = format!(
        "{wid}, position {} of {}, {shown_cols} columns wide, {row_span} rows tall",
        position + 1,
        logical.len()
    );
    let wider_label = format!("Widen {wid}");
    let narrower_label = format!("Narrow {wid}");
    let taller_label = format!("Make {wid} taller");
    let shorter_label = format!("Make {wid} shorter");
    rsx! {
        div {
            key: "{wid}",
            id: "{dom}",
            role: "group",
            class: "{tile_class}",
            style: "{style}",
            draggable: "{drag_attr}",
            tabindex: "{tab_attr}",
            onfocus: move |_| {
                let _ = state.write().select(&focus_id);
            },
            aria_label: "{size_label}",
            ondragstart: move |_| {
                if state.write().begin_drag(&start_id).is_ok() {
                    drag.set(Some(start_id.clone()));
                    hover.set(Some(start_id.clone()));
                } else {
                    drag.set(None);
                    hover.set(None);
                }
            },
            ondragover: move |evt| {
                evt.prevent_default();
                hover.set(Some(over_id.clone()));
            },
            ondragend: move |_| {
                drag.set(None);
                hover.set(None);
                state.write().cancel_drag();
            },
            ondrop: move |_| {
                let captured = state
                    .read()
                    .drag_capture()
                    .map(|(_, revision)| revision);
                let order = state.read().order();
                let target = order.iter().position(|existing| existing == &drop_id);
                drag.set(None);
                hover.set(None);
                if let (Some(revision), Some(index)) = (captured, target) {
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.drag_to_captured(revision, index), Ok(true))
                    };
                    if changed {
                        emit(&drop_change, state);
                    }
                }
            },
            onkeydown: move |evt| {
                if let Some((cols_delta, rows_delta)) = key_resize(&evt.key(), evt.modifiers()) {
                    evt.prevent_default();
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.resize_by_captured(key_revision, &key_id, cols_delta, rows_delta), Ok(true))
                    };
                    if changed {
                        emit(&resize_change, state);
                    }
                    focus_selected(state, scope);
                } else if let Some(dir) = key_move(&evt.key(), evt.modifiers()) {
                    evt.prevent_default();
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.move_by_captured(key_revision, &key_id, dir), Ok(true))
                    };
                    if changed {
                        emit(&key_change, state);
                    }
                    focus_selected(state, scope);
                }
            },
            span { class: "workspace-grid-label", "{wid}" }
            if editable {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{label}",
                    disabled: position == 0 || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.move_by(&early_id, MoveDir::Earlier), Ok(true))
                        };
                        if changed {
                            emit(&earlier, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Earlier"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{later_label}",
                    disabled: position >= last || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.move_by(&late_id, MoveDir::Later), Ok(true))
                        };
                        if changed {
                            emit(&later, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Later"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{wider_label}",
                    disabled: shown_cols >= cols || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.resize_by(&wide_id, 1, 0), Ok(true))
                        };
                        if changed {
                            emit(&wider, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Wider"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{narrower_label}",
                    disabled: shown_cols <= 1 || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.resize_by(&narrow_id, -1, 0), Ok(true))
                        };
                        if changed {
                            emit(&narrower, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Narrower"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{taller_label}",
                    disabled: row_span >= MAX_SPAN || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.resize_by(&tall_id, 0, 1), Ok(true))
                        };
                        if changed {
                            emit(&taller, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Taller"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{shorter_label}",
                    disabled: row_span <= 1 || busy,
                    onclick: move |_| {
                        let changed = {
                            let mut editor = state.write();
                            matches!(editor.resize_by(&short_id, 0, -1), Ok(true))
                        };
                        if changed {
                            emit(&shorter, state);
                        }
                        focus_selected(state, scope);
                    },
                    "Shorter"
                }
            }
        }
    }
}

#[component]
pub fn WorkspaceEditor(
    widgets: Vec<Widget>,
    editable: bool,
    preview_width: u32,
    max_rows: u32,
    on_change: Option<EventHandler<Vec<Widget>>>,
) -> Element {
    let mut state =
        use_signal(|| EditorState::new(widgets.clone(), editable, preview_width, max_rows));
    let mut seen =
        use_signal(|| (widgets.clone(), editable, preview_width, max_rows));
    let mut drag = use_signal(|| None::<String>);
    let mut hover = use_signal(|| None::<String>);
    let scope = use_signal(next_scope);
    let scope_id = *scope.read();
    let props_changed = {
        let prev = seen.peek();
        prev.0 != widgets || prev.1 != editable || prev.2 != preview_width || prev.3 != max_rows
    };
    if props_changed {
        let prev = seen.peek().clone();
        let mut current = state.write();
        let mut synced = false;
        if prev.0 != widgets && current.widgets() != widgets.as_slice() {
            current.sync(widgets.clone());
            synced = true;
        }
        if prev.1 != editable {
            current.set_editable(editable);
        }
        let layout_seen = retry_layout_seen(&current, (prev.2, prev.3), synced);
        let ((seen_width, seen_rows), applied) =
            sync_layout(&mut *current, layout_seen, preview_width, max_rows);
        if applied {
            synced = true;
        }
        drop(current);
        seen.set((widgets.clone(), editable, seen_width, seen_rows));
        if synced || !editable {
            drag.set(None);
            hover.set(None);
        }
    }
    let snapshot = state.read();
    let logical = snapshot.order();
    let cols = snapshot.cols();
    let breakpoint = snapshot.breakpoint();
    let width = snapshot.width();
    let pending = snapshot.has_pending();
    let can_undo = snapshot.can_undo();
    let can_redo = snapshot.can_redo();
    let error = snapshot.error().cloned();
    let layout = snapshot.layout();
    let current = snapshot.widgets().to_vec();
    drop(snapshot);
    let undo_change = on_change.clone();
    let redo_change = on_change.clone();
    let accept_change = on_change.clone();
    let discard_change = on_change.clone();
    let root_history_change = on_change.clone();
    let root_escape_change = on_change.clone();
    match layout {
        Err(layout_error) => rsx! {
            div { class: "workspace-editor", role: "region", aria_label: "Layout editor",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Layout editor unavailable" }
                    p { class: "fx-error", "{layout_error}" }
                }
            }
        },
        Ok(layout) => {
            let tiles = tile_styles(&layout);
            rsx! {
            div { class: "workspace-editor", role: "region", aria_label: "Layout editor",
                onkeydown: move |evt| {
                    if evt.key() == Key::Named(NamedKey::Escape) {
                        let handled = escape_handled(&state.read());
                        if handled {
                            evt.prevent_default();
                            drag.set(None);
                            hover.set(None);
                            let (dragged, cancelled) = {
                                let mut editor = state.write();
                                let dragged = editor.cancel_drag();
                                let cancelled = editor.cancel_pending();
                                (dragged, cancelled)
                            };
                            if cancelled {
                                emit(&root_escape_change, state);
                            }
                            if dragged || cancelled {
                                focus_selected(state, scope_id);
                            }
                        }
                    } else if let Some(action) = key_history(&evt.key(), evt.modifiers()) {
                        let handled = history_handled(&state.read(), action);
                        if handled {
                            evt.prevent_default();
                            let changed = {
                                let mut editor = state.write();
                                match action {
                                    HistoryKey::Undo => editor.undo(),
                                    HistoryKey::Redo => editor.redo(),
                                }
                            };
                            if changed {
                                emit(&root_history_change, state);
                                focus_selected(state, scope_id);
                            }
                        }
                    }
                },
                div { class: "workspace-editor-bar",
                    span { class: "fx-muted", "Preview" }
                    for breakpoint_item in [
                        WorkspaceBreakpoint::Compact,
                        WorkspaceBreakpoint::Medium,
                        WorkspaceBreakpoint::Wide,
                    ] {
                        {
                            let pressed = if breakpoint_item == breakpoint {
                                "true"
                            } else {
                                "false"
                            };
                            let breakpoint_label = breakpoint_item.label();
                            let breakpoint_cols = breakpoint_item.cols();
                            let breakpoint_note =
                                format!("{breakpoint_label} ({breakpoint_cols} columns)");
                            rsx! {
                                button {
                                    key: "{breakpoint_label}",
                                    class: "fx-btn fx-btn-ghost",
                                    r#type: "button",
                                    aria_label: "{breakpoint_note}",
                                    aria_pressed: "{pressed}",
                                    onclick: move |_| {
                                        if matches!(state.write().set_breakpoint(breakpoint_item), Ok(true)) {
                                            drag.set(None);
                                            hover.set(None);
                                            focus_selected(state, scope_id);
                                        }
                                    },
                                    "{breakpoint_label}"
                                }
                            }
                        }
                    }
                    span { class: "fx-muted", "{width}px · {cols} columns" }
                    if editable {
                        span { class: "fx-muted", "Arrows move · Shift+arrows or + / - resize · Ctrl+Z undo · Ctrl+Y redo" }
                    }
                    if editable {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            disabled: !can_undo,
                            onclick: move |_| {
                                let changed = state.write().undo();
                                if changed {
                                    emit(&undo_change, state);
                                    focus_selected(state, scope_id);
                                }
                            },
                            "Undo"
                        }
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            disabled: !can_redo,
                            onclick: move |_| {
                                let changed = state.write().redo();
                                if changed {
                                    emit(&redo_change, state);
                                    focus_selected(state, scope_id);
                                }
                            },
                            "Redo"
                        }
                        if pending {
                            button {
                                class: "fx-btn fx-btn-ghost",
                                r#type: "button",
                                onclick: move |_| {
                                    let changed = state.write().accept();
                                    if changed {
                                        emit(&accept_change, state);
                                        focus_selected(state, scope_id);
                                    }
                                },
                                "Accept"
                            }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                r#type: "button",
                                onclick: move |_| {
                                    let changed = state.write().cancel_pending();
                                    if changed {
                                        emit(&discard_change, state);
                                        focus_selected(state, scope_id);
                                    }
                                },
                                "Discard"
                            }
                            span { class: "fx-muted", role: "status", "Preview pending" }
                        }
                    }
                }
                if let Some(message) = error.as_ref() {
                    p { class: "fx-error", role: "alert", "{message}" }
                }
                div {
                    class: "workspace-grid workspace-editor-grid",
                    style: format!(
                        "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;"
                    ),
                    for (wid, style) in &tiles {
                        {
                            tile(
                                wid.as_str(),
                                scope_id,
                                style.as_str(),
                                &logical,
                                state,
                                drag,
                                hover,
                                on_change.clone(),
                            )
                        }
                    }
                }
                if current.is_empty() {
                    p { class: "fx-muted", "Nothing to arrange" }
                }
            }
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(id: &str, order: u32) -> Widget {
        Widget::spanned(id, 1, 1, order)
    }

    fn abc() -> EditorState {
        EditorState::new(vec![w("a", 0), w("b", 1), w("c", 2)], true, 1600, 0)
    }

    fn ids(state: &EditorState) -> Vec<String> {
        state.order()
    }

    fn base_ids(state: &EditorState) -> Vec<String> {
        let mut sorted: Vec<&Widget> = state.base().iter().collect();
        sorted.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
        sorted.iter().map(|widget| widget.id.clone()).collect()
    }

    #[test]
    fn locked_editor_blocks_keyboard_and_drag() {
        let mut state = abc();
        assert!(state.select("a"));
        assert_eq!(state.selected(), Some("a"));
        state.set_editable(false);
        assert_eq!(state.selected(), None);
        assert!(!state.select("b"));
        assert_eq!(state.selected(), None);
        assert!(!state.select("c"));
        assert_eq!(state.selected(), None);
        assert!(!state.select("a"));
        assert_eq!(state.selected(), None);
        assert_eq!(
            state.move_by("b", MoveDir::Earlier),
            Err(EditorError::Locked)
        );
        assert_eq!(state.drag_to("b", 0), Err(EditorError::Locked));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
        state.set_editable(true);
        assert!(state.select("c"));
        assert_eq!(state.selected(), Some("c"));
    }

    #[test]
    fn keyboard_move_waits_for_owner_accept() {
        let mut state = abc();
        assert_eq!(state.move_by("c", MoveDir::Earlier), Ok(true));
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert!(state.has_pending());
        assert!(state.is_dirty());
        assert!(state.accept());
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(base_ids(&state), vec!["a", "c", "b"]);
        assert!(!state.accept());
    }

    #[test]
    fn keyboard_move_cancel_after_invalid_drop_restores_placement_and_focus_without_publishing() {
        let mut state = abc();
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(state.drag_to_captured(revision.wrapping_add(1), 2), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(state.select("b"));
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert!(state.has_pending());
        assert_eq!(state.selected(), Some("b"));
        assert!(state.select("a"));
        assert!(state.cancel_pending());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(state.error(), None);
        assert_eq!(state.selected(), Some("b"));
        assert!(!state.can_undo());
        assert!(!state.cancel_pending());
    }

    #[test]
    fn locked_cancel_pending_is_noop_until_reenabled() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert!(state.has_pending());
        assert_eq!(state.selected(), Some("b"));
        state.set_editable(false);
        assert_eq!(state.selected(), None);
        let revision = state.revision();
        assert!(!state.cancel_pending());
        assert_eq!(state.revision(), revision);
        assert!(state.has_pending());
        assert!(state.is_dirty());
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), None);
        assert!(!state.can_undo());
        state.set_editable(true);
        assert!(state.cancel_pending());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(state.selected(), Some("b"));
        assert!(!state.cancel_pending());
    }

    #[test]
    fn rejected_move_rolls_back_and_drops_its_history_entry() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Earlier), Ok(true));
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        let reason = GridError::Unknown("owner".to_owned());
        assert!(state.reject(reason.clone()));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert_eq!(state.error(), Some(&reason));
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
        assert!(!state.reject(reason));
        assert!(!state.rollback());
    }

    #[test]
    fn invalid_candidate_rolls_back_without_pending() {
        let mut state = EditorState::new(vec![w("a", 0), w("a", 1)], true, 1600, 0);
        assert_eq!(
            state.move_by("a", MoveDir::Later),
            Err(EditorError::Rejected(GridError::Duplicate("a".to_owned())))
        );
        assert_eq!(state.widgets().len(), 2);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(state.error(), Some(&GridError::Duplicate("a".to_owned())));
    }

    #[test]
    fn unknown_and_bounds_moves_change_nothing() {
        let mut state = abc();
        assert_eq!(
            state.move_by("missing", MoveDir::First),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        assert_eq!(
            state.drag_to("missing", 0),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        assert_eq!(state.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(state.move_by("c", MoveDir::Later), Ok(false));
        assert_eq!(state.drag_to("a", 0), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
    }

    #[test]
    fn boundary_keyboard_move_is_noop_and_preserves_pending() {
        let mut state = EditorState::new(
            vec![w("a", 10), w("b", 20), w("c", 30)],
            true,
            1600,
            0,
        );
        let persisted = state.widgets().to_vec();
        let revision = state.revision();
        assert_eq!(state.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(state.move_by("a", MoveDir::First), Ok(false));
        assert_eq!(state.move_by("c", MoveDir::Later), Ok(false));
        assert_eq!(state.move_by("c", MoveDir::Last), Ok(false));
        assert_eq!(state.widgets(), persisted.as_slice());
        assert_eq!(state.revision(), revision);
        assert_eq!(state.selected(), Some("c"));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        let pending_widgets = state.widgets().to_vec();
        assert!(state.has_pending());
        assert_eq!(state.move_by("b", MoveDir::Last), Err(EditorError::Pending));
        assert_eq!(state.move_by("a", MoveDir::First), Err(EditorError::Pending));
        assert_eq!(state.resize_by("a", -1, -1), Err(EditorError::Pending));
        assert_eq!(state.widgets(), pending_widgets.as_slice());
        assert!(state.has_pending());
        assert_eq!(state.selected(), Some("a"));
        assert!(state.accept());
        assert_eq!(state.base(), pending_widgets.as_slice());
        assert!(!state.is_dirty());
    }

    #[test]
    fn pending_blocks_further_moves_until_settled() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(
            state.move_by("a", MoveDir::Later),
            Err(EditorError::Pending)
        );
        assert_eq!(state.drag_to("a", 2), Err(EditorError::Pending));
        assert!(!state.redo());
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
    }

    #[test]
    fn drag_to_self_with_sparse_orders_is_noop() {
        let mut state = EditorState::new(
            vec![w("a", 10), w("b", 20), w("c", 30)],
            true,
            1600,
            0,
        );
        let persisted = state.widgets().to_vec();
        let revision = state.revision();
        assert_eq!(state.drag_to("a", 0), Ok(false));
        assert_eq!(state.drag_to("b", 1), Ok(false));
        assert_eq!(state.drag_to("c", 2), Ok(false));
        assert_eq!(state.drag_to("c", 99), Ok(false));
        assert_eq!(state.widgets(), persisted.as_slice());
        assert_eq!(state.revision(), revision);
        assert_eq!(state.selected(), Some("c"));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
        assert_eq!(state.drag_to("a", 2), Ok(true));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert!(state.has_pending());
    }

    #[test]
    fn drag_to_reorders_and_clamps_the_target_index() {
        let mut state = abc();
        assert_eq!(state.drag_to("a", 2), Ok(true));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert!(state.accept());
        assert_eq!(state.drag_to("a", 99), Ok(false));
        assert_eq!(state.drag_to("c", 0), Ok(true));
        assert_eq!(ids(&state), vec!["c", "b", "a"]);
        assert!(state.rollback());
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
    }

    #[test]
    fn undo_and_redo_walk_accepted_history() {
        let mut state = abc();
        assert!(!state.undo());
        assert!(!state.redo());
        assert_eq!(state.move_by("c", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert_eq!(state.move_by("c", MoveDir::Last), Ok(true));
        assert!(state.accept());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["c", "a", "b"]);
        assert!(state.redo());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(state.undo());
        assert_eq!(state.move_by("b", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert!(!state.can_redo());
        assert!(!state.redo());
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
    }

    #[test]
    fn preview_breakpoints_drive_columns_and_layout() {
        assert_eq!(
            breakpoint_for_width(WIDE_MIN_WIDTH),
            WorkspaceBreakpoint::Wide
        );
        assert_eq!(
            breakpoint_for_width(WIDE_MIN_WIDTH - 1),
            WorkspaceBreakpoint::Medium
        );
        assert_eq!(
            breakpoint_for_width(MEDIUM_MIN_WIDTH),
            WorkspaceBreakpoint::Medium
        );
        assert_eq!(
            breakpoint_for_width(MEDIUM_MIN_WIDTH - 1),
            WorkspaceBreakpoint::Compact
        );
        assert_eq!(breakpoint_for_width(0), WorkspaceBreakpoint::Compact);
        assert_eq!(WorkspaceBreakpoint::Wide.cols(), WIDE_COLS);
        assert_eq!(WorkspaceBreakpoint::Medium.cols(), MEDIUM_COLS);
        assert_eq!(WorkspaceBreakpoint::Compact.cols(), COMPACT_COLS);
        let mut state = abc();
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(state.layout().unwrap().cols, WIDE_COLS);
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Medium),
            Ok(true)
        );
        assert_eq!(state.width(), MEDIUM_MIN_WIDTH);
        assert_eq!(state.layout().unwrap().cols, MEDIUM_COLS);
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.cols(), COMPACT_COLS);
        assert_eq!(state.layout().unwrap().placed.len(), 3);
        assert_eq!(state.set_width(WIDE_MIN_WIDTH + 400), Ok(true));
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
    }

    #[test]
    fn sync_replaces_base_and_clears_editor_history() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert!(state.select("b"));
        assert!(!state.select("missing"));
        state.sync(vec![w("x", 0), w("y", 1)]);
        assert_eq!(ids(&state), vec!["x", "y"]);
        assert_eq!(base_ids(&state), vec!["x", "y"]);
        assert_eq!(state.selected(), None);
        assert!(!state.is_dirty());
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.can_redo());
    }

    #[test]
    fn revert_returns_to_the_owner_base() {
        let mut state = abc();
        assert_eq!(state.move_by("c", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert_eq!(state.move_by("a", MoveDir::Last), Ok(true));
        assert!(state.revert());
        assert_eq!(ids(&state), vec!["c", "a", "b"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
        assert!(!state.revert());
    }

    #[test]
    fn key_dir_maps_arrows_home_and_end() {
        assert_eq!(
            key_dir(&Key::Named(NamedKey::ArrowLeft)),
            Some(MoveDir::Earlier)
        );
        assert_eq!(
            key_dir(&Key::Named(NamedKey::ArrowUp)),
            Some(MoveDir::Earlier)
        );
        assert_eq!(
            key_dir(&Key::Named(NamedKey::ArrowRight)),
            Some(MoveDir::Later)
        );
        assert_eq!(
            key_dir(&Key::Named(NamedKey::ArrowDown)),
            Some(MoveDir::Later)
        );
        assert_eq!(key_dir(&Key::Named(NamedKey::Home)), Some(MoveDir::First));
        assert_eq!(key_dir(&Key::Named(NamedKey::End)), Some(MoveDir::Last));
        assert_eq!(key_dir(&Key::Named(NamedKey::Escape)), None);
    }

    #[test]
    fn history_is_capped_at_max_entries() {
        let mut state = EditorState::new(vec![w("a", 0), w("b", 1)], true, 1600, 0);
        for step in 0..(MAX_HISTORY as u32 + 5) {
            let dir = if step % 2 == 0 {
                MoveDir::Later
            } else {
                MoveDir::Earlier
            };
            assert_eq!(state.move_by("a", dir), Ok(true));
            assert!(state.accept());
        }
        let mut undos = 0usize;
        while state.undo() {
            undos += 1;
        }
        assert_eq!(undos, MAX_HISTORY);
    }

    fn placed_span(state: &EditorState, id: &str) -> Option<(u32, u32)> {
        let layout = state.layout().ok()?;
        layout
            .placed
            .iter()
            .find(|placed| placed.id == id)
            .map(|placed| (placed.col_span, placed.row_span))
    }

    fn base_span(state: &EditorState, id: &str) -> Option<(u32, u32)> {
        state
            .base()
            .iter()
            .find(|widget| widget.id == id)
            .map(|widget| (widget.col_span, widget.row_span))
    }

    #[test]
    fn resize_waits_for_owner_accept_and_previews_in_layout() {
        let mut state = abc();
        assert_eq!(state.resize("b", 2, 2), Ok(true));
        assert_eq!(state.span("b"), Some((2, 2)));
        assert_eq!(placed_span(&state, "b"), Some((2, 2)));
        assert_eq!(base_span(&state, "b"), Some((1, 1)));
        assert!(state.has_pending());
        assert!(state.is_dirty());
        assert!(state.accept());
        assert_eq!(base_span(&state, "b"), Some((2, 2)));
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(state.resize("b", 2, 2), Ok(false));
        assert!(!state.has_pending());
    }

    #[test]
    fn resize_preview_undoes_and_redoes_through_pending() {
        let mut state = abc();
        assert_eq!(state.resize("b", 3, 1), Ok(true));
        assert_eq!(placed_span(&state, "b"), Some((3, 1)));
        assert!(state.undo());
        assert_eq!(state.span("b"), Some((1, 1)));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.can_redo());
        assert_eq!(state.resize("b", 3, 1), Ok(true));
        assert!(state.accept());
        assert!(state.undo());
        assert_eq!(state.span("b"), Some((1, 1)));
        assert!(state.redo());
        assert_eq!(state.span("b"), Some((3, 1)));
        assert_eq!(state.resize("b", 2, 1), Ok(true));
        let reason = GridError::Unknown("owner".to_owned());
        assert!(state.reject(reason.clone()));
        assert_eq!(state.span("b"), Some((3, 1)));
        assert_eq!(state.error(), Some(&reason));
        assert!(!state.has_pending());
    }

    #[test]
    fn resize_rejects_invalid_spans_without_pending() {
        let mut state = abc();
        assert_eq!(
            state.resize("a", 0, 1),
            Err(EditorError::Rejected(GridError::ZeroSpan("a".to_owned())))
        );
        assert_eq!(
            state.resize("a", 1, 0),
            Err(EditorError::Rejected(GridError::ZeroSpan("a".to_owned())))
        );
        assert_eq!(
            state.resize("a", MAX_SPAN + 1, 1),
            Err(EditorError::Rejected(GridError::SpanTooLarge(
                "a".to_owned()
            )))
        );
        assert_eq!(state.span("a"), Some((1, 1)));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(
            state.error(),
            Some(&GridError::SpanTooLarge("a".to_owned()))
        );
    }

    #[test]
    fn resize_respects_locked_pending_and_unknown_guards() {
        let mut state = abc();
        state.set_editable(false);
        assert_eq!(state.resize("a", 2, 1), Err(EditorError::Locked));
        assert_eq!(state.resize_by("a", 1, 0), Err(EditorError::Locked));
        assert_eq!(state.span("a"), Some((1, 1)));
        state.set_editable(true);
        assert_eq!(
            state.resize("missing", 2, 1),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        assert_eq!(
            state.resize_by("missing", 1, 0),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        assert_eq!(state.span("missing"), None);
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(state.resize("a", 2, 1), Err(EditorError::Pending));
        assert_eq!(state.resize_by("a", 1, 0), Err(EditorError::Pending));
        assert!(state.rollback());
        assert_eq!(state.span("a"), Some((1, 1)));
    }

    #[test]
    fn resize_by_saturates_at_preview_bounds() {
        let mut state = abc();
        assert_eq!(state.resize_by("a", -1, -1), Ok(false));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", 1, 1), Ok(true));
        assert_eq!(state.span("a"), Some((2, 2)));
        assert!(state.accept());
        assert_eq!(state.resize_by("a", 99, 0), Ok(true));
        assert_eq!(state.span("a"), Some((WIDE_COLS, 2)));
        assert!(state.accept());
        assert_eq!(state.resize_by("a", 1, 0), Ok(false));
        let mut compact = EditorState::new(vec![w("a", 0)], true, 100, 0);
        assert_eq!(compact.resize_by("a", 9, 0), Ok(true));
        assert_eq!(compact.span("a"), Some((COMPACT_COLS, 1)));
        assert!(compact.accept());
        assert_eq!(compact.resize_by("a", 1, 0), Ok(false));
        assert_eq!(compact.resize_by("a", 0, 999), Ok(true));
        assert_eq!(compact.span("a"), Some((COMPACT_COLS, MAX_SPAN)));
        assert!(compact.accept());
        assert_eq!(compact.resize_by("a", 0, 1), Ok(false));
        assert!(!compact.has_pending());
    }

    #[test]
    fn resize_previews_at_wide_and_compact_breakpoints() {
        let mut state = abc();
        assert_eq!(state.resize("a", 6, 2), Ok(true));
        assert_eq!(placed_span(&state, "a"), Some((6, 2)));
        assert_eq!(base_span(&state, "a"), Some((1, 1)));
        assert!(state.accept());
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(placed_span(&state, "a"), Some((COMPACT_COLS, 2)));
        assert_eq!(state.set_breakpoint(WorkspaceBreakpoint::Wide), Ok(true));
        assert_eq!(placed_span(&state, "a"), Some((6, 2)));
    }

    #[test]
    fn resize_overflow_rejected_like_drag_and_stays_reachable() {
        use crate::workspace_grid::keyboard_order;
        let mut state = EditorState::new(vec![w("a", 0), w("b", 1)], true, 1600, 1);
        assert!(state.select("b"));
        assert_eq!(
            state.resize("a", 1, 2),
            Err(EditorError::Rejected(GridError::Overflow("a".to_owned())))
        );
        assert_eq!(state.span("a"), Some((1, 1)));
        assert_eq!(state.selected(), Some("a"));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        let layout = state.layout().unwrap();
        assert_eq!(layout.overflow, Vec::<String>::new());
        assert!(keyboard_order(&layout).contains(&"a".to_owned()));
    }

    #[test]
    fn synced_overflow_allows_incremental_shrink_recovery() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 2, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            1,
        );
        assert_eq!(state.layout().unwrap().overflow, vec!["a".to_owned()]);
        assert_eq!(
            state.resize("a", 0, 1),
            Err(EditorError::Rejected(GridError::ZeroSpan("a".to_owned())))
        );
        assert_eq!(state.span("a"), Some((6, 2)));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", 0, -1), Ok(true));
        assert_eq!(state.span("a"), Some((6, 1)));
        assert_eq!(state.selected(), Some("a"));
        assert!(state.has_pending());
        assert_eq!(state.layout().unwrap().overflow, vec!["c".to_owned()]);
        assert!(state.accept());
        assert_eq!(state.resize_by("c", -5, 0), Ok(true));
        assert_eq!(state.span("c"), Some((1, 1)));
        assert_eq!(state.layout().unwrap().overflow, vec!["c".to_owned()]);
        assert!(state.accept());
        assert_eq!(state.resize_by("b", -1, 0), Ok(true));
        assert_eq!(state.span("b"), Some((5, 1)));
        assert_eq!(state.layout().unwrap().overflow, Vec::<String>::new());
        assert!(state.rollback());
        assert_eq!(state.span("b"), Some((6, 1)));
        assert_eq!(state.layout().unwrap().overflow, vec!["c".to_owned()]);
    }

    #[test]
    fn key_resize_maps_shift_alt_arrows_and_plus_minus_only() {
        let shift = Modifiers::SHIFT;
        let alt = Modifiers::ALT;
        let both = Modifiers::CONTROL | Modifiers::SHIFT;
        assert_eq!(
            key_resize(&Key::Named(NamedKey::ArrowRight), shift),
            Some((1, 0))
        );
        assert_eq!(
            key_resize(&Key::Named(NamedKey::ArrowLeft), alt),
            Some((-1, 0))
        );
        assert_eq!(
            key_resize(&Key::Named(NamedKey::ArrowDown), shift),
            Some((0, 1))
        );
        assert_eq!(
            key_resize(&Key::Named(NamedKey::ArrowUp), shift),
            Some((0, -1))
        );
        assert_eq!(
            key_resize(&Key::Named(NamedKey::ArrowRight), Modifiers::empty()),
            None
        );
        assert_eq!(key_resize(&Key::Named(NamedKey::ArrowRight), both), None);
        assert_eq!(
            key_resize(&Key::Character("+".to_owned()), Modifiers::empty()),
            Some((1, 0))
        );
        assert_eq!(
            key_resize(&Key::Character("=".to_owned()), Modifiers::empty()),
            Some((1, 0))
        );
        assert_eq!(
            key_resize(&Key::Character("-".to_owned()), Modifiers::empty()),
            Some((-1, 0))
        );
        assert_eq!(
            key_resize(&Key::Character("_".to_owned()), Modifiers::empty()),
            Some((-1, 0))
        );
        assert_eq!(
            key_resize(&Key::Character("+".to_owned()), Modifiers::CONTROL),
            None
        );
        assert_eq!(key_resize(&Key::Named(NamedKey::Home), shift), None);
        assert_eq!(key_resize(&Key::Named(NamedKey::Escape), shift), None);
    }

    #[test]
    fn keyboard_move_ignores_ctrl_and_meta_shortcuts() {
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowLeft), Modifiers::empty()),
            Some(MoveDir::Earlier)
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowRight), Modifiers::CONTROL),
            None
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowDown), Modifiers::META),
            None
        );
        assert_eq!(
            key_move(
                &Key::Named(NamedKey::End),
                Modifiers::CONTROL | Modifiers::SHIFT
            ),
            None
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::Home), Modifiers::SHIFT),
            Some(MoveDir::First)
        );
    }

    #[test]
    fn widen_at_compact_bound_preserves_stored_span() {
        let mut state = abc();
        assert_eq!(state.resize("a", 6, 1), Ok(true));
        assert!(state.accept());
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.resize_by("a", 1, 0), Ok(false));
        assert_eq!(state.span("a"), Some((6, 1)));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", 0, 1), Ok(true));
        assert_eq!(state.span("a"), Some((6, 2)));
        assert!(state.rollback());
        assert_eq!(state.set_breakpoint(WorkspaceBreakpoint::Wide), Ok(true));
        assert_eq!(state.resize_by("a", 1, 0), Ok(true));
        assert_eq!(state.span("a"), Some((7, 1)));
    }

    #[test]
    fn undo_and_rollback_refuse_invalid_snapshots() {
        let mut state = EditorState::new(
            vec![Widget::spanned("a", 0, 1, 0), w("b", 1)],
            true,
            1600,
            0,
        );
        assert_eq!(state.resize("a", 2, 1), Ok(true));
        assert!(!state.rollback());
        assert!(state.has_pending());
        assert_eq!(state.span("a"), Some((2, 1)));
        assert_eq!(
            state.error(),
            Some(&GridError::ZeroSpan("a".to_owned()))
        );
        assert!(state.accept());
        assert!(!state.undo());
        assert_eq!(state.span("a"), Some((2, 1)));
        assert_eq!(
            state.error(),
            Some(&GridError::ZeroSpan("a".to_owned()))
        );
        assert!(!state.can_undo());
    }

    #[test]
    fn invalid_drag_and_resize_leave_persisted_layout_intact() {
        let mut state = abc();
        let persisted = state.base().to_vec();
        assert_eq!(
            state.resize("a", u32::MAX, 1),
            Err(EditorError::Rejected(GridError::SpanTooLarge("a".to_owned())))
        );
        assert_eq!(
            state.resize("a", 1, u32::MAX),
            Err(EditorError::Rejected(GridError::SpanTooLarge("a".to_owned())))
        );
        assert_eq!(
            state.resize("a", 0, u32::MAX),
            Err(EditorError::Rejected(GridError::ZeroSpan("a".to_owned())))
        );
        assert_eq!(state.base(), persisted.as_slice());
        assert_eq!(state.span("a"), Some((1, 1)));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
        assert_eq!(
            state.error(),
            Some(&GridError::ZeroSpan("a".to_owned()))
        );
        let mut duplicate = EditorState::new(
            vec![w("a", 0), w("a", 1), w("b", 2)],
            true,
            1600,
            0,
        );
        let persisted_duplicate = duplicate.base().to_vec();
        let widgets_before = duplicate.widgets().to_vec();
        assert_eq!(
            duplicate.drag_to("b", 0),
            Err(EditorError::Rejected(GridError::Duplicate("a".to_owned())))
        );
        assert_eq!(duplicate.base(), persisted_duplicate.as_slice());
        assert_eq!(duplicate.widgets(), widgets_before.as_slice());
        assert!(!duplicate.has_pending());
        assert!(!duplicate.can_undo());
    }

    #[test]
    fn extreme_drag_and_resize_coordinates_saturate_without_overflow() {
        let mut state = abc();
        assert_eq!(state.drag_to("a", usize::MAX), Ok(true));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert!(state.accept());
        assert_eq!(state.drag_to("a", usize::MAX), Ok(false));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", i32::MAX, i32::MAX), Ok(true));
        assert_eq!(state.span("a"), Some((WIDE_COLS, MAX_SPAN)));
        assert!(state.accept());
        assert_eq!(state.resize_by("a", i32::MAX, i32::MAX), Ok(false));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", i32::MIN, i32::MIN), Ok(true));
        assert_eq!(state.span("a"), Some((1, 1)));
        assert!(state.accept());
        assert_eq!(state.resize_by("a", i32::MIN, i32::MIN), Ok(false));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("b", i32::MIN, i32::MAX), Ok(true));
        assert_eq!(state.span("b"), Some((1, MAX_SPAN)));
        assert!(state.rollback());
        assert_eq!(state.span("b"), Some((1, 1)));
    }

    #[test]
    fn key_history_maps_ctrl_meta_z_y_and_shift_redo() {
        let ctrl = Modifiers::CONTROL;
        let meta = Modifiers::META;
        let ctrl_shift = Modifiers::CONTROL | Modifiers::SHIFT;
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), ctrl),
            Some(HistoryKey::Undo)
        );
        assert_eq!(
            key_history(&Key::Character("Z".to_owned()), ctrl_shift),
            Some(HistoryKey::Redo)
        );
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), meta),
            Some(HistoryKey::Undo)
        );
        assert_eq!(
            key_history(&Key::Character("y".to_owned()), ctrl),
            Some(HistoryKey::Redo)
        );
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), Modifiers::empty()),
            None
        );
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), Modifiers::SHIFT),
            None
        );
        assert_eq!(
            key_history(&Key::Character("x".to_owned()), ctrl),
            None
        );
        assert_eq!(
            key_history(&Key::Named(NamedKey::ArrowLeft), ctrl),
            None
        );
    }

    #[test]
    fn locked_editor_blocks_undo_and_redo_until_reenabled() {
        let mut state = abc();
        assert_eq!(state.move_by("c", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert!(state.undo());
        assert!(state.redo());
        state.set_editable(false);
        assert!(!state.can_undo());
        assert!(!state.can_redo());
        assert!(!state.undo());
        assert!(!state.redo());
        assert_eq!(ids(&state), vec!["c", "a", "b"]);
        state.set_editable(true);
        assert!(state.can_undo());
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(state.can_redo());
        assert!(state.redo());
        assert_eq!(ids(&state), vec!["c", "a", "b"]);
        assert_eq!(state.move_by("b", MoveDir::Earlier), Ok(true));
        assert_eq!(ids(&state), vec!["c", "b", "a"]);
        state.set_editable(false);
        assert!(!state.can_undo());
        assert!(!state.undo());
        assert!(state.has_pending());
        assert_eq!(ids(&state), vec!["c", "b", "a"]);
        state.set_editable(true);
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["c", "a", "b"]);
        assert!(!state.has_pending());
    }

    #[test]
    fn captured_drag_applies_at_captured_revision() {
        let mut state = abc();
        assert_eq!(
            state.begin_drag("missing"),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        state.set_editable(false);
        assert_eq!(state.begin_drag("a"), Err(EditorError::Locked));
        state.set_editable(true);
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(state.drag_capture(), Some(("a", revision)));
        assert_eq!(state.drag_to_captured(revision, 2), Ok(true));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert_eq!(state.drag_capture(), None);
        assert!(state.accept());
        assert_eq!(state.drag_to_captured(revision, 0), Ok(false));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
    }

    #[test]
    fn captured_drag_is_void_after_revision_changes() {
        let mut state = abc();
        let revision = state.begin_drag("a").unwrap();
        state.sync(vec![w("a", 0), w("b", 1), w("c", 2)]);
        assert_eq!(state.drag_to_captured(revision, 2), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(state.begin_drag("a"), Err(EditorError::Pending));
        assert_eq!(
            state.drag_to_captured(revision, 2),
            Err(EditorError::Pending)
        );
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert!(state.rollback());
        let revision = state.begin_drag("c").unwrap();
        assert!(!state.revert());
        assert_eq!(state.drag_to_captured(revision, 0), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
    }

    #[test]
    fn stale_keyboard_edit_does_not_overwrite_reloaded_placement() {
        let mut state = abc();
        let revision = state.revision();
        state.sync(vec![w("b", 0), w("c", 1), w("a", 2)]);
        let reloaded = state.widgets().to_vec();
        assert!(state.select("c"));
        assert_eq!(
            state.move_by_captured(revision, "a", MoveDir::First),
            Ok(false)
        );
        assert_eq!(state.resize_by_captured(revision, "a", 1, 1), Ok(false));
        assert_eq!(state.widgets(), reloaded.as_slice());
        assert_eq!(state.base(), reloaded.as_slice());
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert_eq!(state.selected(), Some("c"));
        assert_eq!(state.span("a"), Some((1, 1)));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(
            state.move_by_captured(state.revision(), "a", MoveDir::Earlier),
            Ok(true)
        );
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        assert!(state.accept());
        assert_eq!(
            state.resize_by_captured(state.revision(), "a", 1, 0),
            Ok(true)
        );
        assert_eq!(state.span("a"), Some((2, 1)));
        assert!(state.rollback());
        assert_eq!(state.span("a"), Some((1, 1)));
    }

    #[test]
    fn escape_and_lock_cancel_captured_drag() {
        let mut state = abc();
        let revision = state.begin_drag("c").unwrap();
        assert!(state.cancel_drag());
        assert!(!state.cancel_drag());
        assert_eq!(state.drag_to_captured(revision, 0), Ok(false));
        let revision = state.begin_drag("c").unwrap();
        state.set_editable(false);
        state.set_editable(true);
        assert_eq!(state.drag_capture(), None);
        assert_eq!(state.drag_to_captured(revision, 0), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
    }

    #[test]
    fn keyboard_cancel_and_permission_loss_invalidate_obsolete_drag_revision() {
        let mut state = abc();
        let revision = state.begin_drag("a").unwrap();
        assert!(escape_handled(&state));
        assert!(state.cancel_drag());
        assert!(!state.cancel_pending());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        let current = state.begin_drag("b").unwrap();
        assert_ne!(current, revision);
        assert_eq!(state.drag_to_captured(revision, 2), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert_eq!(state.drag_capture(), Some(("b", current)));
        assert!(state.cancel_drag());
        assert_eq!(state.drag_to_captured(current, 2), Ok(false));
        let revision = state.begin_drag("a").unwrap();
        state.set_editable(false);
        assert_eq!(
            state.drag_to_captured(revision, 2),
            Err(EditorError::Locked)
        );
        state.set_editable(true);
        let current = state.begin_drag("c").unwrap();
        assert_ne!(current, revision);
        assert_eq!(state.drag_to_captured(revision, 0), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(state.drag_capture(), Some(("c", current)));
        assert!(state.cancel_drag());
        assert_eq!(state.drag_to_captured(current, 0), Ok(false));
        let revision = state.begin_drag("a").unwrap();
        let current = state.begin_drag("b").unwrap();
        assert_ne!(current, revision);
        assert_eq!(state.drag_to_captured(revision, 2), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert_eq!(state.drag_capture(), Some(("b", current)));
        assert!(state.cancel_drag());
    }

    #[test]
    fn set_width_rejects_overflow_atomically_and_keeps_last_valid_width() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
            ],
            true,
            1600,
            1,
        );
        let before = state.widgets().to_vec();
        assert_eq!(
            state.set_width(100),
            Err(EditorError::Rejected(GridError::Overflow(
                "b".to_owned()
            )))
        );
        assert_eq!(state.width(), 1600);
        assert_eq!(state.cols(), WIDE_COLS);
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("b".to_owned()))
        );
        assert_eq!(state.widgets(), before.as_slice());
        assert_eq!(state.span("a"), Some((6, 1)));
        assert!(!state.has_pending());
        assert_eq!(
            state.layout().unwrap().overflow,
            Vec::<String>::new()
        );
        assert_eq!(state.set_width(1300), Ok(true));
        assert_eq!(state.width(), 1300);
        assert_eq!(state.error(), None);
        assert_eq!(state.set_width(1300), Ok(false));
        assert_eq!(state.move_by("b", MoveDir::Earlier), Ok(true));
        assert!(state.rollback());
        let mut duplicate = EditorState::new(vec![w("a", 0), w("a", 1)], true, 1600, 0);
        assert_eq!(
            duplicate.set_width(100),
            Err(EditorError::Rejected(GridError::Duplicate(
                "a".to_owned()
            )))
        );
        assert_eq!(duplicate.width(), 1600);
        assert_eq!(
            duplicate.error(),
            Some(&GridError::Duplicate("a".to_owned()))
        );
    }

    #[test]
    fn set_breakpoint_rejects_overflow_atomically_and_keeps_last_breakpoint() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
            ],
            true,
            1600,
            1,
        );
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Err(EditorError::Rejected(GridError::Overflow(
                "b".to_owned()
            )))
        );
        assert_eq!(state.width(), 1600);
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("b".to_owned()))
        );
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Medium),
            Err(EditorError::Rejected(GridError::Overflow(
                "b".to_owned()
            )))
        );
        assert_eq!(state.width(), 1600);
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Wide),
            Ok(true)
        );
        assert_eq!(state.width(), WIDE_MIN_WIDTH);
        assert_eq!(state.error(), None);
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Wide),
            Ok(false)
        );
        let mut narrow =
            EditorState::new(vec![Widget::spanned("a", 6, 1, 0)], true, 1600, 1);
        assert_eq!(
            narrow.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(narrow.width(), MEDIUM_MIN_WIDTH - 1);
        assert_eq!(placed_span(&narrow, "a"), Some((COMPACT_COLS, 1)));
        assert_eq!(narrow.span("a"), Some((6, 1)));
    }

    #[test]
    fn set_max_rows_validates_shrink_and_voids_captured_drag() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            2,
        );
        let persisted = state.base().to_vec();
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(
            state.set_max_rows(1),
            Err(EditorError::Rejected(GridError::Overflow(
                "c".to_owned()
            )))
        );
        assert_eq!(state.max_rows(), 2);
        assert_eq!(state.base(), persisted.as_slice());
        assert_eq!(state.widgets(), persisted.as_slice());
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("c".to_owned()))
        );
        assert_eq!(state.layout().unwrap().rows, 2);
        assert_eq!(
            state.set_max_rows(u32::MAX),
            Err(EditorError::Rejected(GridError::TooManyRows))
        );
        assert_eq!(state.max_rows(), 2);
        assert_eq!(state.drag_capture(), Some(("a", revision)));
        assert_eq!(state.set_max_rows(3), Ok(true));
        assert_eq!(state.max_rows(), 3);
        assert_eq!(state.error(), None);
        assert_eq!(state.drag_capture(), None);
        assert_eq!(state.drag_to_captured(revision, 1), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert_eq!(state.set_max_rows(3), Ok(false));
        assert_eq!(state.set_max_rows(2), Ok(true));
        assert_eq!(state.max_rows(), 2);
        assert_eq!(state.base(), persisted.as_slice());
    }

    #[test]
    fn set_layout_grows_width_and_rows_atomically_and_voids_drag() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            2,
        );
        let persisted = state.base().to_vec();
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(state.set_layout(100, 3), Ok(true));
        assert_eq!(state.width(), 100);
        assert_eq!(state.max_rows(), 3);
        assert_eq!(state.revision(), revision + 1);
        assert_eq!(state.error(), None);
        assert_eq!(state.drag_capture(), None);
        assert_eq!(state.drag_to_captured(revision, 1), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.base(), persisted.as_slice());
        assert_eq!(state.widgets(), persisted.as_slice());
        assert!(!state.has_pending());
        assert_eq!(placed_span(&state, "a"), Some((COMPACT_COLS, 1)));
        assert_eq!(state.layout().unwrap().rows, 3);
        assert_eq!(state.set_layout(100, 3), Ok(false));
    }

    #[test]
    fn set_layout_rejects_shrink_atomically_and_keeps_drag() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            2,
        );
        let persisted = state.base().to_vec();
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(
            state.set_layout(100, 1),
            Err(EditorError::Rejected(GridError::Overflow(
                "b".to_owned()
            )))
        );
        assert_eq!(state.width(), 1600);
        assert_eq!(state.max_rows(), 2);
        assert_eq!(state.revision(), revision);
        assert_eq!(state.drag_capture(), Some(("a", revision)));
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("b".to_owned()))
        );
        assert_eq!(state.cols(), WIDE_COLS);
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(state.base(), persisted.as_slice());
        assert_eq!(state.widgets(), persisted.as_slice());
        assert!(!state.has_pending());
        assert_eq!(state.set_layout(100, 3), Ok(true));
        assert_eq!(state.width(), 100);
        assert_eq!(state.max_rows(), 3);
        assert_eq!(state.drag_capture(), None);
    }

    #[test]
    fn sync_layout_records_attempted_layout_on_reject() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
            ],
            true,
            1600,
            1,
        );
        assert!(state.select("a"));
        let revision = state.begin_drag("a").unwrap();
        let (seen, applied) = sync_layout(&mut state, (1600, 1), 100, 1);
        assert_eq!(seen, (100, 1));
        assert!(!applied);
        assert_eq!(state.width(), 1600);
        assert_eq!(state.max_rows(), 1);
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("b".to_owned()))
        );
        assert_eq!(state.drag_capture(), Some(("a", revision)));
        assert_eq!(state.selected(), Some("a"));
        let (seen, applied) = sync_layout(&mut state, seen, 100, 1);
        assert_eq!(seen, (100, 1));
        assert!(!applied);
        assert_eq!(state.width(), 1600);
        assert_eq!(state.revision(), revision);
        let (seen, applied) = sync_layout(&mut state, seen, 1300, 2);
        assert_eq!(seen, (1300, 2));
        assert!(applied);
        assert_eq!(state.width(), 1300);
        assert_eq!(state.max_rows(), 2);
        assert_eq!(state.error(), None);
        assert_eq!(state.drag_capture(), None);
        assert_eq!(state.selected(), Some("a"));
        let revision = state.revision();
        let (seen, applied) = sync_layout(&mut state, seen, 1300, 2);
        assert_eq!(seen, (1300, 2));
        assert!(!applied);
        assert_eq!(state.revision(), revision);
    }

    #[test]
    fn sync_layout_retries_rejected_layout_after_widget_sync() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 1, 0),
                Widget::spanned("b", 6, 1, 1),
            ],
            true,
            1600,
            1,
        );
        let (seen, applied) = sync_layout(&mut state, (1600, 1), 100, 1);
        assert_eq!(seen, (100, 1));
        assert!(!applied);
        assert_eq!(state.width(), 1600);
        state.sync(vec![Widget::spanned("a", 6, 1, 0)]);
        assert_eq!(state.width(), 1600);
        assert_eq!(ids(&state), vec!["a"]);
        assert_eq!(retry_layout_seen(&state, seen, false), seen);
        let layout_seen = retry_layout_seen(&state, seen, true);
        let (seen, applied) = sync_layout(&mut state, layout_seen, 100, 1);
        assert_eq!(seen, (100, 1));
        assert!(applied);
        assert_eq!(state.width(), 100);
        assert_eq!(state.max_rows(), 1);
        assert_eq!(state.error(), None);
        assert_eq!(ids(&state), vec!["a"]);
        let revision = state.revision();
        let (seen, applied) = sync_layout(&mut state, seen, 100, 1);
        assert_eq!(seen, (100, 1));
        assert!(!applied);
        assert_eq!(state.revision(), revision);
    }

    #[test]
    fn widget_sync_preserves_local_breakpoint() {
        let mut state = EditorState::new(vec![w("a", 0), w("b", 1)], true, 1600, 0);
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.width(), WorkspaceBreakpoint::Compact.width());
        assert!(state.resize("a", 0, 1).is_err());
        assert!(state.error().is_some());
        state.sync(vec![w("a", 0), w("b", 1), w("c", 2)]);
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        let layout_seen = retry_layout_seen(&state, (1600, 0), true);
        assert_eq!(layout_seen, (1600, 0));
        let (seen, applied) = sync_layout(&mut state, layout_seen, 1600, 0);
        assert_eq!(seen, (1600, 0));
        assert!(!applied);
        assert_eq!(state.width(), WorkspaceBreakpoint::Compact.width());
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Compact);
        assert_eq!(state.error(), None);
    }

    #[test]
    fn key_move_ignores_alt() {
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowLeft), Modifiers::ALT),
            None
        );
        assert_eq!(key_move(&Key::Named(NamedKey::Home), Modifiers::ALT), None);
        assert_eq!(
            key_move(
                &Key::Named(NamedKey::End),
                Modifiers::ALT | Modifiers::SHIFT
            ),
            None
        );
        assert_eq!(
            key_move(&Key::Named(NamedKey::ArrowRight), Modifiers::empty()),
            Some(MoveDir::Later)
        );
    }

    #[test]
    fn keyboard_and_drag_parity_across_breakpoints() {
        let mut kb = abc();
        let mut drag = abc();
        assert_eq!(kb.move_by("c", MoveDir::Earlier), Ok(true));
        assert_eq!(drag.drag_to("c", 1), Ok(true));
        assert_eq!(kb.widgets(), drag.widgets());
        assert_eq!(kb.selected(), Some("c"));
        assert_eq!(drag.selected(), Some("c"));
        assert!(kb.has_pending());
        assert!(drag.has_pending());
        assert!(kb.rollback());
        assert!(drag.rollback());
        assert_eq!(ids(&kb), vec!["a", "b", "c"]);
        assert_eq!(kb.resize("a", 6, 1), Ok(true));
        assert_eq!(kb.selected(), Some("a"));
        assert!(kb.accept());
        assert_eq!(
            kb.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(placed_span(&kb, "a"), Some((COMPACT_COLS, 1)));
        assert_eq!(kb.resize_by("a", 1, 0), Ok(false));
        assert_eq!(kb.span("a"), Some((6, 1)));
        assert_eq!(kb.selected(), Some("a"));
        assert!(!kb.has_pending());
        let revision = kb.revision();
        assert_eq!(
            kb.resize("a", 0, 1),
            Err(EditorError::Rejected(GridError::ZeroSpan("a".to_owned())))
        );
        assert_eq!(kb.revision(), revision);
        assert_eq!(kb.selected(), Some("a"));
        assert_eq!(kb.span("a"), Some((6, 1)));
        assert_eq!(kb.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(kb.revision(), revision);
        assert_eq!(kb.selected(), Some("a"));
        assert_eq!(kb.move_by("b", MoveDir::Earlier), Ok(true));
        assert_eq!(kb.selected(), Some("b"));
        assert_eq!(ids(&kb), vec!["b", "a", "c"]);
        assert!(kb.rollback());
        assert_eq!(kb.selected(), Some("b"));
        assert_eq!(ids(&kb), vec!["a", "b", "c"]);
    }

    #[test]
    fn keyboard_and_pointer_drop_share_checks_after_viewport_change() {
        let mut state = abc();
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.drag_capture(), None);
        assert_eq!(state.drag_to_captured(revision, 2), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert_eq!(state.move_by("a", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        assert!(state.rollback());
        assert_eq!(state.drag_to("a", 2), Ok(true));
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert!(state.rollback());
        assert_eq!(state.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(state.drag_to("a", 0), Ok(false));
        assert!(!state.has_pending());
        state.set_editable(false);
        assert_eq!(
            state.move_by("b", MoveDir::Later),
            Err(EditorError::Locked)
        );
        assert_eq!(state.drag_to("b", 2), Err(EditorError::Locked));
        assert_eq!(
            state.drag_to_captured(revision, 2),
            Err(EditorError::Locked)
        );
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        state.set_editable(true);
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(
            state.move_by("a", MoveDir::Later),
            Err(EditorError::Pending)
        );
        assert_eq!(state.drag_to("a", 0), Err(EditorError::Pending));
        assert_eq!(
            state.drag_to_captured(revision, 0),
            Err(EditorError::Pending)
        );
        assert!(state.rollback());
        let current = state.begin_drag("b").unwrap();
        assert_eq!(
            state.drag_to_captured(current.wrapping_add(1), 0),
            Ok(false)
        );
        assert_eq!(state.drag_capture(), Some(("b", current)));
        assert_eq!(state.drag_to_captured(current, 0), Ok(true));
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        assert!(state.rollback());
        let mut duplicate =
            EditorState::new(vec![w("a", 0), w("a", 1), w("b", 2)], true, 1600, 0);
        assert_eq!(duplicate.set_width(1300), Ok(true));
        assert_eq!(
            duplicate.move_by("b", MoveDir::Earlier),
            Err(EditorError::Rejected(GridError::Duplicate(
                "a".to_owned()
            )))
        );
        assert_eq!(
            duplicate.drag_to("b", 0),
            Err(EditorError::Rejected(GridError::Duplicate(
                "a".to_owned()
            )))
        );
        assert!(!duplicate.has_pending());
    }

    #[test]
    fn reorder_rejects_overflow_for_keyboard_and_drag() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 2, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            2,
        );
        assert!(state.layout().unwrap().overflow.is_empty());
        let overflow = GridError::Overflow("a".to_owned());
        assert_eq!(
            state.move_by("a", MoveDir::Last),
            Err(EditorError::Rejected(overflow.clone()))
        );
        assert_eq!(
            state.drag_to("a", 2),
            Err(EditorError::Rejected(overflow.clone()))
        );
        let revision = state.begin_drag("a").unwrap();
        assert_eq!(
            state.drag_to_captured(revision, 2),
            Err(EditorError::Rejected(overflow.clone()))
        );
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.error(), Some(&overflow));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(state.move_by("a", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        assert!(state.rollback());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
    }

    #[test]
    fn keyboard_resize_and_move_reject_overflow_and_retain_attempted_focus() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 2, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            2,
        );
        assert!(state.layout().unwrap().overflow.is_empty());
        assert!(state.select("c"));
        assert_eq!(
            state.resize_by("b", 0, 1),
            Err(EditorError::Rejected(GridError::Overflow(
                "c".to_owned()
            )))
        );
        assert_eq!(state.span("b"), Some((6, 1)));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), Some("b"));
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(
            state.move_by("a", MoveDir::Last),
            Err(EditorError::Rejected(GridError::Overflow(
                "a".to_owned()
            )))
        );
        assert_eq!(state.selected(), Some("a"));
        assert_eq!(
            state.drag_to("a", 2),
            Err(EditorError::Rejected(GridError::Overflow(
                "a".to_owned()
            )))
        );
        assert_eq!(state.selected(), Some("a"));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        let mut bounds = abc();
        assert!(bounds.select("c"));
        assert_eq!(bounds.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(bounds.selected(), Some("a"));
        assert_eq!(bounds.resize_by("a", -1, -1), Ok(false));
        assert_eq!(bounds.selected(), Some("a"));
        assert!(!bounds.has_pending());
        assert_eq!(bounds.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(bounds.move_by("a", MoveDir::Later), Err(EditorError::Pending));
        assert_eq!(bounds.selected(), Some("a"));
        assert!(bounds.rollback());
        bounds.set_editable(false);
        assert_eq!(bounds.selected(), None);
        assert_eq!(bounds.move_by("a", MoveDir::Later), Err(EditorError::Locked));
        assert_eq!(bounds.resize_by("a", 1, 0), Err(EditorError::Locked));
        assert_eq!(bounds.selected(), None);
    }

    #[test]
    fn keyboard_undo_redo_and_escape_track_drag_selection() {
        let ctrl = Modifiers::CONTROL;
        let mut state = abc();
        assert_eq!(state.drag_to("a", 2), Ok(true));
        assert_eq!(state.selected(), Some("a"));
        assert!(state.cancel_pending());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), Some("a"));
        assert!(!state.has_pending());
        assert_eq!(state.drag_to("a", 2), Ok(true));
        assert!(state.accept());
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), ctrl),
            Some(HistoryKey::Undo)
        );
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), Some("a"));
        assert!(state.can_redo());
        assert_eq!(
            key_history(&Key::Character("Z".to_owned()), ctrl | Modifiers::SHIFT),
            Some(HistoryKey::Redo)
        );
        assert!(state.redo());
        assert_eq!(ids(&state), vec!["b", "c", "a"]);
        assert_eq!(state.selected(), Some("a"));
    }

    #[test]
    fn tile_dom_ids_scoped_per_instance() {
        assert_eq!(dom_id(1, "a"), "workspace-editor-1-tile-a");
        assert_eq!(dom_id(2, "a"), "workspace-editor-2-tile-a");
        assert_ne!(dom_id(1, "a"), dom_id(2, "a"));
        assert_eq!(dom_id(7, "a"), dom_id(7, "a"));
        let duplicate = EditorState::new(vec![w("a", 0), w("a", 1)], true, 1600, 0);
        assert_eq!(
            duplicate.layout().err(),
            Some(GridError::Duplicate("a".to_owned()))
        );
    }

    #[test]
    fn root_keys_scoped_to_editor_state() {
        let mut state = abc();
        let revision = state.revision();
        assert!(!escape_handled(&state));
        assert!(!history_handled(&state, HistoryKey::Undo));
        assert!(!history_handled(&state, HistoryKey::Redo));
        assert_eq!(state.revision(), revision);
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert!(escape_handled(&state));
        assert!(history_handled(&state, HistoryKey::Undo));
        assert!(!history_handled(&state, HistoryKey::Redo));
        assert!(state.rollback());
        assert!(!escape_handled(&state));
        assert!(state.begin_drag("a").is_ok());
        assert!(escape_handled(&state));
        assert!(state.cancel_drag());
        assert!(!escape_handled(&state));
        assert_eq!(state.move_by("c", MoveDir::First), Ok(true));
        assert!(state.accept());
        assert!(state.undo());
        assert!(!history_handled(&state, HistoryKey::Undo));
        assert!(history_handled(&state, HistoryKey::Redo));
        state.set_editable(false);
        assert!(!escape_handled(&state));
        assert!(!history_handled(&state, HistoryKey::Undo));
        assert!(!history_handled(&state, HistoryKey::Redo));
        state.set_editable(true);
        assert!(history_handled(&state, HistoryKey::Redo));
        assert_eq!(state.move_by("b", MoveDir::Earlier), Ok(true));
        state.set_editable(false);
        assert!(!escape_handled(&state));
        assert!(!history_handled(&state, HistoryKey::Undo));
        state.set_editable(true);
        assert!(escape_handled(&state));
        assert!(state.rollback());
        assert_eq!(
            key_history(
                &Key::Character("z".to_owned()),
                Modifiers::CONTROL | Modifiers::ALT
            ),
            None
        );
        assert_eq!(
            key_history(
                &Key::Character("y".to_owned()),
                Modifiers::META | Modifiers::ALT
            ),
            None
        );
        assert_eq!(
            key_history(&Key::Character("z".to_owned()), Modifiers::META),
            Some(HistoryKey::Undo)
        );
        assert_eq!(
            key_history(
                &Key::Character("Z".to_owned()),
                Modifiers::META | Modifiers::SHIFT
            ),
            Some(HistoryKey::Redo)
        );
    }

    #[test]
    fn locked_settlement_paths_stay_frozen_until_reenabled() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        state.set_editable(false);
        let revision = state.revision();
        assert!(!state.accept());
        assert!(!state.rollback());
        assert!(!state.reject(GridError::Unknown("owner".to_owned())));
        assert!(!state.revert());
        assert_eq!(state.revision(), revision);
        assert!(state.has_pending());
        assert!(state.is_dirty());
        assert_eq!(ids(&state), vec!["a", "c", "b"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.error(), None);
        state.set_editable(true);
        assert!(state.revert());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert!(state.accept());
        assert_eq!(base_ids(&state), vec!["a", "c", "b"]);
        assert!(!state.is_dirty());
    }

    #[test]
    fn keyboard_cancel_restores_order_and_focus_across_breakpoints() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(state.selected(), Some("b"));
        assert!(state.select("a"));
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.cols(), COMPACT_COLS);
        assert_eq!(state.selected(), Some("a"));
        assert!(state.has_pending());
        assert!(state.cancel_pending());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(base_ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), Some("b"));
        assert!(!state.has_pending());
        assert!(!state.is_dirty());
        assert_eq!(state.move_by("a", MoveDir::Later), Ok(true));
        assert_eq!(ids(&state), vec!["b", "a", "c"]);
        assert!(state.rollback());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), Some("a"));
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Medium),
            Ok(true)
        );
        assert_eq!(state.cols(), MEDIUM_COLS);
        assert_eq!(state.selected(), Some("a"));
        state.set_editable(false);
        assert_eq!(state.move_by("a", MoveDir::Later), Err(EditorError::Locked));
        assert_eq!(state.drag_to("a", 2), Err(EditorError::Locked));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert_eq!(state.selected(), None);
    }

    #[test]
    fn breakpoint_switch_during_pending_validates_restore_target_at_compact() {
        let mut state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 2, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            3,
        );
        assert_eq!(state.layout().unwrap().overflow, Vec::<String>::new());
        assert_eq!(state.resize_by("a", 0, -1), Ok(true));
        assert!(state.has_pending());
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Err(EditorError::Rejected(GridError::Overflow(
                "c".to_owned()
            )))
        );
        assert_eq!(state.width(), 1600);
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(state.span("a"), Some((6, 1)));
        assert!(state.has_pending());
        assert_eq!(
            state.error(),
            Some(&GridError::Overflow("c".to_owned()))
        );
        assert!(state.rollback());
        assert_eq!(state.span("a"), Some((6, 2)));
        assert!(!state.has_pending());
        assert_eq!(state.resize_by("a", 0, -1), Ok(true));
        assert!(state.accept());
        assert_eq!(
            state.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert_eq!(state.cols(), COMPACT_COLS);
        assert_eq!(state.layout().unwrap().overflow, Vec::<String>::new());
        assert_eq!(placed_span(&state, "a"), Some((COMPACT_COLS, 1)));
        let mut drag = abc();
        assert_eq!(drag.drag_to("a", 2), Ok(true));
        assert!(drag.has_pending());
        assert_eq!(
            drag.set_breakpoint(WorkspaceBreakpoint::Compact),
            Ok(true)
        );
        assert!(drag.has_pending());
        assert!(drag.rollback());
        assert_eq!(ids(&drag), vec!["a", "b", "c"]);
        assert_eq!(drag.cols(), COMPACT_COLS);
        assert_eq!(drag.drag_to("c", 0), Ok(true));
        assert_eq!(ids(&drag), vec!["c", "a", "b"]);
        assert!(drag.rollback());
        assert_eq!(ids(&drag), vec!["a", "b", "c"]);
    }

    #[test]
    fn tile_styles_follow_keyboard_order_with_overflow_below_placed() {
        let state = EditorState::new(
            vec![
                Widget::spanned("a", 6, 2, 0),
                Widget::spanned("b", 6, 1, 1),
                Widget::spanned("c", 6, 1, 2),
            ],
            true,
            1600,
            1,
        );
        let layout = state.layout().unwrap();
        assert_eq!(layout.overflow, vec!["a".to_owned()]);
        let tiles = tile_styles(&layout);
        assert_eq!(
            tiles.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            keyboard_order(&layout)
        );
        assert_eq!(
            tiles.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            vec!["a".to_owned(), "b".to_owned(), "c".to_owned()]
        );
        assert_eq!(tiles[0].1, "grid-column:1 / -1;grid-row:2;");
        assert_eq!(tiles[1].1, "grid-column:1 / span 6;grid-row:1 / span 1;");
        assert_eq!(tiles[2].1, "grid-column:7 / span 6;grid-row:1 / span 1;");
        assert_eq!(layout.rows, 1);
    }
}
