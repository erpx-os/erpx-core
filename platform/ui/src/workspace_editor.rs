use dioxus::prelude::*;
use std::fmt;

use crate::workspace_grid::{
    COMPACT_COLS, GridError, Layout, MEDIUM_COLS, MEDIUM_MIN_WIDTH, MoveDir, WIDE_COLS,
    WIDE_MIN_WIDTH, Widget, columns_for_width, compact_layout, move_widget,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorState {
    base: Vec<Widget>,
    widgets: Vec<Widget>,
    undo: Vec<Vec<Widget>>,
    redo: Vec<Vec<Widget>>,
    pending: Option<Vec<Widget>>,
    editable: bool,
    width: u32,
    max_rows: u32,
    selected: Option<String>,
    error: Option<GridError>,
}

impl EditorState {
    pub fn new(widgets: Vec<Widget>, editable: bool, width: u32, max_rows: u32) -> Self {
        Self {
            base: widgets.clone(),
            widgets,
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            editable,
            width,
            max_rows,
            selected: None,
            error: None,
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

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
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
        self.pending.is_some() || !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.pending.is_none() && !self.redo.is_empty()
    }

    pub fn set_editable(&mut self, editable: bool) {
        self.editable = editable;
        if !editable {
            self.selected = None;
        }
    }

    pub fn set_width(&mut self, width: u32) {
        self.width = width;
    }

    pub fn set_breakpoint(&mut self, breakpoint: WorkspaceBreakpoint) {
        self.width = breakpoint.width();
    }

    pub fn select(&mut self, id: &str) -> bool {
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
        self.error = None;
        if let Some(id) = self.selected.clone() {
            if !self.widgets.iter().any(|widget| widget.id == id) {
                self.selected = None;
            }
        }
    }

    pub fn move_by(&mut self, id: &str, dir: MoveDir) -> Result<bool, EditorError> {
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let mut candidate = self.widgets.clone();
        if let Err(error) = move_widget(&mut candidate, id, dir) {
            self.error = Some(error.clone());
            return Err(EditorError::Rejected(error));
        }
        self.apply(candidate)
    }

    pub fn drag_to(&mut self, id: &str, index: usize) -> Result<bool, EditorError> {
        if let Err(error) = self.guard(id) {
            return Err(error);
        }
        let ids = self.order();
        let from = ids.iter().position(|existing| existing == id).unwrap_or(0);
        let to = index.min(ids.len().saturating_sub(1));
        let mut candidate = self.widgets.clone();
        let mut next: Vec<String> = ids.clone();
        let moved = next.remove(from);
        next.insert(to, moved);
        set_orders(&mut candidate, &next);
        self.apply(candidate)
    }

    pub fn accept(&mut self) -> bool {
        if self.pending.take().is_some() {
            self.base = self.widgets.clone();
            self.error = None;
            true
        } else {
            false
        }
    }

    pub fn reject(&mut self, reason: GridError) -> bool {
        if self.pending.is_none() {
            return false;
        }
        self.error = Some(reason);
        self.rollback()
    }

    pub fn rollback(&mut self) -> bool {
        let Some(before) = self.pending.take() else {
            return false;
        };
        self.widgets = before;
        self.undo.pop();
        true
    }

    pub fn undo(&mut self) -> bool {
        if self.pending.is_some() {
            return self.rollback();
        }
        let Some(prev) = self.undo.pop() else {
            return false;
        };
        self.redo.push(self.widgets.clone());
        self.widgets = prev;
        self.error = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.push_undo(self.widgets.clone());
        self.widgets = next;
        self.error = None;
        true
    }

    pub fn revert(&mut self) -> bool {
        let changed = self.is_dirty() || self.pending.is_some();
        self.widgets = self.base.clone();
        self.undo.clear();
        self.redo.clear();
        self.pending = None;
        self.error = None;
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
        if let Err(error) = compact_layout(&candidate, self.cols(), self.max_rows) {
            self.error = Some(error.clone());
            return Err(EditorError::Rejected(error));
        }
        self.push_undo(self.widgets.clone());
        self.redo.clear();
        self.pending = Some(std::mem::replace(&mut self.widgets, candidate));
        self.error = None;
        Ok(true)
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

fn tile(
    id: &str,
    style: &str,
    logical: &[String],
    mut state: Signal<EditorState>,
    mut drag: Signal<Option<String>>,
    mut hover: Signal<Option<String>>,
    on_change: Option<EventHandler<Vec<Widget>>>,
) -> Element {
    let wid = id.to_owned();
    let position = logical.iter().position(|existing| existing == id).unwrap_or(0);
    let last = logical.len().saturating_sub(1);
    let snapshot = state.read();
    let editable = snapshot.editable();
    let busy = snapshot.has_pending();
    let is_drag = drag.read().as_deref() == Some(id);
    drop(snapshot);
    let drag_attr = if editable && !busy {
        "true"
    } else {
        "false"
    };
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
    let early_id = wid.clone();
    let late_id = wid.clone();
    let drop_change = on_change.clone();
    let key_change = on_change.clone();
    let earlier = on_change.clone();
    let later = on_change.clone();
    let label = format!("Move {wid} earlier");
    let later_label = format!("Move {wid} later");
    rsx! {
        div {
            key: "{wid}",
            class: "{tile_class}",
            style: "{style}",
            draggable: "{drag_attr}",
            tabindex: "{tab_attr}",
            aria_label: "{wid}",
            ondragstart: move |_| {
                drag.set(Some(start_id.clone()));
                hover.set(Some(start_id.clone()));
            },
            ondragover: move |_| {
                hover.set(Some(over_id.clone()));
            },
            ondragend: move |_| {
                drag.set(None);
                hover.set(None);
            },
            ondrop: move |_| {
                let source = drag.read().clone();
                let order = state.read().order();
                let target = order.iter().position(|existing| existing == &drop_id);
                drag.set(None);
                hover.set(None);
                if let (Some(source), Some(index)) = (source, target) {
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.drag_to(&source, index), Ok(true))
                    };
                    if changed {
                        emit(&drop_change, state);
                    }
                }
            },
            onkeydown: move |evt| {
                if let Some(dir) = key_dir(&evt.key()) {
                    let changed = {
                        let mut editor = state.write();
                        matches!(editor.move_by(&key_id, dir), Ok(true))
                    };
                    if changed {
                        emit(&key_change, state);
                    }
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
                    },
                    "Later"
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
    let mut state = use_signal(|| EditorState::new(widgets.clone(), editable, preview_width, max_rows));
    let drag = use_signal(|| None::<String>);
    let hover = use_signal(|| None::<String>);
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
    match layout {
        Err(layout_error) => rsx! {
            div { class: "workspace-editor", role: "region", aria_label: "Layout editor",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Layout editor unavailable" }
                    p { class: "fx-error", "{layout_error}" }
                }
            }
        },
        Ok(layout) => rsx! {
            div { class: "workspace-editor", role: "region", aria_label: "Layout editor",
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
                                        state.write().set_breakpoint(breakpoint_item);
                                    },
                                    "{breakpoint_label}"
                                }
                            }
                        }
                    }
                    span { class: "fx-muted", "{width}px · {cols} columns" }
                    if editable {
                        button {
                            class: "fx-btn fx-btn-ghost",
                            r#type: "button",
                            disabled: !can_undo,
                            onclick: move |_| {
                                let changed = state.write().undo();
                                if changed {
                                    emit(&undo_change, state);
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
                                    }
                                },
                                "Accept"
                            }
                            button {
                                class: "fx-btn fx-btn-ghost",
                                r#type: "button",
                                onclick: move |_| {
                                    let changed = state.write().rollback();
                                    if changed {
                                        emit(&discard_change, state);
                                    }
                                },
                                "Discard"
                            }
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
                    for placed in &layout.placed {
                        {
                            let style = format!(
                                "grid-column:{} / span {};grid-row:{} / span {};",
                                placed.col.saturating_add(1),
                                placed.col_span,
                                placed.row.saturating_add(1),
                                placed.row_span
                            );
                            tile(&placed.id, &style, &logical, state, drag, hover, on_change.clone())
                        }
                    }
                }
                if !layout.overflow.is_empty() {
                    div { class: "workspace-grid-overflow", role: "region", aria_label: "Additional widgets",
                        p { class: "fx-muted", "Additional widgets" }
                        for wid in &layout.overflow {
                            {
                                tile(wid, "", &logical, state, drag, hover, on_change.clone())
                            }
                        }
                    }
                }
                if current.is_empty() {
                    p { class: "fx-muted", "Nothing to arrange" }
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
        assert!(state.select("b"));
        state.set_editable(false);
        assert_eq!(state.selected(), None);
        assert_eq!(state.move_by("b", MoveDir::Earlier), Err(EditorError::Locked));
        assert_eq!(state.drag_to("b", 0), Err(EditorError::Locked));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
        assert!(!state.is_dirty());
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
        assert_eq!(
            state.error(),
            Some(&GridError::Duplicate("a".to_owned()))
        );
    }

    #[test]
    fn unknown_and_bounds_moves_change_nothing() {
        let mut state = abc();
        assert_eq!(
            state.move_by("missing", MoveDir::First),
            Err(EditorError::Unknown("missing".to_owned()))
        );
        assert_eq!(state.drag_to("missing", 0), Err(EditorError::Unknown("missing".to_owned())));
        assert_eq!(state.move_by("a", MoveDir::Earlier), Ok(false));
        assert_eq!(state.move_by("c", MoveDir::Later), Ok(false));
        assert_eq!(state.drag_to("a", 0), Ok(false));
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
    }

    #[test]
    fn pending_blocks_further_moves_until_settled() {
        let mut state = abc();
        assert_eq!(state.move_by("b", MoveDir::Later), Ok(true));
        assert_eq!(state.move_by("a", MoveDir::Later), Err(EditorError::Pending));
        assert_eq!(state.drag_to("a", 2), Err(EditorError::Pending));
        assert!(!state.redo());
        assert!(state.undo());
        assert_eq!(ids(&state), vec!["a", "b", "c"]);
        assert!(!state.has_pending());
        assert!(!state.can_undo());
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
        assert_eq!(breakpoint_for_width(WIDE_MIN_WIDTH), WorkspaceBreakpoint::Wide);
        assert_eq!(breakpoint_for_width(WIDE_MIN_WIDTH - 1), WorkspaceBreakpoint::Medium);
        assert_eq!(breakpoint_for_width(MEDIUM_MIN_WIDTH), WorkspaceBreakpoint::Medium);
        assert_eq!(breakpoint_for_width(MEDIUM_MIN_WIDTH - 1), WorkspaceBreakpoint::Compact);
        assert_eq!(breakpoint_for_width(0), WorkspaceBreakpoint::Compact);
        assert_eq!(WorkspaceBreakpoint::Wide.cols(), WIDE_COLS);
        assert_eq!(WorkspaceBreakpoint::Medium.cols(), MEDIUM_COLS);
        assert_eq!(WorkspaceBreakpoint::Compact.cols(), COMPACT_COLS);
        let mut state = abc();
        assert_eq!(state.breakpoint(), WorkspaceBreakpoint::Wide);
        assert_eq!(state.layout().unwrap().cols, WIDE_COLS);
        state.set_breakpoint(WorkspaceBreakpoint::Medium);
        assert_eq!(state.width(), MEDIUM_MIN_WIDTH);
        assert_eq!(state.layout().unwrap().cols, MEDIUM_COLS);
        state.set_breakpoint(WorkspaceBreakpoint::Compact);
        assert_eq!(state.cols(), COMPACT_COLS);
        assert_eq!(state.layout().unwrap().placed.len(), 3);
        state.set_width(WIDE_MIN_WIDTH + 400);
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
        assert_eq!(key_dir(&Key::Named(NamedKey::ArrowLeft)), Some(MoveDir::Earlier));
        assert_eq!(key_dir(&Key::Named(NamedKey::ArrowUp)), Some(MoveDir::Earlier));
        assert_eq!(key_dir(&Key::Named(NamedKey::ArrowRight)), Some(MoveDir::Later));
        assert_eq!(key_dir(&Key::Named(NamedKey::ArrowDown)), Some(MoveDir::Later));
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
}
