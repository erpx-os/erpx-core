use dioxus::prelude::*;
use std::collections::BTreeSet;
use std::fmt;

pub const WIDE_MIN_WIDTH: u32 = 1200;
pub const MEDIUM_MIN_WIDTH: u32 = 900;
pub const WIDE_COLS: u32 = 12;
pub const MEDIUM_COLS: u32 = 8;
pub const COMPACT_COLS: u32 = 4;
pub const MAX_WIDGETS: usize = 1024;
pub const MAX_COLS: u32 = 64;
pub const MAX_ROWS: u32 = 1024;
pub const MAX_SPAN: u32 = 64;

pub fn columns_for_width(width: u32) -> u32 {
    if width >= WIDE_MIN_WIDTH {
        WIDE_COLS
    } else if width >= MEDIUM_MIN_WIDTH {
        MEDIUM_COLS
    } else {
        COMPACT_COLS
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    pub id: String,
    pub col_span: u32,
    pub row_span: u32,
    pub order: u32,
    pub interactive: bool,
}

impl Widget {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            col_span: 1,
            row_span: 1,
            order: 0,
            interactive: false,
        }
    }

    pub fn spanned(id: impl Into<String>, col_span: u32, row_span: u32, order: u32) -> Self {
        Self {
            id: id.into(),
            col_span,
            row_span,
            order,
            interactive: false,
        }
    }

    pub fn interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub id: String,
    pub col: u32,
    pub row: u32,
    pub col_span: u32,
    pub row_span: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub placed: Vec<Placed>,
    pub overflow: Vec<String>,
    pub cols: u32,
    pub rows: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveDir {
    Earlier,
    Later,
    First,
    Last,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GridError {
    Duplicate(String),
    EmptyId,
    ZeroSpan(String),
    SpanTooLarge(String),
    EmptyGrid,
    TooManyWidgets,
    TooManyColumns,
    TooManyRows,
    OutOfBounds(String),
    Overlap(String, String),
    Unknown(String),
}

impl fmt::Display for GridError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GridError::Duplicate(id) => write!(f, "duplicate widget id: {id}"),
            GridError::EmptyId => write!(f, "widget id is empty"),
            GridError::ZeroSpan(id) => write!(f, "widget {id} has a zero span"),
            GridError::SpanTooLarge(id) => write!(f, "widget {id} span exceeds the maximum"),
            GridError::EmptyGrid => write!(f, "grid has no columns"),
            GridError::TooManyWidgets => write!(f, "widget count exceeds the maximum"),
            GridError::TooManyColumns => write!(f, "column count exceeds the maximum"),
            GridError::TooManyRows => write!(f, "row count exceeds the maximum"),
            GridError::OutOfBounds(id) => write!(f, "widget {id} is outside the grid"),
            GridError::Overlap(a, b) => write!(f, "widgets {a} and {b} overlap"),
            GridError::Unknown(id) => write!(f, "unknown widget id: {id}"),
        }
    }
}

impl std::error::Error for GridError {}

pub fn rects_overlap(
    a_col: u32,
    a_row: u32,
    a_col_span: u32,
    a_row_span: u32,
    b_col: u32,
    b_row: u32,
    b_col_span: u32,
    b_row_span: u32,
) -> bool {
    if a_col_span == 0 || a_row_span == 0 || b_col_span == 0 || b_row_span == 0 {
        return false;
    }
    (a_col as u64) < (b_col as u64) + (b_col_span as u64)
        && (b_col as u64) < (a_col as u64) + (a_col_span as u64)
        && (a_row as u64) < (b_row as u64) + (b_row_span as u64)
        && (b_row as u64) < (a_row as u64) + (a_row_span as u64)
}

fn rect_free(placed: &[Placed], col: u32, row: u32, col_span: u32, row_span: u32) -> bool {
    placed.iter().all(|p| {
        !rects_overlap(
            col, row, col_span, row_span, p.col, p.row, p.col_span, p.row_span,
        )
    })
}

fn sorted_ids(widgets: &[Widget]) -> Vec<String> {
    let mut ordered: Vec<&Widget> = widgets.iter().collect();
    ordered.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    ordered.iter().map(|w| w.id.clone()).collect()
}

pub fn compact_layout(widgets: &[Widget], cols: u32, max_rows: u32) -> Result<Layout, GridError> {
    if cols == 0 {
        return Err(GridError::EmptyGrid);
    }
    if cols > MAX_COLS {
        return Err(GridError::TooManyColumns);
    }
    if widgets.len() > MAX_WIDGETS {
        return Err(GridError::TooManyWidgets);
    }
    if max_rows > MAX_ROWS {
        return Err(GridError::TooManyRows);
    }
    let row_limit = if max_rows == 0 { MAX_ROWS } else { max_rows };
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for widget in widgets {
        if widget.id.trim().is_empty() {
            return Err(GridError::EmptyId);
        }
        if widget.col_span == 0 || widget.row_span == 0 {
            return Err(GridError::ZeroSpan(widget.id.clone()));
        }
        if widget.col_span > MAX_SPAN || widget.row_span > MAX_SPAN {
            return Err(GridError::SpanTooLarge(widget.id.clone()));
        }
        if !seen.insert(widget.id.as_str()) {
            return Err(GridError::Duplicate(widget.id.clone()));
        }
    }
    let mut ordered: Vec<&Widget> = widgets.iter().collect();
    ordered.sort_by(|a, b| (a.order, &a.id).cmp(&(b.order, &b.id)));
    let mut placed: Vec<Placed> = Vec::new();
    let mut overflow: Vec<String> = Vec::new();
    for widget in ordered {
        let col_span = widget.col_span.min(cols);
        let row_span = widget.row_span;
        let max_col = cols - col_span;
        let mut spot: Option<(u32, u32)> = None;
        let mut row = 0;
        while row < row_limit {
            if (row as u64) + (row_span as u64) > row_limit as u64 {
                break;
            }
            let mut col = 0;
            while col <= max_col {
                if rect_free(&placed, col, row, col_span, row_span) {
                    spot = Some((col, row));
                    break;
                }
                col += 1;
            }
            if spot.is_some() {
                break;
            }
            row += 1;
        }
        match spot {
            Some((col, row)) => placed.push(Placed {
                id: widget.id.clone(),
                col,
                row,
                col_span,
                row_span,
            }),
            None => overflow.push(widget.id.clone()),
        }
    }
    let rows = placed
        .iter()
        .map(|p| p.row.saturating_add(p.row_span))
        .max()
        .unwrap_or(0);
    let layout = Layout {
        placed,
        overflow,
        cols,
        rows,
    };
    validate(&layout.placed, cols)?;
    Ok(layout)
}

pub fn validate(placed: &[Placed], cols: u32) -> Result<(), GridError> {
    if cols == 0 {
        return Err(GridError::EmptyGrid);
    }
    if cols > MAX_COLS {
        return Err(GridError::TooManyColumns);
    }
    if placed.len() > MAX_WIDGETS {
        return Err(GridError::TooManyWidgets);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for p in placed {
        if p.id.trim().is_empty() {
            return Err(GridError::EmptyId);
        }
        if !seen.insert(p.id.as_str()) {
            return Err(GridError::Duplicate(p.id.clone()));
        }
        if p.col_span == 0
            || p.row_span == 0
            || p.col_span > MAX_SPAN
            || p.row_span > MAX_SPAN
            || (p.col as u64) + (p.col_span as u64) > cols as u64
            || (p.row as u64) + (p.row_span as u64) > MAX_ROWS as u64
        {
            return Err(GridError::OutOfBounds(p.id.clone()));
        }
    }
    for i in 0..placed.len() {
        for j in (i + 1)..placed.len() {
            let a = &placed[i];
            let b = &placed[j];
            if rects_overlap(
                a.col, a.row, a.col_span, a.row_span, b.col, b.row, b.col_span, b.row_span,
            ) {
                return Err(GridError::Overlap(a.id.clone(), b.id.clone()));
            }
        }
    }
    Ok(())
}

pub fn move_widget(widgets: &mut [Widget], id: &str, dir: MoveDir) -> Result<(), GridError> {
    if widgets.len() > MAX_WIDGETS {
        return Err(GridError::TooManyWidgets);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for widget in widgets.iter() {
        if widget.id.trim().is_empty() {
            return Err(GridError::EmptyId);
        }
        if !seen.insert(widget.id.as_str()) {
            return Err(GridError::Duplicate(widget.id.clone()));
        }
    }
    let mut ids = sorted_ids(widgets);
    let from = ids
        .iter()
        .position(|existing| existing == id)
        .ok_or_else(|| GridError::Unknown(id.to_string()))?;
    let to = match dir {
        MoveDir::Earlier => from.saturating_sub(1),
        MoveDir::Later => from.saturating_add(1).min(ids.len().saturating_sub(1)),
        MoveDir::First => 0,
        MoveDir::Last => ids.len().saturating_sub(1),
    };
    let moved = ids.remove(from);
    ids.insert(to, moved);
    for (position, widget_id) in ids.iter().enumerate() {
        if let Some(widget) = widgets.iter_mut().find(|w| &w.id == widget_id) {
            widget.order = u32::try_from(position).unwrap_or(u32::MAX);
        }
    }
    Ok(())
}

pub fn keyboard_order(layout: &Layout) -> Vec<String> {
    let mut visible: Vec<&Placed> = layout.placed.iter().collect();
    visible.sort_by(|a, b| (a.row, a.col, &a.id).cmp(&(b.row, b.col, &b.id)));
    let mut order: Vec<String> = visible.iter().map(|p| p.id.clone()).collect();
    order.extend(layout.overflow.iter().cloned());
    order
}

pub fn keyboard_reachable(layout: &Layout, id: &str) -> bool {
    layout.placed.iter().any(|p| p.id == id) || layout.overflow.iter().any(|o| o == id)
}

#[component]
pub fn WorkspaceGrid(
    widgets: Vec<Widget>,
    cols: u32,
    max_rows: u32,
    on_move: Option<EventHandler<String>>,
) -> Element {
    match compact_layout(&widgets, cols, max_rows) {
        Err(error) => rsx! {
            div { class: "fx-empty", role: "alert",
                p { class: "fx-empty-title", "Widget grid unavailable" }
                p { class: "fx-error", "{error}" }
            }
        },
        Ok(layout) => {
            let logical = sorted_ids(&widgets);
            let last = logical.len().saturating_sub(1);
            rsx! {
                div {
                div {
                    class: "workspace-grid",
                    style: format!(
                        "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;"
                    ),
                    for placed in &layout.placed {
                        {
                            let wid = placed.id.clone();
                            let early_id = wid.clone();
                            let late_id = wid.clone();
                            let label = format!("Move {wid} earlier");
                            let earlier = on_move.clone();
                            let later_label = format!("Move {wid} later");
                            let later = on_move.clone();
                            let position = logical.iter().position(|id| id == &wid).unwrap_or(0);
                            let style = format!(
                                "grid-column:{} / span {};grid-row:{} / span {};",
                                placed.col.saturating_add(1),
                                placed.col_span,
                                placed.row.saturating_add(1),
                                placed.row_span
                            );
                            rsx! {
                                div { key: "{wid}", class: "workspace-grid-tile", style: "{style}",
                                    span { class: "workspace-grid-label", "{wid}" }
                                    if on_move.is_some() {
                                        button {
                                            class: "fx-btn fx-btn-ghost",
                                            r#type: "button",
                                            aria_label: "{label}",
                                            disabled: position == 0,
                                            onclick: move |_| {
                                                if let Some(handler) = earlier.as_ref() {
                                                    handler.call(format!("{early_id}:earlier"));
                                                }
                                            },
                                            "Earlier"
                                        }
                                        button {
                                            class: "fx-btn fx-btn-ghost",
                                            r#type: "button",
                                            aria_label: "{later_label}",
                                            disabled: position == last,
                                            onclick: move |_| {
                                                if let Some(handler) = later.as_ref() {
                                                    handler.call(format!("{late_id}:later"));
                                                }
                                            },
                                            "Later"
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if !layout.overflow.is_empty() {
                    div { class: "workspace-grid-overflow", role: "region", aria_label: "Additional widgets",
                        p { class: "fx-muted", "Additional widgets" }
                        for wid in &layout.overflow {
                            {
                                let wid = wid.clone();
                                let label = format!("Move {wid} earlier");
                                let earlier = on_move.clone();
                                let position = logical.iter().position(|id| id == &wid).unwrap_or(0);
                                rsx! {
                                    div { key: "overflow-{wid}", class: "workspace-grid-tile",
                                        span { class: "workspace-grid-label", "{wid}" }
                                        if on_move.is_some() {
                                            button {
                                                class: "fx-btn fx-btn-ghost",
                                                r#type: "button",
                                                aria_label: "{label}",
                                                disabled: position == 0,
                                                onclick: move |_| {
                                                    if let Some(handler) = earlier.as_ref() {
                                                        handler.call(format!("{wid}:earlier"));
                                                    }
                                                },
                                                "Earlier"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn widget(id: &str, col_span: u32, row_span: u32, order: u32) -> Widget {
        Widget::spanned(id, col_span, row_span, order)
    }

    fn placed_at<'a>(layout: &'a Layout, id: &str) -> &'a Placed {
        layout.placed.iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn columns_follow_desktop_breakpoints() {
        assert_eq!(columns_for_width(1600), WIDE_COLS);
        assert_eq!(columns_for_width(WIDE_MIN_WIDTH), WIDE_COLS);
        assert_eq!(columns_for_width(WIDE_MIN_WIDTH - 1), MEDIUM_COLS);
        assert_eq!(columns_for_width(MEDIUM_MIN_WIDTH), MEDIUM_COLS);
        assert_eq!(columns_for_width(MEDIUM_MIN_WIDTH - 1), COMPACT_COLS);
        assert_eq!(columns_for_width(0), COMPACT_COLS);
    }

    #[test]
    fn compact_packs_without_overlap_or_overflow() {
        let widgets = vec![
            widget("a", 2, 1, 0),
            widget("b", 2, 1, 1),
            widget("c", 1, 1, 2),
            widget("d", 2, 2, 3),
            widget("e", 1, 1, 4),
        ];
        let layout = compact_layout(&widgets, 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(validate(&layout.placed, 4), Ok(()));
        assert_eq!(
            (placed_at(&layout, "a").col, placed_at(&layout, "a").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&layout, "b").col, placed_at(&layout, "b").row),
            (2, 0)
        );
        assert_eq!(
            (placed_at(&layout, "c").col, placed_at(&layout, "c").row),
            (0, 1)
        );
        assert_eq!(
            (placed_at(&layout, "d").col, placed_at(&layout, "d").row),
            (1, 1)
        );
        assert_eq!(
            (placed_at(&layout, "e").col, placed_at(&layout, "e").row),
            (3, 1)
        );
        assert_eq!(layout.rows, 3);
    }

    #[test]
    fn compact_backfills_gaps_before_new_rows() {
        let widgets = vec![
            widget("wide", 3, 1, 0),
            widget("tall", 1, 2, 1),
            widget("fill", 1, 1, 2),
        ];
        let layout = compact_layout(&widgets, 4, 0).unwrap();
        assert_eq!(
            (
                placed_at(&layout, "tall").col,
                placed_at(&layout, "tall").row
            ),
            (3, 0)
        );
        assert_eq!(
            (
                placed_at(&layout, "fill").col,
                placed_at(&layout, "fill").row
            ),
            (0, 1)
        );
        assert_eq!(validate(&layout.placed, 4), Ok(()));
    }

    #[test]
    fn oversized_span_is_clamped_to_grid_width() {
        let widgets = vec![widget("huge", 20, 1, 0)];
        let layout = compact_layout(&widgets, COMPACT_COLS, 0).unwrap();
        assert_eq!(placed_at(&layout, "huge").col_span, COMPACT_COLS);
        assert_eq!(placed_at(&layout, "huge").col + COMPACT_COLS, COMPACT_COLS);
        assert_eq!(validate(&layout.placed, COMPACT_COLS), Ok(()));
    }

    #[test]
    fn row_limit_overflows_instead_of_dropping_or_overlapping() {
        let widgets: Vec<Widget> = (0..6).map(|i| widget(&format!("w{i}"), 2, 1, i)).collect();
        let layout = compact_layout(&widgets, 4, 2).unwrap();
        assert_eq!(layout.placed.len(), 4);
        assert_eq!(layout.overflow, vec!["w4".to_string(), "w5".to_string()]);
        assert_eq!(layout.rows, 2);
        assert_eq!(validate(&layout.placed, 4), Ok(()));
    }

    #[test]
    fn every_widget_survives_compaction_exactly_once() {
        let mut widgets: Vec<Widget> = (0..9).map(|i| widget(&format!("w{i}"), 2, 2, i)).collect();
        widgets[8].interactive = true;
        let layout = compact_layout(&widgets, 4, 2).unwrap();
        let mut all = keyboard_order(&layout);
        all.sort();
        let expected: Vec<String> = widgets.iter().map(|w| w.id.clone()).collect();
        assert_eq!(all, {
            let mut sorted = expected;
            sorted.sort();
            sorted
        });
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        assert_eq!(compact_layout(&[], 0, 0), Err(GridError::EmptyGrid));
        let dup = vec![widget("a", 1, 1, 0), widget("a", 1, 1, 1)];
        assert_eq!(
            compact_layout(&dup, 4, 0),
            Err(GridError::Duplicate("a".to_string()))
        );
        let zero = vec![widget("z", 0, 1, 0)];
        assert_eq!(
            compact_layout(&zero, 4, 0),
            Err(GridError::ZeroSpan("z".to_string()))
        );
    }

    #[test]
    fn validate_detects_overlap_and_out_of_bounds_but_allows_adjacency() {
        let overlap = vec![
            Placed {
                id: "a".into(),
                col: 0,
                row: 0,
                col_span: 2,
                row_span: 1,
            },
            Placed {
                id: "b".into(),
                col: 1,
                row: 0,
                col_span: 2,
                row_span: 1,
            },
        ];
        assert_eq!(
            validate(&overlap, 4),
            Err(GridError::Overlap("a".to_string(), "b".to_string()))
        );
        let outside = vec![Placed {
            id: "a".into(),
            col: 3,
            row: 0,
            col_span: 2,
            row_span: 1,
        }];
        assert_eq!(
            validate(&outside, 4),
            Err(GridError::OutOfBounds("a".to_string()))
        );
        let adjacent = vec![
            Placed {
                id: "a".into(),
                col: 0,
                row: 0,
                col_span: 2,
                row_span: 1,
            },
            Placed {
                id: "b".into(),
                col: 2,
                row: 0,
                col_span: 2,
                row_span: 1,
            },
            Placed {
                id: "c".into(),
                col: 0,
                row: 1,
                col_span: 4,
                row_span: 1,
            },
        ];
        assert_eq!(validate(&adjacent, 4), Ok(()));
        assert!(!rects_overlap(0, 0, 2, 1, 2, 0, 2, 1));
        assert!(rects_overlap(0, 0, 2, 2, 1, 1, 2, 2));
    }

    #[test]
    fn move_widget_reorders_and_normalizes_order() {
        let mut widgets = vec![
            widget("a", 1, 1, 10),
            widget("b", 1, 1, 20),
            widget("c", 1, 1, 30),
        ];
        move_widget(&mut widgets, "c", MoveDir::Earlier).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["a", "c", "b"]);
        move_widget(&mut widgets, "a", MoveDir::Last).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["c", "b", "a"]);
        move_widget(&mut widgets, "a", MoveDir::First).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["a", "c", "b"]);
        move_widget(&mut widgets, "a", MoveDir::Later).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["c", "a", "b"]);
        let orders: Vec<u32> = {
            let mut found = vec![0; 3];
            for w in &widgets {
                let idx = ["a", "b", "c"].iter().position(|id| *id == w.id).unwrap();
                found[idx] = w.order;
            }
            found
        };
        assert_eq!(orders, vec![1, 2, 0]);
        assert_eq!(
            move_widget(&mut widgets, "missing", MoveDir::First),
            Err(GridError::Unknown("missing".to_string()))
        );
    }

    #[test]
    fn move_at_bounds_is_a_no_op() {
        let mut widgets = vec![widget("a", 1, 1, 0), widget("b", 1, 1, 1)];
        move_widget(&mut widgets, "a", MoveDir::Earlier).unwrap();
        move_widget(&mut widgets, "b", MoveDir::Later).unwrap();
        move_widget(&mut widgets, "a", MoveDir::First).unwrap();
        assert_eq!(sorted_ids(&widgets), vec!["a", "b"]);
    }

    #[test]
    fn reordering_changes_compact_placement() {
        let mut widgets = vec![
            widget("wide", 3, 1, 0),
            widget("small", 2, 1, 1),
            widget("tiny", 1, 1, 2),
        ];
        let before = compact_layout(&widgets, 4, 0).unwrap();
        assert_eq!(
            (
                placed_at(&before, "tiny").col,
                placed_at(&before, "tiny").row
            ),
            (3, 0)
        );
        assert_eq!(
            (
                placed_at(&before, "small").col,
                placed_at(&before, "small").row
            ),
            (0, 1)
        );
        move_widget(&mut widgets, "tiny", MoveDir::First).unwrap();
        let after = compact_layout(&widgets, 4, 0).unwrap();
        assert_eq!(
            (placed_at(&after, "tiny").col, placed_at(&after, "tiny").row),
            (0, 0)
        );
        assert_eq!(
            (placed_at(&after, "wide").col, placed_at(&after, "wide").row),
            (1, 0)
        );
        assert_eq!(validate(&after.placed, 4), Ok(()));
    }

    #[test]
    fn keyboard_order_is_visual_then_overflow_and_all_reachable() {
        let mut widgets: Vec<Widget> = (0..5).map(|i| widget(&format!("w{i}"), 2, 1, i)).collect();
        widgets[4].interactive = true;
        let layout = compact_layout(&widgets, 4, 1).unwrap();
        assert_eq!(
            keyboard_order(&layout),
            vec![
                "w0".to_string(),
                "w1".to_string(),
                "w2".to_string(),
                "w3".to_string(),
                "w4".to_string()
            ]
        );
        for w in &widgets {
            assert!(keyboard_reachable(&layout, &w.id));
        }
        assert!(!keyboard_reachable(&layout, "nope"));
    }

    #[test]
    fn keyboard_order_follows_visual_position_not_logical_order() {
        let widgets = vec![
            widget("late", 3, 1, 0),
            widget("early", 1, 1, 1),
            widget("next", 4, 1, 2),
        ];
        let layout = compact_layout(&widgets, 4, 0).unwrap();
        assert_eq!(
            keyboard_order(&layout),
            vec!["late".to_string(), "early".to_string(), "next".to_string()]
        );
    }

    #[test]
    fn empty_input_compacts_to_empty_layout() {
        let layout = compact_layout(&[], 8, 0).unwrap();
        assert_eq!(
            layout,
            Layout {
                placed: vec![],
                overflow: vec![],
                cols: 8,
                rows: 0
            }
        );
    }

    #[test]
    fn extreme_dimensions_are_rejected() {
        let max_col = vec![widget("a", u32::MAX, 1, 0)];
        assert_eq!(
            compact_layout(&max_col, 4, 0),
            Err(GridError::SpanTooLarge("a".to_string()))
        );
        let max_row = vec![widget("a", 1, u32::MAX, 0)];
        assert_eq!(
            compact_layout(&max_row, 4, 0),
            Err(GridError::SpanTooLarge("a".to_string()))
        );
        let one = vec![widget("a", 1, 1, 0)];
        assert_eq!(
            compact_layout(&one, u32::MAX, 0),
            Err(GridError::TooManyColumns)
        );
        assert_eq!(
            compact_layout(&one, MAX_COLS + 1, 0),
            Err(GridError::TooManyColumns)
        );
        assert_eq!(
            compact_layout(&one, 4, u32::MAX),
            Err(GridError::TooManyRows)
        );
        assert_eq!(
            compact_layout(&one, 4, MAX_ROWS + 1),
            Err(GridError::TooManyRows)
        );
        let at_caps = compact_layout(&one, MAX_COLS, MAX_ROWS).unwrap();
        assert_eq!(at_caps.rows, 1);
        assert_eq!(at_caps.placed.len(), 1);
        let empty = vec![widget("", 1, 1, 0)];
        assert_eq!(compact_layout(&empty, 4, 0), Err(GridError::EmptyId));
        let blank = vec![widget("  ", 1, 1, 0)];
        assert_eq!(compact_layout(&blank, 4, 0), Err(GridError::EmptyId));
        let many: Vec<Widget> = (0..MAX_WIDGETS as u32 + 1)
            .map(|i| widget(&format!("w{i}"), 1, 1, i))
            .collect();
        assert_eq!(
            compact_layout(&many, 4, 0),
            Err(GridError::TooManyWidgets)
        );
        let at_span_cap = vec![widget("a", MAX_SPAN, MAX_SPAN, 0)];
        let layout = compact_layout(&at_span_cap, MAX_COLS, 0).unwrap();
        assert_eq!(layout.rows, MAX_SPAN);
        assert_eq!(validate(&layout.placed, MAX_COLS), Ok(()));
    }

    #[test]
    fn rectangle_overlap_handles_extreme_values_without_wrapping() {
        assert!(rects_overlap(
            0,
            0,
            u32::MAX,
            u32::MAX,
            u32::MAX - 1,
            u32::MAX - 1,
            1,
            1
        ));
        assert!(!rects_overlap(0, 0, u32::MAX, 1, u32::MAX, 0, u32::MAX, 1));
        assert!(!rects_overlap(u32::MAX, 0, 10, 1, 0, 0, 1, 1));
        assert!(!rects_overlap(0, 0, 1, 1, u32::MAX, 0, 10, 1));
        assert!(!rects_overlap(5, 5, 0, 0, 0, 0, 10, 10));
    }

    #[test]
    fn validate_rejects_extreme_placement_and_bad_ids() {
        let wrapped = vec![Placed {
            id: "a".into(),
            col: u32::MAX,
            row: 0,
            col_span: 2,
            row_span: 1,
        }];
        assert_eq!(
            validate(&wrapped, 4),
            Err(GridError::OutOfBounds("a".to_string()))
        );
        let far_row = vec![Placed {
            id: "a".into(),
            col: 0,
            row: u32::MAX,
            col_span: 1,
            row_span: 1,
        }];
        assert_eq!(
            validate(&far_row, 4),
            Err(GridError::OutOfBounds("a".to_string()))
        );
        let huge_span = vec![Placed {
            id: "a".into(),
            col: 0,
            row: 0,
            col_span: 1,
            row_span: u32::MAX,
        }];
        assert_eq!(
            validate(&huge_span, 4),
            Err(GridError::OutOfBounds("a".to_string()))
        );
        let dup = vec![
            Placed {
                id: "a".into(),
                col: 0,
                row: 0,
                col_span: 1,
                row_span: 1,
            },
            Placed {
                id: "a".into(),
                col: 1,
                row: 0,
                col_span: 1,
                row_span: 1,
            },
        ];
        assert_eq!(
            validate(&dup, 4),
            Err(GridError::Duplicate("a".to_string()))
        );
        let empty = vec![Placed {
            id: "".into(),
            col: 0,
            row: 0,
            col_span: 1,
            row_span: 1,
        }];
        assert_eq!(validate(&empty, 4), Err(GridError::EmptyId));
        assert_eq!(validate(&[], u32::MAX), Err(GridError::TooManyColumns));
    }

    #[test]
    fn layout_work_stays_bounded_at_widget_cap() {
        let widgets: Vec<Widget> = (0..MAX_WIDGETS as u32)
            .map(|i| widget(&format!("w{i}"), 4, MAX_SPAN, i))
            .collect();
        let layout = compact_layout(&widgets, 4, 0).unwrap();
        assert_eq!(layout.rows, MAX_ROWS);
        assert_eq!(layout.placed.len() as u32, MAX_ROWS / MAX_SPAN);
        assert_eq!(layout.placed.len() + layout.overflow.len(), MAX_WIDGETS);
        assert_eq!(validate(&layout.placed, 4), Ok(()));
        assert_eq!(compact_layout(&widgets, 4, 0).unwrap(), layout);
    }

    #[test]
    fn move_widget_rejects_bad_ids() {
        let mut dup = vec![widget("a", 1, 1, 0), widget("a", 1, 1, 1)];
        assert_eq!(
            move_widget(&mut dup, "a", MoveDir::Later),
            Err(GridError::Duplicate("a".to_string()))
        );
        let mut empty = vec![widget("", 1, 1, 0)];
        assert_eq!(
            move_widget(&mut empty, "", MoveDir::Later),
            Err(GridError::EmptyId)
        );
    }
}
